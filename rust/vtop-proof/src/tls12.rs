//! Pure, deterministic TLS 1.2 (`P-256` + `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` + RFC 7627 EMS)
//! transcript verifier.
//!
//! # Egress trust assumption
//!
//! Because the prover generated `x` and therefore knows both `client_write_key` and
//! `server_write_key`, TLS record MACs alone do not prevent a MITM between the verifier and VTOP
//! from forging server records. Security relies on the verifier itself dialing VTOP directly over
//! a trusted egress network/DNS path and recording the raw TCP bytes verbatim.
//!
//! # Missing `close_notify`
//!
//! VTOP's Tomcat/proxy stack occasionally resets the TCP connection right after sending the final
//! HTTP chunk without emitting a TLS `close_notify` alert. Accepting an EOF without `close_notify`
//! is safe here because [`crate::http::frame`] strictly enforces that the decrypted server stream
//! contains exactly one complete HTTP/1.1 response (exact `Content-Length` or terminating
//! `0\r\n\r\n` chunk with zero trailing bytes), so a truncated response is still rejected.

use aes_gcm::{
    Aes128Gcm, KeyInit as AeadKeyInit, Nonce,
    aead::{Aead, Payload},
};
use hmac::{Hmac, KeyInit as MacKeyInit, Mac};
use p256::{PublicKey, SecretKey, ecdh::diffie_hellman, elliptic_curve::sec1::ToEncodedPoint};
use rustls_pki_types::{
    CertificateDer, ServerName, SignatureVerificationAlgorithm, TrustAnchor, UnixTime,
    pem::PemObject,
};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
#[cfg(not(target_arch = "wasm32"))]
use webpki::{
    ALL_VERIFICATION_ALGS, EndEntityCert, KeyUsage, anchor_from_trusted_cert, ring as webpki_ring,
};
#[cfg(target_arch = "wasm32")]
use webpki::{EndEntityCert, KeyUsage, anchor_from_trusted_cert};
use zeroize::Zeroizing;

use crate::{
    content::SECTIGO_DV_R36,
    error::{ProofError, ProofResult},
    protocol::{MAX_CLIENT_BYTES, MAX_SERVER_BYTES},
    statement::{Proven, Statement},
};

const CT_CHANGE_CIPHER_SPEC: u8 = 0x14;
const CT_ALERT: u8 = 0x15;
const CT_HANDSHAKE: u8 = 0x16;
const CT_APPLICATION_DATA: u8 = 0x17;

const TLS_1_0: u16 = 0x0301;
const TLS_1_2: u16 = 0x0303;
const MAX_RECORD_LEN: usize = 16_384 + 2_048;

const HS_CLIENT_HELLO: u8 = 0x01;
const HS_SERVER_HELLO: u8 = 0x02;
const HS_CERTIFICATE: u8 = 0x0b;
const HS_SERVER_KEY_EXCHANGE: u8 = 0x0c;
const HS_SERVER_HELLO_DONE: u8 = 0x0e;
const HS_CLIENT_KEY_EXCHANGE: u8 = 0x10;
const HS_FINISHED: u8 = 0x14;
const HS_CERTIFICATE_STATUS: u8 = 0x16;

const CIPHER_ECDHE_RSA_AES_128_GCM_SHA256: u16 = 0xC02F;
const EXT_STATUS_REQUEST: u16 = 0x0005;
const EXT_EXTENDED_MASTER_SECRET: u16 = 0x0017;
const EXT_SUPPORTED_VERSIONS: u16 = 0x002b;
const CURVE_TYPE_NAMED: u8 = 3;
const NAMED_CURVE_SECP256R1: u16 = 0x0017;

type HmacSha256 = Hmac<Sha256>;

fn hs_err(msg: impl Into<String>) -> ProofError {
    ProofError::TlsHandshake(msg.into())
}

fn rec_err(msg: impl Into<String>) -> ProofError {
    ProofError::TlsRecord(msg.into())
}

fn ensure_hs(ok: bool, msg: &str) -> ProofResult<()> {
    if ok { Ok(()) } else { Err(hs_err(msg)) }
}

/// Mozilla's bundled WebPKI trust anchors (for verifying real VTOP on the server or browser).
#[cfg(any(feature = "mozilla-roots", target_arch = "wasm32"))]
pub fn mozilla_anchors() -> &'static [TrustAnchor<'static>] {
    webpki_roots::TLS_SERVER_ROOTS
}

#[cfg(not(target_arch = "wasm32"))]
fn cert_verification_algs() -> &'static [&'static dyn SignatureVerificationAlgorithm] {
    ALL_VERIFICATION_ALGS
}

