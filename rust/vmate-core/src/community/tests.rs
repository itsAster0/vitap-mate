//! Community projects on a simulated runtime and disk: Convex `community:page` and
//! `community:preview` in memory, and icons over a fake HTTP transport.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use serde_json::{Value, json};
use vtop_client::client::{Hop, HopFuture, HopResponse, Transport, TransportError};

use super::{FILE, MAX_BYTES};
use crate::remote::backend::{Backend, Kind, LiveListener, OnUpdate};
use crate::runtime::{ManualClock, Runtime};
use crate::store::fs::InMemoryFs;
use crate::{Core, STUDENT_FILES, Shared};
use convex_client::{CallError, Served};
use vmate_domain::community::CommunityPage;
use vmate_domain::guides::GuideError;
use vmate_domain::server::{LiveError, LiveTopic};

const SERVER: &str = "https://vmate.test.example";
const NOW_MS: i64 = 1_800_000_000_000;
const ICON_A: &str = "0123456789abcdef0123456789abcdef";
const ICON_B: &str = "fedcba9876543210fedcba9876543210";
const MAX_ICON_BYTES: usize = 2 * 1024 * 1024;

fn project(id: &str, url: &str, icon: Option<&str>) -> Value {
    json!({ "id": id, "name": format!("Project {id}"), "maker": "Student", "kind": "app",
            "url": url, "size": "card", "icon": icon, "until": null })
}

fn page(projects: Vec<Value>) -> Value {
    json!({ "schema": 1, "revision": 1, "title": "Community projects", "showOnMore": true,
            "top": null, "sections": [{ "id": "s1", "title": null, "projects": projects }] })
}

fn ids(page: &CommunityPage) -> Vec<String> {
    page.sections
        .iter()
        .flat_map(|s| &s.rows)
        .flat_map(|r| &r.projects)
        .map(|p| p.id.clone())
        .collect()
}

/// Convex answering `community:page` and `community:preview` (code `GOODCODE`).
#[derive(Default)]
struct Answers {
    page: Option<Value>,
    draft: Option<Value>,
    offline: bool,
    calls: Vec<(String, Value)>,
    watches: Vec<(u64, OnUpdate)>,
    next_watch: u64,
}

#[derive(Default)]
struct CommunityBackend(Mutex<Answers>);

impl CommunityBackend {
    fn set_page(&self, page: Option<Value>) {
        self.0.lock().unwrap().page = page;
    }

    fn push_page(&self, page: Value) {
        let mut state = self.0.lock().unwrap();
        state.page = Some(page.clone());
        for (_, on_update) in &state.watches {
            on_update(Ok(page.clone()));
        }
    }

    fn set_offline(&self, offline: bool) {
        self.0.lock().unwrap().offline = offline;
    }

    fn calls(&self) -> Vec<(String, Value)> {
        self.0.lock().unwrap().calls.clone()
    }
}

impl Backend for CommunityBackend {
    fn run<'a>(
        &'a self,
        _kind: Kind,
        path: &'a str,
        args: Value,
    ) -> BoxFuture<'a, (Result<Value, CallError>, Served)> {
        let mut state = self.0.lock().unwrap();
        state.calls.push((path.to_owned(), args.clone()));
        let result = match path {
            _ if state.offline => Err(CallError::Closed),
            "community:page" => state
                .page
                .clone()
                .ok_or_else(|| CallError::Message("no page".into())),
            "community:preview" if args["code"] == "GOODCODE" => {
                Ok(state.draft.clone().unwrap_or(Value::Null))
            }
            "community:preview" => Ok(Value::Null),
            _ => Err(CallError::Message(format!("unexpected path: {path}"))),
        };
        Box::pin(async move { (result, Served::Server) })
    }

    fn set_auth(&self, _jwt: Option<String>) {}

    fn watch(&self, path: &str, _args: Value, on_update: OnUpdate) -> u64 {
        let mut state = self.0.lock().unwrap();
        state.next_watch += 1;
        let id = state.next_watch;
        if path != "community:page" {
            return id;
        }
        let current = state.page.clone();
        if let Some(page) = current {
            on_update(Ok(page));
        }
        state.watches.push((id, on_update));
        id
    }

    fn unwatch(&self, id: u64) {
        self.0.lock().unwrap().watches.retain(|(w, _)| *w != id);
    }
}

