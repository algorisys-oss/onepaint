//! The activate / re-check / remove flows (happypaint `licence-store.ts`).
//!
//! Each step is a plain function: the app decides when to run one (and on
//! which thread), passes the clock in, and stores the record it returns.

use crate::api::{Call, Client, LicenceCheck, Transport};
use crate::key::{format_key, is_email_valid, is_key_complete};
use crate::status::{LicenceRecord, needs_recheck};
use crate::{KEY_PLACEHOLDER, PRODUCT_NAME_FOR_MESSAGES};

/// Check the form before any request. Returns the trimmed email and the
/// formatted key, or the message to show under the form.
pub fn check_form(email: &str, key: &str, online: bool) -> Result<(String, String), String> {
    let email = email.trim().to_string();
    let key = format_key(key);
    if !is_email_valid(&email) {
        return Err(format!("Enter the email address you used to buy {PRODUCT_NAME_FOR_MESSAGES}."));
    }
    if !is_key_complete(&key) {
        return Err(format!("Enter the full licence key, like {KEY_PLACEHOLDER}."));
    }
    if !online {
        return Err("You are offline. Connect to the internet to activate.".into());
    }
    Ok((email, key))
}

/// Ask the server to activate a checked form ([`check_form`]). The record to
/// store on success, the server's message otherwise.
pub fn activate<T: Transport>(api: &Client<T>, email: &str, key: &str, device_id: &str, now: i64) -> Result<LicenceRecord, String> {
    match api.call(Call::Activate, email, key, device_id) {
        LicenceCheck::Ok => Ok(LicenceRecord::new(email.to_string(), key.to_string(), now)),
        LicenceCheck::Rejected(m) | LicenceCheck::Unreachable(m) => Err(m),
    }
}

/// Should a re-check run now? Only with a record, while online, and only
/// when due unless `force`.
pub fn should_recheck(rec: Option<&LicenceRecord>, online: bool, force: bool, now: i64) -> bool {
    rec.is_some() && online && (force || needs_recheck(rec, now))
}

/// Re-check `rec` with the server. A "no" revokes; no answer changes nothing
/// but the time of the attempt (the offline grace keeps counting from the
/// last yes); a "yes" renews and clears any earlier revocation.
pub fn recheck<T: Transport>(api: &Client<T>, rec: &LicenceRecord, device_id: &str, now: i64) -> LicenceRecord {
    let mut next = rec.clone();
    next.checked_at = Some(now);
    match api.call(Call::Check, &rec.email, &rec.key, device_id) {
        LicenceCheck::Ok => {
            next.validated_at = now;
            next.revoked = false;
            next.message = None;
        }
        LicenceCheck::Rejected(m) => {
            next.revoked = true;
            next.message = Some(m);
        }
        LicenceCheck::Unreachable(_) => {}
    }
    next
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// The seat is free: the key can be activated on another device.
    Released,
    /// The server could not be reached: the seat stays in use.
    KeptSeat,
}