#[cfg(target_arch = "wasm32")]
fn cert_verification_algs() -> &'static [&'static dyn SignatureVerificationAlgorithm] {
    crate::pure_crypto::SIGNATURE_ALGORITHMS.all
}

#[cfg(not(target_arch = "wasm32"))]
fn ske_signature_alg(sig_scheme: u16) -> Option<&'static dyn SignatureVerificationAlgorithm> {
    match sig_scheme {
        0x0401 => Some(webpki_ring::RSA_PKCS1_2048_8192_SHA256),
        0x0501 => Some(webpki_ring::RSA_PKCS1_2048_8192_SHA384),
        0x0601 => Some(webpki_ring::RSA_PKCS1_2048_8192_SHA512),
        0x0804 => Some(webpki_ring::RSA_PSS_2048_8192_SHA256_LEGACY_KEY),
        0x0805 => Some(webpki_ring::RSA_PSS_2048_8192_SHA384_LEGACY_KEY),
        0x0806 => Some(webpki_ring::RSA_PSS_2048_8192_SHA512_LEGACY_KEY),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn ske_signature_alg(sig_scheme: u16) -> Option<&'static dyn SignatureVerificationAlgorithm> {
    crate::pure_crypto::ske_rsa_alg(sig_scheme)
}

/// Verifies from the recorded server-to-client handshake bytes that the server negotiated
/// TLS 1.2 with `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256`, no duplicate extensions, and RFC 7627
/// Extended Master Secret (EMS). Called by the prover immediately after the handshake finishes,
/// before transmitting the HTTP request or burning the VTOP session.
pub(crate) fn verify_server_hello_ems(s2c_wire: &[u8]) -> ProofResult<()> {
    let mut cur = Cursor::new(s2c_wire);
    let mut hs_bytes = Vec::new();
    while !cur.is_empty() {
        let content_type = cur.read_u8("record content type")?;
        let version = cur.read_u16("record version")?;
        if version != TLS_1_0 && version != TLS_1_2 {
            return Err(rec_err(format!("unsupported version 0x{version:04x}")));
        }
        let len = usize::from(cur.read_u16("record length")?);
        if len == 0 || len > MAX_RECORD_LEN {
            return Err(rec_err(format!("bad record length {len}")));
        }
        let payload = cur.read_exact(len, "record payload")?;
        if content_type != CT_HANDSHAKE {
            break;
        }
        hs_bytes.extend_from_slice(payload);
    }
    ensure_hs(!hs_bytes.is_empty(), "missing ServerHello handshake record")?;
    let mut hs_cur = Cursor::new(&hs_bytes);
    let msg_type = hs_cur.read_u8("ServerHello type")?;
    ensure_hs(
        msg_type == HS_SERVER_HELLO,
        "first server handshake message must be ServerHello",
    )?;
    let msg_len = hs_cur.read_u24("ServerHello length")?;
    let body = hs_cur.read_exact(msg_len, "ServerHello body")?;
    let _ = parse_server_hello(body)?;
    Ok(())
}

