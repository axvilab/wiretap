//! Reads the Redis list the PHP package's `redis` driver pushes to: `RPUSH` of a gzipped payload
//! to `wiretap:events`, oldest first with `BLPOP`.
//!
//! Each payload goes into the same [`Buffer`] as the ingest port's, so the same limits, sampling,
//! spool and `rejected/` apply. One task reads; when Redis can't be reached or the connection
//! drops it waits, from one second up to thirty, and tries again. Nothing here stops the server.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use laravel::config::redis::ConnectionConfig;
use laravel::redis::{self, Connection, client};
use tokio::sync::watch;

use super::listen::{MAX_BODY, Unzip, gunzip, stopping};
use super::{Buffer, Format, Item, buffer};
use crate::config::Wiretap;

/// The name of Wiretap's own connection among the application's Redis connections.
const CONNECTION: &str = "wiretap";

/// How long one `BLPOP` waits for a payload, in seconds; the reader looks at whether the server
/// is stopping between two.
const WAIT_SECONDS: f64 = 1.0;

const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

static READING: AtomicBool = AtomicBool::new(false);

/// Turns true once the reader has stopped, as the server stops.
static DONE: std::sync::OnceLock<watch::Sender<bool>> = std::sync::OnceLock::new();

/// Starts the reader, once, when a Redis is configured.
pub async fn read() -> laravel::Result<()> {
    let config = laravel::config().section::<Wiretap>().clone();
    let Some(url) = config.redis() else {
        return Ok(());
    };
    if READING.load(Ordering::Acquire) {
        return Ok(());
    }
    redis::manager().add_connection(CONNECTION, ConnectionConfig::new(url));
    let connection = redis::connection(CONNECTION)?;
    let buffer = buffer().await?;
    READING.store(true, Ordering::Release);
    tracing::info!(queue = %config.redis_queue, "Wiretap reads payloads from Redis");

    let done = DONE.get_or_init(|| watch::channel(false).0).clone();
    tokio::spawn(async move {
        run(&connection, &config.redis_queue, &buffer).await;
        done.send_replace(true);
    });
    Ok(())
}

/// Waits, a few seconds at most, for the reader to finish the payload it is taking, so it reaches
/// the buffer before the buffer goes to the spool.
pub async fn stopped() {
    if !READING.load(Ordering::Acquire) {
        return;
    }
    let Some(done) = DONE.get() else {
        return;
    };
    let mut done = done.subscribe();
    let _ = tokio::time::timeout(Duration::from_secs(3), done.wait_for(|done| *done)).await;
}

async fn run(connection: &Connection, queue: &str, buffer: &Arc<Buffer>) {
    let stop = stopping();
    let mut pause = FIRST_PAUSE;
    while !*stop.borrow() {
        match read_until_lost(connection, queue, buffer, &stop).await {
            Ok(()) => return,
            Err(error) => {
                tracing::warn!(%error, retry_in = ?pause, "Wiretap can't read Redis");
            }
        }
        let mut waiting = stop.clone();
        let _ = tokio::time::timeout(pause, waiting.wait_for(|stop| *stop)).await;
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

/// Takes payloads until the server stops (`Ok`) or the connection fails (`Err`).
async fn read_until_lost(
    connection: &Connection,
    queue: &str,
    buffer: &Buffer,
    stop: &watch::Receiver<bool>,
) -> laravel::Result<()> {
    let mut redis = connection.dedicated().await?;
    tracing::info!(queue, "Wiretap is connected to Redis");
    while !*stop.borrow() {
        let popped: Option<(String, Vec<u8>)> = client::cmd("BLPOP")
            .arg(queue)
            .arg(WAIT_SECONDS)
            .query_async(&mut redis)
            .await?;
        if let Some((_, payload)) = popped {
            take(buffer, payload).await;
        }
    }
    Ok(())
}

/// Hands a payload to the buffer, unzipped, or keeps it in `rejected/` with the reason.
async fn take(buffer: &Buffer, payload: Vec<u8>) {
    match unpack(&payload) {
        Ok(body) => {
            buffer
                .accept(Item {
                    format: Format::Wiretap,
                    body,
                })
                .await;
        }
        Err(reason) => {
            buffer.rejected();
            tracing::warn!(reason, "Wiretap rejected a payload from Redis");
            // One past the limit is not kept: only why.
            let body = if payload.len() > MAX_BODY { Vec::new() } else { payload };
            let item = Item {
                format: Format::Wiretap,
                body,
            };
            if let Err(error) = buffer.spool.reject(&item, None, reason).await {
                tracing::error!(%error, "a rejected payload can't be kept");
                buffer.dropped();
            }
        }
    }
}

/// The payload unzipped when it is gzip, as the app's driver sends it, or as it is.
fn unpack(payload: &[u8]) -> Result<Vec<u8>, &'static str> {
    let body = if payload.starts_with(&[0x1f, 0x8b]) {
        gunzip(payload, MAX_BODY).map_err(|error| match error {
            Unzip::TooLarge => "payload too large",
            Unzip::Broken(_) => "invalid gzip",
        })?
    } else if payload.len() > MAX_BODY {
        return Err("payload too large");
    } else {
        payload.to_vec()
    };
    if body.is_empty() {
        return Err("empty payload");
    }
    Ok(body)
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
    fn payloads_come_gzipped_or_plain() {
        assert_eq!(unpack(&gzip(b"{\"v\":2}")).unwrap(), b"{\"v\":2}");
        assert_eq!(unpack(b"{\"v\":1}").unwrap(), b"{\"v\":1}");
        assert_eq!(unpack(&[0x1f, 0x8b, 0, 1]).unwrap_err(), "invalid gzip");
        assert_eq!(unpack(b"").unwrap_err(), "empty payload");
        assert_eq!(unpack(&gzip(b"")).unwrap_err(), "empty payload");
    }
}
