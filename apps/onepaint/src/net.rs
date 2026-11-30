//! HTTPS for the licence server and the update feed. Blocking calls (ureq,
//! rustls), so run them on a worker thread, never on the UI thread.

use std::io::Read;
use std::time::Duration;

use onepaint_licence::{Call, LICENCE_API_URL, Transport};

/// Licence calls give up after this (happypaint: 15 s).
const LICENCE_TIMEOUT: Duration = Duration::from_secs(15);
/// The feed is small; a slow answer means "try later".
const FEED_TIMEOUT: Duration = Duration::from_secs(20);
/// Between chunks of a download; the whole download has no limit.
const DOWNLOAD_STALL: Duration = Duration::from_secs(60);

fn agent(timeout: Option<Duration>, per_read: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        // Judge 4xx/5xx replies ourselves: the licence server explains them.
        .http_status_as_error(false)
        .timeout_global(timeout)
        .timeout_recv_body(per_read)
        .user_agent(concat!("onepaint/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// The licence server over HTTPS. The URL is fixed: a call names only the
/// endpoint (activate, check, deactivate).
pub struct HttpLicence;

impl Transport for HttpLicence {
    fn post(&self, call: Call, body: &serde_json::Value) -> Result<(u16, String), String> {
        let mut res = agent(Some(LICENCE_TIMEOUT), None)
            .post(format!("{LICENCE_API_URL}/{}", call.path()))
            .send_json(body)
            .map_err(|e| e.to_string())?;
        let status = res.status().as_u16();
        let text = res.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| e.to_string())?;
        Ok((status, text))
    }
}

/// GET a small text resource (the update feed). Non-2xx is an error.
pub fn get_text(url: &str) -> Result<String, String> {
    let mut res = agent(Some(FEED_TIMEOUT), None).get(url).call().map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("{} answered {}", host(url), res.status().as_u16()));
    }
    res.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| e.to_string())
}

/// GET a file into memory, reporting `(downloaded, total)` as it arrives.
/// Refuses anything over `limit` bytes.
pub fn download(url: &str, limit: u64, mut progress: impl FnMut(u64, Option<u64>)) -> Result<Vec<u8>, String> {
    let mut res = agent(None, Some(DOWNLOAD_STALL)).get(url).call().map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("{} answered {}", host(url), res.status().as_u16()));
    }
    let total = res.body().content_length();
    if total.is_some_and(|t| t > limit) {
        return Err("the download is larger than expected".into());
    }
    let mut reader = res.body_mut().with_config().limit(limit).reader();
    let mut out = Vec::with_capacity(total.unwrap_or(0) as usize);
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        progress(out.len() as u64, total);
    }
    Ok(out)
}

/// Is a network up? Connects to the licence server's host. "No" is reliable;
/// "yes" only means the host answered a TCP connect.
pub fn probe_online() -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let Ok(addrs) = ("algorisys.com", 443).to_socket_addrs() else { return false };
    addrs.take(2).any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(4)).is_ok())
}

fn host(url: &str) -> &str {
    url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url)
}

#[cfg(test)]
mod tests {
    use onepaint_licence::{Call, Client, LicenceCheck};

    use super::*;

    /// Live: the licence server rejects a made-up key through this
    /// transport (TLS, JSON, status handling). `cargo test -- --ignored`.
    #[test]
    #[ignore = "talks to the licence server"]
    fn the_licence_server_rejects_a_made_up_key() {
        let got = Client::new(HttpLicence).call(Call::Check, "test@example.com", "OP-AAAA-BBBB-CCCC-DDDD", "smoke-test");
        assert_eq!(got, LicenceCheck::Rejected("Invalid license key.".into()));
    }

    /// Live: the feed URL answers (404 until a release carries latest.json).
    #[test]
    #[ignore = "talks to GitHub"]
    fn the_update_feed_url_resolves() {
        match get_text(crate::update::FEED_URL) {
            Ok(text) => assert!(crate::update::parse_feed(&text).is_ok()),
            Err(e) => assert!(e.contains("404"), "{e}"),
        }
    }
}
