//! Native feature tests adapted from PHP commands, jobs and crawl profiles.
#![cfg(feature = "database-sqlite")]
use laravel::{
    Application,
    config::database::ConnectionConfig,
    container::Inject,
    model::update,
    queue::{self, Queueable},
    testing::MakesConsoleRequests,
};
use spatie_crawler::{CrawlerBuilder, HttpFetcher, Page};
use spatie_site_search::{
    Config, DefaultIndexer, Document, Indexer, Profiles, SearchConfig, SearchManager, events::*,
    jobs::CrawlSiteJob, models::SiteSearchConfig, profiles::SearchProfile,
};
use std::{sync::Arc, time::Duration};

#[derive(Debug)]
struct CustomIndexer;
impl Indexer for CustomIndexer {
    fn document(
        &self,
        page: &Page,
        config: &SearchConfig,
    ) -> spatie_site_search::Result<Option<Document>> {
        let mut document = DefaultIndexer.document(page, config)?.unwrap();
        document.url = document.url.replace("/third", "/custom-third");
        document
            .extra
            .insert("category".into(), "documentation".into());
        Ok(Some(document))
    }
}

struct LocalProfile;
impl SearchProfile for LocalProfile {
    fn should_crawl(&self, url: &url::Url) -> bool {
        url.path() != "/blocked"
    }
    fn should_index(&self, page: &Page) -> bool {
        page.url.path() != "/second"
    }
    fn configure_crawler(&self, crawler: CrawlerBuilder) -> CrawlerBuilder {
        crawler
            .fetcher(
                HttpFetcher::builder()
                    .allow_private_networks(true)
                    .build()
                    .unwrap(),
            )
            .delay(Duration::ZERO)
            .retries(0)
    }
}

struct ThirdOnly;
impl SearchProfile for ThirdOnly {
    fn should_index(&self, page: &Page) -> bool {
        page.url.path() == "/third"
    }
    fn configure_crawler(&self, crawler: CrawlerBuilder) -> CrawlerBuilder {
        LocalProfile.configure_crawler(crawler)
    }
}

fn in_memory_database() -> ConnectionConfig {
    // A UNC-shaped name is absolute on Windows and Unix, without a drive prefix
    // that SQLx cannot serialize to a URL during native refresh_database setup.
    let mut connection = ConnectionConfig::sqlite(
        laravel::db::sqlx::sqlite::SqliteConnectOptions::new()
            .filename(format!("//site-search/{}", uuid::Uuid::new_v4()))
            .in_memory(true)
            .shared_cache(true),
    );
    connection.max_connections = 1;
    connection
}

fn application() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("DB_CONNECTION", "sqlite"),
            ("CACHE_STORE", "memory"),
            ("QUEUE_CONNECTION", "sync"),
            ("SITE_SEARCH_PROFILE", "local"),
        ])
        .with_providers(|providers| {
            providers.add(spatie_site_search::service_provider());
        })
        .with_config(|config, _| {
            config
                .database
                .add_connection("sqlite", in_memory_database());
            config.section_mut::<Config>().default_indexer = Arc::new(CustomIndexer);
        })
        .with_services(|services| {
            let mut profiles = Profiles::default();
            profiles.add("local", LocalProfile);
            profiles.add("third", ThirdOnly);
            services.instance(profiles);
        })
        .refresh_database()
        .create()
}

#[tokio::test]
async fn package_migrations_are_optional_without_disabling_services() -> laravel::Result<()> {
    for skip in [false, true] {
        let app = Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_env("DB_CONNECTION", "sqlite")
            .with_config(|config, _| {
                config
                    .database
                    .add_connection("sqlite", in_memory_database());
            })
            .with_providers(|providers| {
                let provider = spatie_site_search::service_provider_with_job::<CrawlSiteJob>();
                providers.add(if skip {
                    provider.without_migrations()
                } else {
                    provider
                });
            })
            .create();
        app.command("migrate --force --no-interaction")
            .await
            .assert_successful();
        app.scope(async || {
            let connection = laravel::db::connection("sqlite")?;
            assert_eq!(
                connection.schema().has_table("site_search_configs").await?,
                !skip
            );
            assert_eq!(
                connection.schema().has_table("site_search_pages").await?,
                !skip
            );
            let _manager = app.resolve::<SearchManager>().await;
            Ok::<_, laravel::Error>(())
        })
        .await?;
        app.command("list")
            .await
            .assert_successful()
            .assert_output_contains("site-search:create-index");
    }
    // The default provider exposes the same opt-out as the custom-job provider.
    let _provider = spatie_site_search::service_provider().without_migrations();
    Ok(())
}

