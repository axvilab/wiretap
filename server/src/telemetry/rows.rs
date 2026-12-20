//! One struct per DuckDB table: what ingest writes and what the read API returns.

use laravel::time::Timestamp;
use laravel_duckdb as duck;
use serde::Serialize;
use serde_json::Value;

use super::{CheckKind, Language, SpanKind, SpanStatus, TraceKind};

/// A row of `traces`: a request, job, command or scheduled task.
#[derive(Clone, Debug, Serialize, duck::FromRow, duck::IntoRow)]
pub struct Trace {
    pub trace_id: String,
    /// The id of the span this trace is; spans inside it name it as their parent.
    pub span_id: String,
    /// The span this one continues, such as the request that queued a job.
    pub parent_span_id: Option<String>,
    pub kind: TraceKind,
    pub service: Option<String>,
    pub language: Option<Language>,
    /// The route, job class, command or task.
    pub name: String,
    pub method: Option<String>,
    pub path: Option<String>,
    /// The HTTP status of a request, the exit code of a command.
    pub status: Option<i32>,
    pub started_at: Timestamp,
    pub duration_ms: f64,
    pub user_id: Option<String>,
    pub error: Option<String>,
    pub n_plus_one: bool,
    pub slow_queries: i32,
    pub duplicate_queries: i32,
    pub attributes: Value,
}

/// A row of `spans`: one thing inside a trace.
#[derive(Clone, Debug, Serialize, duck::FromRow, duck::IntoRow)]
pub struct Span {
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub kind: SpanKind,
    /// The SQL of a query, the key of a cache call, the class of an exception...
    pub name: String,
    pub started_at: Timestamp,
    pub duration_ms: f64,
    pub status: SpanStatus,
    /// A query with its values taken out.
    pub fingerprint: Option<String>,
    /// `file:line` of the code that made the span.
    pub location: Option<String>,
    pub attributes: Value,
}

/// A row of `mails`: an email an app sent, from its payload or caught by the SMTP port.
#[derive(Clone, Debug, Serialize, duck::FromRow, duck::IntoRow)]
pub struct Mail {
    pub id: String,
    pub trace_id: Option<String>,
    pub from: String,
    /// The addresses, as a JSON list.
    pub to: Value,
    pub cc: Value,
    /// Recipients that no header names: those of the SMTP envelope only.
    pub bcc: Value,
    pub subject: String,
    pub html: Option<String>,
    pub text: Option<String>,
    /// Each header as `{"name": .., "value": ..}`, in order; empty for mail from a payload.
    pub headers: Value,
    /// Name, content type and size of each attachment, as a JSON list.
    pub attachments: Value,
    /// The bytes of the message as it came over SMTP.
    pub size: Option<i64>,
    /// The `Message-ID` of a caught mail; for mail from a payload, the id the app's mailer
    /// reported, which is the caught mail's `id` when it went through the SMTP port.
    pub message_id: Option<String>,
    pub sent_at: Timestamp,
}

impl Mail {
    /// A new id for a mail.
    pub fn new_id() -> String {
        laravel::str::uuid7().to_string()
    }
}

/// A row of `checks`: one check of a watched site.
#[derive(Clone, Debug, Serialize, duck::FromRow, duck::IntoRow)]
pub struct Check {
    pub site_id: i64,
    pub kind: CheckKind,
    pub checked_at: Timestamp,
    pub ok: bool,
    /// How long the site took to answer; none for a heartbeat or a failed connection.
    pub duration_ms: Option<f64>,
    /// What was seen, such as `200 OK` or `expires 2027-03-01`, or why the check failed.
    pub detail: Option<String>,
}

/// What one payload turns into.
#[derive(Debug, Default)]
pub struct Batch {
    pub traces: Vec<Trace>,
    pub spans: Vec<Span>,
    pub mails: Vec<Mail>,
}

impl Batch {
    pub fn is_empty(&self) -> bool {
        self.traces.is_empty() && self.spans.is_empty() && self.mails.is_empty()
    }

    /// Keeps only the rows of traces `keep` accepts.
    pub fn retain_traces(&mut self, mut keep: impl FnMut(&str) -> bool) {
        let mut decided = std::collections::HashMap::new();
        let mut keeps = |trace_id: &str| *decided.entry(trace_id.to_owned()).or_insert_with(|| keep(trace_id));
        self.traces.retain(|trace| keeps(&trace.trace_id));
        self.spans.retain(|span| keeps(&span.trace_id));
        self.mails
            .retain(|mail| mail.trace_id.as_deref().is_none_or(&mut keeps));
    }
}
