//! The stretch of time the home page, Performance and Queries look back over: the last hour, day
//! or week, chosen in the address as `?period=24h`.

use laravel::http::Request;
use laravel::time::{SignedDuration, Timestamp};
use navis::block::{Block, InputForm};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
pub enum Period {
    #[serde(rename = "1h")]
    Hour,
    #[default]
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
}

/// The page's filter: which period it shows.
#[laravel::query]
#[derive(Serialize, navis::Fields)]
pub struct PeriodQuery {
    #[default = Period::Day]
    pub period: Period,
}

impl Period {
    pub const fn length(self) -> SignedDuration {
        match self {
            Self::Hour => SignedDuration::from_hours(1),
            Self::Day => SignedDuration::from_hours(24),
            Self::Week => SignedDuration::from_hours(24 * 7),
        }
    }

    /// The seconds one bar or point of a chart over the period stands for.
    pub const fn step_seconds(self) -> i64 {
        match self {
            Self::Hour => 5 * 60,
            Self::Day => 60 * 60,
            Self::Week => 6 * 60 * 60,
        }
    }

    /// The period in words that begin a sentence: "The last 24 hours".
    pub fn sentence(self) -> String {
        let words = self.words();
        words[..1].to_uppercase() + &words[1..]
    }

    /// The period as the address writes it: `24h`.
    pub const fn as_param(self) -> &'static str {
        match self {
            Self::Hour => "1h",
            Self::Day => "24h",
            Self::Week => "7d",
        }
    }

    /// Where the period starts.
    pub fn since(self) -> Timestamp {
        laravel::now().timestamp() - self.length()
    }

    /// Where the period before this one starts, to compare with.
    pub fn before(self) -> Timestamp {
        self.since() - self.length()
    }

    /// The period in words, for a page's description: "the last 24 hours".
    pub const fn words(self) -> &'static str {
        match self {
            Self::Hour => "the last hour",
            Self::Day => "the last 24 hours",
            Self::Week => "the last 7 days",
        }
    }

    /// The period a table's request asks for, as the page's filter wrote it in the address.
    pub fn asked(request: &Request) -> Self {
        let query = request.uri().query().unwrap_or_default();
        url::form_urlencoded::parse(query.as_bytes())
            .find(|(name, _)| name == "period")
            .and_then(|(_, value)| serde_json::from_value(serde_json::Value::String(value.into_owned())).ok())
            .unwrap_or_default()
    }
}

/// The period's buttons: 1h, 24h, 7d.
pub fn form(chosen: &PeriodQuery) -> Block {
    InputForm::new()
        .filters(chosen)
        .field(PeriodQuery::period)
        .buttons()
        .into()
}

/// The starts of the chart's steps over `period`, the oldest first, each a whole step of Unix time.
pub fn steps(period: Period) -> Vec<i64> {
    let step = period.step_seconds();
    let now = laravel::now().timestamp().as_second();
    let last = now - now.rem_euclid(step);
    let count = period.length().as_secs() / step;
    (0..count).rev().map(|back| last - back * step).collect()
}

/// A step's start as the chart's label: the time of day, and the date too over a week. The panel
/// shows times in UTC.
pub fn step_label(period: Period, start: i64) -> String {
    let Ok(moment) = Timestamp::from_second(start) else {
        return String::new();
    };
    let format = match period {
        Period::Week => "%b %-d %H:%M",
        Period::Hour | Period::Day => "%H:%M",
    };
    moment.strftime(format).to_string()
}

/// How long ago `moment` was, in a few words: "2 min ago".
pub fn ago(moment: Timestamp) -> String {
    let seconds = laravel::now().timestamp().duration_since(moment).as_secs().max(0);
    match seconds {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86_400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}
