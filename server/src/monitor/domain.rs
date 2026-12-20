//! The domain check: when the registration of the site's domain expires, from RDAP, the JSON
//! successor of WHOIS. IANA's bootstrap file names the RDAP server of each top-level domain.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::http::client;
use laravel::time::{Timestamp, ToSpan};
use serde::Deserialize;

use super::Outcome;
use super::uptime::USER_AGENT;

/// IANA's list of RDAP servers by top-level domain.
pub const BOOTSTRAP_URL: &str = "https://data.iana.org/rdap/dns.json";
/// How long the list is kept before it is fetched again.
const BOOTSTRAP_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// Top-level domains and the RDAP servers of each, as of when they were fetched.
type Servers = Vec<(Vec<String>, Vec<String>)>;

static BOOTSTRAP: Mutex<Option<(Instant, Servers)>> = Mutex::new(None);

#[derive(Deserialize)]
struct Bootstrap {
    services: Servers,
}

#[derive(Deserialize)]
struct Registration {
    #[serde(default)]
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "eventAction")]
    action: String,
    #[serde(rename = "eventDate")]
    date: String,
}

/// The domain someone registered for this URL's host: `example.co.uk` for
/// `https://shop.example.co.uk/`, by the Public Suffix List.
pub fn registrable(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.domain()?.trim_end_matches('.').to_ascii_lowercase();
    psl::domain_str(&host).map(str::to_owned)
}

pub async fn check(url: &str, now: Timestamp) -> Outcome {
    let Some(domain) = registrable(url) else {
        return Outcome::failed("the URL has no registered domain".to_owned());
    };
    match expiration(&domain).await {
        Ok(expires_at) => {
            let date = expires_at.strftime("%Y-%m-%d");
            let mut outcome = if expires_at > now {
                Outcome::new(true, format!("{domain} expires {date}"))
            } else {
                Outcome::new(false, format!("{domain} expired {date}"))
            };
            outcome.expires_at = Some(expires_at);
            outcome
        }
        Err(reason) => Outcome::failed(format!("{domain}: {reason}")),
    }
}

async fn expiration(domain: &str) -> Result<Timestamp, String> {
    let tld = domain.rsplit('.').next().unwrap_or(domain);
    let servers = servers().await?;
    let Some(base) = servers
        .iter()
        .find(|(tlds, _)| tlds.iter().any(|known| known.eq_ignore_ascii_case(tld)))
        .and_then(|(_, urls)| urls.iter().find(|url| url.starts_with("https://")))
    else {
        return Err(format!("no RDAP server for .{tld}"));
    };

    let url = format!("{}/domain/{domain}", base.trim_end_matches('/'));
    let registration: Registration = client::get(url)
        .accept("application/rdap+json")
        .user_agent(USER_AGENT)
        .timeout(20.seconds())
        .ensure_successful()
        .await
        .map_err(|error| error.to_string())?
        .json()
        .map_err(|_| "the RDAP answer can't be read".to_owned())?;
    registration
        .events
        .iter()
        .find(|event| event.action == "expiration")
        .and_then(|event| event.date.parse::<Timestamp>().ok())
        .ok_or_else(|| "the RDAP answer has no expiration date".to_owned())
}

async fn servers() -> Result<Servers, String> {
    if let Some((fetched, servers)) = &*BOOTSTRAP.lock().unwrap_or_else(PoisonError::into_inner)
        && fetched.elapsed() < BOOTSTRAP_TTL
    {
        return Ok(servers.clone());
    }
    let bootstrap: Bootstrap = client::get(BOOTSTRAP_URL)
        .user_agent(USER_AGENT)
        .timeout(20.seconds())
        .ensure_successful()
        .await
        .map_err(|error| error.to_string())?
        .json()
        .map_err(|_| "the RDAP bootstrap file can't be read".to_owned())?;
    *BOOTSTRAP.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), bootstrap.services.clone()));
    Ok(bootstrap.services)
}

#[cfg(test)]
mod tests {
    use super::registrable;

    #[test]
    fn the_registered_domain_follows_the_public_suffix_list() {
        assert_eq!(
            registrable("https://shop.example.co.uk/x").as_deref(),
            Some("example.co.uk")
        );
        assert_eq!(registrable("https://www.example.com").as_deref(), Some("example.com"));
        assert_eq!(registrable("https://api.x.com.ua").as_deref(), Some("x.com.ua"));
        assert_eq!(registrable("https://example.dev.").as_deref(), Some("example.dev"));
        assert_eq!(registrable("http://127.0.0.1:8000"), None);
        assert_eq!(registrable("http://localhost"), None);
    }
}
