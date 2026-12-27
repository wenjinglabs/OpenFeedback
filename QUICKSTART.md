# OpenFeedback · 快速开始

1. 将压缩包解压到可写的独立文件夹。Windows 运行 `openfeedback.exe`，macOS 或 Linux 在解压目录运行 `./openfeedback`。保持进程运行。
2. 在同一台电脑打开 <http://127.0.0.1:8787>。用文本编辑器打开工作目录下的 `data/admin-token`，复制管理密钥登录。不要分享或提交该文件。
3. 点 **创建项目**，填软件名称，点 **创建并获取链接**。点 **预览表单**，提交一条测试反馈并保存查询码。
4. 回到收件箱刷新，打开反馈并回复。提交者可在原表单点击 **查询进度**，输入查询码查看回复。

想收到提醒，打开 **通知中心**，选择平台，填入地址或邮件配置，点击 **发送测试** 后保存。[通知接入指南](https://github.com/wenjinglabs/OpenFeedback/blob/main/docs/notifications.md)

默认链接仅本机可用。给其他用户使用前，请部署到独立 HTTPS 域名，设置 `OF_PUBLIC_URL` 并重新启动，再从 **接入反馈** 复制链接或代码。

**升级前请先停服并完整备份。** v0.2.0 会升级数据库，请将 notify-key 和数据库一起保管。验证恢复副本时使用 `OF_PAUSE_NOTIFICATIONS=1` 避免重复推送。

**数据在当前工作目录的 `data` 中。** 更新前先停止服务并备份整个数据目录。若希望从不同目录启动，请将 `OF_DATA` 设为固定的绝对路径。

[部署与备份](https://github.com/wenjinglabs/OpenFeedback/blob/main/docs/deployment.md) · [接入说明](https://github.com/wenjinglabs/OpenFeedback/blob/main/docs/integration.md)

## Quick start

Extract the archive to a writable folder. Run `openfeedback.exe` on Windows or `./openfeedback` on macOS and Linux. Keep it running.

Open <http://127.0.0.1:8787> and sign in with the contents of `data/admin-token` in the working directory. Keep that file private. Create a project and preview the form. Send a test report, save the receipt, refresh your inbox and reply.

To receive alerts, choose a destination in **Notifications**, enter its credentials, then **Send test** and save. Keep the notify-key file with the database when backing up.

The default URL only works on this computer. For other users, set up HTTPS on a dedicated host and set `OF_PUBLIC_URL` before copying the link or widget. Stop the process and back up the entire data directory before upgrading. Set `OF_DATA` to an absolute path if you change working directories.

[English guide](https://github.com/wenjinglabs/OpenFeedback/blob/main/README.en.md)
