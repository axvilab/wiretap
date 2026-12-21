//! The first page, what's wrong now: how much came in over the period and how much of it failed,
//! the errors seen, the sites that are down, the jobs that failed and the N+1 loops.

use laravel::prelude::Query;
use laravel::time::Timestamp;
use laravel_duckdb::{self as duck, QueryBuilder};
use navis::block::{Chart, Grid, Section, Stat, Text, Trend};
use navis::{Color, Columns, Icon, Page, PageContext};

use super::exceptions::{EXCEPTIONS, ExceptionRow};
use super::jobs::{JOBS, JobRow};
use super::performance::{self, code_line, hot_spot_lines, hot_spots, line};
use super::period::{self, PeriodQuery, ago};
use crate::models::{CheckState, Site, User};

#[derive(Default, duck::FromRow)]
struct Totals {
    requests: i64,
    errors: i64,
    p95_ms: Option<f64>,
    jobs: i64,
    failed_jobs: i64,
}

async fn totals(from: Timestamp, to: Timestamp) -> duck::Result<Totals> {
    let found = duck::query!(
        "SELECT count(*) FILTER (WHERE kind = 'request') AS requests,
            count(*) FILTER (WHERE status >= 500 OR error IS NOT NULL) AS errors,
            quantile_cont(duration_ms, 0.95) FILTER (WHERE kind = 'request') AS p95_ms,
            count(*) FILTER (WHERE kind = 'job') AS jobs,
            count(*) FILTER (WHERE kind = 'job' AND (json_extract_string(attributes, '$.job_status') = 'failed'
                OR (json_extract_string(attributes, '$.job_status') IS NULL AND error IS NOT NULL))) AS failed_jobs
         FROM traces WHERE started_at >= {from} AND started_at < {to}"
    )
    .select_one_as::<Totals>()
    .await?;
    Ok(found.unwrap_or_default())
}

/// The errors seen in the period, the latest first.
async fn errors_seen(since: Timestamp) -> duck::Result<Vec<ExceptionRow>> {
    // "New" here is new in the period.
    let mut query = QueryBuilder::new("SELECT *, first_seen >= ");
    query
        .push_bind(since)
        .push(" AS new_today FROM (")
        .push(EXCEPTIONS)
        .push(") WHERE last_seen >= ")
        .push_bind(since)
        .push(" ORDER BY last_seen DESC LIMIT 5");
    query.build().select_as().await
}

/// The jobs that failed in the period, the latest first.
async fn failed_jobs(since: Timestamp) -> duck::Result<Vec<JobRow>> {
    let mut query = QueryBuilder::new("SELECT * FROM (");
    query
        .push(JOBS)
        .push(") WHERE outcome = 'failed' AND started_at >= ")
        .push_bind(since)
        .push(" ORDER BY started_at DESC LIMIT 5");
    query.build().select_as().await
}

/// The change from `before` to `now`, in per cent, when there was something before.
fn change(before: f64, now: f64) -> Option<f64> {
    (before > 0.0).then(|| (now - before) / before * 100.0)
}

