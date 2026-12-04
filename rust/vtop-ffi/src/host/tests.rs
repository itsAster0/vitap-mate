use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use vtop_shared::base64::{Engine as _, engine::general_purpose::STANDARD};

use super::{
    ACCOUNT_PASSWORD_ALIAS, CookiePort, Host, NetPort, PlatformCleanup, SecretOpen, SecretPort,
    SystemPort, convex_network, http_transport, password_cipher, proof_network, secret_box,
    shared_cookies, udp_network, url_opener,
};
use crate::convex::{ConvexSocket, ConvexSocketListener};
use crate::events::SecretError;
use crate::otp::{OtpChallenge, OtpListener};
use crate::remote::account_proof::ProofOpened;
use crate::remote::udp::{Datagram, UdpSocket};
use crate::store::account::{Opening, Sealing};
use crate::transport::{Header, HttpRequest, HttpResponse, TransportError};
use crate::{Core, Platform};
use vmate_domain::contract::DevConfig;
use vmate_domain::contract::FlowCtx;
use vmate_domain::contract::ProofConnectivity;

static SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("vtop-ffi-host-{tag}-{}-{n}", std::process::id()));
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

struct DummyConvexSocket;

impl ConvexSocket for DummyConvexSocket {
    fn send(&self, _text: String) -> bool {
        true
    }

    fn disconnect(&self) {}
}

struct DummyUdpSocket;

#[async_trait::async_trait]
impl UdpSocket for DummyUdpSocket {
    async fn send(&self, _ip: String, _port: u16, _data: Vec<u8>) -> Result<(), TransportError> {
        Ok(())
    }

    async fn receive(&self, _timeout_ms: u32) -> Result<Option<Datagram>, TransportError> {
        Ok(None)
    }

    fn shutdown(&self) {}
}

#[derive(Default)]
struct FakeNetPort {
    ws_urls: Mutex<Vec<String>>,
    resolved_hosts: Mutex<Vec<String>>,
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

    fn ws_open(
        &self,
        url: String,
        _listener: Arc<dyn ConvexSocketListener>,
    ) -> Arc<dyn ConvexSocket> {
        self.ws_urls.lock().unwrap().push(url);
        Arc::new(DummyConvexSocket)
    }

    async fn proof_ws_open(
        &self,
        _url: String,
        _headers: Vec<Header>,
        _timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError> {
        Ok(ProofOpened::Refused {
            status: 403,
            body: b"nope".to_vec(),
        })
    }

    fn udp_open(&self) -> Arc<dyn UdpSocket> {
        Arc::new(DummyUdpSocket)
    }

    async fn udp_resolve(&self, host: String, _timeout_ms: u32) -> Vec<String> {
        self.resolved_hosts.lock().unwrap().push(host);
        vec!["127.0.0.1".into()]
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

struct NoopOtp;

impl OtpListener for NoopOtp {
    fn on_challenge(&self, _challenge: Option<OtpChallenge>) {}
}

struct NoopConvexListener;

impl ConvexSocketListener for NoopConvexListener {
    fn on_open(&self) {}
    fn on_text(&self, _text: String) {}
    fn on_closed(&self, _reason: String) {}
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

    let http = http_transport(net.clone());
    let resp = http
        .send(HttpRequest {
            method: "POST".into(),
            url: "https://example.test/x".into(),
            headers: Vec::new(),
            body: b"hi".to_vec(),
            timeout_ms: 1000,
            connect_timeout_ms: 1000,
            download_to: None,
        })
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"hi");

    let convex = convex_network(net.clone());
    let _sock = convex.open("wss://example.test".into(), Arc::new(NoopConvexListener));
    assert_eq!(*net.ws_urls.lock().unwrap(), vec!["wss://example.test"]);

    let proof = proof_network(net.clone(), system.clone());
    assert!(matches!(
        proof
            .open("wss://example.test/proof".into(), Vec::new(), 1000)
            .await
            .unwrap(),
        ProofOpened::Refused { status: 403, .. }
    ));
    assert_eq!(proof.trust_roots(), vec![vec![0x30, 0x82]]);

    let udp = udp_network(net.clone());
    let _udp_sock = udp.open().unwrap();
    assert_eq!(
        udp.resolve("gw.example.test".into(), 500).await.unwrap(),
        vec!["127.0.0.1"]
    );

    let shared = shared_cookies(cookies.clone());
    shared.set_cookies("https://vtop.test".into(), vec!["a=1".into()]);
    assert_eq!(
        shared.cookie("https://vtop.test".into()),
        Some("a=1".into())
    );
    shared.flush();
    assert_eq!(*cookies.flushed.lock().unwrap(), 1);
    shared.clear();
    assert_eq!(shared.cookie("https://vtop.test".into()), None);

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
fn core_new_wires_host_ports_and_flow_ctx() {
    let dir = temp_dir("core-new");
    let files = dir.join("files");
    let cache = dir.join("cache");
    let ctx = FlowCtx {
        id: "f-1".into(),
        unattended: false,
    };
    let platform = Platform {
        host: Host {
            net: Arc::new(FakeNetPort::default()),
            cookies: Arc::new(FakeCookiePort::default()),
            secrets: Arc::new(FakeSecretPort::new(b"k1")),
            system: Arc::new(FakeSystemPort::new()),
        },
        otp: Arc::new(NoopOtp),
        dev: DevConfig {
            session_reuse_minutes: 30,
            request_timeout_s: 30,
            debuggable: false,
            clock_shift_min: 0,
        },
        device_label: "Test Phone".into(),
    };
    let core = Core::new(
        ctx.id,
        files.to_string_lossy().into_owned(),
        cache.to_string_lossy().into_owned(),
        platform,
    )
    .unwrap();
    assert_eq!(core.signed_in_user("f-2".into()), None);
    let _ = fs::remove_dir_all(dir);
}
