//! Phone prover: drives a pinned TLS 1.2 (`P-256` + `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` +
//! EMS, resumption disabled) `rustls::ClientConnection` over a [`RelayTransport`], capturing
//! the ephemeral P-256 ECDHE secret scalar without any `unsafe` code or Tokio dependency.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    fmt,
    future::Future,
    io::{Read, Write},
    sync::{Arc, Mutex, PoisonError},
};

use p256::{PublicKey, SecretKey, ecdh::diffie_hellman, elliptic_curve::sec1::ToEncodedPoint};
#[cfg(not(target_arch = "wasm32"))]
use rustls::crypto::ring;
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, NamedGroup, SignatureScheme,
    client::{
        Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{
        ActiveKeyExchange, CryptoProvider, SharedSecret, SupportedKxGroup,
        WebPkiSupportedAlgorithms, verify_tls12_signature,
    },
    pki_types::{CertificateDer, ServerName, TrustAnchor, UnixTime, pem::PemObject},
};
use webpki::{EndEntityCert, KeyUsage, anchor_from_trusted_cert};
use zeroize::Zeroizing;

use crate::{
    content::SECTIGO_DV_R36,
    error::{ProofError, ProofResult},
    pattern,
    protocol::MAX_SERVER_BYTES,
    statement::{Proven, Statement},
    tls12,
};

/// Maximum rejection-sampling iterations for P-256 scalar generation.
const MAX_KEYGEN_ATTEMPTS: usize = 16;
/// Maximum consecutive empty binary chunks accepted from the relay before aborting.
const MAX_EMPTY_CHUNKS: usize = 16;

/// Certificate verifier that trusts only `anchors` (the phone's OS trust roots or test roots)
/// and supplies the bundled Sectigo certificate strictly as an **intermediate** (matching
/// [`tls12::verify_with_anchors`]), never as a trust anchor.
#[derive(Debug)]
struct IntermediateCertVerifier {
    anchors: Vec<TrustAnchor<'static>>,
    bundled_intermediate: CertificateDer<'static>,
    signature_algs: WebPkiSupportedAlgorithms,
}

impl IntermediateCertVerifier {
    fn new(
        roots: &[CertificateDer<'_>],
        signature_algs: WebPkiSupportedAlgorithms,
    ) -> ProofResult<Self> {
        // Skip unparsable legacy entries from a device's system CA store while strictly
        // validating the bundled Sectigo intermediate below. On wasm32 (browser/PWA), empty
        // `roots` falls back to Mozilla's bundled WebPKI trust anchors.
        #[cfg(target_arch = "wasm32")]
        let anchors: Vec<TrustAnchor<'static>> = if roots.is_empty() {
            webpki_roots::TLS_SERVER_ROOTS.to_vec()
        } else {
            roots
                .iter()
                .filter_map(|cert| anchor_from_trusted_cert(cert).ok().map(|a| a.to_owned()))
                .collect()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let anchors: Vec<TrustAnchor<'static>> = roots
            .iter()
            .filter_map(|cert| anchor_from_trusted_cert(cert).ok().map(|a| a.to_owned()))
            .collect();
        let bundled_intermediate = CertificateDer::from_pem_slice(SECTIGO_DV_R36.as_bytes())
            .map_err(|e| ProofError::Certificate(format!("bad bundled intermediate PEM: {e}")))?;
        Ok(Self {
            anchors,
            bundled_intermediate,
            signature_algs,
        })
    }
}

impl ServerCertVerifier for IntermediateCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let cert = EndEntityCert::try_from(end_entity).map_err(|_| {
            rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
        })?;
        let mut all_intermediates = Vec::with_capacity(intermediates.len() + 1);
        all_intermediates.extend(intermediates.iter().cloned());
        all_intermediates.push(self.bundled_intermediate.clone());
        cert.verify_for_usage(
            self.signature_algs.all,
            &self.anchors,
            &all_intermediates,
            now,
            KeyUsage::server_auth(),
            None,
            None,
        )
        .map_err(|_| rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer))?;
        cert.verify_is_valid_for_subject_name(server_name)
            .map_err(|_| {
                rustls::Error::InvalidCertificate(rustls::CertificateError::NotValidForName)
            })?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.signature_algs)
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::InvalidMessage(
            rustls::InvalidMessage::UnknownProtocolVersion,
        ))
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.signature_algs.supported_schemes()
    }
}

type ScalarSlot = Arc<Mutex<Option<Zeroizing<[u8; 32]>>>>;