#[navis::page(dashboard, label = "What's wrong now", icon = Icon::Radar)]
pub async fn home(cx: PageContext<User>, Query(chosen): Query<PeriodQuery>) -> navis::Result<Page> {
    let period = chosen.period;
    let since = period.since();
    let now = laravel::now().timestamp();
    let current = totals(since, now).await?;
    let earlier = totals(period.before(), since).await?;
    let steps = performance::steps(period).await?;
    let errors = errors_seen(since).await?;
    let jobs = failed_jobs(since).await?;
    let spots = hot_spots(since, 3).await?;
    let (sites, down) = failing_sites().await?;

    let mut down_sites: Vec<i64> = down.iter().map(|(site, _)| site.id).collect();
    down_sites.sort_unstable();
    down_sites.dedup();
    let up = sites.saturating_sub(down_sites.len());
    let p95 = current.p95_ms.unwrap_or(0.0);
    let mut requests = Stat::new("Requests", cx.number(current.requests as f64, 0))
        .icon(Icon::Activity)
        .description(format!("p95 {} ms", cx.number(p95, 0)))
        .link(navis::url::page::<super::requests::requests>());
    if let Some(moved) = change(earlier.p95_ms.unwrap_or(0.0), p95).filter(|moved| moved.abs() >= 1.0) {
        let words = format!("{}%", cx.number(moved.abs(), 0));
        requests = requests.trend(if moved > 0.0 {
            Trend::up(words)
        } else {
            Trend::down(words)
        });
    }
    let new_errors = errors.iter().filter(|error| error.first_seen >= since).count();
    let share = if current.requests > 0 {
        current.errors as f64 / current.requests as f64 * 100.0
    } else {
        0.0
    };
    let stats = Grid::new(Columns::Four)
        .add(requests)
        .add(
            Stat::new("Errors", cx.number(current.errors as f64, 0))
                .icon(Icon::TriangleExclamationPoint)
                .description(format!("{new_errors} new · {}% of requests", cx.number(share, 1)))
                .when(current.errors > 0, |stat| stat.color(Color::Danger))
                .link(navis::url::page::<super::exceptions::exceptions>()),
        )
        .add(
            Stat::new("Jobs", cx.number(current.jobs as f64, 0))
                .icon(Icon::Layers)
                .description(format!("{} failed", current.failed_jobs))
                .when(current.failed_jobs > 0, |stat| stat.color(Color::Danger))
                .link(format!("{}?tab=failed", navis::url::page::<super::jobs::jobs>())),
        )
        .add(
            Stat::new("Sites up", format!("{up} / {sites}"))
                .icon(Icon::Globe)
                .description(down.first().map_or_else(
                    || "All answer".to_owned(),
                    |(site, state)| match state.down_since {
                        Some(since) => format!("{} down since {}", site.name, ago(since).replace(" ago", "")),
                        None => format!("{} is down", site.name),
                    },
                ))
                .color(if down.is_empty() { Color::Success } else { Color::Danger })
                .link(navis::url::list::<super::sites::Sites>()),
        );

    let chart = Chart::bar("Requests and errors", steps, move |step| {
        period::step_label(period, step.start)
    })
    .series("Answered", |step| (step.requests - step.errors) as f64)
    .color(Color::Primary)
    .series("Errors", |step| step.errors as f64)
    .color(Color::Danger)
    .stacked()
    .numeric(0);

    let mut seen = Section::new("Errors seen")
        .icon(Icon::Bug)
        .actions([
            navis::block::Button::link("All exceptions", navis::url::page::<super::exceptions::exceptions>())
                .look(navis::Look::Outline),
        ]);
    if errors.is_empty() {
        seen = seen.add(Text::new("No errors in this period."));
    }
    for error in &errors {
        let new = if error.new_today { " · new" } else { "" };
        seen = seen.add(line(
            format!("{}: {}", error.class, error.message),
            super::trace::url_for(&error.trace_id, Some(&error.span_id)),
            format!(
                "{} times · last {}{new}{}",
                error.times,
                ago(error.last_seen),
                error
                    .location
                    .as_deref()
                    .map_or_else(String::new, |at| format!(" · {at}"))
            ),
        ));
    }

    let mut failing = Section::new("Sites down").icon(Icon::Globe);
    if down.is_empty() {
        failing = failing.add(Text::new("Every watched site answers."));
    }
    for (site, state) in &down {
        failing = failing.add(line(
            site.name.clone(),
            navis::url::record::<super::sites::Sites>(site).into(),
            format!(
                "{} · {}",
                state.kind,
                state
                    .down_since
                    .map_or_else(|| "down".to_owned(), |at| format!("down {}", ago(at)))
            ),
        ));
    }

    let mut failed = Section::new("Jobs that failed")
        .icon(Icon::Layers)
        .actions([navis::block::Button::link(
            "All failed jobs",
            format!("{}?tab=failed", navis::url::page::<super::jobs::jobs>()),
        )
        .look(navis::Look::Outline)]);
    if jobs.is_empty() {
        failed = failed.add(Text::new("No job failed in this period."));
    }
    for job in &jobs {
        failed = failed.add(code_line(
            job.name.clone(),
            super::trace::url_for(&job.trace_id, Some(&job.span_id)),
            format!(
                "{}{}",
                job.error
                    .as_deref()
                    .map_or_else(String::new, |error| format!("{} · ", short(error, 60))),
                ago(job.started_at)
            ),
        ));
    }

    let mut loops = Section::new("N+1 hot spots").icon(Icon::Repeat);
    for block in hot_spot_lines(&cx, &spots) {
        loops = loops.add(block);
    }

    Ok(Page::new("What's wrong now")
        .description(period.sentence())
        .add(period::form(&chosen))
        .add(stats)
        .add(chart)
        .add(Grid::new(Columns::Two).add(seen).add(failing))
        .add(Grid::new(Columns::Two).add(failed).add(loops)))
}

/// How many sites are watched, and the checks that are down with their sites.
async fn failing_sites() -> laravel::Result<(usize, Vec<(Site, CheckState)>)> {
    let sites = Site::query().get().await?;
    let down = CheckState::query().filter(CheckState::down.eq(true)).get().await?;
    let mut failing = Vec::new();
    for state in down {
        if let Some(site) = sites.iter().find(|site| site.id == state.site_id) {
            failing.push((site.clone(), state));
        }
    }
    Ok((sites.len(), failing))
}

pub(super) fn short(text: &str, characters: usize) -> String {
    if text.chars().count() > characters {
        text.chars().take(characters - 1).collect::<String>() + "…"
    } else {
        text.to_owned()
    }
}
