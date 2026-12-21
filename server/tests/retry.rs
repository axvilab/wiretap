use app::admin::sign_in::{self, EMAIL};
use app::ingest::{Format, Item, buffer};
use app::models::User;
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TRACE_ID: &str = "4bf92f3577b34da6a3ce929d0e0e4736";
const UUID: &str = "9b2f1c3e-4a5b-4c6d-8e7f-0123456789ab";
const SECRET: &str = "wt_shared_secret";

fn app_with(envs: &[(&str, &str)]) -> Application {
    let spool = tempfile::tempdir().unwrap().keep();
    let mut builder = app::testing::configure().with_env("WIRETAP_SPOOL_PATH", spool.to_string_lossy().into_owned());
    for (name, value) in envs {
        builder = builder.with_env(*name, *value);
    }
    builder.create()
}

fn retrying() -> Application {
    app_with(&[
        ("WIRETAP_APP_URL", "http://shop.test/"),
        ("WIRETAP_REPLAY_SECRET", SECRET),
    ])
}

fn not_set_up() -> Application {
    app_with(&[])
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

/// A request that queued a job whose last attempt failed, in an app of `language`.
async fn failed_job(app: &Application, language: &str) {
    let at = 1_734_700_000.0;
    let payload = json!({"v": 2, "resource": {"service": "shop", "language": language},
    "traces": [
        {"trace_id": TRACE_ID, "span_id": "root", "kind": "request", "name": "POST /orders",
         "method": "POST", "path": "/orders", "status": 200, "started_at": at, "duration_ms": 20.0},
        {"trace_id": TRACE_ID, "span_id": "job1", "parent_span_id": "root", "kind": "job",
         "name": "App\\Jobs\\SendInvoice", "started_at": at + 1.0, "duration_ms": 5.0,
         "error": "RuntimeException: mail server down",
         "attributes": {"job_uuid": UUID, "job_status": "failed", "queue": "default"}}
    ]});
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

fn page(retry: bool) -> String {
    let mut url = format!("/admin/trace?id={TRACE_ID}&span=job1");
    if retry {
        url.push_str("&retry=job1");
    }
    url
}

#[laravel::test(app = retrying)]
async fn a_failed_php_job_is_retried_after_the_question(app: Application) {
    failed_job(&app, "php").await;
    let admin = admin().await;
    let http = client::fake()
        .with(
            "http://shop.test/*",
            json!({"success": true, "output": "Pushing failed queue jobs back onto the queue."}),
        )
        .prevent_stray_requests();

    app.get(page(false))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("Failed job App\\Jobs\\SendInvoice")
        .assert_see("Retry…")
        .assert_dont_see("Retry the job");
    app.get(page(true))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see(&format!("queue:retry {UUID}"))
        .assert_see("Retry the job");
    http.assert_sent_count(0);

    let sent = app
        .post(page(true))
        .acting_as(&admin)
        .form([("_form", "retry_job")])
        .await;
    sent.assert_redirect_contains(&format!("/admin/trace?id={TRACE_ID}&span=job1"));
    http.assert_sent_count(1);
    http.assert_sent(|request: &Request| {
        request.url() == "http://shop.test/_wiretap/retry-job"
            && request.method() == "POST"
            && request.header("x-wiretap-secret") == Some(SECRET)
            && request.json::<Value>().unwrap() == json!({ "id": UUID })
    });
    app.get(page(false))
        .acting_as(&admin)
        .with_cookies_from(&sent)
        .await
        .assert_see("back on the app");
}

#[laravel::test(app = retrying)]
async fn what_the_app_answers_is_said(app: Application) {
    failed_job(&app, "php").await;
    let admin = admin().await;
    let _http = client::fake().with(
        "http://shop.test/*",
        client::sequence()
            .push(client::response().status(403).json(json!({"error": "invalid secret"})))
            .push(json!({"success": true, "output": format!("Unable to find failed job with ID [{UUID}].")}))
            .push(404)
            .push(client::failed_connection()),
    );

    for said in [
        "invalid secret",
        "The app has no such failed job",
        "the app has no retry route",
        "be reached",
    ] {
        let sent = app
            .post(page(true))
            .acting_as(&admin)
            .form([("_form", "retry_job")])
            .await;
        app.get(page(false))
            .acting_as(&admin)
            .with_cookies_from(&sent)
            .await
            .assert_see(said);
    }
}

#[laravel::test(app = retrying)]
async fn a_rust_job_is_not_offered_a_retry(app: Application) {
    failed_job(&app, "rust").await;
    let admin = admin().await;
    let http = client::fake().prevent_stray_requests();

    app.get(page(true))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("Retrying from here is for PHP apps")
        .assert_dont_see("Retry the job");
    // Sent anyway, the form isn't on the page, and nothing goes to the app.
    app.post(page(true))
        .acting_as(&admin)
        .form([("_form", "retry_job")])
        .await;
    http.assert_sent_count(0);
}

#[laravel::test(app = not_set_up)]
async fn without_the_app_url_and_secret_it_says_what_to_set(app: Application) {
    failed_job(&app, "php").await;
    let admin = admin().await;

    app.get(page(true))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("set WIRETAP_APP_URL and WIRETAP_REPLAY_SECRET")
        .assert_dont_see("Retry the job");
}
