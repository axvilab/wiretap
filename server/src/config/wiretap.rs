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

    /// The share of traces kept, from `0` to `1`. A trace is kept or dropped whole.
    #[env("WIRETAP_SAMPLE", default = 1.0)]
    pub sample: f64,

    /// Where the key of the UI's sessions is kept when `APP_KEY` isn't set.
    #[env("WIRETAP_KEY_PATH", default = "storage/app/app.key")]
    pub key_path: String,

    /// Where payloads wait on disk when the memory buffer is full, and where refused ones go.
    #[env("WIRETAP_SPOOL_PATH", default = "storage/app/spool")]
    pub spool_path: String,
}
