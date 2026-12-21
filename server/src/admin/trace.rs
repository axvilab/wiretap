//! One trace: what it was, its spans on a time line, and the span picked from it in detail.

use std::time::Duration;

use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_duckdb as duck;
use navis::block::{
    Badge, Bar, Block, Button, Callout, Code, CodeLanguage, Detail, EmptyState, Grid, InputForm, JsonView, Row,
    Section, Text, Waterfall,
};
use navis::{Color, Columns, Done, Icon, Look, Notice, Page, PageContext, Span as GridSpan};
use serde_json::Value;

use crate::config::Wiretap;
use crate::http::handlers::traces::{queued_by, queued_jobs};
use crate::models::User;
use crate::retry::{self, Retried};
use crate::telemetry::tree::{self, Item, Node};
use crate::telemetry::{Language, Span, SpanKind, SpanStatus, Trace};

/// What the retry form sends: nothing, the job is in the page's address.
#[laravel::input]
#[validate(anyone)]
pub struct RetryJob {}

/// A row of the time line: a trace, a span, or spans of one N+1 loop drawn as one.
struct Line<'a> {
    item: &'a Item,
    depth: u8,
    /// The spans of a loop after the first.
    more: Vec<&'a Span>,
}

/// A trace at `/traces/{trace_id}`; `?span=` picks one of its spans.
#[navis::page(slug = "traces", label = "Trace")]
pub async fn trace(cx: PageContext<User>, Params(trace_id): Params<String>) -> navis::Result<Page> {
    let traces = duck::query!("SELECT * FROM traces WHERE trace_id = {trace_id} ORDER BY started_at")
        .select_as::<Trace>()
        .await?;
    let spans = duck::query!("SELECT * FROM spans WHERE trace_id = {trace_id} ORDER BY started_at")
        .select_as::<Span>()
        .await?;
    if traces.is_empty() && spans.is_empty() {
        return Ok(Page::new("Trace").add(
            EmptyState::new("No trace has this id")
                .description("It may be older than the data Wiretap keeps.")
                .icon(Icon::SearchX)
                .actions([Button::link(
                    "All requests",
                    navis::url::page::<super::requests::requests>(),
                )]),
        ));
    }
    let jobs = queued_jobs(&spans).await?;
    let parent = queued_by(&traces).await?;
    let mails = duck::query!("SELECT id, subject FROM mails WHERE trace_id = {trace_id} ORDER BY sent_at")
        .select_as::<(String, String)>()
        .await?;

    let root = traces.first().cloned();
    let failed: Vec<Trace> = traces
        .iter()
        .filter(|trace| retry::retryable(trace).is_some() || retry::failed_elsewhere(trace))
        .cloned()
        .collect();
    let tree = tree::build(traces, spans);
    let lines = lines(&tree);
    let start = lines
        .iter()
        .map(|line| started_at(line.item))
        .min()
        .unwrap_or(Timestamp::UNIX_EPOCH);
    let end = lines.iter().map(|line| ends_at(line)).max().unwrap_or(start);
    let picked = cx.query("span").map(str::to_owned);
    let selected = lines
        .iter()
        .find(|line| Some(span_id(line.item)) == picked.as_deref())
        .or_else(|| {
            lines
                .iter()
                .find(|line| matches!(line.item, Item::Span(span) if span.kind == SpanKind::Exception))
        })
        .or_else(|| {
            lines
                .iter()
                .find(|line| matches!(line.item, Item::Span(_)) && flagged(line.item))
        })
        .or_else(|| lines.first());

    let mut waterfall = Waterfall::new(between(start, end));
    for line in &lines {
        let picked = selected.is_some_and(|chosen| std::ptr::eq(chosen, line));
        waterfall = waterfall.bar(bar(line, start, &trace_id).when(picked, Bar::selected));
    }

    let title = root
        .as_ref()
        .map_or_else(|| format!("Trace {}", short(&trace_id)), heading);
    let mut page = Page::new(title).add(header(&cx, root.as_ref(), &trace_id));
    for warning in warnings(root.as_ref(), &lines) {
        page = page.add(warning);
    }
    let asked_retry = cx.query("retry");
    let set_up = laravel::config().section::<Wiretap>().retrying().is_some();
    for job in &failed {
        let asking = asked_retry == Some(job.span_id.as_str());
        page = page.add(failed_job(job, &trace_id, asking));
        if asking && set_up && retry::retryable(job).is_some() {
            page = page.add(InputForm::new().run(retry_job).submit_label("Retry the job"));
        }
    }
    page = page.add(
        Grid::new(Columns::Three)
            .add(
                Section::new("Time line")
                    .add(waterfall)
                    .span(GridSpan::Columns(Columns::Two)),
            )
            .when_some(selected, |grid, line| grid.add(details(&cx, line, start))),
    );
    if parent.is_some() || !jobs.is_empty() || !mails.is_empty() {
        page = page.add(linked(parent, &jobs, &mails));
    }
    Ok(page)
}

