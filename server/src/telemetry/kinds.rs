//! The fixed sets of values Wiretap stores: kinds of traces and spans, languages, checks.
//!
//! DuckDB and SQLite keep them as text, in lower case; Rust code only ever sees the enums.

use laravel_duckdb::{Decode, Encode, Error, Param, Result, Row};
use serde::{Deserialize, Serialize};

/// An enum stored as lower-case text: `Display`, `FromStr`, serde and DuckDB in both directions.
macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, laravel::Enum)]
        pub enum $name {
            $(#[serde(rename = $text)] $variant),+
        }

        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = String;

            fn from_str(text: &str) -> std::result::Result<Self, String> {
                match text {
                    $($text => Ok(Self::$variant),)+
                    other => Err(format!("unknown {} `{other}`", stringify!($name))),
                }
            }
        }

        impl Encode for $name {
            fn encode(&self) -> Param {
                self.as_str().encode()
            }
        }

        impl Decode for $name {
            fn decode(row: &Row, index: usize) -> Result<Self> {
                let text = String::decode(row, index)?;
                text.parse().map_err(|message| Error::Decode {
                    column: row.column_names().get(index).map_or_else(String::new, |name| (*name).to_owned()),
                    message,
                })
            }
        }
    };
}

text_enum!(
    /// What one row of `traces` is.
    TraceKind {
        Request => "request",
        Job => "job",
        Command => "command",
        Schedule => "schedule",
    }
);

text_enum!(
    /// What one row of `spans` is.
    SpanKind {
        Query => "query",
        Cache => "cache",
        Http => "http",
        Mail => "mail",
        Log => "log",
        Job => "job",
        View => "view",
        Exception => "exception",
        Dump => "dump",
        Notification => "notification",
        Auth => "auth",
        Gate => "gate",
        Transaction => "transaction",
        Model => "model",
        Broadcast => "broadcast",
        Validation => "validation",
    }
);

text_enum!(
    /// Whether a span finished well.
    SpanStatus {
        Ok => "ok",
        Error => "error",
    }
);

text_enum!(
    /// The language of the app that sent a trace.
    Language {
        Php => "php",
        Rust => "rust",
        Go => "go",
    }
);

text_enum!(
    /// What one row of `checks` looked at.
    CheckKind {
        Uptime => "uptime",
        Certificate => "certificate",
        Domain => "domain",
        Heartbeat => "heartbeat",
    }
);

text_enum!(
    /// What went wrong in a request, the worst first: shown in the lists, worked out from the
    /// trace's columns as it is read.
    Problem {
        Error => "error",
        NPlusOne => "n+1",
        SlowQueries => "slow_queries",
        DuplicateQueries => "duplicate_queries",
    }
);

text_enum!(
    /// What is wrong with a query, over all its runs: shown in the list of queries.
    QueryFlag {
        NPlusOne => "n+1",
        Slow => "slow",
    }
);

text_enum!(
    /// How a site's check ended, as the list of checks shows it.
    CheckResult {
        Passed => "passed",
        Failed => "failed",
    }
);

text_enum!(
    /// How a job's attempt ended, whatever words the app's language used for it.
    JobOutcome {
        Done => "done",
        Failed => "failed",
        Released => "released",
    }
);

text_enum!(
    /// How much a log line matters, as PSR-3 names it; other names are read as the nearest.
    LogLevel {
        Debug => "debug",
        Info => "info",
        Notice => "notice",
        Warning => "warning",
        Error => "error",
        Critical => "critical",
        Alert => "alert",
        Emergency => "emergency",
    }
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_read_back_from_their_text() {
        for kind in [
            TraceKind::Request,
            TraceKind::Job,
            TraceKind::Command,
            TraceKind::Schedule,
        ] {
            assert_eq!(kind.as_str().parse::<TraceKind>(), Ok(kind));
        }
        assert_eq!("query".parse::<SpanKind>(), Ok(SpanKind::Query));
        assert!("Query".parse::<SpanKind>().is_err());
    }

    #[test]
    fn serde_uses_the_same_text() {
        assert_eq!(serde_json::to_string(&SpanKind::Exception).unwrap(), "\"exception\"");
        assert_eq!(serde_json::from_str::<Language>("\"go\"").unwrap(), Language::Go);
    }
}
