//! How data comes in: the ingest ports answer at once and put each payload in a buffer; a tick in
//! the server turns the buffered payloads into rows and appends them to DuckDB.
//!
//! The buffer holds payloads in memory up to a limit, then on disk in the spool directory, and the
//! tick drains both. A payload that can't be read, or that DuckDB refuses on its own, goes to
//! `rejected/` in the spool with the reason beside it, so it never blocks the ones after it.
//! Payloads are lost only when the disk is full, and then counted as dropped.
//!
//! Payloads also come from a Redis list, when one is configured: see [`redis`].

mod buffer;
mod drain;
mod listen;
pub mod otlp;
pub mod redis;
pub mod v1;
pub mod v2;

pub use buffer::{Buffer, Snapshot, Spool, buffer};
pub use drain::{drain, write};
pub use listen::{listen, same_secret, stop, stopping};

use serde::Deserialize;

use crate::telemetry::Batch;

/// The format a payload came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// `POST /ingest`: Wiretap's JSON, v1 or v2.
    Wiretap,
    /// `POST /v1/traces` with `application/x-protobuf`.
    OtlpProtobuf,
    /// `POST /v1/traces` with `application/json`.
    OtlpJson,
}

impl Format {
    /// The end of a spool file's name.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Wiretap => "wiretap.json",
            Self::OtlpProtobuf => "otlp.pb",
            Self::OtlpJson => "otlp.json",
        }
    }

    pub fn from_file_name(name: &str) -> Option<Self> {
        [Self::Wiretap, Self::OtlpProtobuf, Self::OtlpJson]
            .into_iter()
            .find(|format| name.ends_with(&format!(".{}", format.extension())))
    }
}

/// A payload as it arrived, unzipped.
#[derive(Clone, Debug)]
pub struct Item {
    pub format: Format,
    pub body: Vec<u8>,
}

/// Why a payload can't be stored; it goes to `rejected/` with this reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(pub String);

#[derive(Deserialize)]
struct Version {
    #[serde(default)]
    v: Option<u32>,
}

/// The rows of a payload.
pub fn decode(item: &Item) -> Result<Batch, Refusal> {
    let mut batch = match item.format {
        Format::Wiretap => {
            let version: Version =
                serde_json::from_slice(&item.body).map_err(|error| Refusal(format!("invalid JSON: {error}")))?;
            match version.v {
                None | Some(1) => v1::decode(&item.body)?,
                Some(2) => v2::decode(&item.body)?,
                Some(other) => return Err(Refusal(format!("unknown format version {other}"))),
            }
        }
        Format::OtlpProtobuf => otlp::decode_protobuf(&item.body)?,
        Format::OtlpJson => otlp::decode_json(&item.body)?,
    };
    crate::telemetry::analyze::flag_queries(&mut batch.traces, &mut batch.spans);
    Ok(batch)
}
