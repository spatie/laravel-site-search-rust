# Search the rendered pages of your site

[![Tests](https://img.shields.io/github/actions/workflow/status/spatie/laravel-site-search-rust/ci.yml?branch=main&style=flat-square)](https://github.com/spatie/laravel-site-search-rust/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue.svg?style=flat-square)](https://github.com/spatie/laravel-site-search-rust/blob/main/LICENSE.md)

Crawl server-rendered HTML and search ranked page results. Register saved indexes, native crawl jobs, commands and lifecycle events in your application, or use an explicit database connection directly.

- Crawl with `spatie-crawler` 0.2.2 and custom search profiles.
- Extract titles, headings, descriptions, anchored entries and application metadata.
- Search SQLite, MySQL, PostgreSQL, shared in-memory indexes or Meilisearch.
- Opt into native database full-text search with prefixes, stemming and blank-query browsing.
- Keep the current index available until a successful refresh commits.
- Use native providers, typed configuration, models, jobs, events and test fakes from `laravel-rust` 0.1.0.

## Support us

[<img src="https://spatie.be/github-ad-image/laravel-site-search-rust.jpg" alt="Support Spatie's open source work" width="419px" />](https://spatie.be/github-ad-click/laravel-site-search-rust)

We invest a lot of resources into creating [best in class open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our package(s) you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

## Installation

Requires Rust 1.99 or newer. Install from Git; this package is not published to crates.io:

```toml
[dependencies]
spatie-laravel-site-search = { git = "https://github.com/spatie/laravel-site-search-rust" }
```

SQLite is enabled by default. For MySQL, disable defaults and enable `database-mysql`. PostgreSQL uses `database-postgres`. Imports remain `spatie_site_search`.

## Usage

Install the native provider in your application's builder:

```rust
use spatie_site_search::{service_provider, Config};

let app = laravel::Application::configure()
    .with_providers(|providers| { providers.add(service_provider()); })
    .with_config(|config, _| {
        config.section_mut::<Config>().do_not_crawl_urls.push("/admin*".into());
    })
    .create();
# assert_eq!(app.config().section::<Config>().do_not_crawl_urls, ["/admin*"]);
```

Run your application's native migrations, then its commands:

- `site-search:create-index blog https://your-site.example` saves an enabled index.
- `site-search:crawl` dispatches a crawl job for each enabled index.
- `site-search:crawl --sync` runs the selected jobs inline.
- `site-search:list` shows saved indexes and their latest crawl status.
- `site-search:search blog 'rust search' --limit 20 --offset 20` searches a result window.

Use `service_provider_with_job::<YourCrawlJob>()` to replace the native job type and preserve its queue/retry options. See [application integration](docs/application-integration.md) for config, profiles, indexers, events and backend options.

If the application already owns `site-search:crawl`, set `config.section_mut::<Config>().register_crawl_command = false` in `with_config`. This keeps its command intact without disabling the package's services or other commands. Native command names are static; an application command can choose its own name and call `SearchManager::crawl`.

For an explicit connection without provider registration:

```rust,no_run
# async fn example() -> spatie_site_search::Result<()> {
use spatie_site_search::{SearchConfig, SiteSearch};

let search = SiteSearch::new(laravel::db::default_connection()?, "blog")?;
search.migrate().await?;

let config = SearchConfig::new("https://your-site.example")?
    .ignore_urls(["/", "/archive*", "/search"])?
    .ignore_selectors([".advertisement"])?;

search.crawl(config, |crawler| crawler.concurrency(1)).await?;
let hits = search.query("rust search", 40).await?;
# let _ = hits;
# Ok(())
# }
```

The crawl example needs a booted application and a site you own. Never point tests at a production site. Local integration tests start disposable HTTP servers and databases instead.

- Only a completed crawl with no failed URLs replaces the index. A capped, failed or cancelled crawl leaves the old index intact.
- Excluded pages still supply links unless a do-not-crawl rule blocks them.
- Archived pages can send `site-search-do-not-index` with any value to keep their content out of the next index.
- Match typed `Error` variants for invalid configuration, busy indexes and incomplete crawls. Managed crawls retain the original error and its counters.

Database and in-memory search require every Unicode word in the query. Title occurrences weigh 8; body and description occurrences weigh 1, capped at 10 occurrences per field. Results sort by descending score, then URL. There is one hit per canonical URL; query values remain meaningful, parameter order is normalized, and fragments are removed. This is exact-token search without stemming or prefix matching. Meilisearch uses its own ranking and search parameters.

Applications own post-ID extraction and deduplication. Parse IDs from `Hit.url`, deduplicate while retaining hit order, load the models, and discard hits whose models no longer exist. `Hit.id` is a stable index/URL hash, not a post ID. The limit applies before application deduplication.

## Guides

- [Installation and database features](docs/installation-and-setup.md)
- [Crawl rules, searching and the standalone CLI](docs/usage.md)
- [Providers, command conflicts, profiles, jobs and errors](docs/application-integration.md)
- [Tests and quality checks](docs/testing.md)

## Testing

```sh
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
```

See [all quality checks](https://github.com/spatie/laravel-site-search-rust/blob/main/docs/testing.md). The README and Markdown guides are tested by rustdoc, including setup on hidden `# ` lines.

## Changelog

See [CHANGELOG.md](https://github.com/spatie/laravel-site-search-rust/blob/main/CHANGELOG.md).

## Contributing

See [CONTRIBUTING.md](https://github.com/spatie/laravel-site-search-rust/blob/main/CONTRIBUTING.md) and the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/).

Using an AI coding agent? Load Apollo's [rust-best-practices skill](https://github.com/apollographql/skills/tree/main/skills/rust-best-practices) when writing or reviewing code in this package.

## Security Vulnerabilities

Report vulnerabilities privately using the instructions in [SECURITY.md](https://github.com/spatie/laravel-site-search-rust/blob/main/SECURITY.md).

## Credits

- [Freek Van der Herten](https://github.com/freekmurze)
- [All contributors](https://github.com/spatie/laravel-site-search-rust/graphs/contributors)

## License

The MIT License (MIT). See [LICENSE.md](https://github.com/spatie/laravel-site-search-rust/blob/main/LICENSE.md).
