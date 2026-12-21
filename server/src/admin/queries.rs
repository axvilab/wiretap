//! Database queries grouped by their shape, the values taken out: how often each ran over the
//! period, how long they took together, and the slowest run.

use laravel::prelude::Query;
use laravel_duckdb as duck;
use navis::block::{CodeLanguage, DataTable};
use navis::{
    CanFilter, CanGroup, CanSearch, CanSort, CanTab, CanTotal, Color, Direction, Icon, Page, PageContext, PageSize,
    Rows, Screen, Table, TableAsk, TableData, Width,
};
use navis_duckdb::Sql;

use super::performance::performance;
use super::period::{self, Period, PeriodQuery};
use crate::models::User;
use crate::telemetry::QueryFlag;

/// Queries of one shape.
#[derive(Clone, Debug, duck::FromRow, navis::TableRow)]
pub struct QueryRow {
    #[table_row(key)]
    pub key: String,
    pub query: String,
    pub times: i64,
    pub total_ms: f64,
    pub avg_ms: f64,
    pub max_ms: f64,
    /// Where it ran from most often.
    pub location: Option<String>,
    /// Requests and jobs it ran in.
    pub traces: i64,
    pub n_plus_one: bool,
    pub slow: i64,
    pub flag: Option<QueryFlag>,
    /// The trace of its slowest run.
    pub trace_id: String,
    pub span_id: String,
}

/// The query spans of the period from `since` on, grouped by shape: this, the start, then
/// [`GROUPED_END`].
pub const GROUPED_START: &str = "SELECT md5(query) AS key, query, count(*) AS times, sum(duration_ms) AS total_ms,
        avg(duration_ms) AS avg_ms, max(duration_ms) AS max_ms, mode(location) AS location,
        count(DISTINCT trace_id) AS traces, bool_or(n_plus_one) AS n_plus_one,
        count(*) FILTER (WHERE slow) AS slow,
        CASE WHEN bool_or(n_plus_one) THEN 'n+1' WHEN bool_or(slow) THEN 'slow' END AS flag,
        arg_max(trace_id, duration_ms) AS trace_id, arg_max(span_id, duration_ms) AS span_id
    FROM (SELECT coalesce(fingerprint, name) AS query, duration_ms, location, trace_id, span_id,
            coalesce(TRY_CAST(json_extract(attributes, '$.n_plus_one') AS BOOLEAN), false) AS n_plus_one,
            coalesce(TRY_CAST(json_extract(attributes, '$.slow') AS BOOLEAN), false) AS slow
        FROM spans WHERE kind = 'query' AND started_at >= ";

pub const GROUPED_END: &str = ") GROUP BY query";

fn grouped(since: laravel::time::Timestamp) -> Sql {
    Sql::new(GROUPED_START).bind(since).push(GROUPED_END)
}

#[derive(Default)]
pub struct Queries;

#[navis::table_data]
impl TableData for Queries {
    type Row = QueryRow;
    type Narrow = Sql;

    fn table(table: Table<Queries>) -> Table<Queries> {
        table
            .column(QueryRow::query)
            .code(CodeLanguage::Sql)
            .searchable()
            .width(Width::Fr(3))
            .wrap()
            .limit(300)
            // Under the query, which needs the width; the column is for those who want it apart
            .helper(|row: &QueryRow| row.location.clone())
            .column(QueryRow::times)
            .sortable()
            .footer_sum()
            .column(QueryRow::total_ms)
            .label("Together, ms")
            .numeric(1)
            .sortable()
            .footer_sum()
            .column(QueryRow::avg_ms)
            .label("Average, ms")
            .numeric(2)
            .sortable()
            .visible_from(Screen::Tablet)
            .column(QueryRow::max_ms)
            .label("Slowest, ms")
            .numeric(1)
            .sortable()
            .visible_from(Screen::Tablet)
            .column(QueryRow::traces)
            .label("In")
            .sortable()
            .visible_from(Screen::Laptop)
            .column(QueryRow::location)
            .label("From")
            .code(CodeLanguage::Text)
            .searchable()
            .hidden_by_default()
            .column(QueryRow::flag)
            .label("Flag")
            .badge()
            .color_for(QueryFlag::NPlusOne, Color::Warning)
            .color_for(QueryFlag::Slow, Color::Warning)
            .filter(QueryRow::flag)
            .filter(QueryRow::times)
            .filter(QueryRow::max_ms)
            .tab("N+1", "n_plus_one")
            .tab("Slow", "slow > 0")
            .row_link(|row: &QueryRow| Some(super::trace::url_for(&row.trace_id, Some(&row.span_id))))
            .default_sort(QueryRow::total_ms, Direction::Descending)
            .page_sizes([PageSize::Rows(50), PageSize::Rows(100)])
            .per_page(PageSize::Rows(50))
    }

    async fn rows(&self, ask: TableAsk<'_, Self>) -> navis::Result<Rows<QueryRow>> {
        let since = Period::asked(ask.request()).since();
        navis_duckdb::rows(&ask, grouped(since)).await
    }

    async fn count(&self, ask: TableAsk<'_, Self>) -> navis::Result<Option<u64>> {
        let since = Period::asked(ask.request()).since();
        navis_duckdb::count(&ask, grouped(since)).await.map(Some)
    }
}

impl CanSearch for Queries {}
impl CanSort for Queries {}
impl CanFilter for Queries {}
impl CanTab for Queries {}
impl CanTotal for Queries {}
impl CanGroup for Queries {}

#[navis::page(icon = Icon::Database, label = "Queries", under = performance)]
pub async fn queries(_cx: PageContext<User>, Query(chosen): Query<PeriodQuery>) -> navis::Result<Page> {
    Ok(Page::new("Queries")
        .description(format!(
            "Each query once, its values taken out: how often it ran in {}, and how long it took. Open one for its slowest run.",
            chosen.period.words()
        ))
        .add(period::form(&chosen))
        .add(DataTable::<Queries>::new()))
}
