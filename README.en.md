<p align="center"><img src="web/logo.svg" width="76" alt=""></p>
<h1 align="center">OpenFeedback</h1>
<p align="center">Add private software feedback to your app with a single link.</p>
<p align="center"><a href="https://github.com/wenjinglabs/OpenFeedback/releases/latest">Download</a> · <a href="README.md">简体中文</a> · <a href="LICENSE">MIT</a></p>

![Inbox with sample data](docs/inbox.png)

Collect bugs and ideas from several apps in one inbox. Users can attach screenshots and logs, then use a private receipt to see replies and follow up without creating an account. The Rust backend uses Axum and bundled SQLite. The executable includes the UI and requires no separate database, Rust or Node.js installation.

### Run locally

[Download a release](https://github.com/wenjinglabs/OpenFeedback/releases/latest) and run `openfeedback.exe` or `./openfeedback`. Alternatively clone this repository and run `cargo run --locked` with stable Rust and a native C toolchain or `docker compose up -d --build`.

Open <http://127.0.0.1:8787/?lang=en>, sign in with the contents of `data/admin-token` and enter a product name. With Compose, read the token using `docker compose exec feedback cat /data/admin-token`. Keep the token private. Use **Preview** to test a report and save the receipt.

### Integrate

Use a dedicated HTTPS origin behind a reverse proxy. Configure `OF_PUBLIC_URL` with that origin and restart before sharing links. Forward the original Host and allow 6 MiB request bodies. Keep the backend private. Set `OF_TRUSTED_PROXY` to the proxy's precise CIDR only when it overwrites X-Real-IP.

Replace the example host and project ID below with values from **Add feedback**. Share `https://feedback.example.com/p/notes`, download the QR code or paste this widget into your site.

```html
<script defer src="https://feedback.example.com/widget.js" data-project="notes"></script>
```

The widget loads the form on demand. Use `data-trigger="#feedback"` for an existing button, `data-lang="en"` to force English or `data-theme="dark"` for a dark UI. You can also copy Android and iOS examples from the inbox.

For custom forms, send JSON to `POST /api/projects/notes/feedback`. Only `text` is required. Optional fields include `title`, `kind` (bug, idea, other), `contact`, `platform`, `version` and `files` (up to three base64 uploads, 4 MiB total). Save the returned private `code`. Use it as a bearer token on `GET /api/thread` or `POST /api/thread` with a JSON text field. Do not put the admin token in client code.

### Manage

Search reports and versions, filter by project, status, type or priority, add private notes, preview attachments and export a filtered JSON list. The workspace shows seven days of activity. Press **/** to search, **J/K** to move between tickets and **R** to reply. User follow-ups reopen resolved issues. Closed issues do not accept replies from users.

### Notifications

Open **Notifications**, choose **Feishu / Lark, WeCom, Email (SMTP), DingTalk, Telegram, Slack, Discord or Webhook**, fill in the destination and click **Send test**. Save when the sample arrives. No client changes or relay service needed.

- Add separate destinations per project or choose all projects. Enable new reports, follow-ups, high-priority changes or a daily digest at 09:00 using the browser’s UTC offset at setup.
- Chat bots use their incoming webhook URLs. Telegram uses a Bot Token and Chat ID. Use a sender address, recipient and app password for email. Set the SMTP server if it is not detected. Use TLS on 465 or STARTTLS on 587.
- Each channel retries independently. Notifications omit user text by default. The optional preview includes up to 180 characters and may contain sensitive data. Email alerts are for the configured team, not automatic replies to reporters.
- Use public HTTPS destinations and certificate-verified SMTP. The original environment webhook remains independent. Do not add the same destination twice.

One administrator manages all projects. Receipt codes are stored as hashes. Report content and files are stored locally in plaintext. Channel settings are encrypted using the **notify-key** file. Stop the service and back up the entire data directory before upgrading. v0.3 uses the same schema and data files as v0.2. Reuse your data directory and environment, including the notification key. Sign in again after restarting. Upgrades from v0.1 change the schema, so restoring a v0.1 backup is required to return to v0.1. To prevent accidental delivery from a restored copy, set `OF_PAUSE_NOTIFICATIONS=1` before startup.

[Notification guide (中文)](docs/notifications.md)

[Quick start](QUICKSTART.md) · [Integration reference (中文)](docs/integration.md) · [Deployment (中文)](docs/deployment.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Third-party notices](THIRD_PARTY_NOTICES.txt)
