//! OTA script packs end to end on a simulated core and disk: download, activation, live swap,
//! rollback and the `belowPack` switches that follow, plus the `store.*` files. The screens' own
//! worker is a real thread, so tests wait on its frames, never on time.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

use ed25519_dalek::{Signer, SigningKey};
use futures::future::BoxFuture;
use serde_json::{Value, json};
use vmate_domain::pack_state::{PackManifest, SlotId};
use vmate_domain::ui_ir::{ScriptUiError, UiAction, UiEvent, UiFrame};
use vtop_client::client::{HopFuture, HopResponse, Transport};

use super::*;
use crate::Shared;
use crate::pack::encode_pack_archive;
use crate::remote::backend::{Backend, Kind, OnUpdate};
use crate::runtime::{ManualClock, Runtime};
use crate::script_runtime::tests::{expanded, next, open_marks, seed, shows};
use crate::store::fs::InMemoryFs;
use convex_client::{CallError, Served};
use vmate_domain::client_config::WireClientConfig;

const NOW_MS: i64 = 1_800_000_000_000;
const KV: &str = "data/packs/kv/marks.json";
const SCREEN: &str = "screens/marks.luau";
const PAUSED: &str = "page:marks";
/// The view's first line; a pack that breaks there compiles, installs and runs `init`.
const VIEW: &str = "view = function(state: State, ctx: ScreenCtx): UiNode\n";

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

pub(super) fn keys() -> KeyRing {
    KeyRing::from([("release".into(), key().verifying_key())])
}

/// The embedded pack as `version`, its Marks screen changed by `edit`, signed and advertised.
fn pack(version: u32, edit: impl Fn(String) -> String) -> (PackAdvertisement, Vec<u8>) {
    let mut files = decode_pack_archive(EMBEDDED_PACK).unwrap();
    let mut change = |path: &str, edit: &dyn Fn(String) -> String| {
        let text = String::from_utf8(files[path].clone()).unwrap();
        files.insert(path.into(), edit(text).into_bytes());
    };
    change("pack.toml", &|text| {
        text.replace("\nversion = 1\n", &format!("\nversion = {version}\n"))
    });
    change(SCREEN, &edit);
    let bytes = encode_pack_archive(&files).unwrap();
    let manifest = PackManifest {
        schema: 1,
        pack_id: "vitapmate.core".into(),
        version,
        api: SCRIPT_ENGINE_API,
        min_engine: 1,
        max_engine: None,
        archive_sha256: hex::encode(Sha256::digest(&bytes)),
        archive_bytes: bytes.len() as u64,
        key_id: "release".into(),
        published_at: 1,
    };
    let manifest_json = serde_json::to_string(&manifest).unwrap();
    let signature = key().sign(manifest_json.as_bytes()).to_bytes();
    let ad = PackAdvertisement {
        version,
        api: manifest.api,
        min_engine: 1,
        archive_sha256: manifest.archive_sha256,
        archive_bytes: manifest.archive_bytes,
        url: format!("https://packs.example.com/{version}.tar.gz"),
        manifest_json,
        signature_b64: base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            signature,
        ),
        rollout_pct: 100,
        pinned_sha256: None,
    };
    (ad, bytes)
}

fn retitled(version: u32) -> (PackAdvertisement, Vec<u8>) {
    pack(version, |text| {
        let title = format!("title = \"Marks v{version}\"");
        let edited = text.replacen("title = \"Marks\"", &title, 1);
        assert_ne!(edited, text);
        edited
    })
}

/// Installs and runs `init`, where it also damages the store, but can't draw.
fn crashing(version: u32) -> (PackAdvertisement, Vec<u8>) {
    pack(version, |text| {
        let edited = text.replacen(
            VIEW,
            &format!("{VIEW}\t\tstore.set(\"seen.A\", \"damaged\")\n\t\terror(\"boom\")\n"),
            1,
        );
        assert_ne!(edited, text);
        edited
    })
}

fn config(switches: Value, ad: Option<&PackAdvertisement>) -> Value {
    json!({ "schema": 1, "updatedAt": 1, "killSwitches": switches, "scriptPack": ad })
}

fn below(version: u32) -> Value {
    json!([{ "scope": PAUSED, "belowPack": version }])
}

