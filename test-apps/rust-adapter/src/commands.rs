use laravel::console::{Console, command};
use laravel::db;

/// Count the orders that haven't shipped yet.
#[command("orders:report")]
pub async fn report(console: &mut Console) -> laravel::Result<()> {
    let waiting = db::query!("SELECT COUNT(*) FROM orders WHERE shipped = 0")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    tracing::info!(waiting, "Orders report");
    console.info(format!("{waiting} orders wait to ship"));

    Ok(())
}
