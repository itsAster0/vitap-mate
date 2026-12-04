//! End-to-end TLS 1.2 P-256 + EMS burn-after-proving tests against `fake::serve`
//! and pure policy/framing tests.

use std::{
    collections::BTreeMap,
    net::SocketAddr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use vtop_proof::{
    ProofError, UnixTime,
    content::{Content, binding, session_id},
    fake::{self, HOST, ME, Page, SID, VICTIM, chunked, content_page},
    http,
    protocol::{MAX_CLIENT_BYTES, MAX_SERVER_BYTES, RevealMessage, decode_scalar, encode_scalar},
    prover::{CapturedProof, RelayTransport, fetch_over_relay},
    statement::Statement,
    tls12,
};

const CHALLENGE: &str = "00112233445566778899aabbccddeeff";
const DEVICE: &str = "0123456789abcdef0123456789abcdef";

fn now_unix() -> UnixTime {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    UnixTime::since_unix_epoch(Duration::from_secs(secs))
}

fn stmt() -> Statement {
    fake::statement(binding(CHALLENGE, DEVICE))
}

/// A recording byte relay over a real TCP connection to the fake VTOP server,
/// mirroring what `vtop-verifier`'s WebSocket relay records.
struct RecordingRelay {
    stream: TcpStream,
    c2s: Vec<u8>,
    s2c: Vec<u8>,
}

impl RecordingRelay {
    async fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).await.unwrap();
        Self {
            stream,
            c2s: Vec::new(),
            s2c: Vec::new(),
        }
    }
}

impl RelayTransport for RecordingRelay {
    async fn send_bytes(&mut self, bytes: &[u8]) -> vtop_proof::ProofResult<()> {
        self.c2s.extend_from_slice(bytes);
        self.stream
            .write_all(bytes)
            .await
            .map_err(|e| ProofError::Transport(e.to_string()))
    }

    async fn recv_bytes(&mut self) -> vtop_proof::ProofResult<Option<Vec<u8>>> {
        let mut buf = vec![0u8; 4096];
        let n = self
            .stream
            .read(&mut buf)
            .await
            .map_err(|e| ProofError::Transport(e.to_string()))?;
        if n == 0 {
            return Ok(None);
        }
        buf.truncate(n);
        self.s2c.extend_from_slice(&buf);
        Ok(Some(buf))
    }
}

async fn run_honest(
    page: Page,
    sid: &str,
) -> (RecordingRelay, vtop_proof::ProofResult<CapturedProof>) {
    let addr = fake::serve(page).await;
    let mut relay = RecordingRelay::connect(addr).await;
    let res = fetch_over_relay(&mut relay, &stmt(), sid, &fake::roots()).await;
    (relay, res)
}