struct Site {
    url: String,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Site {
    fn drop(&mut self) {
        self.task.abort();
    }
}
async fn site() -> Site {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = axum::Router::new().route("/failing", axum::routing::get(|| async {
        (axum::http::StatusCode::SERVICE_UNAVAILABLE, "unavailable")
    })).fallback(|uri: axum::http::Uri| async move {
        match uri.path() {
            "/robots.txt" => axum::response::Html("User-agent: *\nAllow: /"),
            "/" => axum::response::Html("<title>First</title><body>searchword<a href='/second'>next</a><a href='/blocked'>blocked</a></body>"),
            "/second" => axum::response::Html("<body>excludedword<a href='/third'>third</a></body>"),
            "/third" => axum::response::Html("<title>Third</title><body>searchword</body>"),
            _ => axum::response::Html("<body>forbiddenword</body>"),
        }
    });
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    Site { url, task }
}

#[laravel::test(app = application)]
async fn native_job_reloads_model_uses_overrides_and_dispatches_lifecycle(app: Application) {
    let site = site().await;
    let mut model = SiteSearchConfig::create_index("docs", "https://stale.example.test")
        .await
        .unwrap();
    let job = CrawlSiteJob::from(model.id);
    update!(model {
        crawl_url: site.url.as_str(),
        extra: r#"{"database":{"fullText":true}}"#
    })
    .await
    .unwrap();
    let events = laravel::event::fake();
    queue::dispatch_sync(job).await.unwrap();
    let search = app.resolve::<SearchManager>().await;
    let results = search
        .search("docs", "searchw", 1, 1, &Default::default())
        .await
        .unwrap();
    assert_eq!(results.total_count, 2);
    assert!(results.hits[0].url.ends_with("/custom-third"));
    assert_eq!(results.hits[0].extra["category"], "documentation");
    assert!(
        search
            .search(
                "docs",
                "excludedword forbiddenword",
                10,
                0,
                &Default::default()
            )
            .await
            .unwrap()
            .hits
            .is_empty()
    );
    events
        .assert_dispatched_times::<IndexingStarted>(1)
        .assert_dispatched_times::<IndexedUrl>(2)
        .assert_dispatched_where::<IndexedUrl>(|event| {
            event.url.ends_with("/custom-third") && event.page.status == 200
        })
        .assert_dispatched_where::<CrawlFinished>(|event| {
            event.indexed == 2 && event.failed == 0 && event.progress.discovered == 3
        })
        .assert_dispatched_times::<NewIndexCreated>(1)
        .assert_dispatched_where::<IndexingEnded>(|event| event.indexed == 2)
        .assert_not_dispatched::<FailedToCrawlUrl>();
    let model = SiteSearchConfig::find_or_fail(model.id).await.unwrap();
    assert_eq!(model.number_of_urls_indexed, 2);
    assert_eq!((model.urls_found, model.urls_failed), (3, 0));
    assert_eq!(model.finish_reason.as_deref(), Some("completed"));
    assert!(model.crawling_started_at.is_some() && model.crawling_ended_at.is_some());
}

#[laravel::test(app = application)]
async fn failed_managed_refresh_records_failure_without_replacing_searchable_pages(
    app: Application,
) {
    let site = site().await;
    let mut model = SiteSearchConfig::create_index("failure", &site.url)
        .await
        .unwrap();
    let search = app.resolve::<SearchManager>().await;
    search.crawl(model.id).await.unwrap();
    update!(model {
        crawl_url: format!("{}/failing", site.url)
    })
    .await
    .unwrap();
    let events = laravel::event::fake();
    assert!(matches!(
        search.crawl(model.id).await,
        Err(spatie_site_search::Error::IncompleteCrawl { failed: 1, .. })
    ));
    events
        .assert_dispatched_times::<FailedToCrawlUrl>(1)
        .assert_dispatched_where::<CrawlFinished>(|event| event.failed == 1)
        .assert_not_dispatched::<NewIndexCreated>()
        .assert_not_dispatched::<IndexingEnded>();
    let saved = SiteSearchConfig::find_or_fail(model.id).await.unwrap();
    assert_eq!(saved.number_of_urls_indexed, 2);
    assert_eq!(saved.urls_failed, 1);
    assert!(saved.crawling_ended_at.is_some());
    assert_ne!(saved.finish_reason.as_deref(), Some("completed"));
    assert_eq!(
        search
            .search("failure", "searchword", 10, 0, &Default::default())
            .await
            .unwrap()
            .total_count,
        2
    );
}

#[laravel::test(app = application)]
async fn sync_command_uses_saved_driver_and_profile_overrides(app: Application) {
    let site = site().await;
    let mut model = SiteSearchConfig::create_index("memory", &site.url)
        .await
        .unwrap();
    update!(model {
        driver: Some("array"),
        profile: Some("third")
    })
    .await
    .unwrap();
    app.command("site-search:crawl --sync")
        .await
        .assert_successful();
    app.command("site-search:search memory searchword --limit 1")
        .await
        .assert_successful()
        .assert_output_contains("custom-third");
    app.command("site-search:list")
        .await
        .assert_successful()
        .assert_output_contains("indexed=1 found=4 failed=0");
    let database = app.resolve::<laravel::db::DatabaseManager>().await;
    let count = database
        .default_connection()
        .unwrap()
        .query("SELECT COUNT(*) FROM site_search_pages")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(count, Some(0));
    let saved = SiteSearchConfig::find_or_fail(model.id).await.unwrap();
    assert_eq!(saved.number_of_urls_indexed, 1);
}

#[laravel::test(app = application)]
async fn commands_validate_create_list_and_dispatch_only_enabled_indexes(app: Application) {
    app.command("site-search:create-index docs https://example.test")
        .await
        .assert_successful();
    app.command("site-search:create-index bad file:///etc/passwd")
        .await
        .assert_exit_code(1);
    let mut disabled = SiteSearchConfig::create_index("disabled", "https://example.test")
        .await
        .unwrap();
    update!(disabled { enabled: false }).await.unwrap();
    app.command("site-search:list")
        .await
        .assert_successful()
        .assert_output_contains("waiting on first crawl");
    let jobs = queue::fake();
    app.command("site-search:crawl").await.assert_successful();
    jobs.assert_pushed_times::<CrawlSiteJob>(1)
        .assert_pushed_where::<CrawlSiteJob>(|job| job.config_id != disabled.id);
}

#[derive(Debug, Queueable)]
struct CustomCrawl {
    id: i64,
}
impl From<i64> for CustomCrawl {
    fn from(id: i64) -> Self {
        Self { id }
    }
}
#[queue::job(queue = "custom-crawls", tries = 4)]
impl CustomCrawl {
    async fn handle(self, search: Inject<SearchManager>) -> laravel::Result<()> {
        search.crawl(self.id).await?;
        Ok(())
    }
}
fn custom_job_application() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("DB_CONNECTION", "sqlite"),
            ("QUEUE_CONNECTION", "sync"),
            ("SITE_SEARCH_QUEUE_CONNECTION", "sync"),
        ])
        .with_providers(|providers| {
            providers.add(spatie_site_search::service_provider_with_job::<CustomCrawl>());
        })
        .with_config(|config, _| {
            config
                .database
                .add_connection("sqlite", in_memory_database());
        })
        .refresh_database()
        .create()
}
#[laravel::test(app = custom_job_application)]
async fn provider_selected_custom_job_keeps_its_native_queue_and_connection_options(
    app: Application,
) {
    let model = SiteSearchConfig::create_index("custom", "https://example.test")
        .await
        .unwrap();
    let jobs = queue::fake();
    app.command("site-search:crawl").await.assert_successful();
    jobs.assert_not_pushed::<CrawlSiteJob>()
        .assert_pushed_times::<CustomCrawl>(1)
        .assert_pushed_where::<CustomCrawl>(|job| {
            job.id == model.id && job.queue() == "custom-crawls" && job.connection() == "sync"
        });
    assert_eq!(<CustomCrawl as queue::Job>::options().tries, Some(4));
}

