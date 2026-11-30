use laravel::db::AnyConnection;

pub async fn migrate(connection: &AnyConnection) -> laravel::Result<()> {
    connection.schema().create("site_search_configs", |table| {
        table.id();
        table.string("name").unique();
        table.text("crawl_url");
        table.boolean("enabled");
        table.string("driver").nullable();
        table.string("profile").nullable();
        table.text("extra");
        table.big_integer("number_of_urls_indexed");
        table.big_integer("urls_found");
        table.big_integer("urls_failed");
        table.timestamp("crawling_started_at").nullable();
        table.timestamp("crawling_ended_at").nullable();
        table.text("finish_reason").nullable();
    }).await?;
    crate::drivers::DatabaseDriver::new(connection.clone()).migrate().await?;
    Ok(())
}
