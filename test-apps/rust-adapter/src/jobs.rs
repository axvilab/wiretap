use laravel::db;
use laravel::queue::{Queueable, job};
use wiretap_laravel::wiretap;

#[derive(Queueable)]
pub struct ShipOrder {
    pub order_id: i64,
}

#[job]
impl ShipOrder {
    async fn handle(self) -> laravel::Result<()> {
        let order_id = wiretap!(self.order_id, "order to ship");
        db::query!("UPDATE orders SET shipped = 1 WHERE id = {order_id}")
            .update()
            .await?;

        Ok(())
    }
}