thread_local! {
    static ACTIVE_SLOT: RefCell<Option<ScalarSlot>> = const { RefCell::new(None) };
}

struct CaptureGuard {
    previous: Option<ScalarSlot>,
}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        ACTIVE_SLOT.with(|cell| {
            *cell.borrow_mut() = self.previous.take();
        });
    }
}

/// Arms the thread-local scalar capture slot for the duration of a synchronous `rustls` call.
fn with_capture<T>(slot: &ScalarSlot, f: impl FnOnce() -> T) -> T {
    let previous = ACTIVE_SLOT.with(|cell| cell.borrow_mut().replace(Arc::clone(slot)));
    let _guard = CaptureGuard { previous };
    f()
}

/// P-256 (`secp256r1`) key exchange group backed by `p256` + `getrandom` that records the
/// ephemeral 32-byte scalar into the armed [`ScalarSlot`].
#[derive(Debug)]
struct CaptureP256;

static CAPTURE_P256: CaptureP256 = CaptureP256;

struct ActiveP256 {
    secret: SecretKey,
    pub_key: Vec<u8>,
}

impl SupportedKxGroup for CaptureP256 {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, rustls::Error> {
        let mut raw = Zeroizing::new([0u8; 32]);
        let mut secret = None;
        for _ in 0..MAX_KEYGEN_ATTEMPTS {
            getrandom::fill(&mut *raw).map_err(|e| {
                rustls::Error::General(format!("OS randomness failed for P-256 keygen: {e}"))
            })?;
            if let Ok(sk) = SecretKey::from_slice(&*raw) {
                secret = Some(sk);
                break;
            }
        }
        let secret = secret.ok_or_else(|| {
            rustls::Error::General("P-256 keygen failed after repeated attempts".into())
        })?;
        let pub_key = secret
            .public_key()
            .to_encoded_point(false)
            .as_bytes()
            .to_vec();

        let stored = ACTIVE_SLOT.with(|cell| {
            let borrow = cell.borrow();
            let Some(slot) = borrow.as_ref() else {
                return false;
            };
            let mut guard = slot.lock().unwrap_or_else(PoisonError::into_inner);
            *guard = Some(raw);
            true
        });
        if !stored {
            return Err(rustls::Error::General(
                "CaptureP256 scalar capture slot was not armed".into(),
            ));
        }

        Ok(Box::new(ActiveP256 { secret, pub_key }))
    }

    fn ffdhe_group(&self) -> Option<rustls::ffdhe_groups::FfdheGroup<'static>> {
        None
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::secp256r1
    }
}

impl ActiveKeyExchange for ActiveP256 {
    fn complete(self: Box<Self>, peer_pub_key: &[u8]) -> Result<SharedSecret, rustls::Error> {
        let peer_pk = PublicKey::from_sec1_bytes(peer_pub_key)
            .map_err(|_| rustls::Error::InvalidMessage(rustls::InvalidMessage::InvalidKeyUpdate))?;
        let shared = diffie_hellman(self.secret.to_nonzero_scalar(), peer_pk.as_affine());
        Ok(SharedSecret::from(shared.raw_secret_bytes().as_slice()))
    }

    fn pub_key(&self) -> &[u8] {
        &self.pub_key
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::secp256r1
    }
}

/// Async byte relay between the client and VTOP (typically a WebSocket carrying raw TLS records).
#[cfg(not(target_arch = "wasm32"))]
pub trait RelayTransport {
    fn send_bytes(&mut self, bytes: &[u8]) -> impl Future<Output = ProofResult<()>> + Send;
    fn recv_bytes(&mut self) -> impl Future<Output = ProofResult<Option<Vec<u8>>>> + Send;
}

/// Async byte relay between the browser client and VTOP (single-threaded wasm32, so `!Send` JS
/// futures are accepted).
#[cfg(target_arch = "wasm32")]
pub trait RelayTransport {
    fn send_bytes(&mut self, bytes: &[u8]) -> impl Future<Output = ProofResult<()>>;
    fn recv_bytes(&mut self) -> impl Future<Output = ProofResult<Option<Vec<u8>>>>;
}

/// Result of a locally-verified `/vtop/content` fetch over the relay, ready to burn the VTOP
/// session and reveal [`Self::scalar`].
pub struct CapturedProof {
    pub scalar: Zeroizing<[u8; 32]>,
    pub proven: Proven,
}

