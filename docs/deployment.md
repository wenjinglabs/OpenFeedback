# 部署与维护

OpenFeedback 使用 Rust 和 Axum 提供 HTTP 服务，SQLite 通过 rusqlite 编入程序。前端资源也随同一个进程提供。请将一个数据目录只交给一个实例使用。不同管理员若需要隔离，请分别部署并使用不同的数据目录、域名和密钥。

## 直接运行

下载[发行包](https://github.com/wenjinglabs/OpenFeedback/releases/latest)，按 SHA256SUMS 校验后解压。以普通用户运行。首次启动生成 `data/admin-token`，仅在受信任的终端或文本编辑器中读取它。不要复制到截图、Issue 或版本库。

```sh
OF_DATA="$HOME/.openfeedback" OF_PUBLIC_URL=https://feedback.example.com ./openfeedback
```

默认在 127.0.0.1 的 8787 端口提供 HTTP。建议将 HTTPS 放在同机反向代理上。若已设置 HTTPS 地址，管理会话仅通过 HTTPS 生效，请通过正式域名登录。

## Docker Compose

在仓库根目录执行以下命令。

```sh
docker compose up -d --build
docker compose exec feedback cat /data/admin-token
```

Compose 默认只向宿主机回环地址发布端口。命名卷 `feedback-data` 存储数据，容器以 UID 10001 运行。自定义绑定目录时请先确认它的读写权限。可通过启动环境或本地 .env 配置变量，再次运行 `docker compose up -d` 应用配置。勿把部署环境或展开后的配置粘贴到公开问题中。

## 升级到 v0.3

v0.3 沿用 v0.2 的 SQLite 数据库格式、回执和渠道密钥。已有 App、网站挂件和 API 地址无需修改。服务重启后管理员需要重新登录。

1. 停止旧进程，备份整个数据目录、环境配置和旧可执行文件。备份中应包含 `feedback.db`、可能存在的 WAL 和 SHM、`notify-key` 和使用中的 `admin-token`。不要同时运行两个版本。
2. 解压新版，在原工作目录启动，或将 `OF_DATA` 指向原目录。沿用原来的 `OF_PUBLIC_URL` 和其他配置。使用 Compose 时保留同一项目名和数据卷，执行 `docker compose up -d --build`，不要删除卷。
3. 通过 `/healthz` 检查运行状态。登录后台，核对已有项目、附件和通知渠道。验证备份副本时先设置 `OF_PAUSE_NOTIFICATIONS=1`，测试通过后再在正式实例解除暂停。暂停不会清空队列。

若需回退到 v0.2，先停止 v0.3，再用 v0.2 打开原目录。若从 v0.1 直接升级，程序会补建通知表。回退到 v0.1 需要恢复升级前的备份，注意保留升级后新增的数据。

## 配置

通知渠道可直接在后台配置并测试。详见[通知中心](notifications.md)。从旧版本升级前，请先停服并完整备份数据目录。

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| OF_ADDR | 127.0.0.1:8787 | 监听地址，容器内为 0.0.0.0:8787 |
| OF_DATA | data | 工作目录的相对路径或绝对路径，容器内为 /data |
| OF_PUBLIC_URL | 空 | 外部访问源，仅协议、域名和可选端口，勿加路径 |
| OF_ADMIN_TOKEN | 自动生成 | 若手工指定，使用至少 24 个字符的随机密钥。优先于 admin-token 文件 |
| OF_TRUSTED_PROXY | 空 | 仅信任指定 CIDR 的代理覆盖 X-Real-IP |
| OF_UPLOAD_BUDGET_MB | 1024 | 所有附件合计上限，单位 MiB，设为 0 禁用附件 |
| OF_PAUSE_NOTIFICATIONS | 0 | 设为 1 暂停后台与环境变量投递、测试，仍可排队 |
| OF_WEBHOOK_URL | 空 | 可选的 HTTPS 事件接收地址 |
| OF_WEBHOOK_SECRET | 空 | 可选的请求签名密钥，应和管理密钥分开 |

## Nginx 示例

在已配置证书的独立 HTTPS 虚拟主机内使用以下片段。建议 HTTP 重定向到 HTTPS。若希望进一步限制后台，可在代理对 `/api/admin/` 增加访问限制。

```nginx
location / {
    client_max_body_size 6m;
    proxy_set_header Host $http_host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_pass http://127.0.0.1:8787;
}
```

同机非容器运行且代理从回环接入时，可设置 `OF_TRUSTED_PROXY=127.0.0.1/32`。容器环境先核对应用看到的代理地址，仅信任受控的上游。代理必须覆盖客户端传入的 X-Real-IP。未配置时按直连地址限流，代理后的多个用户可能共用同一个限额。不要信任所有来源。

健康检查用 `GET /healthz`。应用每个来源地址每分钟最多尝试登录 10 次、提交 12 次、查询 90 次、追问 20 次。限流仅在内存中。公网部署应配合边缘限流、磁盘告警和日志脱敏。附件容量限制不涵盖消息文本、SQLite 日志与备份。

## 数据与恢复

- 工单、对话、附件和通知队列位于数据目录的 `feedback.db`。工单正文与文件未加密。通知渠道配置以密文保存，需一并备份并保护同目录的 notify-key。限制目录权限，使用加密磁盘和加密备份。默认不会自动清理历史数据。
- **备份** 时先停止服务，再复制整个数据目录，包括可能存在的 WAL、SHM 和密钥文件。使用环境变量的部署需要另外保管密钥。在 Docker 中先 `docker compose stop feedback`，再将卷内容备份到不公开的目录。不要删除卷。
- **恢复** 时先停止服务，保留现有目录的副本，将备份恢复到独立目录并检查权限。首次验证时设置 `OF_PAUSE_NOTIFICATIONS=1`，以免重放通知。核对已有项目和工单后再切回正式服务。
- **更换管理密钥** 时先停止服务，替换 OF_ADMIN_TOKEN 或妥善移走 admin-token 文件让服务重新生成。重启会使所有登录会话失效。切换环境变量时注意不要意外恢复旧文件中的密钥。
- **删除工单** 会同时删除消息、附件和未投递事件。旧备份、已导出的文件和已发送的通知需要另行管理。列表导出只有摘要，不能用于恢复。
