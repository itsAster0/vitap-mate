//! Pure Docs library domain types, codecs (`docs/index.json`, `docs/downloads.json`) and
//! reducers (sort, filter, add, rename, remove, remap, mess-menu selection, folder reconciliation).
//! Zero filesystem or SAF I/O.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A VTOP download DownloadManager is still fetching, to save as `name` from `source` once done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PendingDownload {
    pub id: i64,
    pub source: String,
    pub name: String,
}

/// What Docs can show a file as, from its extension; anything else is a plain [`DocKind::File`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum DocKind {
    Pdf,
    Image,
    Spreadsheet,
    Text,
    File,
}

impl DocKind {
    pub fn as_stored(self) -> &'static str {
        match self {
            Self::Pdf => "Pdf",
            Self::Image => "Image",
            Self::Spreadsheet => "Spreadsheet",
            Self::Text => "Text",
            Self::File => "File",
        }
    }

    pub fn from_stored(name: &str) -> Option<Self> {
        match name {
            "Pdf" => Some(Self::Pdf),
            "Image" => Some(Self::Image),
            "Spreadsheet" => Some(Self::Spreadsheet),
            "Text" => Some(Self::Text),
            "File" => Some(Self::File),
            _ => None,
        }
    }
}

/// Extension-based kind for `file_name` (case-insensitive).
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn doc_kind_of(file_name: String) -> DocKind {
    kind_of(&file_name)
}

/// [`doc_kind_of`] on a borrowed name.
pub fn kind_of(file_name: &str) -> DocKind {
    let Some((_, ext)) = file_name.rsplit_once('.') else {
        return DocKind::File;
    };
    match ext.to_ascii_lowercase().as_str() {
        "pdf" => DocKind::Pdf,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => DocKind::Image,
        "xlsx" | "xlsm" | "xls" | "ods" => DocKind::Spreadsheet,
        "xml" | "html" | "htm" | "txt" | "json" | "md" | "csv" => DocKind::Text,
        _ => DocKind::File,
    }
}

/// File name without its trailing extension (keeps hidden names like `.env` intact).
pub fn stem_of(file_name: &str) -> String {
    match file_name.rsplit_once('.') {
        Some((before, _)) if !before.is_empty() => before.to_owned(),
        _ => file_name.to_owned(),
    }
}

/// Docs library sort options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum DocSort {
    #[default]
    RecentlyOpened,
    RecentlyAdded,
    NameAscending,
    NameDescending,
    Largest,
    Type,
}

impl DocSort {
    pub fn as_stored(self) -> &'static str {
        match self {
            Self::RecentlyOpened => "RecentlyOpened",
            Self::RecentlyAdded => "RecentlyAdded",
            Self::NameAscending => "NameAscending",
            Self::NameDescending => "NameDescending",
            Self::Largest => "Largest",
            Self::Type => "Type",
        }
    }

    pub fn from_stored(name: &str) -> Self {
        match name {
            "RecentlyOpened" => Self::RecentlyOpened,
            "RecentlyAdded" => Self::RecentlyAdded,
            "NameAscending" => Self::NameAscending,
            "NameDescending" => Self::NameDescending,
            "Largest" => Self::Largest,
            "Type" => Self::Type,
            _ => Self::RecentlyOpened,
        }
    }
}

#[cfg_attr(feature = "ffi", boltffi::data(impl))]
impl DocSort {
    /// The sort menu's text.
    pub fn label(&self) -> String {
        match self {
            Self::RecentlyOpened => "Recently opened",
            Self::RecentlyAdded => "Recently added",
            Self::NameAscending => "Name A–Z",
            Self::NameDescending => "Name Z–A",
            Self::Largest => "Largest first",
            Self::Type => "Type",
        }
        .to_owned()
    }
}

/// One saved document in the student's download folder.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Doc {
    pub id: String,
    pub name: String,
    pub file: String,
    /// `None` only for a document still in app storage from before migration.
    pub uri: Option<String>,
    pub kind: DocKind,
    pub size: i64,
    pub source: String,
    pub added_at: i64,
    pub last_opened_at: Option<i64>,
    /// A spreadsheet read as the mess menu instead of a table; the file is unchanged.
    pub as_mess_menu: bool,
    /// Where the viewer was left.
    pub page: i32,
    pub zoom: f64,
}

