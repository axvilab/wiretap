use laravel::config::Section;
use laravel_duckdb::ByteSize;

/// Wiretap's own settings, from `WIRETAP_*` variables.
#[derive(Clone, Debug, Section)]
pub struct Wiretap {
    /// The password of the read API and the UI. Without it the web port listens on 127.0.0.1 only.
    #[env("WIRETAP_PASSWORD")]
    pub password: Option<String>,

    /// The key apps send with their data, as `X-Wiretap-Key` or `Authorization: Bearer`. Without
    /// it the ingest ports take data from anyone who reaches them.
    #[env("WIRETAP_INGEST_KEY")]
    pub ingest_key: Option<String>,

    /// The port of the read API and the UI.
    #[env("WIRETAP_WEB_PORT", default = 8080)]
    pub web_port: u16,

    /// The port of `POST /ingest`, Wiretap's own format.
    #[env("WIRETAP_INGEST_PORT", default = 9090)]
    pub ingest_port: u16,

    /// The port of `POST /v1/traces`, OpenTelemetry over HTTP.
    #[env("WIRETAP_OTLP_PORT", default = 4318)]
    pub otlp_port: u16,

    /// The port of the SMTP server that catches mail.
    #[env("WIRETAP_SMTP_PORT", default = 1025)]
    pub smtp_port: u16,

    /// The largest message the SMTP server takes.
    #[env("WIRETAP_MAIL_MAX_SIZE", default = ByteSize::megabytes(25))]
    pub mail_max_size: ByteSize,

    /// Where caught mail keeps its raw message and attachments, a directory per mail.
    #[env("WIRETAP_MAIL_PATH", default = "storage/app/mail")]
    pub mail_path: String,

    /// The address the ingest ports and the SMTP port listen on.
    #[env("WIRETAP_INGEST_HOST", default = "0.0.0.0")]
    pub ingest_host: String,

    /// Days of data to keep; `0` keeps everything.
    #[env("WIRETAP_RETENTION_DAYS", default = 7)]
    pub retention_days: u32,

    /// The most the DuckDB data may take, such as `5GB`; the oldest data goes first.
    #[env("WIRETAP_MAX_SIZE")]
    pub max_size: Option<ByteSize>,

    /// The share of ordinary traces kept, from `0` to `1`. A trace that failed or was slow is
    /// always kept. A trace is kept or dropped whole.
    #[env("WIRETAP_SAMPLE", default = 1.0)]
    pub sample: f64,

    /// Where the key of the UI's sessions is kept when `APP_KEY` isn't set.
    #[env("WIRETAP_KEY_PATH", default = "storage/app/app.key")]
    pub key_path: String,

    /// Where payloads wait on disk when the memory buffer is full, and where refused ones go.
    #[env("WIRETAP_SPOOL_PATH", default = "storage/app/spool")]
    pub spool_path: String,

    /// The Redis the PHP package's `redis` driver pushes to, such as `redis://:secret@redis:6379/0`.
    /// Without it, and without `WIRETAP_REDIS_ADDR`, Wiretap reads no Redis.
    #[env("WIRETAP_REDIS_URL")]
    pub redis_url: Option<String>,

    /// The 0.1 way to name the Redis: `host:port`, with `WIRETAP_REDIS_PASSWORD` and
    /// `WIRETAP_REDIS_DB`. `WIRETAP_REDIS_URL` wins when both are set.
    #[env("WIRETAP_REDIS_ADDR")]
    pub redis_addr: Option<String>,

    #[env("WIRETAP_REDIS_PASSWORD")]
    pub redis_password: Option<String>,

    #[env("WIRETAP_REDIS_DB")]
    pub redis_db: Option<u32>,

    /// The Redis list the payloads wait in, the same name the app's `WIRETAP_REDIS_QUEUE` gives.
    #[env("WIRETAP_REDIS_QUEUE", default = "wiretap:events")]
    pub redis_queue: String,

    /// The PHP app's address, where Wiretap asks it to retry a failed job.
    #[env("WIRETAP_APP_URL")]
    pub app_url: Option<String>,

    /// The secret the PHP app's `WIRETAP_REPLAY_SECRET` holds; retrying needs both.
    #[env("WIRETAP_REPLAY_SECRET")]
    pub replay_secret: Option<String>,
}

impl Wiretap {
    /// The URL of the Redis to read, from `WIRETAP_REDIS_URL` or the 0.1 variables; `None` when
    /// neither is set.
    pub fn redis(&self) -> Option<String> {
        if let Some(url) = self.redis_url.as_deref().filter(|url| !url.trim().is_empty()) {
            return Some(url.trim().to_owned());
        }
        let addr = self
            .redis_addr
            .as_deref()
            .map(str::trim)
            .filter(|addr| !addr.is_empty())?;
        let mut url = url::Url::parse(&format!("redis://{addr}")).ok()?;
        if let Some(password) = self.redis_password.as_deref().filter(|password| !password.is_empty()) {
            url.set_password(Some(password)).ok()?;
        }
        if let Some(db) = self.redis_db {
            url.set_path(&db.to_string());
        }
        Some(url.into())
    }

    /// The app's address and the shared secret, when both are set.
    pub fn retrying(&self) -> Option<(&str, &str)> {
        let url = self.app_url.as_deref().map(str::trim).filter(|url| !url.is_empty())?;
        let secret = self.replay_secret.as_deref().filter(|secret| !secret.is_empty())?;
        Some((url, secret))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redis(vars: &[(&str, &str)]) -> Option<String> {
        Wiretap::from_env(&laravel::config::Env::from_iter(vars.iter().copied())).redis()
    }

    #[test]
    fn the_redis_url_wins_and_the_0_1_variables_still_work() {
        assert_eq!(redis(&[]), None);
        assert_eq!(
            redis(&[
                ("WIRETAP_REDIS_URL", "redis://cache:6379/2"),
                ("WIRETAP_REDIS_ADDR", "other:6379")
            ])
            .as_deref(),
            Some("redis://cache:6379/2")
        );
        assert_eq!(
            redis(&[("WIRETAP_REDIS_ADDR", "redis:6379")]).as_deref(),
            Some("redis://redis:6379")
        );
        assert_eq!(
            redis(&[
                ("WIRETAP_REDIS_ADDR", "redis:6379"),
                ("WIRETAP_REDIS_PASSWORD", "p@ss word"),
                ("WIRETAP_REDIS_DB", "3"),
            ])
            .as_deref(),
            Some("redis://:p%40ss%20word@redis:6379/3")
        );
    }
}
