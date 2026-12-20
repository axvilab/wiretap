//! Format v2: traces and spans with their own ids, any number of them per payload. The format is
//! described in `docs/ingest-v2.md`.

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::Refusal;
use crate::telemetry::analyze::fingerprint;
use crate::telemetry::{Batch, Language, Mail, Span, SpanKind, SpanStatus, Trace, TraceKind, timestamp_from_seconds};

#[derive(Deserialize)]
struct Payload {
    #[serde(default)]
    resource: Resource,
    #[serde(default)]
    traces: Vec<TraceIn>,
    #[serde(default)]
    spans: Vec<SpanIn>,
    #[serde(default)]
    mails: Vec<MailIn>,
}

#[derive(Default, Deserialize)]
struct Resource {
    service: Option<String>,
    language: Option<Language>,
}

#[derive(Deserialize)]
struct TraceIn {
    trace_id: String,
    span_id: String,
    parent_span_id: Option<String>,
    kind: TraceKind,
    name: String,
    method: Option<String>,
    path: Option<String>,
    status: Option<i32>,
    started_at: f64,
    #[serde(default)]
    duration_ms: f64,
    user_id: Option<String>,
    error: Option<String>,
    #[serde(default)]
    attributes: Map<String, Value>,
}

#[derive(Deserialize)]
struct SpanIn {
    trace_id: String,
    span_id: String,
    parent_span_id: Option<String>,
    kind: SpanKind,
    name: String,
    started_at: f64,
    #[serde(default)]
    duration_ms: f64,
    #[serde(default = "ok")]
    status: SpanStatus,
    location: Option<String>,
    #[serde(default)]
    attributes: Map<String, Value>,
}

const fn ok() -> SpanStatus {
    SpanStatus::Ok
}

#[derive(Deserialize)]
struct MailIn {
    trace_id: Option<String>,
    from: String,
    #[serde(default)]
    to: Vec<String>,
    #[serde(default)]
    cc: Vec<String>,
    #[serde(default)]
    subject: String,
    html: Option<String>,
    text: Option<String>,
    #[serde(default)]
    attachments: Vec<AttachmentIn>,
    /// The id the app's mailer reported for the message.
    message_id: Option<String>,
    sent_at: f64,
}

#[derive(Deserialize, serde::Serialize)]
struct AttachmentIn {
    name: String,
    #[serde(default)]
    content_type: String,
    #[serde(default)]
    size: u64,
}

pub fn decode(body: &[u8]) -> Result<Batch, Refusal> {
    let payload: Payload =
        serde_json::from_slice(body).map_err(|error| Refusal(format!("invalid v2 JSON: {error}")))?;
    let resource = payload.resource;

    let mut batch = Batch::default();
    for trace in payload.traces {
        check_ids(&trace.trace_id, &trace.span_id)?;
        check_time(trace.started_at)?;
        batch.traces.push(Trace {
            trace_id: trace.trace_id,
            span_id: trace.span_id,
            parent_span_id: trace.parent_span_id.filter(|id| !id.is_empty()),
            kind: trace.kind,
            service: resource.service.clone(),
            language: resource.language,
            name: trace.name,
            method: trace.method,
            path: trace.path,
            status: trace.status,
            started_at: timestamp_from_seconds(trace.started_at),
            duration_ms: trace.duration_ms,
            user_id: trace.user_id,
            error: trace.error,
            n_plus_one: false,
            slow_queries: 0,
            duplicate_queries: 0,
            attributes: Value::Object(trace.attributes),
        });
    }

    for span in payload.spans {
        check_ids(&span.trace_id, &span.span_id)?;
        check_time(span.started_at)?;
        let fingerprint = (span.kind == SpanKind::Query).then(|| fingerprint(&span.name));
        batch.spans.push(Span {
            trace_id: span.trace_id,
            span_id: span.span_id,
            parent_span_id: span.parent_span_id.filter(|id| !id.is_empty()),
            kind: span.kind,
            name: span.name,
            started_at: timestamp_from_seconds(span.started_at),
            duration_ms: span.duration_ms,
            status: span.status,
            fingerprint,
            location: span.location,
            attributes: Value::Object(span.attributes),
        });
    }

    for mail in payload.mails {
        check_time(mail.sent_at)?;
        batch.mails.push(Mail {
            id: Mail::new_id(),
            trace_id: mail.trace_id,
            from: mail.from,
            to: json!(mail.to),
            cc: json!(mail.cc),
            bcc: json!([]),
            subject: mail.subject,
            html: mail.html,
            text: mail.text,
            headers: json!([]),
            attachments: json!(mail.attachments),
            size: None,
            message_id: mail.message_id.filter(|id| !id.is_empty()),
            sent_at: timestamp_from_seconds(mail.sent_at),
        });
    }

    Ok(batch)
}

fn check_ids(trace_id: &str, span_id: &str) -> Result<(), Refusal> {
    if trace_id.is_empty() || span_id.is_empty() {
        return Err(Refusal("v2 trace or span without trace_id or span_id".into()));
    }
    Ok(())
}

fn check_time(seconds: f64) -> Result<(), Refusal> {
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(Refusal(format!("v2 time `{seconds}` is not Unix seconds")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_spans_and_mails_keep_their_ids() {
        let payload = json!({
            "v": 2,
            "resource": {"service": "shop", "language": "rust"},
            "traces": [{"trace_id": "t1", "span_id": "s1", "kind": "request", "name": "GET /users/{user}",
                        "method": "GET", "path": "/users/1", "status": 200, "started_at": 1_734_700_000.5, "duration_ms": 12.5}],
            "spans": [{"trace_id": "t1", "span_id": "s2", "parent_span_id": "s1", "kind": "query",
                       "name": "select * from users where id = $1", "started_at": 1_734_700_000.51, "duration_ms": 1.5,
                       "location": "src/http/users.rs:14", "attributes": {"bindings": [1]}}],
            "mails": [{"trace_id": "t1", "from": "a@example.com", "to": ["b@example.com"], "subject": "Hi", "sent_at": 1_734_700_000.6}]
        });

        let batch = decode(payload.to_string().as_bytes()).unwrap();

        assert_eq!(batch.traces[0].service.as_deref(), Some("shop"));
        assert_eq!(batch.traces[0].language, Some(Language::Rust));
        assert_eq!(batch.spans[0].parent_span_id.as_deref(), Some("s1"));
        assert_eq!(
            batch.spans[0].fingerprint.as_deref(),
            Some("select * from users where id = ?")
        );
        assert_eq!(batch.spans[0].status, SpanStatus::Ok);
        assert_eq!(batch.mails[0].to, json!(["b@example.com"]));
    }

    #[test]
    fn unknown_kinds_and_missing_ids_are_refused() {
        let unknown = json!({"v": 2, "spans": [{"trace_id": "t", "span_id": "s", "kind": "party", "name": "x", "started_at": 1.0}]});
        assert!(decode(unknown.to_string().as_bytes()).unwrap_err().0.contains("party"));

        let no_id =
            json!({"v": 2, "spans": [{"trace_id": "", "span_id": "s", "kind": "log", "name": "x", "started_at": 1.0}]});
        assert!(decode(no_id.to_string().as_bytes()).is_err());
    }
}
