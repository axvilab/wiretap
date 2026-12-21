//! Errors grouped by their class and message: how often each came, when first and last, and the
//! latest trace that had it.

use laravel::time::Timestamp;
use laravel_duckdb::{self as duck, QueryBuilder};
use navis::block::{Badge, CodeLanguage, DataTable};
use navis::{
    CanFilter, CanGroup, CanSearch, CanSort, CanTab, CanTotal, Color, Direction, Icon, Page, PageContext, PageSize,
    Rows, Screen, Table, TableAsk, TableData,
};
use navis_duckdb::Sql;

use crate::models::User;

/// A group of the same error.
#[derive(Clone, Debug, duck::FromRow, navis::TableRow)]
pub struct ExceptionRow {
    #[table_row(key)]
    pub key: String,
    pub class: String,
    pub message: String,
    pub times: i64,
    pub location: Option<String>,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
    /// The latest trace with the error, and the span of it there.
    pub trace_id: String,
    pub span_id: String,
    /// First seen in the last 24 hours.
    pub new_today: bool,
}

/// Each exception span, and each trace with an error but no exception span (a job of a Go app,
/// a command that ended badly), as one error; then those of one class and message together.
pub const EXCEPTIONS: &str = "SELECT md5(class || chr(0) || message) AS key, class, message, count(*) AS times,
        arg_max(location, started_at) AS location, min(started_at) AS first_seen, max(started_at) AS last_seen,
        arg_max(trace_id, started_at) AS trace_id, arg_max(span_id, started_at) AS span_id
    FROM (
        SELECT name AS class, coalesce(json_extract_string(attributes, '$.message'), '') AS message,
            location, started_at, trace_id, span_id
        FROM spans WHERE kind = 'exception'
        UNION ALL
        SELECT CASE WHEN contains(error, ': ') THEN split_part(error, ': ', 1) ELSE 'Error' END AS class,
            CASE WHEN contains(error, ': ') THEN substr(error, strpos(error, ': ') + 2) ELSE error END AS message,
            NULL AS location, started_at, trace_id, span_id
        FROM traces t WHERE error IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM spans s WHERE s.trace_id = t.trace_id AND s.kind = 'exception')
    ) GROUP BY class, message";

#[derive(Default)]
pub struct Exceptions;

#[navis::table_data]
impl TableData for Exceptions {
    type Row = ExceptionRow;
    type Narrow = Sql;

    fn table(table: Table<Exceptions>) -> Table<Exceptions> {
        table
            .column(ExceptionRow::class)
            .label("Error")
            .code(CodeLanguage::Text)
            .searchable()
            .sortable()
            .column(ExceptionRow::message)
            .searchable()
            .wrap()
            .computed("new", |row: &ExceptionRow| row.new_today.then(|| "New".to_owned()))
            .badge()
            .color_by(|_: &ExceptionRow| Color::Danger)
            .tooltip(|row: &ExceptionRow| row.new_today.then(|| "First seen in the last 24 hours".to_owned()))
            .column(ExceptionRow::times)
            .sortable()
            .footer_sum()
            .column(ExceptionRow::location)
            .label("Where")
            .code(CodeLanguage::Text)
            .wrap()
            .searchable()
            .visible_from(Screen::Laptop)
            .column(ExceptionRow::last_seen)
            .label("Last")
            .since()
            .sortable()
            .column(ExceptionRow::first_seen)
            .label("First")
            .since()
            .sortable()
            .visible_from(Screen::Tablet)
            .filter(ExceptionRow::class)
            .filter(ExceptionRow::last_seen)
            .filter(ExceptionRow::first_seen)
            .tab("New today", "new_today")
            .row_link(|row: &ExceptionRow| Some(super::trace::url_for(&row.trace_id, Some(&row.span_id))))
            .default_sort(ExceptionRow::last_seen, Direction::Descending)
            .page_sizes([PageSize::Rows(50), PageSize::Rows(100)])
            .per_page(PageSize::Rows(50))
    }

    async fn rows(&self, ask: TableAsk<'_, Self>) -> navis::Result<Rows<ExceptionRow>> {
        navis_duckdb::rows(&ask, with_new()).await
    }

    async fn count(&self, ask: TableAsk<'_, Self>) -> navis::Result<Option<u64>> {
        navis_duckdb::count(&ask, with_new()).await.map(Some)
    }
}

impl CanSearch for Exceptions {}
impl CanSort for Exceptions {}
impl CanFilter for Exceptions {}
impl CanTab for Exceptions {}
impl CanTotal for Exceptions {}
impl CanGroup for Exceptions {}

/// The groups, each marked whether it is new today.
fn with_new() -> Sql {
    Sql::new("SELECT *, first_seen >= ")
        .bind(day_ago())
        .push(" AS new_today FROM (")
        .push(EXCEPTIONS)
        .push(")")
}

fn day_ago() -> Timestamp {
    laravel::now().timestamp() - laravel::time::SignedDuration::from_hours(24)
}

/// The errors first seen in the last day, as the menu's badge.
async fn new_today(_cx: PageContext<User>) -> navis::Result<Option<Badge>> {
    let mut query = QueryBuilder::new("SELECT count(*) FROM (");
    query
        .push(EXCEPTIONS)
        .push(") WHERE first_seen >= ")
        .push_bind(day_ago());
    let new = query.build().scalar::<i64>().await?.unwrap_or(0);
    Ok((new > 0).then(|| {
        Badge::new(format!("{new} new"))
            .color(Color::Danger)
            .tooltip("Errors first seen in the last 24 hours")
    }))
}

#[navis::page(icon = Icon::Bug, label = "Exceptions", sort = 1, badge = new_today)]
pub async fn exceptions(_cx: PageContext<User>) -> navis::Result<Page> {
    Ok(Page::new("Exceptions")
        .description("The same error counted once: how often it came, and the latest trace that had it")
        .add(DataTable::<Exceptions>::new()))
}
