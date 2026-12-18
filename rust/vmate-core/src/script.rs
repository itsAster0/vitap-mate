//! Luau script engine integration for `vmate-core`.

use vmate_domain::policy::problem::CoreError;
use vmate_script::{Capabilities, FixedClock, PackSource, Vm, VmProfile};

pub const SCRIPT_ENGINE_API: u32 = 0;
pub const SCRIPT_ENGINE_VERSION: u32 = 1;

/// Smoke-tests that the embedded Luau VM boots, enforces its sandbox, compiles local bytecode,
/// and unwinds runtime errors cleanly across FFI boundaries.
pub fn script_engine_probe() -> Result<String, CoreError> {
    let vm = Vm::new(
        VmProfile::SmokeTest,
        FixedClock(0),
        Capabilities::default(),
        PackSource::default(),
    )
    .map_err(|err| CoreError::Other {
        reason: format!("script vm init failed: {err}"),
    })?;
    let sum: i32 = vm
        .eval_source("return 20 + 22")
        .map_err(|err| CoreError::Other {
            reason: format!("script eval failed: {err}"),
        })?;
    let bytecode =
        Vm::compile_to_bytecode("return html.word_text('<b>ok</b>')").map_err(|err| {
            CoreError::Other {
                reason: format!("script compile failed: {err}"),
            }
        })?;
    let text: String = vm.eval_local(&bytecode).map_err(|err| CoreError::Other {
        reason: format!("script bytecode eval failed: {err}"),
    })?;
    let unwound = vm.eval_source::<()>("error('probe')").is_err();
    if sum != 42 || text != "ok" || !unwound {
        return Err(CoreError::Other {
            reason: "script probe invariant failed".into(),
        });
    }
    Ok(format!(
        "luau:api={SCRIPT_ENGINE_API}:engine={SCRIPT_ENGINE_VERSION}"
    ))
}

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tracing::{info, warn};
use vmate_domain::pack_state::{
    self, MAX_ARCHIVE_BYTES, PackAdvertisement, PackChannel, PackHealth, PackState, PackStatusView,
    SlotId, SlotMeta, StagePlan,
};
use vmate_domain::ui_ir::{ScreenMeta, ThemeEnv, ThemeMeta, ThemeParamVal, ThemeRecipe};
use vmate_script::{ScriptClock, TracingSink, ui};
use vtop_client::client::Hop;

use crate::obs::mint_flow_id;
use crate::pack::{
    KeyRing, LoadedPack, PackError, PackManager, StageOutcome, decode_pack_archive, parse_pack_toml,
};
use crate::remote::config::{advertised_script_pack, read_capped, reevaluate_for_pack};
use crate::script_runtime::ScreenRuntime;
use crate::{Core, traced};