/// On-disk Docs index (`files/docs/index.json`): the library's sort and every document, newest last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct StoredDocIndex {
    /// The `DocSort` name; empty or unknown falls back to the default.
    #[serde(default)]
    pub sort: String,
    /// Read one by one: a malformed document entry is dropped rather than the whole index.
    #[serde(default, deserialize_with = "readable_docs")]
    pub docs: Vec<StoredDoc>,
}

/// On-disk representation of one saved document, preserving legacy JSON field compatibility.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
#[serde(rename_all = "camelCase")]
pub struct StoredDoc {
    pub id: String,
    pub name: String,
    /// File name in the download folder (kind and type derive from it when omitted).
    pub file: String,
    /// `None` only for a document still in app storage from before migration. Older apps wrote
    /// `""` and read a missing field as `""`, so `None` is omitted on write and `""` decodes as `None`.
    #[serde(
        default,
        deserialize_with = "blank_is_none",
        skip_serializing_if = "Option::is_none"
    )]
    pub uri: Option<String>,
    /// The `DocKind` name; empty or unknown derives from [`StoredDoc::file`].
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub added_at: i64,
    #[serde(default)]
    pub last_opened_at: Option<i64>,
    #[serde(default)]
    pub as_mess_menu: bool,
    #[serde(default)]
    pub page: i32,
    #[serde(default = "default_zoom", deserialize_with = "deserialize_zoom")]
    pub zoom: f64,
}

fn default_source() -> String {
    "import".to_owned()
}

fn default_zoom() -> f64 {
    1.0
}

fn sanitize_zoom(zoom: f64) -> f64 {
    if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        default_zoom()
    }
}

fn deserialize_zoom<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.map_or_else(default_zoom, sanitize_zoom))
}

fn blank_is_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.filter(|uri| !uri.is_empty()))
}

fn readable_docs<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<StoredDoc>, D::Error> {
    let docs = Vec::<Value>::deserialize(d)?;
    Ok(docs
        .into_iter()
        .filter_map(|doc| serde_json::from_value(doc).ok())
        .collect())
}

/// A file the app saved in the download folder, so a folder change moves it (and only it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct StoredSavedFile {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mime: String,
}

impl From<StoredDoc> for Doc {
    fn from(stored: StoredDoc) -> Self {
        let kind = DocKind::from_stored(&stored.kind).unwrap_or_else(|| kind_of(&stored.file));
        Self {
            id: stored.id,
            name: stored.name,
            file: stored.file,
            uri: stored.uri,
            kind,
            size: stored.size,
            source: stored.source,
            added_at: stored.added_at,
            last_opened_at: stored.last_opened_at,
            as_mess_menu: stored.as_mess_menu,
            page: stored.page,
            zoom: sanitize_zoom(stored.zoom),
        }
    }
}

impl From<&Doc> for StoredDoc {
    fn from(doc: &Doc) -> Self {
        Self {
            id: doc.id.clone(),
            name: doc.name.clone(),
            file: doc.file.clone(),
            uri: doc.uri.clone(),
            kind: doc.kind.as_stored().to_owned(),
            size: doc.size,
            source: doc.source.clone(),
            added_at: doc.added_at,
            last_opened_at: doc.last_opened_at,
            as_mess_menu: doc.as_mess_menu,
            page: doc.page,
            zoom: sanitize_zoom(doc.zoom),
        }
    }
}

/// One file observed in the download folder by a SAF listing, for [`reconcile_docs`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FolderFile {
    pub uri: String,
    pub name: String,
    pub size: i64,
}

/// Result of catching up the Docs index with external folder changes.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct DocReconcile {
    pub changed: bool,
    pub docs: Vec<Doc>,
    pub removed: u32,
    pub renamed: u32,
    pub added: u32,
}

/// Decodes a [`StoredDocIndex`] from JSON; returns `None` when unreadable.
pub fn decode_doc_index(raw: &str) -> Option<StoredDocIndex> {
    serde_json::from_str(raw).ok()
}

/// Encodes a [`StoredDocIndex`] to JSON.
pub fn encode_doc_index(index: &StoredDocIndex) -> String {
    serde_json::to_string(index).unwrap_or_default()
}

