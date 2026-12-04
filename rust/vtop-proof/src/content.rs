//! The statement that proves the registration number: `GET /vtop/content`, the page VTOP
//! serves after sign-in, whose `authorizedIDX` holds the session's own regno. Every byte of
//! the request is fixed except the 32-byte session id, and the URL carries `?n=<binding>`
//! ([`binding`]) bound to one challenge and one device with domain separator
//! `vitapmate-proof-v2:{challenge}:{device_id}`.

use sha2::{Digest, Sha256};

use crate::{
    error::{ProofError, ProofResult},
    pattern::{self, Seg},
    statement::Statement,
};

pub use vtop_proto::VTOP_HOST;
pub const CONTENT_PATH: &str = "/vtop/content";
/// Tomcat's session id: 32 hex digits.
pub const SESSION_LEN: usize = 32;
/// The intermediate VTOP sometimes leaves out of its chain.
pub const SECTIGO_DV_R36: &str = vtop_proto::VITAP_INTERMEDIATE_CA_PEM;
/// `/vtop/content` from its first byte to the `authorizedIDX` value, from a real page.
const CONTENT_TEMPLATE: &str = include_str!("../assets/content.tmpl");

/// Fixed request headers after `Host`: identity encoding and `Connection: close`
/// (one request per connection).
pub const HEADERS: &[(&str, &str)] = &[
    (
        "User-Agent",
        "Mozilla/5.0 (X11; Linux x86_64; rv:157.0) Gecko/20100101 Firefox/157.0",
    ),
    (
        "Accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    ),
    ("Accept-Language", "en-US,en;q=0.5"),
    ("Accept-Encoding", "identity"),
    ("Upgrade-Insecure-Requests", "1"),
    ("Sec-Fetch-Dest", "document"),
    ("Sec-Fetch-Mode", "navigate"),
    ("Sec-Fetch-Site", "same-origin"),
    ("Sec-Fetch-User", "?1"),
    ("Connection", "close"),
];

/// Ties a proof to one challenge and one device: 32 lower-case hex digits of
/// `SHA-256("vitapmate-proof-v2:{challenge}:{device_id}")`.
pub fn binding(challenge: &str, device_id: &str) -> String {
    let h = Sha256::digest(format!("vitapmate-proof-v2:{challenge}:{device_id}"));
    h.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

pub fn is_regno(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() == 9 || b.len() == 10)
        && b.iter().take(2).all(u8::is_ascii_digit)
        && b.iter().skip(2).take(3).all(u8::is_ascii_uppercase)
        && b.iter().skip(5).all(u8::is_ascii_digit)
}

/// Extracts the `JSESSIONID` of a `Cookie` header when it is 32 hex digits.
pub fn session_id(cookie_header: &str) -> ProofResult<String> {
    let id = vtop_proto::http::cookie_pairs(cookie_header)
        .into_iter()
        .find(|(name, _)| name == "JSESSIONID")
        .map(|(_, value)| value)
        .ok_or_else(|| ProofError::Statement("no JSESSIONID cookie".into()))?;
    if id.len() != SESSION_LEN || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ProofError::Statement(format!(
            "JSESSIONID is not {SESSION_LEN} hex digits"
        )));
    }
    Ok(id)
}

fn lit(s: impl AsRef<str>) -> Seg {
    Seg::Lit(s.as_ref().as_bytes().to_vec())
}

#[derive(Clone, Debug)]
pub struct Content {
    /// [`VTOP_HOST`], or a fake VTOP's in tests.
    pub host: String,
    /// `binding(challenge, device_id)` for this proof.
    pub binding: String,
}

impl Content {
    pub fn new(binding: String) -> Self {
        Self {
            host: VTOP_HOST.into(),
            binding,
        }
    }

    pub fn statement(&self) -> ProofResult<Statement> {
        let b = &self.binding;
        if b.len() != 32
            || !b
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(ProofError::Statement(
                "binding must be 32 lower-case hex digits".into(),
            ));
        }
        let mut head = format!(
            "GET {CONTENT_PATH}?n={b} HTTP/1.1\r\nHost: {}\r\n",
            self.host
        );
        for (n, v) in HEADERS {
            head.push_str(&format!("{n}: {v}\r\n"));
        }
        head.push_str("Cookie: JSESSIONID=");
        let request = vec![
            lit(head),
            Seg::Hole {
                name: "JSESSIONID",
                len: SESSION_LEN..=SESSION_LEN,
                byte_ok: Some(|b| b.is_ascii_hexdigit()),
            },
            lit("\r\n\r\n"),
        ];
        pattern::validate(&request)?;
        let regno = Seg::Claim {
            name: "regno",
            max: 10,
            byte_ok: |b| b.is_ascii_alphanumeric(),
            ok: is_regno,
        };
        let mut page = vec![Seg::Ws];
        page.extend(pattern::template(CONTENT_TEMPLATE, &[regno], &[])?);
        Ok(Statement {
            host: self.host.clone(),
            request,
            page,
            same: Vec::new(),
        })
    }
}