/// Icons: each `GET` answers with the queued body (none left: unreachable).
#[derive(Default)]
struct Http {
    urls: Mutex<Vec<String>>,
    bodies: Mutex<VecDeque<Vec<u8>>>,
}

impl fmt::Debug for Http {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Http")
    }
}

impl Http {
    fn reply(&self, body: Vec<u8>) {
        self.bodies.lock().unwrap().push_back(body);
    }

    fn urls(&self) -> Vec<String> {
        self.urls.lock().unwrap().clone()
    }
}

impl Transport for Http {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        self.urls.lock().unwrap().push(hop.url.clone());
        let body = self.bodies.lock().unwrap().pop_front();
        Box::pin(async move {
            match body {
                Some(body) => Ok(HopResponse::whole(200, Vec::new(), hop.url, body)),
                None => Err(TransportError::Connect("unreachable".into())),
            }
        })
    }
}

struct Phone {
    core: Arc<Core>,
    runtime: Arc<Runtime>,
    fs: Arc<InMemoryFs>,
    backend: Arc<CommunityBackend>,
    http: Arc<Http>,
}

impl Phone {
    /// The app opened on `fs` with `server` set (None: no server).
    fn boot_on(fs: Arc<InMemoryFs>, server: Option<&str>) -> Self {
        if let Some(server) = server {
            fs.write_raw(
                PathBuf::from("data").join(crate::remote::edge::SERVER_FILE),
                format!("{server}\n").as_bytes(),
            );
        }
        let clock = Arc::new(ManualClock::at(NOW_MS));
        let runtime = Arc::new(Runtime::simulated(clock));
        let mut shared = Shared::for_sim(fs.clone(), runtime.clone());
        let backend = Arc::new(CommunityBackend::default());
        shared
            .backend
            .lock()
            .unwrap()
            .set_backend_for_sim(backend.clone());
        let http = Arc::new(Http::default());
        shared.http = Some(http.clone());
        let core =
            Core::open_with_fs_and_runtime("data", "cache", fs.clone(), runtime.clone(), shared)
                .unwrap();
        Self {
            core,
            runtime,
            fs,
            backend,
            http,
        }
    }

    fn boot() -> Self {
        Self::boot_on(Arc::new(InMemoryFs::new()), Some(SERVER))
    }

    /// Runs `work` on the core's runtime to its end.
    fn run<T: Send + 'static>(&self, work: impl Future<Output = T> + Send + 'static) -> T {
        let done = Arc::new(Mutex::new(None));
        let out = done.clone();
        let _task = self.runtime.spawn("test", async move {
            let value = work.await;
            *out.lock().unwrap() = Some(value);
        });
        for _ in 0..200 {
            self.runtime.step_all();
            let value = done.lock().unwrap().take();
            if let Some(value) = value {
                return value;
            }
        }
        panic!("not done");
    }

    fn fetch(&self) -> Result<CommunityPage, GuideError> {
        let core = self.core.clone();
        self.run(async move { core.fetch_community("f".into()).await })
    }

    fn fetch_icon(&self, icon: &str) -> Result<String, GuideError> {
        let (core, icon) = (self.core.clone(), icon.to_owned());
        self.run(async move { core.fetch_community_icon("f".into(), icon).await })
    }

    fn draft(&self, code: &str) -> Result<Option<CommunityPage>, GuideError> {
        let (core, code) = (self.core.clone(), code.to_owned());
        self.run(async move { core.fetch_community_draft("f".into(), code).await })
    }

    fn open(&self, id: &str, url: &str, agreed: bool) -> bool {
        self.core
            .open_community("f".into(), id.into(), url.into(), agreed)
    }

    fn stored(&self) -> Option<Vec<u8>> {
        self.fs.read_raw(PathBuf::from("data").join(FILE))
    }

    fn icon_path(icon: &str) -> PathBuf {
        PathBuf::from("cache").join("community").join(icon)
    }
}

