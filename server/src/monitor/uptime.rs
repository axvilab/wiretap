//! The uptime check: a `GET` of the site's URL, its status, and text the page must contain.

use std::time::Instant;

use futures_util::StreamExt;
use laravel::http::client::{self, Error, reqwest};
use laravel::time::ToSpan;

use super::Outcome;
use crate::models::Site;

/// The most of a page read when looking for the keyword.
const MAX_BODY: usize = 1024 * 1024;
/// Redirects followed, each to any `http` or `https` address.
const MAX_REDIRECTS: usize = 5;
pub const USER_AGENT: &str = "Wiretap-Monitor";

pub async fn check(site: &Site, url: &str) -> Outcome {
    let started = Instant::now();
    let request = client::get(url)
        .timeout(site.timeout_seconds.seconds())
        .user_agent(USER_AGENT)
        .configure_transport(|transport| transport.redirect(reqwest::redirect::Policy::limited(MAX_REDIRECTS)));
    let response = match request.stream().await {
        Ok(response) => response,
        Err(error) => return Outcome::failed(failure(&error, site.timeout_seconds)),
    };

    let status = response.status();
    let expected = match site.expected_status {
        Some(expected) => i64::from(status.as_u16()) == expected,
        None => status.is_success() || status.is_redirection(),
    };
    if !expected {
        return Outcome::timed(false, started, status.to_string());
    }
    let Some(keyword) = site.keyword.as_deref().filter(|keyword| !keyword.is_empty()) else {
        return Outcome::timed(true, started, status.to_string());
    };

    let mut body = Vec::new();
    let mut chunks = response.chunks();
    while body.len() < MAX_BODY {
        match chunks.next().await {
            Some(Ok(chunk)) => body.extend_from_slice(&chunk),
            Some(Err(error)) => return Outcome::failed(failure(&error, site.timeout_seconds)),
            None => break,
        }
    }
    if String::from_utf8_lossy(&body).contains(keyword) {
        Outcome::timed(true, started, status.to_string())
    } else {
        Outcome::timed(false, started, format!("{status}, the keyword is missing"))
    }
}

/// Why no answer came, without the URL, which may hold a secret in its query.
fn failure(error: &Error, timeout_seconds: i64) -> String {
    match error {
        Error::Connection(connection) if connection.is_timeout() => {
            format!("no answer within {timeout_seconds} s")
        }
        Error::Connection(connection) => {
            let mut cause: &dyn std::error::Error = connection;
            while let Some(source) = cause.source() {
                cause = source;
            }
            if std::ptr::addr_eq(cause, connection) {
                "the connection failed".to_owned()
            } else {
                cause.to_string()
            }
        }
        Error::Status(response) => response.status().to_string(),
        _ => "the request could not be sent".to_owned(),
    }
}
