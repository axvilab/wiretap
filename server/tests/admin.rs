use app::admin::channels::Channels;
use app::admin::sign_in::{self, EMAIL};
use app::admin::sites::Sites;
use app::http::handlers::channels::ChannelInput;
use app::http::handlers::sites::SiteInput;
use app::ingest::{Format, Item, buffer};
use app::models::{Channel, ChannelKind, Site, User};
use laravel::hash;
use laravel::testing::prelude::*;
use navis::testing::PanelTesting;
use serde_json::json;

const BOT_TOKEN: &str = "123456:ABCDEFGHIJKLMNOPQRSTwxyz";
const TRACE_ID: &str = "4bf92f3577b34da6a3ce929d0e0e4736";

fn with_password() -> Application {
    app_with(&[("WIRETAP_PASSWORD", "secret")])
}

fn panel_app() -> Application {
    app_with(&[])
}

fn app_with(envs: &[(&str, &str)]) -> Application {
    let spool = tempfile::tempdir().unwrap().keep();
    let mut builder = app::testing::configure().with_env("WIRETAP_SPOOL_PATH", spool.to_string_lossy().into_owned());
    for (name, value) in envs {
        builder = builder.with_env(*name, *value);
    }
    builder.create()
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

#[laravel::test(app = with_password)]
async fn the_password_signs_the_admin_in_and_the_api_keeps_its_bearer(app: Application) {
    sign_in::prepare().await.unwrap();
    let admin = User::query()
        .filter(User::email.eq(EMAIL))
        .first()
        .await
        .unwrap()
        .unwrap();
    assert!(hash::check("secret", &admin.password.0).await);

    // Again with the same password: the hash stays, so no one is signed out.
    sign_in::prepare().await.unwrap();
    let again = User::query()
        .filter(User::email.eq(EMAIL))
        .first()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(again.password.0, admin.password.0);

    app.get("/admin").await.assert_redirect_contains("/admin/login");
    app.get("/").await.assert_redirect_to("/admin");
    app.post("/admin/login")
        .form(json!({ "email": EMAIL, "password": "wrong" }))
        .await
        .assert_guest();
    app.post("/admin/login")
        .form(json!({ "email": EMAIL, "password": "secret" }))
        .await
        .assert_authenticated();

    app.get("/api/sites").await.assert_status(401);
    app.get("/api/sites").token("secret").await.assert_ok();
}

#[laravel::test(app = panel_app)]
async fn without_a_password_the_first_start_makes_one_up(_app: Application) {
    sign_in::prepare().await.unwrap();
    let admin = User::query()
        .filter(User::email.eq(EMAIL))
        .first()
        .await
        .unwrap()
        .unwrap();
    assert!(!hash::check("", &admin.password.0).await);
}

#[laravel::test(app = panel_app)]
async fn a_site_is_made_through_the_api_rules(app: Application) {
    let panel = app.panel_as(&admin().await);

    panel
        .create::<Sites>()
        .fill(SiteInput::name, "Shop")
        .fill(SiteInput::url, "http://shop.example.com/")
        .fill(SiteInput::certificate, true)
        .await
        .assert_invalid(&["certificate"]);
    panel
        .create::<Sites>()
        .fill(SiteInput::name, "Shop")
        .fill(SiteInput::url, "not a url")
        .await
        .assert_invalid(&["url"]);
    panel
        .create::<Sites>()
        .fill(SiteInput::name, "Shop")
        .fill(SiteInput::url, "https://shop.example.com/")
        .await
        .assert_saved();

    let site = Site::query().first().await.unwrap().unwrap();
    assert_eq!(site.heartbeat_token.len(), 32);
    assert!(site.uptime);
    assert_eq!(site.interval_seconds, 60);
    panel
        .record::<Sites>(&site)
        .await
        .assert_ok()
        .assert_see("Uptime, 24 hours");
}

#[laravel::test(app = panel_app)]
async fn a_channel_secret_is_written_and_never_shown(app: Application) {
    let panel = app.panel_as(&admin().await);

    panel
        .create::<Channels>()
        .fill(ChannelInput::name, "Team")
        .fill(ChannelInput::kind, ChannelKind::Telegram)
        .fill(ChannelInput::chat_id, "-100123")
        .await
        .assert_invalid(&["token"]);
    // As the browser sends it: the panel's test client leaves password boxes out.
    let admin = admin().await;
    app.post("/admin/channels")
        .acting_as(&admin)
        .form(json!({ "name": "Team", "kind": "telegram", "token": BOT_TOKEN, "chat_id": "-100123" }))
        .await
        .assert_redirect_to("/admin/channels");
    let channel = Channel::query().first().await.unwrap().unwrap();
    assert_eq!(channel.token.as_deref(), Some(BOT_TOKEN));

    panel
        .list::<Channels>()
        .await
        .assert_shows([&channel])
        .assert_see("-100123")
        .assert_dont_see(BOT_TOKEN);
    panel
        .record::<Channels>(&channel)
        .await
        .assert_ok()
        .assert_see("****wxyz")
        .assert_dont_see(BOT_TOKEN);
    let form = app
        .get(format!("/admin/channels/{}/edit", channel.id))
        .acting_as(&admin)
        .await;
    form.assert_ok().assert_dont_see(BOT_TOKEN);

    // Left empty, the token stays.
    panel
        .edit::<Channels>(&channel)
        .fill(ChannelInput::name, "Ops")
        .await
        .assert_saved();
    let channel = Channel::find(channel.id).await.unwrap().unwrap();
    assert_eq!(channel.name, "Ops");
    assert_eq!(channel.token.as_deref(), Some(BOT_TOKEN));
}

async fn ingest(payload: serde_json::Value) {
    buffer()
        .await
        .unwrap()
        .accept(Item {
            format: Format::Wiretap,
            body: payload.to_string().into_bytes(),
        })
        .await;
}

#[laravel::test(app = panel_app)]
async fn a_trace_shows_its_spans_and_the_one_picked(app: Application) {
    let at = 1_734_700_000.0;
    let products: Vec<_> = (0..6)
        .map(|n| {
            json!({"trace_id": TRACE_ID, "span_id": format!("q{n}"), "parent_span_id": "root", "kind": "query",
                   "name": format!("select * from products where id = {n}"), "started_at": at + 0.01 + f64::from(n) / 1000.0,
                   "duration_ms": 2.0, "location": "app/Http/Controllers/OrderController.php:23",
                   "attributes": {"bindings": [n]}})
        })
        .collect();
    let mut spans = products;
    spans.push(
        json!({"trace_id": TRACE_ID, "span_id": "boom", "parent_span_id": "root", "kind": "exception",
                      "name": "RuntimeException", "started_at": at + 0.05, "status": "error",
                      "attributes": {"message": "Out of stock", "trace": "#0 app/Stock.php(9): take()"}}),
    );
    ingest(json!({"v": 2, "resource": {"service": "shop", "language": "php"},
        "traces": [{"trace_id": TRACE_ID, "span_id": "root", "kind": "request", "name": "OrderController@show",
                    "method": "GET", "path": "/orders/42", "status": 500, "started_at": at, "duration_ms": 80.0,
                    "error": "RuntimeException: Out of stock"}],
        "spans": spans}))
    .await;
    app.tick("wiretap-drain").await.unwrap();
    let admin = admin().await;

    let page = app.get(format!("/admin/trace?id={TRACE_ID}")).acting_as(&admin).await;
    page.assert_ok()
        .assert_see("GET /orders/42")
        .assert_see("N+1 ×6")
        .assert_see("RuntimeException: Out of stock")
        // The exception is picked first, with its stack.
        .assert_see("#0 app/Stock.php(9): take()");

    let picked = app
        .get(format!("/admin/trace?id={TRACE_ID}&span=q0"))
        .acting_as(&admin)
        .await;
    picked
        .assert_ok()
        .assert_see("app/Http/Controllers/OrderController.php:23")
        .assert_see("Together");

    app.get("/admin/trace?id=nothing")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("No trace has this id");
    app.get(format!("/admin/trace?id={TRACE_ID}"))
        .await
        .assert_redirect_contains("/admin/login");
}

#[laravel::test(app = panel_app)]
async fn a_mail_shows_its_html_in_a_sandbox(app: Application) {
    ingest(json!({"v": 2, "mails": [{"trace_id": TRACE_ID, "from": "shop@example.com", "to": ["ann@example.com"],
        "subject": "Your order", "html": "<p>Thanks!</p><script>alert(1)</script><img src=\"https://tracker.example/p.png\">",
        "text": "Thanks, plain.", "attachments": [], "sent_at": 1_734_700_000.0}]}))
    .await;
    app.tick("wiretap-drain").await.unwrap();
    let admin = admin().await;

    let list = app.get("/admin/mails").acting_as(&admin).await;
    list.assert_ok().assert_see("Your order").assert_see("ann@example.com");
    let id = app.get("/api/mails").await.json()[0]["id"].as_str().unwrap().to_owned();

    let page = app.get(format!("/admin/mails?id={id}")).acting_as(&admin).await;
    page.assert_ok()
        .assert_see("Your order")
        .assert_see("Thanks, plain.")
        .assert_see_html(r#"sandbox="allow-popups allow-popups-to-escape-sandbox""#)
        .assert_see(&format!("/admin/trace?id={TRACE_ID}"));
    let html = page.text();
    // The mail is data inside the frame's srcdoc, never markup of the page.
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(
        html.contains("img-src data:"),
        "pictures from other sites stay out by default"
    );

    // Its files are for those signed in.
    app.get(format!("/mail-files/{id}/raw")).await.assert_status(401);
}
