//! Byte patterns for a request or a page, anchored at offset 0.
//!
//! Every matched byte is a literal of the pattern, ASCII whitespace, a bounded hole,
//! or a claim with a narrow charset and validator, so claims stay anchored to the exact
//! static markup of the page.

use std::ops::{Range, RangeInclusive};

use crate::error::{ProofError, ProofResult};

pub type ByteOk = fn(u8) -> bool;
pub type ValueOk = fn(&str) -> bool;

#[derive(Clone, Debug)]
pub enum Seg {
    /// Exact bytes.
    Lit(Vec<u8>),
    /// Zero or more ASCII whitespace bytes.
    Ws,
    /// A run of bytes with a length in `len`. Always followed by a `Lit`.
    /// When `byte_ok` is `Some`, every byte inside the hole must satisfy it.
    Hole {
        name: &'static str,
        len: RangeInclusive<usize>,
        byte_ok: Option<ByteOk>,
    },
    /// Bytes, each `byte_ok`, 1 to `max` of them, the whole `ok`.
    /// Followed by a `Lit` whose first byte is not `byte_ok`.
    Claim {
        name: &'static str,
        max: usize,
        byte_ok: ByteOk,
        ok: ValueOk,
    },
    /// Decimal digits: the length of what follows `BodyStart`.
    ContentLength,
    /// Where the request body starts; matches no bytes.
    BodyStart,
}

