//! Docs library index (`docs/index.json`) and download folder bookkeeping (`docs/downloads.json`).
//!
//! Keeps `index.json` in [`StoredDocIndex`]'s exact JSON shape so existing files read unchanged.
//! File I/O and SAF operations stay in Kotlin (`Docs.kt`, `Downloads.kt`); Kotlin calls Rust
//! after each SAF write or delete. Logs never include file names.

use std::collections::HashMap;
use std::fs;
use std::sync::PoisonError;

use tracing::warn;

use crate::store::write_atomic;
use crate::{Core, traced_sync};
use vmate_domain::foundations::docs::{
    Doc, DocIndex, DocKind, DocReconcile, DocSort, FolderFile, PendingDownload, StoredDocIndex,
    StoredSavedFile, merge_legacy_pending, saved_files_by_name,
};
use vmate_domain::policy::problem::CoreError;

const INDEX_FILE: &str = "docs/index.json";
const DOWNLOADS_FILE: &str = "docs/downloads.json";
/// DownloadManager downloads still to copy into the download folder, kept across launches.
const PENDING_FILE: &str = "docs/pending.json";

/// Per-core in-memory Docs index and download bookkeeping state, lazily read from disk on first use.
#[derive(Default)]
pub(crate) struct State {
    index_loaded: bool,
    index: DocIndex,
    downloads_loaded: bool,
    downloads: Vec<StoredSavedFile>,
}

impl State {
    fn ensure_index(&mut self, core: &Core) {
        if self.index_loaded {
            return;
        }
        let path = core.at(INDEX_FILE);
        if path.is_file() {
            match fs::read(&path) {
                Ok(bytes) => match serde_json::from_slice::<StoredDocIndex>(&bytes) {
                    // Older versions let several be the menu; only the newest stays it.
                    Ok(stored) => {
                        self.index = DocIndex {
                            reconcile_counter: self.index.reconcile_counter,
                            ..DocIndex::from_stored(stored)
                        }
                    }
                    Err(error) => warn!(file = INDEX_FILE, %error, "docs index unreadable"),
                },
                Err(error) => warn!(file = INDEX_FILE, %error, "docs index unreadable"),
            }
        }
        self.index_loaded = true;
    }

    fn save_index(&self, core: &Core) {
        let stored = self.index.to_stored();
        let path = core.at(INDEX_FILE);
        if let Some(parent) = path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            warn!(file = INDEX_FILE, %error, "docs dir not created");
            return;
        }
        match serde_json::to_vec(&stored) {
            Ok(bytes) => {
                if let Err(error) = write_atomic(&path, &bytes) {
                    warn!(file = INDEX_FILE, %error, "docs index not saved");
                }
            }
            Err(error) => warn!(file = INDEX_FILE, %error, "docs index not serialized"),
        }
    }

    fn save_and_push_index(&self, core: &Core) {
        self.save_index(core);
        core.events.shell.set_docs(self.index.docs.clone());
    }

    fn ensure_downloads(&mut self, core: &Core) {
        if self.downloads_loaded {
            return;
        }
        let path = core.at(DOWNLOADS_FILE);
        if path.is_file() {
            match fs::read(&path) {
                Ok(bytes) => match serde_json::from_slice::<Vec<StoredSavedFile>>(&bytes) {
                    Ok(files) => self.downloads = files,
                    Err(error) => warn!(file = DOWNLOADS_FILE, %error, "saved files unreadable"),
                },
                Err(error) => warn!(file = DOWNLOADS_FILE, %error, "saved files unreadable"),
            }
        }
        self.downloads_loaded = true;
    }

    fn save_downloads(&self, core: &Core) -> Result<(), CoreError> {
        let path = core.at(DOWNLOADS_FILE);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec(&self.downloads).map_err(|error| CoreError::Other {
            reason: error.to_string(),
        })?;
        write_atomic(&path, &bytes)?;
        Ok(())
    }
}

impl Core {
    /// Loads the Docs index if needed and pushes it into [`crate::shell::ShellHub`].
    pub(crate) fn push_docs(&self) {
        let mut state = self
            .shared
            .docs
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.ensure_index(self);
        self.events.shell.set_docs(state.index.docs.clone());
    }

