use crate::{
    Config, Profiles, SearchManager, commands,
    jobs::{CrawlDispatcher, CrawlSiteJob},
};
use laravel::{db::DatabaseManager, foundation::ServiceProvider, queue::Job};
use spatie_package_tools::Package;

/// Register config, native migrations, services and commands. Migrations are
/// registered only; installation and crawling never run during application boot.
pub fn service_provider() -> impl ServiceProvider {
    service_provider_with_job::<CrawlSiteJob>()
}

/// Select an application's own native crawl job, including its queue options.
/// Native application bindings can also replace `CrawlDispatcher` or `Profiles`.
pub fn service_provider_with_job<J: Job + From<i64>>() -> impl ServiceProvider {
    Package::new("site-search")
        .config(|config, env| {
            config.set(Config::from_env(env));
        })
        .migrations(laravel::db::migrations!("src/migrations"))
        .command::<commands::CreateIndex>()
        .command::<commands::List>()
        .command::<commands::Search>()
        .register(|app| {
            if app.config().section::<Config>().register_crawl_command {
                app.commands().add::<commands::Crawl>();
            }
            app.instance(Profiles::default());
            app.instance(CrawlDispatcher::new::<J>(app.config().section::<Config>()));
            app.singleton(|app| async move {
                Ok(SearchManager::new(
                    app.config().section::<Config>().clone(),
                    app.resolve::<Profiles>().await?,
                    app.resolve::<DatabaseManager>().await?,
                ))
            });
        })
}
