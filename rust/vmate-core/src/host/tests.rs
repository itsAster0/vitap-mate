use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use vmate_shared::base64::{Engine as _, engine::general_purpose::STANDARD};

use super::{
    ACCOUNT_PASSWORD_ALIAS, CookiePort, NetPort, PlatformCleanup, PlatformConfig, SecretOpen,
    SecretPort, SystemPort, WsHub, convex_network, password_cipher, proof_network, secret_box,
    url_opener,
};
use crate::Core;
use crate::events::SecretError;
use crate::remote::account_proof::{ProofFrame, ProofOpened, ProofSocketOpened};
use crate::store::account::{Opening, Sealing};
use crate::transport::{Header, HttpRequest, HttpResponse, NetTransport, TransportError};
use convex_client::ConvexSocketListener;
use vmate_domain::activity::FlowCtx;
use vmate_domain::dev::DevConfig;
use vmate_domain::server::ProofConnectivity;
use vtop_client::client::{Hop, Transport};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("vmate-core-host-{tag}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct FakeSecretPort {
    key_tag: Vec<u8>,
    fail_seal: Mutex<bool>,
    fail_open: Mutex<bool>,
    seen_aliases: Mutex<Vec<String>>,
}

impl FakeSecretPort {
    fn new(tag: &[u8]) -> Self {
        Self {
            key_tag: tag.to_vec(),
            fail_seal: Mutex::new(false),
            fail_open: Mutex::new(false),
            seen_aliases: Mutex::new(Vec::new()),
        }
    }
}

impl SecretPort for FakeSecretPort {
    fn seal(&self, alias: String, plain: Vec<u8>) -> Result<Vec<u8>, SecretError> {
        self.seen_aliases.lock().unwrap().push(alias.clone());
        if *self.fail_seal.lock().unwrap() {
            return Err(SecretError::Unavailable {
                reason: "keystore busy".into(),
            });
        }
        let mut out = Vec::new();
        out.extend_from_slice(&self.key_tag);
        out.push(b':');
        out.extend_from_slice(alias.as_bytes());
        out.push(b':');
        out.extend_from_slice(&plain);
        Ok(out)
    }

    fn open(&self, alias: String, sealed: Vec<u8>) -> SecretOpen {
        self.seen_aliases.lock().unwrap().push(alias.clone());
        if *self.fail_open.lock().unwrap() {
            return SecretOpen::Unavailable {
                reason: "keystore locked".into(),
            };
        }
        let mut prefix = Vec::new();
        prefix.extend_from_slice(&self.key_tag);
        prefix.push(b':');
        prefix.extend_from_slice(alias.as_bytes());
        prefix.push(b':');
        match sealed.strip_prefix(prefix.as_slice()) {
            Some(plain) => SecretOpen::Opened {
                plain: plain.to_vec(),
            },
            None => SecretOpen::WrongKey,
        }
    }
}

#[derive(Default)]
struct FakeNetPort {
    ws_opened: Mutex<Vec<(u64, String)>>,
    ws_sent: Mutex<Vec<(u64, String)>>,
    ws_disconnected: Mutex<Vec<u64>>,
    proof_open_ok: Mutex<bool>,
    proof_sent: Mutex<Vec<(u64, ProofFrame)>>,
    proof_shutdowns: Mutex<Vec<u64>>,
}

