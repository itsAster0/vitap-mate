//! Compile-time redacting secret newtypes: `Debug` and `Display` always emit `"[REDACTED]"`,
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

macro_rules! secret_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, PartialEq, Eq)]
        pub struct $name(String);

        impl $name {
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

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(REDACTED)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(REDACTED)
            }
        }

        impl Drop for $name {
            fn drop(&mut self) {
                wipe(&mut self.0);
            }
        }
    };
}

secret_newtype!(
    /// General secret string (passwords, client secrets, sealed/unsealed credentials).
    SecretString
);

secret_newtype!(
    /// VTOP anti-CSRF token.
    CsrfToken
);

secret_newtype!(
    /// One-time security verification code.
    OtpCode
);

secret_newtype!(
    /// Bearer JWT, refresh token, or OAuth access token.
    AuthToken
);

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_redacted<T>(make: fn(String) -> T, expose: fn(&T) -> &str, raw: &str)
    where
        T: fmt::Debug + fmt::Display + Clone + PartialEq + Eq,
    {
        let value = make(raw.to_owned());
        assert_eq!(expose(&value), raw);
        assert_eq!(format!("{value}"), "[REDACTED]");
        assert_eq!(format!("{value:?}"), "[REDACTED]");
        assert_eq!(format!("{value:#?}"), "[REDACTED]");
        assert!(!format!("{value}").contains(raw));
        assert!(!format!("{value:?}").contains(raw));

        let cloned = value.clone();
        assert_eq!(value, cloned);
        assert_ne!(value, make(format!("{raw}-other")));
    }

    #[test]
    fn all_secret_newtypes_redact_debug_and_display() {
        assert_redacted(SecretString::from, SecretString::expose, "hunter2-secret");
        assert_redacted(CsrfToken::from, CsrfToken::expose, "csrf-token-987654");
        assert_redacted(OtpCode::from, OtpCode::expose, "482913");
        assert_redacted(AuthToken::from, AuthToken::expose, "eyJhbGciOi.payload.sig");
    }

    #[test]
    fn constructors_len_and_is_empty() {
        let empty = SecretString::new("");
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);

        let token = AuthToken::new("tok-123");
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
        drop(CsrfToken::from(String::from("ephemeral-csrf")));
        drop(OtpCode::from(String::from("123456")));
        drop(AuthToken::from(String::from("ephemeral-jwt")));
    }
}
