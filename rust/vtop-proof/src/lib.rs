//! Burn-after-proving account proof of a VTOP registration number over TLS 1.2
//! (`P-256` + `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` + RFC 7627 Extended Master Secret).
//!
//! The phone opens a TLS 1.2 connection to VTOP through a dumb byte relay on the verifier
//! ([`prover::fetch_over_relay`]), captures its ephemeral ECDHE secret scalar `x`, logs out
//! its VTOP session and confirms VTOP invalidated it, and only then reveals `x`
//! ([`protocol::RevealMessage`]). The verifier replays the TLS 1.2 key schedule and record
//! decryption over the recorded transcripts ([`tls12::verify`]) and enforces the `/vtop/content`
//! statement policy ([`statement::Statement`], [`content::Content`]).
//!
//! # Egress trust assumption
//!
//! Because the prover knows its own ephemeral ECDHE scalar `x` and therefore derives both
//! `client_write_key` and `server_write_key`, anyone who can tamper with or spoof the TCP stream
//! between the verifier and VTOP after the handshake could forge server ApplicationData records
//! under `server_write_key`. Consequently, **verifier → VTOP TCP and DNS integrity is
//! security-critical**: the verifier itself must dial the real VTOP endpoint over a trusted
//! egress path, and the verifier must never accept transcripts recorded by an untrusted relay.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::panic
    )
)]

pub mod content;
pub mod error;
#[cfg(all(feature = "fake-vtop", not(target_arch = "wasm32")))]
pub mod fake;
pub mod http;
pub mod pattern;
pub mod protocol;
pub mod prover;
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) mod pure_crypto;
pub mod statement;
pub mod tls12;

pub use error::{ProofError, ProofResult};
pub use rustls_pki_types::{CertificateDer, TrustAnchor, UnixTime};
pub use zeroize::Zeroizing;
