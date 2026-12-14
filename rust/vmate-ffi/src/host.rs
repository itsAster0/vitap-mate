//! BoltFFI foreign host ports, listener traits, and thin bridges into `vmate-core`.

use std::sync::Arc;

use vmate_domain::host::{
    Header, HttpRequest, HttpResponse, PlatformCleanup, ProofFrame, ProofOpened, SecretError,
    SecretOpen, TransportError,
};
use vmate_domain::policy::handover_board::HandoverStatus;
use vmate_domain::policy::page_state::PageSnapshot;
use vmate_domain::policy::problem::Problem;
use vmate_domain::server::{LiveError, ProofConnectivity};
use vmate_domain::shell::{AutofillStep, OtpEntryView, ShellView};

/// Network transport port: HTTP hops, Convex WebSockets, and account-proof WebSockets.
#[boltffi::export]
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
#[boltffi::export]
pub trait CookiePort: Send + Sync {
    fn cookie(&self, url: String) -> Option<String>;
    fn set_cookies(&self, url: String, cookies: Vec<String>);
    fn clear(&self);
    fn flush(&self);
}

/// Pure platform Keystore AES-GCM sealing/opening (no file I/O, no Base64).
#[boltffi::export]
pub trait SecretPort: Send + Sync {
    fn seal(&self, alias: String, plain: Vec<u8>) -> Result<Vec<u8>, SecretError>;
    fn open(&self, alias: String, sealed: Vec<u8>) -> SecretOpen;
}

/// OS integration port: browser launch, network capabilities, system trust roots, cleanup hooks.
#[boltffi::export]
pub trait SystemPort: Send + Sync {
    fn open_url(&self, url: String);
    fn connectivity(&self) -> ProofConnectivity;
    fn trust_roots(&self) -> Vec<Vec<u8>>;
    fn on_platform_cleanup(&self, kind: PlatformCleanup);
}

/// Durable persistence hook for an in-memory filesystem (e.g. browser IndexedDB on `wasm32`).
#[boltffi::export]
pub trait FsPort: Send + Sync {
    fn on_write(&self, path: String, bytes: Vec<u8>);
    fn on_remove(&self, path: String);
    fn on_remove_dir(&self, path: String);
}

/// Preloaded `(path, bytes)` file entry used to hydrate an in-memory filesystem at boot.
#[derive(Debug, Clone, PartialEq, Eq)]
#[boltffi::data]
pub struct FsEntry {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[boltffi::export]
pub trait AppEvents: Send + Sync {
    fn on_background_problem(&self, problem: Problem);
    fn on_handover_status(&self, flow: String, request_id: String, status: HandoverStatus);
    fn is_flow_unattended(&self, flow: String) -> bool;
}

#[boltffi::export]
pub trait ShellListener: Send + Sync {
    fn on_shell(&self, view: ShellView);
}

#[boltffi::export]
pub trait PageListener: Send + Sync {
    fn on_snapshot(&self, snapshot: PageSnapshot);
}

#[boltffi::export]
pub trait LiveListener: Send + Sync {
    fn on_change(&self);
    fn on_error(&self, error: LiveError);
}

#[boltffi::export]
pub trait OtpEntryListener: Send + Sync {
    fn on_entry(&self, view: OtpEntryView);
    fn on_autofill(&self, step: AutofillStep);
}

#[boltffi::export]
pub trait BiometricProgress: Send + Sync {
    fn on_progress(&self, done: u32, total: u32);
}

struct NetPortBridge(Arc<dyn NetPort>);

#[async_trait::async_trait]
impl vmate_core::NetPort for NetPortBridge {
    async fn http_send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        self.0.http_send(request).await
    }

    fn ws_open(&self, id: u64, url: String) {
        self.0.ws_open(id, url);
    }

    fn ws_send(&self, id: u64, text: String) -> bool {
        self.0.ws_send(id, text)
    }

    fn ws_disconnect(&self, id: u64) {
        self.0.ws_disconnect(id);
    }

    async fn proof_ws_open(
        &self,
        url: String,
        headers: Vec<Header>,
        timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError> {
        self.0.proof_ws_open(url, headers, timeout_ms).await
    }

    async fn proof_ws_send(&self, id: u64, frame: ProofFrame) -> Result<(), TransportError> {
        self.0.proof_ws_send(id, frame).await
    }

    async fn proof_ws_receive(&self, id: u64) -> Result<Option<ProofFrame>, TransportError> {
        self.0.proof_ws_receive(id).await
    }

    fn proof_ws_shutdown(&self, id: u64) {
        self.0.proof_ws_shutdown(id);
    }
}

struct CookiePortBridge(Arc<dyn CookiePort>);

impl vmate_core::CookiePort for CookiePortBridge {
    fn cookie(&self, url: String) -> Option<String> {
        self.0.cookie(url)
    }

    fn set_cookies(&self, url: String, cookies: Vec<String>) {
        self.0.set_cookies(url, cookies);
    }

    fn clear(&self) {
        self.0.clear();
    }

    fn flush(&self) {
        self.0.flush();
    }
}

struct SecretPortBridge(Arc<dyn SecretPort>);

impl vmate_core::SecretPort for SecretPortBridge {
    fn seal(&self, alias: String, plain: Vec<u8>) -> Result<Vec<u8>, SecretError> {
        self.0.seal(alias, plain)
    }

