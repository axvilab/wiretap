//! Site monitoring: uptime, TLS certificates, domain registrations and heartbeats, with alerts to
//! Telegram, Slack and Teams when something changes.
//!
//! A server tick starts the checks that are due, each in a task of its own, so a slow site never
//! holds up the others. Each check appends a row to `checks` in DuckDB; where a check stands is
//! kept in `check_states` in SQLite, so a restart neither repeats an alert nor loses a recovery.
//! Channels hear only about changes: down after `confirm_checks` failures in a row, up again
//! after as many successes, and an expiry warning once per threshold.
//!
//! The URLs come from whoever holds the API's password, and may point at private addresses on
//! purpose: Wiretap watches internal sites too. Only `http` and `https` are taken.

pub mod certificate;
pub mod domain;
pub mod notify;
pub mod state;
pub mod uptime;

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};
use laravel_duckdb as duck;
use serde::Serialize;

use crate::models::{CheckState, Site};
use crate::telemetry::{Check, CheckKind};
use state::{CERTIFICATE_WARNINGS, Change, DOMAIN_WARNINGS, Expiry, days_between, human};

/// How often a certificate is looked at while all is well.
const CERTIFICATE_EVERY: i64 = 6 * 60 * 60;
/// How often a domain's registration is looked at.
const DOMAIN_EVERY: i64 = 24 * 60 * 60;

const KINDS: [CheckKind; 4] = [
    CheckKind::Uptime,
    CheckKind::Certificate,
    CheckKind::Domain,
    CheckKind::Heartbeat,
];

/// The checks running now, so a slow one isn't started twice.
static RUNNING: LazyLock<Mutex<HashSet<(i64, CheckKind)>>> = LazyLock::new(Mutex::default);

/// What one check saw.
#[derive(Debug)]
pub struct Outcome {
    pub ok: bool,
    pub duration_ms: Option<f64>,
    pub detail: String,
    pub expires_at: Option<Timestamp>,
}

impl Outcome {
    pub fn new(ok: bool, detail: String) -> Self {
        Self {
            ok,
            duration_ms: None,
            detail,
            expires_at: None,
        }
    }

    pub fn failed(detail: String) -> Self {
        Self::new(false, detail)
    }

    pub fn timed(ok: bool, started: Instant, detail: String) -> Self {
        Self {
            duration_ms: Some(started.elapsed().as_secs_f64() * 1000.0),
            ..Self::new(ok, detail)
        }
    }
}

/// The tick: starts each check that is due and not running yet, without waiting for it.
pub async fn tick() -> laravel::Result<()> {
    for (site, kind) in due().await? {
        if !RUNNING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((site.id, kind))
        {
            continue;
        }
        laravel::task::spawn(async move {
            if let Err(error) = run(&site, kind).await {
                tracing::warn!(site = site.id, %kind, %error, "a check failed to run");
            }
            RUNNING
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&(site.id, kind));
        });
    }
    Ok(())
}

/// Runs every check that is due, one after another, and waits for them.
pub async fn run_due() -> laravel::Result<()> {
    for (site, kind) in due().await? {
        run(&site, kind).await?;
    }
    Ok(())
}

/// The checks whose time has come.
async fn due() -> laravel::Result<Vec<(Site, CheckKind)>> {
    let now = laravel::now().timestamp();
    let states: HashMap<(i64, CheckKind), CheckState> = CheckState::all()
        .await?
        .into_iter()
        .map(|state| ((state.site_id, state.kind), state))
        .collect();

    let mut due = Vec::new();
    for site in Site::all().await? {
        for kind in KINDS {
            if site.checks(kind) && is_due(&site, kind, states.get(&(site.id, kind)), now) {
                due.push((site.clone(), kind));
            }
        }
    }
    Ok(due)
}

fn is_due(site: &Site, kind: CheckKind, state: Option<&CheckState>, now: Timestamp) -> bool {
    let Some(state) = state else {
        return true;
    };
    if kind == CheckKind::Heartbeat {
        return !state.down && now > heartbeat_deadline(site, state);
    }
    let Some(checked_at) = state.checked_at else {
        return true;
    };
    let mut every = match kind {
        CheckKind::Certificate => CERTIFICATE_EVERY,
        CheckKind::Domain => DOMAIN_EVERY,
        _ => site.interval_seconds,
    };
    // A failure waiting to be confirmed is tried again soon, not in six hours.
    if state.streak > 0 && kind == CheckKind::Certificate {
        every = every.min(site.interval_seconds);
    }
    now >= checked_at + SignedDuration::from_secs(every)
}

