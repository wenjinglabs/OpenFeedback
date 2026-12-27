# Security and privacy

Use the [private vulnerability reporting channel](https://github.com/wenjinglabs/OpenFeedback/security/advisories/new) for security issues. If it is unavailable, open a public issue requesting a private channel without disclosing sensitive details. Never attach real tickets, diagnostic logs, receipts, credentials or a database to a public issue.

- Use HTTPS and a dedicated origin. Restrict access to the data directory, reverse proxy logs and backups. The server stores messages, contacts and files in plaintext.
- The admin token grants access to all projects. Use a random secret. Admin sessions last 12 hours and are cleared on restart.
- Treat a receipt like a password. Anyone with it can read and follow up on that thread. Only its digest is stored. A lost code cannot be retrieved by the administrator.
- Project IDs and submission URLs are public. Review abuse limits, disk usage and retention. Do not embed secrets in prefilled fields. Uploaded files are untrusted and may contain sensitive metadata.
- For a private report, include the release version and a minimal example using synthetic data. The current release line is the maintenance target.
