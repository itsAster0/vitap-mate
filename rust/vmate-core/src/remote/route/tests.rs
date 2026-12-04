use std::sync::Mutex;

use vtop_client::client::HopResponse;

use super::*;
use crate::transport;

#[test]
fn route_and_proxy_files_keep_their_format() {
    for (route, file) in [
        (Route::Direct, r#"{"route":"direct"}"#),
        (Route::Proxy, r#"{"route":"proxy"}"#),
    ] {
        let stored = Stored {
            route: route.into(),
        };
        assert_eq!(serde_json::to_string(&stored).unwrap(), file);
        let read: Stored = serde_json::from_str(file).unwrap();
        assert_eq!(Route::from(read.route), route);
    }
    for legacy in [r#"{"route":"server"}"#, r#"{"route":"udp"}"#] {
        let read: Stored = serde_json::from_str(legacy).unwrap();
        assert_eq!(Route::from(read.route), Route::Direct, "{legacy}");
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
