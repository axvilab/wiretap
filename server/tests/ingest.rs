use app::ingest::{Format, Item, buffer};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A test application whose spool is a temporary directory of its own.
fn with_spool() -> Application {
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

fn sample_off() -> Application {
    app_with(&[("WIRETAP_SAMPLE", "0")])
}

fn with_password() -> Application {
    app_with(&[("WIRETAP_PASSWORD", "secret")])
}

fn request(rid: &str) -> Value {
    let author_queries: Vec<Value> = (1..=5)
        .map(|id| {
            json!({"type": "query", "ts": 0.01 * f64::from(id), "data": {
                "sql": "SELECT ? as id, \"Author\" as name", "bindings": [id], "time_ms": 0.5, "connection": "sqlite"}})
        })
        .collect();
    let mut events =
        vec![json!({"type": "request.start", "ts": 0.0, "data": {"method": "GET", "uri": "api/posts-n-plus-one"}})];
    events.extend(author_queries);
    events.push(json!({"type": "job.queued", "ts": 0.07, "data": {"job_uuid": format!("{rid}-job"), "job_class": "App\\Jobs\\ProcessOrder", "queue": "default"}}));
    events.push(json!({"type": "request.end", "ts": 0.1, "data": {"status": 200}}));

    json!({"v": 1, "pid": 1, "rid": rid, "ts_start": 1_734_700_000.0, "ts_end": 1_734_700_000.1, "type": "request",
           "meta": {"method": "GET", "uri": "api/posts-n-plus-one", "status": 200, "duration_ms": 100.0},
           "events": events})
}

fn job(rid: &str, parent_rid: &str) -> Value {
    json!({"v": 1, "rid": rid, "ts_start": 1_734_700_001.0, "ts_end": 1_734_700_001.2, "type": "job",
    "meta": {"job_class": "App\\Jobs\\ProcessOrder", "job_uuid": format!("{parent_rid}-job"), "duration_ms": 200.0},
    "events": [
        {"type": "job.start", "ts": 0.0, "data": {"job_uuid": format!("{parent_rid}-job"), "queue": "default"}},
        {"type": "query", "ts": 0.1, "data": {"sql": "SELECT 1", "bindings": [], "time_ms": 0.2}},
        {"type": "job.end", "ts": 0.2, "data": {"status": "completed"}}
    ]})
}

async fn send(format: Format, body: Vec<u8>) {
    buffer().await.unwrap().accept(Item { format, body }).await;
}

async fn send_json(payload: &Value) {
    send(Format::Wiretap, payload.to_string().into_bytes()).await;
}

#[laravel::test(app = with_spool)]
async fn a_v1_request_shows_with_its_spans_and_flags(app: Application) {
    send_json(&request("r_one")).await;
    app.tick("wiretap-drain").await.unwrap();

    app.get("/api/traces").await.assert_ok().assert_json(
        json!([{"trace_id": "r_one", "kind": "request", "method": "GET", "path": "/api/posts-n-plus-one",
                             "status": 200, "n_plus_one": true, "language": "php"}]),
    );

    let detail = app.get("/api/traces/r_one").await;
    detail.assert_ok();
    let detail = detail.json();
    let root = &detail["tree"][0];
    assert_eq!(root["type"], "trace");
    let children = root["children"].as_array().unwrap();
    assert_eq!(children.len(), 6);
    assert_eq!(children[0]["kind"], "query");
    assert_eq!(children[0]["fingerprint"], "SELECT ? as id, \"Author\" as name");
    assert_eq!(children[0]["attributes"]["n_plus_one"], true);
    assert_eq!(children[5]["kind"], "job");
}

#[laravel::test(app = with_spool)]
async fn a_v1_job_links_back_to_the_request_that_queued_it(app: Application) {
    send_json(&request("r_parent")).await;
    send_json(&job("r_child", "r_parent")).await;
    app.tick("wiretap-drain").await.unwrap();

    app.get("/api/traces/r_parent")
        .await
        .assert_ok()
        .assert_json(json!({"jobs": [{"trace_id": "r_child", "kind": "job", "name": "App\\Jobs\\ProcessOrder"}]}));
    app.get("/api/traces/r_child")
        .await
        .assert_ok()
        .assert_json_path("queued_by", "r_parent");
}

#[laravel::test(app = with_spool)]
async fn a_bad_payload_is_rejected_and_never_blocks_the_others(app: Application) {
    send(Format::Wiretap, b"{\"v\": 1, \"rid\": ".to_vec()).await;
    send(Format::OtlpProtobuf, vec![0xff, 0xff, 0xff]).await;
    send_json(&request("r_good")).await;
    app.tick("wiretap-drain").await.unwrap();

    app.get("/api/traces/r_good").await.assert_ok();
    app.get("/api/status")
        .await
        .assert_ok()
        .assert_json(json!({"ingest": {"accepted": 3, "written": 1, "rejected": 2, "dropped": 0}}));

    let spool = std::path::PathBuf::from(&laravel::config().section::<app::config::Wiretap>().spool_path);
    let rejected: Vec<String> = std::fs::read_dir(spool.join("rejected"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(rejected.len(), 4, "{rejected:?}");
    assert!(rejected.iter().any(|name| name.ends_with(".otlp.pb.reason")));
}

#[laravel::test(app = with_spool)]
async fn spooled_payloads_are_written_later(app: Application) {
    let spool = buffer().await.unwrap().spool.clone();
    spool
        .write(&Item {
            format: Format::Wiretap,
            body: request("r_spooled").to_string().into_bytes(),
        })
        .await
        .unwrap();

    app.tick("wiretap-drain").await.unwrap();

    app.get("/api/traces/r_spooled").await.assert_ok();
    assert!(spool.oldest(10).await.unwrap().is_empty());
}

#[laravel::test(app = sample_off)]
async fn a_sample_of_zero_keeps_nothing(app: Application) {
    send_json(&request("r_dropped")).await;
    app.tick("wiretap-drain").await.unwrap();

    app.get("/api/traces").await.assert_ok().assert_json_count(0);
    app.get("/api/traces/r_dropped").await.assert_not_found();
}

#[laravel::test(app = with_spool)]
async fn otlp_and_v2_payloads_land_in_the_same_tables(app: Application) {
    let otlp = json!({"resourceSpans": [{"resource": {"attributes": [{"key": "service.name", "value": {"stringValue": "shop"}}]},
    "scopeSpans": [{"spans": [
        {"traceId": "5b8efff798038103d269b633813fc60c", "spanId": "eee19b7ec3c1b174", "name": "GET /orders", "kind": 2,
         "startTimeUnixNano": "1734700000000000000", "endTimeUnixNano": "1734700000050000000",
         "attributes": [{"key": "http.route", "value": {"stringValue": "/orders"}},
                        {"key": "http.request.method", "value": {"stringValue": "GET"}}]},
        {"traceId": "5b8efff798038103d269b633813fc60c", "spanId": "aaa19b7ec3c1b174", "parentSpanId": "eee19b7ec3c1b174",
         "name": "SELECT orders", "kind": 3, "startTimeUnixNano": "1734700000010000000", "endTimeUnixNano": "1734700000020000000",
         "attributes": [{"key": "db.system.name", "value": {"stringValue": "sqlite"}},
                        {"key": "db.query.text", "value": {"stringValue": "SELECT * FROM orders WHERE id = ?"}}]}
    ]}]}]});
    send(Format::OtlpJson, otlp.to_string().into_bytes()).await;
    send_json(&json!({"v": 2, "resource": {"service": "api", "language": "go"},
        "traces": [{"trace_id": "t-v2", "span_id": "s1", "kind": "command", "name": "reports:send", "status": 0, "started_at": 1_734_700_002.0}]}))
    .await;
    app.tick("wiretap-drain").await.unwrap();

    app.get("/api/traces/5b8efff798038103d269b633813fc60c")
        .await
        .assert_ok()
        .assert_json(
            json!({"tree": [{"type": "trace", "name": "GET /orders", "service": "shop",
                                      "children": [{"type": "span", "kind": "query", "duration_ms": 10.0}]}]}),
        );
    app.get("/api/traces/t-v2")
        .await
        .assert_ok()
        .assert_json(json!({"traces": [{"kind": "command", "language": "go", "status": 0}]}));
}

#[laravel::test(app = with_password)]
async fn the_read_api_needs_the_password_when_one_is_set(app: Application) {
    app.get("/api/traces").await.assert_status(401);
    app.get("/api/traces").token("wrong").await.assert_status(401);
    app.get("/api/traces").token("secret").await.assert_ok();
}

#[laravel::test(app = with_spool)]
async fn old_data_can_be_deleted_before_a_time(app: Application) {
    send_json(&request("r_old")).await;
    app.tick("wiretap-drain").await.unwrap();

    app::storage::delete_before(laravel::time::Timestamp::from_second(1_734_700_010).unwrap())
        .await
        .unwrap();

    app.get("/api/traces").await.assert_ok().assert_json_count(0);
}