/// Free this device's seat on the server. The caller forgets the licence
/// either way. "Not activated" (already freed elsewhere) also frees it.
pub fn release<T: Transport>(api: &Client<T>, rec: Option<&LicenceRecord>, device_id: &str, online: bool) -> Removal {
    let Some(rec) = rec else { return Removal::Released };
    if !online {
        return Removal::KeptSeat;
    }
    match api.call(Call::Deactivate, &rec.email, &rec.key, device_id) {
        LicenceCheck::Ok | LicenceCheck::Rejected(_) => Removal::Released,
        LicenceCheck::Unreachable(_) => Removal::KeptSeat,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::{Value, json};

    use super::*;
    use crate::status::{GRACE_DAYS, LicenceStatus, RECHECK_MS, licence_status};

    const DAY: i64 = 24 * 60 * 60 * 1000;
    const KEY: &str = "OP-AB12-CD34-EF56-GH78";

    /// A server that answers every call with `reply` and logs what it saw.
    #[derive(Default)]
    struct Server {
        reply: RefCell<Option<(u16, String)>>,
        calls: RefCell<Vec<String>>,
    }

    impl Server {
        fn ok() -> Self {
            let s = Self::default();
            s.answer(200, json!({ "ok": true }));
            s
        }
        fn answer(&self, status: u16, body: Value) {
            *self.reply.borrow_mut() = Some((status, body.to_string()));
        }
        fn down(&self) {
            *self.reply.borrow_mut() = None;
        }
    }

    impl Transport for Server {
        fn post(&self, call: Call, body: &Value) -> Result<(u16, String), String> {
            self.calls.borrow_mut().push(format!("{} {} {} {}", call.path(), body["email"], body["key"], body["site_url"]));
            self.reply.borrow().clone().ok_or_else(|| "down".to_string())
        }
    }

    fn no(message: &str) -> Value {
        json!({ "code": "algo_license_email", "message": message })
    }

    #[test]
    fn a_good_key_activates_and_turns_premium_on() {
        let api = Client::new(Server::ok());
        let (email, key) = check_form(" me@example.com ", "op ab12 cd34 ef56 gh78 jk90", true).unwrap();
        assert_eq!((email.as_str(), key.as_str()), ("me@example.com", KEY));
        let rec = activate(&api, &email, &key, "dev", 1_000).unwrap();
        assert_eq!(rec.key, KEY);
        assert_eq!(licence_status(Some(&rec), 1_000), LicenceStatus::Active { days_left: GRACE_DAYS });
        assert_eq!(api.transport.calls.borrow().len(), 1);
    }

    #[test]
    fn form_errors_are_caught_before_any_request() {
        assert!(check_form("nope", KEY, true).unwrap_err().contains("email"));
        assert!(check_form("me@example.com", "OP-AB12", true).unwrap_err().contains("full licence key"));
        assert!(check_form("me@example.com", KEY, false).unwrap_err().contains("offline"));
    }

    #[test]
    fn a_rejection_or_an_unreachable_server_leaves_no_licence_with_the_message() {
        let api = Client::new(Server::default());
        api.transport.answer(403, no("No purchase found."));
        assert_eq!(activate(&api, "me@example.com", KEY, "dev", 0), Err("No purchase found.".into()));
        api.transport.down();
        assert!(activate(&api, "me@example.com", KEY, "dev", 0).unwrap_err().contains("Could not reach"));
    }

    #[test]
    fn every_call_sends_the_same_seat() {
        let api = Client::new(Server::ok());
        let rec = activate(&api, "me@example.com", KEY, "dev-1", 0).unwrap();
        recheck(&api, &rec, "dev-1", RECHECK_MS);
        release(&api, Some(&rec), "dev-1", true);
        let calls = api.transport.calls.borrow();
        let seats: Vec<&str> = calls.iter().map(|c| c.rsplit(' ').next().unwrap_or("")).collect();
        assert_eq!(seats, vec!["\"https://onepaint.app/device/dev-1\""; 3]);
    }

    #[test]
    fn works_offline_through_the_grace_period_then_pauses_until_a_check_succeeds() {
        let api = Client::new(Server::ok());
        let rec = activate(&api, "me@example.com", KEY, "dev", 0).unwrap();
        let later = GRACE_DAYS * DAY;
        assert!(!should_recheck(Some(&rec), false, false, later), "offline: no request");
        assert!(licence_status(Some(&rec), later - DAY).is_premium());
        assert_eq!(licence_status(Some(&rec), later), LicenceStatus::Lapsed);
        assert!(should_recheck(Some(&rec), true, false, later));
        let rec = recheck(&api, &rec, "dev", later);
        assert_eq!(licence_status(Some(&rec), later), LicenceStatus::Active { days_left: GRACE_DAYS });
    }

    #[test]
    fn rechecks_at_most_once_a_day_unless_forced() {
        let rec = LicenceRecord::new("a@b.co".into(), KEY.into(), 0);
        assert!(!should_recheck(Some(&rec), true, false, 1));
        assert!(should_recheck(Some(&rec), true, true, 1));
        assert!(should_recheck(Some(&rec), true, false, RECHECK_MS));
        assert!(!should_recheck(None, true, true, RECHECK_MS));
    }

    #[test]
    fn an_unreachable_server_does_not_reset_the_grace_nor_revoke() {
        let api = Client::new(Server::default());
        let rec = LicenceRecord::new("a@b.co".into(), KEY.into(), 0);
        let rec = recheck(&api, &rec, "dev", 10 * DAY);
        assert_eq!(licence_status(Some(&rec), 10 * DAY), LicenceStatus::Active { days_left: GRACE_DAYS - 10 });
        assert_eq!(rec.checked_at(), 10 * DAY);
    }

    #[test]
    fn a_server_no_on_recheck_revokes_and_a_later_yes_restores() {
        let api = Client::new(Server::default());
        api.transport.answer(403, no("This licence was refunded."));
        let rec = recheck(&api, &LicenceRecord::new("a@b.co".into(), KEY.into(), 0), "dev", 1);
        assert_eq!(licence_status(Some(&rec), 1), LicenceStatus::Revoked { message: Some("This licence was refunded.".into()) });
        api.transport.answer(200, json!({ "ok": true }));
        let rec = recheck(&api, &rec, "dev", 2);
        assert!(licence_status(Some(&rec), 2).is_premium());
        assert_eq!(rec.message, None);
    }

    #[test]
    fn remove_frees_the_seat_unless_the_server_cannot_be_reached() {
        let rec = LicenceRecord::new("a@b.co".into(), KEY.into(), 0);
        let api = Client::new(Server::ok());
        assert_eq!(release(&api, Some(&rec), "dev", true), Removal::Released);
        assert!(api.transport.calls.borrow()[0].starts_with("deactivate"));
        // Already freed elsewhere: the server says "not activated", still free.
        api.transport.answer(403, no("This site is not activated for that license."));
        assert_eq!(release(&api, Some(&rec), "dev", true), Removal::Released);
        api.transport.down();
        assert_eq!(release(&api, Some(&rec), "dev", true), Removal::KeptSeat);
        let n = api.transport.calls.borrow().len();
        assert_eq!(release(&api, Some(&rec), "dev", false), Removal::KeptSeat);
        assert_eq!(api.transport.calls.borrow().len(), n, "offline: no request");
        assert_eq!(release(&api, None, "dev", true), Removal::Released);
    }
}
