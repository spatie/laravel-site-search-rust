use crate::{
    Config, Profiles, SearchManager, commands,
    jobs::{CrawlDispatcher, CrawlSiteJob},
};
use laravel::{db::DatabaseManager, queue::Job};
use spatie_package_tools::Package;

/// Register config, native migrations, services and commands. Migrations are
/// registered only; installation and crawling never run during application boot.
/// Call `.without_migrations()` when the application owns the schema.
pub fn service_provider() -> Package<Config> {
    service_provider_with_job::<CrawlSiteJob>()
}

/// Select an application's own native crawl job, including its queue options.
/// Native application bindings can also replace `CrawlDispatcher` or `Profiles`.
/// Call `.without_migrations()` when the application owns the schema.
pub fn service_provider_with_job<J: Job + From<i64>>() -> Package<Config> {
    Package::<Config>::new("site-search")
        .config(|config, env| {
            config.set(Config::from_env(env));
        })
        .migrations(spatie_package_tools::migrations!("src/migrations"))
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