/// Decodes saved download-folder files; returns empty on malformed input.
pub fn decode_saved_files(raw: &str) -> Vec<StoredSavedFile> {
    serde_json::from_str(raw).unwrap_or_default()
}

/// Encodes saved download-folder files to JSON.
pub fn encode_saved_files(files: &[StoredSavedFile]) -> String {
    serde_json::to_string(files).unwrap_or_default()
}

/// Filters `docs` by case-insensitive substring `query` and optional `kind`, sorted by `sort`
/// with ties broken by lowercase name then id.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn query_docs(docs: Vec<Doc>, sort: DocSort, query: String, kind: Option<DocKind>) -> Vec<Doc> {
    query_slice(&docs, sort, &query, kind)
}

/// [`query_docs`] over borrowed docs.
pub fn query_slice(docs: &[Doc], sort: DocSort, query: &str, kind: Option<DocKind>) -> Vec<Doc> {
    let needle = query.trim().to_lowercase();
    let mut filtered: Vec<Doc> = docs
        .iter()
        .filter(|d| {
            d.name.to_lowercase().contains(&needle) && kind.is_none_or(|wanted| d.kind == wanted)
        })
        .cloned()
        .collect();
    filtered.sort_by(|a, b| compare_docs(a, b, sort));
    filtered
}

fn compare_docs(a: &Doc, b: &Doc, sort: DocSort) -> Ordering {
    let primary = match sort {
        // Never-opened documents go last.
        DocSort::RecentlyOpened => match (a.last_opened_at, b.last_opened_at) {
            (Some(ta), Some(tb)) => tb.cmp(&ta),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        },
        DocSort::RecentlyAdded => b.added_at.cmp(&a.added_at),
        DocSort::NameAscending => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        DocSort::NameDescending => b.name.to_lowercase().cmp(&a.name.to_lowercase()),
        DocSort::Largest => b.size.cmp(&a.size),
        DocSort::Type => a.kind.cmp(&b.kind),
    };
    primary
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        .then_with(|| a.id.cmp(&b.id))
}

/// The mess menu in use: the one document marked as the menu (the newest, for an index saved
/// while several could be).
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn active_mess_menu(docs: Vec<Doc>) -> Option<Doc> {
    newest_mess_menu(&docs)
}

/// [`active_mess_menu`] over borrowed docs.
pub fn newest_mess_menu(docs: &[Doc]) -> Option<Doc> {
    let mut best: Option<&Doc> = None;
    for doc in docs.iter().filter(|d| d.as_mess_menu) {
        if best.is_none_or(|b| doc.added_at > b.added_at) {
            best = Some(doc);
        }
    }
    best.cloned()
}

/// Ensures at most one document is marked as the mess menu (the newest by `added_at`).
pub fn normalize_mess_menus(docs: &mut [Doc]) {
    if let Some(keep) = newest_mess_menu(docs).map(|d| d.id) {
        for doc in docs {
            doc.as_mess_menu = doc.id == keep;
        }
    }
}

/// Pure in-memory Docs index state (sort order, documents, monotonic reconcile counter).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocIndex {
    sort: DocSort,
    docs: Vec<Doc>,
    reconcile_counter: u64,
}

impl DocIndex {
    /// Builds a normalized [`DocIndex`] from a decoded [`StoredDocIndex`].
    pub fn from_stored(stored: StoredDocIndex) -> Self {
        let mut docs: Vec<Doc> = stored.docs.into_iter().map(Doc::from).collect();
        normalize_mess_menus(&mut docs);
        Self {
            sort: DocSort::from_stored(&stored.sort),
            docs,
            reconcile_counter: 0,
        }
    }

    /// Replaces sort order and documents from `stored` while keeping the reconcile counter.
    pub fn load_stored(&mut self, stored: StoredDocIndex) {
        let mut docs: Vec<Doc> = stored.docs.into_iter().map(Doc::from).collect();
        normalize_mess_menus(&mut docs);
        self.sort = DocSort::from_stored(&stored.sort);
        self.docs = docs;
    }

    /// Serializes this index into its on-disk [`StoredDocIndex`] shape.
    pub fn to_stored(&self) -> StoredDocIndex {
        StoredDocIndex {
            sort: self.sort.as_stored().to_owned(),
            docs: self.docs.iter().map(StoredDoc::from).collect(),
        }
    }

