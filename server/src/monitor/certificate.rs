//! The certificate check: a TLS handshake with the site, the verdict of the same verifier HTTP
//! clients use, and the dates of the certificate, which are read even when it is invalid.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::time::Timestamp;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, IpAddr, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use url::{Host, Url};

use super::Outcome;

/// What the site showed in the handshake.
#[derive(Debug)]
struct Seen {
    leaf: CertificateDer<'static>,
    verdict: Result<(), rustls::Error>,
}

/// Verifies as the platform's verifier does, remembers the verdict and the certificate, and lets
/// the handshake go on either way, so the dates of an invalid certificate can be read too.
#[derive(Debug)]
struct Capture {
    verifier: Arc<dyn ServerCertVerifier>,
    seen: Mutex<Option<Seen>>,
}

impl ServerCertVerifier for Capture {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let verdict = self
            .verifier
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
            .map(|_| ());
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(Seen {
            leaf: end_entity.clone().into_owned(),
            verdict,
        });
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verifier.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verifier.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.verifier.supported_verify_schemes()
    }
}

pub async fn check(url: &str, timeout: Duration) -> Outcome {
    let started = Instant::now();
    match tokio::time::timeout(timeout, handshake(url)).await {
        Ok(Ok(seen)) => judge(&seen, started),
        Ok(Err(reason)) => Outcome::failed(reason),
        Err(_) => Outcome::failed(format!("no handshake within {} s", timeout.as_secs())),
    }
}

async fn handshake(url: &str) -> Result<Seen, String> {
    let url = Url::parse(url).map_err(|error| format!("invalid URL: {error}"))?;
    let port = url.port_or_known_default().unwrap_or(443);
    let (address, name) = match url.host() {
        Some(Host::Domain(domain)) => (
            domain.to_owned(),
            ServerName::try_from(domain.to_owned()).map_err(|error| error.to_string())?,
        ),
        Some(Host::Ipv4(ip)) => (
            ip.to_string(),
            ServerName::IpAddress(IpAddr::from(std::net::IpAddr::V4(ip))),
        ),
        Some(Host::Ipv6(ip)) => (
            ip.to_string(),
            ServerName::IpAddress(IpAddr::from(std::net::IpAddr::V6(ip))),
        ),
        None => return Err("the URL has no host".to_owned()),
    };

    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = rustls_platform_verifier::Verifier::new(provider.clone()).map_err(|error| error.to_string())?;
    let capture = Arc::new(Capture {
        verifier: Arc::new(verifier),
        seen: Mutex::new(None),
    });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| error.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(capture.clone())
        .with_no_client_auth();

    let tcp = TcpStream::connect((address.as_str(), port))
        .await
        .map_err(|error| error.to_string())?;
    let handshake = TlsConnector::from(Arc::new(config)).connect(name, tcp).await;
    let seen = capture.seen.lock().unwrap_or_else(PoisonError::into_inner).take();
    match (seen, handshake) {
        (Some(seen), _) => Ok(seen),
        (None, Err(error)) => Err(error.to_string()),
        (None, Ok(_)) => Err("the site showed no certificate".to_owned()),
    }
}

/// The verdict and the dates of what the site showed.
fn judge(seen: &Seen, started: Instant) -> Outcome {
    let Ok((_, certificate)) = x509_parser::parse_x509_certificate(&seen.leaf) else {
        return Outcome::failed("the certificate can't be read".to_owned());
    };
    let expires_at = Timestamp::from_second(certificate.validity().not_after.timestamp()).ok();
    let until = expires_at.map_or_else(String::new, |at| at.strftime("%Y-%m-%d").to_string());
    let issuer = certificate
        .issuer()
        .iter_organization()
        .chain(certificate.issuer().iter_common_name())
        .find_map(|name| name.as_str().ok())
        .unwrap_or("an unknown issuer")
        .to_owned();

    let mut outcome = match &seen.verdict {
        Ok(()) => Outcome::timed(true, started, format!("valid until {until}, issued by {issuer}")),
        Err(error) => Outcome::timed(false, started, format!("{error}; expires {until}")),
    };
    outcome.expires_at = expires_at;
    outcome
}
