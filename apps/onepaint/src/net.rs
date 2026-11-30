//! HTTPS for the licence server. Blocking calls (ureq,
//! rustls), so run them on a worker thread, never on the UI thread.

use std::time::Duration;

use onepaint_licence::{Call, LICENCE_API_URL, Transport};

/// Licence calls give up after this (happypaint: 15 s).
const LICENCE_TIMEOUT: Duration = Duration::from_secs(15);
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

/// Is a network up? Connects to the licence server's host. "No" is reliable;
/// "yes" only means the host answered a TCP connect.
pub fn probe_online() -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let Ok(addrs) = ("algorisys.com", 443).to_socket_addrs() else { return false };
    addrs.take(2).any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(4)).is_ok())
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
}
