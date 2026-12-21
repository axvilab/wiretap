//! What got slow over the period: the time of requests on a chart, the routes and jobs by their
//! times, the queries that cost most, and the N+1 loops.

use laravel::prelude::Query;
use laravel::time::Timestamp;
use laravel_duckdb::{self as duck, QueryBuilder};
use navis::block::{Block, Button, Card, Chart, CodeLanguage, DataTable, Grid, Section, Text};
use navis::{
    CanFilter, CanGroup, CanSearch, CanSort, CanTab, CanTotal, Color, Columns, Direction, Icon, Look, Page,
    PageContext, PageSize, Rows, Screen, Size, Table, TableAsk, TableData, Weight,
};
use navis_duckdb::Sql;

use super::home::short;
use super::period::{self, Period, PeriodQuery};
use super::queries::{self, QueryRow};
use crate::models::User;
use crate::telemetry::TraceKind;

/// A route, or a job, over the period.
#[derive(Clone, Debug, duck::FromRow, navis::TableRow)]
pub struct RouteRow {
    #[table_row(key)]
    pub key: String,
    pub route: String,
    pub kind: TraceKind,
    pub runs: i64,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    /// How the p95 moved since the period before, in per cent.
    pub change: Option<f64>,
    pub errors: i64,
    /// Runs with an N+1 loop.
    pub n_plus_one: i64,
    /// The slowest run.
    pub trace_id: String,
    pub span_id: String,
}

