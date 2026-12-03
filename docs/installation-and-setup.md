---
title: Installation
weight: 3
---

- Requires Rust 1.99 or newer and `laravel-rust >=0.1.0, <1.0`.
- Install version 0.1.3 from crates.io.

Add the package:

```toml
[dependencies]
spatie-laravel-site-search = { version = "0.1.3", features = ["database-sqlite"] }
```

No database driver is enabled by default. Select SQLite as above, or MySQL:

```toml
[dependencies]
spatie-laravel-site-search = { version = "0.1.3", features = ["database-mysql"] }
```

- PostgreSQL uses `database-postgres`. Features forward to the framework database drivers.
- Applications that already enable a driver on `laravel-rust` need no duplicate package feature. The standalone CLI also needs its chosen driver enabled when compiled, for example `cargo run --features database-sqlite -- ...`.
- Register `service_provider()` and run the application's native migrations to create `site_search_configs`, `site_search_pages`, `site_search_terms`, `site_search_metadata` and `site_search_fulltext`.
- PostgreSQL also installs the package's text-search configuration and stemming dictionary.
- The provider registers migrations but never executes them during boot.

- For connection-only use, pass a configured `laravel::db::AnyConnection` to `SiteSearch::new` and call `migrate().await` during setup. That creates only the search storage tables.
- Existing page-only indexes need one successful recrawl to populate metadata. No application tables are modified.

The provider uses `spatie-laravel-package-tools` 0.1.2 from crates.io. No GitHub token is required to install the dependencies.

Continue with [application integration](application-integration.md) for jobs, commands and typed configuration.

Requests require a Tokio runtime. The crawler reads server-rendered HTML by default. JavaScript execution requires configuring one of the published crawler's real renderers and its browser/service prerequisites.

## Upgrading from 0.1.0

Version 0.1.1 includes API and setup changes despite its patch version:

- Enable a concrete database driver explicitly, either through this package's `database-sqlite`, `database-mysql` or `database-postgres` feature, or through your application's Laravel dependency. SQLite is no longer a default feature.
- Run direct `MeiliSearchDriver` requests in `app.scope(async || { ... }).await`. Native handlers, commands and queued jobs already provide this application scope.
- Update matches on `Error::Http` to use `laravel::http::client::Error` rather than `reqwest::Error`. HTTP status failures expose their response through `error.response()`.
- Configure the final Meilisearch endpoint directly: requests no longer follow redirects or retry automatically. Task polling and atomic index swaps are retained, as are rendered-page crawling and application-owned model/job overrides.

See [application integration](application-integration.md) for a native HTTP fake and a `spatie.be` search example.
