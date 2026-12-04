//! App settings persisted in `<files>/settings.json` (not a student file: survives sign-out).
//!
//! `SettingsStore` opens synchronously before the first frame so theme and display size never
//! flash. Installs updating from SharedPreferences pass every key from `"settings"` (plus legacy
//! `"sync"`'s `otp_misses`) to [`SettingsStore::import`]; Kotlin clears those keys only after
//! `settings.json` lands on disk.

use std::collections::HashMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use tracing::warn;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::settings_rows::{
    PrefValue, SettingChange, Settings, StoredSettings, apply_legacy, from_prefs,
};

use crate::store::write_atomic;

const FILE: &str = "settings.json";

/// Hears every persisted change from [`SettingsStore`].
#[uniffi::export(with_foreign)]
pub trait SettingsListener: Send + Sync {
    fn on_settings(&self, settings: Settings);
}

struct State {
    current: Settings,
    has_file: bool,
    listener: Option<Arc<dyn SettingsListener>>,
}

/// Process-wide cache of live stores keyed by directory, so `Settings.load` and `Core::open`
/// share one in-memory store for the same files directory while tests drop and reopen cleanly.
fn live_stores() -> &'static Mutex<HashMap<PathBuf, Weak<SettingsStore>>> {
    static STORES: OnceLock<Mutex<HashMap<PathBuf, Weak<SettingsStore>>>> = OnceLock::new();
    STORES.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(uniffi::Object)]
pub struct SettingsStore {
    dir: PathBuf,
    path: PathBuf,
    state: Mutex<State>,
}

#[uniffi::export]
impl SettingsStore {
    /// Opens `<dir>/settings.json` synchronously; starts at defaults if the file is missing.
    #[uniffi::constructor]
    pub fn open(dir: String) -> Arc<Self> {
        let dir = PathBuf::from(dir);
        let mut stores = live_stores().lock().unwrap_or_else(PoisonError::into_inner);
        stores.retain(|_, weak| weak.strong_count() > 0);
        if let Some(existing) = stores.get(&dir).and_then(Weak::upgrade) {
            return existing;
        }
        let path = dir.join(FILE);
        let (current, has_file) = if path.is_file() {
            match fs::read(&path) {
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
        let store = Arc::new(Self {
            dir: dir.clone(),
            path,
            state: Mutex::new(State {
                current,
                has_file,
                listener: None,
            }),
        });
        stores.insert(dir, Arc::downgrade(&store));
        store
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

    pub fn set_listener(&self, listener: Arc<dyn SettingsListener>) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .listener = Some(listener);
    }

    /// Applies `change`, persists `settings.json` atomically, notifies the listener and returns
    /// the updated snapshot.
    pub fn set(&self, change: SettingChange) -> Settings {
        let (snapshot, listener) = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.current.apply(change);
            let snapshot = state.current.clone();
            if let Err(error) = self.persist(&snapshot) {
                warn!(file = FILE, %error, "not saved");
            } else {
                state.has_file = true;
            }
            (snapshot, state.listener.clone())
        };
        notify(listener.as_deref(), snapshot.clone());
        snapshot
    }

    /// Parses Flutter-era SharedPreferences values, writes `settings.json` atomically, and only
    /// updates in-memory state if the disk write succeeds.
    pub fn import(&self, prefs: HashMap<String, PrefValue>) -> Result<Settings, CoreError> {
        let imported = from_prefs(&prefs);
        let (snapshot, listener) = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            self.persist(&imported)?;
            state.current = imported.clone();
            state.has_file = true;
            (imported, state.listener.clone())
        };
        notify(listener.as_deref(), snapshot.clone());
        Ok(snapshot)
    }
}

#[uniffi::export]
impl SettingsStore {
    /// Applies the `LEGACY_PREF_KEYS` values Kotlin found over the current settings and saves
    /// them; memory changes only once the file is written.
    pub fn import_legacy(&self, prefs: HashMap<String, PrefValue>) -> Result<Settings, CoreError> {
        let (snapshot, listener) = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let mut next = state.current.clone();
            apply_legacy(&mut next, &prefs);
            self.persist(&next)?;
            state.current = next.clone();
            state.has_file = true;
            (next, state.listener.clone())
        };
        notify(listener.as_deref(), snapshot.clone());
        Ok(snapshot)
    }
}

impl SettingsStore {
    fn persist(&self, settings: &Settings) -> Result<(), CoreError> {
        fs::create_dir_all(&self.dir)?;
        let stored = StoredSettings::from(settings);
        let bytes = serde_json::to_vec(&stored).map_err(|error| CoreError::Other {
            reason: error.to_string(),
        })?;
        write_atomic(&self.path, &bytes)?;
        Ok(())
    }
}

fn notify(listener: Option<&dyn SettingsListener>, settings: Settings) {
    let Some(listener) = listener else {
        return;
    };
    if catch_unwind(AssertUnwindSafe(|| listener.on_settings(settings))).is_err() {
        warn!("settings listener panicked");
    }
}

#[cfg(test)]
mod tests;