/// Requests and jobs from `since` on, by route or job, with the p95 of the period before.
fn routes(since: Timestamp, before: Timestamp) -> Sql {
    Sql::new(
        "WITH now_ AS (
            SELECT kind, name, count(*) AS runs, quantile_cont(duration_ms, 0.5) AS median_ms,
                quantile_cont(duration_ms, 0.95) AS p95_ms, max(duration_ms) AS max_ms,
                count(*) FILTER (WHERE status >= 500 OR error IS NOT NULL) AS errors,
                count(*) FILTER (WHERE n_plus_one) AS n_plus_one,
                arg_max(trace_id, duration_ms) AS trace_id, arg_max(span_id, duration_ms) AS span_id
            FROM traces WHERE kind IN ('request', 'job') AND started_at >= ",
    )
    .bind(since)
    .push(
        " GROUP BY kind, name),
        before AS (
            SELECT kind, name, quantile_cont(duration_ms, 0.95) AS p95
            FROM traces WHERE kind IN ('request', 'job') AND started_at >= ",
    )
    .bind(before)
    .push(" AND started_at < ")
    .bind(since)
    // `+ 0.0` turns the -0 that rounding a small fall gives into 0
    .push(
        " GROUP BY kind, name)
        SELECT md5(now_.kind || ' ' || now_.name) AS key, now_.name AS route, now_.kind, runs, median_ms, p95_ms,
            max_ms, CASE WHEN before.p95 > 0 THEN round((p95_ms - before.p95) / before.p95 * 100) + 0.0 END AS change,
            errors, n_plus_one, trace_id, span_id
        FROM now_ LEFT JOIN before ON before.kind = now_.kind AND before.name = now_.name",
    )
}

#[derive(Default)]
pub struct Routes;

#[navis::table_data]
impl TableData for Routes {
    type Row = RouteRow;
    type Narrow = Sql;

    fn table(table: Table<Routes>) -> Table<Routes> {
        table
            .column(RouteRow::route)
            .label("Route or job")
            .code(CodeLanguage::Text)
            .searchable()
            .sortable()
            .column(RouteRow::kind)
            .badge()
            .visible_from(Screen::Laptop)
            .column(RouteRow::runs)
            .label("Runs")
            .sortable()
            .footer_sum()
            .column(RouteRow::median_ms)
            .label("Median, ms")
            .numeric(1)
            .sortable()
            .visible_from(Screen::Tablet)
            .column(RouteRow::p95_ms)
            .label("p95, ms")
            .numeric(1)
            .sortable()
            .column(RouteRow::max_ms)
            .label("Slowest, ms")
            .numeric(1)
            .sortable()
            .visible_from(Screen::Tablet)
            .column(RouteRow::change)
            .label("p95 change, %")
            .numeric(0)
            .sortable()
            .visible_from(Screen::Laptop)
            .column(RouteRow::errors)
            .badge()
            .color_by(|row: &RouteRow| (row.errors > 0).then_some(Color::Danger))
            .sortable()
            .visible_from(Screen::Laptop)
            .column(RouteRow::n_plus_one)
            .label("With N+1")
            .badge()
            .color_by(|row: &RouteRow| (row.n_plus_one > 0).then_some(Color::Warning))
            .sortable()
            .visible_from(Screen::Desktop)
            .filter(RouteRow::kind)
            .tab("Requests", "kind = 'request'")
            .tab("Jobs", "kind = 'job'")
            .row_link(|row: &RouteRow| Some(super::trace::url_for(&row.trace_id, Some(&row.span_id))))
            .default_sort(RouteRow::p95_ms, Direction::Descending)
            .page_sizes([PageSize::Rows(25), PageSize::Rows(100)])
            .per_page(PageSize::Rows(25))
    }

    async fn rows(&self, ask: TableAsk<'_, Self>) -> navis::Result<Rows<RouteRow>> {
        let period = Period::asked(ask.request());
        navis_duckdb::rows(&ask, routes(period.since(), period.before())).await
    }

    async fn count(&self, ask: TableAsk<'_, Self>) -> navis::Result<Option<u64>> {
        let period = Period::asked(ask.request());
        navis_duckdb::count(&ask, routes(period.since(), period.before()))
            .await
            .map(Some)
    }
}

impl CanSearch for Routes {}
impl CanSort for Routes {}
impl CanFilter for Routes {}
impl CanTab for Routes {}
impl CanTotal for Routes {}
impl CanGroup for Routes {}

/// One step of the chart: the requests that began in it.
#[derive(Clone, Debug, Default, duck::FromRow)]
pub struct Step {
    pub start: i64,
    pub requests: i64,
    pub errors: i64,
    pub median_ms: Option<f64>,
    pub p95_ms: Option<f64>,
}

/// The requests of the period step by step, the oldest first; a step without any is there with
/// none.
pub async fn steps(period: Period) -> duck::Result<Vec<Step>> {
    let since = period.since();
    let step = period.step_seconds();
    let found = duck::query!(
        "SELECT epoch_us(started_at) // ({step} * 1000000) * {step} AS start, count(*) AS requests,
            count(*) FILTER (WHERE status >= 500 OR error IS NOT NULL) AS errors,
            quantile_cont(duration_ms, 0.5) AS median_ms, quantile_cont(duration_ms, 0.95) AS p95_ms
         FROM traces WHERE kind = 'request' AND started_at >= {since} GROUP BY 1"
    )
    .select_as::<Step>()
    .await?;
    Ok(period::steps(period)
        .into_iter()
        .map(|start| {
            found.iter().find(|step| step.start == start).cloned().unwrap_or(Step {
                start,
                ..Step::default()
            })
        })
        .collect())
}

/// An N+1 loop: a query run again and again from one place, in each request or job it ran in.
#[derive(Clone, Debug, duck::FromRow)]
pub struct HotSpot {
    pub query: String,
    pub location: Option<String>,
    /// Runs in a trace, on average.
    pub per_trace: f64,
    pub traces: i64,
    pub trace_id: String,
    pub span_id: String,
}

/// The N+1 loops from `since` on, those in the most requests and jobs first.
pub async fn hot_spots(since: Timestamp, limit: i64) -> duck::Result<Vec<HotSpot>> {
    duck::query!(
        "SELECT coalesce(fingerprint, name) AS query, location,
            count(*) / count(DISTINCT trace_id) AS per_trace, count(DISTINCT trace_id) AS traces,
            arg_max(trace_id, started_at) AS trace_id, arg_max(span_id, started_at) AS span_id
         FROM spans
         WHERE kind = 'query' AND started_at >= {since}
            AND coalesce(TRY_CAST(json_extract(attributes, '$.n_plus_one') AS BOOLEAN), false)
         GROUP BY 1, 2 ORDER BY traces DESC, per_trace DESC LIMIT {limit}"
    )
    .select_as::<HotSpot>()
    .await
}

/// The queries that took longest together from `since` on.
async fn costly(since: Timestamp, limit: i64) -> duck::Result<Vec<QueryRow>> {
    let mut query = QueryBuilder::new("SELECT * FROM (");
    query
        .push(queries::GROUPED_START)
        .push_bind(since)
        .push(queries::GROUPED_END)
        .push(") ORDER BY total_ms DESC LIMIT ")
        .push_bind(limit);
    query.build().select_as().await
}

/// An item of a short list: what it is, linked, and a few words about it under it.
pub fn line(label: String, link: String, about: String) -> Card {
    item(Text::new(short(&label, LINE_CHARS)), label, link, about)
}

/// A [`line`] of code: a query, a class.
pub fn code_line(label: String, link: String, about: String) -> Card {
    item(Text::new(short(&label, LINE_CHARS)).mono(), label, link, about)
}

fn item(text: Text, label: String, link: String, about: String) -> Card {
    // A long exception or query wraps; past two lines or so it is cut, whole in the tooltip
    let mut text = text.weight(Weight::Medium).color(Color::Primary);
    if label.chars().count() > LINE_CHARS {
        text = text.tooltip(label);
    }
    Card::new()
        .compact()
        .link(link)
        .add(text)
        .add(Text::new(about).size(Size::Small).color(Color::Neutral))
}

/// About two lines of a half-width card.
const LINE_CHARS: usize = 120;

/// The N+1 loops as a short list, or a word that there are none.
pub fn hot_spot_lines(cx: &PageContext<User>, spots: &[HotSpot]) -> Vec<Block> {
    if spots.is_empty() {
        return vec![Text::new("No N+1 loops in this period.").into()];
    }
    spots
        .iter()
        .map(|spot| {
            let place = spot
                .location
                .as_deref()
                .map_or_else(String::new, |at| format!(" · {at}"));
            code_line(
                spot.query.clone(),
                super::trace::url_for(&spot.trace_id, Some(&spot.span_id)),
                format!(
                    "{} times a run{place} · in {} runs",
                    cx.number(spot.per_trace, 0),
                    spot.traces
                ),
            )
            .into()
        })
        .collect()
}

#[navis::page(icon = Icon::Gauge, label = "Performance", sort = 2)]
pub async fn performance(cx: PageContext<User>, Query(chosen): Query<PeriodQuery>) -> navis::Result<Page> {
    let period = chosen.period;
    let since = period.since();
    let steps = steps(period).await?;
    let spots = hot_spots(since, 5).await?;
    let costly = costly(since, 5).await?;

    let chart = Chart::line("Time of requests, ms", steps, move |step| {
        period::step_label(period, step.start)
    })
    .series("p95", |step| step.p95_ms)
    .color(Color::Warning)
    .series("Median", |step| step.median_ms)
    .color(Color::Primary)
    .numeric(0);

    let mut slowest = Section::new("Queries that took longest")
        .icon(Icon::Database)
        .actions([Button::link(
            "All queries",
            format!(
                "{}?period={}",
                navis::url::page::<super::queries::queries>(),
                period.as_param()
            ),
        )
        .look(Look::Outline)]);
    if costly.is_empty() {
        slowest = slowest.add(Text::new("No queries in this period."));
    }
    for query in &costly {
        slowest = slowest.add(code_line(
            query.query.clone(),
            super::trace::url_for(&query.trace_id, Some(&query.span_id)),
            format!("{} ms together · {} times", cx.number(query.total_ms, 0), query.times),
        ));
    }
    let mut loops = Section::new("N+1 hot spots").icon(Icon::Repeat);
    for block in hot_spot_lines(&cx, &spots) {
        loops = loops.add(block);
    }

    Ok(Page::new("Performance")
        .description(format!("{}, compared with the period before", period.sentence()))
        .add(period::form(&chosen))
        .add(chart)
        .add(Grid::new(Columns::Two).add(slowest).add(loops))
        .add(
            Section::new("Routes and jobs")
                .description("The slowest first. Open one for its slowest run.")
                .add(DataTable::<Routes>::new()),
        ))
}