#[async_trait::async_trait]
impl NetPort for FakeNetPort {
    async fn http_send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        Ok(HttpResponse {
            status: 200,
            headers: vec![Header {
                name: "x-echo".into(),
                value: request.method,
            }],
            url: request.url,
            body: request.body,
            saved_size: None,
        })
    }

    fn ws_open(&self, id: u64, url: String) {
        self.ws_opened.lock().unwrap().push((id, url));
    }

    fn ws_send(&self, id: u64, text: String) -> bool {
        self.ws_sent.lock().unwrap().push((id, text));
        true
    }

    fn ws_disconnect(&self, id: u64) {
        self.ws_disconnected.lock().unwrap().push(id);
    }

    async fn proof_ws_open(
        &self,
        _url: String,
        _headers: Vec<Header>,
        _timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError> {
        if *self.proof_open_ok.lock().unwrap() {
            Ok(ProofOpened::Open { id: 42 })
        } else {
            Ok(ProofOpened::Refused {
                status: 403,
                body: b"nope".to_vec(),
            })
        }
    }

    async fn proof_ws_send(&self, id: u64, frame: ProofFrame) -> Result<(), TransportError> {
        self.proof_sent.lock().unwrap().push((id, frame));
        Ok(())
    }

    async fn proof_ws_receive(&self, _id: u64) -> Result<Option<ProofFrame>, TransportError> {
        Ok(Some(ProofFrame::Text {
            text: "proved".into(),
        }))
    }

    fn proof_ws_shutdown(&self, id: u64) {
        self.proof_shutdowns.lock().unwrap().push(id);
    }
}

#[derive(Default)]
struct FakeCookiePort {
    cookies: Mutex<HashMap<String, Vec<String>>>,
    flushed: Mutex<u32>,
}

impl CookiePort for FakeCookiePort {
    fn cookie(&self, url: String) -> Option<String> {
        self.cookies
            .lock()
            .unwrap()
            .get(&url)
            .map(|list| list.join("; "))
    }

    fn set_cookies(&self, url: String, cookies: Vec<String>) {
        self.cookies
            .lock()
            .unwrap()
            .entry(url)
            .or_default()
            .extend(cookies);
    }

    fn clear(&self) {
        self.cookies.lock().unwrap().clear();
    }

    fn flush(&self) {
        *self.flushed.lock().unwrap() += 1;
    }
}

struct FakeSystemPort {
    opened_urls: Mutex<Vec<String>>,
    cleanups: Mutex<Vec<PlatformCleanup>>,
    roots: Vec<Vec<u8>>,
    conn: ProofConnectivity,
}

impl FakeSystemPort {
    fn new() -> Self {
        Self {
            opened_urls: Mutex::new(Vec::new()),
            cleanups: Mutex::new(Vec::new()),
            roots: vec![vec![0x30, 0x82]],
            conn: ProofConnectivity {
                unmetered: true,
                validated: true,
                cellular: false,
            },
        }
    }
}

impl SystemPort for FakeSystemPort {
    fn open_url(&self, url: String) {
        self.opened_urls.lock().unwrap().push(url);
    }

    fn connectivity(&self) -> ProofConnectivity {
        self.conn
    }

    fn trust_roots(&self) -> Vec<Vec<u8>> {
        self.roots.clone()
    }

    fn on_platform_cleanup(&self, kind: PlatformCleanup) {
        self.cleanups.lock().unwrap().push(kind);
    }
}

#[derive(Default)]
struct RecordingConvexListener {
    events: Mutex<Vec<String>>,
}

impl ConvexSocketListener for RecordingConvexListener {
    fn on_open(&self) {
        self.events.lock().unwrap().push("open".into());
    }

    fn on_text(&self, text: String) {
        self.events.lock().unwrap().push(format!("text:{text}"));
    }

    fn on_closed(&self, reason: String) {
        self.events.lock().unwrap().push(format!("closed:{reason}"));
    }
}

