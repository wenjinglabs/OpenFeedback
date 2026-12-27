# Contributing

Use synthetic data in tests and screenshots. Never include local databases, real reports, receipts, access keys or private paths in a change.

## Development

Install stable Rust with Cargo, rustfmt and Clippy. You need a C compiler and linker for bundled SQLite and ring. On Windows, install Visual Studio Build Tools with the C++ workload and Windows SDK. The browser UI is plain JavaScript and CSS. Cargo embeds the web assets in the server, so rebuild after editing them.

```sh
cargo run --locked
```

Open <http://127.0.0.1:8787> and sign in with the contents of `data/admin-token`. To isolate a development instance, point `OF_DATA` to a fresh directory and set `OF_PAUSE_NOTIFICATIONS=1`. Use a separate port via `OF_ADDR` if needed.

## Backend

- `src/main.rs` defines Axum routes, session checks and request limits. `src/state.rs` owns configuration, keys and the SQLite connection.
- `src/public.rs` handles submissions and private receipts. `src/inbox.rs` serves the admin workspace.
- `src/channels.rs` validates and encrypts notification settings. `src/delivery.rs` schedules work. `src/providers.rs` and `src/mail.rs` handle HTTP and SMTP.
- Use `App::db` for SQLite operations. Keep transactions short. Create delivery records in the same transaction as the event. Perform network I/O outside the database task.

## Checks

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
```

The Rust tests use disposable databases, generated certificates and loopback servers. No provider accounts are required.

For a browser test use Node.js 22+ and Playwright. On Windows, add `.exe` to binary paths. Set `CHROMIUM_PATH` to use an installed Chromium executable.

```sh
npm install --no-save --package-lock=false playwright
npx playwright install chromium
node tests/browser.cjs ./target/debug/openfeedback
```

To verify the v0.2 upgrade and rollback, supply the previous [release binary](https://github.com/wenjinglabs/OpenFeedback/releases/tag/v0.2.0) and the newly built one. The test starts each binary with the same temporary data directory and disables notification delivery. Append an optional v0.1 binary path to also check a direct upgrade from the first release.

```sh
node tests/upgrade.cjs /path/to/v0.2/openfeedback ./target/debug/openfeedback
```

## Releases

Build a native binary with `cargo build --release --locked`. The six-target packaging script has been tested on Windows x64 with MSVC, Rust 1.97.1, Python 3.10+, cargo-zigbuild 0.24.0 and Zig 0.14.1 on PATH.

```sh
rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-gnullvm x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-apple-darwin aarch64-apple-darwin
python scripts/notices.py
python scripts/release.py
```

Review third-party notices after dependency or toolchain changes. For separately built targets, use `python scripts/release.py --prebuilt-dir target/portable` with binaries at `<triple>/release/openfeedback[.exe]`. Verify the six archives against `dist/SHA256SUMS` and check the public files and Git history for secrets before publishing.

[MIT license](LICENSE) · [Report security issues privately](SECURITY.md)
