use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::{Channel, Site};
use crate::telemetry::CheckKind;

/// A rule: what a channel hears about. No site means every site; no kind means every check.
#[model]
pub struct Alert {
    pub id: i64,
    pub site_id: Option<i64>,
    pub kind: Option<CheckKind>,
    pub channel_id: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub site: BelongsTo<Option<Site>>,
    #[belongs_to]
    pub channel: BelongsTo<Channel>,
}
