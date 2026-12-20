//! When a result changes what the channels hear: up and down only after enough checks in a row
//! agree, and an expiry warning once for each threshold crossed.

use laravel::time::{SignedDuration, Timestamp};

use crate::models::CheckState;

/// Days before a certificate expires at which a warning goes out.
pub const CERTIFICATE_WARNINGS: [i64; 4] = [14, 7, 3, 1];
/// Days before a domain expires at which a warning goes out; `0` is "has expired".
pub const DOMAIN_WARNINGS: [i64; 5] = [30, 14, 7, 1, 0];

/// What a result changed.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    None,
    /// The check failed `confirm` times in a row.
    Down,
    /// The check passed `confirm` times in a row after being down this long.
    Up {
        downtime: SignedDuration,
    },
}

/// Takes a result into the state. `confirm` checks in a row must agree before the state flips,
/// both ways, so a site that flaps between up and down doesn't send a message each time.
pub fn record(state: &mut CheckState, ok: bool, at: Timestamp, confirm: i64) -> Change {
    if ok != state.down {
        state.streak = 0;
        state.streak_since = None;
        return Change::None;
    }
    let since = *state.streak_since.get_or_insert(at);
    state.streak += 1;
    if state.streak < confirm.max(1) {
        return Change::None;
    }

    state.streak = 0;
    state.streak_since = None;
    if ok {
        let downtime = state
            .down_since
            .map_or(SignedDuration::ZERO, |down| since.duration_since(down));
        state.down = false;
        state.down_since = None;
        Change::Up { downtime }
    } else {
        state.down = true;
        state.down_since = Some(since);
        Change::Down
    }
}

/// What an expiry date calls for.
#[derive(Debug, PartialEq, Eq)]
pub enum Expiry {
    Quiet,
    /// It crossed a threshold not warned about yet.
    Warn {
        days_left: i64,
    },
    /// It was renewed after a warning.
    Renewed,
}

/// Takes the days left into the state. Each threshold warns once; a date beyond every threshold
/// starts over, so the next renewal warns again.
pub fn expiry(state: &mut CheckState, days_left: i64, thresholds: &[i64]) -> Expiry {
    let Some(band) = thresholds.iter().copied().filter(|days| days_left <= *days).min() else {
        return if state.warned_days.take().is_some() {
            Expiry::Renewed
        } else {
            Expiry::Quiet
        };
    };
    if state.warned_days.is_some_and(|warned| warned <= band) {
        return Expiry::Quiet;
    }
    state.warned_days = Some(band);
    Expiry::Warn { days_left }
}

/// Whole days from `now` to `until`, rounded down.
pub fn days_between(now: Timestamp, until: Timestamp) -> i64 {
    until.duration_since(now).as_secs().div_euclid(86_400)
}

