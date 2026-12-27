# 接入指南

以下示例使用 `https://feedback.example.com` 和项目标识 `notes`。部署后从收件箱的 **接入反馈** 面板复制实际链接。

## 直接打开反馈页

```text
https://feedback.example.com/p/notes
https://feedback.example.com/p/notes?version=2.4.0&platform=Android%2015&kind=bug&lang=zh
```

支持 `version`、`platform`、`kind`、`lang` 和 `theme`。语言可选 `zh` 或 `en`，主题可选 `light` 或 `dark`，默认跟随浏览器。版本与平台会展示给用户，提交前可修改或清空。请使用 URL 编码，不要在参数中放账号、密钥、联系方式或日志。

链接也适用于移动端、桌面软件和二维码。原生应用推荐交给系统浏览器打开，便于选择文件和保存回执。

## 网页挂件

默认在右下角显示反馈按钮，点击后在独立 iframe 中加载表单。默认不采集所在页面的内容。脚本从你自己的服务加载，请只使用可信的部署地址。

```html
<script defer src="https://feedback.example.com/widget.js" data-project="notes"></script>
```

已有按钮时，可以通过选择器绑定。此模式不渲染悬浮按钮。

```html
<button id="report" type="button">反馈问题</button>
<script defer src="https://feedback.example.com/widget.js"
        data-project="notes" data-trigger="#report"
        data-version="2.4.0" data-platform="Web" data-lang="zh"></script>
```

| 属性 | 说明 |
| --- | --- |
| data-project | 必填，项目标识 |
| data-label | 悬浮按钮文字 |
| data-trigger | 挂件初始化时已存在的元素的 CSS 选择器 |
| data-position | left 或 right |
| data-kind | bug、idea、other |
| data-version / data-platform | 预填版本、平台 |
| data-lang / data-theme | 覆盖浏览器语言和主题 |

使用 CSP 时，请允许服务域名出现在 `script-src` 和 `frame-src` 中。脚本会把自身 nonce 传递给挂件样式。若宿主站禁用内联样式且无法传递 nonce，直接使用普通链接。

## Android 与 iOS

Android 在 Activity 中打开表单。

```kotlin
val url = android.net.Uri.parse("https://feedback.example.com/p/notes")
    .buildUpon()
    .appendQueryParameter("version", BuildConfig.VERSION_NAME)
    .appendQueryParameter("platform", "Android " + android.os.Build.VERSION.RELEASE)
    .build()
startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, url))
```

如未开启 BuildConfig 生成，可省略版本参数。SwiftUI 中可以直接使用 Link。

```swift
Link("意见反馈", destination: URL(string: "https://feedback.example.com/p/notes")!)
```

## JSON API

### 提交

```sh
curl 'https://feedback.example.com/api/projects/notes/feedback' \
  -H 'Content-Type: application/json' \
  -d '{"text":"离线编辑后出现两条笔记","kind":"bug"}'
```

提交接口支持跨域 POST，浏览器应省略凭据。查询与追问使用同源网页、原生客户端或可信后端。无需向客户端分发管理密钥。

| 字段 | 要求 |
| --- | --- |
| text | 唯一必填项，1–5000 字符 |
| title | 最长 120 字符，缺省从正文首行提取 |
| kind | bug、idea 或 other，默认 other |
| version | 最长 80 字符 |
| platform | 最长 120 字符 |
| contact | 最长 200 字符 |
| files | 数组，最多 3 个，原文件合计不超过 4 MiB，整个请求不超过 6 MiB |

附件对象包含 `name` 和 `data`。data 使用标准 Base64，不带 data URL 前缀。图片支持 PNG 和 JPEG，单边不超过 12000 像素，面积不超过 3200 万像素。日志支持 UTF-8 的 .txt 和 .log。服务不自动清理图片元数据或日志，发送前请用户确认内容。

成功返回 HTTP 201 和 JSON 对象，其中 `id` 是工单号，`code` 是仅在创建时返回的私密查询码。将查询码交给提交人，禁止写入日志。创建操作不保证幂等，网络超时时请避免盲目重发。

### 查询与追问

- `GET /api/thread` 返回工单号、项目、标题、类型、状态、创建时间和公开给持码人的对话。时间为 Unix 毫秒。
- `POST /api/thread` 发送 JSON，例如 `{"text":"补充一下，重启后仍可复现"}`。追问会重新标记为 new。每条工单最多有 100 条用户消息，含初次提交。
- 两个接口都要携带 `Authorization: Bearer <code>`。用户也可以直接在 `/track` 输入查询码。保存的回执文件含私密链接，链接片段在页面读取后从地址栏移除。
- 状态有 new、active、done、closed。closed 禁止用户继续追加。暂停项目只停止新建工单。

失败返回 `{"error":"错误标识"}`。常见情况包括 400 参数错误、404 项目或查询码不存在、409 项目暂停或对话关闭、413 请求过大、415 类型错误、429 频率超限、507 附件空间不足。请尊重 Retry-After。

## Webhook

推荐使用[内置通知中心](notifications.md)直接添加飞书、企业微信、邮件等渠道。以下为兼容 v0.1.0 保留的独立环境变量接口。

在服务端设置 `OF_WEBHOOK_URL` 为 HTTPS 地址。推荐同时设置独立高熵的 `OF_WEBHOOK_SECRET`。一个实例中的所有项目共用这个接收地址。每次新建或用户追问都会在同一事务中写入发送队列。未配置时不创建此类环境变量通知。

```json
{"event":"feedback.created","id":42,"project":"notes","time":1780000000000}
```

事件名有 `feedback.created` 和 `feedback.followup`。接收端按 `X-OpenFeedback-Delivery` 去重。设置签名密钥后，对原始请求体计算 HMAC-SHA256，使用常量时间比较 `X-OpenFeedback-Signature` 中的 `sha256=` 前缀加小写十六进制结果。

接收端应在 8 秒内返回 2xx。服务不会跟随重定向。失败后按 10、20、40、80、160 秒退避，最多自动尝试 6 次。管理员可在工作区手动重试已耗尽次数的通知。更换接收地址后，积压事件会发送到新地址。