#[test]
fn password_cipher_adapter_uses_account_password_alias_and_standard_base64() {
    let secrets = Arc::new(FakeSecretPort::new(b"k1"));
    let cipher = password_cipher(secrets.clone());

    let Sealing::Sealed { sealed } = cipher.seal("s3cr3t!".into()) else {
        panic!("expected sealed");
    };
    let raw = STANDARD.decode(&sealed).unwrap();
    assert_eq!(raw, b"k1:account.password:s3cr3t!");

    assert!(matches!(
        cipher.open(sealed.clone()),
        Opening::Opened { plain } if plain == "s3cr3t!"
    ));
    assert_eq!(
        *secrets.seen_aliases.lock().unwrap(),
        vec![ACCOUNT_PASSWORD_ALIAS, ACCOUNT_PASSWORD_ALIAS]
    );

    // Invalid base64 -> WrongKey
    assert!(matches!(
        cipher.open("!!!not-base64!!!".into()),
        Opening::WrongKey
    ));

    // Another phone's key -> WrongKey
    let other_cipher = password_cipher(Arc::new(FakeSecretPort::new(b"k2")));
    assert!(matches!(
        other_cipher.open(sealed.clone()),
        Opening::WrongKey
    ));

    // Temporary Keystore failure -> Unavailable
    *secrets.fail_open.lock().unwrap() = true;
    assert!(matches!(cipher.open(sealed), Opening::Unavailable));
    *secrets.fail_seal.lock().unwrap() = true;
    assert!(matches!(cipher.seal("pw".into()), Sealing::Unavailable));
}

