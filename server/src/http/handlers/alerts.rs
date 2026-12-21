use laravel::http::{Created, NoContent};
use laravel::model::create;
use laravel::prelude::*;

use crate::models::{Alert, Channel, Site};
use crate::telemetry::CheckKind;

/// A rule: no site means every site, no kind means every check.
#[laravel::input(fills = Alert)]
#[validate(anyone)]
#[derive(navis::Fields)]
pub struct AlertInput {
    #[validate(exists(Site::id))]
    pub site_id: Option<i64>,
    pub kind: Option<CheckKind>,
    #[validate(required, exists(Channel::id))]
    pub channel_id: i64,
}

pub async fn index() -> laravel::Result<Json<Vec<Alert>>> {
    Ok(Json(Alert::query().order_by(Alert::id).get().await?))
}

pub async fn store(Valid(input): Valid<AlertInput>) -> laravel::Result<Created<Alert>> {
    Ok(Created(create!(Alert { ..input }).await?))
}

pub async fn destroy(alert: Alert) -> laravel::Result<NoContent> {
    alert.delete().await?;
    Ok(NoContent)
}
