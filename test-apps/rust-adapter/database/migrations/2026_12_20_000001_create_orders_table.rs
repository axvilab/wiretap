use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("orders", |table| {
            table.id();
            table.integer("total");
            table.boolean("shipped").default(false);
        })
        .await?;
    for total in [10, 20, 30, 40, 50] {
        db::query!(tx, "INSERT INTO orders (total) VALUES ({total})").insert().await?;
    }

    Ok(())
}
