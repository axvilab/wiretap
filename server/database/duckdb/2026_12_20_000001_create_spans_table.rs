use laravel_duckdb as duck;

pub async fn migrate(tx: &mut duck::Transaction) -> laravel::Result<()> {
    duck::query!(
        tx,
        "CREATE TABLE spans (
            trace_id VARCHAR NOT NULL,
            span_id VARCHAR NOT NULL,
            parent_span_id VARCHAR,
            kind VARCHAR NOT NULL,
            name VARCHAR NOT NULL,
            started_at TIMESTAMPTZ NOT NULL,
            duration_ms DOUBLE NOT NULL,
            status VARCHAR NOT NULL,
            fingerprint VARCHAR,
            location VARCHAR,
            attributes JSON
        )"
    )
    .statement()
    .await?;

    Ok(())
}
