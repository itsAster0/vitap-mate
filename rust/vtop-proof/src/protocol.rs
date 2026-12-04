//! Wire protocol constants and scalar reveal message encoding.

use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::error::{ProofError, ProofResult};

/// Maximum client-to-server TLS transcript size the verifier buffers (8 KiB).
pub const MAX_CLIENT_BYTES: usize = 8 * 1024;
/// Maximum server-to-client TLS transcript size the verifier buffers (256 KiB).
pub const MAX_SERVER_BYTES: usize = 256 * 1024;

/// Final message sent from the phone to the verifier after VTOP logout is confirmed.
///
/// `Debug` redacts the scalar so it never lands in logs, and `Drop` zeroizes the hex string.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevealMessage {
    /// 64-char hex encoding of the 32-byte P-256 ephemeral ECDHE scalar.
    pub reveal: String,
}

impl Drop for RevealMessage {
    fn drop(&mut self) {
        self.reveal.zeroize();
    }
}

impl ZeroizeOnDrop for RevealMessage {}

impl fmt::Debug for RevealMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RevealMessage")
            .field("reveal", &"<redacted>")
            .finish()
    }
}

impl RevealMessage {
    pub fn from_scalar(scalar: &[u8; 32]) -> Self {
        Self {
            reveal: encode_scalar(scalar),
        }
    }

    pub fn scalar(&self) -> ProofResult<Zeroizing<[u8; 32]>> {
        decode_scalar(&self.reveal)
    }

    pub fn to_json(&self) -> ProofResult<String> {
        serde_json::to_string(self)
            .map_err(|_| ProofError::Protocol("failed to serialize reveal JSON".into()))
    }

    pub fn from_json(text: &str) -> ProofResult<Self> {
        serde_json::from_str(text).map_err(|_| ProofError::Protocol("invalid reveal JSON".into()))
    }
}

/// Encodes a 32-byte P-256 scalar as 64 lower-case hex characters.
pub fn encode_scalar(scalar: &[u8; 32]) -> String {
    hex::encode(scalar)
}

/// Decodes a 64-character hex string into a zeroizing 32-byte P-256 scalar.
pub fn decode_scalar(hex_str: &str) -> ProofResult<Zeroizing<[u8; 32]>> {
    if hex_str.len() != 64 || !hex_str.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ProofError::Protocol(
            "reveal scalar must be 64 hex characters".into(),
        ));
    }
    let mut out = Zeroizing::new([0u8; 32]);
    hex::decode_to_slice(hex_str, &mut *out)
        .map_err(|_| ProofError::Protocol("invalid reveal scalar hex".into()))?;
    Ok(out)
}
