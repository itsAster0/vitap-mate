//! The app's files: where each lives, and JSON reads and crash-safe writes.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;
use tracing::{debug, info, warn};
use vtop_analytics::changes_diff::ChangeStore;

use crate::device::Device;
use crate::inspector::history;
use crate::obs;
use crate::pages::changes;
use crate::remote::{consent, regno};
use crate::store::account::AccountFile;
use crate::{Core, PAGES, SELECTED, SEMESTERS};

pub(crate) mod account;
pub(crate) mod cookies;
pub(crate) mod decoded;

/// Each lock serialises the read-modify-write of one of the core's files.
#[derive(Default)]
pub(crate) struct Locks {
    pub(crate) account: Mutex<()>,
    /// `device.json`, kept decoded once read: every signed call reads it (its clock offset).
    /// Only this core writes it, under this lock.
    pub(crate) device: Mutex<Option<Device>>,
    /// `forwarding.json`.
    pub(crate) forwarding: Mutex<()>,
    /// The forwarding addresses still to leave on the server.
    pub(crate) forwarding_leave: Mutex<()>,
    /// The change inbox, kept decoded once read so unchanged refreshes skip disk I/O.
    pub(crate) changes: Mutex<Option<ChangeStore>>,
    /// Developer's demo recording.
    pub(crate) demo: Mutex<()>,
    /// `regno_sharing.json`.
    pub(crate) regno: Mutex<()>,
}

impl Core {
    /// Removes `files` and every cached page: the student's data, at a sign-out or another
    /// student. One file alone goes with [`Core::remove_file`].
    pub(crate) fn forget(&self, files: &[&str]) {
        let account = self.lock_account();
        self.forget_held(&account, files);
    }

    /// [`Core::forget`] with the account lock held (a save that found another student).
    pub(crate) fn forget_held(&self, _account: &AccountFile<'_>, files: &[&str]) {
        // Not while a pull records mail into forwarding.json (it would write it back).
        let _forwarding = self
            .shared
            .locks
            .forwarding
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if files.contains(&consent::FILE) {
            consent::forget(&self.shared);
            regno::forget(self);
        }
        for file in files {
            self.remove_file(file);
        }
        match fs::remove_dir_all(self.at(PAGES)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                warn!(%error, "cached pages not removed");
            }
            _ => {}
        }
        self.shared.decoded.forget(&self.dir);
        if files.contains(&changes::FILE) {
            self.push_unseen();
        }
    }

    /// Removes `file` and its decoded copy, leaving everything else.
    pub(crate) fn remove_file(&self, file: &str) {
        let path = self.at(file);
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                warn!(file, %error, "not removed");
            }
            _ => {}
        }
        self.shared.decoded.forget(&path);
        if file == changes::FILE {
            *self
                .shared
                .locks
                .changes
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    /// Where `file` lives: the change inbox in the cache folder, everything
    /// else (pages, account, session, keys) in the data folder.
    pub(crate) fn at(&self, file: impl AsRef<Path>) -> PathBuf {
        let file = file.as_ref();
        if file == Path::new(changes::FILE) {
            self.cache.join(file)
        } else {
            self.dir.join(file)
        }
    }

    pub(crate) fn read<T: DeserializeOwned>(&self, file: &str) -> Option<T> {
        decode(file, &fs::read(self.at(file)).ok()?)
    }

    /// [`Core::read`] for the semester list, the pick and pages, which stay decoded in memory
    /// while the file is unchanged ([`decoded`]); other files are read each time.
    pub(crate) fn read_kept<T: DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        file: &str,
    ) -> Option<T> {
        self.read_kept_arc(file).map(Arc::unwrap_or_clone)
    }

    /// Like [`Core::read_kept`], returning a shared `Arc<T>` so internal read-only callers avoid
    /// cloning large decoded payloads on cache hits.
    pub(crate) fn read_kept_arc<T: DeserializeOwned + Send + Sync + 'static>(
        &self,
        file: &str,
    ) -> Option<Arc<T>> {
        if file.starts_with(&format!("{PAGES}/")) || file == SEMESTERS || file == SELECTED {
            self.shared
                .decoded
                .read_arc(&self.at(file), |bytes| decode(file, bytes))
        } else {
            self.read(file).map(Arc::new)
        }
    }

    /// Writes `value` as JSON through a temporary file, returning any serialization or I/O error.
    /// A page compared for the change inbox records what changed against the copy it replaces.
    pub(crate) fn try_write<T: Serialize + 'static>(
        &self,
        file: &str,
        value: &T,
    ) -> io::Result<()> {
        let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
        self.record_changes(file, value, &bytes);
        self.write_bytes(file, &bytes)
    }

    /// [`Core::try_write`] without the change inbox (the inbox's own file, `device.json`, etc.).
    pub(crate) fn try_write_plain(&self, file: &str, value: &impl Serialize) -> io::Result<()> {
        let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
        self.write_bytes(file, &bytes)
    }

    /// Fire-and-forget [`Core::try_write`]: logs any error and carries on.
    pub(crate) fn write<T: Serialize + 'static>(&self, file: &str, value: &T) {
        if let Err(error) = self.try_write(file, value) {
            warn!(file, %error, "not saved");
        }
    }

    /// Fire-and-forget [`Core::try_write_plain`]: logs any error and carries on.
    pub(crate) fn write_plain(&self, file: &str, value: &impl Serialize) {
        if let Err(error) = self.try_write_plain(file, value) {
            warn!(file, %error, "not saved");
        }
    }

    /// Writes raw `bytes` atomically and invalidates any cached decoded entry for `file`.
    pub(crate) fn write_bytes(&self, file: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.at(file);
        let result = write_atomic(&path, bytes);
        self.shared.decoded.forget(&path);
        result
    }
}

