//! Command-line crawling and querying against a framework database connection.

use std::time::Duration;

use clap::{Parser, Subcommand};
use laravel::{
    config::database::{ConnectionConfig, Database},
    db::DatabaseManager,
};
use spatie_crawler::HttpFetcher;
use spatie_site_search::{SearchConfig, SiteSearch};

#[derive(Debug, Parser)]
#[command(
    name = "spatie-site-search",
    about = "Crawl rendered HTML into a private database search index"
)]
struct Cli {
    /// SQLite, MySQL or PostgreSQL connection URL. Prefer SITE_SEARCH_DATABASE_URL.
    #[arg(long, env = "SITE_SEARCH_DATABASE_URL", hide_env_values = true)]
    database_url: String,
    #[arg(long, default_value = "default")]
    index: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create tables and replace an index after a complete successful crawl.
    Crawl {
        url: String,
        #[arg(long)]
        ignore_url: Vec<String>,
        #[arg(long)]
        ignore_selector: Vec<String>,
        #[arg(long)]
        do_not_crawl: Vec<String>,
        #[arg(long)]
        no_index_header: Vec<String>,
        #[arg(long)]
        strip_title_suffix: Vec<String>,
        #[arg(long, default_value = "spatie-site-search")]
        user_agent: String,
        #[arg(long, default_value_t = 100)]
        delay_ms: u64,
        #[arg(long, default_value_t = 1)]
        concurrency: usize,
        #[arg(long, default_value_t = 10_000)]
        max_pages: usize,
        #[arg(long, default_value_t = 1800)]
        timeout_seconds: u64,
        /// Explicitly permit loopback/private addresses for local sites.
        #[arg(long)]
        allow_private_networks: bool,
    },
    /// Print score and URL, in descending rank order.
    Query {
        query: String,
        #[arg(long, default_value_t = 40)]
        limit: usize,
    },
}

#[tokio::main]
async fn main() -> spatie_site_search::Result<()> {
    let cli = Cli::parse();
    let manager = DatabaseManager::new(&Database::default(), ".");
    let connection = manager.connect(ConnectionConfig::new(cli.database_url))?;
    let search = SiteSearch::new(connection, &cli.index)?;
    match cli.command {
        Command::Crawl {
            url,
            ignore_url,
            ignore_selector,
            do_not_crawl,
            no_index_header,
            strip_title_suffix,
            user_agent,
            delay_ms,
            concurrency,
            max_pages,
            timeout_seconds,
            allow_private_networks,
        } => {
            let config = SearchConfig::new(&url)?
                .ignore_urls(ignore_url)?
                .ignore_selectors(ignore_selector)?
                .do_not_crawl(do_not_crawl)?
                .no_index_headers(no_index_header)?
                .strip_title_suffixes(strip_title_suffix);
            let fetcher = HttpFetcher::builder()
                .allow_private_networks(allow_private_networks)
                .build()?;
            search.migrate().await?;
            let count = search
                .crawl(config, |c| {
                    c.fetcher(fetcher)
                        .user_agent(&user_agent)
                        .delay(Duration::from_millis(delay_ms))
                        .concurrency(concurrency)
                        .max_pages(max_pages)
                        .time_limit(Duration::from_secs(timeout_seconds))
                })
                .await?;
            println!("Indexed {count} pages");
        }
        Command::Query { query, limit } => {
            for hit in search.query(&query, limit).await? {
                println!("{}\t{}", hit.score, hit.url);
            }
        }
    }
    Ok(())
}
