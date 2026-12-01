//! Native queue jobs and an application-replaceable dispatch binding.
use crate::{Config, SearchManager};
use laravel::{
    container::Inject,
    queue::{self, Job, Queueable},
};
use std::{future::Future, pin::Pin, sync::Arc};

/// Reload and crawl a saved index by database ID.
#[derive(Debug, Queueable)]
pub struct CrawlSiteJob {
    /// Saved index ID, not a serialized connection or stale model snapshot.
    pub config_id: i64,
}
impl From<i64> for CrawlSiteJob {
    fn from(config_id: i64) -> Self {
        Self { config_id }
    }
}
#[queue::job(name = "site-search:crawl", timeout = 35.minutes(), tries = 1)]
impl CrawlSiteJob {
    async fn handle(self, search: Inject<SearchManager>) -> laravel::Result<()> {
        search.crawl(self.config_id).await?;
        Ok(())
    }
}

type Dispatch =
    dyn Fn(i64, bool) -> Pin<Box<dyn Future<Output = laravel::Result<()>> + Send>> + Send + Sync;

/// Container extension point selecting a real native job type. The framework
/// still owns serialization, options, worker execution and queue fakes.
#[derive(Clone)]
pub struct CrawlDispatcher(Arc<Dispatch>);
impl std::fmt::Debug for CrawlDispatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrawlDispatcher").finish_non_exhaustive()
    }
}
impl CrawlDispatcher {
    /// Select a custom native job with `From<i64>` for the saved config ID.
    /// Explicit typed queue settings override the job's defaults, when present.
    pub fn new<J: Job + From<i64>>(config: &Config) -> Self {
        let queue = config.queue.clone();
        let connection = config.queue_connection.clone();
        Self(Arc::new(move |id, sync| {
            let queue = queue.clone();
            let connection = connection.clone();
            Box::pin(async move {
                if sync {
                    queue::dispatch_sync(J::from(id)).await?;
                } else {
                    let mut pending = queue::dispatch(J::from(id));
                    if let Some(queue) = queue {
                        pending = pending.on_queue(queue);
                    }
                    if let Some(connection) = connection {
                        pending = pending.on_connection(connection);
                    }
                    pending.await?;
                }
                Ok(())
            })
        }))
    }
    /// Dispatch through the selected native job, or run it synchronously.
    ///
    /// # Errors
    /// Propagates queue errors, or job errors when running synchronously.
    pub async fn dispatch(&self, id: i64, sync: bool) -> laravel::Result<()> {
        (self.0)(id, sync).await
    }
}