/// A failed job: a button that asks first, the question, or why it can't be retried from here.
fn failed_job(job: &Trace, trace_id: &str, asking: bool) -> Callout {
    let callout = Callout::new(format!("Failed job {}", job.name)).icon(Icon::RotateCcw);
    let Some(uuid) = retry::retryable(job) else {
        return callout.color(Color::Neutral).description(
            "Retrying from here is for PHP apps: Laravel Rust and Laravel Go give Wiretap no way to ask the app.",
        );
    };
    let config = laravel::config().section::<Wiretap>().clone();
    let Some((app_url, _)) = config.retrying() else {
        return callout.color(Color::Neutral).description(
            "To retry it from here, set WIRETAP_APP_URL and WIRETAP_REPLAY_SECRET on the server, and the same secret in the app.",
        );
    };
    if asking {
        return callout.color(Color::Warning).description(format!(
            "Retry it? The app at {app_url} runs queue:retry {uuid}: the job goes back on its queue with the same payload, so what it does happens again."
        )).actions([Button::link("Cancel", url_for(trace_id, Some(&job.span_id))).look(Look::Outline)]);
    }
    let ask = retry_url(trace_id, &job.span_id);
    callout
        .color(Color::Danger)
        .description(format!(
            "Its last attempt failed. The app keeps it as failed job {uuid}."
        ))
        .actions([Button::link("Retry…", ask).icon(Icon::RotateCcw)])
}

/// Asks the app to retry the job the page's address names, and says what came of it.
async fn retry_job(cx: PageContext<User>, Params(trace_id): Params<String>, _input: RetryJob) -> navis::Result<Done> {
    let Some(span_id) = cx.query("retry").map(str::to_owned) else {
        return Ok(Done::notice(Notice::new("No job to retry").color(Color::Danger)));
    };
    let job = duck::query!("SELECT * FROM traces WHERE trace_id = {trace_id} AND span_id = {span_id}")
        .select_as::<Trace>()
        .await?
        .into_iter()
        .next();
    let back = url_for(&trace_id, Some(&span_id));
    let Some(uuid) = job.as_ref().and_then(retry::retryable) else {
        return Ok(
            Done::redirect(back).and_notice(Notice::new("This job can't be retried from here").color(Color::Danger))
        );
    };
    let notice = match retry::retry(uuid).await {
        Retried::Queued => Notice::new("The job is back on the app's queue").color(Color::Success),
        Retried::NotFound => Notice::new("The app has no such failed job")
            .body("It was retried or deleted already.")
            .color(Color::Warning),
        Retried::NotConfigured => Notice::new("Retrying isn't set up")
            .body("Set WIRETAP_APP_URL and WIRETAP_REPLAY_SECRET on the server.")
            .color(Color::Danger),
        Retried::Refused(reason) => Notice::new("The app refused the retry")
            .body(reason)
            .color(Color::Danger),
        Retried::Unreachable(error) => Notice::new("The app can't be reached").body(error).color(Color::Danger),
    };
    Ok(Done::redirect(back).and_notice(notice))
}