/// When a heartbeat is missed: the interval and the grace after the last beat, or after the
/// check was set up when none came yet.
fn heartbeat_deadline(site: &Site, state: &CheckState) -> Timestamp {
    let last = state.beat_at.unwrap_or(state.created_at);
    last + SignedDuration::from_secs(site.heartbeat_interval_seconds + site.heartbeat_grace_seconds)
}

/// Runs one check of a site, stores what it saw, and tells the channels what changed.
pub async fn run(site: &Site, kind: CheckKind) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let mut stored = state_of(site.id, kind).await?;
    let mut state = stored.clone();

    let messages = if kind == CheckKind::Heartbeat {
        if state.down || now <= heartbeat_deadline(site, &state) {
            return Ok(());
        }
        let last = state.beat_at.unwrap_or(state.created_at);
        let detail = format!("no heartbeat for {}", human(now.duration_since(last)));
        append(site.id, kind, now, &Outcome::failed(detail.clone())).await?;
        state.checked_at = Some(now);
        state.detail = Some(detail.clone());
        let missed_at = last + SignedDuration::from_secs(site.heartbeat_interval_seconds);
        let change = state::record(&mut state, false, missed_at, 1);
        texts(site, kind, &change, &Expiry::Quiet, &detail)
    } else {
        let Some(url) = site.url.as_deref() else {
            return Ok(());
        };
        let outcome = match kind {
            CheckKind::Uptime => uptime::check(site, url).await,
            CheckKind::Certificate => {
                let timeout = Duration::from_secs(u64::try_from(site.timeout_seconds).unwrap_or(10));
                certificate::check(url, timeout).await
            }
            _ => domain::check(url, now).await,
        };
        append(site.id, kind, now, &outcome).await?;
        state.checked_at = Some(now);
        state.detail = Some(outcome.detail.clone());
        state.expires_at = outcome.expires_at.or(state.expires_at);

        let change = match kind {
            CheckKind::Domain => Change::None,
            _ => state::record(&mut state, outcome.ok, now, site.confirm_checks),
        };
        let expiry = match (kind, outcome.expires_at) {
            (CheckKind::Certificate, Some(expires_at)) if outcome.ok => {
                state::expiry(&mut state, days_between(now, expires_at), &CERTIFICATE_WARNINGS)
            }
            (CheckKind::Domain, Some(expires_at)) => {
                state::expiry(&mut state, days_between(now, expires_at), &DOMAIN_WARNINGS)
            }
            _ => Expiry::Quiet,
        };
        texts(site, kind, &change, &expiry, &outcome.detail)
    };

    save(&mut stored, state).await?;
    for text in messages {
        notify::alert(site, kind, &text).await?;
    }
    Ok(())
}

/// Takes a heartbeat. Returns `false` when no site with heartbeats on has this token.
pub async fn beat(token: &str) -> laravel::Result<bool> {
    if token.is_empty() || token.len() > 64 {
        return Ok(false);
    }
    let Some(site) = Site::query()
        .filter(Site::heartbeat_token.eq(token) & Site::heartbeat.eq(true))
        .first()
        .await?
    else {
        return Ok(false);
    };

    let now = laravel::now().timestamp();
    append(
        site.id,
        CheckKind::Heartbeat,
        now,
        &Outcome::new(true, "beat".to_owned()),
    )
    .await?;
    let mut stored = state_of(site.id, CheckKind::Heartbeat).await?;
    let mut state = stored.clone();
    state.beat_at = Some(now);
    state.checked_at = Some(now);
    state.detail = Some("beat".to_owned());
    let change = state::record(&mut state, true, now, 1);
    save(&mut stored, state).await?;

    for text in texts(&site, CheckKind::Heartbeat, &change, &Expiry::Quiet, "") {
        notify::alert(&site, CheckKind::Heartbeat, &text).await?;
    }
    Ok(true)
}

