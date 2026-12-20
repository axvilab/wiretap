//! Format v1: one trace per payload, as the PHP package 0.1 sends it.
//!
//! ```json
//! {"v": 1, "pid": 42, "rid": "r_6760...", "ts_start": 1734700000.12, "ts_end": 1734700000.19,
//!  "type": "request", "meta": {"method": "GET", "uri": "api/users", ...},
//!  "events": [{"type": "query", "ts": 0.004, "data": {"sql": "...", "bindings": [], "time_ms": 1.2}}]}
//! ```
//!
//! The payload becomes one row of `traces` whose id is the `rid`, a row of `spans` for each event
//! that is something inside the trace, and a row of `mails` for each sent email. Events that
//! describe the trace itself (`request.start`, `job.end`, ...) fill the trace's columns.

use std::collections::VecDeque;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::Refusal;
use crate::telemetry::analyze::fingerprint;
use crate::telemetry::sample::derived_id;
use crate::telemetry::{Batch, Language, Mail, Span, SpanKind, SpanStatus, Trace, TraceKind, timestamp_from_seconds};

#[derive(Deserialize)]
struct Payload {
    #[serde(default)]
    pid: Option<i64>,
    rid: String,
    ts_start: f64,
    #[serde(default)]
    ts_end: f64,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    meta: Value,
    #[serde(default)]
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    ts: f64,
    #[serde(default)]
    data: Value,
}

/// The longest span name kept, such as the SQL of a bulk insert.
const MAX_NAME: usize = 10_000;