/// Converts DER-encoded trust root certificates into owned [`TrustAnchor`]s.
pub fn anchors_from_certs(roots: &[CertificateDer<'_>]) -> ProofResult<Vec<TrustAnchor<'static>>> {
    roots
        .iter()
        .map(|cert| {
            anchor_from_trusted_cert(cert)
                .map(|a| a.to_owned())
                .map_err(|e| ProofError::Certificate(format!("invalid trust root: {e}")))
        })
        .collect()
}

/// Verifies a recorded TLS 1.2 session using the revealed client ECDHE P-256 scalar,
/// trusting `roots` (DER-encoded root certificates) at `now`.
pub fn verify(
    transcript_c2s: &[u8],
    transcript_s2c: &[u8],
    scalar: &[u8; 32],
    statement: &Statement,
    roots: &[CertificateDer<'_>],
    now: UnixTime,
) -> ProofResult<Proven> {
    let anchors = anchors_from_certs(roots)?;
    verify_with_anchors(
        transcript_c2s,
        transcript_s2c,
        scalar,
        statement,
        &anchors,
        now,
    )
}

/// Same as [`verify`], accepting pre-parsed [`TrustAnchor`]s (e.g. `webpki_roots::TLS_SERVER_ROOTS`).
pub fn verify_with_anchors(
    transcript_c2s: &[u8],
    transcript_s2c: &[u8],
    scalar: &[u8; 32],
    statement: &Statement,
    anchors: &[TrustAnchor<'_>],
    now: UnixTime,
) -> ProofResult<Proven> {
    for (direction, len, max) in [
        ("client", transcript_c2s.len(), MAX_CLIENT_BYTES),
        ("server", transcript_s2c.len(), MAX_SERVER_BYTES),
    ] {
        if len > max {
            return Err(ProofError::Oversized {
                direction,
                len,
                max,
            });
        }
    }

    let c2s_records = parse_records(transcript_c2s)?;
    let s2c_records = parse_records(transcript_s2c)?;
    let (c2s_hs_bytes, c2s_fin_rec, c2s_app_recs) = split_direction(&c2s_records, "client")?;
    let (s2c_hs_bytes, s2c_fin_rec, s2c_app_recs) = split_direction(&s2c_records, "server")?;

    let c2s_msgs = parse_handshake_messages(&c2s_hs_bytes)?;
    let s2c_msgs = parse_handshake_messages(&s2c_hs_bytes)?;
    let [ch, cke] = c2s_msgs.as_slice() else {
        return Err(hs_err(format!(
            "expected 2 client handshake messages, got {}",
            c2s_msgs.len()
        )));
    };
    let (sh, cert_msg, cert_status, ske, shd) = match s2c_msgs.as_slice() {
        [sh, cert_msg, ske, shd] => (sh, cert_msg, None, ske, shd),
        [sh, cert_msg, cert_status, ske, shd] => (sh, cert_msg, Some(cert_status), ske, shd),
        other => {
            return Err(hs_err(format!(
                "expected 4 or 5 server handshake messages, got {}",
                other.len()
            )));
        }
    };
    ensure_hs(
        ch.msg_type == HS_CLIENT_HELLO && cke.msg_type == HS_CLIENT_KEY_EXCHANGE,
        "unexpected client handshake sequence",
    )?;
    ensure_hs(
        sh.msg_type == HS_SERVER_HELLO
            && cert_msg.msg_type == HS_CERTIFICATE
            && cert_status.is_none_or(|cs| cs.msg_type == HS_CERTIFICATE_STATUS)
            && ske.msg_type == HS_SERVER_KEY_EXCHANGE
            && shd.msg_type == HS_SERVER_HELLO_DONE
            && shd.body.is_empty(),
        "unexpected server handshake sequence",
    )?;

    let client_random = parse_client_hello(ch.body)?;
    let (server_random, sh_has_status_request) = parse_server_hello(sh.body)?;
    if let Some(cs) = cert_status {
        ensure_hs(
            sh_has_status_request,
            "unexpected CertificateStatus without status_request extension",
        )?;
        parse_certificate_status(cs.body)?;
    }

    let (leaf_der, mut intermediates) = parse_certificate(cert_msg.body)?;
    intermediates.push(
        CertificateDer::from_pem_slice(SECTIGO_DV_R36.as_bytes())
            .map_err(|e| ProofError::Certificate(format!("bad bundled intermediate PEM: {e}")))?,
    );
    let end_entity = EndEntityCert::try_from(&leaf_der)
        .map_err(|e| ProofError::Certificate(format!("invalid leaf certificate: {e}")))?;
    let server_name = ServerName::try_from(statement.host.as_str())
        .map_err(|_| ProofError::Certificate(format!("invalid server name: {}", statement.host)))?;
    end_entity
        .verify_for_usage(
            cert_verification_algs(),
            anchors,
            &intermediates,
            now,
            KeyUsage::server_auth(),
            None,
            None,
        )
        .map_err(|e| ProofError::Certificate(format!("chain verification failed: {e}")))?;
    end_entity
        .verify_is_valid_for_subject_name(&server_name)
        .map_err(|e| ProofError::Certificate(format!("hostname mismatch: {e}")))?;

    let server_pk =
        verify_server_key_exchange(ske.body, &end_entity, &client_random, &server_random)?;
    let x_recorded = parse_client_key_exchange(cke.body)?;

    // Scalar binding check: verify g^x == X_recorded in constant time.
    let secret = SecretKey::from_slice(scalar).map_err(|_| ProofError::ScalarMismatch)?;
    if !bool::from(
        secret
            .public_key()
            .to_encoded_point(false)
            .as_bytes()
            .ct_eq(x_recorded),
    ) {
        return Err(ProofError::ScalarMismatch);
    }

    // RFC 7627 Extended Master Secret + TLS 1.2 key expansion.
    let pms = Zeroizing::new(
        *diffie_hellman(secret.to_nonzero_scalar(), server_pk.as_affine()).raw_secret_bytes(),
    );
    let mut transcript = Sha256::new();
    transcript.update(ch.raw);
    for msg in &s2c_msgs {
        transcript.update(msg.raw);
    }
    transcript.update(cke.raw);
    let session_hash: [u8; 32] = transcript.clone().finalize().into();

    let master_secret =
        tls12_prf_sha256(pms.as_slice(), b"extended master secret", &session_hash, 48)?;
    let mut key_seed = [0u8; 64];
    key_seed[..32].copy_from_slice(&server_random);
    key_seed[32..].copy_from_slice(&client_random);
    let key_block = tls12_prf_sha256(&master_secret, b"key expansion", &key_seed, 40)?;

    let client_cipher = aead_from_slice(key_block.get(0..16), "client_write_key")?;
    let server_cipher = aead_from_slice(key_block.get(16..32), "server_write_key")?;
    let client_iv = Zeroizing::new(slice_to_iv(key_block.get(32..36), "client_write_iv")?);
    let server_iv = Zeroizing::new(slice_to_iv(key_block.get(36..40), "server_write_iv")?);

    // Verify encrypted Client Finished (seq 0) and Server Finished (seq 0).
    let client_fin = Zeroizing::new(decrypt_record(
        &client_cipher,
        &client_iv,
        0,
        CT_HANDSHAKE,
        c2s_fin_rec.payload,
        "client Finished",
    )?);
    let client_expected = tls12_prf_sha256(&master_secret, b"client finished", &session_hash, 12)?;
    verify_finished_msg(&client_fin, &client_expected, "client Finished")?;
    transcript.update(client_fin.as_slice());
    let hash_through_cfin: [u8; 32] = transcript.finalize().into();
    let server_fin = Zeroizing::new(decrypt_record(
        &server_cipher,
        &server_iv,
        0,
        CT_HANDSHAKE,
        s2c_fin_rec.payload,
        "server Finished",
    )?);
    let server_expected =
        tls12_prf_sha256(&master_secret, b"server finished", &hash_through_cfin, 12)?;
    verify_finished_msg(&server_fin, &server_expected, "server Finished")?;

    let client_app = decrypt_app_records(&client_cipher, &client_iv, c2s_app_recs, "client")?;
    let server_app = decrypt_app_records(&server_cipher, &server_iv, s2c_app_recs, "server")?;
    statement.check_plain(&client_app, &server_app)
}

#[derive(Clone, Copy)]
struct TlsRecord<'a> {
    content_type: u8,
    version: u16,
    payload: &'a [u8],
}

fn parse_records(input: &[u8]) -> ProofResult<Vec<TlsRecord<'_>>> {
    let mut cur = Cursor::new(input);
    let mut records = Vec::new();
    while !cur.is_empty() {
        let content_type = cur.read_u8("record content type")?;
        if !matches!(
            content_type,
            CT_CHANGE_CIPHER_SPEC | CT_ALERT | CT_HANDSHAKE | CT_APPLICATION_DATA
        ) {
            return Err(rec_err(format!(
                "unknown content type 0x{content_type:02x}"
            )));
        }
        let version = cur.read_u16("record version")?;
        if version != TLS_1_0 && version != TLS_1_2 {
            return Err(rec_err(format!("unsupported version 0x{version:04x}")));
        }
        let len = usize::from(cur.read_u16("record length")?);
        if len == 0 || len > MAX_RECORD_LEN {
            return Err(rec_err(format!("bad record length {len}")));
        }
        records.push(TlsRecord {
            content_type,
            version,
            payload: cur.read_exact(len, "record payload")?,
        });
    }
    Ok(records)
}

fn split_direction<'a>(
    records: &'a [TlsRecord<'a>],
    dir: &'static str,
) -> ProofResult<(Vec<u8>, TlsRecord<'a>, &'a [TlsRecord<'a>])> {
    let mut hs_bytes = Vec::new();
    let mut idx = 0usize;
    while let Some(rec) = records.get(idx).filter(|r| r.content_type == CT_HANDSHAKE) {
        hs_bytes.extend_from_slice(rec.payload);
        idx += 1;
    }
    ensure_hs(!hs_bytes.is_empty(), "missing handshake records")?;
    let ccs = records
        .get(idx)
        .ok_or_else(|| hs_err(format!("{dir} missing ChangeCipherSpec")))?;
    ensure_hs(
        ccs.content_type == CT_CHANGE_CIPHER_SPEC
            && ccs.payload == [0x01]
            && ccs.version == TLS_1_2,
        "invalid ChangeCipherSpec",
    )?;
    let finished = *records
        .get(idx + 1)
        .ok_or_else(|| hs_err(format!("{dir} missing encrypted Finished")))?;
    ensure_hs(
        finished.content_type == CT_HANDSHAKE && finished.version == TLS_1_2,
        "expected TLS 1.2 encrypted Finished after ChangeCipherSpec",
    )?;
    Ok((
        hs_bytes,
        finished,
        records.get(idx + 2..).unwrap_or_default(),
    ))
}

#[derive(Clone, Copy)]
struct HandshakeMsg<'a> {
    msg_type: u8,
    raw: &'a [u8],
    body: &'a [u8],
}