    fn open(&self, alias: String, sealed: Vec<u8>) -> SecretOpen {
        self.0.open(alias, sealed)
    }
}

struct SystemPortBridge(Arc<dyn SystemPort>);

impl vmate_core::SystemPort for SystemPortBridge {
    fn open_url(&self, url: String) {
        self.0.open_url(url);
    }

    fn connectivity(&self) -> ProofConnectivity {
        self.0.connectivity()
    }

    fn trust_roots(&self) -> Vec<Vec<u8>> {
        self.0.trust_roots()
    }

    fn on_platform_cleanup(&self, kind: PlatformCleanup) {
        self.0.on_platform_cleanup(kind);
    }
}

struct FsPortBridge(Arc<dyn FsPort>);

impl vmate_core::FsPersistence for FsPortBridge {
    fn on_write(&self, path: &str, bytes: &[u8]) {
        self.0.on_write(path.to_owned(), bytes.to_vec());
    }

    fn on_remove(&self, path: &str) {
        self.0.on_remove(path.to_owned());
    }

    fn on_remove_dir(&self, path: &str) {
        self.0.on_remove_dir(path.to_owned());
    }
}

struct AppEventsBridge(Arc<dyn AppEvents>);

impl vmate_core::AppEvents for AppEventsBridge {
    fn on_background_problem(&self, problem: Problem) {
        self.0.on_background_problem(problem);
    }

    fn on_handover_status(&self, flow: String, request_id: String, status: HandoverStatus) {
        self.0.on_handover_status(flow, request_id, status);
    }

    fn is_flow_unattended(&self, flow: String) -> bool {
        self.0.is_flow_unattended(flow)
    }
}

struct ShellListenerBridge(Arc<dyn ShellListener>);

impl vmate_core::ShellListener for ShellListenerBridge {
    fn on_shell(&self, view: ShellView) {
        self.0.on_shell(view);
    }
}

struct PageListenerBridge(Arc<dyn PageListener>);

impl vmate_core::PageListener for PageListenerBridge {
    fn on_snapshot(&self, snapshot: PageSnapshot) {
        self.0.on_snapshot(snapshot);
    }
}

struct LiveListenerBridge(Arc<dyn LiveListener>);

impl vmate_core::LiveListener for LiveListenerBridge {
    fn on_change(&self) {
        self.0.on_change();
    }

    fn on_error(&self, error: LiveError) {
        self.0.on_error(error);
    }
}

struct OtpEntryListenerBridge(Arc<dyn OtpEntryListener>);

impl vmate_core::OtpEntryListener for OtpEntryListenerBridge {
    fn on_entry(&self, view: OtpEntryView) {
        self.0.on_entry(view);
    }

    fn on_autofill(&self, step: AutofillStep) {
        self.0.on_autofill(step);
    }
}

struct BiometricProgressBridge(Arc<dyn BiometricProgress>);

impl vmate_core::BiometricProgress for BiometricProgressBridge {
    fn on_progress(&self, done: u32, total: u32) {
        self.0.on_progress(done, total);
    }
}

pub(crate) fn net_port(port: Arc<dyn NetPort>) -> Arc<dyn vmate_core::NetPort> {
    Arc::new(NetPortBridge(port))
}

pub(crate) fn cookie_port(port: Arc<dyn CookiePort>) -> Arc<dyn vmate_core::CookiePort> {
    Arc::new(CookiePortBridge(port))
}

pub(crate) fn secret_port(port: Arc<dyn SecretPort>) -> Arc<dyn vmate_core::SecretPort> {
    Arc::new(SecretPortBridge(port))
}

pub(crate) fn system_port(port: Arc<dyn SystemPort>) -> Arc<dyn vmate_core::SystemPort> {
    Arc::new(SystemPortBridge(port))
}

pub(crate) fn fs_port(port: Arc<dyn FsPort>) -> Arc<dyn vmate_core::FsPersistence> {
    Arc::new(FsPortBridge(port))
}

pub(crate) fn app_events(events: Arc<dyn AppEvents>) -> Arc<dyn vmate_core::AppEvents> {
    Arc::new(AppEventsBridge(events))
}

pub(crate) fn shell_listener(
    listener: Arc<dyn ShellListener>,
) -> Arc<dyn vmate_core::ShellListener> {
    Arc::new(ShellListenerBridge(listener))
}

pub(crate) fn page_listener(listener: Arc<dyn PageListener>) -> Arc<dyn vmate_core::PageListener> {
    Arc::new(PageListenerBridge(listener))
}

pub(crate) fn live_listener(listener: Arc<dyn LiveListener>) -> Arc<dyn vmate_core::LiveListener> {
    Arc::new(LiveListenerBridge(listener))
}

pub(crate) fn otp_entry_listener(
    listener: Arc<dyn OtpEntryListener>,
) -> Arc<dyn vmate_core::OtpEntryListener> {
    Arc::new(OtpEntryListenerBridge(listener))
}

pub(crate) fn biometric_progress(
    progress: Arc<dyn BiometricProgress>,
) -> Arc<dyn vmate_core::BiometricProgress> {
    Arc::new(BiometricProgressBridge(progress))
}
