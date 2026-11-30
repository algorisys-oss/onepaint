//! Licence key and email shape checks.

use crate::{KEY_GROUP_LEN, KEY_GROUPS, KEY_PREFIX};

/// Format what the user typed or pasted as a key: upper-case, drop anything
/// that isn't A–Z/0–9, drop a leading prefix, then re-group with dashes.
/// Partial input formats as far as it goes, so typing feels natural.
pub fn format_key(input: &str) -> String {
    let mut raw: String = input.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
    if raw.starts_with(KEY_PREFIX) {
        raw.drain(..KEY_PREFIX.len());
    }
    raw.truncate(KEY_GROUPS * KEY_GROUP_LEN);
    if raw.is_empty() {
        return String::new();
    }
    let mut out = String::from(KEY_PREFIX);
    for (i, c) in raw.chars().enumerate() {
        if i % KEY_GROUP_LEN == 0 {
            out.push('-');
        }
        out.push(c);
    }
    out
}

/// A complete, well-formed key (after [`format_key`]).
pub fn is_key_complete(key: &str) -> bool {
    let mut parts = key.split('-');
    parts.next() == Some(KEY_PREFIX) && {
        let groups: Vec<&str> = parts.collect();
        groups.len() == KEY_GROUPS
            && groups.iter().all(|g| g.len() == KEY_GROUP_LEN && g.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
    }
}

/// The key with all but its last group hidden, for display once activated.
pub fn mask_key(key: &str) -> String {
    let parts: Vec<&str> = key.split('-').collect();
    if parts.len() < 3 {
        return key.to_string();
    }
    let last = parts.len() - 1;
    parts
        .iter()
        .enumerate()
        .map(|(i, p)| if i == 0 || i == last { (*p).to_string() } else { "•".repeat(p.chars().count()) })
        .collect::<Vec<_>>()
        .join("-")
}

/// Good-enough email shape check; the server has the final word.
/// (`^[^\s@]+@[^\s@]+\.[^\s@]{2,}$` on the trimmed text.)
pub fn is_email_valid(email: &str) -> bool {
    let e = email.trim();
    if e.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = e.split_once('@') else { return false };
    if local.is_empty() || domain.contains('@') {
        return false;
    }
    // The last dot with 2+ characters after it and 1+ before it.
    match domain.rfind('.') {
        Some(dot) => dot > 0 && domain[dot + 1..].chars().count() >= 2,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_typed_characters_with_the_prefix() {
        assert_eq!(format_key("a"), "OP-A");
        assert_eq!(format_key("abcd"), "OP-ABCD");
        assert_eq!(format_key("abcde"), "OP-ABCD-E");
    }

    #[test]
    fn accepts_a_pasted_key_with_or_without_prefix_spaces_or_dashes() {
        let want = "OP-AB12-CD34-EF56-GH78";
        assert_eq!(format_key(want), want);
        assert_eq!(format_key("op ab12 cd34 ef56 gh78"), want);
        assert_eq!(format_key("AB12CD34EF56GH78"), want);
        assert_eq!(format_key(" op-ab12-cd34-ef56-gh78 \n"), want);
    }

    #[test]
    fn caps_the_length_and_drops_junk() {
        assert_eq!(format_key("AB12CD34EF56GH78JK90XYZ"), "OP-AB12-CD34-EF56-GH78");
        assert_eq!(format_key("#$%"), "");
        assert_eq!(format_key(""), "");
        assert_eq!(format_key("é-ab"), "OP-AB");
    }

    #[test]
    fn keeps_working_while_the_user_edits_a_formatted_key() {
        // Backspacing through a dash must not get stuck.
        assert_eq!(format_key("OP-ABCD-"), "OP-ABCD");
        assert_eq!(format_key("OP-"), "");
    }

    #[test]
    fn only_a_full_key_counts() {
        assert!(is_key_complete("OP-AB12-CD34-EF56-GH78"));
        assert!(is_key_complete("OP-9Z3K-07QX-M4T1-B8C6"));
        assert!(!is_key_complete("OP-AB12-CD34-EF56"));
        assert!(!is_key_complete("OP-AB12-CD34-EF56-GH78-JK90"));
        assert!(!is_key_complete("OP-XXXX-XXXX-XXXX-XXX"));
        assert!(!is_key_complete("op-ab12-cd34-ef56-gh78"));
        assert!(!is_key_complete("HP-AB12-CD34-EF56-GH78"));
    }

    #[test]
    fn mask_key_shows_only_the_last_group() {
        assert_eq!(mask_key("OP-AB12-CD34-EF56-GH78"), "OP-••••-••••-••••-GH78");
        assert_eq!(mask_key("OP-AB12"), "OP-AB12");
    }

    #[test]
    fn email_shape() {
        assert!(is_email_valid("customer@example.com"));
        assert!(is_email_valid(" customer@example.com "));
        assert!(!is_email_valid("customer@example"));
        assert!(!is_email_valid("customer example.com"));
        assert!(!is_email_valid("customer@exa mple.com"));
        assert!(!is_email_valid("a@b@c.com"));
        assert!(!is_email_valid("@example.com"));
        assert!(!is_email_valid("a@.com"));
        assert!(!is_email_valid("a@b.c"));
        assert!(!is_email_valid(""));
    }
}
