use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard};

use vmate_domain::pack_state::{
    self, LastRollback, MAX_ARCHIVE_BYTES, PackAdvertisement, PackHealth, PackState,
    PackStatusView, RollbackOutcome, SkipReason, SlotId, SlotMeta, StagePlan,
};
use vmate_script::{LocalBytecode, PackSource};

use super::verify::{MAX_MANIFEST_BYTES, SIGNATURE_BYTES_B64, digest, unpack, verify_archive};
use super::{KeyRing, PackError, PackToml, VerifiedPack, verify_staged_pack};
use crate::store::fs::Fs;

/// Full local status for telemetry and diagnostics. The FFI view remains compact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackStatus {
    pub slot: SlotId,
    pub channel: pack_state::PackChannel,
    pub version: u32,
    pub api: u32,
    pub archive_sha256: String,
    pub content_sha256: String,
    pub health: PackHealth,
    pub last_rollback: Option<LastRollback>,
}

pub struct LoadedPack {
    pub content_sha256: String,
    pub slot: SlotId,
    pub is_factory: bool,
    pub meta: SlotMeta,
    pub toml: PackToml,
    pub source: PackSource,
    pub bytecode_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageOutcome {
    Skipped(SkipReason),
    Activated { slot: SlotId },
}

struct Live {
    state: PackState,
    pack: Arc<LoadedPack>,
}

pub(crate) struct Staged<'a> {
    // Prevent another writer from reusing this slot until commit or cancellation.
    _staging: std::sync::MutexGuard<'a, ()>,
    before: PackState,
    slot: SlotId,
    verified: VerifiedPack,
}

pub(crate) struct FactoryPack {
    archive: Arc<[u8]>,
    pub pack: Arc<LoadedPack>,
}

impl FactoryPack {
    pub(crate) fn load(
        archive: Vec<u8>,
        cache_dir: &Path,
        engine_api: u32,
        engine_version: u32,
    ) -> Result<Self, PackError> {
        let bytecode = cache_dir.join("bytecode");
        let (toml, source, content_sha256) = unpack(&archive)?;
        if toml.api != engine_api || toml.min_engine > engine_version {
            return Err(PackError::Incompatible);
        }
        let sha256 = digest(&archive);
        let embedded = Arc::new(LoadedPack {
            content_sha256,
            slot: SlotId::A,
            is_factory: true,
            bytecode_dir: bytecode.join(format!("{sha256}_e{engine_version}")),
            meta: SlotMeta {
                channel: Default::default(),
                version: toml.version,
                api: toml.api,
                sha256,
                installed_at_ms: 0,
                factory: true,
            },
            toml,
            source,
        });
        Ok(Self {
            archive: archive.into(),
            pack: embedded,
        })
    }
}

pub struct PackManager {
    fs: Fs,
    clock: Arc<dyn crate::runtime::Clock>,
    packs: PathBuf,
    bytecode: PathBuf,
    factory_archive: Arc<[u8]>,
    embedded: Arc<LoadedPack>,
    keys: KeyRing,
    engine_api: u32,
    engine_version: u32,
    // Serialize read-modify-write operations without blocking active() or status() on disk.
    staging: Mutex<()>,
    writer: Mutex<()>,
    live: RwLock<Live>,
}

impl PackManager {
    pub fn open_on_disk(
        data_dir: &Path,
        cache_dir: &Path,
        factory_archive: &[u8],
        keys: KeyRing,
        engine_api: u32,
        engine_version: u32,
    ) -> Result<Self, PackError> {
        Self::open(
            Fs::default(),
            data_dir,
            cache_dir,
            &FactoryPack::load(
                factory_archive.to_vec(),
                cache_dir,
                engine_api,
                engine_version,
            )?,
            keys,
            (engine_api, engine_version),
            Arc::new(crate::runtime::SystemClock(0)),
        )
    }

