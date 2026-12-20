use laravel::prelude::*;
use serde::Serialize;

use crate::ingest::{Snapshot, buffer};
use crate::storage::used_bytes;

#[derive(Serialize)]
pub struct Status {
    pub ingest: Snapshot,
    /// Bytes the data takes inside the DuckDB file.
    pub storage_bytes: u64,
    /// Bytes the files of caught mail take.
    pub mail_bytes: u64,
}

/// What happened to the payloads so far, and how much the data takes.
pub async fn show() -> laravel::Result<Json<Status>> {
    Ok(Json(Status {
        ingest: buffer().await?.snapshot(),
        storage_bytes: used_bytes().await?,
        mail_bytes: crate::mail::stored_bytes().await,
    }))
}
