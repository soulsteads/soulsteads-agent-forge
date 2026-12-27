//! Syntax shared by the standalone browser owner forms.
//!
//! Neither function normalizes its input, reads state, or authenticates anyone.
//! Products decide when these checks apply, how to store credentials, and how
//! to authorize enrollment and sign-in.

/// A case-sensitive ASCII account name, starting with a letter or digit.
pub fn valid_username(name: &str) -> bool {
    (1..=48).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// At least 15 Unicode scalar values and at most 512 UTF-8 bytes.
/// Spaces and combining characters are preserved exactly as supplied.
pub fn valid_password(password: &str) -> bool {
    (15..=512).contains(&password.len()) && password.chars().count() >= 15
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_has_a_distinct_first_character_and_ascii_alphabet() {
        for byte in 0..=127_u8 {
            let ch = char::from(byte);
            assert_eq!(valid_username(&ch.to_string()), ch.is_ascii_alphanumeric());
            assert_eq!(
                valid_username(&format!("a{ch}")),
                ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')
            );
        }
        assert!(valid_username("0.Ada-1_team"));
        assert!(valid_username(&"Z".repeat(48)));
        for name in ["", "aé", "名", " user", "user ", &"a".repeat(49)] {
            assert!(!valid_username(name));
        }
    }

    #[test]
    fn password_counts_scalars_and_bytes_separately() {
        assert!(!valid_password(&"a".repeat(14)));
        assert!(valid_password(&"a".repeat(15)));
        assert!(!valid_password(&"🌱".repeat(14)));
        assert!(valid_password(&"🌱".repeat(15)));
        assert!(valid_password(&"🌱".repeat(128)));
        assert!(!valid_password(&format!("{}a", "🌱".repeat(128))));
        assert!(valid_password(&"a".repeat(512)));
        assert!(!valid_password(&"a".repeat(513)));
        assert!(valid_password(&format!(" {} ", "a".repeat(13))));
    }
}