fn encode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

/// The address of a trace's page, with one of its spans picked when given.
pub fn url_for(trace_id: &str, span: Option<&str>) -> String {
    let page = navis::url::page_for::<trace>(trace_id);
    match span {
        Some(span) => format!("{page}?span={}", encode(span)),
        None => page.into(),
    }
}

/// The trace's page with its failed job picked, asking whether to retry it.
pub fn retry_url(trace_id: &str, span_id: &str) -> String {
    format!("{}&retry={}", url_for(trace_id, Some(span_id)), encode(span_id))
}

/// The rows of the tree, parents before children; the spans of an N+1 loop under one parent
/// become one row.
fn lines(tree: &[Node]) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    walk(tree, 0, &mut lines);
    lines
}

fn walk<'a>(nodes: &'a [Node], depth: u8, lines: &mut Vec<Line<'a>>) {
    let mut index = 0;
    while index < nodes.len() {
        let node = &nodes[index];
        let mut line = Line {
            item: &node.item,
            depth,
            more: Vec::new(),
        };
        if let Item::Span(span) = &node.item
            && is_loop(span)
        {
            while let Some(Node {
                item: Item::Span(next),
                children,
            }) = nodes.get(index + 1)
                && children.is_empty()
                && is_loop(next)
                && next.fingerprint == span.fingerprint
                && next.location == span.location
            {
                line.more.push(next);
                index += 1;
            }
        }
        lines.push(line);
        walk(&node.children, depth.saturating_add(1), lines);
        index += 1;
    }
}

fn is_loop(span: &Span) -> bool {
    span.kind == SpanKind::Query && flag(&span.attributes, "n_plus_one")
}

fn flag(attributes: &Value, name: &str) -> bool {
    attributes.get(name).and_then(Value::as_bool).unwrap_or(false)
}

fn flagged(item: &Item) -> bool {
    match item {
        Item::Span(span) => {
            span.status == SpanStatus::Error
                || ["n_plus_one", "slow", "duplicate"]
                    .iter()
                    .any(|name| flag(&span.attributes, name))
        }
        Item::Trace(trace) => trace.error.is_some(),
    }
}

fn span_id(item: &Item) -> &str {
    match item {
        Item::Trace(trace) => &trace.span_id,
        Item::Span(span) => &span.span_id,
    }
}

fn started_at(item: &Item) -> Timestamp {
    match item {
        Item::Trace(trace) => trace.started_at,
        Item::Span(span) => span.started_at,
    }
}

fn took_ms(item: &Item) -> f64 {
    match item {
        Item::Trace(trace) => trace.duration_ms,
        Item::Span(span) => span.duration_ms,
    }
}

fn ends_at(line: &Line<'_>) -> Timestamp {
    let last = line.more.last().map_or_else(
        || end_of(started_at(line.item), took_ms(line.item)),
        |span| end_of(span.started_at, span.duration_ms),
    );
    last.max(started_at(line.item))
}

fn end_of(start: Timestamp, ms: f64) -> Timestamp {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a span's length in microseconds fits in i64"
    )]
    let micros = (ms.max(0.0) * 1000.0).round() as i64;
    start
        .checked_add(laravel::time::SignedDuration::from_micros(micros))
        .unwrap_or(start)
}

fn between(from: Timestamp, to: Timestamp) -> Duration {
    Duration::try_from(to.duration_since(from)).unwrap_or_default()
}

fn short(id: &str) -> String {
    id.chars().take(8).collect::<String>() + "…"
}

/// `GET /orders/42`, or the job, command or task.
fn heading(trace: &Trace) -> String {
    match (&trace.method, &trace.path) {
        (Some(method), Some(path)) => format!("{method} {path}"),
        _ => trace.name.clone(),
    }
}

