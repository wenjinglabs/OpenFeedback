# 通知中心

从后台左侧点击 **通知中心**。新实例还没创建项目时，欢迎页也有入口。每个渠道可以只接收一个项目的通知，也可以接收全部项目。可以同时添加多个群、机器人或邮箱，无需给客户端添加代码。

<p align="center"><img src="notifications.png" width="520" alt="八种通知渠道"></p>

## 第一次接入

以飞书为例，在接收消息的群里添加自定义机器人。复制它的完整 Webhook 地址，在 OpenFeedback 选择 **飞书**，粘贴地址。如果开启了签名校验，还要填写对应的密钥。

点击 **发送测试**。群里收到一条示例消息后，点击 **保存**。默认已勾选新反馈和用户追问。最后从项目反馈页提交一条虚构的反馈，确认实际事件也能送达。

测试会向填写的目标实际发消息，即使渠道尚未保存或处于停用状态。测试内容不含真实工单。配置页的测试不会自动保存配置。已有渠道也能直接在列表中测试，点击 **刷新** 查看最近结果和待发送数量。

## 各渠道需要填什么

| 渠道 | 配置 | 排查 |
| --- | --- | --- |
| [飞书 / Lark](https://open.feishu.cn/document/client-docs/bot-v3/add-custom-bot?lang=zh-CN) | 自定义机器人的 v2 Webhook 地址，开启签名后填签名密钥 | 关键词可设为 OpenFeedback，留意服务器出口 IP 白名单和系统时间 |
| [企业微信](https://cloud.tencent.com/document/product/1759/128391) | 群聊中添加自定义消息推送，复制带 key 的完整 Webhook | 选择群机器人，无需企业 ID 或应用 Secret |
| [钉钉](https://open.dingtalk.com/document/robots/custom-robot-access) | 群自定义机器人地址，开启加签后填密钥 | 使用含 access_token 的原始地址，服务自动生成时间戳和签名。关键词可设为 OpenFeedback |
| [Telegram](https://core.telegram.org/bots/api#sendmessage) | 从 @BotFather 获得 Bot Token，填写数字 Chat ID 或公开频道的 @用户名 | 私聊先启动机器人，群聊需把机器人加入群，频道需允许它发消息 |
| 邮件 | 发件邮箱、收件邮箱、SMTP 授权码或应用专用密码 | 展开 SMTP 设置核对主机、端口和用户名 |
| [Slack](https://docs.slack.dev/messaging/sending-messages-using-incoming-webhooks/) | 应用的 Incoming Webhook 地址 | 确认已选中要接收消息的频道 |
| [Discord](https://docs.discord.com/developers/resources/webhook) | 频道设置中的 Webhook 地址 | 确认 Webhook 仍存在，且服务端能访问 Discord |
| Webhook | 自己服务的公网 HTTPS 地址，签名密钥可选 | 按文末的 JSON 约定接收，及时返回 2xx |

### 邮件

输入 QQ、163、126、Gmail 等邮箱地址后会自动建议服务器。其他邮箱请在 **SMTP 服务器设置** 填写主机。登录用户名默认等于发件邮箱，可改成服务商指定的账号。支持 TLS 直连和 STARTTLS 升级，常用组合为 465 + TLS 或 587 + STARTTLS。端口可选 25、465、587、2525。使用用户名和密码认证，要求服务器证书有效，暂不支持 OAuth 专用邮箱。

每个邮件渠道对应一个收件地址。发给多个负责人时分别添加，或填写一个邮件组地址。邮件服务接受投递后仍可能被收件端过滤，请检查垃圾邮件和退信。这里配置的是开发者提醒。用户仍凭查询码查看回复。

## 消息内容与接收范围

| 事件 | 时机 |
| --- | --- |
| feedback.created | 收到新的反馈 |
| feedback.followup | 用户凭查询码追问 |
| feedback.high | 优先级由其他等级改为高 |
| feedback.daily | 每天 09:00 发送前一天的新增数和当前未解决数 |

每日摘要以创建渠道时浏览器的 UTC 偏移计算，界面会显示使用的偏移量。固定偏移不随夏令时变化。当天 09:00 后新启用的日报从次日开始。服务重启后最多补发当前日期应发的摘要，不逐日补齐停机期间的历史。

默认通知只包含事件、项目标识、工单号等信息。配置 `OF_PUBLIC_URL` 后，工单消息会附上管理链接。链接不会授予权限，登录后会打开对应工单。启用 **隐私和语言 → 附上用户消息前 180 字** 后，发往该渠道的工单提醒可能包含用户输入的个人信息。不要在不受信任的群中启用。系统不会附加联系方式字段、附件、内部备注或查询码。

## 修改、停用与重试

- 在 **管理** 中修改范围或通知事件。地址、机器人令牌、签名密钥和邮件密码不会回显。留空可保留原值。修改 SMTP 服务器、端口、安全模式或账号时需要重新输入授权码。
- 关闭渠道或更换接收目标、项目时，会清除该渠道的排队任务。取消某种事件会移除对应的排队任务。已开始的投递可能仍会到达。删除渠道也会删除它的队列。
- 测试只尝试一次。自动通知失败后按 10、20、40、80、160 秒间隔重试，最多尝试 6 次。修复配置后可点击 **重试失败投递**。多个渠道独立投递。
- 仅支持公网目标，不能使用 localhost、内网地址或自签证书。HTTP 渠道仅使用 HTTPS，不跟随重定向。需要确保部署服务器能直接访问相应的域名和端口。
- 已配置的 `OF_WEBHOOK_URL` 保持[原有行为](integration.md#webhook)，与后台渠道独立运行。避免重复配置同一地址。

## 通用 Webhook

服务向目标发送 JSON POST。例如未开启正文预览时，收到的工单事件如下。

```json
{"event":"feedback.created","project":"notes","id":42,"time":1780000000000,"link":"https://feedback.example.com/?ticket=42"}
```

`time` 为 Unix 毫秒。若没配置公开地址，将省略 `link`。开启正文预览后可能附带 `preview`。日报提供 `summary`，包含 date、created 和 waiting。测试事件为 `notification.test`。日报和测试没有工单号。

使用请求头 `X-OpenFeedback-Delivery` 去重，重试时保持同一标识。配置密钥后，`X-OpenFeedback-Signature` 是 `sha256=` 加原始请求体 HMAC-SHA256 的小写十六进制值。用常量时间比较校验。接收端应在 12 秒内返回 2xx。

## 升级与备份

[升级至 v0.3](deployment.md#升级到-v03) 前，请先停止程序并备份完整数据目录。v0.2 的通知设置和队列可沿用。v0.1 的数据库会自动升级，回退到 v0.1 时应恢复升级前的备份。渠道配置使用 AES-256-GCM 加密。请保护数据目录的 `notify-key`，将其连同数据库一起备份。仅有数据库无法还原渠道密钥。如果密钥丢失且没有备份，请删除无法解密的渠道并重新配置。

验证恢复副本时设置 `OF_PAUSE_NOTIFICATIONS=1` 后再启动，可暂停所有后台投递和测试，包括旧 Webhook。暂停期间新反馈仍会排队。恢复发送前先确认待发事件和目标地址。
