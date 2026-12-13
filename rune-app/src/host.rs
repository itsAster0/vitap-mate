//! Native Rust host ports bridging `vmate-core` directly inside the Rune app (zero FFI/JNI).
//!
//! Uses `vtop-client`'s `rustls` + `ring` + `webpki-roots` + VTOP intermediate CA stack so real
//! HTTPS requests to VTOP and our Proxy Worker work out of the box on Android and macOS.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use serde::{Deserialize, Serialize};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use vmate_core::{
    CookiePort, NetPort, PlatformCleanup, SecretError, SecretOpen, SecretPort, SystemPort,
};
use vmate_domain::host::{
    Header, HttpRequest, HttpResponse, ProofFrame, ProofOpened, TransportError,
};
use vmate_domain::server::ProofConnectivity;

const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Mobile Safari/537.36";
const DEFAULT_TIMEOUT_MS: u32 = 30_000;
const MAX_IN_MEMORY_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_PENDING_WS_EVENTS: usize = 128;
const PROOF_INBOX_CAPACITY: usize = 64;
const PROOF_MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

enum WsEvent {
    Open(u64),
    Text(u64, String),
    Closed(u64, String),
}

#[derive(Default)]
struct WsSinkState {
    core: Option<Weak<vmate_core::Core>>,
    pending: VecDeque<WsEvent>,
}

struct WsHandle {
    out_tx: tokio::sync::mpsc::UnboundedSender<String>,
    task: tokio::task::JoinHandle<()>,
}

struct ProofConn {
    out_tx: tokio::sync::mpsc::Sender<ProofFrame>,
    in_rx: async_channel::Receiver<ProofFrame>,
    task: tokio::task::JoinHandle<()>,
}

/// Real single-hop HTTPS + RFC 6455 WebSocket `NetPort` backed by `reqwest` + `tokio-tungstenite`
/// + `rustls` (ring + webpki-roots + VTOP CA).
///
/// Mirrors `AndroidNetPort.kt` / `AndroidHttp.kt`: no cookie jar and no automatic redirects
/// (`vmate-core` owns both), plus Convex live WebSocket and Account Proof WebSocket handles.
pub struct RustlsNetPort {
    rt: OnceLock<Result<tokio::runtime::Runtime, String>>,
    client: OnceLock<Result<reqwest::Client, String>>,
    ws_tls: OnceLock<Result<Arc<rustls::ClientConfig>, String>>,
    ws_sink: Arc<Mutex<WsSinkState>>,
    ws_sockets: Arc<Mutex<HashMap<u64, WsHandle>>>,
    next_proof_id: AtomicU64,
    proof_sockets: Arc<Mutex<HashMap<u64, ProofConn>>>,
}