    pub fn sort(&self) -> DocSort {
        self.sort
    }

    pub fn docs(&self) -> &[Doc] {
        &self.docs
    }

    pub fn replace_all(&mut self, mut docs: Vec<Doc>) {
        for doc in &mut docs {
            doc.zoom = sanitize_zoom(doc.zoom);
        }
        normalize_mess_menus(&mut docs);
        self.docs = docs;
    }

    pub fn set_sort(&mut self, sort: DocSort) {
        self.sort = sort;
    }

    pub fn query(&self, sort: DocSort, query: &str, kind: Option<DocKind>) -> Vec<Doc> {
        query_slice(&self.docs, sort, query, kind)
    }

    pub fn active_mess_menu(&self) -> Option<Doc> {
        newest_mess_menu(&self.docs)
    }

    pub fn add(&mut self, doc: Doc) {
        add_doc(&mut self.docs, doc);
    }

    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        rename_doc(&mut self.docs, id, name)
    }

    pub fn remove(&mut self, id: &str) -> Option<Doc> {
        remove_doc(&mut self.docs, id)
    }

    pub fn set_mess_menu(&mut self, id: &str, on: bool) -> bool {
        set_mess_menu(&mut self.docs, id, on)
    }

    pub fn mark_opened(&mut self, id: &str, now_ms: i64) -> bool {
        mark_opened(&mut self.docs, id, now_ms)
    }

    pub fn save_view(&mut self, id: &str, page: i32, zoom: f64) -> bool {
        save_view(&mut self.docs, id, page, zoom)
    }

    pub fn remap(&mut self, moves: &HashMap<String, String>) -> bool {
        remap_docs(&mut self.docs, moves)
    }

    pub fn reconcile(&mut self, files: &[FolderFile], now_ms: i64) -> DocReconcile {
        reconcile_docs(&mut self.docs, &mut self.reconcile_counter, files, now_ms)
    }
}

/// Adds or replaces `doc` (matching by `id` or non-empty `uri`).
pub fn add_doc(docs: &mut Vec<Doc>, mut doc: Doc) {
    doc.zoom = sanitize_zoom(doc.zoom);
    docs.retain(|existing| existing.id != doc.id && (doc.uri.is_none() || existing.uri != doc.uri));
    docs.push(doc);
}

/// Renames `id` to trimmed `name` (blank keeps the old name); returns whether the index changed.
pub fn rename_doc(docs: &mut [Doc], id: &str, name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some(doc) = docs.iter_mut().find(|d| d.id == id) else {
        return false;
    };
    doc.name = trimmed.to_owned();
    true
}

/// Removes `id` from `docs`, returning the removed [`Doc`] if present.
pub fn remove_doc(docs: &mut Vec<Doc>, id: &str) -> Option<Doc> {
    let pos = docs.iter().position(|d| d.id == id)?;
    Some(docs.remove(pos))
}

/// Marks `id` as the sole mess menu (or unmarks it); returns whether `id` existed.
pub fn set_mess_menu(docs: &mut [Doc], id: &str, on: bool) -> bool {
    if !docs.iter().any(|d| d.id == id) {
        return false;
    }
    for doc in docs {
        if doc.id == id {
            doc.as_mess_menu = on;
        } else if on {
            doc.as_mess_menu = false;
        }
    }
    true
}

/// Records `now_ms` as when `id` was last opened; returns whether `id` existed.
pub fn mark_opened(docs: &mut [Doc], id: &str, now_ms: i64) -> bool {
    let Some(doc) = docs.iter_mut().find(|d| d.id == id) else {
        return false;
    };
    doc.last_opened_at = Some(now_ms);
    true
}

/// Saves viewer `page` and `zoom` for `id`; rejects non-finite or non-positive `zoom`
/// so `docs/index.json` never serializes `null`. Returns whether the document was updated.
pub fn save_view(docs: &mut [Doc], id: &str, page: i32, zoom: f64) -> bool {
    if !zoom.is_finite() || zoom <= 0.0 {
        return false;
    }
    let Some(doc) = docs.iter_mut().find(|d| d.id == id) else {
        return false;
    };
    doc.page = page;
    doc.zoom = zoom;
    true
}