#[test]
fn the_kept_page_shows_without_internet_and_survives_every_failure() {
    let fs = Arc::new(InMemoryFs::new());
    let phone = Phone::boot_on(fs.clone(), Some(SERVER));
    assert_eq!(phone.core.cached_community(), None);
    phone.backend.set_page(Some(page(vec![project(
        "p1",
        "https://one.example/",
        None,
    )])));
    assert_eq!(ids(&phone.fetch().unwrap()), ["p1"]);

    let good = phone.stored().unwrap();
    let kept = |phone: &Phone| ids(&phone.core.cached_community().unwrap());
    let failures: [(&str, Option<Value>, GuideError); 4] = [
        ("call failed", None, GuideError::Unreachable),
        (
            "bad answer",
            Some(json!({ "schema": 1 })),
            GuideError::Unreachable,
        ),
        (
            "schema 2",
            Some(json!({ "schema": 2, "sections": [] })),
            GuideError::NeedsUpdate,
        ),
        (
            "over 256 KB",
            Some(page(vec![json!({
                "id": "big", "name": "Big", "url": "https://big.example/",
                "description": "x".repeat(MAX_BYTES),
            })])),
            GuideError::Unreachable,
        ),
    ];
    for (name, answer, error) in failures {
        phone.backend.set_page(answer);
        assert_eq!(phone.fetch(), Err(error), "{name}");
        assert_eq!(phone.stored().as_ref(), Some(&good), "{name}");
        assert_eq!(kept(&phone), ["p1"], "{name}");
    }

    phone.backend.set_offline(true);
    assert_eq!(phone.fetch(), Err(GuideError::Unreachable));
    // The app opened again with no internet still shows it.
    let again = Phone::boot_on(fs, Some(SERVER));
    again.backend.set_offline(true);
    assert_eq!(kept(&again), ["p1"]);
}

#[test]
fn an_unchanged_page_is_not_written_again() {
    let phone = Phone::boot();
    phone.backend.set_page(Some(page(vec![project(
        "p1",
        "https://one.example/",
        None,
    )])));
    phone.fetch().unwrap();
    // A marker the app doesn't write: gone only if the file is written again.
    let mut marked: Value = serde_json::from_slice(&phone.stored().unwrap()).unwrap();
    marked["marker"] = json!(1);
    phone.fs.write_raw(
        PathBuf::from("data").join(FILE),
        &serde_json::to_vec(&marked).unwrap(),
    );
    phone.fetch().unwrap();
    let stored: Value = serde_json::from_slice(&phone.stored().unwrap()).unwrap();
    assert_eq!(stored["marker"], 1);
}

#[test]
fn another_servers_copy_is_not_shown_and_no_server_is_unreachable() {
    let fs = Arc::new(InMemoryFs::new());
    let phone = Phone::boot_on(fs.clone(), Some("https://other.example"));
    phone.backend.set_page(Some(page(vec![project(
        "p1",
        "https://one.example/",
        None,
    )])));
    phone.fetch().unwrap();
    assert!(phone.core.cached_community().is_some());

    let moved = Phone::boot_on(fs, Some(SERVER));
    assert_eq!(moved.core.cached_community(), None);

    if crate::remote::edge::compiled_server().is_none() {
        let none = Phone::boot_on(Arc::new(InMemoryFs::new()), None);
        none.backend.set_page(Some(page(vec![project(
            "p1",
            "https://one.example/",
            None,
        )])));
        assert_eq!(none.fetch(), Err(GuideError::Unreachable));
        assert_eq!(none.draft("GOODCODE"), Err(GuideError::Unreachable));
        assert_eq!(none.fetch_icon(ICON_A), Err(GuideError::Unreachable));
        assert!(none.backend.calls().is_empty());
    }
}

