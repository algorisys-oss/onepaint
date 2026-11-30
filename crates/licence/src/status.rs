//! What a device remembers about its licence, and the offline rule: an
//! activated licence keeps working offline and is re-checked whenever the
//! app is online. After [`GRACE_DAYS`] without a successful check, premium
//! pauses until the next one.

use serde::{Deserialize, Serialize};

/// Re-check with the server at most this often while online (ms).
pub const RECHECK_MS: i64 = 24 * 60 * 60 * 1000;
/// Premium keeps working this long after the last successful check.
pub const GRACE_DAYS: i64 = 30;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Times are ms since the Unix epoch. Field names match happypaint's stored
/// JSON, so a record reads the same in both apps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceRecord {
    pub email: String,
    pub key: String,
    /// When the server first accepted it. Older records lack it: then the
    /// time of the last confirmation stands in.
    #[serde(default)]
    pub activated_at: Option<i64>,
    /// Last time the server confirmed it.
    pub validated_at: i64,
    /// Last time a check was attempted, successful or not.
    #[serde(default)]
    pub checked_at: Option<i64>,
    /// The server said the key is no longer valid (refunded, moved, revoked).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revoked: bool,
    /// The server's reason, when it gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl LicenceRecord {
    pub fn new(email: String, key: String, now: i64) -> Self {
        Self { email, key, activated_at: Some(now), validated_at: now, checked_at: Some(now), revoked: false, message: None }
    }

    pub fn activated_at(&self) -> i64 {
        self.activated_at.unwrap_or(self.validated_at)
    }

    pub fn checked_at(&self) -> i64 {
        self.checked_at.unwrap_or(self.validated_at)
    }

    /// Read a stored record; anything malformed reads as no licence.
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LicenceStatus {
    /// No licence on this device.
    None,
    /// Confirmed recently enough; premium on. `days_left` = offline days left.
    Active { days_left: i64 },
    /// Not confirmed for [`GRACE_DAYS`]; premium paused until the next check.
    Lapsed,
    /// The server rejected it on a re-check; premium off.
    Revoked { message: Option<String> },
}

impl LicenceStatus {
    /// May premium features run? The single gate they should read.
    pub fn is_premium(&self) -> bool {
        matches!(self, Self::Active { .. })
    }
}

pub fn licence_status(rec: Option<&LicenceRecord>, now: i64) -> LicenceStatus {
    let Some(rec) = rec else { return LicenceStatus::None };
    if rec.revoked {
        return LicenceStatus::Revoked { message: rec.message.clone() };
    }
    // A clock set backwards must not extend the grace forever, nor end it.
    let since = (now - rec.validated_at).max(0);
    let days_left = GRACE_DAYS - since / DAY_MS;
    if days_left <= 0 { LicenceStatus::Lapsed } else { LicenceStatus::Active { days_left } }
}

/// Due for a background re-check (only attempted while online).
pub fn needs_recheck(rec: Option<&LicenceRecord>, now: i64) -> bool {
    match rec {
        Some(r) if !r.revoked => now - r.checked_at() >= RECHECK_MS || now < r.checked_at(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = DAY_MS;

    fn rec() -> LicenceRecord {
        LicenceRecord::new("a@b.co".into(), "OP-AAAA-BBBB-CCCC-DDDD".into(), 0)
    }

    #[test]
    fn no_record() {
        assert_eq!(licence_status(None, 0), LicenceStatus::None);
    }

    #[test]
    fn fresh_activation_has_the_full_grace() {
        assert_eq!(licence_status(Some(&rec()), 0), LicenceStatus::Active { days_left: GRACE_DAYS });
    }

    #[test]
    fn counts_down_while_offline() {
        assert_eq!(licence_status(Some(&rec()), 10 * DAY + 5), LicenceStatus::Active { days_left: GRACE_DAYS - 10 });
        assert_eq!(licence_status(Some(&rec()), (GRACE_DAYS - 1) * DAY), LicenceStatus::Active { days_left: 1 });
    }

    #[test]
    fn lapses_after_grace_days_without_a_successful_check() {
        assert_eq!(licence_status(Some(&rec()), GRACE_DAYS * DAY), LicenceStatus::Lapsed);
        assert!(!LicenceStatus::Lapsed.is_premium());
    }

    #[test]
    fn a_clock_set_backwards_does_not_extend_the_grace() {
        let r = LicenceRecord { validated_at: 100 * DAY, ..rec() };
        assert_eq!(licence_status(Some(&r), 0), LicenceStatus::Active { days_left: GRACE_DAYS });
    }

    #[test]
    fn revoked_wins() {
        let r = LicenceRecord { revoked: true, message: Some("Refunded".into()), ..rec() };
        assert_eq!(licence_status(Some(&r), 0), LicenceStatus::Revoked { message: Some("Refunded".into()) });
    }

    #[test]
    fn rechecks_once_a_day_not_for_revoked_or_missing_records() {
        assert!(!needs_recheck(None, 0));
        assert!(!needs_recheck(Some(&rec()), RECHECK_MS - 1));
        assert!(needs_recheck(Some(&rec()), RECHECK_MS));
        let revoked = LicenceRecord { revoked: true, ..rec() };
        assert!(!needs_recheck(Some(&revoked), RECHECK_MS * 5));
    }

    #[test]
    fn a_last_check_in_the_future_is_due_now() {
        let r = LicenceRecord { checked_at: Some(10 * DAY), ..rec() };
        assert!(needs_recheck(Some(&r), DAY));
    }

    #[test]
    fn stored_json_round_trips_and_reads_happypaint_records() {
        let r = rec();
        assert_eq!(LicenceRecord::from_json(&serde_json::to_string(&r).unwrap()), Some(r));
        // happypaint's shape, an older record without activatedAt/checkedAt.
        let old = LicenceRecord::from_json(r#"{"email":"a@b.co","key":"K","validatedAt":5}"#).unwrap();
        assert_eq!((old.activated_at(), old.checked_at()), (5, 5));
        assert_eq!(LicenceRecord::from_json("{not json"), None);
        assert_eq!(LicenceRecord::from_json(r#"{"email":1,"key":"K","validatedAt":5}"#), None);
    }
}
