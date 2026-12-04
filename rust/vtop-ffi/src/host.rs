//! The 4 coarse platform I/O ports (`NetPort`, `CookiePort`, `SecretPort`, `SystemPort`)
//! passed into [`crate::Core::new`], plus internal adapters bridging them to the crate's
//! internal traits and the handle-ID WebSocket hub ([`WsHub`]).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tracing::warn;
use vtop_shared::base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::Core;
use crate::convex::{ConvexNetwork, ConvexSocket, ConvexSocketListener};
use crate::events::{SecretBox, SecretError, UrlOpener};
use crate::remote::account_proof::{
    ProofFrame, ProofNetwork, ProofOpened, ProofSocket, ProofSocketOpened,
};
use crate::remote::udp::{Datagram, UdpNetwork, UdpSocket};
use crate::store::account::{Opening, PasswordCipher, Sealing};
use crate::store::cookies::SharedCookies;
use crate::transport::{Header, HttpRequest, HttpResponse, HttpTransport, TransportError};
use vmate_domain::contract::ProofConnectivity;
pub use vmate_domain::contract::{PlatformCleanup, PlatformConfig, SecretOpen};

/// Keystore alias for the saved VTOP password in `account.json`.
/// Must remain `"account.password"` (Keystore key `"vitapmate.account.password"`) for compatibility
/// with existing installs.
const ACCOUNT_PASSWORD_ALIAS: &str = "account.password";

// UniFFI 0.32 generates `vitapmate.core.RustBuffer.ByValue` for foreign-trait error types and
// direct async foreign-trait return types, so these 4 `vmate-domain` types use `uniffi::remote`
// here while `vmate-domain` remains their single Rust definition.

#[uniffi::remote(Record)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<Header>,
    pub url: String,
    pub body: Vec<u8>,
    pub saved_size: Option<u64>,
}

#[uniffi::remote(Error)]
pub enum TransportError {
    Timeout { reason: String },
    Connect { reason: String },
    Other { reason: String },
}

#[uniffi::remote(Error)]
pub enum SecretError {
    Unavailable { reason: String },
}

#[uniffi::remote(Enum)]
pub enum ProofOpened {
    Open { id: u64 },
    Refused { status: u16, body: Vec<u8> },
}

/// Network transport port: HTTP hops, Convex WebSockets, account-proof WebSockets, and UDP.
/// Sockets cross FFI as opaque `u64` handle IDs rather than callback objects.
#[uniffi::export(with_foreign)]
#[async_trait::async_trait]
pub trait NetPort: Send + Sync {
    async fn http_send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError>;
    fn ws_open(&self, id: u64, url: String);
    fn ws_send(&self, id: u64, text: String) -> bool;
    fn ws_disconnect(&self, id: u64);
    async fn proof_ws_open(
        &self,
        url: String,
        headers: Vec<Header>,
        timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError>;
    async fn proof_ws_send(&self, id: u64, data: Vec<u8>) -> Result<(), TransportError>;
    async fn proof_ws_receive(&self, id: u64) -> Result<Option<ProofFrame>, TransportError>;
    fn proof_ws_shutdown(&self, id: u64);
    fn udp_open(&self) -> u64;
    async fn udp_send(
        &self,
        id: u64,
        ip: String,
        port: u16,
        data: Vec<u8>,
    ) -> Result<(), TransportError>;
    async fn udp_receive(
        &self,
        id: u64,
        timeout_ms: u32,
    ) -> Result<Option<Datagram>, TransportError>;
    fn udp_shutdown(&self, id: u64);
    async fn udp_resolve(&self, host: String, timeout_ms: u32) -> Vec<String>;
}

/// Platform cookie jar shared with the VTOP web view.
#[uniffi::export(with_foreign)]
pub trait CookiePort: Send + Sync {
    fn cookie(&self, url: String) -> Option<String>;
    fn set_cookies(&self, url: String, cookies: Vec<String>);
    fn clear(&self);
    fn flush(&self);
}

/// Pure platform Keystore AES-GCM sealing/opening (no file I/O, no Base64).
/// Keystore key for `alias` is `"vitapmate.<alias>"`.
#[uniffi::export(with_foreign)]
pub trait SecretPort: Send + Sync {
    fn seal(&self, alias: String, plain: Vec<u8>) -> Result<Vec<u8>, SecretError>;
    fn open(&self, alias: String, sealed: Vec<u8>) -> SecretOpen;
}

/// OS integration port: browser launch, network capabilities, system trust roots, cleanup hooks.
#[uniffi::export(with_foreign)]
pub trait SystemPort: Send + Sync {
    fn open_url(&self, url: String);
    fn connectivity(&self) -> ProofConnectivity;
    fn trust_roots(&self) -> Vec<Vec<u8>>;
    fn on_platform_cleanup(&self, kind: PlatformCleanup);
}

/// Routes incoming Convex WebSocket callbacks (delivered via [`Core::ws_on_open`],
/// [`Core::ws_on_text`], [`Core::ws_on_closed`]) by handle ID to internal
/// [`ConvexSocketListener`]s without holding the map lock across listener calls.
#[derive(Default)]
pub(crate) struct WsHub {
    next_id: AtomicU64,
    listeners: Mutex<HashMap<u64, Arc<dyn ConvexSocketListener>>>,
}

impl WsHub {
    pub(crate) fn register(&self, listener: Arc<dyn ConvexSocketListener>) -> u64 {
        let id = self
            .next_id
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, listener);
        id
    }

