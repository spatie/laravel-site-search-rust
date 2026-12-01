//! Native commands installed by the package provider.
use crate::{SearchManager, jobs::CrawlDispatcher, models::SiteSearchConfig};
use laravel::{
    console::{Console, clap},
    container::Inject,
};

/// Save an enabled index; crawling is a separate explicit operation.
#[derive(Debug, clap::Parser)]
#[command(name = "site-search:create-index")]
pub struct CreateIndex {
    /// Unique index name.
    pub name: String,
    /// URL to crawl.
    pub url: String,
}
#[laravel::console::command]
impl CreateIndex {
    async fn handle(self, console: &mut Console) -> laravel::Result<()> {
        SiteSearchConfig::create_index(&self.name, &self.url).await?;
        console.line("Index created. Run site-search:crawl to fill it.");
        Ok(())
    }
}

/// Dispatch the configured native job for every enabled saved index.
#[derive(Debug, clap::Parser)]
#[command(name = "site-search:crawl")]
pub struct Crawl {
    /// Run each selected job inline instead of queuing it.
    #[arg(long)]
    pub sync: bool,
}
#[laravel::console::command]
impl Crawl {
    async fn handle(
        self,
        jobs: Inject<CrawlDispatcher>,
        console: &mut Console,
    ) -> laravel::Result<()> {
        for config in SiteSearchConfig::query()
            .filter(SiteSearchConfig::enabled.eq(true))
            .order_by(SiteSearchConfig::id)
            .get()
            .await?
        {
            jobs.dispatch(config.id, self.sync).await?;
            console.line(format!("Dispatched {}", config.name));
        }
        Ok(())
    }
}

/// List saved indexes and latest crawl outcomes.
#[derive(Debug, clap::Parser)]
#[command(name = "site-search:list")]
pub struct List;
#[laravel::console::command]
impl List {
    async fn handle(self, console: &mut Console) -> laravel::Result<()> {
        for config in SiteSearchConfig::query()
            .order_by(SiteSearchConfig::id)
            .get()
            .await?
        {
            console.line(format!(
                "{}\t{}\tindexed={} found={} failed={}\t{}",
                config.name,
                config.crawl_url,
                config.number_of_urls_indexed,
                config.urls_found,
                config.urls_failed,
                config
                    .finish_reason
                    .as_deref()
                    .unwrap_or("waiting on first crawl")
            ));
        }
        Ok(())
    }
}

/// Query a saved index and print ranked page URLs.
#[derive(Debug, clap::Parser)]
#[command(name = "site-search:search")]
pub struct Search {
    /// Saved index name.
    pub index: String,
    /// Search text.
    pub query: String,
    /// Maximum number of results.
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    /// Skip the first matching pages.
    #[arg(long, default_value_t = 0)]
    pub offset: usize,
}
#[laravel::console::command]
impl Search {
    async fn handle(
        self,
        search: Inject<SearchManager>,
        console: &mut Console,
    ) -> laravel::Result<()> {
        for hit in search
            .search(
                &self.index,
                &self.query,
                self.limit,
                self.offset,
                &Default::default(),
            )
            .await?
            .hits
        {
            console.line(format!("{}\t{}", hit.score, hit.url));
        }
        Ok(())
    }
}
