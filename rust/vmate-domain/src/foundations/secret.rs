//! Compile-time redacting secret newtype: `Debug` and `Display` always emit `"[REDACTED]"`,
//! inner bytes are zeroed on `Drop` without `unsafe`, and values are read only via `.expose()`.

use std::fmt;

const REDACTED: &str = "[REDACTED]";

/// Overwrites every initialized byte of `secret` with zero before deallocation, preventing
/// dead-store elimination via [`std::hint::black_box`].
fn wipe(secret: &mut String) {
    let mut bytes = std::mem::take(secret).into_bytes();
    bytes.fill(0);
    std::hint::black_box(&bytes);
}

/// General secret string (passwords, client secrets, sealed/unsealed credentials, tokens).
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the raw secret value. Call only at transport or Keystore boundaries.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_string_redacts_debug_and_display() {
        let raw = "hunter2-secret";
        let value = SecretString::from(raw.to_owned());
        assert_eq!(value.expose(), raw);
        assert_eq!(format!("{value}"), "[REDACTED]");
        assert_eq!(format!("{value:?}"), "[REDACTED]");
        assert_eq!(format!("{value:#?}"), "[REDACTED]");
        assert!(!format!("{value}").contains(raw));
        assert!(!format!("{value:?}").contains(raw));

        let cloned = value.clone();
        assert_eq!(value, cloned);
        assert_ne!(value, SecretString::from(format!("{raw}-other")));
    }

    #[test]
    fn constructors_len_and_is_empty() {
        let empty = SecretString::new("");
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);

        let token = SecretString::new("tok-123");
        assert!(!token.is_empty());
        assert_eq!(token.len(), 7);
        assert_eq!(token.expose(), "tok-123");
    }

    #[test]
    fn wipe_empties_source_string_and_drop_runs_cleanly() {
        let mut raw = String::from("top-secret-value");
        wipe(&mut raw);
        assert!(raw.is_empty());

        drop(SecretString::from(String::from("ephemeral-password")));
    }
}
