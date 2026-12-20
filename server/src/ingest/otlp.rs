//! OpenTelemetry traces over HTTP (`POST /v1/traces`), in protobuf or JSON.
//!
//! A span that is a request, a job, a command or a scheduled task becomes a row of `traces`. A
//! span that is a query, a cache call, an outgoing request, a mail or a queued job becomes a row
//! of `spans`, under the nearest kept span above it. Span events named `exception` become
//! exception spans, and other span events log spans. Spans of nothing Wiretap shows (ticks,
//! background tasks, your own spans) are left out; a tree whose root is one of those is left out
//! whole, so the queries of a tick don't fill the list.

use std::collections::HashMap;

use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value::Value as Any;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue};
use opentelemetry_proto::tonic::trace::v1::span::SpanKind as OtelKind;
use opentelemetry_proto::tonic::trace::v1::status::StatusCode;
use prost::Message;
use serde_json::{Map, Value, json};

use super::Refusal;
use crate::telemetry::analyze::fingerprint;
use crate::telemetry::{Batch, Language, Span, SpanKind, SpanStatus, Trace, TraceKind, timestamp_from_nanos};

pub fn decode_protobuf(body: &[u8]) -> Result<Batch, Refusal> {
    let request =
        ExportTraceServiceRequest::decode(body).map_err(|error| Refusal(format!("invalid OTLP protobuf: {error}")))?;
    Ok(map(request))
}

pub fn decode_json(body: &[u8]) -> Result<Batch, Refusal> {
    let request: ExportTraceServiceRequest =
        serde_json::from_slice(body).map_err(|error| Refusal(format!("invalid OTLP JSON: {error}")))?;
    Ok(map(request))
}

/// One span of the request, with what Wiretap needs of it.
struct Incoming {
    trace_id: String,
    span_id: String,
    parent_span_id: Option<String>,
    service: Option<String>,
    language: Option<Language>,
    span: opentelemetry_proto::tonic::trace::v1::Span,
    attributes: Map<String, Value>,
    /// What it becomes, or `None` when it is left out.
    role: Option<Role>,
}

enum Role {
    Trace(TraceKind),
    Span(SpanKind),
}

fn map(request: ExportTraceServiceRequest) -> Batch {
    let mut incoming = Vec::new();
    for resource_spans in request.resource_spans {
        let resource = resource_spans
            .resource
            .map(|resource| attributes(&resource.attributes))
            .unwrap_or_default();
        let service = resource.get("service.name").and_then(Value::as_str).map(str::to_owned);
        let language = resource
            .get("telemetry.sdk.language")
            .and_then(Value::as_str)
            .and_then(|name| name.parse().ok());
        for scope_spans in resource_spans.scope_spans {
            for span in scope_spans.spans {
                if span.trace_id.iter().all(|byte| *byte == 0) || span.span_id.is_empty() {
                    continue;
                }
                let attributes = attributes(&span.attributes);
                let role = role(&span, &attributes);
                incoming.push(Incoming {
                    trace_id: hex(&span.trace_id),
                    span_id: hex(&span.span_id),
                    parent_span_id: (!span.parent_span_id.is_empty()).then(|| hex(&span.parent_span_id)),
                    service: service.clone(),
                    language,
                    span,
                    attributes,
                    role,
                });
            }
        }
    }

    let parents = kept_parents(&incoming);
    let mut batch = Batch::default();
    for (index, item) in incoming.into_iter().enumerate() {
        let Some(parent) = &parents[index] else {
            continue;
        };
        let parent = parent.clone();
        push(&mut batch, item, parent);
    }
    batch
}