pub(crate) const EMBEDDED_PACK: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/embedded_pack.tar.gz"));
/// [`PackManager`]'s state file and its read cap.
const PACK_STATE: &str = "packs/state.json";
const MAX_STATE_BYTES: usize = 64 * 1024;
/// The whole download. A pack is about 100 KB, and the next config update tries again.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The lazily opened [`Engine`]. A failed open (a full disk) is not kept, so the next use tries
/// again.
///
/// Locks: `ota` is an async serializer (Level 1). `opening` and `Engine::switching` are file locks
/// (Level 3): they may nest `PackManager::writer` and then `Shared::client_config`. `ready` is a
/// leaf, so a memory warning or a tap never waits on the disk. So is [`dev_override`]'s lock.
#[derive(Default)]
pub(crate) struct ScriptEngine {
    opening: Mutex<()>,
    ready: Mutex<Option<Arc<Engine>>>,
    /// One download at a time, and the last advertisement whose archive was refused: downloading
    /// the same one again cannot help.
    ota: futures::lock::Mutex<Option<PackAdvertisement>>,
    reported: futures::lock::Mutex<Option<(String, Option<String>, PackTelemetry)>>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PackTelemetry {
    channel: PackChannel,
    version: u32,
    api: u32,
    engine_version: u32,
    sha256: String,
    content_sha256: String,
    slot: &'static str,
    health: &'static str,
    pending_attempts: u8,
    last_rollback: Option<pack_state::LastRollback>,
}

pub(crate) struct Engine {
    packs: PackManager,
    pub(crate) screens: ScreenRuntime,
    #[cfg(any(test, feature = "dev-override"))]
    dev: dev_override::DevOverride,
    /// Keeps a change of pack, the kill-switches it lifts and the order to swap in one order.
    switching: Mutex<u64>,
    assignment: Mutex<pack_state::PackAssignment>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Engine {
    /// The pack everything runs from.
    pub(crate) fn active(&self) -> Arc<LoadedPack> {
        #[cfg(any(test, feature = "dev-override"))]
        if let Some(pack) = self.dev_pack() {
            return pack;
        }
        let pack = self.packs.active();
        if pack.slot == SlotId::Embedded
            || lock(&self.assignment).accepts(pack.meta.channel, &pack.meta.sha256)
        {
            pack
        } else {
            self.packs.embedded()
        }
    }

    fn is_override(&self) -> bool {
        #[cfg(any(test, feature = "dev-override"))]
        return self.dev_pack().is_some();
        #[cfg(not(any(test, feature = "dev-override")))]
        false
    }

    fn telemetry(&self, core: &Core) -> PackTelemetry {
        let _turn = lock(&self.switching);
        let pack = self.active();
        let dev = self.is_override();
        let (health, pending_attempts) = match if dev || !Arc::ptr_eq(&pack, &self.packs.active()) {
            PackHealth::Confirmed
        } else {
            self.packs.health()
        } {
            PackHealth::Confirmed => ("confirmed", 0),
            PackHealth::Pending { attempts } => ("pending", attempts),
            PackHealth::RolledBack => ("rolled_back", 0),
            PackHealth::SafeMode => ("safe_mode", 0),
        };
        PackTelemetry {
            channel: if pack.slot == SlotId::Embedded && !dev {
                core.pack_assignment().channel()
            } else {
                pack.meta.channel
            },
            version: pack.meta.version,
            api: pack.meta.api,
            engine_version: SCRIPT_ENGINE_VERSION,
            sha256: pack.meta.sha256.clone(),
            content_sha256: pack.content_sha256.clone(),
            slot: match pack.slot {
                SlotId::Embedded if dev => "dev_override",
                SlotId::Embedded => "embedded",
                SlotId::A => "slot_a",
                SlotId::B => "slot_b",
            },
            health,
            pending_attempts,
            last_rollback: self.packs.last_rollback(),
        }
    }

    /// Runs `change`; when it left another pack running, applies that version's `belowPack`
    /// switches and swaps the mounted screens. A failed `change` may have switched too.
    pub(crate) fn switch<T>(
        &self,
        core: &Core,
        change: impl FnOnce(&PackManager, u64) -> Result<T, PackError>,
    ) -> Result<T, PackError> {
        let mut generation = lock(&self.switching);
        let (before, ran, health) = (self.packs.active(), self.active(), self.packs.health());
        let result = change(&self.packs, *generation);
        let after = self.packs.active();
        if !Arc::ptr_eq(&before, &after) {
            info!(version = after.meta.version, slot = ?after.slot, "script pack switched");
        }
        let switched = !Arc::ptr_eq(&ran, &self.active());
        if switched {
            reevaluate_for_pack(core, self.active().meta.version);
            #[cfg(any(test, feature = "dev-override"))]
            core.running_override(self.is_override(), self.active().meta.version);
            self.screens.swap();
        }
        if switched || health != self.packs.health() || !Arc::ptr_eq(&before, &after) {
            *generation = generation.wrapping_add(1);
            core.schedule_pack_report();
        }
        result
    }

    fn status(&self) -> PackStatusView {
        let mut status = self.packs.status();
        let pack = self.active();
        if !Arc::ptr_eq(&pack, &self.packs.active()) {
            let dev = self.is_override();
            status.active_slot = if dev { "Dev override" } else { "Embedded" }.into();
            status.version = pack.meta.version;
            status.sha256_short = pack.meta.sha256.chars().take(12).collect();
            status.health_label = if dev { "Unsigned" } else { "Confirmed" }.into();
        }
        status
    }

    fn follow_assignment(&self, core: &Core) -> Result<(), PackError> {
        self.switch(core, |packs, _| {
            let assignment = core.pack_assignment();
            let pack = packs.active();
            let withdraw = pack.slot != SlotId::Embedded
                && !assignment.accepts(pack.meta.channel, &pack.meta.sha256);
            *lock(&self.assignment) = assignment;
            if withdraw {
                packs.withdraw_trial()?;
            }
            Ok(())
        })
    }

    /// `pack` drew a screen. A full disk must not take that screen down: the next one tries again.
    pub(crate) fn rendered(&self, core: &Arc<Core>, pack: &Arc<LoadedPack>) {
        let _turn = lock(&self.switching);
        if Arc::ptr_eq(&self.active(), pack)
            && Arc::ptr_eq(&self.packs.active(), pack)
            && matches!(self.packs.health(), PackHealth::Pending { .. })
        {
            match self.packs.mark_healthy() {
                Ok(true) => {
                    core.schedule_pack_report();
                    core.clone().spawn_script_sync();
                }
                Ok(false) => {}
                Err(error) => warn!(%error, "script pack health not saved"),
            }
        }
    }

    /// `failed` could not run: leaves it when it is still on trial. Returns the pack running now
    /// when that is another one. A confirmed pack stays, as one bad screen is not a bad pack.
    pub(crate) fn recover(&self, core: &Core, failed: &Arc<LoadedPack>) -> Option<Arc<LoadedPack>> {
        let rolled_back = self.switch(core, |packs, _| {
            if Arc::ptr_eq(&packs.active(), failed)
                && matches!(packs.health(), PackHealth::Pending { .. })
            {
                packs.report_fatal_error()?;
            }
            Ok(())
        });
        if let Err(error) = rolled_back {
            warn!(%error, "script pack rollback not saved");
        }
        Some(self.active()).filter(|active| !Arc::ptr_eq(active, failed))
    }
}

/// The keys an OTA pack may be signed with. None is provisioned in the baseline build, so it never
/// downloads one.
fn ota_keys() -> KeyRing {
    #[cfg(test)]
    let keys = script_ota_tests::keys();
    #[cfg(not(test))]
    let keys = KeyRing::new();
    keys
}

/// What [`PackManager`] makes of [`EMBEDDED_PACK`].
fn embedded_meta() -> Option<&'static SlotMeta> {
    static META: OnceLock<Option<SlotMeta>> = OnceLock::new();
    META.get_or_init(|| {
        let files = decode_pack_archive(EMBEDDED_PACK).ok()?;
        let toml = parse_pack_toml(std::str::from_utf8(files.get("pack.toml")?).ok()?).ok()?;
        Some(SlotMeta {
            channel: Default::default(),
            version: toml.version,
            api: toml.api,
            sha256: hex::encode(Sha256::digest(EMBEDDED_PACK)),
            installed_at_ms: 0,
        })
    })
    .as_ref()
}

pub(crate) fn error(reason: impl ToString) -> CoreError {
    CoreError::Other {
        reason: reason.to_string(),
    }
}

pub(crate) struct UiClock(pub(crate) Arc<dyn crate::runtime::Clock>);

impl ScriptClock for UiClock {
    fn now_ms(&self) -> i64 {
        self.0.now_ms()
    }
}

impl LoadedPack {
    fn paths(&self, prefix: &'static str) -> impl Iterator<Item = &String> {
        self.toml
            .entries
            .iter()
            .filter_map(move |(key, path)| key.starts_with(prefix).then_some(path))
    }