fn parse_handshake_messages(bytes: &[u8]) -> ProofResult<Vec<HandshakeMsg<'_>>> {
    let mut cur = Cursor::new(bytes);
    let mut out = Vec::new();
    while !cur.is_empty() {
        let start = cur.pos;
        let msg_type = cur.read_u8("handshake type")?;
        let len = cur.read_u24("handshake length")?;
        let body = cur.read_exact(len, "handshake body")?;
        let raw = bytes
            .get(start..cur.pos)
            .ok_or_else(|| hs_err("handshake slice out of bounds"))?;
        out.push(HandshakeMsg {
            msg_type,
            raw,
            body,
        });
    }
    Ok(out)
}

fn parse_client_hello(body: &[u8]) -> ProofResult<[u8; 32]> {
    let mut cur = Cursor::new(body);
    ensure_hs(
        cur.read_u16("CH version")? == TLS_1_2,
        "ClientHello must be TLS 1.2",
    )?;
    let random = cur.read_array::<32>("CH random")?;
    let sid_len = usize::from(cur.read_u8("CH sid_len")?);
    ensure_hs(sid_len <= 32, "ClientHello session_id too long")?;
    cur.skip(sid_len, "CH session_id")?;
    let cs_len = usize::from(cur.read_u16("CH cipher_suites len")?);
    ensure_hs(
        cs_len >= 2 && cs_len.is_multiple_of(2),
        "bad ClientHello cipher_suites",
    )?;
    cur.skip(cs_len, "CH cipher_suites")?;
    let comp_len = usize::from(cur.read_u8("CH comp_len")?);
    ensure_hs(comp_len > 0, "empty ClientHello compression")?;
    cur.skip(comp_len, "CH compression")?;
    ensure_hs(
        parse_extensions(&mut cur, false)?.ems,
        "ClientHello missing EMS",
    )?;
    cur.expect_empty("ClientHello")?;
    Ok(random)
}

