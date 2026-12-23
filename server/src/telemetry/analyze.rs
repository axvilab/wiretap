//! What Wiretap works out about the queries of a trace as it arrives: their fingerprints, N+1
//! loops, duplicates and slow queries.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::{Span, SpanKind, Trace};

/// A query at least this long is slow.
pub const SLOW_QUERY_MS: f64 = 100.0;

/// The same query from the same place, with different values, this many times is an N+1 loop.
pub const N_PLUS_ONE_AT: usize = 5;

/// What the adapters send in place of a secret value.
const MASK: &str = "***";

/// The query with its values taken out, so the same query with other values looks the same:
/// strings and numbers become `?`, `$1` becomes `?`, `IN (?, ?, ?)` becomes `IN (?)`, and
/// whitespace shrinks to one space.
pub fn fingerprint(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                // A string, with '' for a quote inside it.
                while let Some(inner) = chars.next() {
                    if inner == '\'' {
                        if chars.peek() == Some(&'\'') {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
                out.push('?');
            }
            '$' if chars.peek().is_some_and(char::is_ascii_digit) => {
                while chars.peek().is_some_and(char::is_ascii_digit) {
                    chars.next();
                }
                out.push('?');
            }
            c if c.is_ascii_digit() && !ends_with_word(&out) => {
                while chars.peek().is_some_and(|next| next.is_ascii_digit() || *next == '.') {
                    chars.next();
                }
                out.push('?');
            }
            c if c.is_whitespace() => {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }

    collapse_lists(out.trim_end())
}

/// Whether the text ends inside a word, so a digit there is part of a name such as `t1`.
fn ends_with_word(text: &str) -> bool {
    text.chars()
        .last()
        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '"' || c == '`')
}

/// `(?, ?, ?)` becomes `(?)`.
fn collapse_lists(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut rest = sql;
    while let Some(start) = rest.find("(?") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let list_end = after
            .char_indices()
            .find(|(_, c)| !matches!(c, ',' | ' ' | '?'))
            .map_or(after.len(), |(index, _)| index);
        if after[list_end..].starts_with(')') {
            out.push_str("(?)");
            rest = &after[list_end + 1..];
        } else {
            out.push_str("(?");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn is_select(fingerprint: &str) -> bool {
    let start: String = fingerprint.trim_start_matches('(').chars().take(6).collect();
    start.eq_ignore_ascii_case("select") || start.get(..4).is_some_and(|w| w.eq_ignore_ascii_case("with"))
}

/// Sets the query flags of each trace and its query spans.
///
/// A query belongs to the trace it sits in, following parents; a query whose trace isn't among
/// `traces` counts for nothing. Spans get `n_plus_one`, `duplicate` and `slow` in their
/// attributes; traces get `n_plus_one`, `duplicate_queries` and `slow_queries`.
pub fn flag_queries(traces: &mut [Trace], spans: &mut [Span]) {
    let owners = owners(traces, spans);
    let mut by_trace: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, span) in spans.iter().enumerate() {
        if span.kind == SpanKind::Query
            && let Some(owner) = owners[index]
        {
            by_trace.entry(owner).or_default().push(index);
        }
    }

    for (trace, queries) in by_trace {
        let flags = flag_trace(spans, &queries);
        let trace = &mut traces[trace];
        trace.n_plus_one = flags.n_plus_one;
        trace.slow_queries = flags.slow;
        trace.duplicate_queries = flags.duplicates;
    }
}

struct Flags {
    n_plus_one: bool,
    slow: i32,
    duplicates: i32,
}

fn flag_trace(spans: &mut [Span], queries: &[usize]) -> Flags {
    let mut flags = Flags {
        n_plus_one: false,
        slow: 0,
        duplicates: 0,
    };

    // Same SELECT from the same place: N+1 when the values differ often enough.
    let mut places: HashMap<(String, Option<String>), Vec<usize>> = HashMap::new();
    // Same SELECT with the same values: every one after the first is a duplicate.
    let mut repeats: HashMap<(String, String), Vec<usize>> = HashMap::new();

    for &index in queries {
        let span = &spans[index];
        if span.duration_ms >= SLOW_QUERY_MS {
            flags.slow += 1;
            mark(&mut spans[index], "slow");
        }
        let span = &spans[index];
        let Some(fingerprint) = span.fingerprint.clone() else {
            continue;
        };
        if !is_select(&fingerprint) {
            continue;
        }
        places
            .entry((fingerprint.clone(), span.location.clone()))
            .or_default()
            .push(index);
        if let Some(values) = values(span) {
            repeats.entry((fingerprint, values)).or_default().push(index);
        }
    }

    for group in places.values() {
        let values: HashSet<Option<String>> = group.iter().map(|&index| values(&spans[index])).collect();
        // Without values, as from OpenTelemetry or when they are masked, each query counts as different.
        let different = if values.contains(&None) {
            group.len()
        } else {
            values.len()
        };
        if different >= N_PLUS_ONE_AT {
            flags.n_plus_one = true;
            for &index in group {
                mark(&mut spans[index], "n_plus_one");
            }
        }
    }

    for group in repeats.values().filter(|group| group.len() > 1) {
        for &index in &group[1..] {
            flags.duplicates += 1;
            mark(&mut spans[index], "duplicate");
        }
    }

    flags
}

/// The values of a query, or `None` when they aren't known: not sent, or masked by the app.
fn values(span: &Span) -> Option<String> {
    let bindings = span.attributes.get("bindings").filter(|bindings| !bindings.is_null())?;
    let masked = |value: &Value| value.as_str() == Some(MASK);
    let hidden = match bindings {
        Value::Array(values) => values.iter().any(masked),
        Value::Object(values) => values.values().any(masked),
        _ => false,
    };
    (!hidden).then(|| bindings.to_string())
}

fn mark(span: &mut Span, flag: &str) {
    if !span.attributes.is_object() {
        span.attributes = Value::Object(serde_json::Map::new());
    }
    if let Value::Object(attributes) = &mut span.attributes {
        attributes.insert(flag.to_owned(), Value::Bool(true));
    }
}

/// For each span, the index of the trace it belongs to, following parents within the batch.
fn owners(traces: &[Trace], spans: &[Span]) -> Vec<Option<usize>> {
    let trace_of: HashMap<(&str, &str), usize> = traces
        .iter()
        .enumerate()
        .map(|(index, trace)| ((trace.trace_id.as_str(), trace.span_id.as_str()), index))
        .collect();
    let parent_of: HashMap<(&str, &str), Option<&str>> = spans
        .iter()
        .map(|span| {
            (
                (span.trace_id.as_str(), span.span_id.as_str()),
                span.parent_span_id.as_deref(),
            )
        })
        .collect();

    spans
        .iter()
        .map(|span| {
            let trace_id = span.trace_id.as_str();
            let mut parent = span.parent_span_id.as_deref();
            // A chain longer than the batch is a loop.
            for _ in 0..=spans.len() {
                let id = parent?;
                if let Some(&trace) = trace_of.get(&(trace_id, id)) {
                    return Some(trace);
                }
                parent = *parent_of.get(&(trace_id, id))?;
            }
            None
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use laravel::time::Timestamp;
    use serde_json::json;

    use super::*;
    use crate::telemetry::{SpanStatus, TraceKind};

    #[test]
    fn fingerprints_take_values_out() {
        assert_eq!(
            fingerprint("select * from users where id = 5 and name = 'O''Brien'"),
            "select * from users where id = ? and name = ?"
        );
        assert_eq!(
            fingerprint("SELECT *\n  FROM t1 WHERE a IN (1, 2,3)"),
            "SELECT * FROM t1 WHERE a IN (?)"
        );
        assert_eq!(
            fingerprint("select * from posts where id in (?, ?, ?)"),
            "select * from posts where id in (?)"
        );
        assert_eq!(fingerprint("select $1, $2 from x"), "select ?, ? from x");
        assert_eq!(fingerprint("select 1.25"), "select ?");
    }

    #[test]
    fn a_function_call_is_not_a_list() {
        assert_eq!(fingerprint("select count(?) from x"), "select count(?) from x");
        assert_eq!(
            fingerprint("select coalesce(?, a) from x"),
            "select coalesce(?, a) from x"
        );
    }

    fn trace() -> Trace {
        Trace {
            trace_id: "t".into(),
            span_id: "root".into(),
            parent_span_id: None,
            kind: TraceKind::Request,
            service: None,
            language: None,
            name: "/".into(),
            method: None,
            path: None,
            status: None,
            started_at: Timestamp::UNIX_EPOCH,
            duration_ms: 0.0,
            user_id: None,
            error: None,
            n_plus_one: false,
            slow_queries: 0,
            duplicate_queries: 0,
            attributes: json!({}),
        }
    }

    fn query(id: &str, parent: &str, sql: &str, bindings: Value, took: f64) -> Span {
        Span {
            trace_id: "t".into(),
            span_id: id.into(),
            parent_span_id: Some(parent.into()),
            kind: SpanKind::Query,
            name: sql.into(),
            started_at: Timestamp::UNIX_EPOCH,
            duration_ms: took,
            status: SpanStatus::Ok,
            fingerprint: Some(fingerprint(sql)),
            location: Some("app/Http/Posts.php:12".into()),
            attributes: json!({ "bindings": bindings }),
        }
    }

    #[test]
    fn a_loop_with_different_values_is_n_plus_one() {
        let mut traces = [trace()];
        let mut spans: Vec<Span> = (1..=5)
            .map(|i| {
                query(
                    &format!("q{i}"),
                    "root",
                    "select * from authors where id = ?",
                    json!([i]),
                    1.0,
                )
            })
            .collect();

        flag_queries(&mut traces, &mut spans);

        assert!(traces[0].n_plus_one);
        assert_eq!(traces[0].duplicate_queries, 0);
        assert_eq!(spans[0].attributes["n_plus_one"], json!(true));
    }

    #[test]
    fn the_same_values_again_are_duplicates_not_n_plus_one() {
        let mut traces = [trace()];
        let mut spans: Vec<Span> = (1..=5)
            .map(|i| {
                query(
                    &format!("q{i}"),
                    "root",
                    "select * from settings where id = ?",
                    json!([1]),
                    1.0,
                )
            })
            .collect();

        flag_queries(&mut traces, &mut spans);

        assert!(!traces[0].n_plus_one);
        assert_eq!(traces[0].duplicate_queries, 4);
        assert!(spans[0].attributes.get("duplicate").is_none());
        assert_eq!(spans[1].attributes["duplicate"], json!(true));
    }

    #[test]
    fn a_loop_over_a_masked_column_is_n_plus_one_not_duplicates() {
        let mut traces = [trace()];
        let mut spans: Vec<Span> = (1..=5)
            .map(|i| {
                query(
                    &format!("q{i}"),
                    "root",
                    "select * from users where email = ?",
                    json!(["***"]),
                    1.0,
                )
            })
            .collect();

        flag_queries(&mut traces, &mut spans);

        assert!(traces[0].n_plus_one);
        assert_eq!(traces[0].duplicate_queries, 0);
    }

    #[test]
    fn writes_are_never_duplicates_and_slow_queries_count() {
        let mut traces = [trace()];
        let mut spans = vec![
            query("a", "root", "insert into logs values (?)", json!([1]), 1.0),
            query("b", "root", "insert into logs values (?)", json!([1]), 1.0),
            query("c", "a", "select pg_sleep(1)", json!([]), 1000.0),
        ];

        flag_queries(&mut traces, &mut spans);

        assert_eq!(traces[0].duplicate_queries, 0);
        assert_eq!(traces[0].slow_queries, 1);
        assert_eq!(spans[2].attributes["slow"], json!(true));
    }

    #[test]
    fn queries_without_values_count_by_repetition() {
        let mut traces = [trace()];
        let mut spans: Vec<Span> = (1..=5)
            .map(|i| {
                let mut span = query(
                    &format!("q{i}"),
                    "root",
                    "SELECT * FROM authors WHERE id = ?",
                    Value::Null,
                    1.0,
                );
                span.attributes = json!({});
                span
            })
            .collect();

        flag_queries(&mut traces, &mut spans);

        assert!(traces[0].n_plus_one);
        assert_eq!(traces[0].duplicate_queries, 0);
    }
}
