//! The lists, Performance and the home page over a few seeded traces.

use app::admin::performance::{hot_spots, steps};
use app::admin::period::Period;
use app::admin::sign_in::{self, EMAIL};
use app::ingest::{Format, Item, buffer};
use app::models::User;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const ORDER: &str = "0af7651916cd43dd8448eb211c80319c";
const CHECKOUT: &str = "1bf7651916cd43dd8448eb211c80319c";
const PRODUCTS: &str = "2cf7651916cd43dd8448eb211c80319c";
const JOBS: &str = "3df7651916cd43dd8448eb211c80319c";
const COMMANDS: &str = "4ef7651916cd43dd8448eb211c80319c";
const OLD: &str = "5ff7651916cd43dd8448eb211c80319c";
const UUID: &str = "9b2f1c3e-4a5b-4c6d-8e7f-0123456789ab";

fn panel_app() -> Application {
    let spool = tempfile::tempdir().unwrap().keep();
    app::testing::configure()
        .with_env("WIRETAP_SPOOL_PATH", spool.to_string_lossy().into_owned())
        .create()
}

async fn admin() -> User {
    sign_in::prepare().await.unwrap();
    User::query()
        .filter(User::email.eq(EMAIL))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn ingest(app: &Application, payload: Value) {
    buffer()
        .await
        .unwrap()
        .accept(Item {
            format: Format::Wiretap,
            body: payload.to_string().into_bytes(),
        })
        .await;
    app.tick("wiretap-drain").await.unwrap();
}

/// An order page with an N+1 loop, a checkout that failed, a quick list with a warning in its
/// log, two jobs, a command and a task, and a request from three days ago.
async fn seed(app: &Application) {
    let now = laravel::now().timestamp().as_millisecond() as f64 / 1000.0;
    let at = now - 600.0;
    let mut spans: Vec<Value> = (0..6)
        .map(|n| {
            json!({"trace_id": ORDER, "span_id": format!("q{n}"), "parent_span_id": "root", "kind": "query",
                   "name": format!("select * from products where id = {n}"),
                   "started_at": at + 0.01 + f64::from(n) / 1000.0, "duration_ms": 2.0 + f64::from(n),
                   "location": "app/Http/Controllers/OrderController.php:23"})
        })
        .collect();
    spans.push(
        json!({"trace_id": CHECKOUT, "span_id": "boom", "parent_span_id": "root", "kind": "exception",
        "name": "QueryException", "started_at": at + 60.5, "status": "error",
        "location": "app/Services/Stock.php:88", "attributes": {"message": "Deadlock found when trying to get lock"}}),
    );
    spans.push(
        json!({"trace_id": PRODUCTS, "span_id": "log1", "parent_span_id": "root", "kind": "log",
        "name": "Stock is low for SKU 7", "started_at": at + 120.01, "attributes": {"level": "warning"}}),
    );
    spans.push(
        json!({"trace_id": PRODUCTS, "span_id": "log2", "parent_span_id": "root", "kind": "log",
        "name": "Listed the products", "started_at": at + 120.02, "attributes": {"level": "debug"}}),
    );
    ingest(
        app,
        json!({"v": 2, "resource": {"service": "shop", "language": "php"},
        "traces": [
            {"trace_id": ORDER, "span_id": "root", "kind": "request", "name": "GET /orders/{id}",
             "method": "GET", "path": "/orders/42", "status": 200, "started_at": at, "duration_ms": 486.0,
             "user_id": "17"},
            {"trace_id": CHECKOUT, "span_id": "root", "kind": "request", "name": "POST /checkout",
             "method": "POST", "path": "/checkout", "status": 500, "started_at": at + 60.0, "duration_ms": 1200.0,
             "error": "QueryException: Deadlock found when trying to get lock"},
            {"trace_id": PRODUCTS, "span_id": "root", "kind": "request", "name": "GET /products",
             "method": "GET", "path": "/products", "status": 200, "started_at": at + 120.0, "duration_ms": 40.0},
            {"trace_id": JOBS, "span_id": "job1", "kind": "job", "name": "App\\Jobs\\SendInvoice",
             "started_at": at + 180.0, "duration_ms": 5.0, "error": "RuntimeException: mail server down",
             "attributes": {"job_uuid": UUID, "job_status": "failed", "queue": "mail", "attempt": 3}},
            {"trace_id": COMMANDS, "span_id": "cmd1", "kind": "command", "name": "inspire",
             "status": 0, "started_at": at + 240.0, "duration_ms": 12.0},
            {"trace_id": COMMANDS, "span_id": "task1", "kind": "schedule", "name": "reports:send",
             "status": 1, "started_at": at + 300.0, "duration_ms": 30.0, "error": "Reports server refused"},
            {"trace_id": OLD, "span_id": "root", "kind": "request", "name": "GET /archive",
             "method": "GET", "path": "/archive", "status": 200, "started_at": now - 3.0 * 86_400.0,
             "duration_ms": 30.0}
        ],
        "spans": spans}),
    )
    .await;
    ingest(
        app,
        json!({"v": 2, "resource": {"service": "worker", "language": "rust"},
        "traces": [{"trace_id": JOBS, "span_id": "job2", "kind": "job", "name": "SyncStock",
            "started_at": at + 200.0, "duration_ms": 310.0, "attributes": {"job_status": "succeeded", "attempt": 1}}]}),
    )
    .await;
}

#[laravel::test(app = panel_app)]
async fn requests_list_with_tabs_and_search(app: Application) {
    seed(&app).await;
    let admin = admin().await;

    app.get("/requests")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("/orders/42")
        .assert_see("/checkout")
        .assert_see("/archive")
        .assert_see("N+1")
        .assert_see(&format!("/traces/{ORDER}?span=root"))
        // The method and the status say by their colour what they are.
        .assert_see(r#"data-color="success">GET</span>"#)
        .assert_see(r#"data-color="warning">POST</span>"#)
        .assert_see(r#"data-color="success">200</span>"#)
        .assert_see(r#"data-color="danger">500</span>"#);
    app.get("/requests?tab=errors")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("/checkout")
        .assert_dont_see("/orders/42");
    app.get("/requests?tab=slow")
        .acting_as(&admin)
        .await
        .assert_see("/checkout")
        .assert_dont_see("/products");
    app.get("/requests?search=orders")
        .acting_as(&admin)
        .await
        .assert_see("/orders/42")
        .assert_dont_see("/checkout");
    app.get(format!("/requests?search={CHECKOUT}"))
        .acting_as(&admin)
        .await
        .assert_see("/checkout")
        .assert_dont_see("/orders/42");
    app.get("/requests").await.assert_redirect_contains("/login");
}

#[laravel::test(app = panel_app)]
async fn jobs_list_offers_a_retry_of_a_failed_php_job(app: Application) {
    seed(&app).await;
    let admin = admin().await;

    app.get("/jobs")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("App\\Jobs\\SendInvoice")
        .assert_see("SyncStock")
        // Only an attempt after the first stands out.
        .assert_see(r#"data-color="warning">3</span>"#)
        .assert_see(r#"<span class="nv-cell-text">1</span>"#);
    let failed = app.get("/jobs?tab=failed").acting_as(&admin).await;
    failed
        .assert_ok()
        .assert_see("App\\Jobs\\SendInvoice")
        .assert_dont_see("SyncStock")
        .assert_see("Retry…")
        .assert_see(&format!("/traces/{JOBS}?span=job1&amp;retry=job1"));
}

#[laravel::test(app = panel_app)]
async fn commands_and_tasks_list(app: Application) {
    seed(&app).await;
    let admin = admin().await;

    app.get("/commands")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("inspire")
        .assert_see("reports:send")
        // An exit code other than 0 stands out.
        .assert_see(r#"data-color="gray">0</span>"#)
        .assert_see(r#"data-color="danger">1</span>"#);
    app.get("/commands?tab=failed")
        .acting_as(&admin)
        .await
        .assert_see("reports:send")
        .assert_dont_see("inspire");
}

#[laravel::test(app = panel_app)]
async fn exceptions_are_grouped_and_open_the_latest_trace(app: Application) {
    seed(&app).await;
    let admin = admin().await;

    app.get("/exceptions")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("QueryException")
        .assert_see("Deadlock found when trying to get lock")
        // A trace with an error and no exception span is a group of its own.
        .assert_see("RuntimeException")
        .assert_see("Reports server refused")
        .assert_see(&format!("/traces/{CHECKOUT}?span=boom"));
}

#[laravel::test(app = panel_app)]
async fn queries_are_grouped_by_their_shape(app: Application) {
    seed(&app).await;
    let admin = admin().await;

    let page = app.get("/queries").acting_as(&admin).await;
    page.assert_ok()
        .assert_see("select * from products where id = ?")
        .assert_see(r#"<span class="nv-code-keyword">select</span>"#)
        .assert_see(r#"data-color="warning">N+1</span>"#)
        .assert_see("app/Http/Controllers/OrderController.php:23")
        // The slowest of the six opens: the last one, 7 ms.
        .assert_see(&format!("/traces/{ORDER}?span=q5"));
}

#[laravel::test(app = panel_app)]
async fn logs_filter_by_level(app: Application) {
    seed(&app).await;
    let admin = admin().await;

    app.get("/logs")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("Stock is low for SKU 7")
        .assert_see("Listed the products");
    app.get("/logs?level=warning")
        .acting_as(&admin)
        .await
        .assert_see("Stock is low for SKU 7")
        .assert_dont_see("Listed the products");
}

#[laravel::test(app = panel_app)]
async fn performance_adds_up_the_period(app: Application) {
    seed(&app).await;
    let admin = admin().await;

    let day = steps(Period::Day).await.unwrap();
    assert_eq!(day.len(), 24);
    assert_eq!(day.iter().map(|step| step.requests).sum::<i64>(), 3);
    assert_eq!(day.iter().map(|step| step.errors).sum::<i64>(), 1);
    let week = steps(Period::Week).await.unwrap();
    assert_eq!(week.iter().map(|step| step.requests).sum::<i64>(), 4);

    let spots = hot_spots(Period::Day.since(), 5).await.unwrap();
    assert_eq!(spots.len(), 1);
    assert_eq!(spots[0].per_trace, 6.0);
    assert_eq!(spots[0].traces, 1);

    app.get("/performance")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("GET /orders/{id}")
        .assert_see("POST /checkout")
        .assert_see("SyncStock")
        .assert_dont_see("GET /archive")
        .assert_see("select * from products where id = ?")
        .assert_see("6 times a run");
    app.get("/performance?period=7d")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("GET /archive");
}

#[laravel::test(app = panel_app)]
async fn home_shows_what_is_wrong(app: Application) {
    seed(&app).await;
    let admin = admin().await;

    app.get("/")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("wrong now")
        .assert_see("QueryException: Deadlock found when trying to get lock")
        .assert_see("App\\Jobs\\SendInvoice")
        .assert_see("Every watched site answers.")
        .assert_see("select * from products where id = ?");
}

#[laravel::test(app = panel_app)]
async fn old_addresses_move_to_the_new_ones(app: Application) {
    seed(&app).await;
    let admin = admin().await;

    app.get(format!("/admin/trace?id={ORDER}&span=q0"))
        .await
        .assert_status(301)
        .assert_redirect_to(format!("/traces/{ORDER}?span=q0"));
    app.get("/admin").await.assert_status(301).assert_redirect_to("/");
    app.get("/admin/mails?id=m-1").await.assert_redirect_to("/mails/m-1");
    app.get("/admin/sites").await.assert_redirect_to("/sites");

    let picked = app.get(format!("/traces/{ORDER}?span=q0")).acting_as(&admin).await;
    picked
        .assert_ok()
        .assert_see("GET /orders/42")
        .assert_see_html(r#"aria-current="true""#);
}
