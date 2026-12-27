# Contributing

Please use synthetic data in tests and screenshots. Do not include local databases, real feedback, access tokens or user-specific paths in changes.

## Development

Use Go 1.25 or newer. The browser UI is plain JavaScript and CSS embedded at build time. Restart the server after editing assets.

```sh
go run .
go test ./...
go vet ./...
go build -trimpath -o openfeedback .
```

Use `gofmt` for Go files. For the optional end-to-end test, install Node.js 22+ and Playwright in a development checkout.

```sh
npm install --no-save --package-lock=false playwright
npx playwright install chromium
node tests/browser.cjs ./openfeedback
```

On Windows, build and pass `openfeedback.exe`. Set CHROMIUM_PATH to use an installed Chromium executable. Tests launch an isolated instance with a temporary database on loopback.

## Releases

With Python 3.10+ run `python scripts/notices.py` whenever dependencies change. Review licenses and any additional notices manually. Run `python scripts/release.py` to build the six archives and SHA256SUMS under dist. Check the archives and Git history for secrets before publishing.

[MIT license](LICENSE) · [Report security issues privately](SECURITY.md)
