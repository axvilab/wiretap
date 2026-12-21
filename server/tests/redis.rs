//! Reading the Redis list the PHP package's `redis` driver pushes to, against a real Redis named
//! by `WIRETAP_TEST_REDIS_URL`; without it these tests pass without running.

use std::io::Write;
use std::time::Duration;

use app::ingest::buffer;
use laravel::config::redis::ConnectionConfig;
use laravel::redis;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const QUEUE: &str = "wiretap:test:events";

fn redis_url() -> Option<String> {
    std::env::var("WIRETAP_TEST_REDIS_URL")
        .ok()
        .filter(|url| !url.is_empty())
}

fn reading() -> Application {
    let spool = tempfile::tempdir().unwrap().keep();
    app::testing::configure()
        .with_env("WIRETAP_SPOOL_PATH", spool.to_string_lossy().into_owned())
        .with_env("WIRETAP_REDIS_URL", redis_url().unwrap_or_default())
        .with_env("WIRETAP_REDIS_QUEUE", QUEUE)
        .create()
}

fn gzip(payload: &Value) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
    encoder.write_all(payload.to_string().as_bytes()).unwrap();
    encoder.finish().unwrap()
}

/// Pushes as the PHP driver does: `RPUSH` of the gzipped payload, no key prefix.
async fn push(body: Vec<u8>) {
    let () = redis::connection("pusher")
        .unwrap()
        .command("RPUSH")
        .arg(QUEUE)
        .arg(body)
        .await
        .map(|_: i64| ())
        .unwrap();
}

/// Waits until the reader has taken `count` payloads in all, then writes them.
async fn taken(app: &Application, count: u64) {
    let buffer = buffer().await.unwrap();
    for _ in 0..200 {
        let snapshot = buffer.snapshot();
        if snapshot.accepted + snapshot.rejected >= count {
            app.tick("wiretap-drain").await.unwrap();
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the reader took {:?} of {count} payloads", buffer.snapshot());
}

fn v1_job(rid: &str) -> Value {
    json!({"v": 1, "rid": rid, "ts_start": 1_734_700_001.0, "ts_end": 1_734_700_001.2, "type": "job",
    "meta": {"job_class": "App\\Jobs\\ProcessOrder", "job_uuid": "u-1", "duration_ms": 200.0},
    "events": [
        {"type": "job.start", "ts": 0.0, "data": {"job_uuid": "u-1", "queue": "default"}},
        {"type": "job.end", "ts": 0.2, "data": {"status": "completed"}}
    ]})
}

fn v2_request(trace_id: &str) -> Value {
    json!({"v": 2, "resource": {"service": "shop", "language": "php"},
        "traces": [{"trace_id": trace_id, "span_id": "root", "kind": "request", "name": "GET /orders",
                    "method": "GET", "path": "/orders", "status": 200, "started_at": 1_734_700_000.0,
                    "duration_ms": 12.0}]})
}

#[laravel::test(app = reading)]
async fn payloads_pushed_to_redis_are_stored_and_the_reader_reconnects(app: Application) {
    let Some(url) = redis_url() else {
        eprintln!("WIRETAP_TEST_REDIS_URL isn't set: skipped");
        return;
    };
    redis::manager().add_connection("pusher", ConnectionConfig::new(url));
    let () = redis::connection("pusher")
        .unwrap()
        .command("DEL")
        .arg(QUEUE)
        .await
        .map(|_: i64| ())
        .unwrap();

    push(gzip(&v1_job("r_from_redis"))).await;
    push(gzip(&v2_request("4bf92f3577b34da6a3ce929d0e0e4736"))).await;
    push(b"\x1f\x8bnot gzip".to_vec()).await;
    app.tick("wiretap-redis").await.unwrap();
    taken(&app, 3).await;

    let traces = app.get("/api/traces").await;
    traces.assert_ok();
    let ids: Vec<String> = traces
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|trace| trace["trace_id"].as_str().unwrap().to_owned())
        .collect();
    assert!(ids.contains(&"r_from_redis".to_owned()), "{ids:?}");
    assert!(ids.contains(&"4bf92f3577b34da6a3ce929d0e0e4736".to_owned()), "{ids:?}");
    let buffer = buffer().await.unwrap();
    assert_eq!(buffer.snapshot().rejected, 1);
    let rejected = buffer.spool.dir().join("rejected");
    let reasons: Vec<String> = std::fs::read_dir(&rejected)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            path.to_string_lossy()
                .ends_with(".reason")
                .then(|| std::fs::read_to_string(path).unwrap())
        })
        .collect();
    assert_eq!(reasons, ["invalid gzip\n"]);

    // The reader's connection drops; it connects again and goes on.
    let _: Value = redis::connection("pusher")
        .unwrap()
        .command("CLIENT")
        .arg(&["KILL", "TYPE", "normal", "SKIPME", "yes"])
        .await
        .map(|killed: i64| json!(killed))
        .unwrap();
    // A second start while it reads does nothing.
    app.tick("wiretap-redis").await.unwrap();
    push(gzip(&v2_request("0af7651916cd43dd8448eb211c80319c"))).await;
    taken(&app, 4).await;
    app.get("/api/traces/0af7651916cd43dd8448eb211c80319c")
        .await
        .assert_ok();
}