/// For each span: `None` when it is left out, else the parent it gets: the nearest kept span
/// above it in this request, or the parent it named when that one isn't here.
fn kept_parents(incoming: &[Incoming]) -> Vec<Option<Option<String>>> {
    let index_of: HashMap<(&str, &str), usize> = incoming
        .iter()
        .enumerate()
        .map(|(index, item)| ((item.trace_id.as_str(), item.span_id.as_str()), index))
        .collect();

    incoming
        .iter()
        .map(|item| {
            item.role.as_ref()?;
            let mut parent = item.parent_span_id.as_deref();
            // A chain longer than the request is a loop.
            for _ in 0..=incoming.len() {
                let Some(id) = parent else {
                    // The top of the tree is here; a kept trace may stand there, a span may not.
                    return matches!(item.role, Some(Role::Trace(_))).then_some(None);
                };
                let Some(&above) = index_of.get(&(item.trace_id.as_str(), id)) else {
                    return Some(Some(id.to_owned()));
                };
                if incoming[above].role.is_some() {
                    return Some(Some(id.to_owned()));
                }
                parent = incoming[above].parent_span_id.as_deref();
                if parent.is_none() && !matches!(item.role, Some(Role::Trace(_))) {
                    // Under a root that is left out, such as a tick.
                    return None;
                }
            }
            None
        })
        .collect()
}

fn push(batch: &mut Batch, item: Incoming, parent: Option<String>) {
    let Incoming {
        trace_id,
        span_id,
        service,
        language,
        span,
        mut attributes,
        role,
        ..
    } = item;
    let started_at = timestamp_from_nanos(span.start_time_unix_nano);
    #[expect(clippy::cast_precision_loss, reason = "milliseconds for people to read")]
    let duration_ms = span.end_time_unix_nano.saturating_sub(span.start_time_unix_nano) as f64 / 1_000_000.0;
    let failed = span
        .status
        .as_ref()
        .is_some_and(|status| status.code == StatusCode::Error as i32);
    let message = span
        .status
        .as_ref()
        .map(|status| status.message.clone())
        .filter(|message| !message.is_empty());

    for event in &span.events {
        let event_attributes = self::attributes(&event.attributes);
        let (kind, name, status) = if event.name == "exception" {
            let class = text(&event_attributes, "exception.type").unwrap_or_else(|| "exception".into());
            (SpanKind::Exception, class, SpanStatus::Error)
        } else {
            (SpanKind::Log, event.name.clone(), SpanStatus::Ok)
        };
        let id = crate::telemetry::sample::derived_id(&span_id, &event.time_unix_nano.to_string());
        batch.spans.push(Span {
            trace_id: trace_id.clone(),
            span_id: id,
            parent_span_id: Some(span_id.clone()),
            kind,
            name,
            started_at: timestamp_from_nanos(event.time_unix_nano),
            duration_ms: 0.0,
            status,
            fingerprint: None,
            location: None,
            attributes: Value::Object(event_attributes),
        });
    }

    match role {
        Some(Role::Trace(kind)) => {
            let (name, method, path, status) = match kind {
                TraceKind::Request => {
                    let method = text(&attributes, "http.request.method");
                    let path = text(&attributes, "url.path");
                    let name = text(&attributes, "http.route")
                        .map(|route| format!("{} {route}", method.as_deref().unwrap_or("HTTP")))
                        .unwrap_or_else(|| span.name.clone());
                    (name, method, path, int(&attributes, "http.response.status_code"))
                }
                TraceKind::Command => (span.name.clone(), None, None, int(&attributes, "process.exit.code")),
                TraceKind::Job | TraceKind::Schedule => (span.name.clone(), None, None, None),
            };
            let error = failed.then(|| message.clone().unwrap_or_else(|| "failed".into()));
            batch.traces.push(Trace {
                trace_id,
                span_id,
                parent_span_id: parent,
                kind,
                service,
                language,
                name,
                method,
                path,
                status,
                started_at,
                duration_ms,
                user_id: text(&attributes, "enduser.id").or_else(|| text(&attributes, "user.id")),
                error,
                n_plus_one: false,
                slow_queries: 0,
                duplicate_queries: 0,
                attributes: Value::Object(attributes),
            });
        }
        Some(Role::Span(kind)) => {
            let name = match kind {
                SpanKind::Query => text(&attributes, "db.query.text").unwrap_or_else(|| span.name.clone()),
                SpanKind::Http => match text(&attributes, "url.full") {
                    Some(url) => format!("{} {url}", span.name),
                    None => span.name.clone(),
                },
                _ => span.name.clone(),
            };
            if let Some(message) = &message {
                attributes.insert("error.message".into(), json!(message));
            }
            batch.spans.push(Span {
                trace_id,
                span_id,
                parent_span_id: parent,
                kind,
                fingerprint: (kind == SpanKind::Query).then(|| fingerprint(&name)),
                location: location(&attributes),
                name,
                started_at,
                duration_ms,
                status: if failed { SpanStatus::Error } else { SpanStatus::Ok },
                attributes: Value::Object(attributes),
            });
        }
        None => {}
    }
}