    pub(crate) fn on_open(&self, id: u64) {
        let listener = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .cloned();
        if let Some(listener) = listener {
            listener.on_open();
        }
    }

    pub(crate) fn on_text(&self, id: u64, text: String) {
        let listener = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .cloned();
        if let Some(listener) = listener {
            listener.on_text(text);
        }
    }

    pub(crate) fn on_closed(&self, id: u64, reason: String) {
        let listener = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        if let Some(listener) = listener {
            listener.on_closed(reason);
        }
    }
}

#[uniffi::export]
impl Core {
    /// Delivers a WebSocket open event for handle `id` opened via [`NetPort::ws_open`].
    pub fn ws_on_open(&self, id: u64) {
        self.shared.ws.on_open(id);
    }

    /// Delivers an incoming text frame for handle `id` opened via [`NetPort::ws_open`].
    pub fn ws_on_text(&self, id: u64, text: String) {
        self.shared.ws.on_text(id, text);
    }

    /// Delivers the final close event for handle `id` opened via [`NetPort::ws_open`].
    pub fn ws_on_closed(&self, id: u64, reason: String) {
        self.shared.ws.on_closed(id, reason);
    }
}

struct ConvexSocketHandle {
    net: Arc<dyn NetPort>,
    id: u64,
}

impl ConvexSocket for ConvexSocketHandle {
    fn send(&self, text: String) -> bool {
        self.net.ws_send(self.id, text)
    }

    fn disconnect(&self) {
        self.net.ws_disconnect(self.id);
    }
}

struct ProofSocketHandle {
    net: Arc<dyn NetPort>,
    id: u64,
}

#[async_trait::async_trait]
impl ProofSocket for ProofSocketHandle {
    async fn send(&self, data: Vec<u8>) -> Result<(), TransportError> {
        self.net.proof_ws_send(self.id, data).await
    }

    async fn receive(&self) -> Result<Option<ProofFrame>, TransportError> {
        self.net.proof_ws_receive(self.id).await
    }

    fn shutdown(&self) {
        self.net.proof_ws_shutdown(self.id);
    }
}

struct UdpSocketHandle {
    net: Arc<dyn NetPort>,
    id: u64,
}

