use std::sync::Mutex;

use vtop_client::client::HopResponse;

use super::*;
use crate::store::fs::{FileSystem, Fs, InMemoryFs};
use crate::transport;

#[test]
fn route_and_proxy_files_keep_their_format() {
    for (route, file) in [
        (Route::Direct, r#"{"route":"direct"}"#),
        (Route::Proxy, r#"{"route":"proxy"}"#),
    ] {
        let stored = Stored { route };
        assert_eq!(serde_json::to_string(&stored).unwrap(), file);
        let read: Stored = serde_json::from_str(file).unwrap();
        assert_eq!(read.route, route);
    }
    let proxy =
        r#"{"server":"https://vmate.aster0.dev","url":"https://proxy.example","fetched":5}"#;
    let read: ProxyUrl = serde_json::from_str(proxy).unwrap();
    assert_eq!(serde_json::to_string(&read).unwrap(), proxy);
}

/// Answers every hop with 200, or the proxy's JSON 502 when it is down, and keeps its URL.
#[derive(Debug, Default)]
struct Hops {
    urls: Mutex<Vec<String>>,
    /// The proxy's own failure for hops to it.
    proxy_down: bool,
}

impl Transport for Hops {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        self.urls.lock().unwrap().push(hop.url.clone());
        let down = self.proxy_down && hop.url.starts_with(PROXY);
        Box::pin(async move {
            Ok(if down {
                let json = vec![("content-type".into(), "application/json".into())];
                HopResponse::whole(502, json, hop.url, b"{}".to_vec())
            } else {
                HopResponse::whole(200, Vec::new(), hop.url, Vec::new())
            })
        })
    }
}

const PROXY: &str = "https://proxy.test";

/// Three VTOP hops in one flow on `route`; the URLs they went to. `proxy` is the URL the server
/// gave; the core is returned for its state.
async fn three_hops(route: Route, proxy: Option<&str>, proxy_down: bool) -> (Vec<String>, Core) {
    let core = Core::for_test(std::env::temp_dir());
    {
        let mut state = core.shared.routes();
        state.plan.choose(route);
        state.proxy = proxy.map(|url| ProxyUrl {
            server: "https://edge.test".into(),
            url: url.into(),
            fetched: core.shared.unix_now(),
        });
    }
    let hops = Arc::new(Hops {
        proxy_down,
        ..Hops::default()
    });
    let routed = Routed(hops.clone(), core.shared.clone());
    transport::with_flow("f".into(), async {
        for _ in 0..3 {
            let hop = Hop {
                method: "GET".into(),
                url: format!("{DEFAULT_BASE_URL}/vtop/content"),
                headers: Vec::new(),
                body: Vec::new(),
                timeout: std::time::Duration::from_secs(1),
                connect_timeout: std::time::Duration::from_secs(1),
                download_to: None,
                retry: true,
            };
            let response = routed.send(hop).await.unwrap();
            assert!(
                response.url.starts_with(DEFAULT_BASE_URL),
                "{}",
                response.url
            );
        }
    })
    .await;
    let urls = hops.urls.lock().unwrap().clone();
    (urls, core)
}

fn skipped(core: &Core) -> Vec<Route> {
    let status = core.shared.routes().plan.status(core.shared.unix_now());
    status.skipped.iter().map(|skip| skip.route).collect()
}

#[tokio::test]
async fn proxy_routes_vtop_hops_through_the_proxy() {
    let (urls, core) = three_hops(Route::Proxy, Some(PROXY), false).await;
    assert!(
        urls.iter()
            .all(|url| url.starts_with(&format!("{PROXY}/vtop/")))
    );
    assert!(skipped(&core).is_empty());
}

#[tokio::test]
async fn direct_route_goes_straight_to_vtop() {
    let (urls, core) = three_hops(Route::Direct, Some(PROXY), false).await;
    assert!(urls.iter().all(|url| url.starts_with(DEFAULT_BASE_URL)));
    assert!(skipped(&core).is_empty());
}

#[tokio::test]
async fn a_failed_proxy_is_skipped_for_direct() {
    let (urls, core) = three_hops(Route::Proxy, Some(PROXY), true).await;
    // One try at the proxy, then every hop straight to VTOP.
    assert_eq!(urls.iter().filter(|url| url.starts_with(PROXY)).count(), 1);
    assert_eq!(urls.len(), 4);
    assert_eq!(skipped(&core), [Route::Proxy]);
}

#[tokio::test]
async fn no_proxy_from_the_server_goes_direct() {
    let (urls, core) = three_hops(Route::Proxy, None, false).await;
    assert!(urls.iter().all(|url| url.starts_with(DEFAULT_BASE_URL)));
    // Not skipped: the proxy may just not have been asked for yet.
    assert!(skipped(&core).is_empty());
}

#[test]
fn origins_swap_only_at_the_start() {
    assert_eq!(
        reorigin(
            "https://vtop.vitap.ac.in/vtop/login",
            DEFAULT_BASE_URL,
            PROXY
        ),
        "https://proxy.test/vtop/login"
    );
    assert_eq!(
        reorigin("/vtop/content", PROXY, DEFAULT_BASE_URL),
        "/vtop/content"
    );
}

#[derive(Debug)]
struct OutageHops {
    proxy_status: u16,
    direct_result: fn() -> Result<HopResponse, TransportError>,
    urls: Mutex<Vec<String>>,
}

impl Transport for OutageHops {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        self.urls.lock().unwrap().push(hop.url.clone());
        let is_proxy = hop.url.starts_with(PROXY);
        let status = self.proxy_status;
        let direct = self.direct_result;
        Box::pin(async move {
            if is_proxy {
                let json = vec![("content-type".into(), "application/json".into())];
                Ok(HopResponse::whole(status, json, hop.url, b"{}".to_vec()))
            } else {
                direct()
            }
        })
    }
}