/// What a span becomes, from its kind and the attributes Laravel Rust, Laravel Go and the
/// OpenTelemetry conventions give it.
fn role(span: &opentelemetry_proto::tonic::trace::v1::Span, attributes: &Map<String, Value>) -> Option<Role> {
    let has = |key: &str| attributes.contains_key(key);
    let kind = OtelKind::try_from(span.kind).unwrap_or(OtelKind::Unspecified);

    if kind == OtelKind::Server || (has("http.route") && has("http.request.method") && kind != OtelKind::Client) {
        return Some(Role::Trace(TraceKind::Request));
    }
    if kind == OtelKind::Consumer || text(attributes, "messaging.operation.type").as_deref() == Some("process") {
        return Some(Role::Trace(TraceKind::Job));
    }
    if has("process.exit.code") || has("command") {
        return Some(Role::Trace(TraceKind::Command));
    }
    if has("task") {
        return Some(Role::Trace(TraceKind::Schedule));
    }
    if kind == OtelKind::Producer {
        return Some(Role::Span(SpanKind::Job));
    }

    let system = text(attributes, "db.system.name").or_else(|| text(attributes, "db.system"));
    if system.as_deref() == Some("redis") || span.name.starts_with("cache.") || has("cache.key") {
        return Some(Role::Span(SpanKind::Cache));
    }
    if system.is_some() || has("db.query.text") || has("db.statement") {
        let transaction = matches!(
            span.name.as_str(),
            "BEGIN" | "COMMIT" | "ROLLBACK" | "SAVEPOINT" | "RELEASE"
        );
        return Some(Role::Span(if transaction {
            SpanKind::Transaction
        } else {
            SpanKind::Query
        }));
    }
    if kind == OtelKind::Client && has("http.request.method") {
        return Some(Role::Span(SpanKind::Http));
    }
    if span.name.starts_with("mail.") {
        return Some(Role::Span(SpanKind::Mail));
    }
    if span.name.starts_with("sms.") {
        return Some(Role::Span(SpanKind::Notification));
    }
    None
}

fn location(attributes: &Map<String, Value>) -> Option<String> {
    let file = text(attributes, "code.file.path").or_else(|| text(attributes, "code.filepath"))?;
    // The place inside a framework or library says nothing about the app.
    if file.contains("/.cargo/registry/") || file.contains("/go/pkg/mod/") || file.contains("/vendor/") {
        return None;
    }
    let line = int(attributes, "code.line.number").or_else(|| int(attributes, "code.lineno"));
    Some(match line {
        Some(line) => format!("{file}:{line}"),
        None => file,
    })
}

fn attributes(list: &[KeyValue]) -> Map<String, Value> {
    list.iter()
        .map(|pair| (pair.key.clone(), value(pair.value.as_ref())))
        .collect()
}

