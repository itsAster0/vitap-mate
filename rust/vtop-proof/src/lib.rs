//! Burn-after-proving account proof of a VTOP registration number over TLS 1.2
//! (`P-256` + `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` + RFC 7627 Extended Master Secret).
//!
//! The phone opens a TLS 1.2 connection to VTOP through a dumb byte relay on the verifier
//! ([`prover::fetch_over_relay`]), captures its ephemeral ECDHE secret scalar `x`, logs out
//! its VTOP session and confirms VTOP invalidated it, and only then reveals `x`
//! ([`protocol::RevealMessage`]). The verifier replays the TLS 1.2 key schedule and record
//! decryption over the recorded transcripts ([`tls12::verify`]) and enforces the `/vtop/content`
//! statement policy ([`statement::Statement`], [`content::Content`]).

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
#[cfg(feature = "fake-vtop")]
pub mod fake;
pub mod http;
pub mod pattern;
pub mod protocol;
pub mod prover;
pub mod statement;
pub mod tls12;

pub use error::{ProofError, ProofResult};
pub use rustls_pki_types::{CertificateDer, TrustAnchor, UnixTime};