    pub(crate) fn open(
        fs: Fs,
        data_dir: &Path,
        cache_dir: &Path,
        factory: &FactoryPack,
        keys: KeyRing,
        (engine_api, engine_version): (u32, u32),
        clock: Arc<dyn crate::runtime::Clock>,
    ) -> Result<Self, PackError> {
        let packs = data_dir.join("packs");
        fs.create_dir_all(&packs)?;
        fs.sweep_orphans(&packs);
        let bytecode = cache_dir.join("bytecode");
        let state = match fs.read_capped_with_stamp(&packs.join("state.json"), 64 * 1024) {
            Ok((bytes, _)) => {
                PackState::from_json_or_default(std::str::from_utf8(&bytes).unwrap_or_default())
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                ) =>
            {
                PackState::default()
            }
            Err(e) => return Err(e.into()),
        };
        let manager = Self {
            clock,
            fs,
            packs,
            bytecode,
            factory_archive: factory.archive.clone(),
            keys,
            engine_api,
            engine_version,
            staging: Mutex::new(()),
            writer: Mutex::new(()),
            live: RwLock::new(Live {
                state: PackState::default(),
                pack: factory.pack.clone(),
            }),
            embedded: factory.pack.clone(),
        };
        manager.boot(state)?;
        Ok(manager)
    }

    fn factory_pack(&self, slot: SlotId) -> Arc<LoadedPack> {
        let slot = match slot {
            SlotId::B => SlotId::B,
            SlotId::A | SlotId::Embedded => SlotId::A,
        };
        Arc::new(LoadedPack {
            content_sha256: self.embedded.content_sha256.clone(),
            slot,
            is_factory: true,
            meta: self.embedded.meta.clone(),
            toml: self.embedded.toml.clone(),
            source: self.embedded.source.clone(),
            bytecode_dir: self.embedded.bytecode_dir.clone(),
        })
    }

    fn pick_factory_slot(&self, state: &PackState) -> SlotId {
        if state
            .slot_a
            .as_ref()
            .is_some_and(|m| m.sha256 == self.embedded.meta.sha256)
        {
            SlotId::A
        } else if state
            .slot_b
            .as_ref()
            .is_some_and(|m| m.sha256 == self.embedded.meta.sha256)
        {
            SlotId::B
        } else if state.slot_a.is_none() {
            SlotId::A
        } else if state.slot_b.is_none() || state.confirmed_fallback == Some(SlotId::A) {
            SlotId::B
        } else {
            SlotId::A
        }
    }

    fn seed_factory_disk(&self, slot: SlotId) -> Result<(), PackError> {
        let dir = self.slot_dir(slot)?;
        self.fs.create_dir_all(&dir)?;
        // Remove any previous OTA manifest/signature so this slot is unambiguously factory-seeded.
        for file in ["manifest.json", "signature.b64"] {
            if let Err(error) = self.fs.remove_file(&dir.join(file))
                && error.kind() != io::ErrorKind::NotFound
            {
                tracing::debug!(%error, file, "factory slot cleanup skipped");
            }
        }
        self.fs
            .write_atomic(&dir.join("pack.tar.gz"), &self.factory_archive)?;
        Ok(())
    }

    fn ensure_seeded_slot(&self, state: &mut PackState) {
        // Safe mode suspends downloaded slots intact so exiting safe mode resumes them.
        if state.safe_mode {
            return;
        }
        if state.active == SlotId::Embedded {
            let target = self.pick_factory_slot(state);
            if let Err(error) = self.seed_factory_disk(target) {
                tracing::debug!(%error, ?target, "factory seed disk write skipped");
            }
            match target {
                SlotId::A => state.slot_a = Some(self.embedded.meta.clone()),
                SlotId::B => state.slot_b = Some(self.embedded.meta.clone()),
                SlotId::Embedded => {}
            }
            state.active = target;
            state.health = pack_state::SlotHealth::Confirmed;
            state.quarantined_entries.clear();
        }
    }

