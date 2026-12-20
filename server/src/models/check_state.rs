use laravel::model::model;
use laravel::time::Timestamp;

use crate::telemetry::CheckKind;

/// Where one check of a site stands, kept so a restart neither repeats an alert nor misses a
/// recovery.
#[model]
pub struct CheckState {
    pub id: i64,
    pub site_id: i64,
    pub kind: CheckKind,
    /// Whether the channels were told it is down.
    #[default]
    pub down: bool,
    /// Results in a row that disagree with `down`.
    #[default]
    pub streak: i64,
    /// When that streak began.
    pub streak_since: Option<Timestamp>,
    /// When the outage began: the first failed check.
    pub down_since: Option<Timestamp>,
    /// The smallest warning threshold, in days, already sent for the certificate or domain.
    pub warned_days: Option<i64>,
    /// When the certificate or domain expires.
    pub expires_at: Option<Timestamp>,
    /// When the last heartbeat came.
    pub beat_at: Option<Timestamp>,
    pub checked_at: Option<Timestamp>,
    /// What the last check saw.
    pub detail: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