pub fn decode(body: &[u8]) -> Result<Batch, Refusal> {
    let payload: Payload =
        serde_json::from_slice(body).map_err(|error| Refusal(format!("invalid v1 JSON: {error}")))?;
    if payload.rid.is_empty() {
        return Err(Refusal("v1 payload without a rid".into()));
    }
    if !payload.ts_start.is_finite() || payload.ts_start <= 0.0 {
        return Err(Refusal("v1 payload without a valid ts_start".into()));
    }
    let kind = match payload.kind.as_str() {
        "request" => TraceKind::Request,
        "job" => TraceKind::Job,
        "command" => TraceKind::Command,
        "schedule" => TraceKind::Schedule,
        other => return Err(Refusal(format!("v1 payload of unknown type `{other}`"))),
    };

    let trace_id = payload.rid.clone();
    let root = derived_id(&trace_id, "trace");
    let mut batch = Batch::default();
    let mut trace = trace_row(&payload, kind, &trace_id, &root);
    let mut http_starts: VecDeque<&Event> = VecDeque::new();

    for (index, event) in payload.events.iter().enumerate() {
        let data = &event.data;
        let at = payload.ts_start + event.ts.max(0.0);
        let span = |kind: SpanKind, name: String| Span {
            trace_id: trace_id.clone(),
            span_id: derived_id(&trace_id, &index.to_string()),
            parent_span_id: Some(root.clone()),
            kind,
            name: truncate(name),
            started_at: timestamp_from_seconds(at),
            duration_ms: 0.0,
            status: SpanStatus::Ok,
            fingerprint: None,
            location: location(data),
            attributes: Value::Object(Map::new()),
        };

        let made = match event.kind.as_str() {
            "request.start" => {
                attribute(&mut trace, "request", data.clone());
                None
            }
            "request.end" => {
                if let Some(status) = int(data, "status") {
                    trace.status = Some(status);
                }
                None
            }
            "job.start" => {
                for key in ["job_uuid", "queue", "job_payload"] {
                    if let Some(value) = data.get(key) {
                        attribute(&mut trace, key, value.clone());
                    }
                }
                None
            }
            "job.end" | "schedule.failed" => {
                if let Some(error) = text(data, "error") {
                    trace.error = Some(error);
                }
                if let Some(status) = data.get("status") {
                    attribute(&mut trace, "job_status", status.clone());
                }
                None
            }
            "command.start" => {
                if let Some(input) = data.get("input") {
                    attribute(&mut trace, "input", input.clone());
                }
                None
            }
            "command.end" => {
                if let Some(code) = int(data, "exit_code") {
                    trace.status = Some(code);
                }
                None
            }
            "schedule.start" | "schedule.end" | "mail.sending" | "notification.sending" => None,
            "query" => {
                let sql = text(data, "sql").unwrap_or_default();
                let took = float(data, "time_ms");
                let mut span = span(SpanKind::Query, sql.clone());
                span.started_at = timestamp_from_seconds(at - took / 1000.0);
                span.duration_ms = took;
                span.fingerprint = Some(fingerprint(&sql));
                span.attributes = pick(data, &["bindings", "connection"]);
                Some(span)
            }
            "transaction" => {
                let mut span = span(SpanKind::Transaction, text(data, "action").unwrap_or_default());
                span.attributes = pick(data, &["connection"]);
                Some(span)
            }
            "exception" => {
                let class = text(data, "class").unwrap_or_else(|| "Exception".into());
                let message = text(data, "message").unwrap_or_default();
                if trace.error.is_none() {
                    trace.error = Some(format!("{class}: {message}"));
                }
                let mut span = span(SpanKind::Exception, class);
                span.status = SpanStatus::Error;
                span.attributes = pick(data, &["message", "trace"]);
                Some(span)
            }
            "validation" => {
                let mut span = span(SpanKind::Validation, "validation".into());
                span.attributes = pick(data, &["errors"]);
                Some(span)
            }
            "job.queued" => {
                let mut span = span(SpanKind::Job, text(data, "job_class").unwrap_or_default());
                span.attributes = pick(data, &["job_uuid", "queue"]);
                Some(span)
            }
            "cache" | "cache.write" | "cache.forget" => {
                let operation = match event.kind.as_str() {
                    "cache" => "get",
                    "cache.write" => "put",
                    _ => "forget",
                };
                let mut span = span(SpanKind::Cache, text(data, "key").unwrap_or_default());
                let mut attributes = pick(data, &["hit", "ttl"]);
                attributes["operation"] = json!(operation);
                span.attributes = attributes;
                Some(span)
            }
            "mail.sent" => {
                let subject = text(data, "subject").unwrap_or_default();
                batch.mails.push(Mail {
                    id: Mail::new_id(),
                    trace_id: Some(trace_id.clone()),
                    from: text(data, "from").unwrap_or_default(),
                    to: data.get("to").cloned().unwrap_or_else(|| json!([])),
                    cc: data.get("cc").cloned().unwrap_or_else(|| json!([])),
                    bcc: json!([]),
                    subject: subject.clone(),
                    html: text(data, "html"),
                    text: text(data, "text"),
                    headers: json!([]),
                    attachments: attachments(data),
                    size: None,
                    message_id: None,
                    sent_at: timestamp_from_seconds(at),
                });
                let mut span = span(SpanKind::Mail, subject);
                span.attributes = pick(data, &["to", "cc", "from"]);
                Some(span)
            }
            "notification.sent" => {
                let mut span = span(SpanKind::Notification, text(data, "class").unwrap_or_default());
                span.attributes = pick(data, &["channel", "notifiable", "data"]);
                Some(span)
            }
            "http.out.start" => {
                http_starts.push_back(event);
                None
            }
            "http.out.end" => {
                let start = http_starts.pop_front();
                let request = start.map_or(&Value::Null, |start| &start.data);
                let method = text(request, "method").unwrap_or_else(|| "HTTP".into());
                let url = text(request, "url").unwrap_or_default();
                let mut span = span(SpanKind::Http, format!("{method} {url}").trim_end().to_owned());
                if let Some(start) = start {
                    let began = payload.ts_start + start.ts.max(0.0);
                    span.started_at = timestamp_from_seconds(began);
                    span.duration_ms = ((at - began) * 1000.0).max(0.0);
                }
                let status = int(data, "status");
                if status.is_none_or(|status| status >= 500) {
                    span.status = SpanStatus::Error;
                }
                let mut attributes = pick(request, &["method", "url", "headers", "body"]);
                for (key, value) in pick(data, &["status", "response_headers", "response_body", "response_size"])
                    .as_object()
                    .into_iter()
                    .flatten()
                {
                    attributes[key] = value.clone();
                }
                span.attributes = attributes;
                Some(span)
            }
            "auth.login" | "auth.logout" | "auth.failed" => {
                let action = event.kind.trim_start_matches("auth.");
                if event.kind == "auth.login" {
                    trace.user_id = text(data, "user_id").or_else(|| int(data, "user_id").map(|id| id.to_string()));
                }
                let mut span = span(SpanKind::Auth, action.to_owned());
                span.attributes = data.clone();
                Some(span)
            }
            "gate" => {
                let mut span = span(SpanKind::Gate, text(data, "ability").unwrap_or_default());
                span.attributes = pick(data, &["result", "user_id"]);
                Some(span)
            }
            "dump" | "wiretap" => {
                let label = text(data, "label").unwrap_or_else(|| event.kind.clone());
                let mut span = span(SpanKind::Dump, label);
                span.attributes = pick(data, &["value"]);
                Some(span)
            }
            "broadcast" => {
                let mut span = span(SpanKind::Broadcast, text(data, "event").unwrap_or_default());
                span.attributes = pick(data, &["channels", "payload"]);
                Some(span)
            }
            "log" => {
                let mut span = span(SpanKind::Log, text(data, "message").unwrap_or_default());
                span.attributes = pick(data, &["level", "context"]);
                if matches!(
                    text(data, "level").as_deref(),
                    Some("error" | "critical" | "alert" | "emergency")
                ) {
                    span.status = SpanStatus::Error;
                }
                Some(span)
            }
            "model" => {
                let action = text(data, "action").unwrap_or_default();
                let model = text(data, "model").unwrap_or_default();
                let mut span = span(SpanKind::Model, format!("{action} {model}"));
                span.attributes = pick(data, &["key"]);
                Some(span)
            }
            "view" => {
                let mut span = span(SpanKind::View, text(data, "name").unwrap_or_default());
                span.attributes = pick(data, &["path", "data"]);
                Some(span)
            }
            // Kinds a newer package may send: kept out rather than guessed at.
            _ => None,
        };

        if let Some(span) = made {
            batch.spans.push(span);
        }
    }

    batch.traces.push(trace);
    Ok(batch)
}