#[derive(Debug, laravel::console::clap::Parser)]
#[command(name = "site-search:crawl")]
struct ApplicationCrawl;

#[laravel::console::command]
impl ApplicationCrawl {
    async fn handle(self, console: &mut laravel::console::Console) {
        console.line("Application crawl command");
    }
}

fn application_with_own_crawl_command() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(
                spatie_package_tools::Package::new("application").command::<ApplicationCrawl>(),
            );
            providers.add(spatie_site_search::service_provider());
        })
        .with_config(|config, _| {
            config.section_mut::<Config>().register_crawl_command = false;
        })
        .create()
}

#[laravel::test(app = application_with_own_crawl_command)]
async fn the_crawl_command_can_be_disabled_without_replacing_the_application_command(
    app: Application,
) {
    app.command("site-search:crawl")
        .await
        .assert_successful()
        .assert_output_contains("Application crawl command");
    let commands = laravel::console::commands();
    for name in [
        "site-search:create-index",
        "site-search:list",
        "site-search:search",
    ] {
        assert!(commands.find_subcommand(name).is_some(), "missing {name}");
    }
}

#[laravel::test(app = application)]
async fn a_busy_crawl_returns_the_saved_index_id_without_starting_another_crawl(app: Application) {
    let model = SiteSearchConfig::create_index("busy", "https://example.test")
        .await
        .unwrap();
    let lock = laravel::cache::lock(
        &format!("site-search:crawl:{}", model.id),
        std::time::Duration::from_secs(60),
    )
    .unwrap();
    assert!(lock.acquire().await.unwrap());
    let error = app
        .resolve::<SearchManager>()
        .await
        .crawl(model.id)
        .await
        .unwrap_err();
    lock.release().await.unwrap();
    assert!(matches!(error, spatie_site_search::Error::AlreadyCrawling(id) if id == model.id));
    let saved = SiteSearchConfig::find_or_fail(model.id).await.unwrap();
    assert!(saved.crawling_started_at.is_none());
}