    pub(crate) fn entry(&self, key: &str) -> Result<&str, CoreError> {
        self.toml
            .entries
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| error("Unknown script entry"))
    }
}

impl Core {
    fn script_cell(&self) -> Result<&ScriptEngine, PackError> {
        self.scripts
            .get_or_init(|| Ok(ScriptEngine::default()))
            .as_ref()
            .map_err(|reason| PackError::Io(std::io::Error::other(reason.clone())))
    }

    /// The engine if something already opened it.
    pub(crate) fn opened_scripts(&self) -> Option<Arc<Engine>> {
        lock(&self.scripts.get()?.as_ref().ok()?.ready).clone()
    }

    // Like the other synchronous cache APIs, call these queries off the UI thread.
    // Even opening the pack consumes a pending OTA boot attempt, so defer it until first use.
    pub(crate) fn script_engine(&self) -> Result<Arc<Engine>, CoreError> {
        self.check_pack_owner();
        let engine = self.open_scripts().map_err(error)?;
        if *lock(&engine.assignment) != self.pack_assignment() {
            engine.follow_assignment(self).map_err(error)?;
        }
        #[cfg(any(test, feature = "dev-override"))]
        engine.follow_dev_override(self);
        Ok(engine)
    }

    fn open_scripts(&self) -> Result<Arc<Engine>, PackError> {
        let cell = self.script_cell()?;
        if let Some(engine) = self.opened_scripts() {
            return Ok(engine);
        }
        let _opening = lock(&cell.opening);
        if let Some(engine) = self.opened_scripts() {
            return Ok(engine);
        }
        // First, as a failure after the packs opened would spend a boot attempt on each retry.
        let screens = ScreenRuntime::start()?;
        let packs = PackManager::open(
            self.shared.fs.clone(),
            &self.dir,
            &self.cache,
            EMBEDDED_PACK,
            ota_keys(),
            (SCRIPT_ENGINE_API, SCRIPT_ENGINE_VERSION),
            self.shared.runtime.clock().clone(),
        )?;
        let engine = Arc::new(Engine {
            packs,
            screens,
            #[cfg(any(test, feature = "dev-override"))]
            dev: dev_override::DevOverride::default(),
            switching: Mutex::default(),
            assignment: Mutex::new(self.pack_assignment()),
        });
        engine.follow_assignment(self)?;
        reevaluate_for_pack(self, engine.active().meta.version);
        *lock(&cell.ready) = Some(engine.clone());
        if let Some(core) = self.me.get().and_then(std::sync::Weak::upgrade) {
            core.follow_pack_account();
        }
        self.schedule_pack_report();
        Ok(engine)
    }