#[async_trait::async_trait]
impl UdpSocket for UdpSocketHandle {
    async fn send(&self, ip: String, port: u16, data: Vec<u8>) -> Result<(), TransportError> {
        self.net.udp_send(self.id, ip, port, data).await
    }

    async fn receive(&self, timeout_ms: u32) -> Result<Option<Datagram>, TransportError> {
        self.net.udp_receive(self.id, timeout_ms).await
    }

    fn shutdown(&self) {
        self.net.udp_shutdown(self.id);
    }
}

struct NetAdapter {
    net: Arc<dyn NetPort>,
    ws: Arc<WsHub>,
}

#[async_trait::async_trait]
impl HttpTransport for NetAdapter {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        self.net.http_send(request).await
    }
}

impl ConvexNetwork for NetAdapter {
    fn open(&self, url: String, listener: Arc<dyn ConvexSocketListener>) -> Arc<dyn ConvexSocket> {
        let id = self.ws.register(listener);
        self.net.ws_open(id, url);
        Arc::new(ConvexSocketHandle {
            net: self.net.clone(),
            id,
        })
    }
}

#[async_trait::async_trait]
impl UdpNetwork for NetAdapter {
    fn open(&self) -> Result<Arc<dyn UdpSocket>, TransportError> {
        let id = self.net.udp_open();
        Ok(Arc::new(UdpSocketHandle {
            net: self.net.clone(),
            id,
        }))
    }

    async fn resolve(&self, host: String, timeout_ms: u32) -> Result<Vec<String>, TransportError> {
        Ok(self.net.udp_resolve(host, timeout_ms).await)
    }
}

struct ProofAdapter {
    net: Arc<dyn NetPort>,
    #[cfg_attr(
        not(feature = "proof"),
        expect(
            dead_code,
            reason = "only read by TlsnProver when feature \"proof\" is on"
        )
    )]
    system: Arc<dyn SystemPort>,
}

#[async_trait::async_trait]
impl ProofNetwork for ProofAdapter {
    async fn open(
        &self,
        url: String,
        headers: Vec<Header>,
        timeout_ms: u32,
    ) -> Result<ProofSocketOpened, TransportError> {
        match self.net.proof_ws_open(url, headers, timeout_ms).await? {
            ProofOpened::Open { id } => Ok(ProofSocketOpened::Open {
                socket: Arc::new(ProofSocketHandle {
                    net: self.net.clone(),
                    id,
                }),
            }),
            ProofOpened::Refused { status, body } => {
                Ok(ProofSocketOpened::Refused { status, body })
            }
        }
    }

    fn trust_roots(&self) -> Vec<Vec<u8>> {
        self.system.trust_roots()
    }
}

struct CookieAdapter(Arc<dyn CookiePort>);

impl SharedCookies for CookieAdapter {
    fn cookie(&self, url: String) -> Option<String> {
        self.0.cookie(url)
    }

    fn set_cookies(&self, url: String, set_cookies: Vec<String>) {
        self.0.set_cookies(url, set_cookies);
    }

    fn clear(&self) {
        self.0.clear();
    }

    fn flush(&self) {
        self.0.flush();
    }
}

/// Adapts [`SecretPort`] to [`PasswordCipher`] using alias `"account.password"` and standard
/// Base64, matching `account.json`'s on-disk format.
struct PasswordCipherAdapter(Arc<dyn SecretPort>);

impl PasswordCipher for PasswordCipherAdapter {
    fn seal(&self, plain: String) -> Sealing {
        match self
            .0
            .seal(ACCOUNT_PASSWORD_ALIAS.to_owned(), plain.into_bytes())
        {
            Ok(bytes) => Sealing::Sealed {
                sealed: STANDARD.encode(bytes),
            },
            Err(error) => {
                warn!(%error, "password not sealed");
                Sealing::Unavailable
            }
        }
    }