impl Default for RustlsNetPort {
    fn default() -> Self {
        Self {
            rt: OnceLock::new(),
            client: OnceLock::new(),
            ws_tls: OnceLock::new(),
            ws_sink: Arc::new(Mutex::new(WsSinkState::default())),
            ws_sockets: Arc::new(Mutex::new(HashMap::new())),
            next_proof_id: AtomicU64::new(0),
            proof_sockets: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl RustlsNetPort {
    /// Attaches `core` to receive incoming Convex WebSocket events, draining any events queued
    /// while `Core::new` was still finishing.
    pub fn attach(&self, core: &Arc<vmate_core::Core>) {
        let pending: Vec<WsEvent> = {
            let mut guard = self.ws_sink.lock().unwrap_or_else(|p| p.into_inner());
            guard.core = Some(Arc::downgrade(core));
            guard.pending.drain(..).collect()
        };
        for ev in pending {
            deliver_ws_event(core, ev);
        }
    }

    fn runtime(&self) -> Result<&tokio::runtime::Runtime, TransportError> {
        let res = self.rt.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("vmate-net")
                .enable_all()
                .build()
                .map_err(|e| format!("net runtime init: {e}"))
        });
        res.as_ref().map_err(|reason| TransportError::Other {
            reason: reason.clone(),
        })
    }

    fn client(&self) -> Result<&reqwest::Client, TransportError> {
        let res = self.client.get_or_init(|| {
            let ca = vmate_core::vtop_intermediate_ca();
            vtop_client::client::https_client(&[ca.as_str()])
                .redirect(reqwest::redirect::Policy::none())
                .pool_idle_timeout(Duration::from_secs(50))
                .tcp_nodelay(true)
                .build()
                .map_err(|e| format!("http client init: {e}"))
        });
        res.as_ref().map_err(|reason| TransportError::Other {
            reason: reason.clone(),
        })
    }

    fn ws_tls_config(&self) -> Result<Arc<rustls::ClientConfig>, TransportError> {
        let res = self.ws_tls.get_or_init(|| {
            let mut roots = rustls::RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            };
            let ca = vmate_core::vtop_intermediate_ca();
            if let Ok(der) = CertificateDer::from_pem_slice(ca.as_bytes()) {
                let _ = roots.add(der);
            }
            let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("ws tls versions: {e}"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
            Ok(Arc::new(cfg))
        });
        res.as_ref()
            .cloned()
            .map_err(|reason| TransportError::Other {
                reason: reason.clone(),
            })
    }
}

fn deliver_ws_event(core: &vmate_core::Core, ev: WsEvent) {
    match ev {
        WsEvent::Open(id) => core.ws_on_open(id),
        WsEvent::Text(id, text) => core.ws_on_text(id, text),
        WsEvent::Closed(id, reason) => core.ws_on_closed(id, reason),
    }
}

fn emit_ws_event(sink: &Mutex<WsSinkState>, ev: WsEvent) {
    let target = {
        let mut guard = sink.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(weak) = &guard.core {
            weak.upgrade()
        } else {
            if guard.pending.len() >= MAX_PENDING_WS_EVENTS {
                guard.pending.pop_front();
            }
            guard.pending.push_back(ev);
            return;
        }
    };
    if let Some(core) = target {
        deliver_ws_event(&core, ev);
    }
}

#[async_trait::async_trait]
impl NetPort for RustlsNetPort {
    async fn http_send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        let rt = self.runtime()?;
        let client = self.client()?.clone();
        let (tx, rx) = async_channel::bounded(1);
        rt.spawn(async move {
            let result = execute_http(client, request).await;
            let _ = tx.send(result).await;
        });
        rx.recv().await.map_err(|_| TransportError::Other {
            reason: "http task cancelled".into(),
        })?
    }

