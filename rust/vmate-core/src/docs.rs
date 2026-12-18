//! Docs library index (`docs/index.json`) and download folder bookkeeping (`docs/downloads.json`).
//!
//! Keeps `index.json` in [`StoredDocIndex`]'s exact JSON shape so existing files read unchanged.
//! Kotlin owns SAF writes and deletes. Script downloads use app-private storage and the same
//! Docs index. Logs never include file names.

use std::collections::HashMap;
use std::sync::{MutexGuard, PoisonError};

use tracing::warn;
use vtop_client::{
    VtopError,
    config::DEFAULT_BASE_URL,
    http::{Request, form_encode, http_date},
    machine::OnePost,
    spec::{PageSpec, Query},
};

use crate::{Core, Shared, traced_sync};
use vmate_domain::foundations::docs::{
    Doc, DocIndex, DocKind, DocReconcile, DocSort, FolderFile, PendingDownload, StoredDocIndex,
    StoredSavedFile,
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

impl Shared {
    fn docs(&self) -> MutexGuard<'_, State> {
        self.docs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn docs_write(&self) -> MutexGuard<'_, ()> {
        self.docs_write
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Core {
    fn ensure_index_loaded(&self) {
        if self.shared.docs().index_loaded {
            return;
        }
        let _write = self.shared.docs_write();
        self.ensure_index_loaded_with_write(&_write);
    }

    fn ensure_index_loaded_with_write(&self, _write: &MutexGuard<'_, ()>) {
        if self.shared.docs().index_loaded {
            return;
        }
        let path = self.at(INDEX_FILE);
        let mut loaded = DocIndex::default();
        if self.shared.fs.exists(&path) {
            match self.shared.fs.read_bytes(&path) {
                Ok(bytes) => match serde_json::from_slice::<StoredDocIndex>(&bytes) {
                    // Older versions let several be the menu; only the newest stays it.
                    Ok(stored) => {
                        loaded.load_stored(stored);
                    }
                    Err(error) => warn!(file = INDEX_FILE, %error, "docs index unreadable"),
                },
                Err(error) => warn!(file = INDEX_FILE, %error, "docs index unreadable"),
            }
        }
        let mut state = self.shared.docs();
        if !state.index_loaded {
            state.index = loaded;
            state.index_loaded = true;
        }
    }

    fn persist_index(&self, index: &DocIndex) -> Result<(), CoreError> {
        let stored = index.to_stored();
        let path = self.at(INDEX_FILE);
        if let Some(parent) = path.parent() {
            self.shared.fs.create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec(&stored).map_err(|error| CoreError::Other {
            reason: error.to_string(),
        })?;
        self.shared.fs.write_atomic(&path, &bytes)?;
        Ok(())
    }

    /// Serializes an index mutation under `docs_write`, persists `index.json` BEFORE mutating
    /// in-memory state (outside `Shared::docs`), and pushes the updated docs to the shell when
    /// `push` is true. On disk failure (`ENOSPC`/crash), in-memory state stays unchanged.
    fn mutate_index<R>(
        &self,
        push: bool,
        change: impl FnOnce(&mut DocIndex) -> (bool, R),
    ) -> Result<(Vec<Doc>, R), CoreError> {
        let _write = self.shared.docs_write();
        self.ensure_index_loaded_with_write(&_write);
        let mut next = self.shared.docs().index.clone();
        let (changed, out) = change(&mut next);
        if !changed {
            let docs = self.shared.docs().index.docs().to_vec();
            return Ok((docs, out));
        }
        if let Err(error) = self.persist_index(&next) {
            warn!(file = INDEX_FILE, %error, "docs index not saved");
            return Err(error);
        }
        let docs = {
            let mut state = self.shared.docs();
            state.index = next;
            state.index.docs().to_vec()
        };
        drop(_write);
        if push {
            self.events.shell.set_docs(docs.clone());
        }
        Ok((docs, out))
    }

    fn current_docs(&self) -> Vec<Doc> {
        self.ensure_index_loaded();
        self.shared.docs().index.docs().to_vec()
    }

    fn ensure_downloads_loaded(&self) {
        if self.shared.docs().downloads_loaded {
            return;
        }
        let _write = self.shared.docs_write();
        self.ensure_downloads_loaded_with_write(&_write);
    }

    fn ensure_downloads_loaded_with_write(&self, _write: &MutexGuard<'_, ()>) {
        if self.shared.docs().downloads_loaded {
            return;
        }
        let path = self.at(DOWNLOADS_FILE);
        let mut loaded = Vec::new();
        if self.shared.fs.exists(&path) {
            match self.shared.fs.read_bytes(&path) {
                Ok(bytes) => match serde_json::from_slice::<Vec<StoredSavedFile>>(&bytes) {
                    Ok(files) => loaded = files,
                    Err(error) => warn!(file = DOWNLOADS_FILE, %error, "saved files unreadable"),
                },
                Err(error) => warn!(file = DOWNLOADS_FILE, %error, "saved files unreadable"),
            }
        }
        let mut state = self.shared.docs();
        if !state.downloads_loaded {
            state.downloads = loaded;
            state.downloads_loaded = true;
        }
    }

    fn persist_downloads(&self, downloads: &[StoredSavedFile]) -> Result<(), CoreError> {
        let path = self.at(DOWNLOADS_FILE);
        if let Some(parent) = path.parent() {
            self.shared.fs.create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec(downloads).map_err(|error| CoreError::Other {
            reason: error.to_string(),
        })?;
        self.shared.fs.write_atomic(&path, &bytes)?;
        Ok(())
    }

    /// Serializes a downloads mutation under `docs_write` and persists `downloads.json` BEFORE
    /// updating in-memory state.
    fn mutate_downloads(
        &self,
        load_first: bool,
        change: impl FnOnce(&mut Vec<StoredSavedFile>),
    ) -> Result<(), CoreError> {
        let _write = self.shared.docs_write();
        if load_first {
            self.ensure_downloads_loaded_with_write(&_write);
        }
        let mut next = if load_first {
            self.shared.docs().downloads.clone()
        } else {
            Vec::new()
        };
        change(&mut next);
        self.persist_downloads(&next)?;
        let mut state = self.shared.docs();
        state.downloads = next;
        state.downloads_loaded = true;
        Ok(())
    }

    /// Loads the Docs index if needed and pushes it into [`crate::shell::ShellHub`].
    pub(crate) fn push_docs(&self) {
        let docs = self.current_docs();
        self.events.shell.set_docs(docs);
    }

    /// Every document in the Docs index, in saved order.
    pub fn docs(&self, flow: String) -> Vec<Doc> {
        traced_sync("docs", &flow, || Ok(self.current_docs())).unwrap_or_default()
    }

    /// The library's saved sort option.
    pub fn docs_sort(&self, flow: String) -> DocSort {
        traced_sync("docs_sort", &flow, || {
            self.ensure_index_loaded();
            Ok(self.shared.docs().index.sort())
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
            self.mutate_index(false, |index| {
                index.set_sort(sort);
                (true, ())
            })?;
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
            self.ensure_index_loaded();
            Ok(self.shared.docs().index.query(sort, &query, kind))
        })
        .unwrap_or_default()
    }

    /// Adds or replaces `doc` (matching by id or non-empty uri) and persists `index.json`.
    pub fn doc_add(&self, flow: String, doc: Doc) -> Vec<Doc> {
        traced_sync("doc_add", &flow, || {
            let (docs, ()) = self.mutate_index(true, |index| {
                index.add(doc);
                (true, ())
            })?;
            Ok(docs)
        })
        .unwrap_or_else(|_| self.current_docs())
    }

    /// Renames `id` to trimmed `name` (blank keeps the old name).
    pub fn doc_rename(&self, flow: String, id: String, name: String) -> Vec<Doc> {
        traced_sync("doc_rename", &flow, || {
            let (docs, ()) = self.mutate_index(true, |index| (index.rename(&id, &name), ()))?;
            Ok(docs)
        })
        .unwrap_or_else(|_| self.current_docs())
    }

    /// Marks `id` as the mess menu, the only one (the others stay plain files), or unmarks it.
    pub fn doc_set_mess_menu(&self, flow: String, id: String, on: bool) -> Vec<Doc> {
        traced_sync("doc_set_mess_menu", &flow, || {
            let (docs, ()) = self.mutate_index(true, |index| (index.set_mess_menu(&id, on), ()))?;
            Ok(docs)
        })
        .unwrap_or_else(|_| self.current_docs())
    }

    /// Records `now_ms` as when `id` was last opened.
    pub fn doc_opened(&self, flow: String, id: String, now_ms: i64) -> Vec<Doc> {
        traced_sync("doc_opened", &flow, || {
            let (docs, ()) =
                self.mutate_index(true, |index| (index.mark_opened(&id, now_ms), ()))?;
            Ok(docs)
        })
        .unwrap_or_else(|_| self.current_docs())
    }

    /// Saves viewer `page` and `zoom` for `id`.
    pub fn doc_save_view(&self, flow: String, id: String, page: i32, zoom: f64) -> Vec<Doc> {
        traced_sync("doc_save_view", &flow, || {
            let (docs, ()) =
                self.mutate_index(true, |index| (index.save_view(&id, page, zoom), ()))?;
            Ok(docs)
        })
        .unwrap_or_else(|_| self.current_docs())
    }

    /// Removes `id` from the index, persists `index.json`, and returns the removed [`Doc`].
    pub fn doc_remove(&self, flow: String, id: String) -> Option<Doc> {
        traced_sync("doc_remove", &flow, || {
            let (_, removed) = self.mutate_index(true, |index| {
                let removed = index.remove(&id);
                (removed.is_some(), removed)
            })?;
            Ok(removed)
        })
        .ok()
        .flatten()
    }

    /// The mess menu in use ([`active_mess_menu`]).
    pub fn docs_active_mess_menu(&self, flow: String) -> Option<Doc> {
        traced_sync("docs_active_mess_menu", &flow, || {
            self.ensure_index_loaded();
            Ok(self.shared.docs().index.active_mess_menu())
        })
        .ok()
        .flatten()
    }

    /// Remaps document URIs after a download-folder move (`old_uri -> new_uri`).
    pub fn docs_remap(&self, flow: String, moves: HashMap<String, String>) -> Vec<Doc> {
        traced_sync("docs_remap", &flow, || {
            let (docs, ()) = self.mutate_index(true, |index| {
                // Saved whether or not a URI moved, as before.
                index.remap(&moves);
                (true, ())
            })?;
            Ok(docs)
        })
        .unwrap_or_else(|_| self.current_docs())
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
            let (_, reconciled) = self.mutate_index(true, |index| {
                let reconciled = index.reconcile(&files, now_ms);
                (reconciled.changed, reconciled)
            })?;
            Ok(reconciled)
        })
        .unwrap_or_else(|_| DocReconcile {
            changed: false,
            docs: self.current_docs(),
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

    /// Downloads to resume at launch.
    pub fn docs_downloads_pending(&self, flow: String) -> Vec<PendingDownload> {
        traced_sync("docs_pending", &flow, || {
            let _write = self.shared.docs_write();
            Ok(self.read(PENDING_FILE).unwrap_or_default())
        })
        .unwrap_or_default()
    }

    /// Records a file this app saved into the download folder.
    pub fn downloads_saved(&self, flow: String, name: String, uri: String, mime: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("downloads_saved", &flow, || {
            if let Err(error) = self.mutate_downloads(true, |downloads| {
                downloads.push(StoredSavedFile { uri, name, mime });
            }) {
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
            if let Err(error) = self.mutate_downloads(true, |downloads| {
                for file in downloads {
                    if file.uri == old_uri {
                        file.uri = new_uri.clone();
                    }
                }
            }) {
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
            if let Err(error) = self.mutate_downloads(true, |downloads| {
                downloads.retain(|f| f.uri != uri);
            }) {
                warn!(file = DOWNLOADS_FILE, %error, "saved files not saved");
            }
            Ok(())
        });
    }

    /// All tracked saved files, in saved order, for folder moves.
    pub fn downloads_saved_list(&self, flow: String) -> Vec<StoredSavedFile> {
        traced_sync("downloads_saved_list", &flow, || {
            self.ensure_downloads_loaded();
            Ok(self.shared.docs().downloads.clone())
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
            let _write = self.shared.docs_write();
            let before: Vec<PendingDownload> = self.read(PENDING_FILE).unwrap_or_default();
            let mut pending = before.clone();
            change(&mut pending);
            if pending != before {
                self.shared.fs.create_dir_all(&self.at("docs"))?;
                if let Err(error) = self.try_write_plain(PENDING_FILE, &pending) {
                    warn!(file = PENDING_FILE, %error, "pending downloads not saved");
                    return Ok(before);
                }
            }
            Ok(pending)
        })
        .unwrap_or_default()
    }
}

fn download_path(raw: &str) -> Result<String, CoreError> {
    let invalid = || crate::script::error("Invalid VTOP download path");
    if raw.len() > 4096
        || raw.contains(['#', '\\'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(invalid());
    }
    let relative = if let Some(path) = raw.strip_prefix(DEFAULT_BASE_URL) {
        path.strip_prefix('/').ok_or_else(invalid)?
    } else {
        raw.strip_prefix('/').unwrap_or(raw)
    };
    let relative = relative.strip_prefix("vtop/").unwrap_or(relative);
    let path = relative.split('?').next().unwrap_or_default();
    if path.contains(':')
        || path
            .split('/')
            .any(|part| part.is_empty() || matches!(part, "." | ".."))
        || ["%2e", "%2f", "%5c"]
            .iter()
            .any(|s| path.to_ascii_lowercase().contains(s))
    {
        return Err(invalid());
    }
    Ok(format!("/vtop/{relative}"))
}

// VtopClient supplies the current session each time, including on a re-login.
const SCRIPT_FILE: PageSpec<Vec<u8>> = PageSpec {
    name: "script_file",
    args: &["path"],
    file: "",
    is_empty: Vec::is_empty,
    build: |query| {
        let path = query
            .args
            .first()
            .ok_or(VtopError::InvalidResponse)?
            .1
            .to_owned();
        Ok(Box::new(move |signed, now| {
            let mut url = signed.url(&path);
            url.push(if path.contains('?') { '&' } else { '?' });
            url.push_str(&form_encode(&[
                ("authorizedID", &signed.registration_number),
                ("_csrf", &signed.csrf),
                ("x", &http_date(now)),
            ]));
            Box::new(OnePost::reading(Request::get(url), |response| {
                if matches!(response.status, 401 | 403) {
                    return Err(VtopError::SessionExpired);
                }
                vtop_client::course_pages::file_head(response)?;
                if response.body.is_empty() {
                    return Err(VtopError::InvalidResponse);
                }
                Ok(response.body.clone())
            }))
        }))
    },
};

impl Core {
    /// Store the file in private Docs storage. Only the generated id enters the filesystem path.
    pub async fn download_script_file(
        &self,
        flow: String,
        url: String,
        filename: String,
    ) -> Result<String, CoreError> {
        crate::traced("download_script_file", &flow, async {
            use vmate_domain::foundations::docs::{kind_of, stem_of};
            let path = download_path(&url)?;
            let name = filename.trim();
            if name.is_empty()
                || name.len() > 200
                || name.contains(['/', '\\'])
                || name.chars().any(char::is_control)
                || matches!(name, "." | "..")
            {
                return Err(crate::script::error("Invalid download filename"));
            }
            let query = Query {
                semester: None,
                args: &[("path", &path)],
            };
            self.ensure_proxy(&flow).await;
            let bytes = signed_in!(self, |client| crate::remote::route::vtop_only(
                client.fetch(&SCRIPT_FILE, &query)
            ))?;
            let added_at = self.shared.runtime.now_ms();
            let id = format!("vtop-{added_at}-{}", crate::obs::mint_flow_id("doc"));
            let ext = name.rsplit_once('.').map(|(_, ext)| ext).filter(|s| {
                !s.is_empty() && s.len() <= 12 && s.bytes().all(|c| c.is_ascii_alphanumeric())
            });
            let file = ext.map_or_else(|| id.clone(), |ext| format!("{id}.{ext}"));
            let dest = format!("docs/{file}");
            self.make_folder_of(&dest);
            self.write_bytes(&dest, &bytes)?;
            let doc = Doc {
                id: id.clone(),
                name: stem_of(name),
                file,
                uri: None,
                kind: kind_of(name),
                size: bytes.len() as i64,
                source: "VTOP".into(),
                added_at,
                last_opened_at: None,
                as_mess_menu: false,
                page: 0,
                zoom: 1.0,
            };
            if let Err(err) = self.mutate_index(true, |index| {
                index.add(doc);
                (true, ())
            }) {
                self.remove_file(&dest);
                return Err(err);
            }
            Ok(id)
        })
        .await
    }
}

#[cfg(test)]
mod tests;
