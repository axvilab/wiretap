//! Deletes what isn't worth its space: most of the ordinary traces when `WIRETAP_SAMPLE` asks for a
//! share of them, and the oldest data past `WIRETAP_MAX_SIZE`.
//!
//! A trace may come in parts, from several apps and minutes apart, so a trace is judged only once
//! it has been quiet for a while: until then all of it is stored and shown. One that failed or was
//! slow stays whatever the share.
//!
//! The size: when the DuckDB data and the files of caught mail
//! grow past it, the oldest tenth of the time they cover goes, a tick at a time, until they fit.
//!
//! The size counted is the space the data takes inside the file. Deleted rows leave space the file
//! reuses, so the file stays about the size of the cap; the weekly compaction gives back the rest.

use laravel::time::{SignedDuration, Timestamp};
use laravel_duckdb as duck;

use crate::admin::requests::SLOW_MS;
use crate::config::Wiretap;
use crate::telemetry::analyze::SLOW_QUERY_MS;
use crate::telemetry::sample::keeps;

/// How long a trace must be quiet before it is judged.
const QUIET: SignedDuration = SignedDuration::from_mins(10);

/// How far back the tick looks for traces to judge. Older ones were judged before.
const LOOK_BACK: SignedDuration = SignedDuration::from_hours(1);

/// Traces deleted in one transaction.
const CHUNK: usize = 5_000;

#[derive(duck::FromRow)]
struct Size {
    block_size: i64,
    used_blocks: i64,
}

#[derive(duck::FromRow)]
struct Range {
    oldest: Option<Timestamp>,
    newest: Option<Timestamp>,
}

#[derive(duck::FromRow)]
struct Ordinary {
    trace_id: String,
}

/// The tick: deletes the ordinary traces `WIRETAP_SAMPLE` leaves out.
pub async fn sample() -> laravel::Result<()> {
    sample_at(Timestamp::now()).await
}

/// Judges the traces that are quiet at `now`.
pub async fn sample_at(now: Timestamp) -> laravel::Result<()> {
    let share = laravel::config().section::<Wiretap>().sample;
    if share >= 1.0 {
        return Ok(());
    }

    let since = now - QUIET - LOOK_BACK;
    let left_out: Vec<String> = ordinary(since, now - QUIET)
        .await?
        .into_iter()
        .map(|trace| trace.trace_id)
        .filter(|trace_id| !keeps(trace_id, share))
        .collect();

    for ids in left_out.chunks(CHUNK) {
        delete_traces(ids.to_vec(), since).await?;
    }
    Ok(())
}

/// The traces started after `since` and over before `quiet` in which nothing failed or was slow.
async fn ordinary(since: Timestamp, quiet: Timestamp) -> duck::Result<Vec<Ordinary>> {
    let quiet = quiet.as_microsecond();
    duck::query!(
        "SELECT trace_id FROM (
             SELECT trace_id, epoch_us(started_at) + duration_ms * 1000 AS ended,
                    error IS NOT NULL OR n_plus_one OR slow_queries > 0
                        OR (kind = 'request' AND (status >= 500 OR duration_ms >= {SLOW_MS}))
                        OR (kind = 'command' AND status <> 0) AS matters
             FROM traces WHERE started_at >= {since}
             UNION ALL
             SELECT trace_id, epoch_us(started_at) + duration_ms * 1000 AS ended,
                    status = 'error' OR kind = 'exception'
                        OR (kind = 'query' AND duration_ms >= {SLOW_QUERY_MS}) AS matters
             FROM spans WHERE started_at >= {since}
         )
         GROUP BY trace_id
         HAVING max(ended) < {quiet} AND NOT bool_or(coalesce(matters, false))"
    )
    .select_as()
    .await
}

/// Deletes the traces with their spans and the mails their apps reported; a mail caught by the
/// SMTP port stays.
async fn delete_traces(ids: Vec<String>, since: Timestamp) -> laravel::Result<()> {
    duck::transaction(async |tx| {
        let traces = ids.clone();
        duck::query!(
            tx,
            "DELETE FROM spans WHERE started_at >= {since} AND trace_id IN ({...traces})"
        )
        .execute()
        .await?;
        let traces = ids.clone();
        duck::query!(
            tx,
            "DELETE FROM mails WHERE size IS NULL AND sent_at >= {since} AND trace_id IN ({...traces})"
        )
        .execute()
        .await?;
        let traces = ids.clone();
        duck::query!(
            tx,
            "DELETE FROM traces WHERE started_at >= {since} AND trace_id IN ({...traces})"
        )
        .execute()
        .await?;
        Ok(())
    })
    .await
}

/// The tick: trims the data when it is over the cap.
pub async fn enforce_max_size() -> laravel::Result<()> {
    let Some(cap) = laravel::config().section::<Wiretap>().max_size else {
        return Ok(());
    };
    let used = used_bytes().await? + crate::mail::stored_bytes().await;
    if used <= cap.as_bytes() {
        return Ok(());
    }

    let Some(cutoff) = cutoff().await? else {
        return Ok(());
    };
    tracing::info!(used, cap = cap.as_bytes(), %cutoff, "Wiretap is over WIRETAP_MAX_SIZE; deleting the oldest data");
    delete_before(cutoff).await?;
    Ok(())
}

/// The bytes the data takes inside the DuckDB file.
pub async fn used_bytes() -> duck::Result<u64> {
    let size = duck::query!(
        "SELECT block_size, used_blocks FROM pragma_database_size() WHERE database_name = current_database()"
    )
    .select_one_as::<Size>()
    .await?;
    Ok(size.map_or(0, |size| {
        u64::try_from(size.block_size.saturating_mul(size.used_blocks)).unwrap_or(0)
    }))
}

/// The time before which the oldest tenth of the data lies.
async fn cutoff() -> duck::Result<Option<Timestamp>> {
    let range = duck::query!(
        "SELECT min(started_at) AS oldest, max(started_at) AS newest
         FROM (SELECT started_at FROM traces UNION ALL SELECT started_at FROM spans
               UNION ALL SELECT sent_at FROM mails)"
    )
    .select_one_as::<Range>()
    .await?;
    let Some(Range {
        oldest: Some(oldest),
        newest: Some(newest),
    }) = range
    else {
        return Ok(None);
    };

    let tenth = newest.duration_since(oldest) / 10;
    Ok(Some(oldest + tenth.max(SignedDuration::from_secs(1))))
}

/// Deletes everything older than `cutoff`, the files of caught mail too, then checkpoints so the file reuses the space.
pub async fn delete_before(cutoff: Timestamp) -> duck::Result<()> {
    duck::query!("DELETE FROM traces WHERE started_at < {cutoff}")
        .execute()
        .await?;
    duck::query!("DELETE FROM spans WHERE started_at < {cutoff}")
        .execute()
        .await?;
    duck::query!("DELETE FROM checks WHERE checked_at < {cutoff}")
        .execute()
        .await?;
    crate::mail::delete_before(cutoff).await?;
    duck::query!("CHECKPOINT").statement().await
}
