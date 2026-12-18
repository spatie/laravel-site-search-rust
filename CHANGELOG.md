# Changelog

All notable changes to `spatie-site-search` will be documented in this file.

## 0.1.10 - Unreleased

- Require Package Tools >=0.1.10, <1.0 to keep nested package providers distinct. Both `service_provider()` and `service_provider_with_job()` now return `Package<Config>` instead of `Package`, sharing the same package identity for custom jobs.
- Retain Laravel Rust >=0.3.0, <1.0 support and test 0.3, 0.4 and the latest release with the new Package Tools API.

## 0.1.9 - 2026-12-16

- Update spatie-crawler to 0.3.0 for credential isolation and bounded URL discovery. Crawler 0.3.1 requires a newer SQLite library than Laravel Rust supports.
- Test Laravel Rust 0.4 explicitly while retaining 0.3 support.

## 0.1.8 - 2026-12-09

- Replace removed `AnyConnection` types with Laravel Rust 0.3's `Connection` and register migrations through Package Tools 0.1.8. These are the new minimum supported versions.
- Refresh locked dependencies and test the supported minimum and latest framework releases.

## 0.1.7 - 2026-12-07

- Update spatie-crawler to 0.2.3, scraper to 0.29 and ego-tree to 0.11.1 together.
- Update sha2 to 0.11.3, preserving lowercase hexadecimal document IDs and search-term hashes.

## 0.1.5

- Register bundled migrations on Laravel Rust 0.1 and 0.2 through Package Tools 0.1.6. Laravel 0.1.0 remains supported.
- Test the newest published Laravel release in CI alongside the oldest supported version.

## 0.1.3 - Unreleased

- Allow Laravel Rust and package-tools releases below 1.0 while retaining the existing minimum versions.
- Add lowest/latest Laravel Rust compatibility checks and refresh the yanked pin-project-lite lockfile dependency.

## Unreleased

## 0.1.4

- Add `.without_migrations()` to the default and custom-job providers through Package Tools 0.1.5, without changing public configuration structs. Auto-registration remains enabled by default.
- Keep services and commands when applications own the schema. Opting out skips all bundled migrations, including future additions; applications must supply missing schema and search objects.

## 0.1.2

- Build integration-test applications with Laravel's generated key and testing defaults, overlaying package settings without replacing the environment.
- Document native test setup and use Package Tools 0.1.2, preserving custom crawl jobs, profiles, indexers and commands.

## 0.1.1 - 2026-12-01

This patch includes API and setup changes. See [upgrading from 0.1.0](docs/installation-and-setup.md#upgrading-from-010) before updating.

- Make database drivers opt-in. Enable `database-sqlite`, `database-mysql` or `database-postgres`, or select a driver on the application's Laravel dependency.
- Use a dedicated native Laravel HTTP client for Meilisearch, supporting HTTP fakes and framework logging/tracing. Requests no longer follow redirects or retry writes automatically.
- `Error::Http` now contains `laravel::http::client::Error`, and direct Meilisearch calls require an application scope. Task polling, atomic swaps and rendered-site crawling remain intact.
- Watch the migration directory so additions and renames trigger recompilation.
- Test native HTTP errors, authentication, query parameters and failed/canceled tasks. Add a spatie.be search example.

## 0.1.0

- Add typed configuration, framework, crawl-lock and remote task errors; managed crawls preserve their original errors.
- Replace `Error::Configuration` and `Error::Backend` with specific variants, and rename `Error::Database` to `Error::Framework`. Include a fallback when matching the non-exhaustive enum.
- Allow applications to disable the package's `site-search:crawl` registration through `Config::register_crawl_command`.
- Clone only the requested page of in-memory results, and keep result types with their presentation methods.
- Crawl rendered HTML with URL, selector, query-key and response-header exclusions.
- Persist named URL indexes with atomic refresh and database-ranked, limited queries.
- Add crawl/query CLI commands and disposable HTTP/database integration tests.
