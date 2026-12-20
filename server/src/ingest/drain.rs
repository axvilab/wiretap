//! The tick that turns buffered payloads into rows and appends them to DuckDB.

use std::path::PathBuf;

use laravel_duckdb as duck;

use super::{Buffer, Item, Refusal, buffer, decode};
use crate::config::Wiretap;
use crate::telemetry::sample::keeps;
use crate::telemetry::{Batch, Mail};

/// Bytes of payloads taken from memory in one round.
const ROUND_BYTES: usize = 8 * 1024 * 1024;

/// Spool files taken in one round.
const ROUND_FILES: usize = 200;

/// Rounds in one tick, so one tick never runs for long.
const ROUNDS: usize = 20;

/// A payload on its way: where it waited, and its rows.
struct Pending {
    item: Item,
    /// Its spool file, or `None` when it came from memory.
    file: Option<PathBuf>,
    batch: Batch,
}

/// Writes what waits in memory, then what waits in the spool, to DuckDB.
///
/// A payload that can't be read goes to `rejected/` at once. When DuckDB refuses a round, each
/// payload of it is written alone, and the ones DuckDB refuses on their own go to `rejected/`, so
/// a bad payload never holds up the rest. When DuckDB can't be reached at all, the payloads wait
/// in the spool for the next tick.
pub async fn drain() -> laravel::Result<()> {
    let buffer = buffer().await?;
    let sample = laravel::config().section::<Wiretap>().sample;

    for _ in 0..ROUNDS {
        let waiting = take(&buffer).await?;
        if waiting.is_empty() {
            return Ok(());
        }

        let mut pending = Vec::with_capacity(waiting.len());
        for (item, file) in waiting {
            match decode(&item) {
                Ok(mut batch) => {
                    batch.retain_traces(|trace_id| keeps(trace_id, sample));
                    pending.push(Pending { item, file, batch });
                }
                Err(refusal) => reject(&buffer, &item, file.as_ref(), &refusal).await,
            }
        }

        let batches: Vec<&Batch> = pending.iter().map(|pending| &pending.batch).collect();
        match write(&batches).await {
            Ok(()) => done(&buffer, pending).await,
            Err(error) if refused(&error) => {
                tracing::warn!(%error, "DuckDB refused a round of payloads; writing them one by one");
                one_by_one(&buffer, pending).await?;
            }
            Err(error) => {
                park(&buffer, pending).await;
                return Err(error.into());
            }
        }
    }
    Ok(())
}

/// The next payloads: from memory, or when it's empty, from the spool.
async fn take(buffer: &Buffer) -> laravel::Result<Vec<(Item, Option<PathBuf>)>> {
    let from_memory = buffer.take_memory(ROUND_BYTES);
    if !from_memory.is_empty() {
        return Ok(from_memory.into_iter().map(|item| (item, None)).collect());
    }

    let mut waiting = Vec::new();
    for file in buffer.spool.oldest(ROUND_FILES).await? {
        match buffer.spool.read(&file).await {
            Ok(item) => waiting.push((item, Some(file))),
            Err(error) => tracing::warn!(%error, file = %file.display(), "a spool file can't be read"),
        }
    }
    Ok(waiting)
}

/// Appends the rows of the batches and waits until DuckDB has them.
pub async fn write(batches: &[&Batch]) -> duck::Result<()> {
    if batches.iter().any(|batch| !batch.traces.is_empty()) {
        duck::append("traces", batches.iter().flat_map(|batch| &batch.traces)).await?;
    }
    if batches.iter().any(|batch| !batch.spans.is_empty()) {
        duck::append("spans", batches.iter().flat_map(|batch| &batch.spans)).await?;
    }
    let mails: Vec<&Mail> = batches.iter().flat_map(|batch| &batch.mails).collect();
    if !mails.is_empty() {
        // A mail that went through the SMTP port is kept from there, in full.
        let reported = mails.iter().filter_map(|mail| mail.message_id.clone()).collect();
        let caught = crate::mail::caught_ids(reported).await?;
        let mails: Vec<&Mail> = mails
            .into_iter()
            .filter(|mail| mail.message_id.as_ref().is_none_or(|id| !caught.contains(id)))
            .collect();
        if !mails.is_empty() {
            duck::append("mails", mails).await?;
        }
    }
    duck::flush().await
}

/// Whether DuckDB refused the rows themselves, rather than being out of reach.
fn refused(error: &duck::Error) -> bool {
    matches!(error, duck::Error::Query(_) | duck::Error::Decode { .. })
}

/// Writes each payload alone. Rows of a round that DuckDB took before it refused another table
/// may then be written twice; that happens only for payloads DuckDB can't take.
async fn one_by_one(buffer: &Buffer, pending: Vec<Pending>) -> laravel::Result<()> {
    let mut rest = pending.into_iter();
    while let Some(one) = rest.next() {
        match write(&[&one.batch]).await {
            Ok(()) => done(buffer, vec![one]).await,
            Err(error) if refused(&error) => {
                reject(
                    buffer,
                    &one.item,
                    one.file.as_ref(),
                    &Refusal(format!("DuckDB refused it: {error}")),
                )
                .await;
            }
            Err(error) => {
                park(buffer, std::iter::once(one).chain(rest).collect()).await;
                return Err(error.into());
            }
        }
    }
    Ok(())
}

async fn done(buffer: &Buffer, pending: Vec<Pending>) {
    buffer.written(pending.len());
    for file in pending.iter().filter_map(|pending| pending.file.as_ref()) {
        if let Err(error) = buffer.spool.remove(file).await {
            tracing::warn!(%error, file = %file.display(), "a written spool file can't be removed");
        }
    }
}

/// Keeps payloads for a later tick: those from memory go to the spool, the spool's stay there.
async fn park(buffer: &Buffer, pending: Vec<Pending>) {
    for pending in pending.into_iter().filter(|pending| pending.file.is_none()) {
        if let Err(error) = buffer.spool.write(&pending.item).await {
            tracing::error!(%error, "a payload can't be kept in the spool");
            buffer.dropped();
        }
    }
}

async fn reject(buffer: &Buffer, item: &Item, file: Option<&PathBuf>, refusal: &Refusal) {
    buffer.rejected();
    tracing::warn!(reason = %refusal.0, "Wiretap rejected a payload");
    if let Err(error) = buffer.spool.reject(item, file.map(PathBuf::as_path), &refusal.0).await {
        tracing::error!(%error, "a rejected payload can't be kept");
        buffer.dropped();
    }
}
