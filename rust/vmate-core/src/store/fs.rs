//! Narrow filesystem port for the store, decoded cache and settings: [`RealFs`] on native OSes
//! (zero behavior change on real disks) and [`InMemoryFs`] on `wasm32` (with optional durable
//! [`FsPersistence`] hooks) and in deterministic tests (with power-loss crash and `ENOSPC` fault
//! injection).

#[cfg(not(target_arch = "wasm32"))]
use std::collections::hash_map::RandomState;
#[cfg(any(not(target_arch = "wasm32"), test))]
use std::ffi::OsStr;
use std::ffi::OsString;
#[cfg(not(target_arch = "wasm32"))]
use std::fs::{self, File};
#[cfg(not(target_arch = "wasm32"))]
use std::hash::BuildHasher;
use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
use std::ops::Deref;
use std::path::Path;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::time::SystemTime;

#[cfg(not(target_arch = "wasm32"))]
use tracing::{debug, info, warn};

/// The largest process id Linux hands out (2^22). A temporary file of [`FileSystem::write_atomic`]
/// carries its writer's id; Kotlin's (`writeAtomically`) carry a nanosecond clock there, far
/// larger, and are Kotlin's to clean.
#[cfg(any(not(target_arch = "wasm32"), test))]
const PID_MAX: u32 = 1 << 22;

/// Converts a native [`SystemTime`] to Unix milliseconds without panicking on pre-epoch stamps.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn system_time_to_ms(time: SystemTime) -> Option<i64> {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(elapsed) => i64::try_from(elapsed.as_millis()).ok(),
        Err(before) => i64::try_from(before.duration().as_millis())
            .ok()
            .and_then(i64::checked_neg),
    }
}

/// Metadata stamp captured from a file before reading, used by the decoded cache to detect
/// out-of-band replacements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileStamp {
    pub(crate) len: u64,
    /// Last modification time in Unix milliseconds.
    pub(crate) modified: Option<i64>,
    pub(crate) inode: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl FileStamp {
    pub(crate) fn from_meta(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(meta);
        #[cfg(not(unix))]
        let inode = 0;
        Self {
            len: meta.len(),
            modified: meta.modified().ok().and_then(system_time_to_ms),
            inode,
        }
    }
}

/// One directory entry returned by [`FileSystem::list_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DirEntryInfo {
    pub(crate) name: OsString,
    pub(crate) is_dir: bool,
    pub(crate) len: u64,
    /// Last modification time in Unix milliseconds.
    pub(crate) modified: Option<i64>,
}

/// Narrow filesystem port used by `store`, `store::decoded`, and `settings`.
pub(crate) trait FileSystem: Send + Sync {
    /// Returns metadata stamp for `path` without reading its contents.
    fn stat(&self, path: &Path) -> io::Result<FileStamp>;

    /// Reads the entire file at `path`.
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>>;

    /// Opens `path` once, captures its [`FileStamp`] on that open descriptor before reading, and
    /// refuses files larger than `max_bytes`.
    fn read_capped_with_stamp(
        &self,
        path: &Path,
        max_bytes: usize,
    ) -> io::Result<(Vec<u8>, FileStamp)>;

    /// Writes `bytes` to `path` atomically through a synced temporary file beside `path`.
    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;

    /// Removes the file at `path`.
    fn remove_file(&self, path: &Path) -> io::Result<()>;

    /// Removes the directory tree at `path`.
    fn remove_dir_all(&self, path: &Path) -> io::Result<()>;

    /// Creates `path` and any missing parent directories.
    fn create_dir_all(&self, path: &Path) -> io::Result<()>;

    /// Lists direct entries in `path` without following directory symlinks.
    fn list_dir(&self, path: &Path) -> io::Result<Vec<DirEntryInfo>>;

    /// Whether a file or directory exists at `path`.
    fn exists(&self, path: &Path) -> bool;

