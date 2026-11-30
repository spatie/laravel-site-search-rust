---
title: Testing
weight: 5
---

Run these checks from the package directory:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
cargo doc --locked --no-deps --all-features
cargo package --locked
```

Set `RUSTDOCFLAGS` to `-D warnings` when running the documentation commands. In POSIX shells, prefix each command with `RUSTDOCFLAGS='-D warnings'`. In PowerShell, first run `$env:RUSTDOCFLAGS = '-D warnings'`.

README.md and all Markdown pages in docs/ participate in rustdoc tests. Setup lines prefixed with `# ` compile and execute but are hidden in rendered rustdoc. Assertions check the examples' results.

Check the minimum supported Rust version:

```sh
rustup toolchain install 1.99.0 --profile minimal
cargo +1.99.0 test --locked --all-targets --all-features
cargo +1.99.0 test --locked --doc --all-features
```

Check security advisories:

```sh
cargo install cargo-audit --locked
cargo audit
```

CI runs stable checks on Linux, macOS and Windows, and the MSRV and audit checks on Linux. An audit requires access to the RustSec advisory database.

The integration suite starts HTTP servers bound to ephemeral loopback ports. SQLite databases live in disposable directories. It checks actual ranked query values, selector/URL/header exclusions, archived-page removal, decoded query keys and retained query values, index isolation, incomplete-crawl safety, and persistence across separate CLI processes. It never visits a production site.

To run the crawl/ranking/refresh/large-page cases against a disposable server database, set `SITE_SEARCH_TEST_DATABASE_URL` to a database owned by the test process, then run `cargo test --locked --all-features --test site_search -- --test-threads=1`. These cases create the search tables and replace named test indexes. Never supply an application or production database. Scope, redirect, and CLI-process cases still exercise their own disposable SQLite databases. CI runs the server cases against MySQL 8.4 and PostgreSQL 17.