#[tokio::test(flavor = "multi_thread")]
async fn honest_end_to_end_tls12_proof_verifies_regno() {
    let (relay, captured) = run_honest(Page::Honest, SID).await;
    let captured = captured.expect("prover should succeed");
    assert_eq!(captured.proven.page["regno"], ME);

    // Round-trip through RevealMessage JSON as sent over WebSocket.
    let msg = RevealMessage::from_scalar(&captured.scalar);
    let json = msg.to_json().unwrap();
    let decoded = RevealMessage::from_json(&json).unwrap();
    let scalar = decoded.scalar().unwrap();

    // Debug must never leak the scalar.
    let hex_scalar = encode_scalar(&captured.scalar);
    assert!(!format!("{msg:?}").contains(&hex_scalar));
    assert!(!format!("{captured:?}").contains(&hex_scalar));

    let verified = tls12::verify(
        &relay.c2s,
        &relay.s2c,
        &scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .expect("verifier should accept honest transcript");
    assert_eq!(verified.page["regno"], ME);
    assert!(verified.request.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_or_tampered_scalar_is_rejected() {
    let (relay, captured) = run_honest(Page::Honest, SID).await;
    let captured = captured.unwrap();
    let mut wrong = *captured.scalar;
    wrong[31] ^= 0x01;

    let err = tls12::verify(
        &relay.c2s,
        &relay.s2c,
        &wrong,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert_eq!(err, ProofError::ScalarMismatch);

    // Zero scalar is invalid on P-256 and must also be rejected.
    let err = tls12::verify(
        &relay.c2s,
        &relay.s2c,
        &[0u8; 32],
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert_eq!(err, ProofError::ScalarMismatch);
}

#[tokio::test(flavor = "multi_thread")]
async fn tampered_ciphertext_and_aead_tag_are_rejected() {
    let (relay, captured) = run_honest(Page::Honest, SID).await;
    let captured = captured.unwrap();

    // Flip a byte inside the last ApplicationData record in s2c.
    let mut bad_s2c = relay.s2c.clone();
    let flip_at = bad_s2c.len() - 40;
    bad_s2c[flip_at] ^= 0x55;
    let err = tls12::verify(
        &relay.c2s,
        &bad_s2c,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::DecryptFailed(_)),
        "expected DecryptFailed, got {err:?}"
    );

    // Flip a byte inside c2s encrypted request.
    let mut bad_c2s = relay.c2s.clone();
    let flip_at = bad_c2s.len() - 40;
    bad_c2s[flip_at] ^= 0x01;
    let err = tls12::verify(
        &bad_c2s,
        &relay.s2c,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::DecryptFailed(_)),
        "expected DecryptFailed, got {err:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_host_wrong_roots_and_expired_time_are_rejected() {
    let (relay, captured) = run_honest(Page::Honest, SID).await;
    let captured = captured.unwrap();

    // Wrong hostname against certificate SAN (`test-server.io`).
    let wrong_host_stmt = Content {
        host: "evil.example".into(),
        binding: binding(CHALLENGE, DEVICE),
    }
    .statement()
    .unwrap();
    let err = tls12::verify(
        &relay.c2s,
        &relay.s2c,
        &captured.scalar,
        &wrong_host_stmt,
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::Certificate(_)),
        "expected Certificate error for wrong host, got {err:?}"
    );

    // Empty / untrusted roots.
    let err = tls12::verify(
        &relay.c2s,
        &relay.s2c,
        &captured.scalar,
        &stmt(),
        &[],
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::Certificate(_)),
        "expected Certificate error for empty roots, got {err:?}"
    );

    // Expired certificate timestamp (before 2024 NotBefore, or after 2124 NotAfter).
    let year_2020 = UnixTime::since_unix_epoch(Duration::from_secs(1_577_836_800));
    let err = tls12::verify(
        &relay.c2s,
        &relay.s2c,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        year_2020,
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::Certificate(_)),
        "expected Certificate error for expired/not-yet-valid time, got {err:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_binding_is_rejected_by_verifier() {
    let (relay, captured) = run_honest(Page::Honest, SID).await;
    let captured = captured.unwrap();

    for other_stmt in [
        fake::statement(binding(CHALLENGE, "ffffffffffffffffffffffffffffffff")),
        fake::statement(binding("ffeeddccbbaa99887766554433221100", DEVICE)),
    ] {
        let err = tls12::verify(
            &relay.c2s,
            &relay.s2c,
            &captured.scalar,
            &other_stmt,
            &fake::roots(),
            now_unix(),
        )
        .unwrap_err();
        assert!(
            matches!(err, ProofError::Statement(_)),
            "expected Statement error, got {err:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn signed_out_302_and_set_cookie_are_rejected_locally_by_prover() {
    let (_, res) = run_honest(Page::Honest, "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF").await;
    let err = res.unwrap_err();
    assert!(
        err.to_string().contains("302"),
        "expected 302 rejection, got {err}"
    );

    let (_, res) = run_honest(Page::SetsCookie, SID).await;
    let err = res.unwrap_err();
    assert!(
        err.to_string().contains("sets a cookie"),
        "expected Set-Cookie rejection, got {err}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn planted_copy_later_in_page_still_extracts_real_regno_only() {
    let (relay, captured) = run_honest(Page::Planted, SID).await;
    let captured = captured.unwrap();
    let verified = tls12::verify(
        &relay.c2s,
        &relay.s2c,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap();
    assert_eq!(verified.page["regno"], ME);
    assert_ne!(verified.page["regno"], VICTIM);
}

#[tokio::test(flavor = "multi_thread")]
async fn trailing_record_after_close_notify_and_renegotiation_are_rejected() {
    let (relay, captured) = run_honest(Page::Honest, SID).await;
    let captured = captured.unwrap();

    // Append a trailing ApplicationData record after client's close_notify.
    let mut c2s_trailing = relay.c2s.clone();
    c2s_trailing.extend_from_slice(&[0x17, 0x03, 0x03, 0x00, 0x18]);
    c2s_trailing.extend_from_slice(&[0u8; 24]);
    let err = tls12::verify(
        &c2s_trailing,
        &relay.s2c,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::TlsRecord(_)) && err.to_string().contains("trailing record"),
        "expected trailing record error, got {err:?}"
    );

    // Append a trailing Handshake record after server's close_notify.
    let mut s2c_trailing = relay.s2c.clone();
    s2c_trailing.extend_from_slice(&[0x16, 0x03, 0x03, 0x00, 0x18]);
    s2c_trailing.extend_from_slice(&[0u8; 24]);
    let err = tls12::verify(
        &relay.c2s,
        &s2c_trailing,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::TlsRecord(_)),
        "expected TlsRecord error, got {err:?}"
    );

    // Truncated trailing bytes in transcript must be rejected.
    let mut c2s_truncated = relay.c2s.clone();
    c2s_truncated.extend_from_slice(&[0x17, 0x03, 0x03]);
    let err = tls12::verify(
        &c2s_truncated,
        &relay.s2c,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::TlsRecord(_)),
        "expected TlsRecord error on truncation, got {err:?}"
    );
}

#[test]
fn oversized_transcripts_are_rejected() {
    let s = stmt();
    let scalar = [1u8; 32];
    let big_c2s = vec![0u8; MAX_CLIENT_BYTES + 1];
    let err = tls12::verify(&big_c2s, &[], &scalar, &s, &fake::roots(), now_unix()).unwrap_err();
    assert_eq!(
        err,
        ProofError::Oversized {
            direction: "client",
            len: MAX_CLIENT_BYTES + 1,
            max: MAX_CLIENT_BYTES,
        }
    );

    let big_s2c = vec![0u8; MAX_SERVER_BYTES + 1];
    let err = tls12::verify(&[], &big_s2c, &scalar, &s, &fake::roots(), now_unix()).unwrap_err();
    assert_eq!(
        err,
        ProofError::Oversized {
            direction: "server",
            len: MAX_SERVER_BYTES + 1,
            max: MAX_SERVER_BYTES,
        }
    );
}

#[test]
fn statement_policy_rejects_forged_regno_extra_header_smuggled_crlf_and_bad_pages() {
    let s = stmt();
    let values: BTreeMap<&str, &str> = [("JSESSIONID", SID)].into();
    let req = s.render(&values).unwrap();
    let resp = chunked(&content_page(Page::Honest), 4000);

    // Honest plaintext passes.
    assert_eq!(s.check_plain(&req, &resp).unwrap().page["regno"], ME);

    // Extra request header is rejected.
    let extra_header = String::from_utf8(req.clone())
        .unwrap()
        .replacen(
            "Connection: close\r\n",
            "Connection: close\r\nX-Evil: 1\r\n",
            1,
        )
        .into_bytes();
    assert!(s.check_plain(&extra_header, &resp).is_err());

    // Pipelined second request is rejected.
    let mut pipelined = req.clone();
    pipelined.extend_from_slice(b"GET /other HTTP/1.1\r\n\r\n");
    assert!(s.check_plain(&pipelined, &resp).is_err());

    // Smuggled CR/LF inside the 32-byte JSESSIONID hole is rejected.
    let smuggled = "x\r\nX-Original-URL: /vtop/ab\r\nX:0";
    assert_eq!(smuggled.len(), 32);
    let smuggled_req = s.render(&[("JSESSIONID", smuggled)].into()).unwrap();
    assert!(s.check_plain(&smuggled_req, &resp).is_err());

    // Forged page with non-matching template (just authorizedIDX snippet) is rejected.
    let fake_page = format!("<!DOCTYPE html><input id=\"authorizedIDX\" value=\"{VICTIM}\" />");
    assert!(s.check_plain(&req, &chunked(&fake_page, 100)).is_err());

    // Malformed regno value inside otherwise valid template is rejected.
    let bad_regno_body = content_page(Page::Honest).replace(ME, "NOTAREG");
    assert!(
        s.check_plain(&req, &chunked(&bad_regno_body, 1000))
            .is_err()
    );

    // Set-Cookie in response head is rejected.
    let sets_cookie = String::from_utf8(resp.clone())
        .unwrap()
        .replacen(
            "\r\nTransfer",
            &format!("\r\nSet-Cookie: JSESSIONID={SID}; Path=/\r\nTransfer"),
            1,
        )
        .into_bytes();
    assert!(s.check_plain(&req, &sets_cookie).is_err());

    // Signed-out 302 response is rejected.
    let redirect = b"HTTP/1.1 302 \r\nLocation: /vtop/login\r\nContent-Length: 0\r\n\r\n";
    assert!(s.check_plain(&req, redirect).is_err());
}

#[test]
fn protocol_and_binding_helpers() {
    // Domain separator must be `vitapmate-proof-v2:{challenge}:{device_id}`.
    let b = binding(CHALLENGE, DEVICE);
    assert_eq!(b.len(), 32);
    assert_ne!(b, binding(CHALLENGE, "other-device"));
    assert_ne!(b, binding("other-challenge", DEVICE));
    // Must differ from legacy tlsn v1 domain separator.
    use sha2::{Digest, Sha256};
    let legacy: String = Sha256::digest(format!("vitapmate-tlsn-v1:{CHALLENGE}:{DEVICE}"))
        .iter()
        .take(16)
        .map(|x| format!("{x:02x}"))
        .collect();
    assert_ne!(b, legacy);

    // Scalar encode/decode validation.
    let raw = [0xABu8; 32];
    let hex_str = encode_scalar(&raw);
    assert_eq!(hex_str.len(), 64);
    assert_eq!(*decode_scalar(&hex_str).unwrap(), raw);
    assert!(decode_scalar("abcd").is_err());
    assert!(decode_scalar(&"zz".repeat(32)).is_err());

    // JSESSIONID extraction.
    assert_eq!(
        session_id(&format!("a=1; JSESSIONID={SID}; b=2")).unwrap(),
        SID
    );
    assert!(session_id("a=1").is_err());
    assert!(session_id("JSESSIONID=short").is_err());
    assert_eq!(HOST, "test-server.io");
}

#[tokio::test(flavor = "multi_thread")]
async fn midstream_renegotiation_and_bad_server_key_exchange_sig_are_rejected() {
    let (relay, captured) = run_honest(Page::Honest, SID).await;
    let captured = captured.unwrap();

    // Find record boundaries in c2s so we can insert a Handshake record right before close_notify.
    let mut offsets = Vec::new();
    let mut pos = 0usize;
    while pos < relay.c2s.len() {
        offsets.push(pos);
        let len = u16::from_be_bytes([relay.c2s[pos + 3], relay.c2s[pos + 4]]) as usize;
        pos += 5 + len;
    }
    // Insert a forged Handshake (0x16) record before the final close_notify Alert record.
    let before_last = *offsets.last().unwrap();
    let mut c2s_reneg = Vec::new();
    c2s_reneg.extend_from_slice(&relay.c2s[..before_last]);
    c2s_reneg.extend_from_slice(&[0x16, 0x03, 0x03, 0x00, 0x18]);
    c2s_reneg.extend_from_slice(&[0u8; 24]);
    c2s_reneg.extend_from_slice(&relay.c2s[before_last..]);
    let err = tls12::verify(
        &c2s_reneg,
        &relay.s2c,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::TlsRecord(_)) && err.to_string().contains("unexpected record"),
        "expected unexpected record error on midstream renegotiation, got {err:?}"
    );

    // Flip the last byte of the ServerKeyExchange RSA signature in s2c's plaintext handshake.
    let mut s2c_bad_sig = relay.s2c.clone();
    // Walk s2c plaintext handshake records to locate ServerHelloDone (0x0e 00 00 00) at the end
    // of the plaintext handshake stream; the byte right before it is the last byte of SKE sig.
    let mut s_pos = 0usize;
    let mut last_hs_end = 0usize;
    while s_pos < s2c_bad_sig.len() && s2c_bad_sig[s_pos] == 0x16 {
        let len = u16::from_be_bytes([s2c_bad_sig[s_pos + 3], s2c_bad_sig[s_pos + 4]]) as usize;
        s_pos += 5 + len;
        last_hs_end = s_pos;
    }
    // ServerHelloDone is the last 4 bytes of the plaintext handshake; flip byte before it (SKE sig).
    s2c_bad_sig[last_hs_end - 5] ^= 0xFF;
    let err = tls12::verify(
        &relay.c2s,
        &s2c_bad_sig,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::Certificate(_)),
        "expected Certificate error for tampered SKE signature, got {err:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn prover_rejects_untrusted_server_certificate() {
    let addr = fake::serve(Page::Honest).await;
    let mut relay = RecordingRelay::connect(addr).await;
    let err = fetch_over_relay(&mut relay, &stmt(), SID, &[])
        .await
        .unwrap_err();
    assert!(
        matches!(err, ProofError::Prover(_)),
        "expected Prover TLS handshake failure with empty roots, got {err:?}"
    );
}

#[test]
fn http_frame_rejects_status_line_bare_lf_cr_chunk_extensions_and_trailers() {
    // Bare LF in status line smuggling Set-Cookie header.
    let bare_lf = b"HTTP/1.1 200 OK\nSet-Cookie: JSESSIONID=1\r\nContent-Length: 0\r\n\r\n";
    let err = http::frame(bare_lf).unwrap_err();
    assert!(
        err.to_string().contains("bare CR or LF"),
        "expected bare CR/LF error, got {err}"
    );

    // Bare CR in status line.
    let bare_cr = b"HTTP/1.1 200 OK\rX-Smuggled: 1\r\nContent-Length: 0\r\n\r\n";
    let err = http::frame(bare_cr).unwrap_err();
    assert!(
        err.to_string().contains("bare CR or LF"),
        "expected bare CR/LF error, got {err}"
    );

    // Chunk extension (;ext=val).
    let chunk_ext =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4;ext=val\r\ntest\r\n0\r\n\r\n";
    let err = http::frame(chunk_ext).unwrap_err();
    assert!(
        err.to_string().contains("bad chunk size"),
        "expected bad chunk size for chunk extension, got {err}"
    );

    // Chunk trailers after terminal 0-size chunk.
    let chunk_trailer =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ntest\r\n0\r\nX-Trailer: 1\r\n\r\n";
    let err = http::frame(chunk_trailer).unwrap_err();
    assert!(
        err.to_string().contains("chunk trailers"),
        "expected chunk trailers error, got {err}"
    );
}

#[test]
fn jsessionid_hole_rejects_cookie_injection_and_non_hex() {
    let s = stmt();
    let resp = chunked(&content_page(Page::Honest), 4000);

    // 32-byte cookie injection with `; ` and another cookie pair.
    let injected = "0123456789ABCDEF; EVIL=123456789";
    assert_eq!(injected.len(), 32);
    let injected_req = s.render(&[("JSESSIONID", injected)].into()).unwrap();
    let err = s.check_plain(&injected_req, &resp).unwrap_err();
    assert!(
        err.to_string().contains("disallowed bytes"),
        "expected disallowed bytes error, got {err}"
    );

    // Non-hex ASCII letters in 32-byte JSESSIONID hole.
    let non_hex = "ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ";
    let non_hex_req = s.render(&[("JSESSIONID", non_hex)].into()).unwrap();
    assert!(s.check_plain(&non_hex_req, &resp).is_err());
}

#[test]
fn reveal_json_error_is_static_and_never_echoes_input() {
    let err = RevealMessage::from_json(r#"{"reveal": SUPER_SECRET_TOKEN_XYZ}"#).unwrap_err();
    assert_eq!(err, ProofError::Protocol("invalid reveal JSON".into()));
    assert!(!err.to_string().contains("SUPER_SECRET_TOKEN_XYZ"));
}

#[tokio::test(flavor = "multi_thread")]
async fn prover_caps_consecutive_empty_relay_chunks() {
    struct EmptyRelay;
    impl RelayTransport for EmptyRelay {
        async fn send_bytes(&mut self, _bytes: &[u8]) -> vtop_proof::ProofResult<()> {
            Ok(())
        }
        async fn recv_bytes(&mut self) -> vtop_proof::ProofResult<Option<Vec<u8>>> {
            Ok(Some(Vec::new()))
        }
    }
    let mut relay = EmptyRelay;
    let err = fetch_over_relay(&mut relay, &stmt(), SID, &fake::roots())
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("empty relay chunks"),
        "expected empty relay chunks cap error, got {err}"
    );
}

/// Extracts the concatenated plaintext handshake payload bytes and record offsets from a
/// direction's TLS wire transcript, and rebuilds that handshake flight as a single TLS 1.2
/// handshake record followed by the remaining records (CCS, Finished, AppData).
fn rewrite_handshake_flight(wire: &[u8], f: impl FnOnce(Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let mut pos = 0usize;
    let mut hs_bytes = Vec::new();
    while pos + 5 <= wire.len() && wire[pos] == 0x16 {
        let len = u16::from_be_bytes([wire[pos + 3], wire[pos + 4]]) as usize;
        hs_bytes.extend_from_slice(&wire[pos + 5..pos + 5 + len]);
        pos += 5 + len;
    }
    let new_hs = f(hs_bytes);
    let mut out = Vec::with_capacity(5 + new_hs.len() + (wire.len() - pos));
    out.extend_from_slice(&[0x16, 0x03, 0x03]);
    out.extend_from_slice(&(new_hs.len() as u16).to_be_bytes());
    out.extend_from_slice(&new_hs);
    out.extend_from_slice(&wire[pos..]);
    out
}

/// Replaces the body of the `msg_idx`-th handshake message in a concatenated handshake stream.
fn replace_hs_msg(hs: &[u8], msg_idx: usize, f: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let mut pos = 0usize;
    let mut idx = 0usize;
    let mut out = Vec::new();
    while pos + 4 <= hs.len() {
        let msg_type = hs[pos];
        let len =
            ((hs[pos + 1] as usize) << 16) | ((hs[pos + 2] as usize) << 8) | (hs[pos + 3] as usize);
        let body = &hs[pos + 4..pos + 4 + len];
        if idx == msg_idx {
            let new_body = f(body);
            out.push(msg_type);
            out.push(((new_body.len() >> 16) & 0xff) as u8);
            out.push(((new_body.len() >> 8) & 0xff) as u8);
            out.push((new_body.len() & 0xff) as u8);
            out.extend_from_slice(&new_body);
        } else {
            out.extend_from_slice(&hs[pos..pos + 4 + len]);
        }
        pos += 4 + len;
        idx += 1;
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn tls12_rejects_missing_ems_duplicate_extensions_and_bad_ske_cke_points() {
    let (relay, captured) = run_honest(Page::Honest, SID).await;
    let captured = captured.unwrap();

    // 1. ServerHello missing EMS: rewrite extension type 0x0017 -> 0x9999 in ServerHello.
    let s2c_no_ems = rewrite_handshake_flight(&relay.s2c, |hs| {
        replace_hs_msg(&hs, 0, |sh| {
            let mut sh = sh.to_vec();
            let sid_len = sh[34] as usize;
            let exts_start = 35 + sid_len + 3 + 2;
            let mut p = exts_start;
            while p + 4 <= sh.len() {
                let ty = u16::from_be_bytes([sh[p], sh[p + 1]]);
                let elen = u16::from_be_bytes([sh[p + 2], sh[p + 3]]) as usize;
                if ty == 0x0017 {
                    sh[p] = 0x99;
                    sh[p + 1] = 0x99;
                }
                p += 4 + elen;
            }
            sh
        })
    });
    let err = tls12::verify(
        &relay.c2s,
        &s2c_no_ems,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::TlsHandshake(_)) && err.to_string().contains("EMS"),
        "expected missing EMS error, got {err:?}"
    );

    // 2. Duplicate extension in ServerHello (append a second 0x0017 EMS extension).
    let s2c_dup_ext = rewrite_handshake_flight(&relay.s2c, |hs| {
        replace_hs_msg(&hs, 0, |sh| {
            let mut sh = sh.to_vec();
            let sid_len = sh[34] as usize;
            let exts_len_at = 35 + sid_len + 3;
            let old_len = u16::from_be_bytes([sh[exts_len_at], sh[exts_len_at + 1]]);
            let new_len = old_len + 4;
            sh[exts_len_at..exts_len_at + 2].copy_from_slice(&new_len.to_be_bytes());
            sh.extend_from_slice(&[0x00, 0x17, 0x00, 0x00]);
            sh
        })
    });
    let err = tls12::verify(
        &relay.c2s,
        &s2c_dup_ext,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::TlsHandshake(_)) && err.to_string().contains("duplicate"),
        "expected duplicate extension error, got {err:?}"
    );

    // 3. Bad SKE point: flip uncompressed prefix 0x04 -> 0x02 in ServerKeyExchange (msg 2).
    let s2c_bad_ske = rewrite_handshake_flight(&relay.s2c, |hs| {
        replace_hs_msg(&hs, 2, |ske| {
            let mut ske = ske.to_vec();
            ske[4] = 0x02;
            ske
        })
    });
    let err = tls12::verify(
        &relay.c2s,
        &s2c_bad_ske,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::TlsHandshake(_)) && err.to_string().contains("SKE"),
        "expected bad SKE point error, got {err:?}"
    );

    // 4. Bad CKE point: flip uncompressed prefix 0x04 -> 0x02 in ClientKeyExchange (msg 1).
    let c2s_bad_cke = rewrite_handshake_flight(&relay.c2s, |hs| {
        replace_hs_msg(&hs, 1, |cke| {
            let mut cke = cke.to_vec();
            cke[1] = 0x02;
            cke
        })
    });
    let err = tls12::verify(
        &c2s_bad_cke,
        &relay.s2c,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::TlsHandshake(_)) && err.to_string().contains("CKE"),
        "expected bad CKE point error, got {err:?}"
    );

    // 5. Unnegotiated CertificateStatus (5th message injected without status_request in SH).
    let s2c_unsolicited_ocsp = rewrite_handshake_flight(&relay.s2c, |hs| {
        let mut pos = 0usize;
        let mut idx = 0usize;
        let mut out = Vec::new();
        while pos + 4 <= hs.len() {
            let len = ((hs[pos + 1] as usize) << 16)
                | ((hs[pos + 2] as usize) << 8)
                | (hs[pos + 3] as usize);
            out.extend_from_slice(&hs[pos..pos + 4 + len]);
            if idx == 1 {
                // Insert CertificateStatus (0x16) right after Certificate (idx 1).
                let cs_body = [0x01u8, 0x00, 0x00, 0x03, 0x30, 0x01, 0x00];
                out.push(0x16);
                out.push(0);
                out.push(0);
                out.push(cs_body.len() as u8);
                out.extend_from_slice(&cs_body);
            }
            pos += 4 + len;
            idx += 1;
        }
        out
    });
    let err = tls12::verify(
        &relay.c2s,
        &s2c_unsolicited_ocsp,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .unwrap_err();
    assert!(
        matches!(err, ProofError::TlsHandshake(_)) && err.to_string().contains("CertificateStatus"),
        "expected unsolicited CertificateStatus error, got {err:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn ocsp_stapling_five_handshake_messages_verifies_end_to_end() {
    use rustls::{
        ServerConfig, ServerConnection,
        crypto::ring,
        pki_types::{CertificateDer, PrivateKeyDer},
    };
    use std::io::{Read, Write};
    use std::sync::Arc;
    use tokio::net::TcpListener;

    let mut provider = ring::default_provider();
    provider.cipher_suites = vec![ring::cipher_suite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256];
    provider.kx_groups = vec![ring::kx_group::SECP256R1];

    let server_der = include_bytes!("../assets/fake/server.der");
    let server_key_der = include_bytes!("../assets/fake/server-key.der");
    let ocsp_bytes = vec![0x30u8, 0x03, 0x0a, 0x01, 0x00];

    let config = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert_with_ocsp(
                vec![CertificateDer::from(server_der.to_vec())],
                PrivateKeyDer::Pkcs8(server_key_der.to_vec().into()),
                ocsp_bytes,
            )
            .unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((mut sock, _)) = listener.accept().await else {
            return;
        };
        let mut conn = ServerConnection::new(config).unwrap();
        let mut req = Vec::new();
        let mut wire = [0u8; 4096];
        let mut plain = [0u8; 4096];
        while !req.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = sock.read(&mut wire).await.unwrap();
            if n == 0 {
                return;
            }
            let mut slice = &wire[..n];
            while !slice.is_empty() {
                conn.read_tls(&mut slice).unwrap();
                conn.process_new_packets().unwrap();
                while let Ok(k) = conn.reader().read(&mut plain) {
                    if k == 0 {
                        break;
                    }
                    req.extend_from_slice(&plain[..k]);
                }
            }
            let mut out = Vec::new();
            while conn.wants_write() {
                conn.write_tls(&mut out).unwrap();
            }
            if !out.is_empty() {
                sock.write_all(&out).await.unwrap();
            }
        }
        let body = chunked(&content_page(Page::Honest), 4000);
        conn.writer().write_all(&body).unwrap();
        conn.send_close_notify();
        let mut out = Vec::new();
        while conn.wants_write() {
            conn.write_tls(&mut out).unwrap();
        }
        sock.write_all(&out).await.unwrap();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "best-effort shutdown in test server"
        )]
        let _ = sock.shutdown().await;
    });

    let mut relay = RecordingRelay::connect(addr).await;
    let captured = fetch_over_relay(&mut relay, &stmt(), SID, &fake::roots())
        .await
        .expect("prover should succeed with OCSP stapling");
    let verified = tls12::verify(
        &relay.c2s,
        &relay.s2c,
        &captured.scalar,
        &stmt(),
        &fake::roots(),
        now_unix(),
    )
    .expect("verifier should accept 5-message OCSP-stapled TLS 1.2 handshake");
    assert_eq!(verified.page["regno"], ME);
}
