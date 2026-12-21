//! Retrying a failed job of a PHP app: Wiretap asks the app, and the app runs Laravel's own
//! `queue:retry` for that one job.
//!
//! The contract is the PHP package's `ReplayController`: `POST {WIRETAP_APP_URL}/_wiretap/retry-job`
//! with the shared secret in `X-Wiretap-Secret` and `{"id": "<the job's uuid>"}`. The app takes
//! only the id; the job's payload comes from its own failed jobs, never from Wiretap. The app
//! answers only where retrying is on: in its local environment, or with
//! `WIRETAP_REPLAY_ENABLED=true`.

use laravel::http::client::{self, reqwest};
use laravel::time::ToSpan;
use serde_json::{Value, json};

use crate::config::Wiretap;
use crate::telemetry::{Language, Trace, TraceKind};

/// The app's route, under `WIRETAP_APP_URL`.
pub const PATH: &str = "/_wiretap/retry-job";

/// What came of asking the app to retry a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Retried {
    /// The job is back on the app's queue.
    Queued,
    /// The app has no failed job with this id: retried already, or forgotten.
    NotFound,
    /// `WIRETAP_APP_URL` or `WIRETAP_REPLAY_SECRET` isn't set.
    NotConfigured,
    /// The app answered, and said no: the reason, as it gave it.
    Refused(String),
    /// No answer came.
    Unreachable(String),
}

/// The id of a failed job the app can retry, when the trace is one: a job of a PHP app whose
/// last attempt failed, with the uuid the app's failed jobs keep it by.
pub fn retryable(trace: &Trace) -> Option<&str> {
    if trace.kind != TraceKind::Job || trace.language != Some(Language::Php) {
        return None;
    }
    if trace.attributes.get("job_status").and_then(Value::as_str) != Some("failed") {
        return None;
    }
    trace
        .attributes
        .get("job_uuid")
        .and_then(Value::as_str)
        .filter(|uuid| is_job_id(uuid))
}

/// A failed job of an app in another language: Laravel Rust and Laravel Go have no route to
/// retry one from outside.
pub fn failed_elsewhere(trace: &Trace) -> bool {
    trace.kind == TraceKind::Job
        && matches!(trace.language, Some(Language::Rust | Language::Go))
        && (trace.error.is_some() || trace.attributes.get("job_status").and_then(Value::as_str) == Some("failed"))
}

/// Asks the app to retry the failed job with this uuid.
pub async fn retry(uuid: &str) -> Retried {
    let config = laravel::config().section::<Wiretap>().clone();
    let Some((app_url, secret)) = config.retrying() else {
        return Retried::NotConfigured;
    };
    let url = format!("{}{PATH}", app_url.trim_end_matches('/'));
    let answer = client::post(url)
        .header("X-Wiretap-Secret", secret)
        .accept_json()
        .json(json!({ "id": uuid }))
        .timeout(30.seconds())
        // The secret goes to the app's address only, never on to where a redirect leads.
        .configure_transport(|transport| transport.redirect(reqwest::redirect::Policy::none()))
        .await;
    let response = match answer {
        Ok(response) => response,
        Err(error) => return Retried::Unreachable(error.to_string()),
    };

    let status = response.status().as_u16();
    let body: Value = response.json().unwrap_or(Value::Null);
    let said = |field: &str| body.get(field).and_then(Value::as_str).map(str::to_owned);
    match status {
        200 if body.get("success") == Some(&Value::Bool(true)) => {
            // `queue:retry` says so, and still succeeds, when no failed job has the id.
            if said("output").is_some_and(|output| output.contains("Unable to find failed job")) {
                Retried::NotFound
            } else {
                Retried::Queued
            }
        }
        404 => Retried::Refused(
            "the app has no retry route: retrying is off there, or WIRETAP_APP_URL is not the app".into(),
        ),
        300..400 => Retried::Refused(format!(
            "the app answered {status} with a redirect: WIRETAP_APP_URL should be the address the app answers on"
        )),
        _ => Retried::Refused(
            said("error")
                .or_else(|| said("output"))
                .unwrap_or_else(|| format!("the app answered {status}")),
        ),
    }
}

/// A failed job's id as Laravel keeps it: a uuid, or a number with the older failed jobs table.
fn is_job_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    let lengths = [8, 4, 4, 4, 12];
    let uuid = parts.len() == lengths.len()
        && parts
            .iter()
            .zip(lengths)
            .all(|(part, length)| part.len() == length && part.chars().all(|c| c.is_ascii_hexdigit()));
    let number = !id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit());
    uuid || number
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_uuid_or_a_number_is_an_id() {
        assert!(is_job_id("9b2f1c3e-4a5b-4c6d-8e7f-0123456789ab"));
        assert!(is_job_id("42"));
        assert!(!is_job_id("all"));
        assert!(!is_job_id("--queue=x"));
        assert!(!is_job_id(""));
        assert!(!is_job_id("9b2f1c3e-4a5b-4c6d-8e7f-0123456789az"));
    }
}
