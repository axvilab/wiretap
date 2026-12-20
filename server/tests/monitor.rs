use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};

use app::models::Site;
use app::telemetry::CheckKind;
use axum::extract::State;
use axum::http::StatusCode;
use laravel::http::client::{self, HttpFake, Request};
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use serde_json::{Value, json};

const BOT_TOKEN: &str = "123456:ABCDEFGHIJKLMNOPQRSTUVWXyz";
const SLACK_HOOK: &str = "https://hooks.slack.com/services/T000/B000/secretpart";
const TEAMS_HOOK: &str = "https://example.webhook.office.com/workflows/secretpart";

fn monitor_app() -> Application {
    app::testing::create()
}

/// An HTTP site that answers with the status it holds, and "hello world".
async fn site_stub() -> (SocketAddr, Arc<AtomicU16>) {
    let status = Arc::new(AtomicU16::new(200));
    let router = axum::Router::new()
        .route(
            "/",
            axum::routing::get(|State(status): State<Arc<AtomicU16>>| async move {
                (
                    StatusCode::from_u16(status.load(Ordering::SeqCst)).unwrap(),
                    "hello world",
                )
            }),
        )
        .with_state(status.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    (address, status)
}

async fn create_site(app: &Application, site: Value) -> Value {
    let response = app.post("/api/sites").json(site).await;
    response.assert_created();
    response.json()
}

async fn create_channel(app: &Application, channel: Value) -> i64 {
    let response = app.post("/api/channels").json(channel).await;
    response.assert_created();
    response.json()["id"].as_i64().unwrap()
}

async fn alert_to(app: &Application, channel_id: i64, kind: Option<&str>) {
    app.post("/api/alerts")
        .json(json!({ "channel_id": channel_id, "kind": kind }))
        .await
        .assert_created();
}

/// The texts sent to Telegram, Slack and Teams, in order.
fn texts(http: &HttpFake) -> Vec<String> {
    http.sent()
        .iter()
        .filter_map(|request: &Request| {
            let body: Value = request.json().ok()?;
            body["text"].as_str().map(str::to_owned).or_else(|| {
                let blocks = body["attachments"][0]["content"]["body"].as_array()?;
                Some(
                    blocks
                        .iter()
                        .filter_map(|block| block["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            })
        })
        .collect()
}

async fn site(id: i64) -> Site {
    Site::find(id).await.unwrap().unwrap()
}

#[laravel::test(app = monitor_app)]
async fn a_site_goes_down_after_confirmed_failures_and_comes_back(app: Application) {
    let (address, status) = site_stub().await;
    let http = client::fake()
        .with("api.telegram.org/*", json!({ "ok": true }))
        .allow_stray_requests(["http://127.0.0.1*"]);
    let telegram = create_channel(
        &app,
        json!({ "name": "Team", "kind": "telegram", "token": BOT_TOKEN, "chat_id": "-100123" }),
    )
    .await;
    alert_to(&app, telegram, None).await;
    let site = create_site(
        &app,
        json!({ "name": "Shop", "url": format!("http://{address}/"), "uptime": true, "interval_seconds": 30 }),
    )
    .await;
    let id = site["id"].as_i64().unwrap();
    assert_eq!(site["confirm_checks"], 2);

    status.store(503, Ordering::SeqCst);
    app::monitor::run_due().await.unwrap();
    assert!(texts(&http).is_empty(), "one failure is not an outage yet");

    // Not due again before its interval.
    app.travel(10.seconds());
    app::monitor::run_due().await.unwrap();
    app.travel(30.seconds());
    app::monitor::run_due().await.unwrap();
    assert_eq!(texts(&http), ["Shop is down\n503 Service Unavailable"]);
    http.assert_sent(|request| {
        request.url() == format!("https://api.telegram.org/bot{BOT_TOKEN}/sendMessage")
            && request.json::<Value>().unwrap()["chat_id"] == "-100123"
    });

    status.store(200, Ordering::SeqCst);
    app.travel(30.seconds());
    app::monitor::run_due().await.unwrap();
    app.travel(30.seconds());
    app::monitor::run_due().await.unwrap();
    assert_eq!(texts(&http).len(), 2);
    assert_eq!(texts(&http)[1], "Shop is up again after 1 min\n200 OK");

    let checks = app.get(format!("/api/sites/{id}/checks?kind=uptime")).await;
    checks.assert_ok().assert_json_count(4);
    assert_eq!(checks.json()[0]["ok"], true);
    assert_eq!(checks.json()[3]["detail"], "503 Service Unavailable");

    let shown = app.get(format!("/api/sites/{id}")).await;
    shown.assert_ok();
    assert_eq!(shown.json()["uptime"]["24h"], 50.0);
    assert_eq!(shown.json()["states"][0]["down"], false);
}

#[laravel::test(app = monitor_app)]
async fn a_missing_keyword_fails_the_check(app: Application) {
    let (address, _) = site_stub().await;
    let site = create_site(
        &app,
        json!({ "name": "Shop", "url": format!("http://{address}/"), "uptime": true, "keyword": "goodbye" }),
    )
    .await;
    app::monitor::run_due().await.unwrap();

    let id = site["id"].as_i64().unwrap();
    let checks = app.get(format!("/api/sites/{id}/checks")).await.json();
    assert_eq!(checks[0]["ok"], false);
    assert_eq!(checks[0]["detail"], "200 OK, the keyword is missing");
    assert!(checks[0]["duration_ms"].as_f64().is_some());
}

#[laravel::test(app = monitor_app)]
async fn a_refused_connection_is_a_failure_without_the_url(app: Application) {
    let site = create_site(
        &app,
        json!({ "name": "Shop", "url": "http://127.0.0.1:9/?token=secret", "uptime": true }),
    )
    .await;
    let _http = client::fake().allow_stray_requests(["http://127.0.0.1*"]);
    app::monitor::run_due().await.unwrap();

    let id = site["id"].as_i64().unwrap();
    let checks = app.get(format!("/api/sites/{id}/checks")).await.json();
    assert_eq!(checks[0]["ok"], false);
    let detail = checks[0]["detail"].as_str().unwrap();
    assert!(!detail.contains("secret") && !detail.is_empty(), "{detail}");
}

fn heartbeat_app() -> Application {
    let spool = tempfile::tempdir().unwrap().keep();
    let port = free_port();
    app::testing::configure()
        .with_env("WIRETAP_SPOOL_PATH", spool.to_string_lossy().into_owned())
        .with_env("WIRETAP_INGEST_HOST", "127.0.0.1")
        .with_env("WIRETAP_INGEST_PORT", port.to_string())
        .with_env("WIRETAP_OTLP_PORT", free_port().to_string())
        .create()
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[laravel::test(app = heartbeat_app)]
async fn a_missed_heartbeat_alerts_and_the_next_beat_recovers(app: Application) {
    app.tick("wiretap-listen").await.unwrap();
    let port = laravel::config().section::<app::config::Wiretap>().ingest_port;
    let http = client::fake()
        .with("hooks.slack.com/*", "ok")
        .allow_stray_requests(["http://127.0.0.1*"]);
    let slack = create_channel(
        &app,
        json!({ "name": "Ops", "kind": "slack", "webhook_url": SLACK_HOOK }),
    )
    .await;
    alert_to(&app, slack, Some("heartbeat")).await;
    let site = create_site(
        &app,
        json!({ "name": "Backups", "heartbeat": true, "heartbeat_interval_seconds": 60, "heartbeat_grace_seconds": 0 }),
    )
    .await;
    let token = site["heartbeat_token"].as_str().unwrap().to_owned();
    assert_eq!(token.len(), 32);

    app::monitor::run_due().await.unwrap();
    app.travel(30.seconds());
    app::monitor::run_due().await.unwrap();
    assert!(texts(&http).is_empty());

    app.travel(90.seconds());
    app::monitor::run_due().await.unwrap();
    app::monitor::run_due().await.unwrap();
    assert_eq!(texts(&http), ["Backups: no heartbeat for 2 min\nExpected every 1 min"]);

    let beat = client::get(format!("http://127.0.0.1:{port}/heartbeat/{token}"))
        .await
        .unwrap();
    assert_eq!(beat.status(), 200);
    assert_eq!(texts(&http)[1], "Backups: the heartbeat is back after 1 min");
    let beat = client::post(format!("http://127.0.0.1:{port}/heartbeat/{token}"))
        .await
        .unwrap();
    assert_eq!(beat.status(), 200);
    let unknown = client::get(format!("http://127.0.0.1:{port}/heartbeat/nope"))
        .await
        .unwrap();
    assert_eq!(unknown.status(), 404);
    assert_eq!(texts(&http).len(), 2);

    let id = site["id"].as_i64().unwrap();
    // The clock stands still in tests, so the three rows share a time.
    let checks = app.get(format!("/api/sites/{id}/checks?kind=heartbeat")).await.json();
    let mut details: Vec<(bool, String)> = checks
        .as_array()
        .unwrap()
        .iter()
        .map(|check| {
            (
                check["ok"].as_bool().unwrap(),
                check["detail"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    details.sort();
    assert_eq!(
        details,
        [
            (false, "no heartbeat for 2 min".to_owned()),
            (true, "beat".to_owned()),
            (true, "beat".to_owned())
        ]
    );
}

#[laravel::test(app = monitor_app)]
async fn an_invalid_certificate_alerts_with_its_dates(app: Application) {
    let port = tls_stub(5).await;
    let http = client::fake().with("*.office.com/*", 202);
    let teams = create_channel(
        &app,
        json!({ "name": "Ops", "kind": "teams", "webhook_url": TEAMS_HOOK }),
    )
    .await;
    alert_to(&app, teams, Some("certificate")).await;
    let created = create_site(
        &app,
        json!({ "name": "Shop", "url": format!("https://localhost:{port}/"), "certificate": true, "confirm_checks": 1 }),
    )
    .await;
    let site = site(created["id"].as_i64().unwrap()).await;

    app::monitor::run(&site, CheckKind::Certificate).await.unwrap();

    let sent = texts(&http);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].starts_with("Shop: the certificate is invalid\n"), "{}", sent[0]);
    let expires = (Timestamp::now() + SignedDuration::from_hours(24 * 5))
        .strftime("%Y-%m-%d")
        .to_string();
    assert!(sent[0].ends_with(&format!("expires {expires}")), "{}", sent[0]);
    let shown = app.get(format!("/api/sites/{}", site.id)).await.json();
    assert_eq!(shown["states"][0]["kind"], "certificate");
    assert_eq!(shown["states"][0]["down"], true);
    assert!(shown["states"][0]["expires_at"].as_str().unwrap().starts_with(&expires));
}

/// A TLS site on localhost with a self-signed certificate that expires in `days`.
async fn tls_stub(days: i64) -> u16 {
    use tokio::io::AsyncWriteExt;
    use tokio_rustls::rustls;

    let expires = Timestamp::now() + SignedDuration::from_hours(24 * days);
    let part = |format: &str| expires.strftime(format).to_string().parse::<u8>().unwrap();
    let year = expires.strftime("%Y").to_string().parse().unwrap();
    let mut params = rcgen::CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    params.not_after = rcgen::date_time_ymd(year, part("%m"), part("%d"));
    let key = rcgen::KeyPair::generate().unwrap();
    let certificate = params.self_signed(&key).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.der().clone()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()),
        )
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                if let Ok(mut tls) = acceptor.accept(stream).await {
                    let _ = tls.shutdown().await;
                }
            });
        }
    });
    port
}

#[laravel::test(app = monitor_app)]
async fn domain_expiry_warns_once_per_threshold(app: Application) {
    let expires = laravel::now().timestamp() + SignedDuration::from_hours(24 * 10 + 1);
    let http = client::fake()
        .with(
            "data.iana.org/*",
            json!({ "services": [[["com", "net"], ["https://rdap.example.net/"]]] }),
        )
        .with(
            "rdap.example.net/*",
            json!({ "events": [{ "eventAction": "registration", "eventDate": "2001-01-01T00:00:00Z" },
                               { "eventAction": "expiration", "eventDate": expires.to_string() }] }),
        )
        .with("api.telegram.org/*", json!({ "ok": true }))
        .prevent_stray_requests();
    let telegram = create_channel(
        &app,
        json!({ "name": "Me", "kind": "telegram", "token": BOT_TOKEN, "chat_id": "@axvi_alerts" }),
    )
    .await;
    alert_to(&app, telegram, Some("domain")).await;
    create_site(
        &app,
        json!({ "name": "Shop", "url": "https://shop.example.com/", "domain": true }),
    )
    .await;

    app::monitor::run_due().await.unwrap();
    app.travel(25.hours());
    app::monitor::run_due().await.unwrap();

    let date = expires.strftime("%Y-%m-%d");
    assert_eq!(
        texts(&http),
        [format!(
            "Shop: the domain expires in 10 days\nexample.com expires {date}"
        )]
    );
    http.assert_sent(|request| request.url() == "https://rdap.example.net/domain/example.com");
}

#[laravel::test(app = monitor_app)]
async fn channel_secrets_never_leave_in_full(app: Application) {
    let id = create_channel(
        &app,
        json!({ "name": "Team", "kind": "telegram", "token": BOT_TOKEN, "chat_id": "-100123" }),
    )
    .await;
    create_channel(
        &app,
        json!({ "name": "Ops", "kind": "slack", "webhook_url": SLACK_HOOK }),
    )
    .await;

    let list = app.get("/api/channels").await;
    list.assert_ok();
    let text = list.text();
    assert!(!text.contains("ABCDEFGH") && !text.contains("secretpart"), "{text}");
    assert!(
        text.contains("****WXyz") && text.contains("https://hooks.slack.com/****"),
        "{text}"
    );

    // An update that leaves the token out keeps it.
    app.patch(format!("/api/channels/{id}"))
        .json(json!({ "name": "Team chat" }))
        .await
        .assert_ok()
        .assert_json(json!({ "name": "Team chat", "token": "****WXyz" }));

    let http = client::fake().with(
        "api.telegram.org/*",
        client::response()
            .status(401)
            .json(json!({"ok": false, "description": "Unauthorized"})),
    );
    let failed = app.post(format!("/api/channels/{id}/test")).await;
    failed.assert_status(502);
    assert!(!failed.text().contains("ABCDEFGH"), "{}", failed.text());
    let http_ok = client::fake().with("api.telegram.org/*", json!({ "ok": true }));
    app.post(format!("/api/channels/{id}/test"))
        .await
        .assert_ok()
        .assert_json(json!({ "sent": true }));
    assert_eq!(texts(&http_ok), ["Test notification from Wiretap"]);
    drop(http);
}

#[laravel::test(app = monitor_app)]
async fn sites_and_channels_are_checked_before_they_are_stored(app: Application) {
    for (site, field) in [
        (
            json!({ "name": "A", "url": "ftp://example.com", "uptime": true }),
            "url",
        ),
        (
            json!({ "name": "A", "url": "file:///etc/passwd", "uptime": true }),
            "url",
        ),
        (json!({ "name": "A", "uptime": true }), "url"),
        (
            json!({ "name": "A", "url": "https://user:pass@example.com", "uptime": true }),
            "url",
        ),
        (
            json!({ "name": "A", "url": "http://example.com", "certificate": true }),
            "certificate",
        ),
        (
            json!({ "name": "A", "url": "http://127.0.0.1:8000", "domain": true }),
            "domain",
        ),
        (json!({ "url": "https://example.com", "uptime": true }), "name"),
        (
            json!({ "name": "A", "url": "https://example.com", "interval_seconds": 1 }),
            "interval_seconds",
        ),
    ] {
        app.post("/api/sites")
            .json(site.clone())
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }
    for (channel, field) in [
        (json!({ "name": "A", "kind": "telegram", "chat_id": "1" }), "token"),
        (
            json!({ "name": "A", "kind": "telegram", "token": "123/../x", "chat_id": "1" }),
            "token",
        ),
        (
            json!({ "name": "A", "kind": "slack", "webhook_url": "http://hooks.slack.com/x" }),
            "webhook_url",
        ),
        (json!({ "name": "A", "kind": "email" }), "kind"),
    ] {
        app.post("/api/channels")
            .json(channel.clone())
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }
}

#[laravel::test(app = monitor_app)]
async fn deleting_a_site_takes_its_rules_and_checks(app: Application) {
    let (address, _) = site_stub().await;
    let channel = create_channel(
        &app,
        json!({ "name": "Ops", "kind": "slack", "webhook_url": SLACK_HOOK }),
    )
    .await;
    let site = create_site(
        &app,
        json!({ "name": "Shop", "url": format!("http://{address}/"), "uptime": true }),
    )
    .await;
    let id = site["id"].as_i64().unwrap();
    app.post("/api/alerts")
        .json(json!({ "site_id": id, "channel_id": channel }))
        .await
        .assert_created();
    app::monitor::run_due().await.unwrap();
    app.get("/api/sites")
        .await
        .assert_ok()
        .assert_json(json!([{"name": "Shop", "uptime": {"24h": 100.0}}]));

    app.delete(format!("/api/sites/{id}")).await.assert_no_content();

    app.get("/api/alerts").await.assert_ok().assert_json_count(0);
    app.get("/api/sites").await.assert_ok().assert_json_count(0);
    app.get(format!("/api/sites/{id}/checks")).await.assert_not_found();
    let left = laravel_duckdb::query!("SELECT count(*) FROM checks")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(left, Some(0));
}