fn language(language: Language) -> &'static str {
    match language {
        Language::Php => "PHP",
        Language::Rust => "Rust",
        Language::Go => "Go",
    }
}

/// The language as a badge, in a colour of its own wherever it shows.
fn language_badge(language: Language) -> Badge {
    let color = match language {
        Language::Php => Color::Primary,
        Language::Rust => Color::Warning,
        Language::Go => Color::Info,
    };
    Badge::new(self::language(language)).color(color)
}

fn kind_word(kind: SpanKind) -> &'static str {
    match kind {
        SpanKind::Query => "Query",
        SpanKind::Cache => "Cache",
        SpanKind::Http => "HTTP",
        SpanKind::Mail => "Mail",
        SpanKind::Log => "Log",
        SpanKind::Job => "Job pushed",
        SpanKind::View => "View",
        SpanKind::Exception => "Exception",
        SpanKind::Dump => "Dump",
        SpanKind::Notification => "Notification",
        SpanKind::Auth => "Auth",
        SpanKind::Gate => "Gate",
        SpanKind::Transaction => "Transaction",
        SpanKind::Model => "Model",
        SpanKind::Broadcast => "Broadcast",
        SpanKind::Validation => "Validation",
    }
}

/// The colour of a span's bar by what it is; a problem draws it in the colour of the problem.
fn color(item: &Item) -> Color {
    match item {
        Item::Trace(trace) if trace.error.is_some() => Color::Danger,
        Item::Trace(trace) if trace.kind == crate::telemetry::TraceKind::Job => Color::Success,
        Item::Trace(_) => Color::Primary,
        Item::Span(span) if span.status == SpanStatus::Error => Color::Danger,
        Item::Span(span) if flagged(item) && span.kind == SpanKind::Query => Color::Warning,
        Item::Span(span) => match span.kind {
            // The database
            SpanKind::Query | SpanKind::Transaction | SpanKind::Model => Color::Info,
            // What leaves the app
            SpanKind::Http | SpanKind::Mail | SpanKind::Notification | SpanKind::Broadcast => Color::Primary,
            // The queue
            SpanKind::Job => Color::Success,
            SpanKind::Exception => Color::Danger,
            // The app's own work
            SpanKind::Log
            | SpanKind::Dump
            | SpanKind::Validation
            | SpanKind::Cache
            | SpanKind::View
            | SpanKind::Auth
            | SpanKind::Gate => Color::Neutral,
        },
    }
}

fn label(item: &Item) -> String {
    let text = match item {
        Item::Trace(trace) => {
            let name = heading(trace);
            match trace.service.as_deref() {
                Some(service) if trace.parent_span_id.is_some() => format!("{name} · {service}"),
                _ => name,
            }
        }
        Item::Span(span) if span.kind == SpanKind::Query => {
            span.fingerprint.clone().unwrap_or_else(|| span.name.clone())
        }
        // The method and address say what it is; the scheme stays in the side panel
        Item::Span(span) if span.kind == SpanKind::Http => without_scheme(&span.name),
        Item::Span(span) => format!("{} · {}", kind_word(span.kind), span.name),
    };
    if text.chars().count() > 120 {
        text.chars().take(119).collect::<String>() + "…"
    } else {
        text
    }
}

/// `GET http://inventory:8002/stock` as `GET inventory:8002/stock`.
fn without_scheme(call: &str) -> String {
    let Some(at) = call.find("://") else {
        return call.to_owned();
    };
    let scheme_starts = call[..at].rfind(' ').map_or(0, |space| space + 1);
    format!("{}{}", &call[..scheme_starts], &call[at + 3..])
}