    /// The kept pack state; before the engine opened, as opening it would leave it. Reading it
    /// spends no boot attempt, so an app that never shows a script screen can't fail a good pack.
    fn kept_packs(&self, embedded: &SlotMeta) -> PackState {
        let state = self
            .shared
            .fs
            .read_capped_with_stamp(&self.dir.join(PACK_STATE), MAX_STATE_BYTES)
            .ok()
            .and_then(|(bytes, _)| String::from_utf8(bytes).ok())
            .map_or_else(PackState::default, |json| {
                PackState::from_json_or_default(&json)
            });
        if self.opened_scripts().is_some() {
            state
        } else {
            pack_state::on_boot(state, embedded).0
        }
    }

    /// The version the engine would open with, for `belowPack` switches before anything opens it.
    pub(crate) fn kept_pack_version(&self) -> Option<u32> {
        let embedded = embedded_meta()?;
        Some(self.kept_packs(embedded).status_view(embedded).version)
    }

    fn wants_pack(&self, ad: &PackAdvertisement) -> bool {
        let Some(embedded) = embedded_meta() else {
            return false;
        };
        let plan = pack_state::plan_ota_stage(
            &self.kept_packs(embedded),
            ad,
            embedded,
            SCRIPT_ENGINE_API,
            SCRIPT_ENGINE_VERSION,
            &self.registration().0,
        );
        info!(version = ad.version, ?plan, "script pack advertised");
        matches!(plan, StagePlan::Stage { .. })
    }