    fn boot(&self, state: PackState) -> Result<(), PackError> {
        let previous = state.active;
        let (mut state, outcome) = pack_state::on_boot(state, &self.embedded.meta);
        if matches!(outcome, pack_state::BootOutcome::RolledBack { .. }) {
            self.record_rollback(&mut state, previous, "boot_attempts");
        }
        self.ensure_seeded_slot(&mut state);
        // A crash anywhere in OTA loading must consume the armed boot attempt.
        self.persist(&state)?;
        if let pack_state::BootOutcome::RolledBack { to, .. } = outcome {
            tracing::warn!(?to, "pack_rollback");
        }
        let (live, recovered) = self.load_or_recover(state);
        if recovered {
            self.persist(&live.state)?;
        }
        self.publish(live.state, live.pack);
        Ok(())
    }

    fn live(&self) -> RwLockReadGuard<'_, Live> {
        self.live.read().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn active(&self) -> Arc<LoadedPack> {
        self.live().pack.clone()
    }

    pub fn status(&self) -> PackStatusView {
        self.live().state.status_view(&self.embedded.meta)
    }

    pub fn pack_status(&self) -> PackStatus {
        let live = self.live();
        let pack = &live.pack;
        PackStatus {
            slot: pack.slot,
            channel: pack.meta.channel,
            version: pack.meta.version,
            api: pack.meta.api,
            archive_sha256: pack.meta.sha256.clone(),
            content_sha256: pack.content_sha256.clone(),
            health: live.state.pack_health(),
            last_rollback: live.state.last_rollback.clone(),
        }
    }

    pub fn health(&self) -> PackHealth {
        self.live().state.pack_health()
    }

    pub(crate) fn embedded(&self) -> Arc<LoadedPack> {
        self.embedded.clone()
    }

    /// A trial withdrawn by account policy returns to its confirmed fallback
    /// without quarantining the pack. Never make the trial the next fallback.
    pub(crate) fn withdraw_trial(&self) -> Result<(), PackError> {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.live().state.clone();
        if let pack_state::SlotHealth::Pending { fallback, .. } = state.health {
            state.active = fallback;
            state.quarantined_entries.clear();
            state.confirmed_fallback = None;
            state.health = pack_state::SlotHealth::Confirmed;
            let (mut state, _) = pack_state::on_boot(state, &self.embedded.meta);
            self.ensure_seeded_slot(&mut state);
            let (live, _) = self.load_or_recover(state);
            self.persist(&live.state)?;
            self.publish(live.state, live.pack);
        }
        Ok(())
    }

    pub(crate) fn last_rollback(&self) -> Option<LastRollback> {
        self.live().state.last_rollback.clone()
    }

    fn record_rollback(&self, state: &mut PackState, from: SlotId, reason: &str) {
        let meta = match from {
            SlotId::A => &state.slot_a,
            SlotId::B => &state.slot_b,
            SlotId::Embedded => return,
        };
        if let Some(meta) = meta {
            state.last_rollback = Some(LastRollback {
                from_version: meta.version,
                from_sha256: meta.sha256.clone(),
                reason: reason.into(),
                at: self.clock.now_ms().div_euclid(1000),
            });
        }
    }

    fn persist(&self, state: &PackState) -> Result<(), PackError> {
        let bytes = serde_json::to_vec(state).map_err(io::Error::other)?;
        self.fs
            .write_atomic(&self.packs.join("state.json"), &bytes)?;
        Ok(())
    }

    fn publish(&self, state: PackState, pack: Arc<LoadedPack>) {
        let mut live = self.live.write().unwrap_or_else(PoisonError::into_inner);
        *live = Live { state, pack };
    }

    fn slot_dir(&self, slot: SlotId) -> Result<PathBuf, PackError> {
        match slot {
            SlotId::A => Ok(self.packs.join("slot_a")),
            SlotId::B => Ok(self.packs.join("slot_b")),
            SlotId::Embedded => Err(PackError::InvalidSlot),
        }
    }

    pub(crate) fn snapshot(&self) -> PackState {
        self.live().state.clone()
    }

    pub(crate) fn set_entries(&self, entry: Option<&str>) -> Result<(), PackError> {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.snapshot();
        match entry {
            Some(path) if !state.quarantined_entries.iter().any(|p| p == path) => {
                state.quarantined_entries.push(path.to_owned())
            }
            Some(_) => return Ok(()),
            None => {
                state.quarantined_entries.clear();
                state.quarantined.clear();
            }
        }
        let pack = self.load(&state)?;
        self.persist(&state)?;
        self.publish(state, pack);
        Ok(())
    }

