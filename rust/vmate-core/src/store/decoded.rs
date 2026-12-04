//! Cached files kept decoded: [`crate::Core::read_kept`] keeps what it parsed from the semester list,
//! the pick and each page, keyed by the file's path and type, so the next read of an unchanged
//! file costs a `stat` and a clone instead of a read and a parse. A hit needs the file's length,
//! modified time and inode as they were before it was read, so a file replaced any other way
//! (a test, an older build) is read again. [`crate::Core::write_bytes`] drops the path,
//! [`crate::Core::forget`] (sign-out, another student, cleared pages) everything in the core's
//! folder, and Developer's removals what they remove. Each core keeps its own ([`crate::Shared`]):
//! its budget is its own, and the copies go with it. Two cores on one folder (tests) each catch
//! the other's writes by the stamp.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

/// What the decoded copies may add up to, in the JSON bytes they came from; the least recently
/// used go first (the pages cache on disk has no cap).
const BUDGET: u64 = 4 << 20;
/// A bigger file is not kept in the decoded cache.
const LARGEST: u64 = BUDGET / 4;
/// Hard safety cap on a single cached file read so a corrupt or hostile file cannot OOM.
const MAX_READ_BYTES: u64 = 16 << 20;

/// The file as it was before it was read.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    inode: u64,
}

impl Stamp {
    fn from_meta(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(meta);
        #[cfg(not(unix))]
        let inode = 0;
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            inode,
        }
    }

    fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        Some(Self::from_meta(&meta))
    }

    fn of_file(file: &File) -> Option<Self> {
        let meta = file.metadata().ok()?;
        Some(Self::from_meta(&meta))
    }
}

struct Entry {
    stamp: Stamp,
    value: Arc<dyn Any + Send + Sync>,
    used: u64,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<(PathBuf, TypeId), Entry>,
    bytes: u64,
    clock: u64,
    /// Reads parsing outside the lock, by token: one whose path [`forget`] dropped meanwhile
    /// may hold what was there before, so it isn't kept.
    reads: HashMap<u64, Reading>,
    next_read: u64,
}

impl Cache {
    fn assert_invariants(&self) {
        debug_assert_eq!(
            self.bytes,
            self.entries
                .values()
                .map(|entry| entry.stamp.len)
                .sum::<u64>(),
            "Decoded::bytes drifted from sum of entry sizes"
        );
        debug_assert!(
            self.bytes <= BUDGET,
            "Decoded::bytes ({}) exceeded BUDGET ({BUDGET})",
            self.bytes
        );
    }
}

struct Reading {
    path: PathBuf,
    spoiled: bool,
}

/// A read's token, given back however the read ends.
struct Token<'a>(&'a Decoded, Option<u64>);

impl Drop for Token<'_> {
    fn drop(&mut self) {
        if let Some(token) = self.1 {
            self.0.cache().reads.remove(&token);
        }
    }
}

/// One core's decoded copies.
#[derive(Default)]
pub(crate) struct Decoded(Mutex<Cache>);

impl Decoded {
    fn cache(&self) -> MutexGuard<'_, Cache> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `path` decoded as `T`: the kept copy while the file is unchanged, else `load(bytes)`, kept.
    #[cfg_attr(not(test), expect(dead_code, reason = "used by tests and read_kept"))]
    pub(crate) fn read<T: Clone + Send + Sync + 'static>(
        &self,
        path: &Path,
        load: impl FnOnce(&[u8]) -> Option<T>,
    ) -> Option<T> {
        self.read_arc(path, load).map(Arc::unwrap_or_clone)
    }

    /// Like [`Decoded::read`], returning an `Arc<T>` directly so callers avoid cloning on hit.
    /// On miss, opens the file once and validates its size via `fstat` on that fd before reading
    /// to avoid TOCTOU races and unbounded allocations.
    pub(crate) fn read_arc<T: Send + Sync + 'static>(
        &self,
        path: &Path,
        load: impl FnOnce(&[u8]) -> Option<T>,
    ) -> Option<Arc<T>> {
        let key = (path.to_path_buf(), TypeId::of::<T>());
        let Some(path_stamp) = Stamp::of(path) else {
            self.forget(path);
            return None;
        };
        let mut token = {
            let mut cache = self.cache();
            cache.clock = cache.clock.saturating_add(1);
            let clock = cache.clock;
            if let Some(entry) = cache.entries.get_mut(&key)
                && entry.stamp == path_stamp
                && let Ok(value) = Arc::downcast::<T>(entry.value.clone())
            {
                entry.used = clock;
                return Some(value);
            }
            let token = cache.next_read;
            cache.next_read = cache.next_read.saturating_add(1);
            let reading = Reading {
                path: path.to_path_buf(),
                spoiled: false,
            };
            cache.reads.insert(token, reading);
            Token(self, Some(token))
        };
        let file = match File::open(path) {
            Ok(file) => file,
            Err(_) => {
                self.forget(path);
                return None;
            }
        };
        // fstat on the open fd itself so the stamp and size check match the exact file we read.
        let stamp = Stamp::of_file(&file)?;
        if stamp.len > MAX_READ_BYTES {
            return None;
        }
        let cacheable = stamp.len <= LARGEST;
        let cap = usize::try_from(stamp.len).unwrap_or(0);
        let mut bytes = Vec::with_capacity(cap);
        file.take(MAX_READ_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_READ_BYTES {
            return None;
        }
        let value = Arc::new(load(&bytes)?);
        let mut cache = self.cache();
        let fresh = token
            .1
            .take()
            .and_then(|token| cache.reads.remove(&token))
            .is_some_and(|reading| !reading.spoiled);
        if fresh && cacheable && bytes.len() as u64 == stamp.len {
            let used = cache.clock;
            let entry = Entry {
                stamp,
                value: value.clone(),
                used,
            };
            if let Some(old) = cache.entries.insert(key, entry) {
                cache.bytes = cache.bytes.saturating_sub(old.stamp.len);
            }
            cache.bytes = cache.bytes.saturating_add(stamp.len);
            while cache.bytes > BUDGET {
                let Some(oldest) = cache
                    .entries
                    .iter()
                    .min_by_key(|(_, entry)| entry.used)
                    .map(|(key, _)| key.clone())
                else {
                    break;
                };
                if let Some(gone) = cache.entries.remove(&oldest) {
                    cache.bytes = cache.bytes.saturating_sub(gone.stamp.len);
                }
            }
            cache.assert_invariants();
        }
        Some(value)
    }

    /// Drops the copies of `path` and of every file under it (written, removed, or a folder
    /// removed).
    pub(crate) fn forget(&self, path: &Path) {
        let mut cache = self.cache();
        let mut freed = 0_u64;
        cache.entries.retain(|(at, _), entry| {
            let keep = !at.starts_with(path);
            if !keep {
                freed = freed.saturating_add(entry.stamp.len);
            }
            keep
        });
        cache.bytes = cache.bytes.saturating_sub(freed);
        cache.assert_invariants();
        for reading in cache.reads.values_mut() {
            if reading.path.starts_with(path) {
                reading.spoiled = true;
            }
        }
    }

    /// How many copies are kept, for tests.
    #[cfg(test)]
    pub(crate) fn kept(&self, path: &Path) -> usize {
        self.cache()
            .entries
            .keys()
            .filter(|(at, _)| at == path)
            .count()
    }
}

#[cfg(test)]
mod tests;
