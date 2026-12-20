use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("check_states", |table| {
            table.id();
            table.foreign_id("site_id").constrained().cascade_on_delete();
            table.string("kind");
            table.boolean("down").default(false);
            table.integer("streak").default(0);
            table.timestamp("streak_since").nullable();
            table.timestamp("down_since").nullable();
            table.integer("warned_days").nullable();
            table.timestamp("expires_at").nullable();
            table.timestamp("beat_at").nullable();
            table.timestamp("checked_at").nullable();
            table.string("detail").length(1000).nullable();
            table.timestamps();
            table.unique(["site_id", "kind"]);
        })
        .await
}