    fn ws_open(&self, id: u64, url: String) {
        let Ok(rt) = self.runtime() else {
            emit_ws_event(
                &self.ws_sink,
                WsEvent::Closed(id, "net runtime failed".into()),
            );
            return;
        };
        let Ok(tls) = self.ws_tls_config() else {
            emit_ws_event(
                &self.ws_sink,
                WsEvent::Closed(id, "ws tls init failed".into()),
            );
            return;
        };
        let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let sink = Arc::clone(&self.ws_sink);
        let sockets = Arc::clone(&self.ws_sockets);
        let task = rt.spawn(async move {
            let connector = tokio_tungstenite::Connector::Rustls(tls);
            let connect = tokio::time::timeout(
                Duration::from_secs(25),
                tokio_tungstenite::connect_async_tls_with_config(
                    &url,
                    None,
                    false,
                    Some(connector),
                ),
            )
            .await;
            let ws_stream = match connect {
                Ok(Ok((stream, _))) => stream,
                Ok(Err(e)) => {
                    sockets
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .remove(&id);
                    emit_ws_event(&sink, WsEvent::Closed(id, format!("connect failed: {e}")));
                    return;
                }
                Err(_) => {
                    sockets
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .remove(&id);
                    emit_ws_event(&sink, WsEvent::Closed(id, "connect timeout".into()));
                    return;
                }
            };
            emit_ws_event(&sink, WsEvent::Open(id));
            let (mut ws_tx, mut ws_rx) = ws_stream.split();
            let reason = loop {
                tokio::select! {
                    maybe_out = out_rx.recv() => {
                        match maybe_out {
                            Some(txt) => {
                                if let Err(e) = ws_tx.send(Message::Text(txt.into())).await {
                                    break format!("send failed: {e}");
                                }
                            }
                            None => {
                                let _ = ws_tx.close().await;
                                break "closed".into();
                            }
                        }
                    }
                    maybe_in = ws_rx.next() => {
                        match maybe_in {
                            Some(Ok(Message::Text(txt))) => {
                                emit_ws_event(&sink, WsEvent::Text(id, txt.to_string()));
                            }
                            Some(Ok(Message::Ping(payload))) => {
                                let _ = ws_tx.send(Message::Pong(payload)).await;
                            }
                            Some(Ok(Message::Close(frame))) => {
                                let why = frame
                                    .map(|f| format!("close {}: {}", f.code, f.reason))
                                    .unwrap_or_else(|| "remote close".into());
                                break why;
                            }
                            Some(Ok(_)) => {}
                            Some(Err(e)) => break format!("read failed: {e}"),
                            None => break "eof".into(),
                        }
                    }
                }
            };
            sockets
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(&id);
            emit_ws_event(&sink, WsEvent::Closed(id, reason));
        });
        let prev = self
            .ws_sockets
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, WsHandle { out_tx, task });
        if let Some(old) = prev {
            old.task.abort();
        }
    }

    fn ws_send(&self, id: u64, text: String) -> bool {
        let guard = self.ws_sockets.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .get(&id)
            .is_some_and(|handle| handle.out_tx.send(text).is_ok())
    }

    fn ws_disconnect(&self, id: u64) {
        let removed = self
            .ws_sockets
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
        if let Some(handle) = removed {
            handle.task.abort();
            emit_ws_event(&self.ws_sink, WsEvent::Closed(id, "disconnected".into()));
        }
    }

    async fn proof_ws_open(
        &self,
        url: String,
        headers: Vec<Header>,
        timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError> {
        let rt = self.runtime()?;
        let tls = self.ws_tls_config()?;
        let mut req = url
            .into_client_request()
            .map_err(|e| TransportError::Other {
                reason: format!("bad proof ws url: {e}"),
            })?;
        for h in &headers {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(h.name.as_bytes()),
                HeaderValue::from_str(&h.value),
            ) {
                req.headers_mut().append(name, val);
            }
        }
        let mut ws_cfg = WebSocketConfig::default();
        ws_cfg.max_message_size = Some(PROOF_MAX_MESSAGE_BYTES);
        ws_cfg.max_frame_size = Some(PROOF_MAX_MESSAGE_BYTES);

        let wait_ms = if timeout_ms == 0 {
            u64::from(DEFAULT_TIMEOUT_MS)
        } else {
            u64::from(timeout_ms)
        };
        let (res_tx, res_rx) = async_channel::bounded(1);
        let sockets = Arc::clone(&self.proof_sockets);
        let id = self
            .next_proof_id
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);

        rt.spawn(async move {
            let connector = tokio_tungstenite::Connector::Rustls(tls);
            let connect = tokio::time::timeout(
                Duration::from_millis(wait_ms),
                tokio_tungstenite::connect_async_tls_with_config(
                    req,
                    Some(ws_cfg),
                    false,
                    Some(connector),
                ),
            )
            .await;
            let ws_stream = match connect {
                Ok(Ok((stream, _))) => stream,
                Ok(Err(tokio_tungstenite::tungstenite::Error::Http(resp))) => {
                    let status = resp.status().as_u16();
                    let body = resp.body().clone().unwrap_or_default();
                    let _ = res_tx
                        .send(Ok(ProofOpened::Refused { status, body }))
                        .await;
                    return;
                }
                Ok(Err(e)) => {
                    let _ = res_tx
                        .send(Err(TransportError::Connect {
                            reason: format!("proof ws connect: {e}"),
                        }))
                        .await;
                    return;
                }
                Err(_) => {
                    let _ = res_tx
                        .send(Err(TransportError::Timeout {
                            reason: "upgrade".into(),
                        }))
                        .await;
                    return;
                }
            };

            let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<ProofFrame>(PROOF_INBOX_CAPACITY);
            let (in_tx, in_rx) = async_channel::bounded::<ProofFrame>(PROOF_INBOX_CAPACITY);
            let (mut ws_tx, mut ws_rx) = ws_stream.split();
            let sockets_clean = Arc::clone(&sockets);
            let task = tokio::spawn(async move {
                loop {
                    tokio::select! {
                        maybe_out = out_rx.recv() => {
                            match maybe_out {
                                Some(ProofFrame::Text { text }) => {
                                    if ws_tx.send(Message::Text(text.into())).await.is_err() {
                                        break;
                                    }
                                }
                                Some(ProofFrame::Binary { data }) => {
                                    if ws_tx.send(Message::Binary(data.into())).await.is_err() {
                                        break;
                                    }
                                }
                                None => {
                                    let _ = ws_tx.close().await;
                                    break;
                                }
                            }
                        }
                        maybe_in = ws_rx.next() => {
                            match maybe_in {
                                Some(Ok(Message::Text(txt))) => {
                                    if in_tx.send(ProofFrame::Text { text: txt.to_string() }).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(Message::Binary(data))) => {
                                    if in_tx.send(ProofFrame::Binary { data: data.to_vec() }).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(Message::Ping(p))) => {
                                    let _ = ws_tx.send(Message::Pong(p)).await;
                                }
                                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                                Some(Ok(_)) => {}
                            }
                        }
                    }
                }
                in_tx.close();
                if in_tx.is_empty() {
                    sockets_clean.lock().unwrap_or_else(|p| p.into_inner()).remove(&id);
                }
            });
            sockets
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(id, ProofConn { out_tx, in_rx, task });
            let _ = res_tx.send(Ok(ProofOpened::Open { id })).await;
        });

        res_rx.recv().await.map_err(|_| TransportError::Other {
            reason: "proof ws task cancelled".into(),
        })?
    }

    async fn proof_ws_send(&self, id: u64, frame: ProofFrame) -> Result<(), TransportError> {
        let tx = {
            let guard = self.proof_sockets.lock().unwrap_or_else(|p| p.into_inner());
            guard.get(&id).map(|c| c.out_tx.clone())
        };
        let Some(tx) = tx else {
            return Err(TransportError::Other {
                reason: "closed".into(),
            });
        };
        tx.send(frame).await.map_err(|_| TransportError::Other {
            reason: "closed".into(),
        })
    }

    async fn proof_ws_receive(&self, id: u64) -> Result<Option<ProofFrame>, TransportError> {
        let rx = {
            let guard = self.proof_sockets.lock().unwrap_or_else(|p| p.into_inner());
            guard.get(&id).map(|c| c.in_rx.clone())
        };
        let Some(rx) = rx else {
            return Ok(None);
        };
        match rx.recv().await {
            Ok(frame) => Ok(Some(frame)),
            Err(_) => {
                self.proof_sockets
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&id);
                Ok(None)
            }
        }
    }

    fn proof_ws_shutdown(&self, id: u64) {
        if let Some(conn) = self
            .proof_sockets
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id)
        {
            conn.in_rx.close();
            conn.task.abort();
        }
    }
}

