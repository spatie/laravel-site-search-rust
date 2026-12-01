//! End-to-end crawling, persistence, query ranking and the command-line contract.

#![cfg(feature = "database-sqlite")]

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    response::{Html, IntoResponse, Response},
};
use laravel::{
    config::database::{ConnectionConfig, Database},
    db::DatabaseManager,
};
use spatie_crawler::{CrawlerBuilder, HttpFetcher};
use spatie_site_search::{Error, SearchConfig, SiteSearch};

#[derive(Clone, Default)]
struct SiteState {
    archived: Arc<AtomicBool>,
    fail: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<(String, String)>>>,
    external: String,
}

struct Site {
    url: String,
    state: SiteState,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Site {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn site(external: &str) -> Site {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let state = SiteState {
        external: external.into(),
        ..Default::default()
    };
    let router = Router::new().fallback(page).with_state(state.clone());
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    Site { url, state, task }
}

async fn page(State(state): State<SiteState>, uri: Uri, headers: HeaderMap) -> Response {
    state.requests.lock().unwrap().push((
        uri.to_string(),
        headers.get("user-agent").unwrap().to_str().unwrap().into(),
    ));
    let html = match uri.path() {
        "/robots.txt" => return "User-agent: *\nAllow: /".into_response(),
        "/" => format!(r#"<title>Landingnoise</title><body>
            <a href="/10-alpha#heading">a</a><a href="/20-beta">b</a>
            <nav>Navigationnoise<a href="/30-nav-child">c</a></nav>
            <a href="/archive">archive</a><a href="/50-old">old</a>
            <a href="/60-private">private</a><a href="/70-meta">meta</a><a href="/80-robots">robots</a>
            <a href="/blocked">blocked</a><a href="{}/external">external</a>
            <a href="/variants">variants</a><a href="/data.json">data</a>
            </body>"#, state.external),
        "/10-alpha" => r#"<title>Rust search - Branding</title><body>
            <h1>Engine</h1><p>rust café</p><nav>Navigationnoise</nav>
            <div data-no-index>Attributenoise</div><script>Scriptnoise</script>
            <footer>Footernoise</footer><template>Templatenoise</template>
            <div class="advert">Customnoise <span>Nestednoise</span><a href="/41-ad-child">ad</a></div>
            </body>"#.into(),
        "/20-beta" if state.fail.load(Ordering::SeqCst) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        "/20-beta" => "<title>Other</title><body>rust rust</body>".into(),
        "/30-nav-child" => "<title>Third</title><body>rust</body>".into(),
        "/archive" => "<body>Archivenoise<a href='/40-archive-child'>continue</a></body>".into(),
        "/40-archive-child" => "<body>Archivechild</body>".into(),
        "/41-ad-child" => "<body>Advertchild</body>".into(),
        "/50-old" => {
            let html = Html("<title>Old</title><body>Legacyword</body>");
            return if state.archived.load(Ordering::SeqCst) {
                ([("Site-Search-Do-Not-Index", "false")], html).into_response()
            } else { html.into_response() };
        }
        "/60-private" => return ([("X-Private-Search", "")], Html("<body>Privatenoise<a href='/61-child'>continue</a></body>")).into_response(),
        "/61-child" => "<body>Privatechild</body>".into(),
        "/70-meta" => "<head><meta name='robots' content='noindex'></head><body>Metanoise<a href='/71-child'>continue</a></body>".into(),
        "/71-child" => "<body>Metachild</body>".into(),
        "/80-robots" => return ([("X-Robots-Tag", "NOINDEX")], Html("<body>Robotsnoise<a href='/81-child'>continue</a></body>")).into_response(),
        "/81-child" => "<body>Robotschild</body>".into(),
        "/variants" => r#"<body>
            <a href="/90-query?sort=asc&amp;page=2">page second key</a>
            <a href="/90-query?%70age=3">encoded page</a>
            <a href="/90-query?UTM_source=mail">tracking</a>
            <a href="/90-query?ref=one&amp;%75tm_campaign=two">encoded tracking</a>
            <a href="/90-query?notpage=1">allowed</a>
            <a href="/90-query?value=utm_test">allowed value</a>
            <a href="/90-query?q=a%2Bb">literal plus</a>
            <a href="/90-query?q=a+b">space</a>
            <a href="/90-query?q=first&amp;q=last">duplicate keys</a>
            <a href="/90-query?q=last&amp;q=first">reversed duplicate keys</a>
            <a href="/90-query?b=2&amp;a=1">ordered</a>
            <a href="/90-query?a=1&amp;b=2#fragment">reordered</a>
            </body>"#.into(),
        "/90-query" => "<body>Queryword</body>".into(),
        "/docs" => "<body>Scopedword<a href='/docs/child'>child</a><a href='/docs-other'>sibling</a><a href='/outside'>outside</a></body>".into(),
        "/docs/child" => "<body>Scopedword</body>".into(),
        "/long" => format!("<body>{} {} tailword</body>", "x".repeat(70_000), (0..700).map(|i| format!("term{i}")).collect::<Vec<_>>().join(" ")),
        "/redirect" => return (StatusCode::FOUND, [("location", format!("{}/target", state.external))]).into_response(),
        "/data.json" => return ([("content-type", "application/json")], "Jsonnoise").into_response(),
        _ => "<body>Forbiddennoise</body>".into(),
    };
    Html(html).into_response()
}

fn configure(c: CrawlerBuilder) -> CrawlerBuilder {
    c.fetcher(
        HttpFetcher::builder()
            .allow_private_networks(true)
            .build()
            .unwrap(),
    )
    .delay(Duration::ZERO)
    .retries(0)
    .user_agent("local search integration")
}

fn rules(url: &str) -> SearchConfig {
    SearchConfig::new(url)
        .unwrap()
        .ignore_urls(["/", "/archive*", "/variants"])
        .unwrap()
        .ignore_selectors([".advert"])
        .unwrap()
        .no_index_headers(["X-PRIVATE-SEARCH"])
        .unwrap()
        .do_not_crawl(["/blocked*"])
        .unwrap()
        .strip_title_suffixes([" - Branding"])
}

fn search(database_url: &str, name: &str) -> SiteSearch {
    let manager = DatabaseManager::new(&Database::default(), ".");
    let connection = manager
        .connect(ConnectionConfig::new(database_url))
        .unwrap();
    SiteSearch::new(connection, name).unwrap()
}

fn database_url(directory: &std::path::Path) -> String {
    std::env::var("SITE_SEARCH_TEST_DATABASE_URL")
        .unwrap_or_else(|_| format!("sqlite://{}/index.sqlite?mode=rwc", directory.display()))
}

#[tokio::test]
async fn rendered_html_exclusions_keep_discovery_and_rank_actual_queries() {
    let external = site("").await;
    let site = site(&external.url).await;
    site.state.archived.store(true, Ordering::SeqCst);
    let database = tempfile::tempdir().unwrap();
    let url = database_url(database.path());
    let search = search(&url, "blog");
    search.migrate().await.unwrap();
    search.migrate().await.unwrap();
    search.crawl(rules(&site.url), configure).await.unwrap();

    let hits = search.query("RUST", 40).await.unwrap();
    let ranked: Vec<_> = hits
        .iter()
        .map(|h| (h.url.strip_prefix(&site.url).unwrap(), h.score))
        .collect();
    assert_eq!(
        ranked,
        [
            ("/10-alpha", 9.0),
            ("/20-beta", 2.0),
            ("/30-nav-child", 1.0)
        ]
    );
    assert_eq!(hits[0].title, "Rust search");
    assert_eq!(search.query("rust", 1).await.unwrap(), hits[..1]);
    assert_eq!(
        search.query("rust ENGINE rust", 40).await.unwrap()[0].url,
        hits[0].url
    );
    assert_eq!(search.query("café", 40).await.unwrap().len(), 1);
    assert!(search.query("cafe", 40).await.unwrap().is_empty());
    for query in [
        "Landingnoise",
        "Navigationnoise",
        "Attributenoise",
        "Scriptnoise",
        "Footernoise",
        "Templatenoise",
        "Customnoise",
        "Nestednoise",
        "Archivenoise",
        "Privatenoise",
        "Metanoise",
        "Robotsnoise",
        "Legacyword",
        "Forbiddennoise",
        "Jsonnoise",
        "Branding",
        "' OR 1=1 --",
        "",
        "%%%",
        "rust absent",
    ] {
        assert!(
            search.query(query, 40).await.unwrap().is_empty(),
            "unexpected hit for {query}"
        );
    }
    for query in [
        "Archivechild",
        "Advertchild",
        "Privatechild",
        "Metachild",
        "Robotschild",
    ] {
        assert_eq!(
            search.query(query, 40).await.unwrap().len(),
            1,
            "link discovery for {query}"
        );
    }
    assert!(search.query("rust", 0).await.unwrap().is_empty());
    assert!(
        external.state.requests.lock().unwrap().is_empty(),
        "other origin must not be fetched"
    );
    let requests = site.state.requests.lock().unwrap();
    assert!(!requests.iter().any(|(url, _)| url.starts_with("/blocked")));
    assert!(
        requests
            .iter()
            .all(|(_, ua)| ua == "local search integration")
    );
}

#[tokio::test]
async fn query_parameters_are_decoded_before_exclusion_and_preserved_without_collisions() {
    let site = site("").await;
    let database = tempfile::tempdir().unwrap();
    let url = database_url(database.path());
    let search = search(&url, "query");
    search.migrate().await.unwrap();
    search.crawl(rules(&site.url), configure).await.unwrap();
    let hits = search.query("queryword", 40).await.unwrap();
    let urls: Vec<_> = hits
        .iter()
        .map(|h| h.url.strip_prefix(&site.url).unwrap())
        .collect();
    assert_eq!(
        urls,
        [
            "/90-query?a=1&b=2",
            "/90-query?notpage=1",
            "/90-query?q=a%2Bb",
            "/90-query?q=a+b",
            "/90-query?q=first&q=last",
            "/90-query?q=last&q=first",
            "/90-query?value=utm_test"
        ]
    );
}

#[tokio::test]
async fn complete_refresh_removes_archived_pages_but_failed_and_limited_crawls_preserve_index() {
    let site = site("").await;
    let database = tempfile::tempdir().unwrap();
    let url = database_url(database.path());
    let search = search(&url, "refresh");
    search.migrate().await.unwrap();
    search.crawl(rules(&site.url), configure).await.unwrap();
    let before = search.query("rust", 40).await.unwrap();
    assert_eq!(search.query("legacyword", 40).await.unwrap().len(), 1);
    site.state.archived.store(true, Ordering::SeqCst);
    site.state.fail.store(true, Ordering::SeqCst);
    assert!(matches!(
        search.crawl(rules(&site.url), configure).await,
        Err(Error::IncompleteCrawl { failed: 1, .. })
    ));
    assert_eq!(search.query("rust", 40).await.unwrap(), before);
    assert_eq!(search.query("legacyword", 40).await.unwrap().len(), 1);
    site.state.fail.store(false, Ordering::SeqCst);
    assert!(matches!(
        search
            .crawl(rules(&site.url), |c| configure(c).max_pages(1))
            .await,
        Err(Error::IncompleteCrawl { .. })
    ));
    assert_eq!(search.query("rust", 40).await.unwrap(), before);
    search.crawl(rules(&site.url), configure).await.unwrap();
    assert!(search.query("legacyword", 40).await.unwrap().is_empty());
    assert_eq!(
        search.query("rust", 40).await.unwrap(),
        before,
        "IDs and ranks survive reindexing"
    );
}

#[tokio::test]
async fn subtree_scope_does_not_follow_similarly_prefixed_siblings() {
    let site = site("").await;
    let search = search("sqlite::memory:", "subtree");
    search.migrate().await.unwrap();
    let count = search
        .crawl(
            SearchConfig::new(&format!("{}/docs", site.url)).unwrap(),
            configure,
        )
        .await
        .unwrap();
    assert_eq!(count, 2);
    assert_eq!(search.query("scopedword", 40).await.unwrap().len(), 2);
    assert!(
        !site
            .state
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|(u, _)| u == "/docs-other" || u == "/outside")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_crawl_persists_across_processes_and_indexes_remain_isolated() {
    let site = site("").await;
    let database = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}/index.sqlite?mode=rwc",
        database.path().display()
    );
    let bin = env!("CARGO_BIN_EXE_spatie-site-search");
    let crawl = std::process::Command::new(bin)
        .args([
            "--database-url",
            &url,
            "--index",
            "cli",
            "crawl",
            &format!("{}/docs", site.url),
            "--allow-private-networks",
            "--delay-ms",
            "0",
        ])
        .output()
        .unwrap();
    assert!(
        crawl.status.success(),
        "{}",
        String::from_utf8_lossy(&crawl.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&crawl.stdout), "Indexed 2 pages\n");
    let query = std::process::Command::new(bin)
        .args([
            "--database-url",
            &url,
            "--index",
            "cli",
            "query",
            "scopedword",
            "--limit",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        query.status.success(),
        "{}",
        String::from_utf8_lossy(&query.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&query.stdout),
        format!("1\t{}/docs\n", site.url)
    );
    let other = search(&url, "other");
    assert!(other.query("scopedword", 40).await.unwrap().is_empty());
    other
        .crawl(
            SearchConfig::new(&format!("{}/20-beta", site.url)).unwrap(),
            configure,
        )
        .await
        .unwrap();
    assert_eq!(other.query("rust", 40).await.unwrap().len(), 1);
    assert_eq!(
        search(&url, "cli")
            .query("scopedword", 40)
            .await
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn long_pages_and_batched_terms_survive_database_storage() {
    let site = site("").await;
    let directory = tempfile::tempdir().unwrap();
    let url = database_url(directory.path());
    let index = search(&url, "long");
    index.migrate().await.unwrap();
    index
        .crawl(
            SearchConfig::new(&format!("{}/long", site.url)).unwrap(),
            configure,
        )
        .await
        .unwrap();
    let hits = index.query("tailword term699", 1).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].content.len() > 70_000);
    assert_eq!(hits[0].score, 2.0);
    assert!(
        search(&url, "LONG")
            .query("tailword", 40)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn redirects_cannot_escape_origin_even_when_callback_requests_external_scope() {
    let external = site("").await;
    let site = site(&external.url).await;
    let search = search("sqlite::memory:", "redirect");
    search.migrate().await.unwrap();
    let result = search
        .crawl(
            SearchConfig::new(&format!("{}/redirect", site.url)).unwrap(),
            |c| configure(c).allow_external_links(true),
        )
        .await;
    assert!(matches!(
        result,
        Err(Error::IncompleteCrawl { failed: 1, .. })
    ));
    assert!(external.state.requests.lock().unwrap().is_empty());
}

#[test]
fn invalid_configuration_fails_before_crawling() {
    for url in ["file:///etc/passwd", "https://user:pass@example.test"] {
        assert!(matches!(SearchConfig::new(url), Err(Error::InvalidSiteUrl)));
    }
    assert!(matches!(SearchConfig::new("not a url"), Err(Error::Url(_))));
    assert!(matches!(
        SearchConfig::new("https://example.test")
            .unwrap()
            .ignore_selectors(["["]),
        Err(Error::Selector { selector, .. }) if selector == "["
    ));
    assert!(matches!(
        SearchConfig::new("https://example.test")
            .unwrap()
            .do_not_crawl(["["]),
        Err(Error::Glob(_))
    ));
    assert!(matches!(
        SearchConfig::new("https://example.test")
            .unwrap()
            .no_index_headers(["bad\nheader"]),
        Err(Error::InvalidHeader(name)) if name == "bad\nheader"
    ));
}