fn bar(line: &Line<'_>, start: Timestamp, trace_id: &str) -> Bar {
    let item = line.item;
    let began = between(start, started_at(item));
    let took = between(started_at(item), ends_at(line));
    let mut bar = Bar::new(label(item), began, took)
        .depth(line.depth)
        .color(color(item))
        .link(url_for(trace_id, Some(span_id(item))));
    if !line.more.is_empty() {
        bar = bar.badge(Badge::new(format!("N+1 ×{}", line.more.len() + 1)).color(Color::Warning));
    } else if let Item::Span(span) = item {
        if flag(&span.attributes, "slow") {
            bar = bar.badge(Badge::new("slow").color(Color::Warning));
        } else if flag(&span.attributes, "duplicate") {
            bar = bar.badge(Badge::new("duplicate").color(Color::Warning));
        }
    } else if let Item::Trace(trace) = item
        && let Some(language) = trace.language
    {
        bar = bar.badge(language_badge(language));
    }
    match item {
        Item::Span(span) => bar.when_some(span.location.clone(), Bar::note),
        Item::Trace(_) => bar,
    }
}

/// Method, status, duration, route, service and language, time.
fn header(cx: &PageContext<User>, root: Option<&Trace>, trace_id: &str) -> Row {
    let mut row = Row::new();
    if let Some(trace) = root {
        if let Some(status) = trace.status {
            let color = match status {
                500.. => Color::Danger,
                400..500 => Color::Warning,
                _ => Color::Success,
            };
            row = row.add(Badge::new(status).color(color));
        }
        row = row
            .add(Text::new(format!("{} ms", cx.number(trace.duration_ms, 1))))
            .when(trace.path.is_some(), |row| row.add(Text::new(trace.name.clone())))
            .when_some(trace.user_id.clone(), |row, user| {
                row.add(Text::new(format!("user #{user}")))
            })
            .when_some(trace.service.clone(), |row, service| row.add(Badge::new(service)))
            .when_some(trace.language, |row, language| row.add(language_badge(language)))
            .add(Text::new(cx.date_time(trace.started_at)));
    }
    row.add(Text::new(trace_id).mono().copyable().tooltip("The trace id"))
}

