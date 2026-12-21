use std::collections::HashMap;

use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes};
use laravel_duckdb as duck;
use serde::Serialize;

use crate::models::{CheckState, Site};
use crate::monitor::{self, Uptime};
use crate::telemetry::{Check, CheckKind};

/// What may be set on a site. Every field may be left out of an update.
#[laravel::input(fills = Site)]
#[validate(anyone)]
#[derive(navis::Fields)]
pub struct SiteInput {
    #[validate(required, max_length(255))]
    pub name: Sometimes<String>,
    #[validate(url, max_length(2048))]
    pub url: Sometimes<Option<String>>,
    pub uptime: Sometimes<bool>,
    pub certificate: Sometimes<bool>,
    pub domain: Sometimes<bool>,
    pub heartbeat: Sometimes<bool>,
    #[validate(min_value(10), max_value(86_400))]
    pub interval_seconds: Sometimes<i64>,
    #[validate(min_value(1), max_value(60))]
    pub timeout_seconds: Sometimes<i64>,
    #[validate(min_value(100), max_value(599))]
    pub expected_status: Sometimes<Option<i64>>,
    #[validate(max_length(255))]
    pub keyword: Sometimes<Option<String>>,
    #[validate(min_value(1), max_value(10))]
    pub confirm_checks: Sometimes<i64>,
    #[validate(min_value(60), max_value(2_592_000))]
    pub heartbeat_interval_seconds: Sometimes<i64>,
    #[validate(min_value(0), max_value(86_400))]
    pub heartbeat_grace_seconds: Sometimes<i64>,
}

/// A site with where each of its checks stands and its uptime.
#[derive(Serialize)]
pub struct SiteView {
    #[serde(flatten)]
    pub site: Site,
    pub states: Vec<CheckState>,
    pub uptime: Uptime,
}

#[laravel::query]
pub struct ChecksQuery {
    kind: Option<CheckKind>,
    #[default = 100]
    #[validate(min_value(1), max_value(1000))]
    limit: u32,
}

/// Every site, by name.
pub async fn index() -> laravel::Result<Json<Vec<SiteView>>> {
    let sites = Site::query().order_by(Site::name).get().await?;
    let mut states: HashMap<i64, Vec<CheckState>> = HashMap::new();
    for state in CheckState::all().await? {
        states.entry(state.site_id).or_default().push(state);
    }
    let uptimes = monitor::uptimes().await?;

    Ok(Json(
        sites
            .into_iter()
            .map(|site| SiteView {
                states: states.remove(&site.id).unwrap_or_default(),
                uptime: uptimes.get(&site.id).copied().unwrap_or_default(),
                site,
            })
            .collect(),
    ))
}

pub async fn show(site: Site) -> laravel::Result<Json<SiteView>> {
    Ok(Json(view(site).await?))
}

pub async fn store(Valid(input): Valid<SiteInput>) -> laravel::Result<Created<SiteView>> {
    let Some(name) = input.name.present().cloned() else {
        laravel::validation::invalid!(name => "The name field is required.");
    };
    check_new(&input)?;

    let site = create!(Site {
        name,
        heartbeat_token: Site::new_token(),
        ..input
    })
    .await?;
    Ok(Created(view(site).await?))
}

pub async fn update(mut site: Site, Valid(input): Valid<SiteInput>) -> laravel::Result<Json<SiteView>> {
    check_change(&site, &input)?;

    let before = site.clone();
    update!(site { ..input }).await?;
    forget_changed(&before, &site).await?;

    Ok(Json(view(site).await?))
}

/// Deletes the site with its alert rules and its checks.
pub async fn destroy(site: Site) -> laravel::Result<NoContent> {
    delete(site).await?;
    Ok(NoContent)
}

/// What a new site needs besides the input's rules: a URL its checks can use.
pub fn check_new(input: &SiteInput) -> laravel::Result<()> {
    let flag = |field: &Sometimes<bool>| field.present().copied().unwrap_or(false);
    check_targets(
        input.url.present().cloned().flatten().as_deref(),
        flag(&input.uptime),
        flag(&input.certificate),
        flag(&input.domain),
    )
}

/// The same for a change of `site`: what the input leaves out stays as the site has it.
pub fn check_change(site: &Site, input: &SiteInput) -> laravel::Result<()> {
    let url = match &input.url {
        Sometimes::Present(url) => url.clone(),
        Sometimes::Missing => site.url.clone(),
    };
    let flag = |field: &Sometimes<bool>, current: bool| field.present().copied().unwrap_or(current);
    check_targets(
        url.as_deref(),
        flag(&input.uptime, site.uptime),
        flag(&input.certificate, site.certificate),
        flag(&input.domain, site.domain),
    )
}

/// A check turned off, or pointed at another URL, starts over.
pub async fn forget_changed(before: &Site, after: &Site) -> laravel::Result<()> {
    let stale: Vec<CheckKind> = [
        CheckKind::Uptime,
        CheckKind::Certificate,
        CheckKind::Domain,
        CheckKind::Heartbeat,
    ]
    .into_iter()
    .filter(|kind| {
        (before.checks(*kind) && !after.checks(*kind)) || (*kind != CheckKind::Heartbeat && before.url != after.url)
    })
    .collect();
    monitor::forget(after.id, &stale).await
}

/// Deletes the site with its alert rules and its checks.
pub async fn delete(site: Site) -> laravel::Result<()> {
    let id = site.id;
    site.delete().await?;
    duck::query!("DELETE FROM checks WHERE site_id = {id}")
        .execute()
        .await?;
    Ok(())
}

/// The site's newest checks, newest first, of one kind or all.
pub async fn checks(site: Site, Query(query): Query<ChecksQuery>) -> laravel::Result<Json<Vec<Check>>> {
    let (id, limit) = (site.id, query.limit);
    let checks = match query.kind {
        Some(kind) => {
            duck::query!(
                "SELECT * FROM checks WHERE site_id = {id} AND kind = {kind} ORDER BY checked_at DESC LIMIT {limit}"
            )
            .select_as::<Check>()
            .await?
        }
        None => {
            duck::query!("SELECT * FROM checks WHERE site_id = {id} ORDER BY checked_at DESC LIMIT {limit}")
                .select_as::<Check>()
                .await?
        }
    };
    Ok(Json(checks))
}

pub async fn view(site: Site) -> laravel::Result<SiteView> {
    let states = CheckState::query()
        .filter(CheckState::site_id.eq(site.id))
        .get()
        .await?;
    let uptime = monitor::uptimes().await?.get(&site.id).copied().unwrap_or_default();
    Ok(SiteView { site, states, uptime })
}

/// What the checks need of the URL.
fn check_targets(url: Option<&str>, uptime: bool, certificate: bool, domain: bool) -> laravel::Result<()> {
    let mut errors = InvalidInput::new();
    match url.map(url::Url::parse) {
        None if uptime || certificate || domain => {
            errors.add("url", "The uptime, certificate and domain checks need a URL.");
        }
        None => {}
        Some(Err(_)) => {
            errors.add("url", "The url field must be a valid URL.");
        }
        Some(Ok(parsed)) => {
            if !parsed.username().is_empty() || parsed.password().is_some() {
                errors.add("url", "The URL may not hold a user name or password.");
            }
            if certificate && parsed.scheme() != "https" {
                errors.add("certificate", "The certificate check needs an https URL.");
            }
            if domain && url.and_then(monitor::domain::registrable).is_none() {
                errors.add("domain", "The domain check needs a URL with a registered domain name.");
            }
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.into()) }
}