fn content_hop() -> Hop {
    Hop {
        method: "GET".into(),
        url: format!("{DEFAULT_BASE_URL}/vtop/content"),
        headers: Vec::new(),
        body: Vec::new(),
        timeout: std::time::Duration::from_secs(1),
        connect_timeout: std::time::Duration::from_secs(1),
        download_to: None,
        retry: true,
    }
}

#[tokio::test]
async fn proxy_outage_is_preserved_when_direct_cannot_connect() {
    let core = Core::for_test(std::env::temp_dir());
    core.shared
        .set_proxy_for_test(PROXY, core.shared.unix_now());
    let hops = Arc::new(OutageHops {
        proxy_status: 502,
        direct_result: || Err(TransportError::Connect("connection refused".into())),
        urls: Mutex::default(),
    });
    let routed = Routed(hops.clone(), core.shared.clone());
    let response = transport::with_flow("f".into(), routed.send(content_hop()))
        .await
        .expect("proxy 502 should be preserved instead of Direct Connect error");
    assert_eq!(response.status, 502);
    assert_eq!(response.url, format!("{DEFAULT_BASE_URL}/vtop/content"));
    // Both routes were tried, and Data saver isn't falsely skipped when Direct failed too.
    assert_eq!(hops.urls.lock().unwrap().len(), 2);
    assert!(skipped(&core).is_empty());
}

#[tokio::test]
async fn proxy_outage_keeps_direct_timeout_error() {
    let core = Core::for_test(std::env::temp_dir());
    core.shared
        .set_proxy_for_test(PROXY, core.shared.unix_now());
    let hops = Arc::new(OutageHops {
        proxy_status: 502,
        direct_result: || Err(TransportError::Timeout("timed out".into())),
        urls: Mutex::default(),
    });
    let routed = Routed(hops, core.shared.clone());
    let err = transport::with_flow("f".into(), routed.send(content_hop()))
        .await
        .unwrap_err();
    assert!(err.is_timeout());
    assert!(skipped(&core).is_empty());
}

type Answer = Result<HopResponse, TransportError>;
/// A hop's URL and headers.
type Sent = (String, Vec<(String, String)>);

/// Answers each hop with `reply` and keeps what was sent.
struct Scripted<F> {
    reply: F,
    sent: Mutex<Vec<Sent>>,
}

impl<F> std::fmt::Debug for Scripted<F> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Scripted")
    }
}

impl<F: Fn(&Hop) -> Answer + Send + Sync> Transport for Scripted<F> {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        let answer = (self.reply)(&hop);
        self.sent.lock().unwrap().push((hop.url, hop.headers));
        Box::pin(async move { answer })
    }
}