    pub(crate) fn fallback(&self, state: &PackState) -> Arc<LoadedPack> {
        state
            .confirmed_fallback
            .filter(|slot| *slot != state.active)
            .and_then(|active| {
                self.load_archive(&PackState {
                    active,
                    ..state.clone()
                })
                .ok()
            })
            .unwrap_or_else(|| self.embedded())
    }

    fn load(&self, state: &PackState) -> Result<Arc<LoadedPack>, PackError> {
        let mut pack = self.load_archive(state)?;
        if pack.is_factory || state.quarantined_entries.is_empty() {
            return Ok(pack);
        }
        let fallback = self.fallback(state);
        let replacements = state
            .quarantined_entries
            .iter()
            .filter_map(|path| {
                let key = pack
                    .toml
                    .entries
                    .iter()
                    .find(|(_, v)| *v == path)
                    .map(|(k, _)| k);
                let replacement = |from: &LoadedPack| {
                    key.and_then(|k| from.toml.entries.get(k))
                        .and_then(|p| from.source.get(p))
                        .or_else(|| from.source.get(path))
                        .map(str::to_owned)
                };
                replacement(&fallback)
                    .or_else(|| replacement(&self.embedded))
                    .map(|text| (path.as_str(), text))
            })
            .collect::<Vec<_>>();
        let source = pack
            .source
            .with_overrides(
                replacements
                    .iter()
                    .map(|(path, text)| (*path, text.as_str())),
            )
            .map_err(|e| PackError::Module(e.to_string()))?;
        Arc::get_mut(&mut pack)
            .ok_or(PackError::InvalidSlot)?
            .source = source;
        Ok(pack)
    }

    fn load_archive(&self, state: &PackState) -> Result<Arc<LoadedPack>, PackError> {
        if state.safe_mode {
            return Ok(self.factory_pack(self.pick_factory_slot(state)));
        }
        let meta = match state.active {
            SlotId::A => &state.slot_a,
            SlotId::B => &state.slot_b,
            SlotId::Embedded => return Ok(self.factory_pack(self.pick_factory_slot(state))),
        }
        .as_ref()
        .ok_or(PackError::InvalidSlot)?;
        let dir = self.slot_dir(state.active)?;
        // A factory-seeded slot verifies directly against the app asset digest.
        if meta.sha256 == self.embedded.meta.sha256 {
            let disk_ok = self
                .fs
                .read_capped_with_stamp(&dir.join("pack.tar.gz"), MAX_ARCHIVE_BYTES as usize)
                .ok()
                .is_some_and(|(bytes, _)| digest(&bytes) == self.embedded.meta.sha256);
            if !disk_ok && let Err(error) = self.seed_factory_disk(state.active) {
                tracing::debug!(%error, slot = ?state.active, "factory slot re-seed skipped");
            }
            return Ok(self.factory_pack(state.active));
        }
        let read = |name: &str, cap| {
            self.fs
                .read_capped_with_stamp(&dir.join(name), cap)
                .map(|(bytes, _)| bytes)
        };
        let json = read("manifest.json", MAX_MANIFEST_BYTES)?;
        let signature = read("signature.b64", SIGNATURE_BYTES_B64)?;
        let archive = read("pack.tar.gz", MAX_ARCHIVE_BYTES as usize)?;
        let (manifest, toml, source, content_sha256) = verify_archive(
            std::str::from_utf8(&json).map_err(|_| PackError::Manifest)?,
            std::str::from_utf8(&signature).map_err(|_| PackError::Signature)?,
            &archive,
            &self.keys,
            self.engine_api,
            self.engine_version,
        )?;
        if manifest.channel != meta.channel
            || manifest.archive_sha256 != meta.sha256
            || manifest.version != meta.version
            || manifest.api != meta.api
            || toml.id != self.embedded.toml.id
        {
            return Err(PackError::InvalidSlot);
        }
        Ok(Arc::new(LoadedPack {
            slot: state.active,
            is_factory: false,
            content_sha256,
            meta: meta.clone(),
            toml,
            source,
            bytecode_dir: self.cache_dir(&meta.sha256),
        }))
    }

