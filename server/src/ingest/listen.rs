//! The ingest ports: `POST /ingest` on `WIRETAP_INGEST_PORT` and `POST /v1/traces` on
//! `WIRETAP_OTLP_PORT`. The first also takes the heartbeats of watched sites at
//! `/heartbeat/{token}`, where the token is the key.
//!
//! They run in the server beside the framework's own port, which serves the read API and the UI,
//! because each listens on an address of its own. They do nothing but check the key, unzip the
//! body and hand it to the [`Buffer`]; the answer never waits for DuckDB.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use laravel::context::Context;
use tokio::sync::watch;

use super::{Buffer, Format, Item, buffer};
use crate::config::Wiretap;

/// The largest payload taken, zipped and unzipped.
pub const MAX_BODY: usize = 50 * 1024 * 1024;

static INGEST_LISTENING: AtomicBool = AtomicBool::new(false);
static OTLP_LISTENING: AtomicBool = AtomicBool::new(false);
static STOP: OnceLock<watch::Sender<bool>> = OnceLock::new();

#[derive(Clone)]
struct Ingest {
    buffer: Arc<Buffer>,
    key: Option<Arc<str>>,
    /// The application's context, for the heartbeats, which read and write its databases.
    context: Option<Context>,
}

/// Starts the ingest ports, once; a port that couldn't be opened is tried again on the next call.
pub async fn listen() -> laravel::Result<()> {
    let config = laravel::config().section::<Wiretap>().clone();
    let state = Ingest {
        buffer: buffer().await?,
        key: config.ingest_key.filter(|key| !key.is_empty()).map(Arc::from),
        context: Context::current(),
    };
    let host = config.ingest_host.as_str();

    let wiretap = Router::new()
        .route("/ingest", post(wiretap_format))
        .route("/heartbeat/{token}", get(heartbeat).post(heartbeat));
    serve(
        &INGEST_LISTENING,
        host,
        config.ingest_port,
        wiretap,
        state.clone(),
        "Wiretap ingest",
    )
    .await?;

    let otlp = Router::new().route("/v1/traces", post(otlp_traces));
    serve(&OTLP_LISTENING, host, config.otlp_port, otlp, state, "OTLP ingest").await
}

async fn serve(
    listening: &'static AtomicBool,
    host: &str,
    port: u16,
    router: Router<Ingest>,
    state: Ingest,
    what: &str,
) -> laravel::Result<()> {
    if listening.load(Ordering::Acquire) {
        return Ok(());
    }
    let listener = tokio::net::TcpListener::bind((host, port))
        .await
        .map_err(|error| laravel::Error::msg(format!("{what} can't listen on {host}:{port}: {error}")))?;
    listening.store(true, Ordering::Release);
    tracing::info!("{what} listening on {host}:{port}");

    let router = router.layer(DefaultBodyLimit::max(MAX_BODY)).with_state(state);
    let mut stopped = stopping();
    tokio::spawn(async move {
        let stop = async move {
            let _ = stopped.wait_for(|stop| *stop).await;
        };
        if let Err(error) = axum::serve(listener, router).with_graceful_shutdown(stop).await {
            tracing::error!(%error, "an ingest port stopped");
        }
        listening.store(false, Ordering::Release);
    });
    Ok(())
}

/// Turns true as the server stops, so the ports close.
pub fn stopping() -> watch::Receiver<bool> {
    STOP.get_or_init(|| watch::channel(false).0).subscribe()
}

/// Closes the ingest ports, lets the Redis reader finish, and moves what waits in memory to the spool, as the server stops.
pub async fn stop() -> laravel::Result<()> {
    if let Some(stop) = STOP.get() {
        stop.send_replace(true);
    }
    super::redis::stopped().await;
    buffer().await?.spool_memory().await;
    Ok(())
}

async fn wiretap_format(State(ingest): State<Ingest>, headers: HeaderMap, body: Bytes) -> Response {
    let body = match check(&ingest, &headers, &body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    ingest
        .buffer
        .accept(Item {
            format: Format::Wiretap,
            body,
        })
        .await;

    (
        StatusCode::ACCEPTED,
        [(header::CONTENT_TYPE, "application/json")],
        r#"{"status":"accepted"}"#,
    )
        .into_response()
}

async fn otlp_traces(State(ingest): State<Ingest>, headers: HeaderMap, body: Bytes) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let format = if content_type.starts_with("application/x-protobuf") {
        Format::OtlpProtobuf
    } else if content_type.starts_with("application/json") {
        Format::OtlpJson
    } else {
        return (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "send application/x-protobuf or application/json",
        )
            .into_response();
    };
    let body = match check(&ingest, &headers, &body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    ingest.buffer.accept(Item { format, body }).await;

    // An empty ExportTraceServiceResponse: nothing in protobuf, `{}` in JSON.
    match format {
        Format::OtlpJson => (StatusCode::OK, [(header::CONTENT_TYPE, "application/json")], "{}").into_response(),
        _ => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/x-protobuf")],
            Vec::new(),
        )
            .into_response(),
    }
}

