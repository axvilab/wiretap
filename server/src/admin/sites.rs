//! Sites in the panel: written through the API's `SiteInput` and its checks, shown with where
//! each check stands and the site's uptime.

use laravel::model::{CreateBuilder, UpdateBuilder};
use laravel::time::Timestamp;
use navis::block::{Badge, Block, Button, Card, CodeLanguage, Detail, Grid, Section, Stat, Text};
use navis::{
    Color, Columns, Direction, Form, Icon, Look, MenuGroup, PageContext, RecordContext, Resource, Screens, Table,
};
use serde_json::json;

use super::WATCHING;
use crate::http::handlers::sites::{self, SiteInput};
use crate::models::{CheckState, Site, User};
use crate::monitor::{self, Uptime};
use crate::telemetry::CheckKind;

pub struct Sites;

#[navis::resource(input = SiteInput)]
impl Resource for Sites {
    type Model = Site;
    const ICON: Icon = Icon::Globe;
    const GROUP: Option<MenuGroup> = Some(WATCHING);

    fn table(table: Table<Site>) -> Table<Site> {
        table
            .column(Site::name)
            .searchable()
            .sortable()
            .column(Site::url)
            .label("URL")
            .code(CodeLanguage::Text)
            .searchable()
            .column(Site::uptime)
            .column(Site::certificate)
            .column(Site::domain)
            .column(Site::heartbeat)
            .default_sort(Site::name, Direction::Ascending)
    }

    fn form(form: Form<Site>) -> Form<Site> {
        form.field(Site::name)
            .field(Site::url)
            .label("URL")
            .helper("http or https. The uptime, certificate and domain checks need it.")
            .section("Checks to run")
            .columns(Columns::Four)
            .field(Site::uptime)
            .field(Site::certificate)
            .field(Site::domain)
            .field(Site::heartbeat)
            .section("Uptime")
            .columns(Columns::Two)
            .field(Site::interval_seconds)
            .label("Every (seconds)")
            .field(Site::timeout_seconds)
            .label("Timeout (seconds)")
            .field(Site::expected_status)
            .helper("Without it any 2xx or 3xx is up.")
            .field(Site::keyword)
            .helper("Text the page must contain.")
            .field(Site::confirm_checks)
            .helper("Checks in a row before it counts as down, or up again.")
            .section("Heartbeat")
            .columns(Columns::Two)
            .field(Site::heartbeat_interval_seconds)
            .label("Expected every (seconds)")
            .field(Site::heartbeat_grace_seconds)
            .label("Grace (seconds)")
    }

    /// A new site starts with the API's defaults.
    async fn create(_cx: PageContext<User>) -> navis::Result<serde_json::Value> {
        Ok(json!({
            "uptime": true,
            "interval_seconds": 60,
            "timeout_seconds": 10,
            "confirm_checks": 2,
            "heartbeat_interval_seconds": 3600,
            "heartbeat_grace_seconds": 300,
        }))
    }

    async fn store(_cx: PageContext<User>, input: &SiteInput, create: CreateBuilder<Site>) -> navis::Result<Site> {
        sites::check_new(input)?;
        create.set(Site::heartbeat_token, Site::new_token()).await
    }

    async fn update(
        cx: RecordContext<User, Site>,
        input: &SiteInput,
        update: UpdateBuilder<'_, Site>,
    ) -> navis::Result<()> {
        sites::check_change(cx.record(), input)?;
        update.await?;
        if let Some(after) = Site::find(cx.record().id).await? {
            sites::forget_changed(cx.record(), &after).await?;
        }
        Ok(())
    }

    async fn destroy(_cx: RecordContext<User, Site>, site: Site) -> navis::Result<()> {
        sites::delete(site).await
    }

    /// Above the site's values: its uptime and where each of its checks stands.
    fn screens(screens: Screens<Site>) -> Screens<Site> {
        screens.record(|record| record.above_using(async |cx: RecordContext<User, Site>| standing(cx.record()).await))
    }
}