    // Pending failures select the confirmed fallback. A broken confirmed slot enters safe mode.
    fn load_or_recover(&self, mut state: PackState) -> (Live, bool) {
        let mut recovered = false;
        loop {
            match self.load(&state) {
                Ok(pack) => return (Live { state, pack }, recovered),
                Err(error) => {
                    tracing::warn!(%error, slot = ?state.active, "pack_rollback");
                    let from = state.active;
                    self.record_rollback(&mut state, from, "verification");
                    (state, _) = pack_state::on_fatal_runtime_error(state, &self.embedded.meta);
                    self.ensure_seeded_slot(&mut state);
                    recovered = true;
                }
            }
        }
    }

    pub fn mark_healthy(&self) -> Result<bool, PackError> {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let (state, changed) = pack_state::on_healthy_run(self.live().state.clone());
        if changed {
            self.persist(&state)?;
            self.publish(state, self.active());
        }
        Ok(changed)
    }

    pub fn report_fatal_error(&self) -> Result<RollbackOutcome, PackError> {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.live().state.clone();
        let from = state.active;
        self.record_rollback(&mut state, from, "runtime");
        let (mut state, outcome) = pack_state::on_fatal_runtime_error(state, &self.embedded.meta);
        self.ensure_seeded_slot(&mut state);
        let (live, recovered) = self.load_or_recover(state);
        let slot = live.pack.slot;
        // Even a full disk must not leave the failing pack available to new callers.
        self.publish(live.state.clone(), live.pack);
        self.persist(&live.state)?;
        tracing::warn!(?slot, "pack_rollback");
        Ok(if recovered {
            RollbackOutcome::EnteredSafeMode
        } else {
            outcome
        })
    }

    pub fn set_safe_mode(&self, enabled: bool) -> Result<PackStatusView, PackError> {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let state = self.live().state.clone();
        if enabled != state.safe_mode {
            if enabled {
                let mut state = pack_state::enter_safe_mode(state);
                self.ensure_seeded_slot(&mut state);
                let pack = self.factory_pack(self.pick_factory_slot(&state));
                self.persist(&state)?;
                self.publish(state, pack);
            } else {
                self.boot(pack_state::exit_safe_mode(state))?;
            }
        }
        Ok(self.status())
    }

    pub fn switch_slot(&self, target: SlotId) -> Result<PackStatusView, PackError> {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let state = self.live().state.clone();
        let next = pack_state::switch_active_slot(state, target, &self.embedded.meta)
            .map_err(|_| PackError::InvalidSlot)?;
        let pack = self.load(&next)?;
        self.persist(&next)?;
        self.publish(next, pack);
        Ok(self.status())
    }

    pub fn stage_and_activate(
        &self,
        ad: &PackAdvertisement,
        archive_bytes: &[u8],
        install_id: &str,
        now_ms: i64,
    ) -> Result<StageOutcome, PackError> {
        let staged = match self.stage(ad, archive_bytes, install_id)? {
            Ok(staged) => staged,
            Err(reason) => return Ok(StageOutcome::Skipped(reason)),
        };
        let outcome = self.activate(&staged, now_ms)?;
        self.cache_staged(&staged, outcome);
        Ok(outcome)
    }

