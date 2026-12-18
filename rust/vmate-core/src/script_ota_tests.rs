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
use vmate_domain::policy::settings_rows::SettingChange;
use vmate_domain::ui_ir::{ScriptUiError, UiAction, UiEvent, UiFrame, UiNodeKind, UiOp};
use vtop_client::client::{HopFuture, HopResponse, Transport};

use super::*;
use crate::Shared;
use crate::pack::{decode_pack_archive, encode_pack_archive};
use crate::remote::backend::{Backend, Kind, OnUpdate};
use crate::runtime::{ManualClock, Runtime};
use crate::script_runtime::page_names;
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
    trusted_keys(&json!({"release":{"publicKey":hex::encode(key().verifying_key().as_bytes()),"channels":["stable","preview"]}}).to_string()).unwrap()
}

#[test]
fn a_build_without_valid_public_keys_cannot_stage_any_download() {
    assert!(trusted_keys("{}").unwrap().is_empty());
    assert!(trusted_keys(r#"{"release":{"publicKey":"bad","channels":["stable"]}}"#).is_none());
    assert!(
        !keys()["release"]
            .allowed_channels
            .contains(&PackChannel::Dev)
    );
}

/// The factory pack as `version`, its Marks screen changed by `edit`, signed and advertised.
fn pack(version: u32, edit: impl Fn(String) -> String) -> (PackAdvertisement, Vec<u8>) {
    let mut files = decode_pack_archive(test_factory_pack()).unwrap();
    let mut change = |path: &str, edit: &dyn Fn(String) -> String| {
        let text = String::from_utf8(files[path].clone()).unwrap();
        files.insert(path.into(), edit(text).into_bytes());
    };
    change("pack.toml", &|text| {
        text.replace("\nversion = 1\n", &format!("\nversion = {version}\n"))
    });
    change(SCREEN, &edit);
    signed(version, PackChannel::Stable, &files)
}

pub(crate) fn signed(
    version: u32,
    channel: PackChannel,
    files: &BTreeMap<String, Vec<u8>>,
) -> (PackAdvertisement, Vec<u8>) {
    let bytes = encode_pack_archive(files).unwrap();
    let manifest = PackManifest {
        channel,
        schema: 2,
        pack_id: "vitapmate.core".into(),
        version,
        api: SCRIPT_ENGINE_API,
        min_engine: 1,
        max_engine: None,
        content_sha256: None,
        archive_sha256: hex::encode(Sha256::digest(&bytes)),
        archive_bytes: bytes.len() as u64,
        key_id: "release".into(),
        published_at: 1,
    };
    let manifest_json = serde_json::to_string(&manifest).unwrap();
    let signature = key().sign(manifest_json.as_bytes()).to_bytes();
    let ad = PackAdvertisement {
        channel: manifest.channel,
        version,
        api: manifest.api,
        min_engine: 1,
        content_sha256: None,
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
fn dev_override_swaps_a_mounted_screen_and_preserves_state() {
    let fs = Arc::new(InMemoryFs::new());
    let core = boot(&fs);
    seed_assessed(&core);
    let (id, rx) = open_marks(&core);
    next(&rx, id);
    tap(&core, id, "A.theory");
    let opened = settled_after_tap(&core, &rx, id);
    assert!(expanded(&opened));
    let file = core.at("packs/dev_override/pack.tar.gz");
    let (_, bytes) = retitled(2);
    fs.write_raw(&file, &bytes);
    // No call to the engine: an idle mounted screen must notice the new file itself.
    let swapped = next(&rx, id);
    assert!(swapped.rev > opened.rev && swapped.base_rev == 0);
    assert!(expanded(&swapped) && shows(&swapped, "A.theory"));
    assert_eq!(status(&core), is("Dev override", 2, "Unsigned"));
    let engine = core.script_engine().unwrap();
    let active = engine.active();
    assert_eq!(engine.packs.active().meta.version, 1);

    // Identical bytes, a broken module and a damaged archive all keep the same VM.
    let (_, broken) = pack(3, |_| "return (".into());
    for replacement in [&bytes[..], &broken, b"not a pack"] {
        fs.write_raw(&file, replacement);
        engine.follow_dev_override(&core);
        assert!(Arc::ptr_eq(&active, &engine.active()));
        assert_eq!(settled(&core, &rx, id), swapped);
    }

    // A developer can edit the screen without bumping pack.toml.
    let (_, changed) = pack(2, |text| format!("-- edit\n{text}"));
    fs.write_raw(&file, &changed);
    engine.follow_dev_override(&core);
    let edited = next(&rx, id);
    assert!(edited.rev > swapped.rev && expanded(&edited));
    core.shared.fs.remove_file(&file).unwrap();
    assert_eq!(status(&core), is("A", 1, "Confirmed"));
    let back = next(&rx, id);
    assert!(back.rev > edited.rev && expanded(&back));
    close(&core, id, &rx);
}

#[test]
fn ota_lifecycle_swaps_and_recovers_one_failed_entry_from_the_last_good_slot() {
    let fs = Arc::new(InMemoryFs::new());
    let core = boot(&fs);
    seed_assessed(&core);
    set_config(&core, below(2), None);
    let (id, rx) = open_marks(&core);
    let first = next(&rx, id);
    assert!(paused(&core));
    assert_eq!(status(&core), is("A", 1, "Confirmed"));
    tap(&core, id, "A.theory");
    let opened = next(&rx, id);
    let stored = fs.read_raw(KV).unwrap();

    // Signed v2: the switch lifts with the call, then the open screen moves over as it was.
    let (ad, bytes) = retitled(2);
    let staged = core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    assert_eq!(staged, StageOutcome::Activated { slot: SlotId::B });
    assert!(!paused(&core));
    let swapped = next(&rx, id);
    assert_eq!(swapped.base_rev, 0);
    assert!(swapped.rev > opened.rev && opened.rev > first.rev);
    assert!(expanded(&swapped) && shows(&swapped, "A.theory"));
    assert_eq!(settled(&core, &rx, id), swapped);
    // Drawing it confirmed the slot.
    assert_eq!(status(&core), is("B", 2, "Confirmed"));
    assert!(
        core.list_script_screens()
            .iter()
            .any(|screen| screen.id == "marks" && screen.title == "Marks v2")
    );

    // Only the broken screen comes from the confirmed slot after two failed draws.
    set_config(&core, below(3), None);
    assert!(paused(&core));
    let pause = next(&rx, id);
    assert_eq!(pause.base_rev, swapped.rev);
    assert_eq!(
        pause.page_statuses[0].phase,
        vmate_domain::ui_ir::ScriptPagePhase::Paused
    );
    let (ad, bytes) = crashing(3);
    let staged = core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    assert_eq!(staged, StageOutcome::Activated { slot: SlotId::A });
    let back = next(&rx, id);
    assert!(back.base_rev == 0 && back.rev > swapped.rev && expanded(&back));
    assert_eq!(settled(&core, &rx, id), back);
    let engine = core.script_engine().unwrap();
    assert!(
        engine
            .active()
            .source
            .get(SCREEN)
            .unwrap()
            .contains("Marks v2")
    );
    assert_eq!(engine.active().meta.sha256, ad.archive_sha256);
    assert_eq!(engine.telemetry(&core).quarantined, [SCREEN]);
    assert_eq!(status(&core), is("A", 3, "Confirmed"));
    assert_eq!(core.script_pack_status().quarantined_count, 1);
    assert!(!paused(&core));
    assert_eq!(fs.read_raw(KV).unwrap(), stored);
    // The active archive is not taken again.
    assert!(!core.wants_pack(&ad, "seed"));
    // The confirmed overlay stays live.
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
    for attempt in 1u32..=2 {
        let core = boot(&fs);
        let details =
            futures_lite::future::block_on(core.script_pack_details("inspect".into())).unwrap();
        assert_eq!(details.pending_attempts, attempt - 1);
        // Opened, then killed before a screen drew. What only reads the state is no attempt.
        for _ in 0..3 {
            assert_eq!(core.kept_pack_version(), Some(3));
        }
        assert!(core.opened_scripts().is_none());
        assert_eq!(status(&core), is("A", 3, &format!("Pending ({attempt})")));
    }
    let core = boot(&fs);
    set_config(&core, below(3), None);
    // The kept state already answers for the rollback that opening will do.
    assert_eq!(core.kept_pack_version(), Some(2));
    assert_eq!(status(&core), is("B", 2, "Confirmed"));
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
    assert_eq!(status(&core), is("B", 2, "Pending (0)"));
    assert!(
        core.list_script_screens()
            .iter()
            .any(|screen| screen.id == "marks")
    );
    assert_eq!(status(&core), is("A", 1, "Confirmed"));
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
    assert_eq!(status(&core), is("B", 2, "Confirmed"));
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
    assert_eq!(status(&core), is("A", 1, "Confirmed"));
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
    assert_eq!(status(&core), is("B", 2, "Pending (0)"));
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
    assert_eq!(status(&boot(&fs)), is("B", 2, "Pending (1)"));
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

/// What the demo account gets.
const DEMO: &str = include_str!("../../../backend/guides/demo.json");

/// A pack whose Marks screen follows every page by every name a script may use, and writes down
/// what it sees of each.
fn every_page() -> (PackAdvertisement, Vec<u8>) {
    let names: Vec<&str> = page_names().collect();
    let names = serde_json::to_string(&names).unwrap();
    let screen = format!(
        r#"--!strict
local NAMES: {{ string }} = json.decode([=[{names}]=])
return screen({{
	id = "marks", title = "Marks", icon = "chart-column", group = "academics",
	pages = NAMES,
	init = function(_ctx: ScreenCtx): {{}} return {{}} end,
	update = function(state: {{}}, _event: UiEvent, _ctx: ScreenCtx): ({{}}, {{ Effect }}?) return state, nil end,
	view = function(_state: {{}}, ctx: ScreenCtx): UiNode
		local rows: {{ UiNode | false }} = {{
			ui.text({{ key = "skips", text = tostring(ctx.settings.show_skip_advice) }}),
			ui.text({{ key = "demo", text = tostring(ctx.demo) }}),
		}}
		for _, name in NAMES do
			local page = ctx.pages[name]
			local at = if page.status == "ready" then tostring(page.data.update_time) else "none"
			table.insert(rows, ui.text({{ key = name, text = `{{page.status}} {{at}}` }}))
		end
		return ui.column({{}}, rows)
	end,
}})
"#
    );
    pack(2, |_| screen.clone())
}

/// What a whole frame of [`every_page`]'s screen shows, by key.
fn lines(frame: UiFrame) -> BTreeMap<String, String> {
    assert_eq!(frame.base_rev, 0);
    let texts = frame.ops.into_iter().filter_map(|op| match op {
        UiOp::Put { node, .. } => match node.kind {
            UiNodeKind::Text { text, .. } => Some((node.key, text)),
            _ => None,
        },
        _ => None,
    });
    texts.collect()
}

/// [`lines`] as of now, with all the screen was told so far taken in. Its first frame must have
/// been read already.
fn lines_now(
    core: &Core,
    rx: &mpsc::Receiver<Result<UiFrame, ScriptUiError>>,
    id: u64,
) -> BTreeMap<String, String> {
    core.resync_screen(id);
    loop {
        let frame = next(rx, id);
        if frame.base_rev == 0 {
            return lines(frame);
        }
    }
}

#[track_caller]
fn assert_pages(lines: &BTreeMap<String, String>, want: &str) {
    for name in page_names() {
        assert_eq!(lines[name], want, "{name}");
    }
}

/// Every page of the demo, as of `at`, saved where the app keeps the student's own.
fn save_every_page(core: &Core, at: u64) {
    let today = vtop_analytics::records::ist_day(NOW_MS);
    let biometric = format!("biometric/{today}.json");
    let demo: Value = serde_json::from_str(DEMO).unwrap();
    for (key, file) in [
        ("marks@AP2026272", "A/marks.json"),
        ("attendance@AP2026272", "A/attendance.json"),
        ("timetable@AP2026272", "A/timetable.json"),
        ("academic_calendar@AP2026272", "A/calendar.json"),
        ("exam_schedule@AP2026272", "A/exam_schedule.json"),
        ("grades@AP2026272", "A/grades.json"),
        ("course_page_courses@AP2026272", "A/course_page.json"),
        ("grade_history", "grade_history.json"),
        ("faculty_directory", "faculty.json"),
        ("profile", "profile.json"),
        ("mentor", "mentor.json"),
        ("general_outing", "outing_general.json"),
        ("weekend_outing", "outing_weekend.json"),
        ("vacation_outing", "outing_vacation.json"),
        ("biometric?date=18/11/2026", biometric.as_str()),
    ] {
        let mut page = demo["pages"][key].clone();
        page["update_time"] = json!(at);
        let file = core.at(format!("pages/{file}"));
        core.shared
            .fs
            .create_dir_all(file.parent().unwrap())
            .unwrap();
        let bytes = serde_json::to_vec(&page).unwrap();
        core.shared.fs.write_atomic(&file, &bytes).unwrap();
    }
}

#[test]
fn script_screen_reads_and_watches_every_page_from_the_cache() {
    let core = boot(&Arc::new(InMemoryFs::new()));
    seed(&core);
    save_every_page(&core, 100);
    let (ad, bytes) = every_page();
    core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    let (id, rx) = open_marks(&core);
    // The saved copies are there from the first frame, before any watch answered.
    let first = lines(next(&rx, id));
    assert_pages(&first, "ready 100");
    assert_eq!((&*first["skips"], &*first["demo"]), ("false", "false"));
    lines_now(&core, &rx, id);
    core.schedule.runtime.step_all();
    assert_pages(&lines_now(&core, &rx, id), "ready 100");

    save_every_page(&core, 200);
    core.send_ui_event("pull".into(), id, UiEvent::Refresh);
    lines_now(&core, &rx, id);
    core.schedule.runtime.step_all();
    assert_pages(&lines_now(&core, &rx, id), "ready 200");

    // Skip advice needs Insights on too.
    let skips = |change| {
        core.settings.set(change);
        lines_now(&core, &rx, id)["skips"].clone()
    };
    assert_eq!(
        skips(SettingChange::ShowSkipAdvice { value: true }),
        "false"
    );
    assert_eq!(
        skips(SettingChange::CalculatedInsights { value: true }),
        "true"
    );

    // The profile's watch is done, but it saved no mentor: not an endless Loading.
    let mentor = core.at("pages/mentor.json");
    core.shared.fs.remove_file(&mentor).unwrap();
    core.send_ui_event("pull".into(), id, UiEvent::Refresh);
    lines_now(&core, &rx, id);
    core.schedule.runtime.step_all();
    let left = lines_now(&core, &rx, id);
    assert_eq!(
        (&*left["mentor"], &*left["profile"]),
        ("failed none", "ready 200")
    );
    close(&core, id, &rx);
}

#[test]
fn script_screen_fills_every_page_from_the_demo_account() {
    let fs = Arc::new(InMemoryFs::new());
    let core = boot(&fs);
    let preview = core.open_demo_preview("demo", DEMO.as_bytes().to_vec());
    futures::executor::block_on(preview).unwrap();
    let (ad, bytes) = every_page();
    core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    let (id, rx) = open_marks(&core);
    assert_pages(&lines(next(&rx, id)), "loading none");
    lines_now(&core, &rx, id);
    core.schedule.runtime.step_all();
    let shown = lines_now(&core, &rx, id);
    assert_eq!(shown["demo"], "true");
    for name in page_names() {
        assert!(
            shown[name].starts_with("ready 1"),
            "{name}: {}",
            shown[name]
        );
    }
    close(&core, id, &rx);
    // The preview stays in memory.
    for file in ["profile.json", "mentor.json", "AP2026272/marks.json"] {
        assert!(
            fs.read_raw(format!("data/pages/{file}")).is_none(),
            "{file}"
        );
    }
}

#[test]
fn channel_assignment_and_embedded_pin_control_live_activation_and_switches() {
    let (core, live, archive) = online(&Arc::new(InMemoryFs::new()));
    let (stable, bytes) = retitled(2);
    let files = decode_pack_archive(&bytes).unwrap();
    let (mut preview, bytes) = signed(2, PackChannel::Preview, &files);
    preview.rollout_pct = 0;
    *archive.body.lock().unwrap() = bytes;
    let mut raw = config(
        json!([{"scope":PAUSED,"channel":"preview","belowPack":2}]),
        Some(&stable),
    );
    raw["scriptPacks"] = json!({"preview":preview});
    let assign = |value| {
        core.apply_pack_assignment(serde_json::from_value(value).unwrap());
        core.schedule.runtime.step_all();
    };
    assign(json!({"packChannel":"preview"}));
    live.push(&raw);
    core.schedule.runtime.step_all();
    assert!(paused(&core));
    assert!(archive.hops.lock().unwrap().is_empty());
    assign(
        json!({"packChannel":"stable","packPin":{"channel":"preview","version":2,"sha256":preview.archive_sha256}}),
    );
    assert!(!paused(&core));
    let engine = core.script_engine().unwrap();
    let telemetry = serde_json::to_value(engine.telemetry(&core)).unwrap();
    assert_eq!(telemetry["health"], "pending");
    assert_eq!(telemetry["channel"], "preview");
    assert_eq!(telemetry["slot"], "slot_b");
    assert_eq!(telemetry["sha256"], preview.archive_sha256);
    assert_eq!(telemetry["contentSha256"].as_str().unwrap().len(), 64);
    assign(
        json!({"packChannel":"stable","packPin":{"channel":"preview","version":0,"sha256":"embedded"}}),
    );
    assert!(paused(&core));
    assert_eq!(status(&core), is("A", 1, "Confirmed"));
    assert_eq!(archive.hops.lock().unwrap().len(), 1);
    core.app_shown("hide".into(), false);
}

#[test]
fn account_link_reports_once_per_distinct_pack_status() {
    use crate::test_edge::{BoundEdge, Edge, keep_token};
    let edge = Arc::new(Mutex::new(Edge::default()));
    let bound = BoundEdge::in_memory(edge.clone());
    let fs = Arc::new(InMemoryFs::new());
    fs.write_raw(
        PathBuf::from("data").join(crate::remote::edge::SERVER_FILE),
        bound.url().as_bytes(),
    );
    let core = boot(&fs);
    core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
    core.app_shown("show".into(), true);
    core.script_engine().unwrap();
    core.schedule.runtime.step_all();
    crate::remote::consent::tests::signed_in(&core);
    keep_token(&core, bound.url());
    core.keep_jwt(Some(crate::remote::backend::Jwt {
        server: bound.url().into(),
        regno: "22BCE0001".into(),
        token: "test".into(),
        expires_at_ms: NOW_MS + 3_600_000,
    }));
    assert!(futures::executor::block_on(
        core.has_server_identity("check".into())
    ));
    let reports = || {
        edge.lock()
            .unwrap()
            .requests
            .iter()
            .filter(|r| r.path == "devices:reportPack")
            .map(|r| {
                assert!(r.signed && !r.flow.is_empty());
                assert_eq!(
                    r.body["installHash"],
                    install_hash("22BCE0001", &core.registration().0)
                );
                r.body["pack"].clone()
            })
            .collect::<Vec<_>>()
    };
    edge.lock().unwrap().canned.insert(
        "devices:reportPack".into(),
        vec![(200, Value::Null); 4].into(),
    );
    edge.lock().unwrap().canned.insert(
        "account:view".into(),
        vec![(200, json!({"packChannel":"stable","packPin":null})); 2].into(),
    );
    core.shared.identity_may_have_changed();
    core.schedule.runtime.step_all();
    assert_eq!(reports().len(), 1);
    core.schedule_pack_report();
    core.schedule.runtime.step_all();
    assert_eq!(reports().len(), 1, "{:?}", crate::test_edge::paths(&edge));
    assert_eq!(reports()[0]["slot"], "slot_a");
    let (ad, bytes) = retitled(2);
    core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    core.schedule.runtime.step_all();
    let engine = core.script_engine().unwrap();
    engine.recover(&core, &engine.active()).unwrap();
    core.schedule.runtime.step_all();
    let sent = reports();
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[1]["health"], "pending");
    assert_eq!(sent[2]["health"], "rolled_back");
    assert_eq!(sent[2]["lastRollback"]["fromSha256"], ad.archive_sha256);
    assert_eq!(sent[2]["lastRollback"]["at"], NOW_MS / 1000);
    edge.lock().unwrap().canned.insert(
        "devices:reportPackErrors".into(),
        vec![(200, Value::Null)].into(),
    );
    engine.entry_failed(
        &core,
        &engine.active(),
        SCREEN,
        pack_state::PackErrorPhase::Update,
        "update failed",
    );
    core.schedule.runtime.step_all();
    let guard = edge.lock().unwrap();
    let request = guard
        .requests
        .iter()
        .find(|r| r.path == "devices:reportPackErrors")
        .unwrap();
    assert!(request.signed);
    assert_eq!(
        request.body["installHash"],
        install_hash("22BCE0001", &core.registration().0)
    );
    drop(guard);
    core.app_shown("hide".into(), false);
}

#[test]
fn swap_retires_a_withdrawn_screen() {
    let core = boot(&Arc::new(InMemoryFs::new()));
    seed(&core);
    let (id, rx) = open_marks(&core);
    next(&rx, id);
    let (_, bytes) = retitled(2);
    let mut files = decode_pack_archive(&bytes).unwrap();
    let toml = String::from_utf8(files.remove("pack.toml").unwrap()).unwrap();
    files.insert(
        "pack.toml".into(),
        toml.replace("screen_marks =", "screen_replacement =")
            .into_bytes(),
    );
    let (ad, bytes) = signed(2, PackChannel::Stable, &files);
    core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap().is_err());
    core.resync_screen(id);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(10)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}

#[test]
fn parameterized_watches_deliver_demo_pages_and_ignore_withdrawn_requests() {
    let core = boot(&Arc::new(InMemoryFs::new()));
    futures::executor::block_on(core.open_demo_preview("demo", DEMO.as_bytes().to_vec())).unwrap();
    let screen = r#"
local entries = {
    {page="biometric",args={{key="date", value="18/11/2026"}}},
    {page="faculty_detail",args={{key="emp_id",value="70101"}}},
    {page="course_page_classes",args={{key="course_id",value="AP2026272000202"}}},
    {page="course_page_detail",args={{key="erp_id",value="30089"},{key="class_id",value="AP2026272000202"}}},
}
return screen({
    id="marks", title="Marks", icon="chart-column", group="academics",
    pages={},
    init=function() return {} end,
    update=function(state,event)
        local effects={}
        for _,entry in entries do
            table.insert(effects,{type=event.action.arg,page=entry.page,args=entry.args})
        end
        return state,effects
    end,
    view=function(_,ctx)
        local rows={}
        for _,entry in entries do
            local page=ctx.pages[entry.page]
            table.insert(rows,ui.text({key=entry.page,text=if page then page.status else "absent"}))
        end
        return ui.column({},rows)
    end,
})
"#;
    let (ad, bytes) = pack(2, |_| screen.into());
    core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    let (id, rx) = open_marks(&core);
    next(&rx, id);
    let check = |want: &str| {
        let shown = lines_now(&core, &rx, id);
        assert_eq!(shown.len(), 4);
        assert!(shown.values().all(|s| s == want), "{shown:?}");
    };
    tap(&core, id, "watch_page");
    check("loading");
    core.schedule.runtime.step_all();
    check("ready");
    tap(&core, id, "refresh_page");
    tap(&core, id, "unwatch_page");
    check("absent");
    core.schedule.runtime.step_all();
    check("absent");
    tap(&core, id, "watch_page");
    check("ready");
    close(&core, id, &rx);
}

#[test]
fn details_are_cold_and_selection_is_persisted_but_cannot_grant_access() {
    use futures_lite::future::block_on;
    let fs = Arc::new(InMemoryFs::new());
    let core = boot(&fs);
    let preview = pack_state::PackAssignment {
        pack_channel: PackChannel::Preview,
        pack_pin: None,
    };
    core.apply_pack_assignment(preview.clone());
    let details = block_on(core.script_pack_details("inspect".into())).unwrap();
    assert_eq!(details.active_slot, pack_state::PackSlotKind::SlotA);
    assert_eq!(details.slots.len(), 2);
    assert!(details.slots[0].is_factory && details.slots[0].active);
    assert!(!details.slots[1].occupied);
    assert_eq!(details.active_content_sha256.len(), 64);
    assert_eq!(details.selected_channel, PackChannel::Preview);
    assert!(core.opened_scripts().is_none());
    let select = |channel| block_on(core.set_script_pack_channel("switch".into(), channel));
    if !cfg!(feature = "dev-override") {
        assert_eq!(
            details.allowed_channels,
            [PackChannel::Stable, PackChannel::Preview]
        );
        assert!(select(PackChannel::Dev).is_err());
    }
    for channel in [
        PackChannel::Stable,
        PackChannel::Preview,
        PackChannel::Stable,
    ] {
        assert_eq!(select(channel).unwrap().selected_channel, channel);
    }
    let reopened = boot(&fs);
    reopened.apply_pack_assignment(preview);
    assert_eq!(reopened.pack_assignment().channel(), PackChannel::Stable);
}

#[test]
fn foreground_threshold_stages_before_enforcing_the_gate() {
    let (core, _, archive) = online(&Arc::new(InMemoryFs::new()));
    let (ad, bytes) = retitled(5);
    *archive.body.lock().unwrap() = bytes;
    set_config(&core, below(6), Some(&ad));
    assert!(futures_lite::future::block_on(core.page_mode(PAUSED)).is_some());
    assert!(archive.hops.lock().unwrap().is_empty());
    set_config(&core, below(5), Some(&ad));
    assert!(paused(&core));
    assert!(futures_lite::future::block_on(core.page_mode(PAUSED)).is_none());
    assert_eq!(archive.hops.lock().unwrap().len(), 1);
    assert_eq!(core.kept_pack_version(), Some(5));
}

#[test]
fn anonymous_reports_use_only_install_hash_and_apply_assignment() {
    use crate::test_edge::{BoundEdge, Edge};
    let edge = Arc::new(Mutex::new(Edge::default()));
    let bound = BoundEdge::in_memory(edge.clone());
    let fs = Arc::new(InMemoryFs::new());
    fs.write_raw(
        PathBuf::from("data").join(crate::remote::edge::SERVER_FILE),
        bound.url().as_bytes(),
    );
    let core = boot(&fs);
    core.install(
        crate::Session::new(
            crate::Account {
                username: "22BCE0001".into(),
                registration_number: Some("22BCE0001".into()),
                password: "pw".into(),
            },
            &core.shared,
        )
        .unwrap(),
    );
    let hash = install_hash("22BCE0001", &core.registration().0);
    let response = json!({"assignedChannel":"preview","packPin":{"channel":"preview","sha256":"embedded","version":0}});
    edge.lock().unwrap().canned.insert(
        "devices:reportAnonymousPack".into(),
        vec![(200, response); 2].into(),
    );
    edge.lock().unwrap().canned.insert(
        "devices:reportAnonymousPackErrors".into(),
        vec![(200, Value::Null); 2].into(),
    );
    let engine = core.script_engine().unwrap();
    core.schedule.runtime.step_all();
    assert_eq!(core.pack_assignment().pack_channel, PackChannel::Preview);
    assert_eq!(core.pack_assignment().pack_pin.unwrap().sha256, "embedded");
    for _ in 0..2 {
        engine.entry_failed(
            &core,
            &engine.active(),
            SCREEN,
            pack_state::PackErrorPhase::View,
            "screen.luau:42: bad token=secret",
        );
    }
    core.schedule.runtime.step_all();
    let guard = edge.lock().unwrap();
    let calls = guard
        .requests
        .iter()
        .filter(|r| r.path.starts_with("devices:report"))
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 3);
    for r in &calls {
        assert!(!r.signed && !r.flow.is_empty());
        assert_eq!(r.body["installHash"], hash);
        assert!(r.body.get("regno").is_none());
        assert!(!r.body.to_string().contains("22BCE0001"));
    }
    let batch = calls
        .iter()
        .find(|r| r.path == "devices:reportAnonymousPackErrors")
        .unwrap();
    assert_eq!(batch.body["errors"][0]["count"], 2);
    assert_eq!(batch.body["errors"][0]["message"], "screen.luau:42: bad");
    drop(guard);
    for n in 0..21 {
        engine.entry_failed(
            &core,
            &engine.active(),
            SCREEN,
            pack_state::PackErrorPhase::View,
            &format!("failure {n}"),
        );
    }
    core.schedule.runtime.advance_and_step(59999);
    let batches = || {
        edge.lock()
            .unwrap()
            .requests
            .iter()
            .filter(|r| r.path == "devices:reportAnonymousPackErrors")
            .map(|r| r.body.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(batches().len(), 1);
    core.schedule.runtime.advance_and_step(1);
    let sent = batches();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["errors"].as_array().unwrap().len(), 20);
    assert_eq!(sent[1]["errors"][0]["message"], "failure 1");
}

#[test]
fn entry_failures_reset_on_success_and_only_the_bad_module_is_replaced() {
    use pack_state::PackErrorPhase::Parse;
    let fs = Arc::new(InMemoryFs::new());
    let core = boot(&fs);
    let (_, bytes) = retitled(2);
    let mut files = decode_pack_archive(&bytes).unwrap();
    let path = "vtop/marks.luau";
    files
        .get_mut(path)
        .unwrap()
        .extend_from_slice(b"\n-- OTA parser");
    let (ad, bytes) = signed(2, PackChannel::Stable, &files);
    core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    let engine = core.script_engine().unwrap();
    let first = engine.active();
    let fail = || engine.entry_failed(&core, &first, path, Parse, "parser failed");
    assert!(!fail());
    engine.entry_ok(&first, path);
    assert!(!fail());
    assert!(fail());
    assert_eq!(
        engine.active().source.get(path),
        engine.packs.embedded().source.get(path)
    );
    assert_eq!(engine.active().source.get(SCREEN), first.source.get(SCREEN));
    assert_ne!(first.source.get(path), engine.active().source.get(path));
    let reopened = boot(&fs);
    let again = reopened.script_engine().unwrap();
    assert_eq!(
        again.active().source.get(path),
        engine.active().source.get(path)
    );
    let details =
        futures_lite::future::block_on(reopened.clear_script_quarantine("clear".into())).unwrap();
    assert!(details.quarantined_entries.is_empty());
    assert_eq!(again.active().source.get(path), first.source.get(path));
}
