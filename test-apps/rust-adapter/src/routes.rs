use std::time::Duration;

use laravel::db;
use laravel::http::client;
use laravel::mail::{self, Message};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use laravel::view::{data, view};
use wiretap_laravel::wiretap;

use crate::jobs::ShipOrder;

pub fn routes(route: &mut Router) {
    route.get("/orders", orders);
    route.get("/error", error);
    route.post("/validate", validate);
    route.get("/outgoing", outgoing);
    route.post("/mail", send_mail);
    route.get("/welcome", welcome);
    route.post("/secrets", secrets);
    route.get("/chain", chain);
}

/// Reads the orders one by one, as an N+1 loop does, caches the count, and queues a job to ship
/// the first.
async fn orders() -> laravel::Result<String> {
    let count = laravel::cache::remember("orders:count", Duration::from_secs(60), async || {
        Ok(db::query!("SELECT COUNT(*) FROM orders")
            .scalar::<i64>()
            .await?
            .unwrap_or(0))
    })
    .await?;
    for id in 1..=count {
        db::query!("SELECT id, total FROM orders WHERE id = {id}")
            .select_one()
            .await?;
    }
    wiretap!(count, "order count");
    tracing::info!(count, api_token = "e2e-log-token", "Listed the orders");
    ShipOrder { order_id: 1 }.dispatch().await?;

    Ok(format!("{count} orders"))
}

async fn error() -> laravel::Result<String> {
    Err(laravel::Error::msg("Test exception"))
}

async fn validate() -> laravel::Result<String> {
    Err(InvalidInput::new().with("total", "The total must be positive.").into())
}

/// Calls Wiretap's own health check, or `OUTGOING_URL`, an outgoing request.
async fn outgoing() -> laravel::Result<String> {
    let url = std::env::var("OUTGOING_URL").unwrap_or_else(|_| "http://127.0.0.1:8080/up".to_owned());
    let response = client::get(&url).await?;

    Ok(format!("{}", response.status()))
}

/// One request through PHP, Rust and Go: called by the PHP test app, calls `CHAIN_NEXT_URL`, the
/// Laravel Go test app's orders.
async fn chain() -> laravel::Result<String> {
    let count = db::query!("SELECT COUNT(*) FROM orders")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let url = std::env::var("CHAIN_NEXT_URL").unwrap_or_else(|_| "http://127.0.0.1:8002/api/orders".to_owned());
    let response = client::get(&url).await?;

    Ok(format!("{count} orders, next {}", response.status()))
}

async fn send_mail() -> laravel::Result<&'static str> {
    mail::to("customer@example.com")
        .send(Message::new().subject("Wiretap e2e").text("Your order has shipped."))
        .await?;

    Ok("sent")
}

async fn welcome() -> impl IntoResponse {
    view("welcome", data! { name => "Wiretap" })
}

async fn secrets() -> &'static str {
    "ok"
}
