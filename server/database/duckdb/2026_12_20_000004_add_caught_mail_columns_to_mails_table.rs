use laravel_duckdb as duck;

pub async fn migrate(tx: &mut duck::Transaction) -> laravel::Result<()> {
    duck::query!(tx, "ALTER TABLE mails ADD COLUMN id VARCHAR").statement().await?;
    duck::query!(tx, "ALTER TABLE mails ADD COLUMN cc JSON").statement().await?;
    duck::query!(tx, "ALTER TABLE mails ADD COLUMN bcc JSON").statement().await?;
    duck::query!(tx, "ALTER TABLE mails ADD COLUMN headers JSON").statement().await?;
    duck::query!(tx, "ALTER TABLE mails ADD COLUMN size BIGINT").statement().await?;
    duck::query!(tx, "ALTER TABLE mails ADD COLUMN message_id VARCHAR").statement().await?;
    duck::query!(
        tx,
        "UPDATE mails SET id = uuid()::VARCHAR, cc = '[]', bcc = '[]', headers = '[]' WHERE id IS NULL"
    )
    .statement()
    .await?;

    Ok(())
}