/// The trace's error and its N+1 loops, above the time line.
fn warnings(root: Option<&Trace>, lines: &[Line<'_>]) -> Vec<Block> {
    let mut warnings: Vec<Block> = Vec::new();
    if let Some(error) = root.and_then(|trace| trace.error.clone()) {
        warnings.push(
            Callout::new("Error")
                .description(error)
                .color(Color::Danger)
                .icon(Icon::CircleX)
                .into(),
        );
    }
    for line in lines.iter().filter(|line| !line.more.is_empty()) {
        let Item::Span(span) = line.item else {
            continue;
        };
        let query = span.fingerprint.clone().unwrap_or_else(|| span.name.clone());
        let place = span
            .location
            .as_deref()
            .map_or_else(String::new, |location| format!(" from {location}"));
        warnings.push(
            Callout::new("N+1")
                .description(format!(
                    "{query} ran {} times{place}. Load these rows with the rows they belong to, in one query.",
                    line.more.len() + 1
                ))
                .color(Color::Warning)
                .icon(Icon::TriangleExclamationPoint)
                .into(),
        );
    }
    warnings
}

/// The span picked: what it was, where it came from, its SQL, its error and its attributes.
fn details(cx: &PageContext<User>, line: &Line<'_>, start: Timestamp) -> Section {
    let item = line.item;
    let mut section = Section::new(match item {
        Item::Trace(_) => "The trace".to_owned(),
        Item::Span(span) => kind_word(span.kind).to_owned(),
    });

    let count = line.more.len() + 1;
    let mut figures = Grid::new(Columns::Two);
    if line.more.is_empty() {
        figures = figures.add(Detail::new(
            "Took",
            Text::new(format!("{} ms", cx.number(took_ms(item), 2))),
        ));
    } else {
        let all: Vec<f64> = std::iter::once(took_ms(item))
            .chain(line.more.iter().map(|span| span.duration_ms))
            .collect();
        figures = figures
            .add(Detail::new("Times", Text::new(count)))
            .add(Detail::new(
                "Together",
                Text::new(format!("{} ms", cx.number(all.iter().sum(), 2))),
            ))
            .add(Detail::new(
                "Slowest",
                Text::new(format!("{} ms", cx.number(all.iter().copied().fold(0.0, f64::max), 2))),
            ));
    }
    let began = between(start, started_at(item)).as_secs_f64() * 1000.0;
    figures = figures.add(Detail::new(
        "Began at",
        Text::new(format!("+{} ms", cx.number(began, 2))),
    ));
    section = section.add(figures);

    match item {
        Item::Trace(trace) => {
            section = section.add(Detail::new("Name", Text::new(trace.name.clone())));
            if trace.attributes.as_object().is_some_and(|map| !map.is_empty()) {
                section = section.add(Detail::new(
                    "Attributes",
                    JsonView::new(&trace.attributes).folded_from(1),
                ));
            }
        }
        Item::Span(span) => {
            if let Some(location) = &span.location {
                section = section.add(Detail::new("From", Text::new(location.clone()).mono()).copyable());
            }
            section = match span.kind {
                SpanKind::Query => section.add(Code::new(span.name.clone()).language(CodeLanguage::Sql).copyable()),
                SpanKind::Exception => exception(section, span),
                _ => section.add(Detail::new("Name", Text::new(span.name.clone()))),
            };
            if span.attributes.as_object().is_some_and(|map| !map.is_empty()) {
                section = section.add(Detail::new(
                    "Attributes",
                    JsonView::new(&span.attributes).folded_from(1),
                ));
            }
        }
    }
    section
}

/// An exception's class and message, and its stack as the app sent it.
fn exception(section: Section, span: &Span) -> Section {
    let message = span
        .attributes
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let section = section.add(
        Callout::new(span.name.clone())
            .description(message)
            .color(Color::Danger),
    );
    match span.attributes.get("trace").or_else(|| span.attributes.get("stack")) {
        Some(Value::String(stack)) => section.add(Code::new(stack.clone()).copyable()),
        Some(Value::Array(frames)) => {
            let stack = frames
                .iter()
                .map(|frame| match frame {
                    Value::String(text) => text.clone(),
                    Value::Object(frame) => {
                        let file = frame.get("file").and_then(Value::as_str).unwrap_or("?");
                        let line = frame.get("line").map(Value::to_string).unwrap_or_default();
                        let call = frame.get("function").and_then(Value::as_str).unwrap_or_default();
                        format!("{file}:{line} {call}")
                    }
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join("\n");
            section.add(Code::new(stack).copyable())
        }
        _ => section,
    }
}

/// The trace that queued this one, the jobs it queued, and the mail it sent.
fn linked(parent: Option<String>, jobs: &[Trace], mails: &[(String, String)]) -> Section {
    let mut row = Row::new();
    if let Some(parent) = parent {
        row = row.add(
            Button::link("Queued by", url_for(&parent, None))
                .look(Look::Outline)
                .icon(Icon::CornerLeftUp),
        );
    }
    for job in jobs {
        row = row.add(
            Button::link(job.name.clone(), url_for(&job.trace_id, None))
                .look(Look::Outline)
                .icon(Icon::Layers),
        );
    }
    for (id, subject) in mails {
        row = row.add(
            Button::link(subject.clone(), super::mails::url_for(id))
                .look(Look::Outline)
                .icon(Icon::Mail),
        );
    }
    Section::new("Linked").add(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outgoing_call_is_labelled_without_its_scheme() {
        assert_eq!(
            without_scheme("GET http://inventory:8002/api/stock"),
            "GET inventory:8002/api/stock"
        );
        assert_eq!(
            without_scheme("POST https://api.example.com/v1?a=http://b"),
            "POST api.example.com/v1?a=http://b"
        );
        assert_eq!(without_scheme("GET /relative"), "GET /relative");
    }
}