    /// Every document in the Docs index, in saved order.
    pub fn docs(&self, flow: String) -> Vec<Doc> {
        traced_sync("docs", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            Ok(state.index.docs.clone())
        })
        .unwrap_or_default()
    }

    /// The library's saved sort option.
    pub fn docs_sort(&self, flow: String) -> DocSort {
        traced_sync("docs_sort", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            Ok(state.index.sort)
        })
        .unwrap_or_default()
    }

    /// Saves the library's sort option in `index.json`.
    pub fn docs_sort_set(&self, flow: String, sort: DocSort) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("docs_sort_set", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            state.index.set_sort(sort);
            state.save_index(self);
            Ok(())
        });
    }

    /// Filters and sorts the Docs index.
    pub fn docs_query(
        &self,
        flow: String,
        sort: DocSort,
        query: String,
        kind: Option<DocKind>,
    ) -> Vec<Doc> {
        traced_sync("docs_query", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            Ok(state.index.query(sort, &query, kind))
        })
        .unwrap_or_default()
    }

    /// Adds or replaces `doc` (matching by id or non-empty uri) and persists `index.json`.
    pub fn doc_add(&self, flow: String, doc: Doc) -> Vec<Doc> {
        traced_sync("doc_add", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            state.index.add(doc);
            state.save_and_push_index(self);
            Ok(state.index.docs.clone())
        })
        .unwrap_or_default()
    }

    /// Renames `id` to trimmed `name` (blank keeps the old name).
    pub fn doc_rename(&self, flow: String, id: String, name: String) -> Vec<Doc> {
        traced_sync("doc_rename", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            if state.index.rename(&id, &name) {
                state.save_and_push_index(self);
            }
            Ok(state.index.docs.clone())
        })
        .unwrap_or_default()
    }

    /// Marks `id` as the mess menu, the only one (the others stay plain files), or unmarks it.
    pub fn doc_set_mess_menu(&self, flow: String, id: String, on: bool) -> Vec<Doc> {
        traced_sync("doc_set_mess_menu", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            if state.index.set_mess_menu(&id, on) {
                state.save_and_push_index(self);
            }
            Ok(state.index.docs.clone())
        })
        .unwrap_or_default()
    }

    /// Records `now_ms` as when `id` was last opened.
    pub fn doc_opened(&self, flow: String, id: String, now_ms: i64) -> Vec<Doc> {
        traced_sync("doc_opened", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            if state.index.mark_opened(&id, now_ms) {
                state.save_and_push_index(self);
            }
            Ok(state.index.docs.clone())
        })
        .unwrap_or_default()
    }

    /// Saves viewer `page` and `zoom` for `id`.
    pub fn doc_save_view(&self, flow: String, id: String, page: i32, zoom: f64) -> Vec<Doc> {
        traced_sync("doc_save_view", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            if state.index.save_view(&id, page, zoom) {
                state.save_and_push_index(self);
            }
            Ok(state.index.docs.clone())
        })
        .unwrap_or_default()
    }

    /// Removes `id` from the index, persists `index.json`, and returns the removed [`Doc`].
    pub fn doc_remove(&self, flow: String, id: String) -> Option<Doc> {
        traced_sync("doc_remove", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            let Some(removed) = state.index.remove(&id) else {
                return Ok(None);
            };
            state.save_and_push_index(self);
            Ok(Some(removed))
        })
        .ok()
        .flatten()
    }

    /// The mess menu in use ([`active_mess_menu`]).
    pub fn docs_active_mess_menu(&self, flow: String) -> Option<Doc> {
        traced_sync("docs_active_mess_menu", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            Ok(state.index.active_mess_menu())
        })
        .ok()
        .flatten()
    }

    /// Remaps document URIs after a download-folder move (`old_uri -> new_uri`).
    pub fn docs_remap(&self, flow: String, moves: HashMap<String, String>) -> Vec<Doc> {
        traced_sync("docs_remap", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            // Saved whether or not a URI moved, as before.
            state.index.remap(&moves);
            state.save_and_push_index(self);
            Ok(state.index.docs.clone())
        })
        .unwrap_or_default()
    }

    /// Replaces the entire list (used after one-time migration out of app storage).
    pub fn docs_replace_all(&self, flow: String, docs: Vec<Doc>) -> Vec<Doc> {
        traced_sync("docs_replace_all", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);
            state.index.docs = docs;
            state.save_and_push_index(self);
            Ok(state.index.docs.clone())
        })
        .unwrap_or_default()
    }

    /// Catches up with external edits in the download folder: removes deleted files, matches
    /// renames by size and kind, and adds newly appearing files with source `"folder"`.
    pub fn docs_reconcile(
        &self,
        flow: String,
        files: Vec<FolderFile>,
        now_ms: i64,
    ) -> DocReconcile {
        traced_sync("docs_reconcile", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_index(self);

            let reconciled = state.index.reconcile(&files, now_ms);
            if reconciled.changed {
                state.save_and_push_index(self);
            }
            Ok(reconciled)
        })
        .unwrap_or_else(|_| DocReconcile {
            changed: false,
            docs: Vec::new(),
            removed: 0,
            renamed: 0,
            added: 0,
        })
    }

    /// DownloadManager download `id` started; [`Self::docs_downloads_pending`] lists it until
    /// [`Self::docs_download_finished`].
    pub fn docs_download_started(&self, flow: String, id: i64, source: String, name: String) {
        self.update_pending(&flow, |pending| {
            pending.retain(|p| p.id != id);
            pending.push(PendingDownload { id, source, name });
        });
    }

    /// Download `id` was saved or failed: it is not resumed again.
    pub fn docs_download_finished(&self, flow: String, id: i64) {
        self.update_pending(&flow, |pending| pending.retain(|p| p.id != id));
    }

    /// Downloads to resume at launch. `legacy` is older versions' `"docs_downloads"` prefs (the
    /// id → `"<source>/<name>"`), taken in once.
    pub fn docs_downloads_pending(
        &self,
        flow: String,
        legacy: HashMap<String, String>,
    ) -> Vec<PendingDownload> {
        self.update_pending(&flow, |pending| merge_legacy_pending(pending, &legacy))
    }

    /// True while `docs/downloads.json` has not been created yet (one-time import from
    /// `"downloads"` SharedPreferences needed).
    pub fn downloads_needs_import(&self, flow: String) -> bool {
        traced_sync("downloads_needs_import", &flow, || {
            Ok(!self.at(DOWNLOADS_FILE).is_file())
        })
        .unwrap_or(false)
    }

    /// Imports legacy `"downloads"` SharedPreferences `saved` list into `docs/downloads.json`.
    pub fn downloads_import(
        &self,
        flow: String,
        files: Vec<StoredSavedFile>,
    ) -> Result<(), CoreError> {
        traced_sync("downloads_import", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let prev = std::mem::replace(&mut state.downloads, files);
            if let Err(error) = state.save_downloads(self) {
                state.downloads = prev;
                return Err(error);
            }
            state.downloads_loaded = true;
            Ok(())
        })
    }

    /// Records a file this app saved into the download folder.
    pub fn downloads_saved(&self, flow: String, name: String, uri: String, mime: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("downloads_saved", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_downloads(self);
            state.downloads.push(StoredSavedFile { uri, name, mime });
            if let Err(error) = state.save_downloads(self) {
                warn!(file = DOWNLOADS_FILE, %error, "saved files not saved");
            }
            Ok(())
        });
    }

    /// Updates a tracked download's URI after a folder move.
    pub fn downloads_moved(&self, flow: String, old_uri: String, new_uri: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("downloads_moved", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_downloads(self);
            for file in &mut state.downloads {
                if file.uri == old_uri {
                    file.uri = new_uri.clone();
                }
            }
            if let Err(error) = state.save_downloads(self) {
                warn!(file = DOWNLOADS_FILE, %error, "saved files not saved");
            }
            Ok(())
        });
    }

    /// Forgets a tracked download (after deletion or when its old URI is gone).
    pub fn downloads_forget(&self, flow: String, uri: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("downloads_forget", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_downloads(self);
            state.downloads.retain(|f| f.uri != uri);
            if let Err(error) = state.save_downloads(self) {
                warn!(file = DOWNLOADS_FILE, %error, "saved files not saved");
            }
            Ok(())
        });
    }

    /// All tracked saved files, in saved order, for folder moves.
    pub fn downloads_saved_list(&self, flow: String) -> Vec<StoredSavedFile> {
        traced_sync("downloads_saved_list", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_downloads(self);
            Ok(state.downloads.clone())
        })
        .unwrap_or_default()
    }

    /// What the app saved, by file name → URI (the newest when a name repeats).
    pub fn downloads_saved_by_name(&self, flow: String) -> HashMap<String, String> {
        traced_sync("downloads_saved_by_name", &flow, || {
            let mut state = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.ensure_downloads(self);
            Ok(saved_files_by_name(&state.downloads))
        })
        .unwrap_or_default()
    }
}

impl Core {
    fn update_pending(
        &self,
        flow: &str,
        change: impl FnOnce(&mut Vec<PendingDownload>),
    ) -> Vec<PendingDownload> {
        traced_sync("docs_pending", flow, || {
            let _one = self
                .shared
                .docs
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let mut pending: Vec<PendingDownload> = self.read(PENDING_FILE).unwrap_or_default();
            let before = pending.clone();
            change(&mut pending);
            if pending != before {
                fs::create_dir_all(self.at("docs"))?;
                self.write_plain(PENDING_FILE, &pending);
            }
            Ok(pending)
        })
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
