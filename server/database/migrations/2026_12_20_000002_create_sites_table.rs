use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("sites", |table| {
            table.id();
            table.string("name");
            table.string("url").length(2048).nullable();
            table.boolean("uptime").default(false);
            table.boolean("certificate").default(false);
            table.boolean("domain").default(false);
            table.boolean("heartbeat").default(false);
            table.integer("interval_seconds").default(60);
            table.integer("timeout_seconds").default(10);
            table.integer("expected_status").nullable();
            table.string("keyword").nullable();
            table.integer("confirm_checks").default(2);
            table.string("heartbeat_token").unique();
            table.integer("heartbeat_interval_seconds").default(3600);
            table.integer("heartbeat_grace_seconds").default(300);
            table.timestamps();
        })
        .await
}
