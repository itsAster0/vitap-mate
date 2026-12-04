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
use rustls::{
    ClientConfig, ClientConnection, NamedGroup, RootCertStore,
    client::Resumption,
    crypto::{ActiveKeyExchange, SharedSecret, SupportedKxGroup, ring},
    pki_types::{CertificateDer, ServerName, pem::PemObject},
};
use zeroize::Zeroizing;

use crate::{
    content::SECTIGO_DV_R36,
    error::{ProofError, ProofResult},
    protocol::MAX_SERVER_BYTES,
    statement::{Proven, Statement},
};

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
        let secret = loop {
            getrandom::fill(&mut *raw).map_err(|e| {
                rustls::Error::General(format!("OS randomness failed for P-256 keygen: {e}"))
            })?;
            if let Ok(sk) = SecretKey::from_slice(&*raw) {
                break sk;
            }
        };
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

/// Async byte relay between the phone and VTOP (typically a WebSocket carrying raw TLS records).
pub trait RelayTransport {
    fn send_bytes(&mut self, bytes: &[u8]) -> impl Future<Output = ProofResult<()>> + Send;
    fn recv_bytes(&mut self) -> impl Future<Output = ProofResult<Option<Vec<u8>>>> + Send;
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

/// Fetches `/vtop/content` over `relay` using pinned TLS 1.2 (`P-256` +
/// `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` + EMS), verifies `statement` locally over the
/// plaintext request and response, and returns the captured ephemeral ECDHE scalar.
///
/// If VTOP returns 302/error or the page fails `statement.check_plain`, this returns an error
/// without handing back the scalar, so the caller does not burn a live VTOP session unnecessarily.
pub async fn fetch_over_relay<R: RelayTransport>(
    relay: &mut R,
    statement: &Statement,
    jsessionid: &str,
    roots: &[CertificateDer<'_>],
) -> ProofResult<CapturedProof> {
    let values: BTreeMap<&str, &str> = [("JSESSIONID", jsessionid)].into();
    let request_bytes = statement.render(&values)?;

    let mut root_store = RootCertStore::empty();
    // Skip unparsable legacy entries from a device's system CA store while strictly validating
    // the bundled Sectigo intermediate below.
    let _ = root_store.add_parsable_certificates(roots.iter().cloned());
    let bundled = CertificateDer::from_pem_slice(SECTIGO_DV_R36.as_bytes())
        .map_err(|e| ProofError::Certificate(format!("bad bundled intermediate PEM: {e}")))?;
    root_store
        .add(bundled)
        .map_err(|e| ProofError::Certificate(format!("bad bundled intermediate cert: {e}")))?;

    let mut provider = ring::default_provider();
    provider.cipher_suites = vec![ring::cipher_suite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256];
    provider.kx_groups = vec![&CAPTURE_P256];

    let mut config = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&rustls::version::TLS12])
        .map_err(|e| ProofError::Prover(format!("TLS 1.2 config error: {e}")))?
        .with_root_certificates(root_store)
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

    // 1. Complete the TLS 1.2 handshake.
    flush_tls(&mut conn, relay).await?;
    while conn.is_handshaking() {
        let Some(chunk) = relay.recv_bytes().await? else {
            return Err(ProofError::Prover(
                "relay closed during TLS handshake".into(),
            ));
        };
        let mut response_discard = Vec::new();
        let _ = feed_tls(&mut conn, &slot, &chunk, &mut response_discard)?;
        flush_tls(&mut conn, relay).await?;
    }

    // 2. Send the exact HTTP request.
    conn.writer()
        .write_all(&request_bytes)
        .map_err(|e| ProofError::Prover(format!("TLS write failed: {e}")))?;
    flush_tls(&mut conn, relay).await?;

    // 3. Read the full HTTP response until close_notify or EOF.
    let mut response_bytes = Vec::new();
    let mut peer_closed = drain_plaintext(&mut conn, &mut response_bytes)?;
    while !peer_closed {
        let Some(chunk) = relay.recv_bytes().await? else {
            break;
        };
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
