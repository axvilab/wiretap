//! Every line the apps logged inside a request, job or command, newest first.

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
use crate::telemetry::LogLevel;

/// A log line.
#[derive(Clone, Debug, duck::FromRow, navis::TableRow)]
pub struct LogRow {
    #[table_row(key)]
    pub key: String,
    pub trace_id: String,
    pub span_id: String,
    pub level: LogLevel,
    pub message: String,
    pub location: Option<String>,
    pub started_at: Timestamp,
}

/// The level as PSR-3 names it: `warn`, `fatal` and the like of other languages become the
/// nearest, an unknown one `info`.
const LOGS: &str = "SELECT trace_id || '/' || span_id AS key, trace_id, span_id,
        CASE WHEN level IN ('debug', 'info', 'notice', 'warning', 'error', 'critical', 'alert', 'emergency') THEN level
             WHEN level = 'trace' THEN 'debug'
             WHEN level = 'warn' THEN 'warning'
             WHEN level IN ('err', 'fatal', 'panic') THEN 'critical'
             ELSE 'info' END AS level,
        name AS message, location, started_at
    FROM (SELECT *, lower(coalesce(json_extract_string(attributes, '$.level'), 'info')) AS level
          FROM spans WHERE kind = 'log')";

#[derive(Default)]
pub struct Logs;

#[navis::table_data]
impl TableData for Logs {
    type Row = LogRow;
    type Narrow = Sql;

    fn table(table: Table<Logs>) -> Table<Logs> {
        table
            .column(LogRow::level)
            .badge()
            .color_for(LogLevel::Debug, Color::Neutral)
            .color_for(LogLevel::Info, Color::Info)
            .color_for(LogLevel::Notice, Color::Info)
            .color_for(LogLevel::Warning, Color::Warning)
            .color_for(LogLevel::Error, Color::Danger)
            .color_for(LogLevel::Critical, Color::Danger)
            .color_for(LogLevel::Alert, Color::Danger)
            .color_for(LogLevel::Emergency, Color::Danger)
            .column(LogRow::message)
            .searchable()
            .wrap()
            .column(LogRow::location)
            .label("From")
            .code(CodeLanguage::Text)
            .searchable()
            .visible_from(Screen::Laptop)
            .column(LogRow::started_at)
            .label("When")
            .since()
            .sortable()
            .filter(LogRow::level)
            .filter(LogRow::started_at)
            .tab(
                "Warnings and errors",
                "level IN ('warning', 'error', 'critical', 'alert', 'emergency')",
            )
            .row_link(|row: &LogRow| Some(super::trace::url_for(&row.trace_id, Some(&row.span_id))))
            .default_sort(LogRow::started_at, Direction::Descending)
            .page_sizes([PageSize::Rows(50), PageSize::Rows(100)])
            .per_page(PageSize::Rows(50))
    }

    async fn rows(&self, ask: TableAsk<'_, Self>) -> navis::Result<Rows<LogRow>> {
        navis_duckdb::rows(&ask, LOGS).await
    }

    async fn count(&self, ask: TableAsk<'_, Self>) -> navis::Result<Option<u64>> {
        navis_duckdb::count(&ask, LOGS).await.map(Some)
    }
}

impl CanSearch for Logs {}
impl CanSort for Logs {}
impl CanFilter for Logs {}
impl CanTab for Logs {}
impl CanTotal for Logs {}
impl CanGroup for Logs {}

#[navis::page(icon = Icon::ScrollText, label = "Logs", group = ACTIVITY, sort = 4)]
pub async fn logs(_cx: PageContext<User>) -> navis::Result<Page> {
    Ok(Page::new("Logs")
        .description("Every line the apps logged, newest first. Open one for the request or job that wrote it.")
        .add(DataTable::<Logs>::new()))
}
