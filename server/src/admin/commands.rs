//! Every artisan command and scheduled task the apps ran, newest first.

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
use crate::telemetry::{JobOutcome, TraceKind};

/// One run of a command or a scheduled task.
#[derive(Clone, Debug, duck::FromRow, navis::TableRow)]
pub struct CommandRow {
    #[table_row(key)]
    pub key: String,
    pub trace_id: String,
    pub span_id: String,
    pub kind: TraceKind,
    pub name: String,
    /// The exit code.
    pub status: Option<i32>,
    pub outcome: JobOutcome,
    pub duration_ms: f64,
    pub error: Option<String>,
    pub service: Option<String>,
    pub started_at: Timestamp,
}

const COMMANDS: &str = "SELECT trace_id || '/' || span_id AS key, trace_id, span_id, kind, name, status,
        CASE WHEN error IS NOT NULL OR coalesce(status, 0) <> 0 THEN 'failed' ELSE 'done' END AS outcome,
        duration_ms, error, service, started_at
    FROM traces WHERE kind IN ('command', 'schedule')";

#[derive(Default)]
pub struct Commands;

#[navis::table_data]
impl TableData for Commands {
    type Row = CommandRow;
    type Narrow = Sql;

    fn table(table: Table<Commands>) -> Table<Commands> {
        table
            .column(CommandRow::name)
            .label("Command")
            .code(CodeLanguage::Text)
            .searchable()
            .sortable()
            .column(CommandRow::kind)
            .label("Ran as")
            .badge()
            .column(CommandRow::outcome)
            .label("Result")
            .badge()
            .color_for(JobOutcome::Done, Color::Success)
            .color_for(JobOutcome::Failed, Color::Danger)
            .column(CommandRow::status)
            .label("Exit code")
            .badge()
            .color_by(|row: &CommandRow| row.status.filter(|code| *code != 0).map(|_| Color::Danger))
            .visible_from(Screen::Tablet)
            .column(CommandRow::duration_ms)
            .label("Took, ms")
            .numeric(1)
            .sortable()
            .footer_avg()
            .column(CommandRow::error)
            .searchable()
            .limit(80)
            .visible_from(Screen::Laptop)
            .column(CommandRow::service)
            .label("App")
            .visible_from(Screen::Desktop)
            .column(CommandRow::started_at)
            .label("When")
            .since()
            .sortable()
            .filter(CommandRow::kind)
            .filter(CommandRow::outcome)
            .filter(CommandRow::service)
            .filter(CommandRow::started_at)
            .tab("Failed", "outcome = 'failed'")
            .row_link(|row: &CommandRow| Some(super::trace::url_for(&row.trace_id, Some(&row.span_id))))
            .default_sort(CommandRow::started_at, Direction::Descending)
            .page_sizes([PageSize::Rows(50), PageSize::Rows(100)])
            .per_page(PageSize::Rows(50))
    }

    async fn rows(&self, ask: TableAsk<'_, Self>) -> navis::Result<Rows<CommandRow>> {
        navis_duckdb::rows(&ask, COMMANDS).await
    }

    async fn count(&self, ask: TableAsk<'_, Self>) -> navis::Result<Option<u64>> {
        navis_duckdb::count(&ask, COMMANDS).await.map(Some)
    }
}

impl CanSearch for Commands {}
impl CanSort for Commands {}
impl CanFilter for Commands {}
impl CanTab for Commands {}
impl CanTotal for Commands {}
impl CanGroup for Commands {}

#[navis::page(icon = Icon::SquareTerminal, label = "Commands", group = ACTIVITY, sort = 3)]
pub async fn commands(_cx: PageContext<User>) -> navis::Result<Page> {
    Ok(Page::new("Commands & schedule")
        .description("Every command and scheduled task the apps ran, newest first")
        .add(DataTable::<Commands>::new()))
}
