use laravel_duckdb as duck;

pub async fn migrate(tx: &mut duck::Transaction) -> laravel::Result<()> {
    duck::query!(
        tx,
        "CREATE TABLE traces (
            trace_id VARCHAR NOT NULL,
            span_id VARCHAR NOT NULL,
            parent_span_id VARCHAR,
            kind VARCHAR NOT NULL,
            service VARCHAR,
            language VARCHAR,
            name VARCHAR NOT NULL,
            method VARCHAR,
            path VARCHAR,
            status INTEGER,
            started_at TIMESTAMPTZ NOT NULL,
            duration_ms DOUBLE NOT NULL,
            user_id VARCHAR,
            error VARCHAR,
            n_plus_one BOOLEAN NOT NULL DEFAULT false,
            slow_queries INTEGER NOT NULL DEFAULT 0,
            duplicate_queries INTEGER NOT NULL DEFAULT 0,
            attributes JSON
        )"
    )
    .statement()
    .await?;

    Ok(())
}