fn set_config(core: &Core, switches: Value, ad: Option<&PackAdvertisement>) {
    let wire = WireClientConfig::parse_value(config(switches, ad)).unwrap();
    core.set_client_config_for_test(wire);
}

fn paused(core: &Core) -> bool {
    core.check_scope(PAUSED).is_err()
}

fn boot(fs: &Arc<InMemoryFs>) -> Arc<Core> {
    Core::open_simulated("data", fs.clone(), Arc::new(ManualClock::at(NOW_MS))).unwrap()
}

fn status(core: &Core) -> (String, u32, String) {
    let status = core.script_pack_status();
    (status.active_slot, status.version, status.health_label)
}

fn is(slot: &str, version: u32, health: &str) -> (String, u32, String) {
    (slot.into(), version, health.into())
}

fn tap(core: &Core, id: u64, course: &str) {
    let action = UiAction {
        name: "toggle".into(),
        arg: Some(course.into()),
    };
    core.send_ui_event("tap".into(), id, UiEvent::Action { action });
}

/// The next frame once the worker finished everything asked of it so far.
fn settled(core: &Core, rx: &mpsc::Receiver<Result<UiFrame, ScriptUiError>>, id: u64) -> UiFrame {
    core.resync_screen(id);
    next(rx, id)
}

/// Unmounts and waits for the worker to let go of the screen, and with it of the core.
fn close(core: &Core, id: u64, rx: &mpsc::Receiver<Result<UiFrame, ScriptUiError>>) {
    core.unmount_screen(id);
    while rx.recv().is_ok() {}
}

/// Asks for seen marks: a course with one assessed mark.
fn seed_assessed(core: &Core) {
    seed(core);
    let file = core.at(format!("pages/A/{}", crate::pages::marks::MARKS));
    let mut page: Value =
        serde_json::from_slice(&core.shared.fs.read_bytes(&file).unwrap()).unwrap();
    page["records"][0]["marks"] = json!([{
        "serial": "1", "markstitle": "CAT-1", "maxmarks": "50", "weightage": "15",
        "status": "Present", "scoredmark": "40", "weightagemark": "12", "remark": ""
    }]);
    core.shared
        .fs
        .write_atomic(&file, &serde_json::to_vec(&page).unwrap())
        .unwrap();
}

#[test]
fn ota_lifecycle_activates_swaps_confirms_and_rolls_back_to_the_last_good_slot() {
    let fs = Arc::new(InMemoryFs::new());
    let core = boot(&fs);
    seed_assessed(&core);
    set_config(&core, below(2), None);
    let (id, rx) = open_marks(&core);
    let first = next(&rx, id);
    assert!(paused(&core));
    assert_eq!(status(&core), is("Embedded", 1, "Confirmed"));
    tap(&core, id, "A.theory");
    let opened = next(&rx, id);
    let stored = fs.read_raw(KV).unwrap();

    // Signed v2: the switch lifts with the call, then the open screen moves over as it was.
    let (ad, bytes) = retitled(2);
    let staged = core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    assert_eq!(staged, StageOutcome::Activated { slot: SlotId::A });
    assert!(!paused(&core));
    let swapped = next(&rx, id);
    assert_eq!(swapped.base_rev, 0);
    assert!(swapped.rev > opened.rev && opened.rev > first.rev);
    assert!(expanded(&swapped) && shows(&swapped, "A.theory"));
    assert_eq!(settled(&core, &rx, id), swapped);
    // Drawing it confirmed the slot.
    assert_eq!(status(&core), is("A", 2, "Confirmed"));
    assert_eq!(core.list_script_screens()[0].title, "Marks v2");

    // v3 can't draw: straight back to A, not the embedded pack, with nothing lost and no error.
    set_config(&core, below(3), None);
    assert!(paused(&core));
    let (ad, bytes) = crashing(3);
    let staged = core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    assert_eq!(staged, StageOutcome::Activated { slot: SlotId::B });
    let back = next(&rx, id);
    assert!(back.base_rev == 0 && back.rev > swapped.rev && expanded(&back));
    assert_eq!(status(&core), is("A", 2, "Confirmed"));
    assert_eq!(core.script_pack_status().quarantined_count, 1);
    assert!(paused(&core));
    assert_eq!(fs.read_raw(KV).unwrap(), stored);
    // The quarantined archive is not taken again.
    assert!(!core.wants_pack(&ad));
    // Still live on A.
    core.semester_pick("switch".into(), "B".into()).unwrap();
    let patch = next(&rx, id);
    assert!(patch.base_rev == back.rev && shows(&patch, "B.theory"));

    // Safe mode is a switch too, both ways.
    set_config(&core, below(2), None);
    assert!(!paused(&core));
    core.set_script_safe_mode(true).unwrap();
    assert!(paused(&core));
    assert_eq!(next(&rx, id).base_rev, 0);
    core.set_script_safe_mode(false).unwrap();
    assert!(!paused(&core));
    assert_eq!(next(&rx, id).base_rev, 0);
    close(&core, id, &rx);
}