async fn execute_http(
    client: reqwest::Client,
    request: HttpRequest,
) -> Result<HttpResponse, TransportError> {
    let method = reqwest::Method::from_bytes(request.method.as_bytes()).map_err(|e| {
        TransportError::Other {
            reason: format!("bad HTTP method: {e}"),
        }
    })?;
    let timeout_ms = if request.timeout_ms == 0 {
        DEFAULT_TIMEOUT_MS
    } else {
        request.timeout_ms
    };
    let mut builder = client
        .request(method, &request.url)
        .timeout(Duration::from_millis(u64::from(timeout_ms)));
    let mut has_ua = false;
    for h in &request.headers {
        if h.name.eq_ignore_ascii_case("user-agent") {
            has_ua = true;
        }
        builder = builder.header(&h.name, &h.value);
    }
    if !has_ua {
        builder = builder.header("User-Agent", DEFAULT_USER_AGENT);
    }
    if !request.body.is_empty() {
        builder = builder.body(request.body);
    }

    let resp = builder.send().await.map_err(classify_reqwest_error)?;
    let status = resp.status().as_u16();
    let mut headers = Vec::with_capacity(resp.headers().len());
    for (name, value) in resp.headers() {
        if let Ok(v) = value.to_str() {
            headers.push(Header {
                name: name.as_str().to_string(),
                value: v.to_string(),
            });
        }
    }

    if let Some(path) = request.download_to {
        let bytes = resp.bytes().await.map_err(classify_reqwest_error)?;
        let len = bytes.len() as u64;
        if let Some(parent) = std::path::Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, &bytes).map_err(|e| TransportError::Other {
            reason: format!("write download failed: {e}"),
        })?;
        return Ok(HttpResponse {
            status,
            headers,
            url: request.url,
            body: Vec::new(),
            saved_size: Some(len),
        });
    }

    let bytes = resp.bytes().await.map_err(classify_reqwest_error)?;
    if bytes.len() > MAX_IN_MEMORY_BODY_BYTES {
        return Err(TransportError::Other {
            reason: format!("response exceeds {} bytes", MAX_IN_MEMORY_BODY_BYTES),
        });
    }
    Ok(HttpResponse {
        status,
        headers,
        url: request.url,
        body: bytes.to_vec(),
        saved_size: None,
    })
}