    /// Never hold a UI or config lock across a server call. Serialize reports and
    /// only advance the deduplication key when the server acknowledged the write.
    pub(crate) fn schedule_pack_report(&self) {
        let Some(core) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let flow = mint_flow_id("pack.report");
        self.shared
            .runtime
            .spawn(&flow.clone(), async move {
                let Ok(cell) = core.script_cell() else { return };
                let mut reported = cell.reported.lock().await;
                if !core.has_server_identity(flow.clone()).await {
                    *reported = None;
                    return;
                }
                let Some(server) = core.configured_server() else {
                    return;
                };
                let Ok(engine) = core.script_engine() else {
                    return;
                };
                let next = (
                    server,
                    core.signed_in_regno().await,
                    engine.telemetry(&core),
                );
                if reported.as_ref() != Some(&next) && core.report_script_pack(&flow, &next.2).await
                {
                    *reported = Some(next);
                }
            })
            .detach();
    }

    /// Downloads, checks and switches to the advertised script pack, unless this phone has or
    /// refused it already. Callers queue, so the last one sees the newest advertisement.
    pub async fn sync_script_pack(&self, flow: String) -> Result<(), CoreError> {
        traced("sync_script_pack", &flow, async {
            self.check_pack_owner();
            let mut refused = self.script_cell().map_err(error)?.ota.lock().await;
            if let Some(engine) = self.opened_scripts() {
                engine.follow_assignment(self).map_err(error)?;
                if engine.is_override() {
                    return Ok(());
                }
            }
            if ota_keys().is_empty() {
                return Ok(());
            }
            let Some(ad) = advertised_script_pack(self)
                .filter(|ad| refused.as_ref() != Some(ad) && self.wants_pack(ad))
            else {
                return Ok(());
            };
            let Some(bytes) = self.download_pack(&ad).await? else {
                return Ok(());
            };
            // Withdrawn or replaced meanwhile.
            if advertised_script_pack(self).as_ref() != Some(&ad) {
                return Ok(());
            }
            match self.apply_pack(&ad, &bytes, true) {
                Ok(outcome) => info!(version = ad.version, ?outcome, "script pack staged"),
                Err(failed) => {
                    if !matches!(failed, PackError::Io(_)) {
                        *refused = Some(ad);
                    }
                    return Err(error(failed));
                }
            }
            Ok(())
        })
        .await
    }

    /// [`Core::sync_script_pack`] in the background.
    pub(crate) fn spawn_script_sync(self: Arc<Self>) {
        let flow = mint_flow_id("script.ota");
        let runtime = self.shared.runtime.clone();
        runtime
            .spawn(&flow.clone(), async move {
                // `traced` logs a failure, and the next config update tries again.
                drop(self.sync_script_pack(flow).await);
            })
            .detach();
    }