#[test]
fn ota_pack_that_kills_the_app_twice_is_left_on_the_third_boot() {
    let fs = Arc::new(InMemoryFs::new());
    let core = boot(&fs);
    let (good, bytes) = retitled(2);
    core.apply_staged_pack_bytes(&good, &bytes).unwrap();
    let (id, rx) = open_marks(&core);
    settled(&core, &rx, id);
    let (bad, bytes) = retitled(3);
    close(&core, id, &rx);
    core.apply_staged_pack_bytes(&bad, &bytes).unwrap();
    drop(core);
    for attempt in 1..=2 {
        let core = boot(&fs);
        // Opened, then killed before a screen drew. What only reads the state is no attempt.
        for _ in 0..3 {
            assert_eq!(core.kept_pack_version(), Some(3));
        }
        assert!(core.opened_scripts().is_none());
        assert_eq!(status(&core), is("B", 3, &format!("Pending ({attempt})")));
    }
    let core = boot(&fs);
    set_config(&core, below(3), None);
    // The kept state already answers for the rollback that opening will do.
    assert_eq!(core.kept_pack_version(), Some(2));
    assert_eq!(status(&core), is("A", 2, "Confirmed"));
    assert_eq!(core.script_pack_status().quarantined_count, 1);
    assert!(paused(&core));
    set_config(&core, below(2), None);
    assert!(!paused(&core));
}

#[test]
fn ota_pack_that_cannot_list_its_screens_is_rolled_back() {
    let core = boot(&Arc::new(InMemoryFs::new()));
    let (ad, bytes) = pack(2, |text| format!("error(\"boom\")\n{text}"));
    core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    assert_eq!(status(&core), is("A", 2, "Pending (0)"));
    assert_eq!(core.list_script_screens()[0].id, "marks");
    assert_eq!(status(&core), is("Embedded", 1, "Confirmed"));
    assert_eq!(core.script_pack_status().quarantined_count, 1);
}

#[test]
fn ota_swap_starts_over_when_the_new_pack_cannot_read_the_old_state() {
    let core = boot(&Arc::new(InMemoryFs::new()));
    seed(&core);
    let (id, rx) = open_marks(&core);
    next(&rx, id);
    tap(&core, id, "A.theory");
    assert!(expanded(&settled_after_tap(&core, &rx, id)));
    let (ad, bytes) = pack(2, |text| {
        text.replacen(
            VIEW,
            &format!("{VIEW}\t\tassert(#state.expanded == 0, \"old state\")\n"),
            1,
        )
    });
    core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    let fresh = next(&rx, id);
    assert!(fresh.base_rev == 0 && !expanded(&fresh));
    settled(&core, &rx, id);
    assert_eq!(status(&core), is("A", 2, "Confirmed"));
    close(&core, id, &rx);
}

fn settled_after_tap(
    core: &Core,
    rx: &mpsc::Receiver<Result<UiFrame, ScriptUiError>>,
    id: u64,
) -> UiFrame {
    next(rx, id);
    settled(core, rx, id)
}

