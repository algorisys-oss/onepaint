//! The licence server's wire format: the ONE place that knows the endpoint
//! paths and the reply shapes. Everything else talks in [`LicenceCheck`].
//!
//! The server is the Algorisys WordPress licence API:
//!
//! ```text
//! POST {base}/activate | /check | /deactivate
//!   { key, email, product, site_url }
//! → 200 { ok: true, message, … }
//! → 4xx { code: "algo_license_…", message, data: { status } }
//! ```
//!
//! `site_url` is the seat: one stable id per install. Activating again with
//! the same id does not use a second seat; `/check` confirms it without
//! adding one; `/deactivate` frees it.

use serde_json::{Value, json};

use crate::{DEVICE_URL_PREFIX, PRODUCT};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LicenceCheck {
    /// The server accepted the key for this email and device.
    Ok,
    /// The server answered and said no (wrong key, revoked, no seats…).
    Rejected(String),
    /// Couldn't reach the server, or it failed: try again later, no verdict.
    Unreachable(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Activate,
    Check,
    Deactivate,
}

impl Call {
    /// The endpoint's last path segment.
    pub fn path(self) -> &'static str {
        match self {
            Self::Activate => "activate",
            Self::Check => "check",
            Self::Deactivate => "deactivate",
        }
    }
}

/// One POST to the licence server: `Ok((status, body))` when the server
/// answered, `Err` when there was no answer (network, timeout, TLS).
pub trait Transport {
    fn post(&self, call: Call, body: &Value) -> Result<(u16, String), String>;
}

impl<T: Transport + ?Sized> Transport for &T {
    fn post(&self, call: Call, body: &Value) -> Result<(u16, String), String> {
        (**self).post(call, body)
    }
}

const UNREACHABLE: &str = "Could not reach the licence server. Check your connection and try again.";
const NO_MATCH: &str = "This email and licence key do not match a licence.";

/// Judge a reply. Only a clear answer from the server is a verdict.
pub fn read_reply(status: u16, text: &str) -> LicenceCheck {
    let body: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let message = body.get("message").and_then(Value::as_str).map(str::trim).filter(|m| !m.is_empty());
    if (200..300).contains(&status) && body.get("ok") == Some(&Value::Bool(true)) {
        return LicenceCheck::Ok;
    }
    // A clear "no": a client error the server explains (algo_license_* codes).
    // A 408 or 429 is the server being busy, not a verdict.
    let verdict = (400..500).contains(&status) && status != 408 && status != 429;
    if verdict && (body.get("code").is_some_and(Value::is_string) || message.is_some()) {
        return LicenceCheck::Rejected(message.unwrap_or(NO_MATCH).to_string());
    }
    LicenceCheck::Unreachable(
        message.map_or_else(|| format!("The licence server had a problem ({status}). Try again shortly."), str::to_string),
    )
}

/// The licence API over a transport.
pub struct Client<T> {
    pub transport: T,
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// The documented request body.
    pub fn body(email: &str, key: &str, device_id: &str) -> Value {
        json!({
            "key": key.trim(),
            "email": email.trim(),
            "product": PRODUCT,
            "site_url": format!("{DEVICE_URL_PREFIX}{device_id}"),
        })
    }

    pub fn call(&self, call: Call, email: &str, key: &str, device_id: &str) -> LicenceCheck {
        match self.transport.post(call, &Self::body(email, key, device_id)) {
            Ok((status, text)) => read_reply(status, &text),
            Err(_) => LicenceCheck::Unreachable(UNREACHABLE.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    struct Fake {
        reply: Result<(u16, String), String>,
        seen: RefCell<Vec<(Call, Value)>>,
    }

    impl Transport for Fake {
        fn post(&self, call: Call, body: &Value) -> Result<(u16, String), String> {
            self.seen.borrow_mut().push((call, body.clone()));
            self.reply.clone()
        }
    }

    fn fake(reply: Result<(u16, &str), &str>) -> Client<Fake> {
        Client::new(Fake { reply: reply.map(|(s, b)| (s, b.to_string())).map_err(str::to_string), seen: RefCell::default() })
    }

    fn err(status: u16, code: &str, message: &str) -> String {
        json!({ "code": code, "message": message, "data": { "status": status } }).to_string()
    }

    #[test]
    fn activate_posts_the_documented_body() {
        let c = fake(Ok((200, r#"{"ok":true,"status":"active","message":"License activated."}"#)));
        assert_eq!(c.call(Call::Activate, " me@example.com ", "OP-AB12-CD34-EF56-GH78", "dev-1"), LicenceCheck::Ok);
        let seen = c.transport.seen.borrow();
        assert_eq!(seen[0].0.path(), "activate");
        assert_eq!(
            seen[0].1,
            json!({
                "key": "OP-AB12-CD34-EF56-GH78",
                "email": "me@example.com",
                "product": "onepaint",
                "site_url": "https://onepaint.app/device/dev-1",
            })
        );
    }

    #[test]
    fn check_and_deactivate_send_the_same_body() {
        let c = fake(Ok((200, r#"{"ok":true}"#)));
        c.call(Call::Check, "a@b.co", "K", "d");
        c.call(Call::Deactivate, "a@b.co", "K", "d");
        let seen = c.transport.seen.borrow();
        assert_eq!((seen[0].0.path(), seen[1].0.path()), ("check", "deactivate"));
        assert_eq!(seen[0].1, seen[1].1);
    }

    #[test]
    fn every_documented_error_is_a_rejection_with_the_server_message() {
        let cases = [
            (404, "algo_license_invalid", "Invalid license key."),
            (400, "algo_license_product", "This key is not valid for that product."),
            (403, "algo_license_email", "That email does not match this license key."),
            (403, "algo_license_revoked", "This license has been revoked."),
            (403, "algo_license_seats", "This license has no remaining site activations. Deactivate another site first."),
            (403, "algo_license_site", "This site is not activated for that license."),
        ];
        for (status, code, message) in cases {
            assert_eq!(read_reply(status, &err(status, code, message)), LicenceCheck::Rejected(message.into()));
        }
        // A code with no message still says no.
        assert_eq!(read_reply(403, r#"{"code":"algo_license_x"}"#), LicenceCheck::Rejected(NO_MATCH.into()));
    }

    #[test]
    fn server_errors_rate_limits_bad_bodies_and_network_failures_are_no_verdict() {
        let unreachable = |c: LicenceCheck| matches!(c, LicenceCheck::Unreachable(_));
        assert!(unreachable(read_reply(500, r#"{"message":"boom"}"#)));
        assert!(unreachable(read_reply(429, &err(429, "x", "slow down"))));
        assert!(unreachable(read_reply(408, &err(408, "x", "timeout"))));
        assert!(unreachable(read_reply(403, "<html>blocked by a proxy</html>")));
        assert!(unreachable(read_reply(200, r#"{"ok":false}"#)));
        assert!(unreachable(read_reply(200, "not json")));
        assert!(unreachable(fake(Err("error sending request")).call(Call::Check, "a@b.co", "K", "d")));
    }
}