    /// Removes crash-leftover `.tmp` files written by another process under `dir`.
    fn sweep_orphans(&self, dir: &Path) {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = dir;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let own = std::process::id();
            let mut folders = vec![dir.to_path_buf()];
            let mut removed = 0_u32;
            while let Some(folder) = folders.pop() {
                let Ok(entries) = self.list_dir(&folder) else {
                    continue;
                };
                for entry in entries {
                    let path = folder.join(&entry.name);
                    if entry.is_dir {
                        folders.push(path);
                    } else if orphan(&entry.name, own) {
                        match self.remove_file(&path) {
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
}

/// Handle wrapper around `Arc<dyn FileSystem>` that defaults to [`RealFs`] natively and
/// [`InMemoryFs`] on `wasm32`, so [`crate::Shared`] stays `#[derive(Default)]`.
#[derive(Clone)]
pub(crate) struct Fs(Arc<dyn FileSystem>);

impl Fs {
    pub(crate) fn new(fs: Arc<dyn FileSystem>) -> Self {
        Self(fs)
    }

    pub(crate) fn into_arc(self) -> Arc<dyn FileSystem> {
        self.0
    }
}

impl Default for Fs {
    fn default() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self(Arc::new(RealFs::new()))
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self(Arc::new(InMemoryFs::new()))
        }
    }
}

impl Deref for Fs {
    type Target = dyn FileSystem;

    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}

/// Real OS filesystem with an instance-scoped atomic temp-file sequence counter (no process-global
/// counter).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct RealFs {
    next: AtomicU64,
}

#[cfg(not(target_arch = "wasm32"))]
impl RealFs {
    pub(crate) fn new() -> Self {
        // Seed each instance's sequence from OS entropy so concurrent instances in the same
        // process do not collide on `<file>.<pid>.<n>.tmp` without needing a process-global static.
        let seed = RandomState::new().hash_one(std::thread::current().id());
        Self {
            next: AtomicU64::new(seed),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for RealFs {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl FileSystem for RealFs {
    fn stat(&self, path: &Path) -> io::Result<FileStamp> {
        let meta = fs::metadata(path)?;
        Ok(FileStamp::from_meta(&meta))
    }

    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn read_capped_with_stamp(
        &self,
        path: &Path,
        max_bytes: usize,
    ) -> io::Result<(Vec<u8>, FileStamp)> {
        let file = File::open(path)?;
        // fstat on the open fd itself so the stamp and size check match the exact file we read.
        let stamp = FileStamp::from_meta(&file.metadata()?);
        let max_u64 = max_bytes as u64;
        if stamp.len > max_u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "file exceeds read cap",
            ));
        }
        let cap = usize::try_from(stamp.len).unwrap_or(0);
        let mut bytes = Vec::with_capacity(cap);
        file.take(max_u64.saturating_add(1))
            .read_to_end(&mut bytes)?;
        if bytes.len() > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "file exceeds read cap",
            ));
        }
        Ok((bytes, stamp))
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut temp_name = path
            .file_name()
            .map_or_else(Default::default, OsStr::to_os_string);
        temp_name.push(format!(
            ".{}.{}.tmp",
            std::process::id(),
            self.next.fetch_add(1, Ordering::Relaxed)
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

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> io::Result<()> {
        fs::remove_dir_all(path)
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> io::Result<Vec<DirEntryInfo>> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(path)?.flatten() {
            let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
            let (len, modified) = entry.metadata().map_or((0, None), |meta| {
                (meta.len(), meta.modified().ok().and_then(system_time_to_ms))
            });
            entries.push(DirEntryInfo {
                name: entry.file_name(),
                is_dir,
                len,
                modified,
            });
        }
        Ok(entries)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
}

/// Whether `name` is [`FileSystem::write_atomic`]'s temporary file (`<file>.<pid>.<n>.tmp`) from
/// another process than `own`.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(crate) fn orphan(name: &OsStr, own: u32) -> bool {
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

pub use mem::{FsPersistence, InMemoryFs};

mod mem {
    use std::collections::{BTreeMap, BTreeSet};
    #[cfg(test)]
    use std::ffi::OsStr;
    use std::io;
    use std::path::{Component, Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use super::{DirEntryInfo, FileStamp, FileSystem};

    /// Durable persistence hook for [`InMemoryFs`] (for example, browser IndexedDB on `wasm32`).
    ///
    /// Every callback is invoked *after* the internal filesystem mutex is released so the host
    /// implementation can safely re-enter or dispatch async storage writes without lock inversion.
    pub trait FsPersistence: Send + Sync {
        /// Called after a committed write to canonical `path`.
        fn on_write(&self, path: &str, bytes: &[u8]);
        /// Called after removing the file at canonical `path`.
        fn on_remove(&self, path: &str);
        /// Called after recursively removing the directory tree at canonical `path`.
        fn on_remove_dir(&self, path: &str);
    }

    struct MemFile {
        bytes: Vec<u8>,
        inode: u64,
        modified: i64,
    }

    struct MemState {
        dirs: BTreeSet<PathBuf>,
        files: BTreeMap<PathBuf, MemFile>,
        next_inode: u64,
        #[cfg(test)]
        next_tmp: u64,
        #[cfg(test)]
        fail_writes_enospc: bool,
        #[cfg(test)]
        crash_next_write: bool,
    }

    impl MemState {
        fn new() -> Self {
            let mut dirs = BTreeSet::new();
            dirs.insert(PathBuf::from("/"));
            dirs.insert(PathBuf::new());
            Self {
                dirs,
                files: BTreeMap::new(),
                next_inode: 1,
                #[cfg(test)]
                next_tmp: 0,
                #[cfg(test)]
                fail_writes_enospc: false,
                #[cfg(test)]
                crash_next_write: false,
            }
        }

        fn alloc_file(&mut self, bytes: Vec<u8>) -> MemFile {
            let inode = self.next_inode;
            self.next_inode = self.next_inode.saturating_add(1);
            let modified = i64::try_from(inode).unwrap_or(i64::MAX);
            MemFile {
                bytes,
                inode,
                modified,
            }
        }

        fn ensure_dirs(&mut self, dir: &Path) -> io::Result<()> {
            let dir = normalize(dir);
            for ancestor in dir.ancestors() {
                if self.files.contains_key(ancestor) {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "ancestor path is a file",
                    ));
                }
            }
            for ancestor in dir.ancestors() {
                self.dirs.insert(ancestor.to_path_buf());
            }
            Ok(())
        }
    }

    /// In-memory [`FileSystem`] for `wasm32` (backed by an optional [`FsPersistence`] hook such as
    /// IndexedDB) and deterministic tests (supporting simulated power-loss crashes, `ENOSPC` fault
    /// injection, file corruption/truncation, and simulated restarts by reusing the same
    /// `Arc<InMemoryFs>` across fresh `Core` instances).
    pub struct InMemoryFs {
        state: Mutex<MemState>,
        persistence: Option<Arc<dyn FsPersistence>>,
    }

    impl Default for InMemoryFs {
        fn default() -> Self {
            Self::new()
        }
    }

    impl InMemoryFs {
        pub fn new() -> Self {
            Self {
                state: Mutex::new(MemState::new()),
                persistence: None,
            }
        }

        /// Creates an [`InMemoryFs`] that mirrors every committed write/remove to `persistence`.
        pub fn with_persistence(persistence: Arc<dyn FsPersistence>) -> Self {
            Self {
                state: Mutex::new(MemState::new()),
                persistence: Some(persistence),
            }
        }

        /// Hydrates pre-existing `(path, bytes)` entries (e.g. loaded from IndexedDB on boot)
        /// without firing [`FsPersistence`] callbacks. Missing parent directories are created.
        pub fn preload(&self, entries: Vec<(String, Vec<u8>)>) {
            let mut state = self.lock();
            for (raw_path, bytes) in entries {
                let path = normalize(Path::new(&raw_path));
                if path.as_os_str().is_empty() {
                    continue;
                }
                if let Some(parent) = path.parent() {
                    for ancestor in parent.ancestors() {
                        state.dirs.insert(ancestor.to_path_buf());
                    }
                }
                state.dirs.remove(&path);
                let file = state.alloc_file(bytes);
                state.files.insert(path, file);
            }
        }

        fn lock(&self) -> MutexGuard<'_, MemState> {
            self.state.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// Toggles simulated `ENOSPC` (`io::ErrorKind::StorageFull`) failures on `write_atomic`.
        #[cfg(test)]
        pub(crate) fn fail_writes_enospc(&self, fail: bool) {
            self.lock().fail_writes_enospc = fail;
        }

        /// Arms a single-shot power-loss crash on the next `write_atomic`: writes an uncommitted
        /// `.tmp` file from a simulated dead process and aborts before `rename`, leaving any
        /// previous committed file intact.
        #[cfg(test)]
        pub(crate) fn crash_next_write(&self) {
            self.lock().crash_next_write = true;
        }

        /// Overwrites (or creates, with parent directories) `path` with arbitrary `bytes`, bumping
        /// its inode/timestamp so caches observe the change.
        #[cfg(test)]
        pub(crate) fn corrupt_file(&self, path: impl AsRef<Path>, bytes: &[u8]) {
            let path = normalize(path.as_ref());
            let mut state = self.lock();
            if let Some(parent) = path.parent() {
                for ancestor in parent.ancestors() {
                    state.dirs.insert(ancestor.to_path_buf());
                }
            }
            state.dirs.remove(&path);
            let file = state.alloc_file(bytes.to_vec());
            state.files.insert(path, file);
        }

        /// Truncates an existing file at `path` to at most `len` bytes, bumping its inode/timestamp.
        #[cfg(test)]
        pub(crate) fn truncate_file(&self, path: impl AsRef<Path>, len: usize) {
            let path = normalize(path.as_ref());
            let mut state = self.lock();
            if let Some(existing) = state.files.get(&path) {
                let mut truncated = existing.bytes.clone();
                truncated.truncate(len);
                let file = state.alloc_file(truncated);
                state.files.insert(path, file);
            }
        }

        /// Test setup helper: writes `bytes` directly without triggering fault injection.
        #[cfg(test)]
        pub(crate) fn write_raw(&self, path: impl AsRef<Path>, bytes: &[u8]) {
            self.corrupt_file(path, bytes);
        }

        /// Test inspection helper: reads raw bytes at `path` if present.
        #[cfg(test)]
        pub(crate) fn read_raw(&self, path: impl AsRef<Path>) -> Option<Vec<u8>> {
            let path = normalize(path.as_ref());
            self.lock().files.get(&path).map(|f| f.bytes.clone())
        }

        /// Test inspection helper: lists `.tmp` files currently stored anywhere under `dir`.
        #[cfg(test)]
        pub(crate) fn temp_files_in(&self, dir: impl AsRef<Path>) -> Vec<PathBuf> {
            let dir = normalize(dir.as_ref());
            self.lock()
                .files
                .keys()
                .filter(|path| {
                    path.starts_with(&dir)
                        && path
                            .file_name()
                            .and_then(OsStr::to_str)
                            .is_some_and(|name| name.ends_with(".tmp"))
                })
                .cloned()
                .collect()
        }
    }

    impl FileSystem for InMemoryFs {
        fn stat(&self, path: &Path) -> io::Result<FileStamp> {
            let path = normalize(path);
            let state = self.lock();
            if let Some(file) = state.files.get(&path) {
                Ok(FileStamp {
                    len: file.bytes.len() as u64,
                    modified: Some(file.modified),
                    inode: file.inode,
                })
            } else if state.dirs.contains(&path) {
                Ok(FileStamp {
                    len: 0,
                    modified: None,
                    inode: 0,
                })
            } else {
                Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
            }
        }

        fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
            let path = normalize(path);
            let state = self.lock();
            if let Some(file) = state.files.get(&path) {
                Ok(file.bytes.clone())
            } else if state.dirs.contains(&path) {
                Err(io::Error::new(
                    io::ErrorKind::IsADirectory,
                    "is a directory",
                ))
            } else {
                Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
            }
        }

        fn read_capped_with_stamp(
            &self,
            path: &Path,
            max_bytes: usize,
        ) -> io::Result<(Vec<u8>, FileStamp)> {
            let path = normalize(path);
            let state = self.lock();
            if let Some(file) = state.files.get(&path) {
                if file.bytes.len() > max_bytes {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "file exceeds read cap",
                    ));
                }
                let stamp = FileStamp {
                    len: file.bytes.len() as u64,
                    modified: Some(file.modified),
                    inode: file.inode,
                };
                Ok((file.bytes.clone(), stamp))
            } else if state.dirs.contains(&path) {
                Err(io::Error::new(
                    io::ErrorKind::IsADirectory,
                    "is a directory",
                ))
            } else {
                Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
            }
        }

        fn write_atomic(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
            let path = normalize(path);
            {
                let mut state = self.lock();
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                    && !state.dirs.contains(parent)
                {
                    return Err(io::Error::new(
                        io::ErrorKind::NotFound,
                        "parent directory does not exist",
                    ));
                }
                if state.dirs.contains(&path) {
                    return Err(io::Error::new(
                        io::ErrorKind::IsADirectory,
                        "path is a directory",
                    ));
                }
                #[cfg(test)]
                if state.fail_writes_enospc {
                    return Err(io::Error::new(
                        io::ErrorKind::StorageFull,
                        "simulated ENOSPC",
                    ));
                }
                #[cfg(test)]
                if state.crash_next_write {
                    state.crash_next_write = false;
                    let seq = state.next_tmp;
                    state.next_tmp = state.next_tmp.saturating_add(1);
                    let own = std::process::id();
                    let dead_pid = if own == 4321 { 4322 } else { 4321 };
                    let mut temp_name = path
                        .file_name()
                        .map_or_else(Default::default, OsStr::to_os_string);
                    temp_name.push(format!(".{dead_pid}.{seq}.tmp"));
                    let temp = path.with_file_name(temp_name);
                    // Write a partial uncommitted temp file and drop before rename so the previous
                    // committed file stays intact while an orphan `.tmp` remains for recovery sweep.
                    let partial = bytes.get(..bytes.len() / 2).unwrap_or(bytes).to_vec();
                    let file = state.alloc_file(partial);
                    state.files.insert(temp, file);
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "simulated power loss before rename",
                    ));
                }
                let file = state.alloc_file(bytes.to_vec());
                state.files.insert(path.clone(), file);
            }
            if let Some(persistence) = &self.persistence {
                persistence.on_write(&path.to_string_lossy(), bytes);
            }
            Ok(())
        }

        fn remove_file(&self, path: &Path) -> io::Result<()> {
            let path = normalize(path);
            {
                let mut state = self.lock();
                if state.files.remove(&path).is_none() {
                    if state.dirs.contains(&path) {
                        return Err(io::Error::new(
                            io::ErrorKind::IsADirectory,
                            "is a directory",
                        ));
                    }
                    return Err(io::Error::new(io::ErrorKind::NotFound, "not found"));
                }
            }
            if let Some(persistence) = &self.persistence {
                persistence.on_remove(&path.to_string_lossy());
            }
            Ok(())
        }

        fn remove_dir_all(&self, path: &Path) -> io::Result<()> {
            let path = normalize(path);
            {
                let mut state = self.lock();
                if !state.dirs.contains(&path) && !state.files.contains_key(&path) {
                    return Err(io::Error::new(io::ErrorKind::NotFound, "not found"));
                }
                state.dirs.retain(|dir| !dir.starts_with(&path));
                state.files.retain(|file, _| !file.starts_with(&path));
            }
            if let Some(persistence) = &self.persistence {
                persistence.on_remove_dir(&path.to_string_lossy());
            }
            Ok(())
        }

        fn create_dir_all(&self, path: &Path) -> io::Result<()> {
            self.lock().ensure_dirs(path)
        }

        fn list_dir(&self, path: &Path) -> io::Result<Vec<DirEntryInfo>> {
            let path = normalize(path);
            let state = self.lock();
            if !state.dirs.contains(&path) {
                return Err(io::Error::new(io::ErrorKind::NotFound, "not found"));
            }
            let mut entries = Vec::new();
            for dir in &state.dirs {
                if dir != &path
                    && dir.parent() == Some(path.as_path())
                    && let Some(name) = dir.file_name()
                {
                    entries.push(DirEntryInfo {
                        name: name.to_os_string(),
                        is_dir: true,
                        len: 0,
                        modified: None,
                    });
                }
            }
            for (file_path, file) in &state.files {
                if file_path.parent() == Some(path.as_path())
                    && let Some(name) = file_path.file_name()
                {
                    entries.push(DirEntryInfo {
                        name: name.to_os_string(),
                        is_dir: false,
                        len: file.bytes.len() as u64,
                        modified: Some(file.modified),
                    });
                }
            }
            Ok(entries)
        }

        fn exists(&self, path: &Path) -> bool {
            let path = normalize(path);
            let state = self.lock();
            state.files.contains_key(&path) || state.dirs.contains(&path)
        }
    }

    fn normalize(path: &Path) -> PathBuf {
        let mut out = PathBuf::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    out.pop();
                }
                other => out.push(other.as_os_str()),
            }
        }
        out
    }
}