/// What a match found, as offsets into the matched bytes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub end: usize,
    pub claims: Vec<(&'static str, String)>,
    pub holes: Vec<(&'static str, Range<usize>)>,
    pub content_length: Option<(usize, usize)>,
}

impl Found {
    pub fn claim(&self, name: &str) -> Option<&str> {
        self.claims
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// The longest hole a pattern may have; keeps offset arithmetic far from
/// overflow even for a pattern that came from elsewhere.
pub const MAX_HOLE: usize = 1 << 24;

fn err(msg: impl Into<String>) -> ProofError {
    ProofError::Pattern(msg.into())
}

/// Checks the shape rules the matcher relies on.
pub fn validate(segs: &[Seg]) -> ProofResult<()> {
    let mut names = std::collections::BTreeSet::new();
    let mut body_starts = 0usize;
    for (i, seg) in segs.iter().enumerate() {
        let next_lit = match segs.get(i + 1) {
            Some(Seg::Lit(l)) => l.first().copied(),
            _ => None,
        };
        match seg {
            Seg::Hole { name, len, .. } => {
                if next_lit.is_none() {
                    return Err(err(format!("hole {name} must be followed by a literal")));
                }
                if len.start() > len.end() || *len.end() > MAX_HOLE {
                    return Err(err(format!("hole {name} has a bad length range")));
                }
                if !names.insert(*name) {
                    return Err(err(format!("{name} appears twice")));
                }
            }
            Seg::Claim { name, byte_ok, .. } => {
                if !next_lit.is_some_and(|b| !byte_ok(b)) {
                    return Err(err(format!(
                        "claim {name} must be followed by a literal it cannot run into"
                    )));
                }
                if !names.insert(*name) {
                    return Err(err(format!("{name} appears twice")));
                }
            }
            Seg::ContentLength => {
                if !next_lit.is_some_and(|b| !b.is_ascii_digit()) {
                    return Err(err(
                        "Content-Length must be followed by a non-digit literal",
                    ));
                }
                if !segs.iter().skip(i).any(|s| matches!(s, Seg::BodyStart)) {
                    return Err(err("Content-Length without a BodyStart after it"));
                }
            }
            Seg::BodyStart => body_starts += 1,
            Seg::Lit(l) => {
                if l.is_empty() {
                    return Err(err("empty literal"));
                }
            }
            Seg::Ws => {}
        }
    }
    if body_starts > 1 {
        return Err(err("more than one BodyStart"));
    }
    Ok(())
}

fn claim_at(
    at: usize,
    byte: impl Fn(usize) -> Option<u8>,
    name: &str,
    max: usize,
    byte_ok: ByteOk,
    ok: ValueOk,
) -> ProofResult<(String, usize)> {
    let mut value = Vec::new();
    while value.len() < max {
        match byte(at + value.len()) {
            Some(b) if byte_ok(b) => value.push(b),
            _ => break,
        }
    }
    let end = at + value.len();
    let value = String::from_utf8(value).unwrap_or_default();
    if value.is_empty() || !ok(&value) {
        return Err(err(format!("claim {name} is missing or malformed")));
    }
    Ok((value, end))
}

fn digits_at(at: usize, byte: impl Fn(usize) -> Option<u8>) -> ProofResult<(usize, usize)> {
    let mut end = at;
    while byte(end).is_some_and(|b| b.is_ascii_digit()) && end - at < 9 {
        end += 1;
    }
    if end == at {
        return Err(err("missing length"));
    }
    let n = (at..end).fold(0usize, |n, i| {
        n * 10 + usize::from(byte(i).unwrap_or(b'0') - b'0')
    });
    Ok((n, end))
}

/// Matches a pattern over plaintext bytes from offset 0.
pub fn match_plain(bytes: &[u8], segs: &[Seg]) -> ProofResult<Found> {
    validate(segs)?;
    let byte = |i: usize| bytes.get(i).copied();
    let mut f = Found::default();
    let mut pos: usize = 0;
    let mut body_start = None;
    for (i, seg) in segs.iter().enumerate() {
        let start = pos;
        match seg {
            Seg::Lit(lit) => {
                if bytes.get(pos..pos.saturating_add(lit.len())) != Some(lit.as_slice()) {
                    return Err(err(format!(
                        "page or request differs from the pattern at byte {pos}"
                    )));
                }
                pos += lit.len();
            }
            Seg::Ws => {
                while byte(pos).is_some_and(|b| b.is_ascii_whitespace()) {
                    pos += 1;
                }
            }
            Seg::Hole { name, len, byte_ok } => {
                let Some(Seg::Lit(next)) = segs.get(i + 1) else {
                    return Err(err(format!("hole {name} is not followed by a literal")));
                };
                let from = pos.saturating_add(*len.start());
                let to = pos
                    .saturating_add(*len.end())
                    .saturating_add(next.len())
                    .min(bytes.len());
                let at = bytes
                    .get(from..to)
                    .and_then(|w| w.windows(next.len()).position(|w| w == next.as_slice()))
                    .map(|k| from + k);
                let Some(at) = at else {
                    return Err(err(format!("hole {name} has no end within {len:?} bytes")));
                };
                if let Some(byte_ok) = byte_ok
                    && !bytes
                        .get(start..at)
                        .is_some_and(|slice| slice.iter().copied().all(*byte_ok))
                {
                    return Err(err(format!("hole {name} contains disallowed bytes")));
                }
                pos = at;
                f.holes.push((name, start..pos));
            }
            Seg::Claim {
                name,
                max,
                byte_ok,
                ok,
            } => {
                let (value, end) = claim_at(pos, byte, name, *max, *byte_ok, *ok)?;
                pos = end;
                f.claims.push((name, value));
            }
            Seg::ContentLength => {
                let (n, end) = digits_at(pos, byte)?;
                pos = end;
                f.content_length = Some((n, 0));
            }
            Seg::BodyStart => body_start = Some(pos),
        }
    }
    f.end = pos;
    if let (Some((n, _)), Some(b)) = (f.content_length, body_start) {
        f.content_length = Some((n, b));
    }
    Ok(f)
}

/// Builds a page pattern from template text: `{{hole:NAME:MIN:MAX}}` and
/// `{{claim:NAME}}` markers (claims looked up in `claims`, hole names in
/// `holes`), and each run of whitespace as `Ws`.
pub fn template(text: &str, claims: &[Seg], holes: &[&'static str]) -> ProofResult<Vec<Seg>> {
    let mut segs = Vec::new();
    let mut lit = Vec::new();
    let flush = |lit: &mut Vec<u8>, segs: &mut Vec<Seg>| {
        if !lit.is_empty() {
            segs.push(Seg::Lit(std::mem::take(lit)));
        }
    };
    let mut rest = text;
    while let Some(c) = rest.bytes().next() {
        if let Some(after) = rest.strip_prefix("{{") {
            let Some((marker, tail)) = after.split_once("}}") else {
                return Err(err("unclosed marker"));
            };
            flush(&mut lit, &mut segs);
            let parts: Vec<&str> = marker.split(':').collect();
            match parts.as_slice() {
                ["hole", name, min, max] => {
                    let min: usize = min
                        .parse()
                        .map_err(|_| err(format!("bad hole min {min}")))?;
                    let max: usize = max
                        .parse()
                        .map_err(|_| err(format!("bad hole max {max}")))?;
                    segs.push(Seg::Hole {
                        name: holes
                            .iter()
                            .copied()
                            .find(|h| h == name)
                            .ok_or_else(|| err(format!("unknown hole {name}")))?,
                        len: min..=max,
                        byte_ok: None,
                    });
                }
                ["claim", name] => segs.push(
                    claims
                        .iter()
                        .find(|c| matches!(c, Seg::Claim { name: n, .. } if n == name))
                        .cloned()
                        .ok_or_else(|| err(format!("unknown claim {name}")))?,
                ),
                _ => return Err(err(format!("bad marker {{{{{marker}}}}}")))?,
            }
            rest = tail;
            continue;
        }
        if c.is_ascii_whitespace() {
            flush(&mut lit, &mut segs);
            if !matches!(segs.last(), Some(Seg::Ws)) {
                segs.push(Seg::Ws);
            }
            rest = rest.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        } else {
            let n = rest
                .find(|ch: char| ch.is_ascii_whitespace() || ch == '{')
                .unwrap_or(rest.len())
                .max(1);
            let (head, tail) = rest
                .split_at_checked(n)
                .ok_or_else(|| err("template is not split at a character"))?;
            lit.extend_from_slice(head.as_bytes());
            rest = tail;
        }
    }
    flush(&mut lit, &mut segs);
    validate(&segs)?;
    Ok(segs)
}