fn post_hop(path: &str, body: &str, retry: bool) -> Hop {
    Hop {
        method: "POST".into(),
        url: format!("{DEFAULT_BASE_URL}{path}"),
        body: body.as_bytes().to_vec(),
        retry,
        ..content_hop()
    }
}

/// A core whose files are in memory.
fn memory_core() -> Core {
    let fs: Arc<dyn FileSystem> = Arc::new(InMemoryFs::new());
    let shared = Shared {
        fs: Fs::new(fs),
        ..Shared::default()
    };
    let core = Core::for_test_on("/route", shared);
    core.shared.fs.create_dir_all(&core.cache).unwrap();
    core
}

/// [`memory_core`] on the Proxy route.
fn proxy_core() -> Core {
    let core = memory_core();
    core.shared
        .set_proxy_for_test(PROXY, core.shared.unix_now());
    core.shared.routes().cache_path = Some(core.cache.join(PROXY_CACHE_FILE));
    core
}

/// The pages in the cache's file, `None` without one.
fn stored_pages(core: &Core) -> Option<Vec<StoredProxyEntry>> {
    let file = core
        .shared
        .fs
        .read_bytes(&core.cache.join(PROXY_CACHE_FILE));
    file.ok()
        .map(|bytes| serde_json::from_slice(&bytes).unwrap())
}

/// Sends `hops` in turn on `core`; the answers, and what went out.
async fn send_all(
    core: &Core,
    hops: Vec<Hop>,
    reply: impl Fn(&Hop) -> Answer + Send + Sync + 'static,
) -> (Vec<Answer>, Vec<Sent>) {
    let transport = Arc::new(Scripted {
        reply,
        sent: Mutex::default(),
    });
    let routed = Routed(transport.clone(), core.shared.clone());
    let mut answers = Vec::new();
    for hop in hops {
        answers.push(transport::with_flow("f".into(), routed.send(hop)).await);
    }
    let sent = transport.sent.lock().unwrap().clone();
    (answers, sent)
}

fn tagged(hop: &Hop, etag: &str, body: &str) -> Answer {
    let headers = vec![("etag".into(), etag.into())];
    let body = body.as_bytes().to_vec();
    Ok(HopResponse::whole(200, headers, hop.url.clone(), body))
}

fn sent_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let found = headers.iter().find(|(key, _)| key == name);
    found.map(|(_, value)| value.as_str())
}

#[test]
fn trimmed_paths_match_the_worker() {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../vmate-shared/vectors/proxy_trim.json"
    ))
    .unwrap();
    let mut shared: Vec<&str> = vectors["paths"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let mut ours = TRIMMED_PATHS.to_vec();
    shared.sort_unstable();
    ours.sort_unstable();
    assert_eq!(ours, shared);
}

#[tokio::test]
async fn a_write_is_never_sent_twice() {
    let failures: [fn(&Hop) -> Answer; 4] = [
        |_| Err(TransportError::Timeout("read timed out".into())),
        // How Android reports a reset connection as well as a refused one.
        |_| Err(TransportError::Connect("connection reset".into())),
        |_| Err(TransportError::Other("broken".into())),
        |hop| {
            let json = vec![("content-type".into(), "application/json".into())];
            Ok(HopResponse::whole(
                504,
                json,
                hop.url.clone(),
                b"{}".to_vec(),
            ))
        },
    ];
    for (index, fail) in failures.into_iter().enumerate() {
        for (retry, sends) in [(false, 1), (true, 2)] {
            let core = proxy_core();
            let hop = post_hop("/vtop/hostel/saveOutingForm", "a=1", retry);
            let (answers, sent) = send_all(&core, vec![hop], move |hop| {
                if hop.url.starts_with(PROXY) {
                    fail(hop)
                } else {
                    tagged(hop, "direct", "ok")
                }
            })
            .await;
            assert_eq!(sent.len(), sends, "failure {index}, retry {retry}");
            let ok = answers[0].as_ref().is_ok_and(|answer| answer.status == 200);
            assert_eq!(ok, retry, "failure {index}");
        }
    }
}

