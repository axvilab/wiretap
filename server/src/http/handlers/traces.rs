use laravel::prelude::*;
use laravel_duckdb as duck;
use serde::Serialize;

use crate::telemetry::tree::{self, Node};
use crate::telemetry::{Span, Trace};

#[laravel::query]
pub struct ListQuery {
    #[default = 50]
    #[validate(min_value(1), max_value(500))]
    limit: u32,
}

/// The newest traces, newest first.
pub async fn index(Query(query): Query<ListQuery>) -> laravel::Result<Json<Vec<Trace>>> {
    let limit = query.limit;
    let traces = duck::query!("SELECT * FROM traces ORDER BY started_at DESC LIMIT {limit}")
        .select_as::<Trace>()
        .await?;

    Ok(Json(traces))
}

#[derive(Serialize)]
pub struct Detail {
    pub trace_id: String,
    /// The requests, jobs, commands and tasks of this trace id, oldest first.
    pub traces: Vec<Trace>,
    /// Those with their spans, each under its parent.
    pub tree: Vec<Node>,
    /// Jobs that run as traces of their own and that this trace queued (format v1).
    pub jobs: Vec<Trace>,
    /// The trace that queued this one, when it runs as a trace of its own (format v1).
    pub queued_by: Option<String>,
}

/// A trace with its spans as a tree, and the traces it is linked to.
pub async fn show(Params(trace_id): Params<String>) -> laravel::Result<Json<Detail>> {
    let traces = duck::query!("SELECT * FROM traces WHERE trace_id = {trace_id} ORDER BY started_at")
        .select_as::<Trace>()
        .await?;
    let spans = duck::query!("SELECT * FROM spans WHERE trace_id = {trace_id} ORDER BY started_at")
        .select_as::<Span>()
        .await?;
    if traces.is_empty() && spans.is_empty() {
        laravel::abort!(404);
    }

    let jobs = queued_jobs(&spans).await?;
    let queued_by = queued_by(&traces).await?;

    Ok(Json(Detail {
        trace_id,
        tree: tree::build(traces.clone(), spans),
        traces,
        jobs,
        queued_by,
    }))
}

/// A v1 job runs as a trace of its own; the job span of the trace that queued it and the job's
/// trace share the job's uuid.
pub async fn queued_jobs(spans: &[Span]) -> duck::Result<Vec<Trace>> {
    let uuids: Vec<String> = spans
        .iter()
        .filter_map(|span| span.attributes.get("job_uuid").and_then(|uuid| uuid.as_str()))
        .filter(|uuid| !uuid.is_empty())
        .map(str::to_owned)
        .collect();
    if uuids.is_empty() {
        return Ok(Vec::new());
    }

    duck::query!(
        "SELECT * FROM traces
         WHERE kind = 'job' AND json_extract_string(attributes, '$.job_uuid') IN ({...uuids})
         ORDER BY started_at"
    )
    .select_as::<Trace>()
    .await
}

pub async fn queued_by(traces: &[Trace]) -> duck::Result<Option<String>> {
    let Some(uuid) = traces
        .iter()
        .find_map(|trace| trace.attributes.get("job_uuid").and_then(|uuid| uuid.as_str()))
        .filter(|uuid| !uuid.is_empty())
    else {
        return Ok(None);
    };

    duck::query!(
        "SELECT trace_id FROM spans
         WHERE kind = 'job' AND json_extract_string(attributes, '$.job_uuid') = {uuid}
         LIMIT 1"
    )
    .scalar::<String>()
    .await
}