    pub(crate) fn stage(
        &self,
        ad: &PackAdvertisement,
        archive_bytes: &[u8],
        install_id: &str,
    ) -> Result<Result<Staged<'_>, SkipReason>, PackError> {
        let staging = self.staging.lock().unwrap_or_else(PoisonError::into_inner);
        let state = self.live().state.clone();
        let slot = match pack_state::plan_ota_stage(
            &state,
            ad,
            &self.embedded.meta,
            self.engine_api,
            self.engine_version,
            install_id,
        ) {
            StagePlan::Skip(reason) => return Ok(Err(reason)),
            StagePlan::Stage { target_slot } => target_slot,
        };
        let verified = verify_staged_pack(
            &ad.manifest_json,
            &ad.signature_b64,
            archive_bytes,
            &self.keys,
            self.engine_api,
            self.engine_version,
        )?;
        let manifest = &verified.manifest;
        // The unsigned advertisement must not bypass version, rollout or quarantine policy.
        if ad
            .content_sha256
            .as_ref()
            .is_some_and(|hash| hash != &verified.content_sha256)
        {
            return Err(PackError::Digest);
        }
        if manifest.channel != ad.channel
            || manifest.pack_id != self.embedded.toml.id
            || manifest.version != ad.version
            || manifest.api != ad.api
            || manifest.min_engine != ad.min_engine
            || manifest.archive_bytes != ad.archive_bytes
            || manifest.archive_sha256 != ad.archive_sha256
        {
            return Err(PackError::Manifest);
        }
        let dir = self.slot_dir(slot)?;
        self.fs.create_dir_all(&dir)?;
        for (file, bytes) in [
            ("manifest.json", ad.manifest_json.as_bytes()),
            ("signature.b64", ad.signature_b64.as_bytes()),
            ("pack.tar.gz", archive_bytes),
        ] {
            self.fs.write_atomic(&dir.join(file), bytes)?;
        }
        Ok(Ok(Staged {
            _staging: staging,
            before: state,
            slot,
            verified,
        }))
    }

    pub(crate) fn cache_staged(&self, staged: &Staged<'_>, outcome: StageOutcome) {
        // Disposable bytecode must never consume space needed for the activation commit.
        if matches!(outcome, StageOutcome::Activated { .. }) {
            let verified = &staged.verified;
            let dir = self.cache_dir(&verified.manifest.archive_sha256);
            if let Err(error) = self.write_cache(&dir, &verified.bytecode) {
                tracing::debug!(%error, "script bytecode cache unavailable");
            }
        }
    }

    pub(crate) fn activate(
        &self,
        staged: &Staged<'_>,
        now_ms: i64,
    ) -> Result<StageOutcome, PackError> {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let state = self.live().state.clone();
        if state != staged.before {
            return Ok(StageOutcome::Skipped(SkipReason::Superseded));
        }
        let slot = staged.slot;
        let verified = &staged.verified;
        let manifest = &verified.manifest;
        let meta = SlotMeta {
            channel: manifest.channel,
            version: manifest.version,
            api: manifest.api,
            sha256: manifest.archive_sha256.clone(),
            installed_at_ms: now_ms,
            factory: false,
        };
        let state = pack_state::activate_staged(state, slot, meta.clone(), &self.embedded.meta)
            .map_err(|_| PackError::InvalidSlot)?;
        let bytecode_dir = self.cache_dir(&meta.sha256);
        let pack = if state.safe_mode {
            self.factory_pack(self.pick_factory_slot(&state))
        } else {
            Arc::new(LoadedPack {
                slot,
                is_factory: false,
                meta,
                content_sha256: verified.content_sha256.clone(),
                toml: verified.toml.clone(),
                source: verified.source.clone(),
                bytecode_dir,
            })
        };
        self.persist(&state)?;
        self.publish(state, pack);
        Ok(StageOutcome::Activated { slot })
    }

    fn cache_dir(&self, sha256: &str) -> PathBuf {
        self.bytecode
            .join(format!("{sha256}_e{}", self.engine_version))
    }

    fn write_cache(
        &self,
        dir: &Path,
        modules: &BTreeMap<String, Arc<LocalBytecode>>,
    ) -> io::Result<()> {
        self.fs.create_dir_all(dir)?;
        let mut index = BTreeMap::new();
        for (path, compiled) in modules {
            let name = format!("{}.luauc", digest(path.as_bytes()));
            self.fs
                .write_atomic(&dir.join(&name), compiled.as_bytes())?;
            index.insert(path, name);
        }
        self.fs
            .write_atomic(&dir.join("index.json"), &serde_json::to_vec(&index)?)
    }
}