#[tokio::test]
async fn a_once_only_get_still_falls_back_to_direct() {
    let core = proxy_core();
    let mut hop = content_hop();
    hop.retry = false;
    let (answers, sent) = send_all(&core, vec![hop], |hop| {
        if hop.url.starts_with(PROXY) {
            Err(TransportError::Connect("refused".into()))
        } else {
            tagged(hop, "direct", "ok")
        }
    })
    .await;
    assert!(answers[0].is_ok());
    assert_eq!(sent.len(), 2);
}

#[tokio::test]
async fn only_listed_pages_are_trimmed_and_kept() {
    let otp = "--B\r\nContent-Disposition: form-data; name=\"otpCode\"\r\n\r\n123456\r\n--B--\r\n";
    let core = proxy_core();
    let hops = vec![
        post_hop("/vtop/validateSecurityOtp", otp, false),
        post_hop("/vtop/hostel/saveOutingForm", "a=1", false),
        post_hop("/vtop/hostel/StudentWeekendOuting", "a=1", true),
        post_hop("/vtop/processViewTimeTable?x=1", "a=1", true),
        post_hop("/vtop/processViewTimeTable", "a=1", true),
    ];
    let (_, sent) = send_all(&core, hops, |hop| tagged(hop, "\"w/1\"", "page")).await;
    let asked: Vec<_> = sent
        .iter()
        .map(|(_, headers)| sent_header(headers, "x-vmate-optimize").is_some())
        .collect();
    assert_eq!(asked, [false, false, false, false, true]);
    let stored = stored_pages(&core).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].key, "POST|/vtop/processViewTimeTable|a=1");
}

#[tokio::test]
async fn a_304_answers_with_the_page_kept_when_it_was_asked() {
    let core = proxy_core();
    let page = |csrf: &str| {
        let body = format!("_csrf={csrf}&semesterSubId=S");
        post_hop("/vtop/processViewTimeTable", &body, true)
    };
    let shared = core.shared.clone();
    let (answers, sent) = send_all(&core, vec![page("a"), page("b")], move |hop| {
        if sent_header(&hop.headers, "if-none-match").is_none() {
            return tagged(hop, "\"w/1\"", "page");
        }
        // Evicted while the request was on its way.
        shared.routes().cache.clear();
        Ok(HopResponse::whole(
            304,
            Vec::new(),
            hop.url.clone(),
            Vec::new(),
        ))
    })
    .await;
    assert_eq!(sent.len(), 2, "both through the proxy, nothing sent again");
    assert_eq!(sent_header(&sent[1].1, "if-none-match"), Some("\"w/1\""));
    for answer in answers {
        let answer = answer.unwrap();
        assert_eq!(answer.status, 200);
        assert!(answer.url.starts_with(DEFAULT_BASE_URL));
        assert_eq!(answer.bytes().await.unwrap(), b"page");
    }
}

#[tokio::test]
async fn a_page_that_lands_after_sign_out_is_not_kept() {
    let core = proxy_core();
    let shared = core.shared.clone();
    let hop = post_hop("/vtop/processViewTimeTable", "a=1", true);
    let (answers, _) = send_all(&core, vec![hop], move |hop| {
        forget(&shared);
        tagged(hop, "\"w/1\"", "private")
    })
    .await;
    assert!(answers[0].is_ok());
    assert!(core.shared.routes().cache.snapshot_stored().is_empty());
    assert!(stored_pages(&core).is_none());
}

#[test]
fn pages_older_builds_kept_outside_the_list_are_dropped() {
    let core = memory_core();
    let path = core.cache.join(PROXY_CACHE_FILE);
    let entry = |key: &str| json!({ "key": key, "etag": "e", "body": "b" });
    let old = json!([
        entry("POST|/vtop/validateSecurityOtp|otpCode=123456"),
        entry("POST|/vtop/processViewTimeTable|a=1"),
    ]);
    core.shared
        .fs
        .write_atomic(&path, old.to_string().as_bytes())
        .unwrap();
    load(&core);
    let stored = stored_pages(&core).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].key, "POST|/vtop/processViewTimeTable|a=1");
}

