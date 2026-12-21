//! Every check of every site, newest first, read from DuckDB a page at a time.

use std::collections::HashMap;

use laravel::time::Timestamp;
use laravel_duckdb as duck;
use navis::block::DataTable;
use navis::{
    CanFilter, CanSort, Color, Direction, FilterValue, Icon, Page, PageContext, PageSize, Rows, Table, TableAsk,
    TableData,
};

use super::sites::Sites;
use crate::models::{Site, User};
use crate::telemetry::{CheckKind, CheckResult};

/// One check, with its site's name.
#[derive(Clone, Debug, navis::TableRow)]
pub struct CheckRow {
    #[table_row(key)]
    pub key: String,
    pub site_id: i64,
    pub site: String,
    pub kind: CheckKind,
    pub result: CheckResult,
    pub took_ms: Option<f64>,
    pub detail: Option<String>,
    pub checked_at: Timestamp,
}

#[derive(duck::FromRow)]
struct Stored {
    site_id: i64,
    kind: CheckKind,
    checked_at: Timestamp,
    ok: bool,
    duration_ms: Option<f64>,
    detail: Option<String>,
}

#[derive(Default)]
pub struct SiteChecks;

#[navis::table_data]
impl TableData for SiteChecks {
    type Row = CheckRow;
    type Narrow = ();

    fn table(table: Table<SiteChecks>) -> Table<SiteChecks> {
        table
            .column(CheckRow::site)
            .link(|row: &CheckRow| Some(format!("{}/{}", navis::url::list::<Sites>(), row.site_id)))
            .column(CheckRow::kind)
            .label("Check")
            .badge()
            .column(CheckRow::result)
            .badge()
            .color_for(CheckResult::Passed, Color::Success)
            .color_for(CheckResult::Failed, Color::Danger)
            .column(CheckRow::took_ms)
            .label("Took, ms")
            .numeric(1)
            .column(CheckRow::detail)
            .label("Saw")
            .wrap()
            .column(CheckRow::checked_at)
            .label("When")
            .date_time()
            .with_seconds()
            .sortable()
            .filter(CheckRow::site)
            .filter(CheckRow::kind)
            .filter(CheckRow::result)
            .default_sort(CheckRow::checked_at, Direction::Descending)
            .page_sizes([PageSize::Rows(25), PageSize::Rows(100)])
            .per_page(PageSize::Rows(25))
    }

    async fn rows(&self, ask: TableAsk<'_, Self>) -> navis::Result<Rows<CheckRow>> {
        let names: HashMap<i64, String> = Site::all()
            .await?
            .into_iter()
            .map(|site| (site.id, site.name))
            .collect();
        let sites: Option<Vec<i64>> = match ask.filter(CheckRow::site) {
            Some(FilterValue::Contains(text)) => {
                let text = text.to_lowercase();
                Some(
                    names
                        .iter()
                        .filter(|(_, name)| name.to_lowercase().contains(&text))
                        .map(|(id, _)| *id)
                        .collect(),
                )
            }
            _ => None,
        };
        if sites.as_ref().is_some_and(Vec::is_empty) {
            return Ok(Rows::counted(Vec::new(), 0));
        }
        let kinds: Vec<String> = match ask.filter(CheckRow::kind) {
            Some(FilterValue::OneOf(kinds)) => kinds.iter().map(|kind: &CheckKind| kind.to_string()).collect(),
            _ => Vec::new(),
        };
        let any_kind = kinds.is_empty();
        let kinds = if any_kind { vec![String::new()] } else { kinds };
        // Both ticked is any, as none is.
        let ok: Option<bool> = match ask.filter(CheckRow::result) {
            Some(FilterValue::OneOf(results)) if results.len() == 1 => Some(results.contains(&CheckResult::Passed)),
            _ => None,
        };
        let any_ok = ok.is_none();
        let ok = ok.unwrap_or(false);
        let oldest_first = matches!(ask.sort(), Some((_, Direction::Ascending)));
        let (limit, offset) = (ask.limit(), ask.offset());

        let (stored, total) = match sites {
            Some(sites) => {
                let rows = duck::query!(
                    "SELECT site_id, kind, checked_at, ok, duration_ms, detail FROM checks
                     WHERE site_id IN ({...sites}) AND ({any_kind} OR kind IN ({...kinds})) AND ({any_ok} OR ok = {ok})
                     ORDER BY CASE WHEN {oldest_first} THEN epoch_us(checked_at) ELSE -epoch_us(checked_at) END
                     LIMIT {limit} OFFSET {offset}"
                )
                .select_as::<Stored>()
                .await?;
                let total = duck::query!(
                    "SELECT count(*) FROM checks
                     WHERE site_id IN ({...sites}) AND ({any_kind} OR kind IN ({...kinds})) AND ({any_ok} OR ok = {ok})"
                )
                .scalar::<i64>()
                .await?;
                (rows, total)
            }
            None => {
                let rows = duck::query!(
                    "SELECT site_id, kind, checked_at, ok, duration_ms, detail FROM checks
                     WHERE ({any_kind} OR kind IN ({...kinds})) AND ({any_ok} OR ok = {ok})
                     ORDER BY CASE WHEN {oldest_first} THEN epoch_us(checked_at) ELSE -epoch_us(checked_at) END
                     LIMIT {limit} OFFSET {offset}"
                )
                .select_as::<Stored>()
                .await?;
                let total = duck::query!(
                    "SELECT count(*) FROM checks WHERE ({any_kind} OR kind IN ({...kinds})) AND ({any_ok} OR ok = {ok})"
                )
                .scalar::<i64>()
                .await?;
                (rows, total)
            }
        };

        let rows = stored
            .into_iter()
            .map(|check| CheckRow {
                key: format!("{}-{}-{}", check.site_id, check.kind, check.checked_at.as_microsecond()),
                site_id: check.site_id,
                site: names.get(&check.site_id).cloned().unwrap_or_default(),
                kind: check.kind,
                result: if check.ok {
                    CheckResult::Passed
                } else {
                    CheckResult::Failed
                },
                took_ms: check.duration_ms,
                detail: check.detail,
                checked_at: check.checked_at,
            })
            .collect();
        Ok(Rows::counted(rows, u64::try_from(total.unwrap_or(0)).unwrap_or(0)))
    }
}

impl CanSort for SiteChecks {}
impl CanFilter for SiteChecks {}

/// The checks of every site: up or down, how long they took and what they saw.
#[navis::page(icon = Icon::ListChecks, under = Sites, label = "Checks")]
pub async fn checks(_cx: PageContext<User>) -> navis::Result<Page> {
    Ok(Page::new("Checks")
        .description("Every check of every site, newest first")
        .add(DataTable::<SiteChecks>::new()))
}

/// The checks page with the site's name in its filter.
pub fn url_for(site: &Site) -> String {
    let name: String = url::form_urlencoded::byte_serialize(site.name.as_bytes()).collect();
    format!("{}?site={name}", navis::url::page::<checks>())
}
