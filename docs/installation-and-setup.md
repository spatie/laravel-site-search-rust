---
title: Installation
weight: 3
---

Requires Rust 1.99 or newer and `laravel-rust =0.1.0`. This package is private and has `publish = false`. Do not publish it or its documentation.

Use a local checkout:

```toml
[dependencies]
spatie-site-search = { path = "../laravel-site-search-rust" }
```

SQLite is the default database feature. For MySQL:

```toml
[dependencies]
spatie-site-search = { path = "../laravel-site-search-rust", default-features = false, features = ["database-mysql"] }
```

PostgreSQL uses `database-postgres`. Features forward to the actual framework database drivers. Pass your configured `laravel::db::AnyConnection` to `SiteSearch::new` and call `migrate().await` once during setup. Migrations create the shared `site_search_pages` and `site_search_terms` tables. No models or application tables are modified.

Requests require a Tokio runtime. The crawler reads server-rendered HTML by default. JavaScript execution requires configuring one of the published crawler's real renderers and its browser/service prerequisites.
