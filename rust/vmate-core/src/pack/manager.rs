use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard};

use vmate_domain::pack_state::{
    self, MAX_ARCHIVE_BYTES, PackAdvertisement, PackState, PackStatusView, RollbackOutcome,
    SkipReason, SlotId, SlotMeta, StagePlan,
};
use vmate_script::{LocalBytecode, PackSource};

use super::verify::{MAX_MANIFEST_BYTES, SIGNATURE_BYTES_B64, digest, unpack, verify_archive};
use super::{KeyRing, PackError, PackToml, verify_staged_pack};
use crate::store::fs::Fs;

pub struct LoadedPack {
    pub slot: SlotId,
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

pub struct PackManager {
    fs: Fs,
    packs: PathBuf,
    bytecode: PathBuf,
    embedded: Arc<LoadedPack>,
    keys: KeyRing,
    engine_api: u32,
    engine_version: u32,
    // Serialize read-modify-write operations without blocking active() or status() on disk.
    writer: Mutex<()>,
    live: RwLock<Live>,
}

impl PackManager {
    pub fn open_on_disk(
        data_dir: &Path,
        cache_dir: &Path,
        embedded_archive: &[u8],
        keys: KeyRing,
        engine_api: u32,
        engine_version: u32,
    ) -> Result<Self, PackError> {
        Self::open(
            Fs::default(),
            data_dir,
            cache_dir,
            embedded_archive,
            keys,
            engine_api,
            engine_version,
        )
    }

    pub(crate) fn open(
        fs: Fs,
        data_dir: &Path,
        cache_dir: &Path,
        embedded_archive: &[u8],
        keys: KeyRing,
        engine_api: u32,
        engine_version: u32,
    ) -> Result<Self, PackError> {
        let packs = data_dir.join("packs");
        fs.create_dir_all(&packs)?;
        fs.sweep_orphans(&packs);
        let bytecode = cache_dir.join("bytecode");
        let (toml, source) = unpack(embedded_archive)?;
        if toml.api != engine_api || toml.min_engine > engine_version {
            return Err(PackError::Incompatible);
        }
        let sha256 = digest(embedded_archive);
        let embedded = Arc::new(LoadedPack {
            slot: SlotId::Embedded,
            bytecode_dir: bytecode.join(format!("{sha256}_e{engine_version}")),
            meta: SlotMeta {
                version: toml.version,
                api: toml.api,
                sha256,
                installed_at_ms: 0,
            },
            toml,
            source,
        });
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
            fs,
            packs,
            bytecode,
            keys,
            engine_api,
            engine_version,
            writer: Mutex::new(()),
            live: RwLock::new(Live {
                state: PackState::default(),
                pack: embedded.clone(),
            }),
            embedded,
        };
        manager.boot(state)?;
        Ok(manager)
    }

    fn boot(&self, state: PackState) -> Result<(), PackError> {
        let (state, outcome) = pack_state::on_boot(state, &self.embedded.meta);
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

    fn load(&self, state: &PackState) -> Result<Arc<LoadedPack>, PackError> {
        if state.safe_mode {
            return Ok(self.embedded.clone());
        }
        let meta = match state.active {
            SlotId::A => &state.slot_a,
            SlotId::B => &state.slot_b,
            SlotId::Embedded => return Ok(self.embedded.clone()),
        }
        .as_ref()
        .ok_or(PackError::InvalidSlot)?;
        let dir = self.slot_dir(state.active)?;
        let read = |name: &str, cap| {
            self.fs
                .read_capped_with_stamp(&dir.join(name), cap)
                .map(|(bytes, _)| bytes)
        };
        let json = read("manifest.json", MAX_MANIFEST_BYTES)?;
        let signature = read("signature.b64", SIGNATURE_BYTES_B64)?;
        let archive = read("pack.tar.gz", MAX_ARCHIVE_BYTES as usize)?;
        let (manifest, toml, source) = verify_archive(
            std::str::from_utf8(&json).map_err(|_| PackError::Manifest)?,
            std::str::from_utf8(&signature).map_err(|_| PackError::Signature)?,
            &archive,
            &self.keys,
            self.engine_api,
            self.engine_version,
        )?;
        if manifest.archive_sha256 != meta.sha256
            || manifest.version != meta.version
            || manifest.api != meta.api
            || toml.id != self.embedded.toml.id
        {
            return Err(PackError::InvalidSlot);
        }
        Ok(Arc::new(LoadedPack {
            slot: state.active,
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
                    (state, _) = pack_state::on_fatal_runtime_error(state, &self.embedded.meta);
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
        let (state, outcome) =
            pack_state::on_fatal_runtime_error(self.live().state.clone(), &self.embedded.meta);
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
                let state = pack_state::enter_safe_mode(state);
                self.persist(&state)?;
                self.publish(state, self.embedded.clone());
            } else {
                self.boot(pack_state::exit_safe_mode(state))?;
            }
        }
        Ok(self.status())
    }

    pub fn stage_and_activate(
        &self,
        ad: &PackAdvertisement,
        archive_bytes: &[u8],
        install_id: &str,
        now_ms: i64,
    ) -> Result<StageOutcome, PackError> {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let state = self.live().state.clone();
        let slot = match pack_state::plan_ota_stage(
            &state,
            ad,
            &self.embedded.meta,
            self.engine_api,
            self.engine_version,
            install_id,
        ) {
            StagePlan::Skip(reason) => return Ok(StageOutcome::Skipped(reason)),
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
        let manifest = verified.manifest;
        // The unsigned advertisement must not bypass version, rollout or quarantine policy.
        if manifest.pack_id != self.embedded.toml.id
            || manifest.version != ad.version
            || manifest.api != ad.api
            || manifest.min_engine != ad.min_engine
            || manifest.archive_bytes != ad.archive_bytes
            || manifest.archive_sha256 != ad.archive_sha256
        {
            return Err(PackError::Manifest);
        }
        let meta = SlotMeta {
            version: manifest.version,
            api: manifest.api,
            sha256: manifest.archive_sha256,
            installed_at_ms: now_ms,
        };
        let state = pack_state::activate_staged(state, slot, meta.clone())
            .map_err(|_| PackError::InvalidSlot)?;
        let dir = self.slot_dir(slot)?;
        self.fs.create_dir_all(&dir)?;
        for (file, bytes) in [
            ("manifest.json", ad.manifest_json.as_bytes()),
            ("signature.b64", ad.signature_b64.as_bytes()),
            ("pack.tar.gz", archive_bytes),
        ] {
            self.fs.write_atomic(&dir.join(file), bytes)?;
        }
        let bytecode_dir = self.cache_dir(&meta.sha256);
        let pack = if state.safe_mode {
            self.embedded.clone()
        } else {
            Arc::new(LoadedPack {
                slot,
                meta,
                toml: verified.toml,
                source: verified.source,
                bytecode_dir: bytecode_dir.clone(),
            })
        };
        self.persist(&state)?;
        self.publish(state, pack);
        // Don't let disposable bytecode consume space needed by the activation commit.
        if let Err(error) = self.write_cache(&bytecode_dir, &verified.bytecode) {
            tracing::debug!(%error, "script bytecode cache unavailable");
        }
        Ok(StageOutcome::Activated { slot })
    }

    fn cache_dir(&self, sha256: &str) -> PathBuf {
        self.bytecode
            .join(format!("{sha256}_e{}", self.engine_version))
    }

    fn write_cache(&self, dir: &Path, modules: &BTreeMap<String, LocalBytecode>) -> io::Result<()> {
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