fn parse_server_hello(body: &[u8]) -> ProofResult<([u8; 32], bool)> {
    let mut cur = Cursor::new(body);
    ensure_hs(
        cur.read_u16("SH version")? == TLS_1_2,
        "ServerHello must be TLS 1.2",
    )?;
    let random = cur.read_array::<32>("SH random")?;
    let sid_len = usize::from(cur.read_u8("SH sid_len")?);
    ensure_hs(sid_len <= 32, "ServerHello session_id too long")?;
    cur.skip(sid_len, "SH session_id")?;
    ensure_hs(
        cur.read_u16("SH cipher")? == CIPHER_ECDHE_RSA_AES_128_GCM_SHA256,
        "ServerHello cipher must be 0xC02F",
    )?;
    ensure_hs(
        cur.read_u8("SH comp")? == 0,
        "ServerHello compression must be 0",
    )?;
    let exts = parse_extensions(&mut cur, true)?;
    ensure_hs(exts.ems, "ServerHello missing EMS")?;
    cur.expect_empty("ServerHello")?;
    Ok((random, exts.status_request))
}

struct ParsedExtensions {
    ems: bool,
    status_request: bool,
}

fn parse_extensions(
    cur: &mut Cursor<'_>,
    reject_supported_versions: bool,
) -> ProofResult<ParsedExtensions> {
    let total = usize::from(cur.read_u16("extensions length")?);
    let mut ext_cur = Cursor::new(cur.read_exact(total, "extensions")?);
    let mut seen = std::collections::BTreeSet::new();
    let mut ems = false;
    let mut status_request = false;
    while !ext_cur.is_empty() {
        let ext_type = ext_cur.read_u16("extension type")?;
        if !seen.insert(ext_type) {
            return Err(hs_err(format!("duplicate TLS extension 0x{ext_type:04x}")));
        }
        let ext_len = usize::from(ext_cur.read_u16("extension length")?);
        let ext_data = ext_cur.read_exact(ext_len, "extension data")?;
        if ext_type == EXT_EXTENDED_MASTER_SECRET {
            ensure_hs(ext_data.is_empty(), "EMS extension must be empty")?;
            ems = true;
        } else if ext_type == EXT_STATUS_REQUEST {
            if reject_supported_versions {
                ensure_hs(
                    ext_data.is_empty(),
                    "ServerHello status_request extension must be empty",
                )?;
            }
            status_request = true;
        } else if reject_supported_versions && ext_type == EXT_SUPPORTED_VERSIONS {
            return Err(hs_err("ServerHello must not negotiate TLS 1.3"));
        }
    }
    Ok(ParsedExtensions {
        ems,
        status_request,
    })
}