#[test]
fn secret_box_adapter_writes_and_reads_sealed_files_atomically() {
    let dir = temp_dir("secret-box");
    let secrets = Arc::new(FakeSecretPort::new(b"k1"));
    let boxed = secret_box(secrets.clone(), dir.clone());

    assert_eq!(boxed.open("gmail".into()).unwrap(), None);

    boxed
        .seal("gmail".into(), br#"{"email":"a@b"}"#.to_vec())
        .unwrap();
    let on_disk = fs::read(dir.join("gmail.sealed")).unwrap();
    assert_eq!(on_disk, br#"k1:gmail:{"email":"a@b"}"#);

    let opened = boxed.open("gmail".into()).unwrap();
    assert_eq!(opened, Some(br#"{"email":"a@b"}"#.to_vec()));

    // Another phone's key returns Ok(None) (not an error)
    let other = secret_box(Arc::new(FakeSecretPort::new(b"k2")), dir.clone());
    assert_eq!(other.open("gmail".into()).unwrap(), None);

    // Temporary Keystore failure propagates SecretError::Unavailable
    *secrets.fail_open.lock().unwrap() = true;
    assert!(matches!(
        boxed.open("gmail".into()),
        Err(SecretError::Unavailable { .. })
    ));
    *secrets.fail_seal.lock().unwrap() = true;
    assert!(matches!(
        boxed.seal("gmail".into(), b"x".to_vec()),
        Err(SecretError::Unavailable { .. })
    ));

    let _ = fs::remove_dir_all(dir);
}

#[tokio::test]
async fn net_cookie_and_system_adapters_forward_to_ports() {
    let net = Arc::new(FakeNetPort::default());
    let cookies = Arc::new(FakeCookiePort::default());
    let system = Arc::new(FakeSystemPort::new());
    let ws = Arc::new(WsHub::default());

    let http = NetTransport(net.clone());
    let resp = http
        .send(Hop {
            method: "POST".into(),
            url: "https://example.test/x".into(),
            headers: Vec::new(),
            body: b"hi".to_vec(),
            timeout: std::time::Duration::from_secs(1),
            connect_timeout: std::time::Duration::from_secs(1),
            download_to: None,
            retry: true,
        })
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.bytes().await.unwrap(), b"hi");

    let convex = convex_network(net.clone(), ws.clone());
    let listener = Arc::new(RecordingConvexListener::default());
    let sock = convex.open("wss://example.test".into(), listener.clone());
    let opened = net.ws_opened.lock().unwrap().clone();
    assert_eq!(opened, vec![(1, "wss://example.test".to_string())]);
    assert!(sock.send("hello".into()));
    ws.on_open(1);
    ws.on_text(1, "msg".into());
    // Disconnecting removes the listener immediately so late callbacks never leak or fire.
    sock.disconnect();
    ws.on_text(1, "late".into());
    ws.on_closed(1, "after-disconnect".into());
    assert_eq!(*net.ws_sent.lock().unwrap(), vec![(1, "hello".to_string())]);
    assert_eq!(*net.ws_disconnected.lock().unwrap(), vec![1]);
    assert_eq!(*listener.events.lock().unwrap(), vec!["open", "text:msg"]);

    // Server-initiated close delivers on_closed and removes the listener entry.
    let listener2 = Arc::new(RecordingConvexListener::default());
    let _sock2 = convex.open("wss://example.test/2".into(), listener2.clone());
    ws.on_open(2);
    ws.on_closed(2, "done".into());
    ws.on_text(2, "late".into());
    assert_eq!(
        *listener2.events.lock().unwrap(),
        vec!["open", "closed:done"]
    );

    let proof = proof_network(net.clone(), system.clone());
    assert!(matches!(
        proof
            .open("wss://example.test/proof".into(), Vec::new(), 1000)
            .await
            .unwrap(),
        ProofSocketOpened::Refused { status: 403, .. }
    ));
    *net.proof_open_ok.lock().unwrap() = true;
    let ProofSocketOpened::Open { socket: proof_sock } = proof
        .open("wss://example.test/proof".into(), Vec::new(), 1000)
        .await
        .unwrap()
    else {
        panic!("expected open proof socket");
    };
    proof_sock
        .send(ProofFrame::Binary { data: vec![1, 2] })
        .await
        .unwrap();
    proof_sock
        .send(ProofFrame::Text {
            text: r#"{"reveal":"ok"}"#.into(),
        })
        .await
        .unwrap();
    assert_eq!(
        proof_sock.receive().await.unwrap(),
        Some(ProofFrame::Text {
            text: "proved".into()
        })
    );
    proof_sock.shutdown();
    assert_eq!(
        *net.proof_sent.lock().unwrap(),
        vec![
            (42, ProofFrame::Binary { data: vec![1, 2] }),
            (
                42,
                ProofFrame::Text {
                    text: r#"{"reveal":"ok"}"#.into()
                }
            ),
        ]
    );
    assert_eq!(*net.proof_shutdowns.lock().unwrap(), vec![42]);
    assert_eq!(proof.trust_roots(), vec![vec![0x30, 0x82]]);

    cookies.set_cookies("https://vtop.test".into(), vec!["a=1".into()]);
    assert_eq!(
        cookies.cookie("https://vtop.test".into()),
        Some("a=1".into())
    );
    cookies.flush();
    assert_eq!(*cookies.flushed.lock().unwrap(), 1);
    cookies.clear();
    assert_eq!(cookies.cookie("https://vtop.test".into()), None);

    let urls = url_opener(system.clone());
    urls.open("https://accounts.google.com".into());
    assert_eq!(
        *system.opened_urls.lock().unwrap(),
        vec!["https://accounts.google.com"]
    );
    assert!(system.connectivity().unmetered);
    system.on_platform_cleanup(PlatformCleanup::ClearWebViewCookies);
    system.on_platform_cleanup(PlatformCleanup::RescheduleBackgroundSync);
    assert_eq!(
        *system.cleanups.lock().unwrap(),
        vec![
            PlatformCleanup::ClearWebViewCookies,
            PlatformCleanup::RescheduleBackgroundSync,
        ]
    );
}

#[test]
fn core_new_wires_host_ports_and_ws_callbacks() {
    let dir = temp_dir("core-new");
    let files = dir.join("files");
    let cache = dir.join("cache");
    let ctx = FlowCtx {
        id: "f-1".into(),
        unattended: false,
    };
    let config = PlatformConfig {
        dev: DevConfig {
            session_reuse_minutes: 30,
            request_timeout_s: 30,
            debuggable: false,
            clock_shift_min: 0,
        },
        device_label: "Test Phone".into(),
        app_version_code: 3_002_607,
        app_version_name: "3.2.6".into(),
        install_channel: vmate_domain::client_config::InstallChannel::default(),
        proxy_only_origin: None,
    };
    let core = Core::new(
        ctx.id,
        files.to_string_lossy().into_owned(),
        cache.to_string_lossy().into_owned(),
        config,
        Arc::new(FakeNetPort::default()),
        Arc::new(FakeCookiePort::default()),
        Arc::new(FakeSecretPort::new(b"k1")),
        Arc::new(FakeSystemPort::new()),
    )
    .unwrap();
    assert_eq!(core.signed_in_user("f-2".into()), None);
    // Unknown socket IDs are safe no-ops.
    core.ws_on_open(999);
    core.ws_on_text(999, "ignored".into());
    core.ws_on_closed(999, "done".into());
    let _ = fs::remove_dir_all(dir);
}

#[derive(Default)]
struct RecordingPersistence {
    ops: Mutex<Vec<String>>,
}

impl crate::FsPersistence for RecordingPersistence {
    fn on_write(&self, path: &str, bytes: &[u8]) {
        self.ops
            .lock()
            .unwrap()
            .push(format!("write:{path}:{}", bytes.len()));
    }

    fn on_remove(&self, path: &str) {
        self.ops.lock().unwrap().push(format!("remove:{path}"));
    }

    fn on_remove_dir(&self, path: &str) {
        self.ops.lock().unwrap().push(format!("rmdir:{path}"));
    }
}

#[test]
fn in_memory_fs_preload_and_persistence_work_with_core_new_with_fs() {
    use std::path::Path;

    use crate::store::fs::FileSystem;
    use vmate_domain::policy::settings_rows::{SettingChange, TunableKey};

    let persistence = Arc::new(RecordingPersistence::default());
    let mem = Arc::new(crate::InMemoryFs::with_persistence(persistence.clone()));
    mem.preload(vec![(
        "/pwa/files/settings.json".into(),
        br#"{"haptics":false}"#.to_vec(),
    )]);
    assert!(
        persistence.ops.lock().unwrap().is_empty(),
        "preload must not emit persistence callbacks"
    );

    let config = PlatformConfig {
        proxy_only_origin: Some("https://proxy.pwa.test/".into()),
        ..PlatformConfig::default()
    };
    let core = Core::new_with_fs(
        "f-pwa".into(),
        "/pwa/files".into(),
        "/pwa/cache".into(),
        config,
        Arc::new(FakeNetPort::default()),
        Arc::new(FakeCookiePort::default()),
        Arc::new(FakeSecretPort::new(b"k1")),
        Arc::new(FakeSystemPort::new()),
        mem.clone(),
    )
    .unwrap();

    assert!(!core.settings_store().get().haptics);
    assert_eq!(
        core.route_status("f-r".into()).chosen,
        vmate_domain::policy::route_plan::Route::Proxy
    );

    core.settings_store().set(SettingChange::Tunable {
        key: TunableKey::FetchLanes,
        value: Some(12),
    });
    assert!(
        persistence
            .ops
            .lock()
            .unwrap()
            .iter()
            .any(|op| op.starts_with("write:/pwa/files/settings.json:")),
        "settings mutation should persist through FsPersistence"
    );

    mem.write_atomic(Path::new("/pwa/files/tmp.txt"), b"hi")
        .unwrap();
    mem.remove_file(Path::new("/pwa/files/tmp.txt")).unwrap();
    mem.create_dir_all(Path::new("/pwa/files/sub")).unwrap();
    mem.remove_dir_all(Path::new("/pwa/files/sub")).unwrap();

    let ops = persistence.ops.lock().unwrap().clone();
    assert!(ops.contains(&"write:/pwa/files/tmp.txt:2".to_owned()));
    assert!(ops.contains(&"remove:/pwa/files/tmp.txt".to_owned()));
    assert!(ops.contains(&"rmdir:/pwa/files/sub".to_owned()));
}