impl fmt::Debug for CapturedProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CapturedProof")
            .field("scalar", &"<redacted>")
            .field("proven", &self.proven)
            .finish()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn default_prover_provider() -> CryptoProvider {
    let mut provider = ring::default_provider();
    provider.cipher_suites = vec![ring::cipher_suite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256];
    provider.kx_groups = vec![&CAPTURE_P256];
    provider
}

#[cfg(target_arch = "wasm32")]
fn default_prover_provider() -> CryptoProvider {
    let mut provider = crate::pure_crypto::provider();
    provider.kx_groups = vec![&CAPTURE_P256];
    provider
}

/// Fetches `/vtop/content` over `relay` using pinned TLS 1.2 (`P-256` +
/// `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` + EMS), verifies `statement` locally over the
/// plaintext request and response, and returns the captured ephemeral ECDHE scalar.
///
/// On `wasm32`, passing an empty `roots` slice falls back to Mozilla's bundled WebPKI roots while
/// still supplying `SECTIGO_DV_R36` strictly as an intermediate.
///
/// If VTOP returns 302/error or the page fails `statement.check_plain`, this returns an error
/// without handing back the scalar, so the caller does not burn a live VTOP session unnecessarily.
pub async fn fetch_over_relay<R: RelayTransport>(
    relay: &mut R,
    statement: &Statement,
    jsessionid: &str,
    roots: &[CertificateDer<'_>],
) -> ProofResult<CapturedProof> {
    fetch_over_relay_with_provider(
        relay,
        statement,
        jsessionid,
        roots,
        default_prover_provider(),
    )
    .await
}

async fn fetch_over_relay_with_provider<R: RelayTransport>(
    relay: &mut R,
    statement: &Statement,
    jsessionid: &str,
    roots: &[CertificateDer<'_>],
    provider: CryptoProvider,
) -> ProofResult<CapturedProof> {
    let values: BTreeMap<&str, &str> = [("JSESSIONID", jsessionid)].into();
    let request_bytes = Zeroizing::new(statement.render(&values)?);
    let req_match = pattern::match_plain(&request_bytes, &statement.request)
        .map_err(|e| ProofError::Statement(format!("request: {e}")))?;
    if req_match.end != request_bytes.len() {
        return Err(ProofError::Statement(
            "request has bytes after the pattern".into(),
        ));
    }

    let verifier =
        IntermediateCertVerifier::new(roots, provider.signature_verification_algorithms)?;

    #[cfg(not(target_arch = "wasm32"))]
    let config_builder = ClientConfig::builder_with_provider(Arc::new(provider));
    #[cfg(target_arch = "wasm32")]
    let config_builder = ClientConfig::builder_with_details(
        Arc::new(provider),
        Arc::new(crate::pure_crypto::WasmTimeProvider),
    );
    let mut config = config_builder
        .with_protocol_versions(&[&rustls::version::TLS12])
        .map_err(|e| ProofError::Prover(format!("TLS 1.2 config error: {e}")))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    config.resumption = Resumption::disabled();

    let server_name = ServerName::try_from(statement.host.as_str())
        .map_err(|_| ProofError::Certificate(format!("invalid host: {}", statement.host)))?
        .to_owned();

    let slot: ScalarSlot = Arc::new(Mutex::new(None));
    let mut conn = with_capture(&slot, || {
        ClientConnection::new(Arc::new(config), server_name)
    })
    .map_err(|e| ProofError::Prover(format!("TLS client init failed: {e}")))?;

    // 1. Complete the TLS 1.2 handshake and verify EMS was negotiated before sending any cookie.
    flush_tls(&mut conn, relay).await?;
    let mut s2c_hs_wire = Vec::new();
    let mut empty_chunks = 0usize;
    while conn.is_handshaking() {
        let Some(chunk) = relay.recv_bytes().await? else {
            return Err(ProofError::Prover(
                "relay closed during TLS handshake".into(),
            ));
        };
        if chunk.is_empty() {
            empty_chunks += 1;
            if empty_chunks > MAX_EMPTY_CHUNKS {
                return Err(ProofError::Prover(
                    "too many empty relay chunks during TLS handshake".into(),
                ));
            }
            continue;
        }
        empty_chunks = 0;
        if s2c_hs_wire.len().saturating_add(chunk.len()) > MAX_SERVER_BYTES {
            return Err(ProofError::Oversized {
                direction: "server",
                len: s2c_hs_wire.len().saturating_add(chunk.len()),
                max: MAX_SERVER_BYTES,
            });
        }
        s2c_hs_wire.extend_from_slice(&chunk);
        let mut response_discard = Vec::new();
        let peer_closed = feed_tls(&mut conn, &slot, &chunk, &mut response_discard)?;
        if !response_discard.is_empty() {
            return Err(ProofError::Prover(
                "unexpected coalesced plaintext during TLS handshake".into(),
            ));
        }
        if peer_closed {
            return Err(ProofError::Prover(
                "peer closed connection during TLS handshake".into(),
            ));
        }
        flush_tls(&mut conn, relay).await?;
    }
    tls12::verify_server_hello_ems(&s2c_hs_wire)?;

    // 2. Send the exact HTTP request.
    conn.writer()
        .write_all(&request_bytes)
        .map_err(|e| ProofError::Prover(format!("TLS write failed: {e}")))?;
    flush_tls(&mut conn, relay).await?;

    // 3. Read the full HTTP response until close_notify or EOF.
    let mut response_bytes = Vec::new();
    let mut peer_closed = drain_plaintext(&mut conn, &mut response_bytes)?;
    empty_chunks = 0;
    while !peer_closed {
        let Some(chunk) = relay.recv_bytes().await? else {
            break;
        };
        if chunk.is_empty() {
            empty_chunks += 1;
            if empty_chunks > MAX_EMPTY_CHUNKS {
                return Err(ProofError::Prover(
                    "too many empty relay chunks during response".into(),
                ));
            }
            continue;
        }
        empty_chunks = 0;
        peer_closed = feed_tls(&mut conn, &slot, &chunk, &mut response_bytes)?;
        if conn.wants_write() {
            flush_tls(&mut conn, relay).await?;
        }
    }

    // 4. Send close_notify cleanly.
    conn.send_close_notify();
    flush_tls(&mut conn, relay).await?;

    // 5. Verify the statement locally before returning the scalar.
    let proven = statement.check_plain(&request_bytes, &response_bytes)?;
    let scalar = slot
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .ok_or_else(|| ProofError::Prover("ECDHE scalar was not captured".into()))?;

    Ok(CapturedProof { scalar, proven })
}

async fn flush_tls<R: RelayTransport>(
    conn: &mut ClientConnection,
    relay: &mut R,
) -> ProofResult<()> {
    let mut out = Vec::new();
    while conn.wants_write() {
        conn.write_tls(&mut out)
            .map_err(|e| ProofError::Prover(format!("TLS write_tls failed: {e}")))?;
    }
    if !out.is_empty() {
        relay.send_bytes(&out).await?;
    }
    Ok(())
}

fn feed_tls(
    conn: &mut ClientConnection,
    slot: &ScalarSlot,
    chunk: &[u8],
    plaintext_out: &mut Vec<u8>,
) -> ProofResult<bool> {
    let mut slice = chunk;
    let mut peer_closed = false;
    while !slice.is_empty() {
        let n = conn
            .read_tls(&mut slice)
            .map_err(|e| ProofError::Prover(format!("TLS read_tls failed: {e}")))?;
        if n == 0 {
            return Err(ProofError::Prover("TLS reader made no progress".into()));
        }
        let state = with_capture(slot, || conn.process_new_packets())
            .map_err(|e| ProofError::Prover(format!("TLS protocol error: {e}")))?;
        if state.plaintext_bytes_to_read() > 0 && drain_plaintext(conn, plaintext_out)? {
            peer_closed = true;
        }
        if state.peer_has_closed() {
            peer_closed = true;
        }
    }
    Ok(peer_closed)
}

fn drain_plaintext(conn: &mut ClientConnection, out: &mut Vec<u8>) -> ProofResult<bool> {
    let mut buf = [0u8; 4096];
    loop {
        match conn.reader().read(&mut buf) {
            Ok(0) => return Ok(true),
            Ok(n) => {
                if out.len().saturating_add(n) > MAX_SERVER_BYTES {
                    return Err(ProofError::Oversized {
                        direction: "server",
                        len: out.len().saturating_add(n),
                        max: MAX_SERVER_BYTES,
                    });
                }
                if let Some(chunk) = buf.get(..n) {
                    out.extend_from_slice(chunk);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(true),
            Err(e) => return Err(ProofError::Prover(format!("TLS read failed: {e}"))),
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::{
        collections::VecDeque,
        io::{Read, Write},
        sync::Arc,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    use rustls::{
        ServerConfig, ServerConnection,
        crypto::ring,
        pki_types::{CertificateDer, PrivateKeyDer, UnixTime},
    };

    use super::*;
    use crate::content::{Content, binding};

    struct InMemoryTlsServerRelay {
        server: ServerConnection,
        req_plain: Vec<u8>,
        responded: bool,
        to_client: VecDeque<Vec<u8>>,
        c2s: Vec<u8>,
        s2c: Vec<u8>,
        sid: &'static str,
        regno: &'static str,
    }

    impl InMemoryTlsServerRelay {
        fn new(sid: &'static str, regno: &'static str) -> Self {
            let mut provider = ring::default_provider();
            provider.cipher_suites =
                vec![ring::cipher_suite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256];
            provider.kx_groups = vec![ring::kx_group::SECP256R1];
            let config = Arc::new(
                ServerConfig::builder_with_provider(Arc::new(provider))
                    .with_protocol_versions(&[&rustls::version::TLS12])
                    .unwrap()
                    .with_no_client_auth()
                    .with_single_cert(
                        vec![CertificateDer::from(
                            include_bytes!("../assets/fake/server.der").to_vec(),
                        )],
                        PrivateKeyDer::Pkcs8(
                            include_bytes!("../assets/fake/server-key.der")
                                .to_vec()
                                .into(),
                        ),
                    )
                    .unwrap(),
            );
            Self {
                server: ServerConnection::new(config).unwrap(),
                req_plain: Vec::new(),
                responded: false,
                to_client: VecDeque::new(),
                c2s: Vec::new(),
                s2c: Vec::new(),
                sid,
                regno,
            }
        }

        fn flush_server(&mut self) {
            let mut out = Vec::new();
            while self.server.wants_write() {
                self.server.write_tls(&mut out).unwrap();
            }
            if !out.is_empty() {
                self.s2c.extend_from_slice(&out);
                self.to_client.push_back(out);
            }
        }
    }

    impl RelayTransport for InMemoryTlsServerRelay {
        async fn send_bytes(&mut self, bytes: &[u8]) -> ProofResult<()> {
            self.c2s.extend_from_slice(bytes);
            let mut slice = bytes;
            let mut buf = [0u8; 4096];
            while !slice.is_empty() {
                self.server.read_tls(&mut slice).unwrap();
                self.server.process_new_packets().unwrap();
                loop {
                    match self.server.reader().read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => self.req_plain.extend_from_slice(&buf[..n]),
                        Err(_) => break,
                    }
                }
            }
            if !self.responded && self.req_plain.windows(4).any(|w| w == b"\r\n\r\n") {
                self.responded = true;
                let text = String::from_utf8_lossy(&self.req_plain);
                assert!(text.contains(&format!("\r\nCookie: JSESSIONID={}\r\n", self.sid)));
                let body = include_str!("../assets/content.tmpl")
                    .replace("{{claim:regno}}", self.regno)
                    .replace('\n', "\r\n");
                let resp = format!(
                    "HTTP/1.1 200 \r\nContent-Type: text/html;charset=UTF-8\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                self.server.writer().write_all(resp.as_bytes()).unwrap();
                self.server.send_close_notify();
            }
            self.flush_server();
            Ok(())
        }

        async fn recv_bytes(&mut self) -> ProofResult<Option<Vec<u8>>> {
            Ok(self.to_client.pop_front())
        }
    }

    #[test]
    fn pure_crypto_prover_interoperates_with_tls12_ring_server() {
        let sid = "0123456789ABCDEF0123456789ABCDEF";
        let regno = "22BCE0001";
        let stmt = Content {
            host: "test-server.io".into(),
            binding: binding("00112233445566778899aabbccddeeff", "device-wasm-test"),
        }
        .statement()
        .unwrap();
        let roots = vec![CertificateDer::from(
            include_bytes!("../assets/fake/ca.der").to_vec(),
        )];

        let mut provider = crate::pure_crypto::provider();
        provider.kx_groups = vec![&CAPTURE_P256];

        let mut relay = InMemoryTlsServerRelay::new(sid, regno);
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let captured = rt
            .block_on(fetch_over_relay_with_provider(
                &mut relay, &stmt, sid, &roots, provider,
            ))
            .expect("pure-Rust CryptoProvider should complete TLS 1.2 handshake and verify page");
        assert_eq!(captured.proven.page["regno"], regno);

        let now = UnixTime::since_unix_epoch(Duration::from_secs(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        ));
        let verified = tls12::verify(&relay.c2s, &relay.s2c, &captured.scalar, &stmt, &roots, now)
            .expect("tls12 verifier should accept transcript produced by pure_crypto prover");
        assert_eq!(verified.page["regno"], regno);
    }
}
