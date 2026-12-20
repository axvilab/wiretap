//! The rows of one trace id put back together as a tree: each trace and span under its parent.

use std::collections::{HashMap, HashSet};

use laravel::time::Timestamp;
use serde::Serialize;

use super::{Span, Trace};

/// One trace or span with what hangs under it.
#[derive(Debug, Serialize)]
pub struct Node {
    #[serde(flatten)]
    pub item: Item,
    pub children: Vec<Node>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Item {
    Trace(Trace),
    Span(Span),
}

impl Item {
    fn span_id(&self) -> &str {
        match self {
            Self::Trace(trace) => &trace.span_id,
            Self::Span(span) => &span.span_id,
        }
    }

    fn parent_span_id(&self) -> Option<&str> {
        match self {
            Self::Trace(trace) => trace.parent_span_id.as_deref(),
            Self::Span(span) => span.parent_span_id.as_deref(),
        }
    }

    fn started_at(&self) -> Timestamp {
        match self {
            Self::Trace(trace) => trace.started_at,
            Self::Span(span) => span.started_at,
        }
    }
}

/// The tree of a trace id's rows. A row whose parent isn't among them is a root; roots and
/// children come in the order they started.
pub fn build(traces: Vec<Trace>, spans: Vec<Span>) -> Vec<Node> {
    let mut items: Vec<Item> = traces
        .into_iter()
        .map(Item::Trace)
        .chain(spans.into_iter().map(Item::Span))
        .collect();
    items.sort_by_key(Item::started_at);

    let ids: HashSet<String> = items.iter().map(|item| item.span_id().to_owned()).collect();
    let mut children: HashMap<String, Vec<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for (index, item) in items.iter().enumerate() {
        match item.parent_span_id() {
            Some(parent) if parent != item.span_id() && ids.contains(parent) => {
                children.entry(parent.to_owned()).or_default().push(index);
            }
            _ => roots.push(index),
        }
    }

    let mut slots: Vec<Option<Item>> = items.into_iter().map(Some).collect();
    let mut placed = HashSet::new();
    let mut tree: Vec<Node> = roots
        .into_iter()
        .filter_map(|index| node(index, &mut slots, &children, &mut placed))
        .collect();

    // Rows caught in a loop of parents have no root; show them at the top rather than lose them.
    for index in 0..slots.len() {
        if let Some(node) = node(index, &mut slots, &children, &mut placed) {
            tree.push(node);
        }
    }
    tree
}

fn node(
    index: usize,
    slots: &mut [Option<Item>],
    children: &HashMap<String, Vec<usize>>,
    placed: &mut HashSet<String>,
) -> Option<Node> {
    let item = slots[index].take()?;
    // Two rows with the same span id: the children go under the first.
    let below = if placed.insert(item.span_id().to_owned()) {
        children.get(item.span_id()).cloned().unwrap_or_default()
    } else {
        Vec::new()
    };
    let children = below
        .into_iter()
        .filter_map(|child| node(child, slots, children, placed))
        .collect();
    Some(Node { item, children })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::telemetry::{SpanKind, SpanStatus, TraceKind, timestamp_from_seconds};

    fn trace(span_id: &str, parent: Option<&str>, at: f64) -> Trace {
        Trace {
            trace_id: "t".into(),
            span_id: span_id.into(),
            parent_span_id: parent.map(Into::into),
            kind: TraceKind::Request,
            service: None,
            language: None,
            name: span_id.into(),
            method: None,
            path: None,
            status: None,
            started_at: timestamp_from_seconds(at),
            duration_ms: 0.0,
            user_id: None,
            error: None,
            n_plus_one: false,
            slow_queries: 0,
            duplicate_queries: 0,
            attributes: json!({}),
        }
    }

    fn span(span_id: &str, parent: &str, at: f64) -> Span {
        Span {
            trace_id: "t".into(),
            span_id: span_id.into(),
            parent_span_id: Some(parent.into()),
            kind: SpanKind::Query,
            name: span_id.into(),
            started_at: timestamp_from_seconds(at),
            duration_ms: 0.0,
            status: SpanStatus::Ok,
            fingerprint: None,
            location: None,
            attributes: json!({}),
        }
    }

    fn shape(nodes: &[Node]) -> Vec<String> {
        nodes
            .iter()
            .map(|node| {
                let below = shape(&node.children);
                if below.is_empty() {
                    node.item.span_id().to_owned()
                } else {
                    format!("{}[{}]", node.item.span_id(), below.join(","))
                }
            })
            .collect()
    }

    #[test]
    fn spans_and_a_job_hang_under_their_request() {
        let tree = build(
            vec![trace("req", None, 1.0), trace("job", Some("q2"), 2.0)],
            vec![
                span("q2", "req", 1.2),
                span("q1", "req", 1.1),
                span("q3", "job", 2.1),
                span("orphan", "gone", 0.5),
            ],
        );

        assert_eq!(shape(&tree), ["orphan", "req[q1,q2[job[q3]]]"]);
    }

    #[test]
    fn a_loop_of_parents_still_shows_every_row() {
        let tree = build(vec![], vec![span("a", "b", 1.0), span("b", "a", 2.0)]);

        assert_eq!(shape(&tree), ["a[b]"]);
    }

    #[test]
    fn rows_serialize_with_their_type() {
        let tree = build(vec![trace("req", None, 1.0)], vec![]);
        let json = serde_json::to_value(&tree).unwrap();

        assert_eq!(json[0]["type"], "trace");
        assert_eq!(json[0]["kind"], "request");
        assert_eq!(json[0]["children"], json!([]));
    }
}