/// A heartbeat of a watched site. The token in the path is its key, so it needs no ingest key.
async fn heartbeat(State(ingest): State<Ingest>, Path(token): Path<String>) -> Response {
    let Some(context) = ingest.context else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match context.scope(crate::monitor::beat(&token)).await {
        Ok(true) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"status":"ok"}"#,
        )
            .into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, "unknown heartbeat").into_response(),
        Err(error) => {
            tracing::error!(%error, "a heartbeat can't be stored");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// The key, then the body unzipped within the limit.
fn check(ingest: &Ingest, headers: &HeaderMap, body: &[u8]) -> Result<Vec<u8>, Response> {
    if let Some(key) = &ingest.key {
        let given = headers
            .get("x-wiretap-key")
            .and_then(|value| value.to_str().ok())
            .or_else(|| bearer(headers))
            .unwrap_or_default();
        if !same_secret(given.as_bytes(), key.as_bytes()) {
            return Err((StatusCode::UNAUTHORIZED, "invalid ingest key").into_response());
        }
    }

    let gzip = headers
        .get(header::CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|encoding| encoding.eq_ignore_ascii_case("gzip"));
    let body = if gzip {
        gunzip(body, MAX_BODY).map_err(|error| match error {
            Unzip::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "payload too large").into_response(),
            Unzip::Broken(error) => (StatusCode::BAD_REQUEST, format!("invalid gzip body: {error}")).into_response(),
        })?
    } else {
        body.to_vec()
    };
    if body.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "empty body").into_response());
    }
    Ok(body)
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

/// Compares two secrets in time that doesn't depend on where they differ.
pub fn same_secret(given: &[u8], expected: &[u8]) -> bool {
    if given.len() != expected.len() {
        return false;
    }
    given.iter().zip(expected).fold(0u8, |diff, (a, b)| diff | (a ^ b)) == 0
}

#[derive(Debug)]
pub(super) enum Unzip {
    TooLarge,
    Broken(std::io::Error),
}

pub(super) fn gunzip(body: &[u8], limit: usize) -> Result<Vec<u8>, Unzip> {
    let mut out = Vec::new();
    flate2::read::MultiGzDecoder::new(body)
        .take(limit as u64 + 1)
        .read_to_end(&mut out)
        .map_err(Unzip::Broken)?;
    if out.len() > limit {
        return Err(Unzip::TooLarge);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn gzip_bodies_unzip_within_the_limit() {
        assert_eq!(gunzip(&gzip(b"{\"v\":1}"), 100).unwrap(), b"{\"v\":1}");
        assert!(matches!(gunzip(&gzip(&[b'a'; 101]), 100), Err(Unzip::TooLarge)));
        assert!(matches!(gunzip(b"not gzip", 100), Err(Unzip::Broken(_))));
    }

    #[test]
    fn secrets_must_match_exactly() {
        assert!(same_secret(b"key-123", b"key-123"));
        assert!(!same_secret(b"key-124", b"key-123"));
        assert!(!same_secret(b"key-12", b"key-123"));
        assert!(!same_secret(b"", b"key-123"));
    }

    #[test]
    fn the_key_comes_as_a_header_or_a_bearer_token() {
        let ingest = |key: Option<&str>| Ingest {
            buffer: Arc::new(Buffer::new(super::super::Spool::new("unused"))),
            key: key.map(Arc::from),
            context: None,
        };
        let mut headers = HeaderMap::new();
        assert!(check(&ingest(None), &headers, b"{}").is_ok());
        assert_eq!(
            check(&ingest(Some("k")), &headers, b"{}").unwrap_err().status(),
            StatusCode::UNAUTHORIZED
        );

        headers.insert("x-wiretap-key", "k".parse().unwrap());
        assert!(check(&ingest(Some("k")), &headers, b"{}").is_ok());

        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer k".parse().unwrap());
        assert!(check(&ingest(Some("k")), &headers, b"{}").is_ok());
        assert_eq!(
            check(&ingest(None), &headers, b"").unwrap_err().status(),
            StatusCode::BAD_REQUEST
        );
    }
}
