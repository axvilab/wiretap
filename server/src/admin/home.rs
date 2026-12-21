//! The first page: how much came in over the last day, and whether every site is up.

use laravel::time::SignedDuration;
use laravel_duckdb as duck;
use navis::block::{Grid, Stat};
use navis::{Color, Columns, Icon, Page, PageContext};

use crate::models::{CheckState, Site, User};

#[navis::page(dashboard, label = "What's wrong now", icon = Icon::Radar)]
pub async fn home(_cx: PageContext<User>) -> navis::Result<Page> {
    let since = laravel::now().timestamp() - SignedDuration::from_hours(24);
    let requests = duck::query!("SELECT count(*) FROM traces WHERE kind = 'request' AND started_at >= {since}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let errors = duck::query!(
        "SELECT count(*) FROM traces WHERE started_at >= {since} AND (error IS NOT NULL OR status >= 500)"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    let mails = duck::query!("SELECT count(*) FROM mails WHERE sent_at >= {since}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let sites = Site::query().count().await?;
    let down = CheckState::query()
        .filter(CheckState::down.eq(true))
        .pluck(CheckState::site_id)
        .await?;
    let down = {
        let mut ids = down;
        ids.sort_unstable();
        ids.dedup();
        ids.len()
    };

    let up = usize::try_from(sites).unwrap_or(0).saturating_sub(down);
    Ok(Page::new("What's wrong now").description("The last 24 hours").add(
        Grid::new(Columns::Four)
            .add(Stat::new("Requests", requests).icon(Icon::Activity))
            .add(
                Stat::new("Errors", errors)
                    .icon(Icon::TriangleExclamationPoint)
                    .when(errors > 0, |stat| stat.color(Color::Danger)),
            )
            .add(
                Stat::new("Mails", mails)
                    .icon(Icon::Mail)
                    .link(navis::url::page::<super::mails::mails>()),
            )
            .add(
                Stat::new("Sites up", format!("{up} / {sites}"))
                    .icon(Icon::Globe)
                    .color(if down > 0 { Color::Danger } else { Color::Success })
                    .link(navis::url::list::<super::sites::Sites>()),
            ),
    ))
}