/// The uptime figures, a card for each check the site runs, and the way to its checks.
async fn standing(site: &Site) -> navis::Result<Vec<Block>> {
    let states = CheckState::query()
        .filter(CheckState::site_id.eq(site.id))
        .get()
        .await?;
    let uptime = monitor::uptimes().await?.get(&site.id).copied().unwrap_or_default();

    let mut cards = Grid::new(Columns::Two);
    for kind in [
        CheckKind::Uptime,
        CheckKind::Certificate,
        CheckKind::Domain,
        CheckKind::Heartbeat,
    ] {
        if site.checks(kind) {
            let state = states.iter().find(|state| state.kind == kind);
            cards = cards.add(check_card(site, kind, state));
        }
    }

    let checks = super::checks::url_for(site);
    Ok(vec![
        uptime_figures(uptime).into(),
        Section::new("Where its checks stand")
            .actions([Button::link("All checks", checks)
                .look(Look::Outline)
                .icon(Icon::ListChecks)])
            .add(cards)
            .into(),
    ])
}

fn uptime_figures(uptime: Uptime) -> Grid {
    let figure = |label: &str, share: Option<f64>| {
        let stat = Stat::new(
            label,
            share.map_or_else(|| "—".to_owned(), |share| format!("{share:.2}%")),
        );
        match share {
            Some(share) if share >= 99.0 => stat.color(Color::Success),
            Some(share) if share >= 95.0 => stat.color(Color::Warning),
            Some(_) => stat.color(Color::Danger),
            None => stat,
        }
    };
    Grid::new(Columns::Three)
        .add(figure("Uptime, 24 hours", uptime.day))
        .add(figure("Uptime, 7 days", uptime.week))
        .add(figure("Uptime, 30 days", uptime.month))
}

/// Where one check stands: up or down and since when, what it saw, and the days left of a
/// certificate or a domain.
fn check_card(site: &Site, kind: CheckKind, state: Option<&CheckState>) -> Card {
    let title = match kind {
        CheckKind::Uptime => "Uptime",
        CheckKind::Certificate => "Certificate",
        CheckKind::Domain => "Domain",
        CheckKind::Heartbeat => "Heartbeat",
    };
    let checked = state.and_then(|state| state.checked_at.or(state.beat_at));
    let badge = match state {
        Some(state) if state.down => Badge::new("Down").color(Color::Danger),
        Some(_) if checked.is_some() => Badge::new("Up").color(Color::Success),
        _ => Badge::new("Not checked yet"),
    };

    let mut card = Card::new()
        .add(Detail::new(title, badge))
        .when_some(state.and_then(|state| state.down_since), |card, since| {
            card.add(Detail::new("Down since", Text::new(moment(since))))
        })
        .when_some(checked, |card, at| {
            card.add(Detail::new("Last checked", Text::new(moment(at))))
        })
        .when_some(state.and_then(|state| state.detail.clone()), |card, detail| {
            card.add(Detail::new("Saw", Text::new(detail)))
        });
    if matches!(kind, CheckKind::Certificate | CheckKind::Domain)
        && let Some(expires) = state.and_then(|state| state.expires_at)
    {
        let days = (expires.as_second() - laravel::now().timestamp().as_second()).div_euclid(86_400);
        let color = match days {
            ..7 => Color::Danger,
            7..30 => Color::Warning,
            _ => Color::Success,
        };
        card = card.add(
            Detail::new("Days left", Badge::new(days).color(color)).hint(expires.strftime("%Y-%m-%d").to_string()),
        );
    }
    if kind == CheckKind::Heartbeat {
        card = card.add(
            Detail::new("Ping", Text::new(format!("/heartbeat/{}", site.heartbeat_token)).mono())
                .helper("GET or POST on the ingest port, 9090 by default.")
                .copyable(),
        );
    }
    card
}

/// A moment to the second, in UTC.
fn moment(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M:%S UTC").to_string()
}