fn classify_reqwest_error(e: reqwest::Error) -> TransportError {
    // Never include the URL in TransportError::reason (matches AndroidHttp.kt contract).
    let timeout = e.is_timeout();
    let connect = e.is_connect();
    let reason = e.without_url().to_string();
    if timeout {
        TransportError::Timeout { reason }
    } else if connect {
        TransportError::Connect { reason }
    } else {
        TransportError::Other { reason }
    }
}

/// Offline/local host `NetPort` for headless tests (never touches the network).
#[cfg(test)]
#[derive(Default)]
pub struct LocalNetPort;

#[cfg(test)]
#[async_trait::async_trait]
impl NetPort for LocalNetPort {
    async fn http_send(&self, _request: HttpRequest) -> Result<HttpResponse, TransportError> {
        Err(TransportError::Connect {
            reason: "offline test host".into(),
        })
    }

    fn ws_open(&self, _id: u64, _url: String) {}
    fn ws_send(&self, _id: u64, _text: String) -> bool {
        false
    }
    fn ws_disconnect(&self, _id: u64) {}

    async fn proof_ws_open(
        &self,
        _url: String,
        _headers: Vec<Header>,
        _timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError> {
        Err(TransportError::Connect {
            reason: "offline test host".into(),
        })
    }

    async fn proof_ws_send(&self, _id: u64, _frame: ProofFrame) -> Result<(), TransportError> {
        Err(TransportError::Connect {
            reason: "offline test host".into(),
        })
    }

    async fn proof_ws_receive(&self, _id: u64) -> Result<Option<ProofFrame>, TransportError> {
        Ok(None)
    }

    fn proof_ws_shutdown(&self, _id: u64) {}
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CookieEntry {
    domain: String,
    path: String,
    name: String,
    value: String,
    host_only: bool,
    secure: bool,
    /// Epoch seconds when this cookie expires, or `None` for session cookies.
    expires_at_s: Option<u64>,
}

impl CookieEntry {
    fn expired(&self, now_s: u64) -> bool {
        self.expires_at_s.is_some_and(|exp| now_s >= exp)
    }

    fn matches(&self, host: &str, req_path: &str, is_https: bool) -> bool {
        if self.secure && !is_https {
            return false;
        }
        let host_ok = if self.host_only {
            host == self.domain
        } else {
            host == self.domain || host.ends_with(&format!(".{}", self.domain))
        };
        if !host_ok {
            return false;
        }
        req_path == self.path
            || (req_path.starts_with(&self.path)
                && (self.path.ends_with('/')
                    || req_path.as_bytes().get(self.path.len()) == Some(&b'/')))
    }
}

/// Lightweight RFC-6265 cookie jar matching `VtopCookies.kt`, persisted to private app storage.
pub struct FileCookiePort {
    file: Option<PathBuf>,
    jar: Mutex<HashMap<(String, String, String), CookieEntry>>,
}

impl FileCookiePort {
    pub fn in_dir(dir: Option<PathBuf>) -> Self {
        let file = dir.map(|d| d.join("vtop_cookies.json"));
        let mut map = HashMap::new();
        if let Some(ref p) = file
            && let Ok(bytes) = std::fs::read(p)
            && let Ok(entries) = serde_json::from_slice::<Vec<CookieEntry>>(&bytes)
        {
            let now = now_epoch_s();
            for e in entries {
                if !e.expired(now) {
                    map.insert((e.domain.clone(), e.path.clone(), e.name.clone()), e);
                }
            }
        }
        Self {
            file,
            jar: Mutex::new(map),
        }
    }
}

fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn split_url(url: &str) -> Option<(bool, String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let is_https = scheme.eq_ignore_ascii_case("https");
    let (authority, path_q) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let host = authority
        .split('@')
        .next_back()?
        .split(':')
        .next()?
        .to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let path = path_q.split('?').next().unwrap_or("/");
    let path = if path.is_empty() { "/" } else { path };
    Some((is_https, host, path.to_string()))
}

fn default_cookie_path(req_path: &str) -> String {
    if !req_path.starts_with('/') {
        return "/".into();
    }
    match req_path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => req_path[..i].to_string(),
    }
}

fn parse_set_cookie(url: &str, raw: &str) -> Option<CookieEntry> {
    let (_, req_host, req_path) = split_url(url)?;
    let mut parts = raw.split(';');
    let first = parts.next()?.trim();
    let (name, value) = first.split_once('=')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let value = value.trim();

    let mut domain = req_host.clone();
    let mut host_only = true;
    let mut path = default_cookie_path(&req_path);
    let mut secure = false;
    let mut expires_at_s: Option<u64> = None;

    for attr in parts {
        let attr = attr.trim();
        if attr.is_empty() {
            continue;
        }
        if let Some((k, v)) = attr.split_once('=') {
            let k = k.trim();
            let v = v.trim();
            if k.eq_ignore_ascii_case("domain") {
                let d = v.trim_start_matches('.').to_ascii_lowercase();
                if !d.is_empty() && (req_host == d || req_host.ends_with(&format!(".{d}"))) {
                    domain = d;
                    host_only = false;
                }
            } else if k.eq_ignore_ascii_case("path") && v.starts_with('/') {
                path = v.to_string();
            } else if k.eq_ignore_ascii_case("max-age")
                && let Ok(secs) = v.parse::<i64>()
            {
                expires_at_s = Some(if secs <= 0 {
                    0
                } else {
                    now_epoch_s().saturating_add(secs as u64)
                });
            }
        } else if attr.eq_ignore_ascii_case("secure") {
            secure = true;
        }
    }

    Some(CookieEntry {
        domain,
        path,
        name: name.to_string(),
        value: value.to_string(),
        host_only,
        secure,
        expires_at_s,
    })
}

impl CookiePort for FileCookiePort {
    fn cookie(&self, url: String) -> Option<String> {
        let (is_https, host, path) = split_url(&url)?;
        let now = now_epoch_s();
        let mut map = self.jar.lock().ok()?;
        map.retain(|_, e| !e.expired(now));
        let mut matched: Vec<&CookieEntry> = map
            .values()
            .filter(|e| e.matches(&host, &path, is_https))
            .collect();
        if matched.is_empty() {
            return None;
        }
        // Longer path first (RFC 6265 §5.4).
        matched.sort_by(|a, b| b.path.len().cmp(&a.path.len()).then(a.name.cmp(&b.name)));
        Some(
            matched
                .into_iter()
                .map(|e| format!("{}={}", e.name, e.value))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }

    fn set_cookies(&self, url: String, cookies: Vec<String>) {
        let Ok(mut map) = self.jar.lock() else {
            return;
        };
        let now = now_epoch_s();
        for raw in cookies {
            if let Some(entry) = parse_set_cookie(&url, &raw) {
                let key = (entry.domain.clone(), entry.path.clone(), entry.name.clone());
                if entry.expired(now) {
                    map.remove(&key);
                } else {
                    map.insert(key, entry);
                }
            }
        }
    }

    fn clear(&self) {
        if let Ok(mut map) = self.jar.lock() {
            map.clear();
        }
        if let Some(ref p) = self.file {
            let _ = std::fs::remove_file(p);
        }
    }

    fn flush(&self) {
        let Some(ref p) = self.file else {
            return;
        };
        let Ok(map) = self.jar.lock() else {
            return;
        };
        let now = now_epoch_s();
        let live: Vec<&CookieEntry> = map.values().filter(|e| !e.expired(now)).collect();
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec(&live) {
            let _ = std::fs::write(p, bytes);
        }
    }
}

/// Private-storage secret port (upgrade to Android Keystore / `rune::credentials` for production).
#[derive(Default)]
pub struct MemorySecretPort;

impl SecretPort for MemorySecretPort {
    fn seal(&self, _alias: String, plain: Vec<u8>) -> Result<Vec<u8>, SecretError> {
        Ok(plain)
    }