/// A length of time as people say it: `45 s`, `12 min`, `1 h 5 min`, `2 d 3 h`.
pub fn human(duration: SignedDuration) -> String {
    let seconds = duration.as_secs().max(0);
    let (days, hours, minutes) = (seconds / 86_400, seconds % 86_400 / 3_600, seconds % 3_600 / 60);
    match (days, hours, minutes) {
        (0, 0, 0) => format!("{seconds} s"),
        (0, 0, _) => format!("{minutes} min"),
        (0, _, 0) => format!("{hours} h"),
        (0, _, _) => format!("{hours} h {minutes} min"),
        (_, 0, _) => format!("{days} d"),
        _ => format!("{days} d {hours} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::CheckKind;

    fn state() -> CheckState {
        CheckState {
            id: 1,
            site_id: 1,
            kind: CheckKind::Uptime,
            down: false,
            streak: 0,
            streak_since: None,
            down_since: None,
            warned_days: None,
            expires_at: None,
            beat_at: None,
            checked_at: None,
            detail: None,
            created_at: Timestamp::UNIX_EPOCH,
            updated_at: Timestamp::UNIX_EPOCH,
            __connection: Default::default(),
        }
    }

    fn at(minute: i64) -> Timestamp {
        Timestamp::UNIX_EPOCH + SignedDuration::from_mins(minute)
    }

    #[test]
    fn down_after_the_confirmed_failures_then_up_with_the_downtime() {
        let mut state = state();
        assert_eq!(record(&mut state, true, at(0), 2), Change::None);
        assert_eq!(record(&mut state, false, at(1), 2), Change::None);
        assert_eq!(record(&mut state, false, at(2), 2), Change::Down);
        assert_eq!(state.down_since, Some(at(1)));
        assert_eq!(record(&mut state, false, at(3), 2), Change::None);
        assert_eq!(record(&mut state, true, at(4), 2), Change::None);
        assert_eq!(
            record(&mut state, true, at(5), 2),
            Change::Up {
                downtime: SignedDuration::from_mins(3)
            }
        );
        assert!(!state.down);
        assert_eq!(state.down_since, None);
    }

    #[test]
    fn a_flapping_site_sends_nothing() {
        let mut state = state();
        for minute in 0..20 {
            assert_eq!(record(&mut state, minute % 2 == 0, at(minute), 2), Change::None);
        }
        assert!(!state.down);
    }

    #[test]
    fn one_confirmation_flips_at_once() {
        let mut state = state();
        assert_eq!(record(&mut state, false, at(0), 1), Change::Down);
        assert_eq!(
            record(&mut state, true, at(7), 0),
            Change::Up {
                downtime: SignedDuration::from_mins(7)
            }
        );
    }

    #[test]
    fn each_threshold_warns_once() {
        let mut state = state();
        assert_eq!(expiry(&mut state, 40, &CERTIFICATE_WARNINGS), Expiry::Quiet);
        assert_eq!(
            expiry(&mut state, 13, &CERTIFICATE_WARNINGS),
            Expiry::Warn { days_left: 13 }
        );
        assert_eq!(expiry(&mut state, 12, &CERTIFICATE_WARNINGS), Expiry::Quiet);
        assert_eq!(expiry(&mut state, 8, &CERTIFICATE_WARNINGS), Expiry::Quiet);
        assert_eq!(
            expiry(&mut state, 7, &CERTIFICATE_WARNINGS),
            Expiry::Warn { days_left: 7 }
        );
        // Several thresholds crossed at once warn once, for the nearest.
        assert_eq!(
            expiry(&mut state, 1, &CERTIFICATE_WARNINGS),
            Expiry::Warn { days_left: 1 }
        );
        assert_eq!(expiry(&mut state, 0, &CERTIFICATE_WARNINGS), Expiry::Quiet);
        assert_eq!(expiry(&mut state, 90, &CERTIFICATE_WARNINGS), Expiry::Renewed);
        assert_eq!(expiry(&mut state, 90, &CERTIFICATE_WARNINGS), Expiry::Quiet);
        assert_eq!(
            expiry(&mut state, 14, &CERTIFICATE_WARNINGS),
            Expiry::Warn { days_left: 14 }
        );
    }

    #[test]
    fn an_expired_domain_warns_on_its_own() {
        let mut state = state();
        assert_eq!(expiry(&mut state, 1, &DOMAIN_WARNINGS), Expiry::Warn { days_left: 1 });
        assert_eq!(expiry(&mut state, -2, &DOMAIN_WARNINGS), Expiry::Warn { days_left: -2 });
        assert_eq!(expiry(&mut state, -3, &DOMAIN_WARNINGS), Expiry::Quiet);
    }

    #[test]
    fn days_round_down() {
        assert_eq!(days_between(at(0), at(60 * 24 * 3 - 1)), 2);
        assert_eq!(days_between(at(0), at(60 * 24 * 3)), 3);
        assert_eq!(days_between(at(60), at(0)), -1);
    }

    #[test]
    fn durations_read_like_speech() {
        assert_eq!(human(SignedDuration::from_secs(45)), "45 s");
        assert_eq!(human(SignedDuration::from_mins(12)), "12 min");
        assert_eq!(human(SignedDuration::from_mins(65)), "1 h 5 min");
        assert_eq!(human(SignedDuration::from_hours(2)), "2 h");
        assert_eq!(human(SignedDuration::from_hours(51)), "2 d 3 h");
        assert_eq!(human(SignedDuration::from_hours(48)), "2 d");
    }
}