#[test]
fn an_icon_downloads_once_and_a_huge_one_is_refused() {
    let phone = Phone::boot();
    phone.http.reply(b"png".to_vec());
    assert_eq!(phone.core.cached_community_icon(ICON_A.into()), None);
    let path = phone.fetch_icon(ICON_A).unwrap();
    assert_eq!(PathBuf::from(&path), Phone::icon_path(ICON_A));
    assert_eq!(
        phone.http.urls(),
        [format!("{SERVER}/community/icons/{ICON_A}")]
    );
    assert_eq!(phone.fs.read_raw(Phone::icon_path(ICON_A)).unwrap(), b"png");

    // Kept: never asked for again.
    assert_eq!(phone.fetch_icon(ICON_A).unwrap(), path);
    assert_eq!(phone.core.cached_community_icon(ICON_A.into()), Some(path));
    assert_eq!(phone.http.urls().len(), 1);

    phone.http.reply(vec![b'x'; MAX_ICON_BYTES + 1]);
    assert_eq!(phone.fetch_icon(ICON_B), Err(GuideError::Unreachable));
    assert_eq!(phone.fs.read_raw(Phone::icon_path(ICON_B)), None);
    assert_eq!(phone.core.cached_community_icon(ICON_B.into()), None);

    // A name that would leave the folder is never asked for.
    for bad in ["", "../x", "a/b", &"a".repeat(65)] {
        assert_eq!(phone.fetch_icon(bad), Err(GuideError::Unreachable), "{bad}");
        assert_eq!(phone.core.cached_community_icon(bad.into()), None, "{bad}");
    }
    assert_eq!(phone.http.urls().len(), 2);
}

#[test]
fn icons_the_page_no_longer_names_go_only_after_a_good_page() {
    let phone = Phone::boot();
    for icon in [ICON_A, ICON_B, "leftover"] {
        phone.fs.write_raw(Phone::icon_path(icon), b"png");
    }
    phone.backend.set_page(Some(page(vec![
        project("p1", "https://one.example/", Some(ICON_A)),
        project("p2", "https://two.example/", Some(ICON_B)),
    ])));
    phone.fetch().unwrap();
    assert!(phone.fs.read_raw(Phone::icon_path("leftover")).is_none());

    phone.backend.set_page(None);
    assert!(phone.fetch().is_err());
    assert!(phone.fs.read_raw(Phone::icon_path(ICON_B)).is_some());

    phone.backend.set_page(Some(page(vec![project(
        "p1",
        "https://one.example/",
        Some(ICON_A),
    )])));
    phone.fetch().unwrap();
    assert!(phone.fs.read_raw(Phone::icon_path(ICON_A)).is_some());
    assert!(phone.fs.read_raw(Phone::icon_path(ICON_B)).is_none());
}

#[test]
fn the_first_open_asks_and_a_new_host_asks_once_more() {
    let phone = Phone::boot();
    let (one, moved) = ("https://one.example/app", "https://elsewhere.example/");
    phone.backend.set_page(Some(page(vec![
        project("p1", one, None),
        project("p2", "https://two.example/", None),
    ])));
    phone.fetch().unwrap();

    assert!(!phone.open("p1", one, false));
    assert!(phone.open("p1", one, true));
    assert!(phone.open("p1", "https://one.example/other", false));
    assert!(!phone.open("p1", moved, false));
    assert!(phone.open("p1", moved, true));
    assert!(phone.open("p1", moved, false));
    assert!(phone.open("p2", "https://two.example/", true));

    // p2 leaves the page: its entry goes, so it asks again if it comes back.
    phone
        .backend
        .set_page(Some(page(vec![project("p1", moved, None)])));
    phone.fetch().unwrap();
    let stored: Value = serde_json::from_slice(&phone.stored().unwrap()).unwrap();
    assert_eq!(
        serde_json::from_value::<BTreeMap<String, String>>(stored["opened"].clone()).unwrap(),
        BTreeMap::from([("p1".to_owned(), "elsewhere.example".to_owned())])
    );
    assert!(!phone.open("p2", "https://two.example/", false));
    assert!(phone.open("p1", moved, false));
}

#[test]
fn a_draft_is_shown_and_never_kept() {
    let phone = Phone::boot();
    phone.backend.set_page(Some(page(vec![project(
        "p1",
        "https://one.example/",
        None,
    )])));
    phone.fetch().unwrap();
    let before = phone.stored();
    phone.backend.0.lock().unwrap().draft =
        Some(page(vec![project("d1", "https://draft.example/", None)]));

    assert_eq!(ids(&phone.draft("GOODCODE").unwrap().unwrap()), ["d1"]);
    assert_eq!(phone.draft("WRONG").unwrap(), None);
    assert_eq!(phone.stored(), before);
    assert_eq!(ids(&phone.core.cached_community().unwrap()), ["p1"]);
    let preview = phone
        .backend
        .calls()
        .into_iter()
        .find(|(path, _)| path == "community:preview")
        .unwrap();
    assert_eq!(preview.1, json!({ "code": "GOODCODE" }));
}