fn trace_row(payload: &Payload, kind: TraceKind, trace_id: &str, root: &str) -> Trace {
    let meta = &payload.meta;
    let mut duration_ms = float(meta, "duration_ms");
    if duration_ms <= 0.0 && payload.ts_end > payload.ts_start {
        duration_ms = (payload.ts_end - payload.ts_start) * 1000.0;
    }

    let mut attributes = match meta {
        Value::Object(meta) => meta.clone(),
        _ => Map::new(),
    };
    if let Some(pid) = payload.pid {
        attributes.insert("pid".into(), json!(pid));
    }

    let (name, method, path, status) = match kind {
        TraceKind::Request => {
            let path = text(meta, "uri").map(|uri| if uri.starts_with('/') { uri } else { format!("/{uri}") });
            (
                path.clone().unwrap_or_else(|| "/".into()),
                text(meta, "method"),
                path,
                int(meta, "status"),
            )
        }
        TraceKind::Job => (text(meta, "job_class").unwrap_or_default(), None, None, None),
        TraceKind::Command => (
            text(meta, "command").unwrap_or_default(),
            None,
            None,
            int(meta, "exit_code"),
        ),
        TraceKind::Schedule => {
            let name = text(meta, "command")
                .filter(|command| !command.is_empty())
                .or_else(|| text(meta, "expression"));
            (name.unwrap_or_default(), None, None, None)
        }
    };

    Trace {
        trace_id: trace_id.to_owned(),
        span_id: root.to_owned(),
        parent_span_id: None,
        kind,
        service: None,
        language: Some(Language::Php),
        name: truncate(name),
        method,
        path,
        status,
        started_at: timestamp_from_seconds(payload.ts_start),
        duration_ms,
        user_id: None,
        error: None,
        n_plus_one: false,
        slow_queries: 0,
        duplicate_queries: 0,
        attributes: Value::Object(attributes),
    }
}

fn attribute(trace: &mut Trace, key: &str, value: Value) {
    if let Value::Object(attributes) = &mut trace.attributes {
        attributes.insert(key.to_owned(), value);
    }
}

/// `file:line` from an event that has them, as dumps, exceptions and queries with a caller do.
fn location(data: &Value) -> Option<String> {
    if let Some(location) = text(data, "location") {
        return Some(location);
    }
    let file = text(data, "file").filter(|file| !file.is_empty())?;
    Some(match int(data, "line") {
        Some(line) => format!("{file}:{line}"),
        None => file,
    })
}

/// The attachments without their content.
fn attachments(data: &Value) -> Value {
    let Some(list) = data.get("attachments").and_then(Value::as_array) else {
        return json!([]);
    };
    Value::Array(
        list.iter()
            .map(|item| pick(item, &["name", "content_type", "size"]))
            .collect(),
    )
}

fn pick(data: &Value, keys: &[&str]) -> Value {
    let mut picked = Map::new();
    for key in keys {
        if let Some(value) = data.get(*key) {
            picked.insert((*key).to_owned(), value.clone());
        }
    }
    Value::Object(picked)
}

