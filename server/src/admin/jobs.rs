//! Every attempt of a queued job, newest first; a failed one of a PHP app can be retried.

use laravel::time::Timestamp;
use laravel_duckdb as duck;
use navis::block::{CodeLanguage, DataTable};
use navis::kind::{CellContent, CellContext, CellValue, ColumnKind};
use navis::{
    Align, CanFilter, CanGroup, CanSearch, CanSort, CanTab, CanTotal, Color, Direction, Icon, Page, PageContext,
    PageSize, Rows, Screen, Table, TableAsk, TableData, WholeNumber,
};
use navis_duckdb::Sql;

use super::ACTIVITY;
use crate::models::User;
use crate::telemetry::JobOutcome;

/// One attempt of a job.
#[derive(Clone, Debug, duck::FromRow, navis::TableRow)]
pub struct JobRow {
    #[table_row(key)]
    pub key: String,
    pub trace_id: String,
    pub span_id: String,
    /// The job's class.
    pub name: String,
    pub queue: Option<String>,
    pub outcome: JobOutcome,
    pub attempt: Option<i64>,
    pub duration_ms: f64,
    pub error: Option<String>,
    /// "Retry…" when the app can be asked to retry the job.
    pub retry: Option<String>,
    pub service: Option<String>,
    pub started_at: Timestamp,
}

/// Failed: the app said so, or the attempt ended with an error and no word of how it ended.
/// Retryable: as `retry::retryable` decides, a failed job of a PHP app with the uuid of its
/// failed job.
pub const JOBS: &str = "SELECT trace_id || '/' || span_id AS key, trace_id, span_id, name,
        json_extract_string(attributes, '$.queue') AS queue,
        CASE WHEN json_extract_string(attributes, '$.job_status') = 'failed'
                  OR (json_extract_string(attributes, '$.job_status') IS NULL AND error IS NOT NULL) THEN 'failed'
             WHEN json_extract_string(attributes, '$.job_status') = 'released' THEN 'released'
             ELSE 'done' END AS outcome,
        TRY_CAST(json_extract_string(attributes, '$.attempt') AS BIGINT) AS attempt,
        duration_ms, error,
        CASE WHEN language = 'php' AND json_extract_string(attributes, '$.job_status') = 'failed'
                  AND coalesce(json_extract_string(attributes, '$.job_uuid'), '') <> '' THEN 'Retry…' END AS retry,
        service, started_at
    FROM traces WHERE kind = 'job'";

/// The number of an attempt; from the second on a badge, as the job was tried before.
struct Attempt;

impl<T: WholeNumber> ColumnKind<T> for Attempt {
    fn show(&self, value: &CellValue, _cx: &CellContext<'_>) -> CellContent {
        match value {
            CellValue::Integer(2..) => CellContent::badge(value.plain()).color(Color::Warning),
            _ => CellContent::text(value.plain()),
        }
    }

    fn align(&self) -> Align {
        Align::End
    }
}

#[derive(Default)]
pub struct Jobs;

#[navis::table_data]
impl TableData for Jobs {
    type Row = JobRow;
    type Narrow = Sql;

    fn table(table: Table<Jobs>) -> Table<Jobs> {
        table
            .column(JobRow::name)
            .label("Job")
            .code(CodeLanguage::Text)
            .searchable()
            .sortable()
            .column(JobRow::outcome)
            .label("Result")
            .badge()
            .color_for(JobOutcome::Done, Color::Success)
            .color_for(JobOutcome::Failed, Color::Danger)
            .color_for(JobOutcome::Released, Color::Warning)
            .column(JobRow::attempt)
            .kind(Attempt)
            .sortable()
            .visible_from(Screen::Tablet)
            .column(JobRow::duration_ms)
            .label("Took, ms")
            .numeric(1)
            .sortable()
            .footer_avg()
            .column(JobRow::queue)
            .searchable()
            .visible_from(Screen::Laptop)
            .column(JobRow::error)
            .searchable()
            .limit(80)
            .visible_from(Screen::Laptop)
            .column(JobRow::retry)
            .label("Retry")
            .link(|row: &JobRow| {
                row.retry
                    .as_ref()
                    .map(|_| super::trace::retry_url(&row.trace_id, &row.span_id))
            })
            .column(JobRow::service)
            .label("App")
            .visible_from(Screen::Desktop)
            .column(JobRow::started_at)
            .label("When")
            .since()
            .sortable()
            .filter(JobRow::outcome)
            .filter(JobRow::name)
            .filter(JobRow::queue)
            .filter(JobRow::service)
            .filter(JobRow::started_at)
            .tab("Failed", "outcome = 'failed'")
            .row_link(|row: &JobRow| Some(super::trace::url_for(&row.trace_id, Some(&row.span_id))))
            .default_sort(JobRow::started_at, Direction::Descending)
            .page_sizes([PageSize::Rows(50), PageSize::Rows(100)])
            .per_page(PageSize::Rows(50))
    }

    async fn rows(&self, ask: TableAsk<'_, Self>) -> navis::Result<Rows<JobRow>> {
        navis_duckdb::rows(&ask, JOBS).await
    }

    async fn count(&self, ask: TableAsk<'_, Self>) -> navis::Result<Option<u64>> {
        navis_duckdb::count(&ask, JOBS).await.map(Some)
    }
}

impl CanSearch for Jobs {}
impl CanSort for Jobs {}
impl CanFilter for Jobs {}
impl CanTab for Jobs {}
impl CanTotal for Jobs {}
impl CanGroup for Jobs {}

#[navis::page(icon = Icon::Layers, label = "Jobs", group = ACTIVITY, sort = 2)]
pub async fn jobs(_cx: PageContext<User>) -> navis::Result<Page> {
    Ok(Page::new("Jobs")
        .description("Every attempt of a queued job, newest first. A failed job of a PHP app can be retried.")
        .add(DataTable::<Jobs>::new()))
}
