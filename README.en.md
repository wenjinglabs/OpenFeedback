<p align="center"><img src="web/logo.svg" width="76" alt=""></p>
<h1 align="center">OpenFeedback</h1>
<p align="center">Add private software feedback to your app with a single link.</p>
<p align="center"><a href="https://github.com/wenjinglabs/OpenFeedback/releases/latest">Download</a> · <a href="README.md">简体中文</a> · <a href="LICENSE">MIT</a></p>

![Inbox with sample data](docs/inbox.png)

Collect bugs and ideas from several apps in one inbox. Users can attach screenshots and logs, then use a private receipt to see replies and follow up without creating an account. One binary includes the UI, HTTP server and SQLite. No Node.js, external database or hosted account required.

### Run locally

[Download a release](https://github.com/wenjinglabs/OpenFeedback/releases/latest) and run `openfeedback.exe` or `./openfeedback`. Alternatively clone this repository and run `go run .` with Go 1.25+ or `docker compose up -d --build`.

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

This release serves one administrator on one instance. All projects share that administrator. There is no automatic email delivery. Optional HTTPS webhooks include identifiers only. Set `OF_WEBHOOK_URL` and `OF_WEBHOOK_SECRET` to sign the raw request body with HMAC-SHA256. Receipts are stored as hashes. Message content and uploaded files are stored locally in plaintext. Stop the service and back up the entire `OF_DATA` directory before upgrading.

[Quick start](QUICKSTART.md) · [Integration reference (中文)](docs/integration.md) · [Deployment (中文)](docs/deployment.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Third-party notices](THIRD_PARTY_NOTICES.txt)
