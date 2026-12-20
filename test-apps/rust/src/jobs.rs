use laravel::db;
use laravel::queue::{Queueable, job};

#[derive(Queueable)]
pub struct ShipOrder {
    pub order_id: i64,
}

#[job]
impl ShipOrder {
    async fn handle(self) -> laravel::Result<()> {
        let order_id = self.order_id;
        db::query!("UPDATE orders SET shipped = 1 WHERE id = {order_id}")
            .update()
            .await?;

        Ok(())
    }
}
