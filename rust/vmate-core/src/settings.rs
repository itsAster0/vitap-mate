//! App settings persisted in `<files>/settings.json` (not a student file: survives sign-out).
//!
//! `SettingsStore` opens synchronously before the first frame so theme and display size never
//! flash. Installs updating from SharedPreferences pass every key from `"settings"` (plus legacy
//! `"sync"`'s `otp_misses`) to [`SettingsStore::import`]; Kotlin clears those keys only after
//! `settings.json` lands on disk.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use tracing::warn;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::settings_rows::{
    PrefValue, SettingChange, Settings, StoredSettings, apply_legacy, from_prefs,
};

use crate::shell::ShellHub;
use crate::store::fs::{FileSystem, RealFs};

const FILE: &str = "settings.json";

struct State {
    current: Settings,
    has_file: bool,
    /// The shells of the cores on this directory, told every change under the lock, in order.
    shells: Vec<Weak<ShellHub>>,
}

impl State {
    fn tell_shells(&mut self) {
        self.shells.retain(|shell| match shell.upgrade() {
            Some(shell) => {
                shell.update(|view| view.set_settings(self.current.clone()));
                true
            }
            None => false,
        });
    }
}

/// Process-wide cache of live stores keyed by directory, so `Settings.load` and `Core::open`
/// share one in-memory store for the same files directory while tests drop and reopen cleanly.
fn live_stores() -> &'static Mutex<HashMap<PathBuf, Weak<SettingsStore>>> {
    static STORES: OnceLock<Mutex<HashMap<PathBuf, Weak<SettingsStore>>>> = OnceLock::new();
    STORES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub struct SettingsStore {
    dir: PathBuf,
    path: PathBuf,
    fs: Arc<dyn FileSystem>,
    /// Serialises mutations and `write_atomic`/`fsync` so concurrent writers never interleave
    /// while readers (`get`, `needs_import`) read `state` without stalling on disk I/O.
    write_lock: Mutex<()>,
    state: Mutex<State>,
}

impl SettingsStore {
    /// Opens `<dir>/settings.json` synchronously; starts at defaults if the file is missing.
    pub fn open(dir: String) -> Arc<Self> {
        let dir = PathBuf::from(dir);
        let mut stores = live_stores().lock().unwrap_or_else(PoisonError::into_inner);
        stores.retain(|_, weak| weak.strong_count() > 0);
        if let Some(existing) = stores.get(&dir).and_then(Weak::upgrade) {
            return existing;
        }
        let store = Self::open_with_fs(dir.clone(), Arc::new(RealFs::new()));
        stores.insert(dir, Arc::downgrade(&store));
        store
    }

    /// Opens an isolated `<dir>/settings.json` over `fs`, bypassing the process-global `STORES`
    /// cache so parallel and simulated tests never share store state.
    pub(crate) fn open_with_fs(dir: PathBuf, fs: Arc<dyn FileSystem>) -> Arc<Self> {
        let path = dir.join(FILE);
        let (current, has_file) = if fs.exists(&path) {
            match fs.read_bytes(&path) {
                Ok(bytes) => match serde_json::from_slice::<StoredSettings>(&bytes) {
                    Ok(stored) => (Settings::from(stored), true),
                    Err(error) => {
                        warn!(file = FILE, %error, "unreadable");
                        (Settings::default(), true)
                    }
                },
                Err(error) => {
                    warn!(file = FILE, %error, "unreadable");
                    (Settings::default(), false)
                }
            }
        } else {
            (Settings::default(), false)
        };
        Arc::new(Self {
            dir,
            path,
            fs,
            write_lock: Mutex::new(()),
            state: Mutex::new(State {
                current,
                has_file,
                shells: Vec::new(),
            }),
        })
    }

    pub fn get(&self) -> Settings {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .current
            .clone()
    }

    /// True while `<dir>/settings.json` has not been written yet (one-time prefs import needed).
    pub fn needs_import(&self) -> bool {
        !self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .has_file
    }

    /// Applies `change`, persists `settings.json` atomically before updating in-memory state,
    /// tells the shells and returns the current snapshot.
    pub fn set(&self, change: SettingChange) -> Settings {
        self.set_many([change])
    }

    /// Applies `changes` in a single atomic persist and single shell notification.
    pub(crate) fn set_many(&self, changes: impl IntoIterator<Item = SettingChange>) -> Settings {
        let _write = self
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let next = {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let mut candidate = state.current.clone();
            for change in changes {
                candidate.apply(change);
            }
            if candidate == state.current && state.has_file {
                return state.current.clone();
            }
            candidate
        };
        if let Err(error) = self.persist(&next) {
            warn!(file = FILE, %error, "not saved");
            return self.get();
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.current = next.clone();
        state.has_file = true;
        state.tell_shells();
        next
    }

    /// Parses Flutter-era SharedPreferences values, writes `settings.json` atomically, and only
    /// updates in-memory state if the disk write succeeds.
    pub fn import(&self, prefs: HashMap<String, PrefValue>) -> Result<Settings, CoreError> {
        let imported = from_prefs(&prefs);
        let _write = self
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.persist(&imported)?;
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.current = imported.clone();
        state.has_file = true;
        state.tell_shells();
        Ok(imported)
    }
}

impl SettingsStore {
    /// Applies the `LEGACY_PREF_KEYS` values Kotlin found over the current settings and saves
    /// them; memory changes only once the file is written.
    pub fn import_legacy(&self, prefs: HashMap<String, PrefValue>) -> Result<Settings, CoreError> {
        let _write = self
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut next = self.get();
        apply_legacy(&mut next, &prefs);
        self.persist(&next)?;
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.current = next.clone();
        state.has_file = true;
        state.tell_shells();
        Ok(next)
    }
}

impl SettingsStore {
    /// Tells `shell` every change from now on (it starts with [`SettingsStore::get`]).
    pub(crate) fn watch(&self, shell: &Arc<ShellHub>) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .shells
            .push(Arc::downgrade(shell));
    }

    fn persist(&self, settings: &Settings) -> Result<(), CoreError> {
        self.fs.create_dir_all(&self.dir)?;
        let stored = StoredSettings::from(settings);
        let bytes = serde_json::to_vec(&stored).map_err(|error| CoreError::Other {
            reason: error.to_string(),
        })?;
        self.fs.write_atomic(&self.path, &bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
