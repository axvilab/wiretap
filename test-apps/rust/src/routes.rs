use laravel::db;
use laravel::prelude::*;

use crate::jobs::ShipOrder;

pub fn routes(route: &mut Router) {
    route.get("/orders", orders);
}

/// Reads the orders one by one, as an N+1 loop does, and queues a job to ship the first.
async fn orders() -> laravel::Result<String> {
    let count = db::query!("SELECT COUNT(*) FROM orders")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    for id in 1..=count {
        db::query!("SELECT id, total FROM orders WHERE id = {id}")
            .select_one()
            .await?;
    }
    ShipOrder { order_id: 1 }.dispatch().await?;

    Ok(format!("{count} orders"))
}
