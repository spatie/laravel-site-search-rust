---
title: Installation
weight: 3
---

- Requires Rust 1.99 or newer and `laravel-rust =0.1.0`.
- Install from Git. Publishing to crates.io is disabled.

Add the package:

```toml
[dependencies]
spatie-laravel-site-search = { git = "https://github.com/spatie/laravel-site-search-rust" }
```

SQLite is the default database feature. For MySQL:

```toml
[dependencies]
spatie-laravel-site-search = { git = "https://github.com/spatie/laravel-site-search-rust", default-features = false, features = ["database-mysql"] }
```

- PostgreSQL uses `database-postgres`. Features forward to the framework database drivers.
- Register `service_provider()` and run the application's native migrations to create `site_search_configs`, `site_search_pages`, `site_search_terms`, `site_search_metadata` and `site_search_fulltext`.
- PostgreSQL also installs the package's text-search configuration and stemming dictionary.
- The provider registers migrations but never executes them during boot.

- For connection-only use, pass a configured `laravel::db::AnyConnection` to `SiteSearch::new` and call `migrate().await` during setup. That creates only the search storage tables.
- Existing page-only indexes need one successful recrawl to populate metadata. No application tables are modified.

The provider uses `spatie-laravel-package-tools` pinned to revision `f6bd339`. Git dependencies are public. CI can use `SPATIE_GITHUB_TOKEN` when present but does not require it.

Continue with [application integration](application-integration.md) for jobs, commands and typed configuration.

Requests require a Tokio runtime. The crawler reads server-rendered HTML by default. JavaScript execution requires configuring one of the published crawler's real renderers and its browser/service prerequisites.
