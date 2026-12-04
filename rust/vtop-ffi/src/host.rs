//! The 4 coarse platform I/O ports (`NetPort`, `CookiePort`, `SecretPort`, `SystemPort`)
//! that a platform shell passes into [`crate::Core::new`] via [`Host`], plus `FlowCtx` and
//! internal adapters bridging [`Host`] to the crate's internal traits.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use tracing::warn;
use vtop_shared::base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::convex::{ConvexNetwork, ConvexSocket, ConvexSocketListener};
use crate::events::{SecretBox, SecretError, UrlOpener};
use crate::remote::account_proof::{ProofNetwork, ProofOpened};
use crate::remote::udp::{UdpNetwork, UdpSocket};
use crate::store::account::{Opening, PasswordCipher, Sealing};
use crate::store::cookies::SharedCookies;
use crate::transport::{Header, HttpRequest, HttpResponse, HttpTransport, TransportError};
use vmate_domain::contract::ProofConnectivity;

/// Keystore alias for the saved VTOP password in `account.json`.
/// Must remain `"account.password"` (Keystore key `"vitapmate.account.password"`) for compatibility
/// with existing installs.
const ACCOUNT_PASSWORD_ALIAS: &str = "account.password";

/// Result of opening a sealed secret through [`SecretPort::open`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SecretOpen {
    Opened {
        plain: Vec<u8>,
    },
    /// Sealed under another key (restored onto another phone, or key gone after reinstall),
    /// or malformed ciphertext: will never open here.
    WrongKey,
    /// Temporary Keystore failure: the ciphertext stays on disk and may open on the next try.
    Unavailable {
        reason: String,
    },
}

/// Platform-side cleanup actions requested by the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlatformCleanup {
    ClearWebViewCookies,
    RescheduleBackgroundSync,
    /// The last student's things went: drop what the app shows of them (Gmail, forwarding).
    StudentForgotten,
    /// Forwarding or Gmail may have changed (an address moved, Google refused): read both again.
    MailSourcesChanged,
}

/// Network transport port: HTTP hops, Convex WebSockets, account-proof WebSockets, and UDP.
#[uniffi::export(with_foreign)]
#[async_trait::async_trait]
pub trait NetPort: Send + Sync {
    async fn http_send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError>;
    fn ws_open(
        &self,
        url: String,
        listener: Arc<dyn ConvexSocketListener>,
    ) -> Arc<dyn ConvexSocket>;
    async fn proof_ws_open(
        &self,
        url: String,
        headers: Vec<Header>,
        timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError>;
    fn udp_open(&self) -> Arc<dyn UdpSocket>;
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

/// All 4 platform I/O ports bundled together for [`crate::Platform`].
#[derive(uniffi::Record)]
pub struct Host {
    pub net: Arc<dyn NetPort>,
    pub cookies: Arc<dyn CookiePort>,
    pub secrets: Arc<dyn SecretPort>,
    pub system: Arc<dyn SystemPort>,
}

struct NetAdapter(Arc<dyn NetPort>);

#[async_trait::async_trait]
impl HttpTransport for NetAdapter {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        self.0.http_send(request).await
    }
}

impl ConvexNetwork for NetAdapter {
    fn open(&self, url: String, listener: Arc<dyn ConvexSocketListener>) -> Arc<dyn ConvexSocket> {
        self.0.ws_open(url, listener)
    }
}

#[async_trait::async_trait]
impl UdpNetwork for NetAdapter {
    fn open(&self) -> Result<Arc<dyn UdpSocket>, TransportError> {
        Ok(self.0.udp_open())
    }

    async fn resolve(&self, host: String, timeout_ms: u32) -> Result<Vec<String>, TransportError> {
        Ok(self.0.udp_resolve(host, timeout_ms).await)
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
    ) -> Result<ProofOpened, TransportError> {
        self.net.proof_ws_open(url, headers, timeout_ms).await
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
    Arc::new(NetAdapter(net))
}

pub(crate) fn convex_network(net: Arc<dyn NetPort>) -> Arc<dyn ConvexNetwork> {
    Arc::new(NetAdapter(net))
}

pub(crate) fn udp_network(net: Arc<dyn NetPort>) -> Arc<dyn UdpNetwork> {
    Arc::new(NetAdapter(net))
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