    fn open(&self, sealed: String) -> Opening {
        let Ok(bytes) = STANDARD.decode(sealed.trim()) else {
            return Opening::WrongKey;
        };
        match self.0.open(ACCOUNT_PASSWORD_ALIAS.to_owned(), bytes) {
            SecretOpen::Opened { plain } => match String::from_utf8(plain) {
                Ok(plain) => Opening::Opened { plain },
                Err(_) => Opening::WrongKey,
            },
            SecretOpen::WrongKey => Opening::WrongKey,
            SecretOpen::Unavailable { reason } => {
                warn!(%reason, "password not opened");
                Opening::Unavailable
            }
        }
    }
}

/// Adapts [`SecretPort`] to [`SecretBox`] by storing `<data_dir>/<name>.sealed` atomically and
/// sealing/opening under alias `name` (Keystore key `"vitapmate.<name>"`).
struct SecretBoxAdapter {
    secrets: Arc<dyn SecretPort>,
    data_dir: PathBuf,
}

impl SecretBoxAdapter {
    fn path(&self, name: &str) -> PathBuf {
        self.data_dir.join(format!("{name}.sealed"))
    }
}

impl SecretBox for SecretBoxAdapter {
    fn seal(&self, name: String, bytes: Vec<u8>) -> Result<(), SecretError> {
        let sealed = self.secrets.seal(name.clone(), bytes)?;
        let path = self.path(&name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| SecretError::Unavailable {
                reason: error.to_string(),
            })?;
        }
        crate::store::write_atomic(&path, &sealed).map_err(|error| SecretError::Unavailable {
            reason: error.to_string(),
        })
    }

    fn open(&self, name: String) -> Result<Option<Vec<u8>>, SecretError> {
        let path = self.path(&name);
        let sealed = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(SecretError::Unavailable {
                    reason: error.to_string(),
                });
            }
        };
        match self.secrets.open(name, sealed) {
            SecretOpen::Opened { plain } => Ok(Some(plain)),
            SecretOpen::WrongKey => Ok(None),
            SecretOpen::Unavailable { reason } => Err(SecretError::Unavailable { reason }),
        }
    }
}

struct UrlAdapter(Arc<dyn SystemPort>);

impl UrlOpener for UrlAdapter {
    fn open(&self, url: String) {
        self.0.open_url(url);
    }
}

pub(crate) fn http_transport(net: Arc<dyn NetPort>) -> Arc<dyn HttpTransport> {
    Arc::new(NetAdapter {
        net,
        ws: Arc::new(WsHub::default()),
    })
}

pub(crate) fn convex_network(net: Arc<dyn NetPort>, ws: Arc<WsHub>) -> Arc<dyn ConvexNetwork> {
    Arc::new(NetAdapter { net, ws })
}

pub(crate) fn udp_network(net: Arc<dyn NetPort>) -> Arc<dyn UdpNetwork> {
    Arc::new(NetAdapter {
        net,
        ws: Arc::new(WsHub::default()),
    })
}

pub(crate) fn proof_network(
    net: Arc<dyn NetPort>,
    system: Arc<dyn SystemPort>,
) -> Arc<dyn ProofNetwork> {
    Arc::new(ProofAdapter { net, system })
}

pub(crate) fn shared_cookies(cookies: Arc<dyn CookiePort>) -> Arc<dyn SharedCookies> {
    Arc::new(CookieAdapter(cookies))
}

pub(crate) fn password_cipher(secrets: Arc<dyn SecretPort>) -> Arc<dyn PasswordCipher> {
    Arc::new(PasswordCipherAdapter(secrets))
}

pub(crate) fn secret_box(secrets: Arc<dyn SecretPort>, data_dir: PathBuf) -> Arc<dyn SecretBox> {
    Arc::new(SecretBoxAdapter { secrets, data_dir })
}

pub(crate) fn url_opener(system: Arc<dyn SystemPort>) -> Arc<dyn UrlOpener> {
    Arc::new(UrlAdapter(system))
}

#[cfg(test)]
mod tests;
