# Search the rendered pages of your site

Crawl server-rendered HTML and search ranked page results. Store indexes in your database or Meilisearch, customize what gets indexed, and refresh indexes through application jobs.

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

Run this inside a configured application and crawl a site you own.

## Support us

[<img src="https://spatie.be/github-ad-image/laravel-site-search-rust.jpg" width="419px" />](https://spatie.be/github-ad-click/laravel-site-search-rust)

We invest a lot of resources into creating [best in class open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our package(s) you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

## Documentation

All documentation is available [on our documentation site](https://spatie.be/docs/laravel-site-search-rust/v1/introduction).

You can install the package with Cargo:

```sh
cargo add spatie-laravel-site-search --features database-sqlite
```

## Testing

```sh
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
```

Integration tests use Laravel's `for_testing` defaults and `with_envs` for additional configuration, preserving the generated application key. See the [testing guide](docs/testing.md).

## Changelog

Please see [CHANGELOG](CHANGELOG.md) for more information on what has changed recently.

## Contributing

Please see [CONTRIBUTING](CONTRIBUTING.md) for details.

## Security vulnerabilities

Please review [our security policy](SECURITY.md) on how to report security vulnerabilities.

## Credits

- [Freek Van der Herten](https://github.com/freekmurze)
- [All Contributors](https://github.com/spatie/laravel-site-search-rust/graphs/contributors)

## License

The MIT License (MIT). Please see [License File](LICENSE.md) for more information.