    fn open(&self, _alias: String, sealed: Vec<u8>) -> SecretOpen {
        SecretOpen::Opened { plain: sealed }
    }
}

/// Downloads an authenticated VTOP file (`FileLink`) with its session `Cookie` header using
/// VTOP's intermediate CA trust chain, saving it into `docs_dir` and returning `(file_name, bytes)`.
pub fn download_authenticated_file(
    url: &str,
    cookie: &str,
    suggested_name: &str,
    docs_dir: &std::path::Path,
) -> Result<(String, i64), String> {
    let ca = vmate_core::vtop_intermediate_ca();
    let client = vtop_client::client::https_client(&[ca.as_str()])
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| format!("http client init: {e}"))?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("download runtime: {e}"))?;
    let bytes = rt.block_on(async {
        let mut req = client
            .get(url)
            .header(reqwest::header::USER_AGENT, DEFAULT_USER_AGENT);
        if !cookie.trim().is_empty() {
            req = req.header(reqwest::header::COOKIE, cookie);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("download failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("VTOP returned HTTP {}", resp.status().as_u16()));
        }
        resp.bytes().await.map_err(|e| format!("read failed: {e}"))
    })?;
    std::fs::create_dir_all(docs_dir).map_err(|e| format!("mkdir docs: {e}"))?;
    let clean: String = suggested_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let base_name = if clean.trim().is_empty() {
        "document.pdf".to_string()
    } else {
        clean.trim().to_string()
    };
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let file_name = format!("{ts}_{base_name}");
    let path = docs_dir.join(&file_name);
    std::fs::write(&path, &bytes).map_err(|e| format!("write file: {e}"))?;
    Ok((file_name, bytes.len() as i64))
}

/// Copies `value` to the OS clipboard on desktop (best-effort) and returns true on success.
pub fn copy_to_clipboard(value: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};
        if let Ok(mut child) = Command::new("pbcopy").stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(value.as_bytes());
            }
            return child.wait().is_ok_and(|s| s.success());
        }
        false
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = value;
        false
    }
}