/// Validates an RFC 6066 §8 `CertificateStatus` (OCSP stapling) message body.
fn parse_certificate_status(body: &[u8]) -> ProofResult<()> {
    let mut cur = Cursor::new(body);
    let status_type = cur.read_u8("CertificateStatus type")?;
    ensure_hs(status_type == 0x01, "unsupported CertificateStatus type")?;
    let resp_len = cur.read_u24("OCSP response length")?;
    ensure_hs(resp_len > 0, "empty OCSP response")?;
    cur.skip(resp_len, "OCSP response")?;
    cur.expect_empty("CertificateStatus")?;
    Ok(())
}

fn parse_certificate(body: &[u8]) -> ProofResult<(CertificateDer<'_>, Vec<CertificateDer<'_>>)> {
    let mut cur = Cursor::new(body);
    let list_len = cur.read_u24("Certificate list length")?;
    let mut list_cur = Cursor::new(cur.read_exact(list_len, "Certificate list")?);
    cur.expect_empty("Certificate")?;
    let mut certs = Vec::new();
    while !list_cur.is_empty() {
        let len = list_cur.read_u24("cert entry length")?;
        if len == 0 {
            return Err(ProofError::Certificate("empty certificate entry".into()));
        }
        certs.push(CertificateDer::from(
            list_cur.read_exact(len, "cert entry")?,
        ));
    }
    let mut iter = certs.into_iter();
    let leaf = iter
        .next()
        .ok_or_else(|| ProofError::Certificate("empty certificate chain".into()))?;
    Ok((leaf, iter.collect()))
}

fn verify_server_key_exchange(
    body: &[u8],
    end_entity: &EndEntityCert<'_>,
    client_random: &[u8; 32],
    server_random: &[u8; 32],
) -> ProofResult<PublicKey> {
    let mut cur = Cursor::new(body);
    let ec_start = cur.pos;
    ensure_hs(
        cur.read_u8("SKE curve_type")? == CURVE_TYPE_NAMED
            && cur.read_u16("SKE named_curve")? == NAMED_CURVE_SECP256R1
            && cur.read_u8("SKE point_len")? == 65,
        "ServerKeyExchange must use named P-256 uncompressed point",
    )?;
    let point = cur.read_exact(65, "SKE point")?;
    ensure_hs(
        point.first() == Some(&0x04),
        "SKE point must be uncompressed",
    )?;
    let ec_params = body
        .get(ec_start..cur.pos)
        .ok_or_else(|| hs_err("ec_params slice out of bounds"))?;

    let sig_scheme = cur.read_u16("SKE sig_scheme")?;
    let sig_len = usize::from(cur.read_u16("SKE sig_len")?);
    let signature = cur.read_exact(sig_len, "SKE signature")?;
    cur.expect_empty("ServerKeyExchange")?;

    let alg = ske_signature_alg(sig_scheme).ok_or_else(|| {
        ProofError::Certificate(format!(
            "unsupported SKE signature scheme 0x{sig_scheme:04x}"
        ))
    })?;
    let mut signed_msg = Vec::with_capacity(64 + ec_params.len());
    signed_msg.extend_from_slice(client_random);
    signed_msg.extend_from_slice(server_random);
    signed_msg.extend_from_slice(ec_params);
    end_entity
        .verify_signature(alg, &signed_msg, signature)
        .map_err(|e| ProofError::Certificate(format!("SKE signature invalid: {e}")))?;
    PublicKey::from_sec1_bytes(point).map_err(|_| hs_err("invalid P-256 SKE point"))
}

fn parse_client_key_exchange(body: &[u8]) -> ProofResult<&[u8]> {
    let mut cur = Cursor::new(body);
    ensure_hs(
        cur.read_u8("CKE point_len")? == 65,
        "CKE point must be 65 bytes",
    )?;
    let point = cur.read_exact(65, "CKE point")?;
    ensure_hs(
        point.first() == Some(&0x04),
        "CKE point must be uncompressed",
    )?;
    cur.expect_empty("ClientKeyExchange")?;
    Ok(point)
}