/// The largest process id Linux hands out (2^22). A temporary file of [`write_atomic`] carries
/// its writer's id; Kotlin's (`writeAtomically`) carry a nanosecond clock there, far larger, and
/// are Kotlin's to clean.
const PID_MAX: u32 = 1 << 22;

impl Core {
    /// Removes what a write cut short by a crash left: [`write_atomic`]'s
    /// temporary files from another process, in the data folder, the cached pages,
    /// and the cache folder. They can hold what the file they were replacing holds
    /// (the sealed password, tokens), so they don't stay.
    pub(crate) fn sweep_temporary(&self) {
        let own = std::process::id();
        let mut folders = vec![
            (self.dir.clone(), Sweep::Folder),
            (self.cache.clone(), Sweep::Folder),
            (self.at(PAGES), Sweep::Tree),
        ];
        let mut removed = 0_u32;
        while let Some((folder, sweep)) = folders.pop() {
            let Ok(entries) = fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name();
                let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
                if is_dir {
                    if sweep == Sweep::Tree {
                        folders.push((path, Sweep::Tree));
                    }
                } else if orphan(&name, own) {
                    match fs::remove_file(&path) {
                        Ok(()) => removed = removed.saturating_add(1),
                        Err(error) => warn!(%error, "temporary file not removed"),
                    }
                }
            }
        }
        if removed > 0 {
            info!(removed, "temporary files left by a crash removed");
        }
    }
}

/// How [`Core::sweep_temporary`] goes through a folder.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sweep {
    /// Its own files only.
    Folder,
    /// Its files and every folder under it (the cached pages).
    Tree,
}

/// Whether `name` is [`write_atomic`]'s temporary file (`<file>.<pid>.<n>.tmp`) from another
/// process than `own`.
fn orphan(name: &OsStr, own: u32) -> bool {
    let Some(rest) = name.to_str().and_then(|name| name.strip_suffix(".tmp")) else {
        return false;
    };
    let mut parts = rest.rsplitn(3, '.');
    let (Some(count), Some(pid), Some(file)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !file.is_empty()
        && count.parse::<u64>().is_ok()
        && pid
            .parse::<u32>()
            .is_ok_and(|pid| pid != own && pid <= PID_MAX)
}

/// Writes `bytes` to `path` through a temporary file beside it, synced before it replaces
/// `path`, so a crash leaves the old file or the new one; the folder is synced after, so the
/// new name survives a power cut too. Each write has a temporary file of its own, so two
/// writers to one file never trip over each other's.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut temp_name = path
        .file_name()
        .map_or_else(Default::default, OsStr::to_os_string);
    temp_name.push(format!(
        ".{}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let temp = path.with_file_name(temp_name);
    let written = File::create(&temp)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| fs::rename(&temp, path));
    if written.is_err()
        && let Err(error) = fs::remove_file(&temp)
        && error.kind() != io::ErrorKind::NotFound
    {
        warn!(%error, "temporary file not removed");
    }
    // The file is whole either way; a folder that can't be synced (some file systems refuse)
    // only risks the old copy after a power cut.
    if written.is_ok()
        && let Some(folder) = path.parent()
        && let Err(error) = File::open(folder).and_then(|folder| folder.sync_all())
    {
        debug!(%error, "folder not synced");
    }
    written
}

/// Past this together, the app's history (the change inbox, the saved Activity history and the
/// log files) is cut back. Cached VTOP pages and the student's files are not part of it.
const STORE_MAX_BYTES: u64 = 20 * 1024 * 1024;
/// What the history is cut back to, each store to its share.
const STORE_TARGET_BYTES: u64 = 10 * 1024 * 1024;

/// A store under the cap: its name in logs, its bytes used, and its trim to at most N bytes.
type CappedStore<'a> = (&'static str, u64, &'a dyn Fn(u64));

/// Each store's size to trim to, in proportion to its use, or `None` while under the cap.
fn store_shares(used: &[u64]) -> Option<Vec<u64>> {
    let total: u64 = used.iter().sum();
    (total > STORE_MAX_BYTES).then(|| {
        used.iter()
            .map(|&bytes| {
                (u128::from(bytes) * u128::from(STORE_TARGET_BYTES) / u128::from(total)) as u64
            })
            .collect()
    })
}

impl Core {
    /// Keeps the app's history small: past [`STORE_MAX_BYTES`] together, each store is cut to
    /// its share of [`STORE_TARGET_BYTES`], oldest first. Runs at start and after each sync.
    /// Blocking.
    pub fn enforce_store_cap(&self, flow: String) {
        crate::span("enforce_store_cap", &flow).in_scope(|| {
            let cache = self.cache.to_string_lossy().into_owned();
            let stores: [CappedStore<'_>; 3] = [
                // The current log rolls at 1 MB, so only the rolled one can go, whole.
                ("logs", obs::logs_bytes(&self.cache), &|_| {
                    obs::drop_rolled_log(&self.cache)
                }),
                ("activity", history::activity_bytes(cache.clone()), &|max| {
                    history::activity_trim(cache.clone(), max);
                }),
                ("changes", self.changes_bytes(), &|max| {
                    self.trim_changes(max)
                }),
            ];
            let Some(shares) = store_shares(&stores.map(|(_, bytes, _)| bytes)) else {
                return;
            };
            for ((store, before, trim), max) in stores.into_iter().zip(shares) {
                trim(max);
                info!(src = "store", store, before, max, "trimmed");
            }
        });
    }
}

fn decode<T: DeserializeOwned>(file: &str, bytes: &[u8]) -> Option<T> {
    serde_json::from_slice(bytes)
        .inspect_err(|error| warn!(file, %error, "unreadable"))
        .ok()
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod upgrade_tests;
