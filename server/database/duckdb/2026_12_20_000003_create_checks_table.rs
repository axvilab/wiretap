use laravel_duckdb as duck;

pub async fn migrate(tx: &mut duck::Transaction) -> laravel::Result<()> {
    duck::query!(
        tx,
        "CREATE TABLE checks (
            site_id BIGINT NOT NULL,
            kind VARCHAR NOT NULL,
            checked_at TIMESTAMPTZ NOT NULL,
            ok BOOLEAN NOT NULL,
            duration_ms DOUBLE,
            detail VARCHAR
        )"
    )
    .statement()
    .await?;

    Ok(())
}
