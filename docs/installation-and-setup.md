---
title: Installation
weight: 3
---

- Requires Rust 1.99 or newer and `laravel-rust >=0.3.0, <1.0`.
- Install version 0.1.10 from crates.io.

Add the package:

```toml
[dependencies]
spatie-laravel-site-search = { version = "0.1.10", features = ["database-sqlite"] }
```

No database driver is enabled by default. Select SQLite as above, or MySQL:

```toml
[dependencies]
spatie-laravel-site-search = { version = "0.1.10", features = ["database-mysql"] }
```

- PostgreSQL uses `database-postgres`. Features forward to the framework database drivers.
- Applications that already enable a driver on `laravel-rust` need no duplicate package feature. The standalone CLI also needs its chosen driver enabled when compiled, for example `cargo run --features database-sqlite -- ...`.
- Register `service_provider()` and run the application's native migrations to create `site_search_configs`, `site_search_pages`, `site_search_terms`, `site_search_metadata` and `site_search_fulltext`.
- PostgreSQL also installs the package's text-search configuration and stemming dictionary.
- The provider registers migrations but never executes them during boot.

### Using an existing schema

Register `service_provider().without_migrations()` when the application owns the schema.
Custom job providers support `service_provider_with_job::<Job>().without_migrations()` too.
This skips all bundled migrations, including future additions, but keeps services and commands.
Auto-registration stays enabled by default. Rust embeds migrations rather than publishing PHP
files. The application must supply any missing tables, columns and driver-specific search
objects; opting out does not validate or upgrade an existing schema.

- For connection-only use, pass a configured `laravel::db::Connection` to `SiteSearch::new` and call `migrate().await` during setup. That creates only the search storage tables.
- Existing page-only indexes need one successful recrawl to populate metadata. No application tables are modified.

The provider requires `spatie-laravel-package-tools` >=0.1.10, <1.0 to register migrations on Laravel Rust >=0.3.0, <1.0. Both `service_provider()` and `service_provider_with_job::<Job>()` return `spatie_package_tools::Package<spatie_site_search::Config>`, sharing the same package identity even with a custom job. This keeps nested package providers distinct. No GitHub token is required to install the dependencies.

Continue with [application integration](application-integration.md) for jobs, commands and typed configuration.

Requests require a Tokio runtime. The crawler reads server-rendered HTML by default. JavaScript execution requires configuring one of the published crawler's real renderers and its browser/service prerequisites.

## Upgrading from 0.1.0

Version 0.1.1 includes API and setup changes despite its patch version:

- Enable a concrete database driver explicitly, either through this package's `database-sqlite`, `database-mysql` or `database-postgres` feature, or through your application's Laravel dependency. SQLite is no longer a default feature.
- Run direct `MeiliSearchDriver` requests in `app.scope(async || { ... }).await`. Native handlers, commands and queued jobs already provide this application scope.
- Update matches on `Error::Http` to use `laravel::http::client::Error` rather than `reqwest::Error`. HTTP status failures expose their response through `error.response()`.
- Configure the final Meilisearch endpoint directly: requests no longer follow redirects or retry automatically. Task polling and atomic index swaps are retained, as are rendered-page crawling and application-owned model/job overrides.

See [application integration](application-integration.md) for a native HTTP fake and a `spatie.be` search example.