fn tls12_prf_sha256(
    secret: &[u8],
    label: &[u8],
    seed: &[u8],
    out_len: usize,
) -> ProofResult<Zeroizing<Vec<u8>>> {
    let mut label_seed = Vec::with_capacity(label.len() + seed.len());
    label_seed.extend_from_slice(label);
    label_seed.extend_from_slice(seed);
    let mut out = Zeroizing::new(Vec::with_capacity(out_len));
    let mut a = hmac_sha256(secret, &[&label_seed])?;
    while out.len() < out_len {
        let block = hmac_sha256(secret, &[a.as_slice(), &label_seed])?;
        if let Some(chunk) = block.get(..(out_len - out.len()).min(block.len())) {
            out.extend_from_slice(chunk);
        }
        a = hmac_sha256(secret, &[a.as_slice()])?;
    }
    Ok(out)
}

fn hmac_sha256(key: &[u8], chunks: &[&[u8]]) -> ProofResult<Zeroizing<[u8; 32]>> {
    let mut mac = <HmacSha256 as MacKeyInit>::new_from_slice(key)
        .map_err(|_| ProofError::DecryptFailed("hmac key"))?;
    for chunk in chunks {
        mac.update(chunk);
    }
    Ok(Zeroizing::new(mac.finalize().into_bytes().into()))
}

fn aead_from_slice(slice: Option<&[u8]>, label: &'static str) -> ProofResult<Aes128Gcm> {
    let key = slice.ok_or(ProofError::DecryptFailed(label))?;
    <Aes128Gcm as AeadKeyInit>::new_from_slice(key).map_err(|_| ProofError::DecryptFailed(label))
}

fn slice_to_iv(slice: Option<&[u8]>, label: &'static str) -> ProofResult<[u8; 4]> {
    let iv = slice.ok_or(ProofError::DecryptFailed(label))?;
    <[u8; 4]>::try_from(iv).map_err(|_| ProofError::DecryptFailed(label))
}