/// Opens an external URL or local file path in the OS default handler (best-effort).
pub fn open_external_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(trimmed)
            .spawn()
            .is_ok()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = trimmed;
        false
    }
}

#[derive(Default)]
pub struct RuneSystemPort {
    pub handle: std::sync::Arc<OnceLock<rune::AppHandle<crate::state::AppState>>>,
}

impl RuneSystemPort {
    pub fn with_handle(
        handle: std::sync::Arc<OnceLock<rune::AppHandle<crate::state::AppState>>>,
    ) -> Self {
        Self { handle }
    }
}

impl SystemPort for RuneSystemPort {
    fn open_url(&self, url: String) {
        if let Some(h) = self.handle.get() {
            let u = url.clone();
            h.update(move |_, tx| {
                let _ = tx.open_url(&u);
            });
            return;
        }
        let _ = open_external_url(&url);
    }

    fn connectivity(&self) -> ProofConnectivity {
        ProofConnectivity {
            unmetered: true,
            validated: true,
            cellular: false,
        }
    }

    fn trust_roots(&self) -> Vec<Vec<u8>> {
        Vec::new()
    }

    fn on_platform_cleanup(&self, _kind: PlatformCleanup) {}
}

#[cfg(test)]
mod ws_tests {
    use super::*;

    #[test]
    fn wave11_proof_websocket_roundtrips_text_and_binary_over_loopback() {
        let port = RustlsNetPort::default();
        let rt = port.runtime().expect("tokio runtime");
        let addr = rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind loopback");
            let addr = listener.local_addr().expect("local addr");
            tokio::spawn(async move {
                if let Ok((stream, _)) = listener.accept().await
                    && let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await
                {
                    while let Some(Ok(msg)) = ws.next().await {
                        match msg {
                            Message::Text(t) => {
                                let _ = ws.send(Message::Text(format!("echo:{t}").into())).await;
                            }
                            Message::Binary(b) => {
                                let _ = ws.send(Message::Binary(b)).await;
                            }
                            Message::Close(_) => break,
                            _ => {}
                        }
                    }
                }
            });
            addr
        });

        let url = format!("ws://{addr}/proof");
        let opened = futures_lite::future::block_on(port.proof_ws_open(
            url,
            vec![Header {
                name: "X-Test-Proof".into(),
                value: "1".into(),
            }],
            5_000,
        ))
        .expect("proof_ws_open");
        let ProofOpened::Open { id } = opened else {
            panic!("expected Open, got {opened:?}");
        };

        futures_lite::future::block_on(port.proof_ws_send(
            id,
            ProofFrame::Text {
                text: "hello".into(),
            },
        ))
        .expect("send text");
        let got_text = futures_lite::future::block_on(port.proof_ws_receive(id))
            .expect("recv text")
            .expect("some text");
        assert_eq!(
            got_text,
            ProofFrame::Text {
                text: "echo:hello".into()
            }
        );

        futures_lite::future::block_on(port.proof_ws_send(
            id,
            ProofFrame::Binary {
                data: vec![1, 2, 3, 4],
            },
        ))
        .expect("send binary");
        let got_bin = futures_lite::future::block_on(port.proof_ws_receive(id))
            .expect("recv binary")
            .expect("some binary");
        assert_eq!(
            got_bin,
            ProofFrame::Binary {
                data: vec![1, 2, 3, 4]
            }
        );

        port.proof_ws_shutdown(id);
    }
}