    /// The archive, with no auth, cookies or regno; None without a network (host tests).
    async fn download_pack(&self, ad: &PackAdvertisement) -> Result<Option<Vec<u8>>, CoreError> {
        let Some(transport) = self.shared.http.clone() else {
            return Ok(None);
        };
        let hop = Hop {
            method: "GET".to_owned(),
            url: ad.url.clone(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout: DOWNLOAD_TIMEOUT,
            connect_timeout: CONNECT_TIMEOUT,
            download_to: None,
            retry: true,
        };
        let mut response = transport.send(hop).await.map_err(error)?;
        if response.status != 200 {
            return Err(error(format!("script pack: HTTP {}", response.status)));
        }
        let size = ad.archive_bytes.min(MAX_ARCHIVE_BYTES) as usize;
        let bytes = read_capped(&mut response, size).await.map_err(error)?;
        if bytes.len() != size {
            return Err(error("script pack cut short"));
        }
        Ok(Some(bytes))
    }

    /// Checks `bytes` against `ad` and switches to them: kill-switches and mounted screens follow.
    #[cfg(test)]
    pub(crate) fn apply_staged_pack_bytes(
        &self,
        ad: &PackAdvertisement,
        bytes: &[u8],
    ) -> Result<StageOutcome, PackError> {
        self.apply_pack(ad, bytes, false)
    }

    fn apply_pack(
        &self,
        ad: &PackAdvertisement,
        bytes: &[u8],
        from_config: bool,
    ) -> Result<StageOutcome, PackError> {
        let install_id = self.registration().0;
        let engine = self.open_scripts()?;
        let generation = *lock(&engine.switching);
        // Reserve and write the inactive slot outside the engine lock.
        let staged = match engine.packs.stage(ad, bytes, &install_id)? {
            Ok(staged) => staged,
            Err(reason) => return Ok(StageOutcome::Skipped(reason)),
        };
        let outcome = engine.switch(self, |packs, current| {
            if current != generation
                || (from_config
                    && (engine.is_override() || advertised_script_pack(self).as_ref() != Some(ad)))
            {
                return Ok(StageOutcome::Skipped(pack_state::SkipReason::Superseded));
            }
            packs.activate(&staged, self.shared.runtime.now_ms())
        })?;
        engine.packs.cache_staged(&staged, outcome);
        Ok(outcome)
    }

    fn catalog_vm(&self, pack: &LoadedPack) -> Result<Vm, CoreError> {
        Vm::with_setup(
            VmProfile::Ui,
            UiClock(self.schedule.runtime.clock().clone()),
            Capabilities::default(),
            pack.source.clone(),
            TracingSink::default(),
            |lua| ui::install_ui_globals(lua, None),
        )
        .map_err(error)
    }

    /// `list` of the running pack. One on trial that can't even list itself is left for the last
    /// good one, as no screen of it would ever mount to fail.
    fn catalog<T>(
        &self,
        list: impl Fn(&Vm, &LoadedPack) -> Result<Vec<T>, CoreError>,
    ) -> Result<Vec<T>, CoreError> {
        let engine = self.script_engine()?;
        let mut pack = engine.active();
        loop {
            match self.catalog_vm(&pack).and_then(|vm| list(&vm, &pack)) {
                Ok(found) => return Ok(found),
                Err(error) => pack = engine.recover(self, &pack).ok_or(error)?,
            }
        }
    }

    pub fn list_script_screens(&self) -> Vec<ScreenMeta> {
        self.catalog(|vm, pack| ui::list_screen_meta(vm, pack.paths("screen_")).map_err(error))
            .unwrap_or_default()
    }

    pub fn list_script_themes(&self) -> Vec<ThemeMeta> {
        self.catalog(|vm, pack| ui::list_theme_meta(vm, pack.paths("theme_")).map_err(error))
            .unwrap_or_default()
    }

    pub fn build_script_theme(
        &self,
        theme_id: String,
        params: Vec<ThemeParamVal>,
        env: ThemeEnv,
    ) -> Result<ThemeRecipe, CoreError> {
        let pack = self.script_engine()?.active();
        let path = pack.entry(&format!("theme_{theme_id}"))?;
        ui::build_theme(&self.catalog_vm(&pack)?, path, &params, env).map_err(error)
    }

    pub fn script_pack_status(&self) -> PackStatusView {
        match self.script_engine() {
            Ok(engine) => engine.status(),
            Err(_) => PackStatusView {
                active_slot: "Unavailable".into(),
                version: 0,
                sha256_short: String::new(),
                health_label: "Unavailable".into(),
                quarantined_count: 0,
                safe_mode: true,
            },
        }
    }

    pub fn set_script_safe_mode(&self, enabled: bool) -> Result<PackStatusView, CoreError> {
        let engine = self.script_engine()?;
        engine
            .switch(self, |packs, _| packs.set_safe_mode(enabled))
            .map_err(error)?;
        Ok(engine.status())
    }
}

/// `packs/dev_override/pack.tar.gz` of `mise run script-watch`: an unsigned pack that runs in place
/// of the signed ones, replaced while screens are open. Only the dev tasks enable this feature.
#[cfg(any(test, feature = "dev-override"))]
mod dev_override {

    use super::*;
    use crate::pack::to_pack_source;
    use crate::store::fs::FileStamp;

    const FILE: &str = "packs/dev_override/pack.tar.gz";

    #[derive(Default)]
    pub(super) struct DevOverride(Mutex<Override>);

    #[derive(Default)]
    struct Override {
        /// The file last read, a refused one too: it is read again only once replaced.
        seen: Option<FileStamp>,
        pack: Option<Arc<LoadedPack>>,
    }

