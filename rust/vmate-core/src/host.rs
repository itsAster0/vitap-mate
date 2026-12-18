//! The 4 coarse platform I/O ports (`NetPort`, `CookiePort`, `SecretPort`, `SystemPort`)
//! passed into [`crate::Core::new`], plus internal adapters bridging them to the crate's
//! internal traits and the handle-ID WebSocket hub ([`WsHub`]).

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tracing::warn;
use vmate_shared::base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::Core;
use crate::events::{SecretBox, SecretError, UrlOpener};
use crate::remote::account_proof::{
    ProofFrame, ProofNetwork, ProofOpened, ProofSocket, ProofSocketOpened,
};
use crate::store::account::{Opening, PasswordCipher, Sealing};
use crate::transport::{Header, HttpRequest, HttpResponse, TransportError};
use convex_client::{ConvexNetwork, ConvexSocket, ConvexSocketListener};
pub use vmate_domain::dev::PlatformConfig;
pub use vmate_domain::host::{PlatformCleanup, SecretOpen};
use vmate_domain::server::ProofConnectivity;

/// Keystore alias for the saved VTOP password in `account.json`.
/// Must remain `"account.password"` (Keystore key `"vitapmate.account.password"`) for compatibility
/// with existing installs.
const ACCOUNT_PASSWORD_ALIAS: &str = "account.password";

/// Network transport port: HTTP hops, Convex WebSockets, and account-proof WebSockets.
/// Sockets cross FFI as opaque `u64` handle IDs rather than callback objects.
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
    async fn proof_ws_send(&self, id: u64, frame: ProofFrame) -> Result<(), TransportError>;
    async fn proof_ws_receive(&self, id: u64) -> Result<Option<ProofFrame>, TransportError>;
    fn proof_ws_shutdown(&self, id: u64);
}

/// Platform cookie jar shared with the VTOP web view.
pub trait CookiePort: Send + Sync {
    fn cookie(&self, url: String) -> Option<String>;
    fn set_cookies(&self, url: String, cookies: Vec<String>);
    fn clear(&self);
    fn flush(&self);
}

/// Pure platform Keystore AES-GCM sealing/opening (no file I/O, no Base64).
/// Keystore key for `alias` is `"vitapmate.<alias>"`.
pub trait SecretPort: Send + Sync {
    fn seal(&self, alias: String, plain: Vec<u8>) -> Result<Vec<u8>, SecretError>;
    fn open(&self, alias: String, sealed: Vec<u8>) -> SecretOpen;
}

/// OS integration port: browser launch, network capabilities, system trust roots, app resources, cleanup hooks.
pub trait SystemPort: Send + Sync {
    fn open_url(&self, url: String);
    fn connectivity(&self) -> ProofConnectivity;
    fn trust_roots(&self) -> Vec<Vec<u8>>;
    fn factory_pack(&self) -> Option<Vec<u8>>;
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

    pub(crate) fn unregister(&self, id: u64) {
        let removed = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        // Drop outside the lock so a listener Drop cannot re-enter WsHub.
        drop(removed);
    }
}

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
    ws: Arc<WsHub>,
    id: u64,
}

impl ConvexSocket for ConvexSocketHandle {
    fn send(&self, text: String) -> bool {
        self.net.ws_send(self.id, text)
    }

    fn disconnect(&self) {
        self.ws.unregister(self.id);
        self.net.ws_disconnect(self.id);
    }
}

struct ProofSocketHandle {
    net: Arc<dyn NetPort>,
    id: u64,
}

#[async_trait::async_trait]
impl ProofSocket for ProofSocketHandle {
    async fn send(&self, frame: ProofFrame) -> Result<(), TransportError> {
        self.net.proof_ws_send(self.id, frame).await
    }

    async fn receive(&self) -> Result<Option<ProofFrame>, TransportError> {
        self.net.proof_ws_receive(self.id).await
    }

    fn shutdown(&self) {
        self.net.proof_ws_shutdown(self.id);
    }
}

struct ConvexAdapter {
    net: Arc<dyn NetPort>,
    ws: Arc<WsHub>,
}

impl ConvexNetwork for ConvexAdapter {
    fn open(&self, url: String, listener: Arc<dyn ConvexSocketListener>) -> Arc<dyn ConvexSocket> {
        let id = self.ws.register(listener);
        self.net.ws_open(id, url);
        Arc::new(ConvexSocketHandle {
            net: self.net.clone(),
            ws: self.ws.clone(),
            id,
        })
    }
}

struct ProofAdapter {
    net: Arc<dyn NetPort>,
    #[cfg_attr(
        not(feature = "proof"),
        expect(
            dead_code,
            reason = "only read by BurnProver when feature \"proof\" is on"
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
    fs: crate::store::fs::Fs,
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
            self.fs
                .create_dir_all(parent)
                .map_err(|error| SecretError::Unavailable {
                    reason: error.to_string(),
                })?;
        }
        self.fs
            .write_atomic(&path, &sealed)
            .map_err(|error| SecretError::Unavailable {
                reason: error.to_string(),
            })
    }

    fn open(&self, name: String) -> Result<Option<Vec<u8>>, SecretError> {
        let path = self.path(&name);
        let sealed = match self.fs.read_bytes(&path) {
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

    fn remove(&self, name: String) -> Result<(), SecretError> {
        let path = self.path(&name);
        match self.fs.remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(SecretError::Unavailable {
                reason: error.to_string(),
            }),
        }
    }
}

struct UrlAdapter(Arc<dyn SystemPort>);

impl UrlOpener for UrlAdapter {
    fn open(&self, url: String) {
        self.0.open_url(url);
    }
}

pub(crate) fn convex_network(net: Arc<dyn NetPort>, ws: Arc<WsHub>) -> Arc<dyn ConvexNetwork> {
    Arc::new(ConvexAdapter { net, ws })
}

pub(crate) fn proof_network(
    net: Arc<dyn NetPort>,
    system: Arc<dyn SystemPort>,
) -> Arc<dyn ProofNetwork> {
    Arc::new(ProofAdapter { net, system })
}

pub(crate) fn password_cipher(secrets: Arc<dyn SecretPort>) -> Arc<dyn PasswordCipher> {
    Arc::new(PasswordCipherAdapter(secrets))
}

pub(crate) fn secret_box(secrets: Arc<dyn SecretPort>, data_dir: PathBuf) -> Arc<dyn SecretBox> {
    secret_box_with_fs(secrets, data_dir, crate::store::fs::Fs::default())
}

pub(crate) fn secret_box_with_fs(
    secrets: Arc<dyn SecretPort>,
    data_dir: PathBuf,
    fs: crate::store::fs::Fs,
) -> Arc<dyn SecretBox> {
    Arc::new(SecretBoxAdapter {
        secrets,
        data_dir,
        fs,
    })
}

pub(crate) fn url_opener(system: Arc<dyn SystemPort>) -> Arc<dyn UrlOpener> {
    Arc::new(UrlAdapter(system))
}

#[cfg(test)]
mod tests;
