//! Fetch updates in-process, using the system trust store and proxy environment.

use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

pub fn get(url: &str, user_agent: &str, limit: u64) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("Only HTTPS is allowed.".into());
    }
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true) // Applies to redirects to GitHub's asset hosts too.
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let response = agent.get(url)
        .header("User-Agent", user_agent)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(describe)?;
    if response.status() != 200 {
        return Err(format!("GitHub answered with an error ({}).", response.status()));
    }
    read_body(response.into_body(), limit)
}

fn read_body(body: ureq::Body, limit: u64) -> Result<Vec<u8>, String> {
    body.into_with_config().limit(limit).read_to_vec().map_err(describe)
}

fn describe(error: ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(403 | 429) => "GitHub is busy right now. TabWheel will try again later.".into(),
        ureq::Error::StatusCode(404) => "No release was found on GitHub.".into(),
        ureq::Error::BodyExceedsLimit(_) => "The download was unexpectedly large.".into(),
        _ => "Couldn't reach GitHub. Check your internet connection.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_and_no_bytes_over_the_declared_size() {
        assert!(get("http://example.invalid/", "test", 3).is_err());
        let body = || ureq::Body::builder().data(b"abc".to_vec());
        assert_eq!(read_body(body(), 3).unwrap(), b"abc");
        assert!(read_body(body(), 2).is_err());
    }
}
