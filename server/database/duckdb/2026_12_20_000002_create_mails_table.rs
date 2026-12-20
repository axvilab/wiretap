use laravel_duckdb as duck;

pub async fn migrate(tx: &mut duck::Transaction) -> laravel::Result<()> {
    duck::query!(
        tx,
        r#"CREATE TABLE mails (
            trace_id VARCHAR,
            "from" VARCHAR NOT NULL,
            "to" JSON NOT NULL,
            subject VARCHAR NOT NULL,
            html VARCHAR,
            text VARCHAR,
            attachments JSON,
            sent_at TIMESTAMPTZ NOT NULL
        )"#
    )
    .statement()
    .await?;

    Ok(())
}
