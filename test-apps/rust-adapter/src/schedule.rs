use laravel::db;
use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.call(count_orders).every_minute();
}

async fn count_orders() -> laravel::Result<()> {
    let total = db::query!("SELECT COUNT(*) FROM orders").scalar::<i64>().await?;
    tracing::info!(total, "Counted the orders");

    Ok(())
}