fn proxy_only_core() -> Core {
    let fs: Arc<dyn FileSystem> = Arc::new(InMemoryFs::new());
    let shared = Shared {
        fs: Fs::new(fs),
        proxy_only_origin: Some(PROXY.into()),
        ..Shared::default()
    };
    let core = Core::for_test_on("/route-proxy-only", shared);
    core.shared.fs.create_dir_all(&core.cache).unwrap();
    load(&core);
    core
}

#[tokio::test]
async fn proxy_only_routes_all_vtop_hops_including_head_and_downloads_with_optimization() {
    let core = proxy_only_core();
    // Even if feature flag is off, proxy-only mode must still route through proxy_only_origin.
    core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags {
        proxy: false,
        ..vmate_domain::shell::FeatureFlags::all_enabled()
    });
    assert_eq!(core.route_status("f".into()).chosen, Route::Proxy);
    assert!(core.set_route("f".into(), Route::Direct).is_err());

    let head_hop = Hop {
        method: "HEAD".into(),
        url: format!("{DEFAULT_BASE_URL}/vtop/download/file.pdf"),
        ..content_hop()
    };
    let download_hop = Hop {
        method: "GET".into(),
        url: format!("{DEFAULT_BASE_URL}/vtop/download/file.pdf"),
        download_to: Some(std::path::PathBuf::from("/tmp/file.pdf")),
        ..content_hop()
    };
    let trimmed_1 = post_hop("/vtop/processViewTimeTable", "semesterSubId=S", true);
    let trimmed_2 = post_hop("/vtop/processViewTimeTable", "semesterSubId=S", true);

    let (mut answers, sent) = send_all(
        &core,
        vec![head_hop, download_hop, trimmed_1, trimmed_2],
        |hop| {
            if sent_header(&hop.headers, "if-none-match").is_some() {
                return Ok(HopResponse::whole(
                    304,
                    Vec::new(),
                    hop.url.clone(),
                    Vec::new(),
                ));
            }
            tagged(hop, "\"w/9\"", "trimmed-body")
        },
    )
    .await;

    assert_eq!(sent.len(), 4);
    assert!(sent.iter().all(|(url, _)| url.starts_with(PROXY)));
    // HEAD and download_to must not ask for HTML trimming; trimmed path must send optimize + ETag.
    assert!(sent_header(&sent[0].1, "x-vmate-optimize").is_none());
    assert!(sent_header(&sent[1].1, "x-vmate-optimize").is_none());
    assert_eq!(sent_header(&sent[2].1, "x-vmate-optimize"), Some("1"));
    assert_eq!(sent_header(&sent[3].1, "x-vmate-optimize"), Some("1"));
    assert_eq!(sent_header(&sent[3].1, "if-none-match"), Some("\"w/9\""));
    let body = answers.pop().unwrap().unwrap();
    assert_eq!(body.status, 200);
    assert_eq!(body.bytes().await.unwrap(), b"trimmed-body");
}

#[tokio::test]
async fn proxy_only_never_skips_proxy_or_falls_back_to_direct() {
    let core = proxy_only_core();
    let (answers, sent) = send_all(&core, vec![content_hop(), content_hop()], |hop| {
        if hop.url.starts_with(PROXY) {
            Err(TransportError::Connect("proxy unreachable".into()))
        } else {
            tagged(hop, "direct", "unexpected-direct")
        }
    })
    .await;

    assert_eq!(sent.len(), 2);
    assert!(sent.iter().all(|(url, _)| url.starts_with(PROXY)));
    assert!(answers[0].is_err());
    assert!(answers[1].is_err());
    assert!(skipped(&core).is_empty());

    // JSON 502 outage is returned directly without attempting Direct or skipping Proxy.
    let (answers, sent) = send_all(&core, vec![content_hop()], |hop| {
        let json = vec![("content-type".into(), "application/json".into())];
        Ok(HopResponse::whole(
            502,
            json,
            hop.url.clone(),
            b"{}".to_vec(),
        ))
    })
    .await;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].0.starts_with(PROXY));
    assert_eq!(answers[0].as_ref().unwrap().status, 502);
    assert!(skipped(&core).is_empty());

    // Sign-out keeps Proxy chosen in proxy-only mode.
    forget(&core.shared);
    assert_eq!(core.route_status("f".into()).chosen, Route::Proxy);
}
