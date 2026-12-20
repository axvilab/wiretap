//! Keeps the data under `WIRETAP_MAX_SIZE`: when the DuckDB data and the files of caught mail
//! grow past it, the oldest tenth of the time they cover goes, a tick at a time, until they fit.
//!
//! The size counted is the space the data takes inside the file. Deleted rows leave space the file
//! reuses, so the file stays about the size of the cap; the weekly compaction gives back the rest.

use laravel::time::{SignedDuration, Timestamp};
use laravel_duckdb as duck;

use crate::config::Wiretap;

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