/// Remaps document URIs after a download-folder move (`old_uri -> new_uri`).
pub fn remap_docs(docs: &mut [Doc], moves: &HashMap<String, String>) -> bool {
    let mut changed = false;
    for doc in docs {
        if let Some(uri) = doc.uri.as_deref()
            && let Some(new_uri) = moves.get(uri)
        {
            doc.uri = Some(new_uri.clone());
            changed = true;
        }
    }
    changed
}

/// Catches up `docs` with external edits in the download folder: removes deleted files, matches
/// renames by size and kind, and adds newly appearing files with source `"folder"`.
pub fn reconcile_docs(
    docs: &mut Vec<Doc>,
    reconcile_counter: &mut u64,
    files: &[FolderFile],
    now_ms: i64,
) -> DocReconcile {
    let by_uri: HashMap<&str, &FolderFile> = files.iter().map(|f| (f.uri.as_str(), f)).collect();
    let known: HashSet<&str> = docs.iter().filter_map(|d| d.uri.as_deref()).collect();
    let mut added: Vec<&FolderFile> = files
        .iter()
        .filter(|f| !known.contains(f.uri.as_str()))
        .collect();
    let mut renamed = 0u32;
    let mut removed = 0u32;
    let mut kept: Vec<Doc> = Vec::with_capacity(docs.len());

    for d in docs.iter() {
        let Some(uri) = d.uri.as_deref() else {
            kept.push(d.clone());
            continue;
        };
        if let Some(file) = by_uri.get(uri) {
            if file.name == d.file {
                kept.push(d.clone());
            } else {
                let mut updated = d.clone();
                updated.file = file.name.clone();
                updated.name = stem_of(&file.name);
                updated.kind = kind_of(&file.name);
                kept.push(updated);
            }
        } else if let Some(pos) = added
            .iter()
            .position(|f| f.size == d.size && kind_of(&f.name) == d.kind)
        {
            let moved = added.remove(pos);
            renamed = renamed.saturating_add(1);
            let mut updated = d.clone();
            updated.uri = Some(moved.uri.clone());
            updated.file = moved.name.clone();
            updated.name = stem_of(&moved.name);
            kept.push(updated);
        } else {
            removed = removed.saturating_add(1);
        }
    }

    let mut joined: Vec<Doc> = Vec::with_capacity(added.len());
    for (i, f) in added.into_iter().enumerate() {
        let counter = *reconcile_counter;
        *reconcile_counter = reconcile_counter.saturating_add(1);
        joined.push(Doc {
            id: format!("doc-{now_ms}-{counter}-{i}"),
            name: stem_of(&f.name),
            file: f.name.clone(),
            uri: Some(f.uri.clone()),
            kind: kind_of(&f.name),
            size: f.size,
            source: "folder".to_owned(),
            added_at: now_ms,
            last_opened_at: None,
            as_mess_menu: false,
            page: 0,
            zoom: 1.0,
        });
    }

    let added_count = u32::try_from(joined.len()).unwrap_or(u32::MAX);
    if removed == 0 && renamed == 0 && joined.is_empty() && kept == *docs {
        return DocReconcile {
            changed: false,
            docs: docs.clone(),
            removed: 0,
            renamed: 0,
            added: 0,
        };
    }
    kept.extend(joined);
    *docs = kept;
    DocReconcile {
        changed: true,
        docs: docs.clone(),
        removed,
        renamed,
        added: added_count,
    }
}

/// Merges legacy `"docs_downloads"` SharedPreferences (`id -> "<source>/<name>"`) into `pending`.
pub fn merge_legacy_pending(pending: &mut Vec<PendingDownload>, legacy: &HashMap<String, String>) {
    for (id, saved) in legacy {
        if let (Ok(id), Some((source, name))) = (id.parse(), saved.split_once('/'))
            && !pending.iter().any(|p| p.id == id)
        {
            pending.push(PendingDownload {
                id,
                source: source.to_owned(),
                name: name.to_owned(),
            });
        }
    }
}

/// Maps saved download-folder files by file name → URI (the newest wins when a name repeats).
pub fn saved_files_by_name(files: &[StoredSavedFile]) -> HashMap<String, String> {
    let mut map = HashMap::with_capacity(files.len());
    for file in files {
        map.insert(file.name.clone(), file.uri.clone());
    }
    map
}

#[cfg(test)]
mod tests;