fn value(value: Option<&AnyValue>) -> Value {
    match value.and_then(|value| value.value.as_ref()) {
        Some(Any::StringValue(text)) => json!(text),
        Some(Any::BoolValue(flag)) => json!(flag),
        Some(Any::IntValue(number)) => json!(number),
        Some(Any::DoubleValue(number)) => json!(number),
        Some(Any::ArrayValue(list)) => Value::Array(list.values.iter().map(|item| self::value(Some(item))).collect()),
        Some(Any::KvlistValue(map)) => Value::Object(attributes(&map.values)),
        Some(Any::BytesValue(bytes)) => json!(hex(bytes)),
        Some(Any::StringValueStrindex(_)) | None => Value::Null,
    }
}

fn text(attributes: &Map<String, Value>, key: &str) -> Option<String> {
    attributes.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn int(attributes: &Map<String, Value>, key: &str) -> Option<i32> {
    let value = attributes.get(key)?;
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        .and_then(|number| i32::try_from(number).ok())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;

    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

#[cfg(test)]
mod tests {
    use opentelemetry_proto::tonic::common::v1::any_value;
    use opentelemetry_proto::tonic::resource::v1::Resource;
    use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Status};

    use super::*;

    const TRACE: [u8; 16] = [0x4b; 16];

    fn kv(key: &str, value: any_value::Value) -> KeyValue {
        KeyValue {
            key: key.into(),
            value: Some(AnyValue { value: Some(value) }),
            ..Default::default()
        }
    }

    fn string(key: &str, value: &str) -> KeyValue {
        kv(key, any_value::Value::StringValue(value.into()))
    }

    fn span(
        id: u8,
        parent: Option<u8>,
        name: &str,
        kind: OtelKind,
        attributes: Vec<KeyValue>,
    ) -> opentelemetry_proto::tonic::trace::v1::Span {
        opentelemetry_proto::tonic::trace::v1::Span {
            trace_id: TRACE.to_vec(),
            span_id: vec![id; 8],
            parent_span_id: parent.map(|parent| vec![parent; 8]).unwrap_or_default(),
            name: name.into(),
            kind: kind as i32,
            start_time_unix_nano: 1_734_700_000_000_000_000 + u64::from(id) * 1_000_000,
            end_time_unix_nano: 1_734_700_000_000_000_000 + u64::from(id) * 1_000_000 + 2_000_000,
            attributes,
            ..Default::default()
        }
    }

    fn request(spans: Vec<opentelemetry_proto::tonic::trace::v1::Span>) -> ExportTraceServiceRequest {
        ExportTraceServiceRequest {
            resource_spans: vec![ResourceSpans {
                resource: Some(Resource {
                    attributes: vec![string("service.name", "shop"), string("telemetry.sdk.language", "rust")],
                    ..Default::default()
                }),
                scope_spans: vec![ScopeSpans {
                    spans,
                    ..Default::default()
                }],
                ..Default::default()
            }],
        }
    }

    fn laravel_rust_request() -> ExportTraceServiceRequest {
        request(vec![
            span(
                1,
                None,
                "GET /orders",
                OtelKind::Server,
                vec![
                    string("http.request.method", "GET"),
                    string("http.route", "/orders"),
                    string("url.path", "/orders"),
                    kv("http.response.status_code", any_value::Value::IntValue(200)),
                ],
            ),
            span(2, Some(1), "handle", OtelKind::Internal, vec![]),
            span(
                3,
                Some(2),
                "SELECT orders",
                OtelKind::Client,
                vec![
                    string("db.system.name", "sqlite"),
                    string("db.query.text", "select * from orders where id = ?"),
                ],
            ),
            span(
                4,
                Some(1),
                "cache.get",
                OtelKind::Internal,
                vec![
                    string("cache.key", "orders"),
                    kv("cache.hit", any_value::Value::BoolValue(false)),
                ],
            ),
            span(
                5,
                Some(1),
                "App\\Jobs\\Ship",
                OtelKind::Consumer,
                vec![string("messaging.operation.type", "process")],
            ),
            span(6, None, "duckdb-open", OtelKind::Internal, vec![]),
            span(
                7,
                Some(6),
                "SELECT x",
                OtelKind::Client,
                vec![string("db.system.name", "sqlite")],
            ),
        ])
    }

    #[test]
    fn a_laravel_rust_request_maps_to_a_trace_and_its_spans() {
        let batch = map(laravel_rust_request());

        assert_eq!(batch.traces.len(), 2);
        let request = &batch.traces[0];
        assert_eq!(request.kind, TraceKind::Request);
        assert_eq!(request.trace_id, "4b".repeat(16));
        assert_eq!(request.name, "GET /orders");
        assert_eq!(request.status, Some(200));
        assert_eq!(request.service.as_deref(), Some("shop"));
        assert_eq!(request.language, Some(Language::Rust));
        assert!((request.duration_ms - 2.0).abs() < f64::EPSILON);

        // The job continues the request's trace, under the span that queued it.
        let job = &batch.traces[1];
        assert_eq!(job.kind, TraceKind::Job);
        assert_eq!(job.parent_span_id.as_deref(), Some(request.span_id.as_str()));

        // The query hangs under the request, past the span that is left out.
        let query = batch.spans.iter().find(|span| span.kind == SpanKind::Query).unwrap();
        assert_eq!(query.parent_span_id.as_deref(), Some(request.span_id.as_str()));
        assert_eq!(query.name, "select * from orders where id = ?");
        assert!(batch.spans.iter().any(|span| span.kind == SpanKind::Cache));

        // The tick and its query are left out.
        assert_eq!(batch.spans.len(), 2);
    }

    #[test]
    fn protobuf_and_json_give_the_same_rows() {
        let request = laravel_rust_request();
        let from_protobuf = decode_protobuf(&request.encode_to_vec()).unwrap();
        let from_json = decode_json(serde_json::to_string(&request).unwrap().as_bytes()).unwrap();

        assert_eq!(from_protobuf.traces.len(), from_json.traces.len());
        assert_eq!(from_protobuf.spans.len(), from_json.spans.len());
        assert_eq!(from_protobuf.traces[0].span_id, from_json.traces[0].span_id);
    }

    #[test]
    fn otlp_json_as_the_spec_writes_it() {
        let body = json!({"resourceSpans": [{"resource": {"attributes": [{"key": "service.name", "value": {"stringValue": "api"}}]},
            "scopeSpans": [{"spans": [{"traceId": "5b8efff798038103d269b633813fc60c", "spanId": "eee19b7ec3c1b174",
                "name": "GET /", "kind": 2, "startTimeUnixNano": "1544712660000000000", "endTimeUnixNano": "1544712661000000000",
                "attributes": [{"key": "http.response.status_code", "value": {"intValue": "500"}}],
                "status": {"code": 2, "message": "boom"}}]}]}]});

        let batch = decode_json(body.to_string().as_bytes()).unwrap();

        assert_eq!(batch.traces[0].trace_id, "5b8efff798038103d269b633813fc60c");
        assert_eq!(batch.traces[0].status, Some(500));
        assert_eq!(batch.traces[0].error.as_deref(), Some("boom"));
        assert!((batch.traces[0].duration_ms - 1000.0).abs() < f64::EPSILON);
    }

    #[test]
    fn exceptions_become_spans_and_garbage_is_refused() {
        let mut failing = span(1, None, "GET /x", OtelKind::Server, vec![]);
        failing.status = Some(Status {
            message: "boom".into(),
            code: StatusCode::Error as i32,
        });
        failing.events.push(opentelemetry_proto::tonic::trace::v1::span::Event {
            time_unix_nano: failing.start_time_unix_nano,
            name: "exception".into(),
            attributes: vec![string("exception.type", "RuntimeError")],
            ..Default::default()
        });

        let batch = map(request(vec![failing]));

        assert_eq!(batch.spans[0].kind, SpanKind::Exception);
        assert_eq!(batch.spans[0].name, "RuntimeError");
        assert!(decode_protobuf(b"\xff\xff\xff").is_err());
    }
}