    /// `bytes` as a pack, with every check of a signed one but the signature. Nothing of it runs.
    fn load(core: &Core, bytes: &[u8], id: &str, sha256: String) -> Result<LoadedPack, PackError> {
        let (files, content_sha256) = crate::pack::decode_with_hash(bytes)?;
        let raw = files.get("pack.toml").ok_or(PackError::Toml)?;
        let toml = parse_pack_toml(std::str::from_utf8(raw).map_err(|_| PackError::Toml)?)?;
        if toml.id != id || toml.api != SCRIPT_ENGINE_API || toml.min_engine > SCRIPT_ENGINE_VERSION
        {
            return Err(PackError::Incompatible);
        }
        let source = to_pack_source(&files)?;
        if toml.entries.values().any(|path| source.get(path).is_none()) {
            return Err(PackError::Toml);
        }
        let mut room = VmProfile::SmokeTest.memory_limit();
        for path in source.paths() {
            let compiled = source
                .bytecode(path)
                .map_err(|error| PackError::Module(format!("{path}: {error}")))?;
            room = room
                .checked_sub(compiled.as_bytes().len())
                .ok_or(PackError::Limit)?;
        }
        Ok(LoadedPack {
            // Never asked: the manager knows nothing of this pack, so it is neither confirmed nor
            // rolled back.
            slot: SlotId::Embedded,
            bytecode_dir: core.cache.join("bytecode/dev_override"),
            content_sha256,
            meta: SlotMeta {
                channel: PackChannel::Dev,
                version: toml.version,
                api: toml.api,
                sha256,
                installed_at_ms: 0,
            },
            toml,
            source,
        })
    }

    impl Engine {
        /// The override, unless safe mode asks for the app's own pack.
        pub(super) fn dev_pack(&self) -> Option<Arc<LoadedPack>> {
            let pack = lock(&self.dev.0).pack.clone()?;
            (!self.packs.status().safe_mode).then_some(pack)
        }

        /// Takes a new override and moves the mounted screens to it, or back once it is gone. One
        /// that does not load changes nothing. An unchanged file costs a `stat`.
        pub(crate) fn follow_dev_override(&self, core: &Core) {
            let (fs, file) = (&core.shared.fs, core.dir.join(FILE));
            let stamp = match fs.stat(&file) {
                Ok(stamp) => Some(stamp),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) => return,
            };
            if stamp == lock(&self.dev.0).seen {
                return;
            }
            let generation = *lock(&self.switching);
            let pack = match fs.read_capped_with_stamp(&file, MAX_ARCHIVE_BYTES as usize) {
                Ok((bytes, stamp)) => {
                    let sha256 = hex::encode(Sha256::digest(&bytes));
                    {
                        let mut dev = lock(&self.dev.0);
                        dev.seen = Some(stamp);
                        if dev
                            .pack
                            .as_ref()
                            .is_some_and(|old| old.meta.sha256 == sha256)
                        {
                            return;
                        }
                    }
                    match load(core, &bytes, &self.packs.active().toml.id, sha256) {
                        Ok(pack) => Some(Arc::new(pack)),
                        Err(error) => {
                            warn!(%error, "dev script pack not loaded");
                            return;
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    lock(&self.dev.0).seen = None;
                    None
                }
                Err(error) => {
                    lock(&self.dev.0).seen = stamp;
                    warn!(%error, "dev script pack not read");
                    return;
                }
            };
            let mut current = lock(&self.switching);
            if stamp != lock(&self.dev.0).seen {
                return;
            }
            if generation != *current {
                lock(&self.dev.0).seen = None;
                return;
            }
            let before = self.active();
            lock(&self.dev.0).pack = pack;
            *current = current.wrapping_add(1);
            let after = self.active();
            if !Arc::ptr_eq(&before, &after) {
                info!(sha256 = after.meta.sha256, "dev script pack switched");
                core.running_override(self.is_override(), after.meta.version);
                core.schedule_pack_report();
                self.screens.swap();
                if !self.is_override()
                    && let Some(core) = core.me.get().and_then(std::sync::Weak::upgrade)
                {
                    core.spawn_script_sync();
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "script_ota_tests.rs"]
mod script_ota_tests;
