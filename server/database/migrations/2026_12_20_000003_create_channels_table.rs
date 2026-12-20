use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("channels", |table| {
            table.id();
            table.string("name");
            table.string("kind");
            table.string("token").nullable();
            table.string("chat_id").nullable();
            table.string("webhook_url").length(2048).nullable();
            table.timestamps();
        })
        .await
}
