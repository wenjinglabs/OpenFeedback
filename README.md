<p align="center"><img src="web/logo.svg" width="76" alt=""></p>
<h1 align="center">OpenFeedback</h1>
<p align="center"><strong>给软件加一个反馈入口，只需一个链接。</strong></p>
<p align="center">匿名提交 · 截图与日志 · 双向回复 · 多项目收件箱</p>
<p align="center"><a href="https://github.com/wenjinglabs/OpenFeedback/releases/latest">下载安装包</a>　·　<a href="docs/integration.md">接入指南</a>　·　<a href="docs/deployment.md">自托管</a>　·　<a href="README.en.md">English</a></p>

![多项目收件箱，含筛选列表、反馈详情和回复框](docs/inbox.png)

OpenFeedback 是一款专注于软件反馈的自托管工具。独立开发者可以用同一个收件箱跟进多个软件的问题和建议。用户无需注册，提交后凭一张私密回执就能查询、追问。

**后端使用 Rust、Axum 和 SQLite。** 前端和 SQLite 已编入同一个可执行文件，运行时无需安装 Rust、Node.js 或数据库服务。采用 [MIT 许可](LICENSE)。

## 三步试用

1. [下载发行包](https://github.com/wenjinglabs/OpenFeedback/releases/latest)，解压后运行 `openfeedback.exe` 或 `./openfeedback`。
2. 打开 <http://127.0.0.1:8787>，用工作目录中 `data/admin-token` 的内容登录。
3. 填一个软件名称，点击 **创建并获取链接**。在 **预览表单** 里提交第一条反馈。

也可以从源码启动。安装 Rust 稳定版、Cargo 和本机 C 编译工具链后运行以下命令。

```sh
git clone https://github.com/wenjinglabs/OpenFeedback.git
cd OpenFeedback
cargo run --locked
```

从 v0.2 升级时，先停服并备份整个数据目录，包含 `notify-key`。沿用原目录启动即可，已有链接、挂件、回执和通知配置继续可用。[升级说明](docs/deployment.md#升级到-v03)

已安装 Docker Compose 的用户可在仓库目录运行 `docker compose up -d --build`，再用 `docker compose exec feedback cat /data/admin-token` 查看密钥。

> 默认仅本机访问。对外使用前，请[配置独立 HTTPS 域名和 OF_PUBLIC_URL](docs/deployment.md)。示例里的 `feedback.example.com` 和 `notes` 请换成你的域名与项目标识。

## 选一个最顺手的接入方式

| 场景 | 做法 |
| --- | --- |
| App、桌面软件、帮助中心 | 将“意见反馈”指向 `https://feedback.example.com/p/notes` |
| 二维码 | 在接入面板直接下载 PNG，放进关于页或测试邀请 |
| 网站 | 粘贴下面一行代码，自动出现悬浮反馈按钮 |
| Android / iOS | 复制接入面板生成的 Kotlin 或 SwiftUI 代码 |
| 自定义界面 | 调用 JSON API，只需提交 `text` 字段 |

```html
<script defer src="https://feedback.example.com/widget.js" data-project="notes"></script>
```

[绑定已有按钮、携带版本号、使用 API →](docs/integration.md)

## 内置通知中心

打开后台 **通知中心**，选一个平台，填入机器人地址或邮件配置，点 **发送测试**，收到示例消息后保存。客户端无需改动，无需部署中转服务。

支持 **飞书、企业微信、SMTP 邮件、钉钉、Telegram、Slack、Discord 和通用 Webhook**。可以给不同项目指定不同的群或邮箱。新反馈、用户追问、高优先级提醒和每日摘要可分别开关。

<p align="center"><img src="docs/notifications.png" width="510" alt="通知中心"></p>

[各渠道配置、重试和升级说明 →](docs/notifications.md)

## 从收到反馈到解决问题

<table>
  <tr>
    <td width="33%"><img src="docs/form.png" alt="手机反馈表单"></td>
    <td width="33%"><img src="docs/form-dark.png" alt="深色模式"></td>
    <td width="33%"><img src="docs/thread.png" alt="手机收件箱"></td>
  </tr>
</table>

- **用户** 可以粘贴截图、附带日志、留下联系方式，也可以只写一句话。凭回执查看回复，补充说明会让工单重新进入待处理。
- **开发者** 可以按项目、类型、状态和优先级筛选，搜索版本号、编号与对话，预览附件，单独记录内部备注，导出筛选列表为 JSON。
- **工作区** 包含近七天趋势、附件用量和 Webhook 投递重试。界面支持中英文、手机、深色模式和键盘操作。
- **隐私** 默认无统计脚本或外部字体。数据库只存查询码摘要。通知默认隐藏正文，支持按渠道开启正文预览。联系方式字段、附件、查询码和内部备注不会随通知发送。

当前采用单管理员、单实例设计，适合由同一负责人管理的多个产品。项目之间没有独立的管理员权限。邮件提醒发送给配置的负责人，用户凭查询码查看回复。

## 文档

[快速开始](QUICKSTART.md) · [部署、反代与备份](docs/deployment.md) · [接入与 API](docs/integration.md) · [贡献指南](CONTRIBUTING.md) · [安全说明](SECURITY.md) · [第三方声明](THIRD_PARTY_NOTICES.txt)

截图均为虚构的演示数据。