#[test]
fn store_survives_unmount_restart_and_a_full_disk() {
    let fs = Arc::new(InMemoryFs::new());
    let core = boot(&fs);
    seed_assessed(&core);
    // A full disk costs only the save, which the screen's next command makes.
    core.script_engine().unwrap();
    fs.fail_writes_enospc(true);
    let (id, rx) = open_marks(&core);
    next(&rx, id);
    settled(&core, &rx, id);
    assert!(fs.read_raw(KV).is_none());
    fs.fail_writes_enospc(false);
    settled(&core, &rx, id);
    close(&core, id, &rx);
    let seen = fs.read_raw(KV).unwrap();
    let json: Value = serde_json::from_slice(&seen).unwrap();
    assert_eq!(json["seen.A"]["A.theory/CAT-1"], json!(100), "{json}");

    // The page is fetched again later: the mark keeps the time it was first seen.
    let file = format!("data/pages/A/{}", crate::pages::marks::MARKS);
    let mut page: Value = serde_json::from_slice(&fs.read_raw(&file).unwrap()).unwrap();
    page["update_time"] = json!(900);
    fs.write_raw(&file, &serde_json::to_vec(&page).unwrap());
    let reopen = |core: &Arc<Core>| {
        let (id, rx) = open_marks(core);
        next(&rx, id);
        tap(core, id, "A.theory");
        next(&rx, id);
        close(core, id, &rx);
    };
    reopen(&core);
    assert_eq!(fs.read_raw(KV).unwrap(), seen);
    drop(core);
    let core = boot(&fs);
    reopen(&core);
    assert_eq!(fs.read_raw(KV).unwrap(), seen);

    // Damaged or oversized, it starts over instead of taking the screen down.
    for bad in [b"{".to_vec(), vec![b' '; 256 * 1024 + 1]] {
        fs.write_raw(KV, &bad);
        reopen(&core);
        let json: Value = serde_json::from_slice(&fs.read_raw(KV).unwrap()).unwrap();
        assert_eq!(json["seen.A"]["A.theory/CAT-1"], json!(900));
    }
}

#[test]
fn engine_opens_on_a_retry_after_a_full_disk() {
    let fs = Arc::new(InMemoryFs::new());
    let core = boot(&fs);
    assert!(core.opened_scripts().is_none(), "opened before first use");
    fs.fail_writes_enospc(true);
    for _ in 0..2 {
        assert!(core.script_engine().is_err());
        assert!(core.list_script_screens().is_empty());
        assert_eq!(core.script_pack_status().active_slot, "Unavailable");
    }
    fs.fail_writes_enospc(false);
    assert_eq!(status(&core), is("Embedded", 1, "Confirmed"));
    let engine = core.script_engine().unwrap();
    assert!(Arc::ptr_eq(&engine, &core.script_engine().unwrap()));
    let (id, rx) = open_marks(&core);
    next(&rx, id);
    close(&core, id, &rx);
}

/// Serves `body` for any URL and counts the hops.
struct Archive {
    body: Mutex<Vec<u8>>,
    hops: Mutex<Vec<String>>,
}

impl fmt::Debug for Archive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Archive")
    }
}

impl Transport for Archive {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        self.hops.lock().unwrap().push(hop.url.clone());
        assert!(hop.headers.is_empty(), "no identity goes to the pack host");
        Box::pin(async move {
            // Lets a second sync start while this one is on the network.
            futures_lite::future::yield_now().await;
            let body = self.body.lock().unwrap().clone();
            Ok(HopResponse::whole(200, Vec::new(), hop.url, body))
        })
    }
}

/// Convex with only a `config:status` watch.
#[derive(Default)]
struct Live(Mutex<BTreeMap<u64, OnUpdate>>);

impl Live {
    fn push(&self, payload: &Value) {
        for on_update in self.0.lock().unwrap().values() {
            on_update(Ok(payload.clone()));
        }
    }
}

impl Backend for Live {
    fn run<'a>(
        &'a self,
        _: Kind,
        _: &'a str,
        _: Value,
    ) -> BoxFuture<'a, (Result<Value, CallError>, Served)> {
        Box::pin(async { (Err(CallError::Closed), Served::Server) })
    }
    fn set_auth(&self, _: Option<String>) {}
    fn watch(&self, _: &str, _: Value, on_update: OnUpdate) -> u64 {
        let mut watches = self.0.lock().unwrap();
        let id = watches.len() as u64;
        watches.insert(id, on_update);
        id
    }
    fn unwatch(&self, id: u64) {
        self.0.lock().unwrap().remove(&id);
    }
}

