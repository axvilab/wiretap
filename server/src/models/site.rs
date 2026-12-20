use laravel::model::model;
use laravel::time::Timestamp;

use crate::telemetry::CheckKind;

/// A site Wiretap watches, and which checks it runs on it.
#[model]
pub struct Site {
    pub id: i64,
    pub name: String,
    /// The address the uptime, certificate and domain checks use; a heartbeat needs none.
    pub url: Option<String>,
    #[default]
    pub uptime: bool,
    #[default]
    pub certificate: bool,
    #[default]
    pub domain: bool,
    #[default]
    pub heartbeat: bool,
    /// Seconds between uptime checks, and between the tries of a check that started failing.
    #[default]
    pub interval_seconds: i64,
    #[default]
    pub timeout_seconds: i64,
    /// The status the site must answer with; without it any `2xx` or `3xx` is up.
    pub expected_status: Option<i64>,
    /// Text the page must contain.
    pub keyword: Option<String>,
    /// Checks in a row that must agree before the site counts as down, or up again.
    #[default]
    pub confirm_checks: i64,
    /// The secret in `/heartbeat/{token}`.
    pub heartbeat_token: String,
    /// How often the heartbeat should come.
    #[default]
    pub heartbeat_interval_seconds: i64,
    /// How late it may be before it counts as missed.
    #[default]
    pub heartbeat_grace_seconds: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Site {
    /// Whether the check of this kind is on.
    pub fn checks(&self, kind: CheckKind) -> bool {
        match kind {
            CheckKind::Uptime => self.uptime,
            CheckKind::Certificate => self.certificate,
            CheckKind::Domain => self.domain,
            CheckKind::Heartbeat => self.heartbeat,
        }
    }

    /// A new heartbeat token.
    pub fn new_token() -> String {
        laravel::str::random(32)
    }
}