fn text(data: &Value, key: &str) -> Option<String> {
    data.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn int(data: &Value, key: &str) -> Option<i32> {
    let value = data.get(key)?;
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        .and_then(|number| i32::try_from(number).ok())
}

fn float(data: &Value, key: &str) -> f64 {
    data.get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
}

fn truncate(mut text: String) -> String {
    if text.len() > MAX_NAME {
        let mut end = MAX_NAME;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Value {
        json!({
            "v": 1, "pid": 7, "rid": "r_abc.1", "ts_start": 1_734_700_000.0, "ts_end": 1_734_700_000.2,
            "type": "request",
            "meta": {"method": "GET", "uri": "api/posts", "status": 200, "duration_ms": 200.0, "ip": "10.0.0.1"},
            "events": [
                {"type": "request.start", "ts": 0.0, "data": {"method": "GET", "uri": "api/posts"}},
                {"type": "query", "ts": 0.01, "data": {"sql": "select * from posts", "bindings": [], "time_ms": 2.0, "connection": "mysql"}},
                {"type": "job.queued", "ts": 0.02, "data": {"job_uuid": "u-1", "job_class": "App\\Jobs\\ProcessOrder", "queue": "default"}},
                {"type": "http.out.start", "ts": 0.03, "data": {"method": "GET", "url": "https://example.com"}},
                {"type": "http.out.end", "ts": 0.05, "data": {"status": 200}},
                {"type": "exception", "ts": 0.06, "data": {"class": "RuntimeException", "message": "boom", "file": "/app/routes/api.php", "line": 40}},
                {"type": "mail.sent", "ts": 0.07, "data": {"from": "a@example.com", "to": ["b@example.com"], "subject": "Hi", "html": "<p>Hi</p>", "attachments": [{"name": "a.pdf", "content_type": "application/pdf", "size": 3, "content_base64": "AAA"}]}},
                {"type": "request.end", "ts": 0.2, "data": {"status": 500}},
                {"type": "something.new", "ts": 0.2, "data": {}}
            ]
        })
    }

    #[test]
    fn a_request_becomes_a_trace_with_spans_under_it() {
        let batch = decode(request().to_string().as_bytes()).unwrap();

        let trace = &batch.traces[0];
        assert_eq!(trace.trace_id, "r_abc.1");
        assert_eq!(trace.kind, TraceKind::Request);
        assert_eq!(trace.path.as_deref(), Some("/api/posts"));
        assert_eq!(trace.method.as_deref(), Some("GET"));
        // The status from the response wins over the one PHP guessed.
        assert_eq!(trace.status, Some(500));
        assert_eq!(trace.error.as_deref(), Some("RuntimeException: boom"));
        assert_eq!(trace.attributes["pid"], json!(7));

        let kinds: Vec<SpanKind> = batch.spans.iter().map(|span| span.kind).collect();
        assert_eq!(
            kinds,
            [
                SpanKind::Query,
                SpanKind::Job,
                SpanKind::Http,
                SpanKind::Exception,
                SpanKind::Mail
            ]
        );
        assert!(
            batch
                .spans
                .iter()
                .all(|span| span.parent_span_id.as_deref() == Some(trace.span_id.as_str()))
        );

        let http = &batch.spans[2];
        assert_eq!(http.name, "GET https://example.com");
        assert!((http.duration_ms - 20.0).abs() < 0.01);
        assert_eq!(batch.spans[1].attributes["job_uuid"], json!("u-1"));
        assert_eq!(batch.spans[3].location.as_deref(), Some("/app/routes/api.php:40"));

        assert_eq!(batch.mails.len(), 1);
        assert_eq!(
            batch.mails[0].attachments,
            json!([{"name": "a.pdf", "content_type": "application/pdf", "size": 3}])
        );
    }

    #[test]
    fn the_same_payload_gets_the_same_ids() {
        let first = decode(request().to_string().as_bytes()).unwrap();
        let second = decode(request().to_string().as_bytes()).unwrap();
        assert_eq!(first.spans[0].span_id, second.spans[0].span_id);
        assert_ne!(first.spans[0].span_id, first.spans[1].span_id);
    }

    #[test]
    fn a_job_takes_its_class_uuid_and_error() {
        let payload = json!({
            "v": 1, "rid": "r_job", "ts_start": 1_734_700_001.0, "ts_end": 1_734_700_001.5, "type": "job",
            "meta": {"job_class": "App\\Jobs\\ProcessOrder", "job_uuid": "u-1", "duration_ms": 500.0},
            "events": [
                {"type": "job.start", "ts": 0.0, "data": {"job_uuid": "u-1", "queue": "default"}},
                {"type": "job.end", "ts": 0.5, "data": {"status": "failed", "error": "no stock"}}
            ]
        });

        let batch = decode(payload.to_string().as_bytes()).unwrap();

        let trace = &batch.traces[0];
        assert_eq!(trace.kind, TraceKind::Job);
        assert_eq!(trace.name, "App\\Jobs\\ProcessOrder");
        assert_eq!(trace.attributes["job_uuid"], json!("u-1"));
        assert_eq!(trace.error.as_deref(), Some("no stock"));
        assert!(batch.spans.is_empty());
    }

    #[test]
    fn broken_payloads_are_refused_with_a_reason() {
        assert!(decode(b"{").unwrap_err().0.contains("invalid v1 JSON"));
        assert!(
            decode(br#"{"rid":"","ts_start":1,"type":"request"}"#)
                .unwrap_err()
                .0
                .contains("rid")
        );
        assert!(
            decode(br#"{"rid":"r","ts_start":1,"type":"party"}"#)
                .unwrap_err()
                .0
                .contains("party")
        );
    }
}
