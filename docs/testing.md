---
title: Testing
weight: 5
---

Build test applications with `Application::configure().for_testing(root)`, then add package-specific environment values with `with_envs`. Do not replace the entire environment after `for_testing`: that discards its generated application key and isolated defaults. Custom providers, indexers, profiles and crawl jobs can still be installed through the application's normal callbacks.

Run these checks from the package directory:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
cargo doc --locked --no-deps --all-features
cargo package --locked --list
```

The package inventory check lists the selected source files without publishing. `cargo package --locked --all-features` verifies a registry archive.

For a focused SQLite test run, pass `--features database-sqlite`. No driver is enabled by default. Laravel database 0.1.0 requires at least one concrete driver to compile; its zero-driver build is an upstream limitation, not a reason to force SQLite on consumers. CI also checks MySQL-only and PostgreSQL-only library builds without dev SQLite feature unification.

Set `RUSTDOCFLAGS` to `-D warnings` when running the documentation commands. In POSIX shells, prefix each command with `RUSTDOCFLAGS='-D warnings'`. In PowerShell, first run `$env:RUSTDOCFLAGS = '-D warnings'`.

- Clippy denies warnings in CI, including selected pedantic checks for error documentation, retained fluent builders and simpler `Option` handling.
- Ownership checks also flag redundant clones and needless collections. The full pedantic group is not enabled; it adds test-style and numeric-cast warnings that need separate judgment.
- Public errors retain typed causes and managed crawl errors remain inspectable after releasing the native cache lock.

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

Native `#[laravel::test]` cases run provider migrations, commands, saved-model jobs, container-selected profiles/indexers and custom jobs with the framework's queue and event fakes. Extraction, anchored snippets, driver pagination and transactional rollback cases are adapted from the PHP test suite.

`tests/drivers.rs` also tests native database full-text prefixes, SQLite/PostgreSQL stemming, blank-query browsing, pagination, index isolation and rollback. Set `SITE_SEARCH_TEST_DATABASE_URL` and include `--test drivers` when running against a disposable MySQL/PostgreSQL database; CI does this for both.

To exercise remote task processing, filters, atomic swaps and failed refreshes, start disposable Meilisearch 1.59 and set `SITE_SEARCH_TEST_MEILISEARCH_URL`, then run `cargo test --locked --all-features --test meilisearch`. Without this variable that test skips remote work. CI supplies a real Meilisearch service. Never use an existing production Meilisearch instance: the test creates and deletes indexes.

To run the crawl/ranking/refresh/large-page cases against a disposable server database, set `SITE_SEARCH_TEST_DATABASE_URL` to a database owned by the test process, then run `cargo test --locked --all-features --test site_search -- --test-threads=1`. These cases create the search tables and replace named test indexes. Never supply an application or production database. Scope, redirect, and CLI-process cases still exercise their own disposable SQLite databases. CI runs the server cases against MySQL 8.4 and PostgreSQL 17.
