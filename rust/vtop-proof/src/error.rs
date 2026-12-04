//! Typed errors for `vtop-proof`.

use std::fmt;

pub type ProofResult<T> = Result<T, ProofError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProofError {
    Pattern(String),
    Http(String),
    Statement(String),
    Oversized {
        direction: &'static str,
        len: usize,
        max: usize,
    },
    TlsRecord(String),
    TlsHandshake(String),
    Certificate(String),
    ScalarMismatch,
    DecryptFailed(&'static str),
    Protocol(String),
    Prover(String),
    Transport(String),
}

impl fmt::Display for ProofError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pattern(msg) => write!(f, "pattern: {msg}"),
            Self::Http(msg) => write!(f, "http: {msg}"),
            Self::Statement(msg) => write!(f, "statement: {msg}"),
            Self::Oversized {
                direction,
                len,
                max,
            } => write!(f, "{direction} transcript is {len} bytes, max is {max}"),
            Self::TlsRecord(msg) => write!(f, "tls record: {msg}"),
            Self::TlsHandshake(msg) => write!(f, "tls handshake: {msg}"),
            Self::Certificate(msg) => write!(f, "certificate: {msg}"),
            Self::ScalarMismatch => f.write_str("ECDHE scalar does not match ClientKeyExchange"),
            Self::DecryptFailed(stage) => write!(f, "tls decrypt/verify failed at {stage}"),
            Self::Protocol(msg) => write!(f, "protocol: {msg}"),
            Self::Prover(msg) => write!(f, "prover: {msg}"),
            Self::Transport(msg) => write!(f, "transport: {msg}"),
        }
    }
}

impl std::error::Error for ProofError {}