/// The messages a change and an expiry call for.
fn texts(site: &Site, kind: CheckKind, change: &Change, expiry: &Expiry, detail: &str) -> Vec<String> {
    let name = &site.name;
    let mut texts = Vec::new();
    match (kind, change) {
        (_, Change::None) => {}
        (CheckKind::Uptime, Change::Down) => texts.push(format!("{name} is down\n{detail}")),
        (CheckKind::Uptime, Change::Up { downtime }) => {
            texts.push(format!("{name} is up again after {}\n{detail}", human(*downtime)));
        }
        (CheckKind::Certificate, Change::Down) => {
            texts.push(format!("{name}: the certificate is invalid\n{detail}"));
        }
        (CheckKind::Certificate, Change::Up { .. }) => {
            texts.push(format!("{name}: the certificate is valid again\n{detail}"));
        }
        (CheckKind::Heartbeat, Change::Down) => texts.push(format!(
            "{name}: {detail}\nExpected every {}",
            human(SignedDuration::from_secs(site.heartbeat_interval_seconds))
        )),
        (CheckKind::Heartbeat, Change::Up { downtime }) => {
            texts.push(format!("{name}: the heartbeat is back after {}", human(*downtime)));
        }
        (CheckKind::Domain, _) => {}
    }
    let what = if kind == CheckKind::Domain {
        "the domain"
    } else {
        "the certificate"
    };
    match expiry {
        Expiry::Quiet => {}
        Expiry::Warn { days_left } if *days_left <= 0 => {
            texts.push(format!("{name}: {what} has expired\n{detail}"));
        }
        Expiry::Warn { days_left: 1 } => texts.push(format!("{name}: {what} expires in 1 day\n{detail}")),
        Expiry::Warn { days_left } => {
            texts.push(format!("{name}: {what} expires in {days_left} days\n{detail}"));
        }
        Expiry::Renewed => texts.push(format!("{name}: {what} was renewed\n{detail}")),
    }
    texts
}

/// Where a check stands, created the first time it is asked for.
async fn state_of(site_id: i64, kind: CheckKind) -> laravel::Result<CheckState> {
    let found = CheckState::query()
        .filter(CheckState::site_id.eq(site_id) & CheckState::kind.eq(kind))
        .first()
        .await?;
    match found {
        Some(state) => Ok(state),
        None => create!(CheckState { site_id, kind }).await,
    }
}

async fn save(stored: &mut CheckState, state: CheckState) -> laravel::Result<()> {
    update!(stored {
        down: state.down,
        streak: state.streak,
        streak_since: state.streak_since,
        down_since: state.down_since,
        warned_days: state.warned_days,
        expires_at: state.expires_at,
        beat_at: state.beat_at,
        checked_at: state.checked_at,
        detail: state.detail,
    })
    .await
}

async fn append(site_id: i64, kind: CheckKind, at: Timestamp, outcome: &Outcome) -> duck::Result<()> {
    let row = Check {
        site_id,
        kind,
        checked_at: at,
        ok: outcome.ok,
        duration_ms: outcome.duration_ms,
        detail: Some(outcome.detail.chars().take(1000).collect()),
    };
    duck::append("checks", [row]).await?;
    duck::flush().await
}

/// The share of passed uptime checks, in percent, over the last day, week and month; `None`
/// where no check ran in that time.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Uptime {
    #[serde(rename = "24h")]
    pub day: Option<f64>,
    #[serde(rename = "7d")]
    pub week: Option<f64>,
    #[serde(rename = "30d")]
    pub month: Option<f64>,
}

#[derive(duck::FromRow)]
struct SiteUptime {
    site_id: i64,
    day: Option<f64>,
    week: Option<f64>,
    month: Option<f64>,
}

/// The uptime of every site that has uptime checks.
pub async fn uptimes() -> duck::Result<HashMap<i64, Uptime>> {
    let now = laravel::now().timestamp();
    let day = now - SignedDuration::from_hours(24);
    let week = now - SignedDuration::from_hours(24 * 7);
    let month = now - SignedDuration::from_hours(24 * 30);
    let kind = CheckKind::Uptime;
    let rows = duck::query!(
        "SELECT site_id,
                avg(CASE WHEN ok THEN 100.0 ELSE 0.0 END) FILTER (WHERE checked_at >= {day}) AS day,
                avg(CASE WHEN ok THEN 100.0 ELSE 0.0 END) FILTER (WHERE checked_at >= {week}) AS week,
                avg(CASE WHEN ok THEN 100.0 ELSE 0.0 END) AS month
         FROM checks WHERE kind = {kind} AND checked_at >= {month}
         GROUP BY site_id"
    )
    .select_as::<SiteUptime>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.site_id,
                Uptime {
                    day: row.day,
                    week: row.week,
                    month: row.month,
                },
            )
        })
        .collect())
}

/// Forgets what was seen of a site's checks of these kinds, as when the check is turned off or
/// the URL changes.
pub async fn forget(site_id: i64, kinds: &[CheckKind]) -> laravel::Result<()> {
    if kinds.is_empty() {
        return Ok(());
    }
    CheckState::query()
        .filter(CheckState::site_id.eq(site_id) & CheckState::kind.is_in(kinds.iter().copied()))
        .delete()
        .await?;
    Ok(())
}
