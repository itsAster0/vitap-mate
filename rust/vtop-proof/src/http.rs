//! Strict HTTP/1.1 response framing over plaintext bytes.
//!
//! Enforces exactly one response filling the whole stream, identity encoding,
//! no `Set-Cookie`, and exact `Content-Length` or strict chunked framing.

use std::ops::Range;

use crate::error::{ProofError, ProofResult};

/// One parsed HTTP/1.1 response.
#[derive(Debug)]
pub struct Framed {
    pub status: u16,
    /// End of the head (after the blank line).
    pub head_end: usize,
    /// Dechunked body bytes, in order.
    pub body: Vec<u8>,
}

fn err(msg: impl Into<String>) -> ProofError {
    ProofError::Http(msg.into())
}

fn find(bytes: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let slice = bytes.get(from..)?;
    slice
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| from + i)
}

fn ascii_text(bytes: &[u8], r: Range<usize>) -> Option<&str> {
    let slice = bytes.get(r)?;
    slice
        .is_ascii()
        .then(|| std::str::from_utf8(slice).ok())
        .flatten()
}

/// A decimal or hex number of at most `max_digits` digits, nothing else.
fn number(s: &str, radix: u32, max_digits: usize) -> Option<usize> {
    let ok = !s.is_empty() && s.len() <= max_digits && s.chars().all(|c| c.is_digit(radix));
    ok.then(|| usize::from_str_radix(s, radix).ok()).flatten()
}

/// Frames one HTTP/1.1 response that fills `bytes`. Refuses `Set-Cookie`,
/// compressed bodies, loose chunk framing, and trailing bytes.
pub fn frame(bytes: &[u8]) -> ProofResult<Framed> {
    let blank = find(bytes, b"\r\n\r\n", 0).ok_or_else(|| err("no end of response head"))?;
    let head_end = blank + 4;
    let head = ascii_text(bytes, 0..head_end).ok_or_else(|| err("response head is not ASCII"))?;
    let head_lines = head.get(..blank).unwrap_or_default();
    if head_lines
        .split("\r\n")
        .any(|line| line.contains(['\r', '\n']))
    {
        return Err(err("bare CR or LF in the response head"));
    }
    let mut lines = head_lines.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .strip_prefix("HTTP/1.1 ")
        .filter(|s| s.len() == 3 || s.as_bytes().get(3) == Some(&b' '))
        .and_then(|s| s.get(..3))
        .and_then(|s| number(s, 10, 3))
        .ok_or_else(|| err("not an HTTP/1.1 status line"))?;
    let status = u16::try_from(status).map_err(|_| err("status out of range"))?;

    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| err("header without a colon"))?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(err("bad header name"));
        }
        let name = name.to_ascii_lowercase();
        if name == "set-cookie" {
            return Err(err("the response sets a cookie"));
        }
        headers.push((name, value.trim().to_string()));
    }
    let header = |name: &str| -> Vec<&str> {
        headers
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .collect()
    };
    match header("content-encoding").as_slice() {
        [] | ["identity"] => {}
        _ => return Err(err("response body is encoded; it must be identity")),
    }
    let chunked = match header("transfer-encoding").as_slice() {
        [] => false,
        [te] if te.eq_ignore_ascii_case("chunked") => true,
        _ => return Err(err("unexpected Transfer-Encoding")),
    };

    let len = bytes.len();
    let crlf = |at: usize| bytes.get(at..at.saturating_add(2)) == Some(b"\r\n");
    let mut body = Vec::new();
    if chunked {
        if !header("content-length").is_empty() {
            return Err(err("both chunked and Content-Length"));
        }
        let mut pos = head_end;
        loop {
            let eol = find(bytes, b"\r\n", pos).ok_or_else(|| err("missing chunk-size line"))?;
            let line = ascii_text(bytes, pos..eol).ok_or_else(|| err("non-ASCII chunk size"))?;
            let size = number(line, 16, 8).ok_or_else(|| err("bad chunk size"))?;
            pos = eol + 2;
            if size == 0 {
                if !crlf(pos) {
                    return Err(err("chunk trailers are not supported"));
                }
                pos += 2;
                break;
            }
            let end = pos
                .checked_add(size)
                .filter(|e| e.saturating_add(2) <= len)
                .ok_or_else(|| err("chunk runs past the transcript"))?;
            let chunk = bytes
                .get(pos..end)
                .ok_or_else(|| err("chunk runs past the transcript"))?;
            body.extend_from_slice(chunk);
            pos = end;
            if !crlf(pos) {
                return Err(err("chunk not followed by CRLF"));
            }
            pos += 2;
        }
        if pos != len {
            return Err(err("bytes after the last chunk: not exactly one response"));
        }
    } else {
        let cl = match header("content-length").as_slice() {
            [cl] => number(cl, 10, 9).ok_or_else(|| err("bad Content-Length"))?,
            _ => return Err(err("response needs one Content-Length or chunked encoding")),
        };
        if head_end.checked_add(cl) != Some(len) {
            return Err(err("body is not exactly Content-Length: not one response"));
        }
        let slice = bytes
            .get(head_end..len)
            .ok_or_else(|| err("body out of bounds"))?;
        body.extend_from_slice(slice);
    }
    Ok(Framed {
        status,
        head_end,
        body,
    })
}
