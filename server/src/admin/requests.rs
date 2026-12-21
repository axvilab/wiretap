//! Every request the apps answered, newest first, read from DuckDB a page at a time.

use laravel::time::Timestamp;
use laravel_duckdb as duck;
use navis::block::{CodeLanguage, DataTable};
use navis::{
    CanFilter, CanGroup, CanSearch, CanSort, CanTab, CanTotal, Color, Direction, Icon, Page, PageContext, PageSize,
    Rows, Screen, Table, TableAsk, TableData,
};
use navis_duckdb::Sql;

use super::ACTIVITY;
use crate::models::User;
use crate::telemetry::Problem;

/// A request takes this long or more to count as slow.
pub const SLOW_MS: f64 = 1000.0;

/// A request in the list.
#[derive(Clone, Debug, duck::FromRow, navis::TableRow)]
pub struct RequestRow {
    #[table_row(key)]
    pub key: String,
    pub trace_id: String,
    pub span_id: String,
    pub method: Option<String>,
    pub path: String,
    /// The route the path matched.
    pub route: String,
    pub status: Option<i32>,
    pub duration_ms: f64,
    pub user_id: Option<String>,
    pub problem: Option<Problem>,
    pub service: Option<String>,
    pub started_at: Timestamp,
}

const REQUESTS: &str = "SELECT trace_id || '/' || span_id AS key, trace_id, span_id, method,
        coalesce(path, name) AS path, name AS route, status, duration_ms, user_id,
        CASE WHEN status >= 500 OR error IS NOT NULL THEN 'error'
             WHEN n_plus_one THEN 'n+1'
             WHEN slow_queries > 0 THEN 'slow_queries'
             WHEN duplicate_queries > 0 THEN 'duplicate_queries' END AS problem,
        service, started_at
    FROM traces WHERE kind = 'request'";

/// The colour of an HTTP method: what reads is green, what changes or deletes stands out.
fn method_color(method: &str) -> Color {
    match method {
        "GET" => Color::Success,
        "POST" => Color::Warning,
        "PUT" | "PATCH" => Color::Info,
        "DELETE" => Color::Danger,
        _ => Color::Neutral,
    }
}

/// The colour of an HTTP status, by its hundred.
pub fn status_color(status: i32) -> Color {
    match status {
        500.. => Color::Danger,
        400..500 => Color::Warning,
        200..300 => Color::Success,
        _ => Color::Neutral,
    }
}

#[derive(Default)]
pub struct Requests;

#[navis::table_data]
impl TableData for Requests {
    type Row = RequestRow;
    type Narrow = Sql;

    fn table(table: Table<Requests>) -> Table<Requests> {
        table
            // The path first, so a card on a phone is headed by it
            .column(RequestRow::path)
            .code(CodeLanguage::Text)
            .searchable()
            .sortable()
            .column(RequestRow::method)
            .badge()
            .color_by(|row: &RequestRow| method_color(row.method.as_deref().unwrap_or_default()))
            .column(RequestRow::route)
            .code(CodeLanguage::Text)
            .searchable()
            .hidden_by_default()
            .column(RequestRow::status)
            .badge()
            .color_by(|row: &RequestRow| row.status.map(status_color))
            .sortable()
            .searchable()
            .column(RequestRow::duration_ms)
            .label("Took, ms")
            .numeric(1)
            .sortable()
            .footer_avg()
            .column(RequestRow::problem)
            .label("Flag")
            .badge()
            .color_for(Problem::Error, Color::Danger)
            .color_for(Problem::NPlusOne, Color::Warning)
            .color_for(Problem::SlowQueries, Color::Warning)
            .color_for(Problem::DuplicateQueries, Color::Warning)
            .column(RequestRow::user_id)
            .label("User")
            .searchable()
            .visible_from(Screen::Laptop)
            .column(RequestRow::service)
            .label("App")
            .visible_from(Screen::Desktop)
            .column(RequestRow::trace_id)
            .label("Trace id")
            .code(CodeLanguage::Text)
            .searchable()
            .hidden_by_default()
            .column(RequestRow::started_at)
            .label("When")
            .since()
            .sortable()
            .filter(RequestRow::method)
            .filter(RequestRow::status)
            .filter(RequestRow::problem)
            .filter(RequestRow::service)
            .filter(RequestRow::started_at)
            .tab("Errors", "status >= 500")
            .tab("Slow", Sql::new("duration_ms >= ").bind(SLOW_MS))
            .row_link(|row: &RequestRow| Some(super::trace::url_for(&row.trace_id, Some(&row.span_id))))
            .default_sort(RequestRow::started_at, Direction::Descending)
            .page_sizes([PageSize::Rows(50), PageSize::Rows(100)])
            .per_page(PageSize::Rows(50))
    }

    async fn rows(&self, ask: TableAsk<'_, Self>) -> navis::Result<Rows<RequestRow>> {
        navis_duckdb::rows(&ask, REQUESTS).await
    }

    async fn count(&self, ask: TableAsk<'_, Self>) -> navis::Result<Option<u64>> {
        navis_duckdb::count(&ask, REQUESTS).await.map(Some)
    }
}

impl CanSearch for Requests {}
impl CanSort for Requests {}
impl CanFilter for Requests {}
impl CanTab for Requests {}
impl CanTotal for Requests {}
impl CanGroup for Requests {}

#[navis::page(icon = Icon::Globe, label = "Requests", group = ACTIVITY, sort = 1)]
pub async fn requests(_cx: PageContext<User>) -> navis::Result<Page> {
    Ok(Page::new("Requests")
        .description("Every request the apps answered, newest first. Open one for its time line.")
        .add(DataTable::<Requests>::new()))
}
