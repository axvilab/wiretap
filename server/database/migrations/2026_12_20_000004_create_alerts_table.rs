use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("alerts", |table| {
            table.id();
            table.foreign_id("site_id").nullable().constrained().cascade_on_delete();
            table.string("kind").nullable();
            table.foreign_id("channel_id").constrained().cascade_on_delete();
            table.timestamps();
        })
        .await
}
