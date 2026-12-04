//! Platform I/O boundary value types: HTTP, UDP, account-proof WebSockets, Keystore secrets and cleanup hooks.

use std::fmt;

const REDACTED: &str = "[REDACTED]";

/// One HTTP header; a name can repeat (`Set-Cookie`).
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// One HTTP hop, headers final: the transport adds no cookies and follows no redirects.
/// No `Debug`: headers carry cookies, the body a password or OTP.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
    /// The whole hop, body included.
    pub timeout_ms: u32,
    pub connect_timeout_ms: u32,
    /// A download: write the body to this file (created or truncated) and answer with
    /// [`HttpResponse::saved_size`] and no body.
    pub download_to: Option<String>,
}

/// The HTTP answer as it came (a 3xx too), every header kept, the body decompressed.
/// `url` is the request's.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<Header>,
    pub url: String,
    pub body: Vec<u8>,
    /// The body's size when it went to [`HttpRequest::download_to`].
    pub saved_size: Option<u64>,
}

/// A transport hop that got no answer; `reason` never holds the URL.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::error)]
pub enum TransportError {
    Timeout {
        reason: String,
    },
    /// No connection: DNS, refused, unreachable.
    Connect {
        reason: String,
    },
    Other {
        reason: String,
    },
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout { reason } | Self::Connect { reason } | Self::Other { reason } => {
                formatter.write_str(reason)
            }
        }
    }
}

impl std::error::Error for TransportError {}

#[cfg(feature = "ffi")]
impl From<boltffi::UnexpectedFfiCallbackError> for TransportError {
    fn from(error: boltffi::UnexpectedFfiCallbackError) -> Self {
        Self::Other { reason: error.0 }
    }
}

/// Why a secret seal/open call failed (the Keystore didn't answer); never holds the secret.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::error)]
pub enum SecretError {
    Unavailable { reason: String },
}

impl fmt::Display for SecretError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable { reason } => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for SecretError {}

#[cfg(feature = "ffi")]
impl From<boltffi::UnexpectedFfiCallbackError> for SecretError {
    fn from(error: boltffi::UnexpectedFfiCallbackError) -> Self {
        Self::Unavailable { reason: error.0 }
    }
}

/// Result of opening a sealed secret through `SecretPort::open`.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SecretOpen {
    Opened {
        plain: Vec<u8>,
    },
    /// Sealed under another key (restored onto another phone, or key gone after reinstall),
    /// or malformed ciphertext: will never open here.
    WrongKey,
    /// Temporary Keystore failure: the ciphertext stays on disk and may open on the next try.
    Unavailable {
        reason: String,
    },
}

impl fmt::Debug for SecretOpen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Opened { .. } => f.debug_struct("Opened").field("plain", &REDACTED).finish(),
            Self::WrongKey => f.write_str("WrongKey"),
            Self::Unavailable { reason } => f
                .debug_struct("Unavailable")
                .field("reason", reason)
                .finish(),
        }
    }
}

/// Platform-side cleanup actions requested by the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PlatformCleanup {
    ClearWebViewCookies,
    RescheduleBackgroundSync,
    /// The last student's things went: drop what the app shows of them (Gmail, forwarding).
    StudentForgotten,
    /// Forwarding or Gmail may have changed (an address moved, Google refused): read both again.
    MailSourcesChanged,
}

/// One UDP datagram received; `ip` without a scope.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Datagram {
    pub ip: String,
    pub port: u16,
    pub data: Vec<u8>,
}

/// One message on the account-proof WebSocket.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ProofFrame {
    /// The tlsn session, either way.
    Binary { data: Vec<u8> },
    /// The engine's last message: proved, or why not.
    Text { text: String },
}

/// What opening the account-proof WebSocket gave.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ProofOpened {
    Open {
        id: u64,
    },
    /// The server refused before the upgrade: its status and `{ code, error }` body.
    Refused {
        status: u16,
        body: Vec<u8>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_open_redacts_plaintext_in_debug() {
        let opened = SecretOpen::Opened {
            plain: b"top-secret-password".to_vec(),
        };
        assert!(!format!("{opened:?}").contains("top-secret-password"));
    }
}
