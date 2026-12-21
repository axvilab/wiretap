//! What Wiretap stores: the rows of its DuckDB tables, their typed values, and what it works out
//! about them as they arrive.

pub mod analyze;
mod kinds;
mod rows;
pub mod sample;
pub mod tree;

pub use kinds::{
    CheckKind, CheckResult, JobOutcome, Language, LogLevel, Problem, QueryFlag, SpanKind, SpanStatus, TraceKind,
};
pub use rows::{Batch, Check, Mail, Span, Trace};

use laravel::time::Timestamp;

/// A time from Unix seconds with a fraction, as PHP's `microtime(true)` gives.
pub fn timestamp_from_seconds(seconds: f64) -> Timestamp {
    #[expect(clippy::cast_possible_truncation, reason = "microseconds of a real date fit in i64")]
    let micros = (seconds * 1_000_000.0).round() as i64;
    Timestamp::from_microsecond(micros).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// A time from Unix nanoseconds, as OpenTelemetry sends it.
pub fn timestamp_from_nanos(nanos: u64) -> Timestamp {
    Timestamp::from_nanosecond(i128::from(nanos)).unwrap_or(Timestamp::UNIX_EPOCH)
}
