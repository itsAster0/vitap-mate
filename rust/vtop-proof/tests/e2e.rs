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