#[test]
fn sign_out_keeps_the_page() {
    let phone = Phone::boot();
    phone.backend.set_page(Some(page(vec![project(
        "p1",
        "https://one.example/",
        None,
    )])));
    phone.fetch().unwrap();
    assert!(phone.open("p1", "https://one.example/", true));
    phone.core.forget(&STUDENT_FILES);
    assert!(phone.stored().is_some());
    assert!(phone.core.cached_community().is_some());
    assert!(phone.open("p1", "https://one.example/", false));
}

#[test]
fn live_change_updates_and_keeps_the_new_page() {
    #[derive(Default)]
    struct Heard(Mutex<usize>);
    impl LiveListener for Heard {
        fn on_change(&self) {
            *self.0.lock().unwrap() += 1;
        }
        fn on_error(&self, _error: LiveError) {}
    }

    let phone = Phone::boot();
    phone.backend.set_page(Some(page(vec![project(
        "p1",
        "https://one.example/",
        None,
    )])));
    assert_eq!(ids(&phone.fetch().unwrap()), ["p1"]);

    phone.core.app_shown("f".into(), true);
    let heard = Arc::new(Heard::default());
    let core = phone.core.clone();
    let listener = heard.clone();
    let watch = phone
        .run(async move {
            core.live_watch("f".into(), LiveTopic::Community, listener)
                .await
        })
        .unwrap();
    assert_eq!(*heard.0.lock().unwrap(), 1);

    phone
        .backend
        .push_page(page(vec![project("p2", "https://two.example/", None)]));
    assert_eq!(*heard.0.lock().unwrap(), 2);
    assert_eq!(ids(&phone.fetch().unwrap()), ["p2"]);
    assert_eq!(ids(&phone.core.cached_community().unwrap()), ["p2"]);
    watch.stop();
}

#[test]
fn upvotes_do_not_prompt_when_unlinked_and_sign_out_clears_votes_only() {
    let phone = Phone::boot();
    phone.backend.set_page(Some(page(vec![project(
        "p1",
        "https://one.example/",
        None,
    )])));
    assert_eq!(
        phone.fetch().unwrap().sections[0].rows[0].projects[0].upvotes,
        0
    );

    // Unlinked / signed out: fetch_community_upvotes returns empty without calling the server.
    let core = phone.core.clone();
    let mine = phone
        .run(async move { core.fetch_community_upvotes("f".into()).await })
        .unwrap();
    assert!(mine.is_empty());
    assert!(
        !phone
            .backend
            .calls()
            .iter()
            .any(|(path, _)| path == "community:myUpvotes")
    );

    // Recording an upvote updates both votes cache and cached page count.
    phone.core.record_community_upvote(SERVER, "p1", true, 5);
    assert_eq!(phone.core.cached_community_upvotes(), vec!["p1".to_owned()]);
    assert_eq!(
        phone.core.cached_community().unwrap().sections[0].rows[0].projects[0].upvotes,
        5
    );

    // Toggling off clears the vote and patches the count back down.
    phone.core.record_community_upvote(SERVER, "p1", false, 4);
    assert!(phone.core.cached_community_upvotes().is_empty());
    assert_eq!(
        phone.core.cached_community().unwrap().sections[0].rows[0].projects[0].upvotes,
        4
    );

    // Sign-out wipes community_votes.json (STUDENT_FILES) while keeping community.json.
    phone.core.record_community_upvote(SERVER, "p1", true, 5);
    assert_eq!(phone.core.cached_community_upvotes(), vec!["p1".to_owned()]);
    phone.core.forget(&STUDENT_FILES);
    assert!(phone.core.cached_community_upvotes().is_empty());
    assert!(phone.core.cached_community().is_some());
}

#[test]
fn toggle_community_upvote_rejects_signed_out() {
    let phone = Phone::boot();
    let core = phone.core.clone();
    let err = phone
        .run(async move { core.toggle_community_upvote("f".into(), "p1".into()).await })
        .unwrap_err();
    assert!(matches!(
        err,
        vmate_domain::policy::problem::CoreError::NotSignedIn
    ));
}
