//! The onepaint licence: key format, the offline grace rule, the licence
//! server's wire format, and the activate / re-check / remove flows
//! (happypaint `licence/licence.ts`, `licence/licence-api.ts` and
//! `state/licence-store.ts`, v0.213.0–v0.215.0).
//!
//! Pure: no I/O, no clock, no randomness. The app passes the time in, owns
//! the device id and the stored record, and supplies the HTTP [`Transport`].
//! Nothing is gated on the licence yet; [`LicenceStatus::is_premium`] is the
//! seam premium features will read.

mod api;
mod flow;
mod key;
mod status;

pub use api::{Call, Client, LicenceCheck, Transport, read_reply};
pub use flow::{Removal, activate, check_form, recheck, release, should_recheck};
pub use key::{format_key, is_email_valid, is_key_complete, mask_key};
pub use status::{GRACE_DAYS, LicenceRecord, LicenceStatus, RECHECK_MS, licence_status, needs_recheck};

/// The product name the licence server knows onepaint by.
pub const PRODUCT: &str = "onepaint";
/// Keys look like `OP-XXXX-XXXX-XXXX-XXXX` (A–Z, 0–9).
pub const KEY_PREFIX: &str = "OP";
pub const KEY_GROUPS: usize = 4;
pub const KEY_GROUP_LEN: usize = 4;
pub const KEY_PLACEHOLDER: &str = "OP-XXXX-XXXX-XXXX-XXXX";
/// The Algorisys licence API (`/activate`, `/check`, `/deactivate`).
pub const LICENCE_API_URL: &str = "https://algorisys.com/wp-json/algo-license/v1";
/// The app name in user-facing messages.
pub const PRODUCT_NAME_FOR_MESSAGES: &str = "onepaint";
/// The seat id the server stores is this prefix plus the install's device id.
/// It is an identifier only; nothing is fetched from it.
pub const DEVICE_URL_PREFIX: &str = "https://onepaint.app/device/";