fn online(fs: &Arc<InMemoryFs>) -> (Arc<Core>, Arc<Live>, Arc<Archive>) {
    fs.write_raw(
        PathBuf::from("data").join(crate::remote::edge::SERVER_FILE),
        b"https://vmate.test.example\n",
    );
    let runtime = Arc::new(Runtime::simulated(Arc::new(ManualClock::at(NOW_MS))));
    let mut shared = Shared::for_sim(fs.clone(), runtime.clone());
    let live = Arc::new(Live::default());
    let archive = Arc::new(Archive {
        body: Mutex::default(),
        hops: Mutex::default(),
    });
    shared
        .backend
        .lock()
        .unwrap()
        .set_backend_for_sim(live.clone());
    shared.http = Some(archive.clone());
    let core = Core::open_with_fs_and_runtime("data", "data", fs.clone(), runtime, shared).unwrap();
    core.app_shown("f".into(), true);
    core.schedule.runtime.step_all();
    (core, live, archive)
}

#[test]
fn live_config_downloads_a_new_pack_once_and_keeps_its_version_across_restarts() {
    let fs = Arc::new(InMemoryFs::new());
    let (core, live, archive) = online(&fs);
    let hops = || archive.hops.lock().unwrap().len();
    let (ad, bytes) = retitled(2);
    let update = config(below(2), Some(&ad));

    // Nothing to get: not for this engine, or not rolled out to this phone.
    for skip in [
        PackAdvertisement {
            api: 9,
            ..ad.clone()
        },
        PackAdvertisement {
            rollout_pct: 0,
            ..ad.clone()
        },
    ] {
        live.push(&config(below(2), Some(&skip)));
        core.schedule.runtime.step_all();
    }
    assert_eq!(hops(), 0);
    assert!(paused(&core) && core.opened_scripts().is_none());

    // A cut-short body is tried again at the next update; a refused archive is not.
    *archive.body.lock().unwrap() = bytes[1..].to_vec();
    live.push(&update);
    core.schedule.runtime.step_all();
    assert_eq!(hops(), 1);
    *archive.body.lock().unwrap() = vec![0; bytes.len()];
    for _ in 0..3 {
        live.push(&update);
        core.schedule.runtime.step_all();
    }
    assert_eq!(hops(), 2);
    assert!(paused(&core));

    // Signed anew; two updates at once still download once.
    let (mut ad, bytes) = retitled(2);
    ad.url.push_str("?again");
    let update = config(below(2), Some(&ad));
    *archive.body.lock().unwrap() = bytes;
    live.push(&update);
    live.push(&update);
    core.schedule.runtime.step_all();
    assert_eq!(hops(), 3);
    assert!(!paused(&core));
    assert_eq!(status(&core), is("A", 2, "Pending (0)"));
    drop(core);

    // Each start hears the same config. Nothing is downloaded, the switch stays lifted from the
    // first frame, and with no script screen opened the pack's trial goes on.
    for _ in 0..4 {
        let (core, live, archive) = online(&fs);
        assert!(!paused(&core));
        live.push(&update);
        core.schedule.runtime.step_all();
        assert!(!paused(&core) && core.opened_scripts().is_none());
        assert!(archive.hops.lock().unwrap().is_empty());
    }
    assert_eq!(status(&boot(&fs)), is("A", 2, "Pending (1)"));
}

#[test]
fn oversized_and_withdrawn_packs_are_not_activated() {
    let (core, live, archive) = online(&Arc::new(InMemoryFs::new()));
    let (ad, bytes) = retitled(2);
    let large = PackAdvertisement {
        archive_bytes: MAX_ARCHIVE_BYTES + 1,
        ..ad.clone()
    };
    live.push(&config(json!([]), Some(&large)));
    core.schedule.runtime.step_all();
    assert!(archive.hops.lock().unwrap().is_empty());

    *archive.body.lock().unwrap() = [bytes.clone(), vec![0]].concat();
    live.push(&config(json!([]), Some(&ad)));
    core.schedule.runtime.step_all();
    assert_eq!(core.kept_pack_version(), Some(1));

    *archive.body.lock().unwrap() = bytes;
    live.push(&config(json!([]), Some(&ad)));
    while archive.hops.lock().unwrap().len() < 2 {
        assert!(core.schedule.runtime.step_once());
    }
    set_config(&core, json!([]), None);
    core.schedule.runtime.step_all();
    assert_eq!(core.kept_pack_version(), Some(1));
}