fn decrypt_record(
    cipher: &Aes128Gcm,
    implicit_iv: &[u8; 4],
    seq: u64,
    content_type: u8,
    payload: &[u8],
    stage: &'static str,
) -> ProofResult<Vec<u8>> {
    let explicit_nonce = payload.get(..8).ok_or(ProofError::DecryptFailed(stage))?;
    let ciphertext = payload.get(8..).ok_or(ProofError::DecryptFailed(stage))?;
    let pt_len = ciphertext
        .len()
        .checked_sub(16)
        .and_then(|n| u16::try_from(n).ok())
        .ok_or(ProofError::DecryptFailed(stage))?;
    let mut nonce = [0u8; 12];
    nonce[..4].copy_from_slice(implicit_iv);
    nonce[4..].copy_from_slice(explicit_nonce);
    let mut aad = [0u8; 13];
    aad[..8].copy_from_slice(&seq.to_be_bytes());
    aad[8] = content_type;
    aad[9..11].copy_from_slice(&TLS_1_2.to_be_bytes());
    aad[11..13].copy_from_slice(&pt_len.to_be_bytes());
    cipher
        .decrypt(
            &Nonce::from(nonce),
            Payload {
                msg: ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| ProofError::DecryptFailed(stage))
}

fn verify_finished_msg(decrypted: &[u8], expected: &[u8], stage: &'static str) -> ProofResult<()> {
    let verify_data = decrypted
        .get(4..16)
        .filter(|_| decrypted.len() == 16 && decrypted.get(..4) == Some(&[HS_FINISHED, 0, 0, 12]))
        .ok_or(ProofError::DecryptFailed(stage))?;
    if !bool::from(verify_data.ct_eq(expected)) {
        return Err(ProofError::DecryptFailed(stage));
    }
    Ok(())
}

fn decrypt_app_records(
    cipher: &Aes128Gcm,
    implicit_iv: &[u8; 4],
    records: &[TlsRecord<'_>],
    dir: &'static str,
) -> ProofResult<Zeroizing<Vec<u8>>> {
    let mut seq = 1u64;
    let mut closed = false;
    let mut app_data = Zeroizing::new(Vec::new());
    for rec in records {
        if closed {
            return Err(rec_err(format!(
                "{dir} sent trailing record after close_notify"
            )));
        }
        if rec.version != TLS_1_2 {
            return Err(rec_err(format!(
                "{dir} sent non-TLS-1.2 record 0x{:04x}",
                rec.version
            )));
        }
        match rec.content_type {
            CT_APPLICATION_DATA => {
                let pt = Zeroizing::new(decrypt_record(
                    cipher,
                    implicit_iv,
                    seq,
                    CT_APPLICATION_DATA,
                    rec.payload,
                    dir,
                )?);
                app_data.extend_from_slice(&pt);
            }
            CT_ALERT => {
                let pt = Zeroizing::new(decrypt_record(
                    cipher,
                    implicit_iv,
                    seq,
                    CT_ALERT,
                    rec.payload,
                    dir,
                )?);
                if pt.as_slice() != [0x01, 0x00] {
                    return Err(rec_err(format!("{dir} sent unexpected TLS alert {pt:?}")));
                }
                closed = true;
            }
            other => {
                return Err(rec_err(format!(
                    "{dir} sent unexpected record type 0x{other:02x} after Finished"
                )));
            }
        }
        seq = seq.checked_add(1).ok_or_else(|| rec_err("seq overflow"))?;
    }
    // Note: an EOF without `close_notify` is accepted because `http::frame` strictly enforces
    // exact `Content-Length` or terminating `0\r\n\r\n` chunk framing with zero trailing bytes.
    Ok(app_data)
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    fn is_empty(&self) -> bool {
        self.pos >= self.bytes.len()
    }
    fn expect_empty(&self, what: &str) -> ProofResult<()> {
        ensure_hs(self.is_empty(), &format!("trailing bytes in {what}"))
    }
    fn read_exact(&mut self, len: usize, what: &str) -> ProofResult<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| rec_err(format!("overflow reading {what}")))?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| rec_err(format!("truncated {what}")))?;
        self.pos = end;
        Ok(slice)
    }
    fn skip(&mut self, len: usize, what: &str) -> ProofResult<()> {
        let _ = self.read_exact(len, what)?;
        Ok(())
    }
    fn read_u8(&mut self, what: &str) -> ProofResult<u8> {
        self.read_exact(1, what)?
            .first()
            .copied()
            .ok_or_else(|| rec_err(format!("truncated {what}")))
    }
    fn read_u16(&mut self, what: &str) -> ProofResult<u16> {
        Ok(u16::from_be_bytes(self.read_array::<2>(what)?))
    }
    fn read_u24(&mut self, what: &str) -> ProofResult<usize> {
        let b = self.read_array::<3>(what)?;
        Ok(usize::from(b[0]) << 16 | usize::from(b[1]) << 8 | usize::from(b[2]))
    }
    fn read_array<const N: usize>(&mut self, what: &str) -> ProofResult<[u8; N]> {
        <[u8; N]>::try_from(self.read_exact(N, what)?)
            .map_err(|_| rec_err(format!("truncated {what}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_server_hello_record(extensions: &[u8]) -> Vec<u8> {
        let mut sh = Vec::new();
        sh.extend_from_slice(&TLS_1_2.to_be_bytes());
        sh.extend_from_slice(&[0x11u8; 32]); // server_random
        sh.push(0); // session_id len
        sh.extend_from_slice(&CIPHER_ECDHE_RSA_AES_128_GCM_SHA256.to_be_bytes());
        sh.push(0); // compression
        sh.extend_from_slice(&(extensions.len() as u16).to_be_bytes());
        sh.extend_from_slice(extensions);

        let mut hs = Vec::with_capacity(4 + sh.len());
        hs.push(HS_SERVER_HELLO);
        hs.push(0);
        hs.push(((sh.len() >> 8) & 0xff) as u8);
        hs.push((sh.len() & 0xff) as u8);
        hs.extend_from_slice(&sh);

        let mut rec = Vec::with_capacity(5 + hs.len());
        rec.push(CT_HANDSHAKE);
        rec.extend_from_slice(&TLS_1_2.to_be_bytes());
        rec.extend_from_slice(&(hs.len() as u16).to_be_bytes());
        rec.extend_from_slice(&hs);
        rec
    }

    #[test]
    fn verify_server_hello_ems_accepts_ems_and_rejects_missing_or_duplicate() {
        let with_ems = build_server_hello_record(&[0x00, 0x17, 0x00, 0x00]);
        assert!(verify_server_hello_ems(&with_ems).is_ok());

        let without_ems = build_server_hello_record(&[]);
        let err = verify_server_hello_ems(&without_ems).unwrap_err();
        assert!(err.to_string().contains("EMS"), "{err}");

        let dup_ems = build_server_hello_record(&[0x00, 0x17, 0x00, 0x00, 0x00, 0x17, 0x00, 0x00]);
        let err = verify_server_hello_ems(&dup_ems).unwrap_err();
        assert!(err.to_string().contains("duplicate"), "{err}");
    }
}
