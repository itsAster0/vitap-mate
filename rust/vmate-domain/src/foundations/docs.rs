//! Pure Docs library domain types, codecs (`docs/index.json`, `docs/downloads.json`) and
//! reducers (sort, filter, add, rename, remove, remap, mess-menu selection, folder reconciliation).
//! Zero filesystem or SAF I/O.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A VTOP download DownloadManager is still fetching, to save as `name` from `source` once done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PendingDownload {
    pub id: i64,
    pub source: String,
    pub name: String,
}

/// What Docs can show a file as, from its extension; anything else is a plain [`DocKind::File`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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
pub fn doc_kind_of(file_name: &str) -> DocKind {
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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

    /// Display text for the sort menu.
    pub fn label(self) -> &'static str {
        match self {
            Self::RecentlyOpened => "Recently opened",
            Self::RecentlyAdded => "Recently added",
            Self::NameAscending => "Name A–Z",
            Self::NameDescending => "Name Z–A",
            Self::Largest => "Largest first",
            Self::Type => "Type",
        }
    }
}

/// One saved document in the student's download folder.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub last_opened_at: Option<i64>,
    /// A spreadsheet read as the mess menu instead of a table; the file is unchanged.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub as_mess_menu: bool,
    /// Where the viewer was left.
    #[cfg_attr(feature = "uniffi", uniffi(default = 0))]
    pub page: i32,
    #[cfg_attr(feature = "uniffi", uniffi(default = 1.0))]
    pub zoom: f64,
}

/// On-disk Docs index (`files/docs/index.json`): the library's sort and every document, newest last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
    #[serde(default = "default_zoom")]
    pub zoom: f64,
}

fn default_source() -> String {
    "import".to_owned()
}

fn default_zoom() -> f64 {
    1.0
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
        let kind = DocKind::from_stored(&stored.kind).unwrap_or_else(|| doc_kind_of(&stored.file));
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
            zoom: stored.zoom,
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
            zoom: doc.zoom,
        }
    }
}

/// One file observed in the download folder by a SAF listing, for [`reconcile_docs`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FolderFile {
    pub uri: String,
    pub name: String,
    pub size: i64,
}

/// Result of catching up the Docs index with external folder changes.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
pub fn query_docs(docs: &[Doc], sort: DocSort, query: &str, kind: Option<DocKind>) -> Vec<Doc> {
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

/// The mess menu in use: the newest document marked `as_mess_menu`.
pub fn active_mess_menu(docs: &[Doc]) -> Option<Doc> {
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
    if let Some(keep) = active_mess_menu(docs).map(|d| d.id) {
        for doc in docs {
            doc.as_mess_menu = doc.id == keep;
        }
    }
}

/// Pure in-memory Docs index state (sort order, documents, monotonic reconcile counter).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocIndex {
    pub sort: DocSort,
    pub docs: Vec<Doc>,
    pub reconcile_counter: u64,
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

    /// Serializes this index into its on-disk [`StoredDocIndex`] shape.
    pub fn to_stored(&self) -> StoredDocIndex {
        StoredDocIndex {
            sort: self.sort.as_stored().to_owned(),
            docs: self.docs.iter().map(StoredDoc::from).collect(),
        }
    }

    pub fn set_sort(&mut self, sort: DocSort) {
        self.sort = sort;
    }

    pub fn query(&self, sort: DocSort, query: &str, kind: Option<DocKind>) -> Vec<Doc> {
        query_docs(&self.docs, sort, query, kind)
    }

    pub fn active_mess_menu(&self) -> Option<Doc> {
        active_mess_menu(&self.docs)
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
pub fn add_doc(docs: &mut Vec<Doc>, doc: Doc) {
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

/// Saves viewer `page` and `zoom` for `id`; returns whether `id` existed.
pub fn save_view(docs: &mut [Doc], id: &str, page: i32, zoom: f64) -> bool {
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
                updated.kind = doc_kind_of(&file.name);
                kept.push(updated);
            }
        } else if let Some(pos) = added
            .iter()
            .position(|f| f.size == d.size && doc_kind_of(&f.name) == d.kind)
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
            kind: doc_kind_of(&f.name),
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
mod tests {
    use super::*;

    fn doc(id: &str, name: &str, added: i64, opened: Option<i64>, kind: DocKind, size: i64) -> Doc {
        Doc {
            id: id.into(),
            name: name.into(),
            file: format!("{id}.pdf"),
            uri: Some(format!("content://test/{id}")),
            kind,
            size,
            source: "import".into(),
            added_at: added,
            last_opened_at: opened,
            as_mess_menu: false,
            page: 0,
            zoom: 1.0,
        }
    }

    fn sample_docs() -> Vec<Doc> {
        vec![
            doc("a", "Mess menu", 3, Some(10), DocKind::Pdf, 1),
            doc("b", "outing pass", 1, None, DocKind::Pdf, 1),
            doc("c", "Fee receipt", 2, Some(20), DocKind::Pdf, 1),
            doc("d", "Calendar", 4, None, DocKind::Pdf, 1),
        ]
    }

    fn ids(docs: Vec<Doc>) -> Vec<String> {
        docs.into_iter().map(|d| d.id).collect()
    }

    #[test]
    fn kind_and_stem_from_file_name() {
        assert_eq!(doc_kind_of("a.PDF"), DocKind::Pdf);
        assert_eq!(doc_kind_of("x.jpeg"), DocKind::Image);
        assert_eq!(doc_kind_of("menu.xlsx"), DocKind::Spreadsheet);
        assert_eq!(doc_kind_of("notes.md"), DocKind::Text);
        assert_eq!(doc_kind_of("archive.zip"), DocKind::File);
        assert_eq!(doc_kind_of("noext"), DocKind::File);

        assert_eq!(stem_of("Nov Menu.xlsx"), "Nov Menu");
        assert_eq!(stem_of("a.b.pdf"), "a.b");
        assert_eq!(stem_of(".hidden"), ".hidden");
        assert_eq!(stem_of("noext"), "noext");
    }

    #[test]
    fn query_sorts_filters_and_breaks_ties() {
        let sample = sample_docs();
        assert_eq!(
            ids(query_docs(&sample, DocSort::RecentlyOpened, "", None)),
            vec!["c", "a", "d", "b"]
        );
        assert_eq!(
            ids(query_docs(&sample, DocSort::RecentlyAdded, "", None)),
            vec!["d", "a", "c", "b"]
        );
        assert_eq!(
            ids(query_docs(&sample, DocSort::NameAscending, "", None)),
            vec!["d", "c", "a", "b"]
        );
        assert_eq!(
            ids(query_docs(&sample, DocSort::NameDescending, "", None)),
            vec!["b", "a", "c", "d"]
        );
        assert_eq!(
            ids(query_docs(
                &sample,
                DocSort::NameDescending,
                "  MENU ",
                None
            )),
            vec!["a"]
        );

        let mixed = vec![
            doc("p", "b pass", 1, None, DocKind::Pdf, 50),
            doc("i", "photo", 1, None, DocKind::Image, 900),
            doc("s", "menu", 1, None, DocKind::Spreadsheet, 50),
            doc("q", "a notes", 1, None, DocKind::Pdf, 10),
        ];
        assert_eq!(
            ids(query_docs(&mixed, DocSort::Largest, "", None)),
            vec!["i", "p", "s", "q"]
        );
        assert_eq!(
            ids(query_docs(&mixed, DocSort::Type, "", None)),
            vec!["q", "p", "i", "s"]
        );
        assert_eq!(
            ids(query_docs(
                &mixed,
                DocSort::NameAscending,
                "",
                Some(DocKind::Pdf)
            )),
            vec!["q", "p"]
        );

        let ties = vec![
            doc("2", "x", 1, None, DocKind::Pdf, 1),
            doc("1", "x", 1, None, DocKind::Pdf, 1),
            doc("3", "a", 1, None, DocKind::Pdf, 1),
        ];
        assert_eq!(
            ids(query_docs(&ties, DocSort::RecentlyAdded, "", None)),
            vec!["3", "1", "2"]
        );
    }

    #[test]
    fn stored_index_compat_and_blank_uri_is_none() {
        let legacy = r#"{"sort":"RecentlyAdded","docs":[{"id":"doc-1","name":"Mess menu","file":"doc-1/Mess menu.xlsx","uri":"","kind":"","size":2048,"addedAt":5,"lastOpenedAt":10,"asMessMenu":true,"zoom":1},{"name":"missing-id","file":"bad.pdf"}]}"#;
        let stored = decode_doc_index(legacy).unwrap();
        assert_eq!(stored.sort, "RecentlyAdded");
        assert_eq!(stored.docs.len(), 1);
        assert_eq!(stored.docs[0].uri, None);
        assert_eq!(stored.docs[0].source, "import");
        assert_eq!(stored.docs[0].zoom, 1.0);

        let encoded = encode_doc_index(&stored);
        assert!(!encoded.contains("\"uri\""));
        assert_eq!(decode_doc_index(&encoded), Some(stored.clone()));

        let index = DocIndex::from_stored(stored);
        assert_eq!(index.sort, DocSort::RecentlyAdded);
        assert_eq!(index.docs[0].kind, DocKind::Spreadsheet);
        assert_eq!(index.active_mess_menu().map(|d| d.id), Some("doc-1".into()));
    }

    #[test]
    fn from_stored_keeps_only_newest_mess_menu() {
        let mut m1 = doc("m1", "Oct", 10, None, DocKind::Spreadsheet, 100);
        m1.as_mess_menu = true;
        let mut m2 = doc("m2", "Nov", 20, None, DocKind::Spreadsheet, 100);
        m2.as_mess_menu = true;
        let stored = StoredDocIndex {
            sort: "Unknown".into(),
            docs: vec![StoredDoc::from(&m1), StoredDoc::from(&m2)],
        };
        let index = DocIndex::from_stored(stored);
        assert_eq!(index.sort, DocSort::RecentlyOpened);
        assert!(!index.docs[0].as_mess_menu);
        assert!(index.docs[1].as_mess_menu);
        assert_eq!(index.active_mess_menu().map(|d| d.id), Some("m2".into()));
    }

    #[test]
    fn add_rename_remove_view_and_mess_menu_reducers() {
        let mut index = DocIndex::default();
        let d1 = doc("d1", "Menu", 10, None, DocKind::Spreadsheet, 100);
        let d2 = doc("d2", "Pass", 20, None, DocKind::Pdf, 50);
        index.add(d1.clone());
        index.add(d2);

        // Replacing by same URI replaces the existing entry.
        let mut replacement = doc("d1-new", "Menu v2", 30, None, DocKind::Spreadsheet, 120);
        replacement.uri = d1.uri.clone();
        index.add(replacement);
        assert_eq!(index.docs.len(), 2);
        assert!(index.docs.iter().any(|d| d.id == "d1-new"));

        // Blank rename is a no-op; trimmed rename succeeds.
        assert!(!index.rename("d1-new", "   "));
        assert!(index.rename("d1-new", "  Mess Menu Nov  "));
        assert_eq!(
            index.docs.iter().find(|d| d.id == "d1-new").unwrap().name,
            "Mess Menu Nov"
        );
        assert!(!index.rename("missing", "X"));

        // Mess menu exclusivity.
        assert!(index.set_mess_menu("d1-new", true));
        assert!(index.set_mess_menu("d2", true));
        assert!(
            !index
                .docs
                .iter()
                .find(|d| d.id == "d1-new")
                .unwrap()
                .as_mess_menu
        );
        assert!(
            index
                .docs
                .iter()
                .find(|d| d.id == "d2")
                .unwrap()
                .as_mess_menu
        );
        assert!(!index.set_mess_menu("missing", true));

        // Opened + view state.
        assert!(index.mark_opened("d2", 777));
        assert!(index.save_view("d2", 4, 1.75));
        let updated = index.docs.iter().find(|d| d.id == "d2").unwrap();
        assert_eq!(updated.last_opened_at, Some(777));
        assert_eq!(updated.page, 4);
        assert_eq!(updated.zoom, 1.75);

        // Remove returns the removed doc.
        let removed = index.remove("d2");
        assert_eq!(removed.map(|d| d.id), Some("d2".into()));
        assert_eq!(index.remove("d2"), None);
        assert_eq!(index.docs.len(), 1);
    }

    #[test]
    fn reconcile_handles_noop_rename_in_place_move_delete_and_add() {
        let mut index = DocIndex::default();
        let mut keep_local = doc("local", "Legacy", 1, None, DocKind::Pdf, 10);
        keep_local.uri = None;
        let d1 = doc("d1", "Menu", 10, None, DocKind::Spreadsheet, 100);
        let d2 = doc("d2", "Gone", 11, None, DocKind::Pdf, 200);
        let d3 = doc("d3", "SameUri", 12, None, DocKind::Text, 30);
        index.add(keep_local);
        index.add(d1);
        index.add(d2);
        index.add(d3);

        let files = vec![
            // d1 renamed externally (different URI, same size + kind)
            FolderFile {
                uri: "content://test/d1-renamed".into(),
                name: "Nov Menu.xlsx".into(),
                size: 100,
            },
            // d3 kept same URI but renamed file name
            FolderFile {
                uri: "content://test/d3".into(),
                name: "readme.md".into(),
                size: 30,
            },
            // Brand-new file in folder
            FolderFile {
                uri: "content://test/new".into(),
                name: "Notes.pdf".into(),
                size: 55,
            },
        ];

        let res = index.reconcile(&files, 999);
        assert!(res.changed);
        assert_eq!(res.removed, 1);
        assert_eq!(res.renamed, 1);
        assert_eq!(res.added, 1);
        assert_eq!(res.docs.len(), 4);
        assert_eq!(res.docs[0].id, "local");
        assert_eq!(res.docs[1].name, "Nov Menu");
        assert_eq!(
            res.docs[1].uri.as_deref(),
            Some("content://test/d1-renamed")
        );
        assert_eq!(res.docs[2].name, "readme");
        assert_eq!(res.docs[2].kind, DocKind::Text);
        assert_eq!(res.docs[3].source, "folder");
        assert_eq!(res.docs[3].id, "doc-999-0-0");

        // Reconciling the exact same folder again is a no-op.
        let again = index.reconcile(&files, 1000);
        assert!(!again.changed);
        assert_eq!(again.removed, 0);
        assert_eq!(again.renamed, 0);
        assert_eq!(again.added, 0);
    }

    #[test]
    fn remap_legacy_pending_and_saved_files() {
        let mut docs = vec![doc("d1", "Menu", 10, None, DocKind::Pdf, 10)];
        let moves = HashMap::from([("content://test/d1".into(), "content://moved/d1".into())]);
        assert!(remap_docs(&mut docs, &moves));
        assert_eq!(docs[0].uri.as_deref(), Some("content://moved/d1"));
        assert!(!remap_docs(&mut docs, &moves));

        let mut pending = vec![PendingDownload {
            id: 1,
            source: "vtop".into(),
            name: "a.pdf".into(),
        }];
        let legacy = HashMap::from([
            ("1".into(), "vtop/dup.pdf".into()),
            ("2".into(), "outing/pass.pdf".into()),
            ("bad".into(), "vtop/x.pdf".into()),
        ]);
        merge_legacy_pending(&mut pending, &legacy);
        assert_eq!(pending.len(), 2);
        assert!(pending.contains(&PendingDownload {
            id: 2,
            source: "outing".into(),
            name: "pass.pdf".into(),
        }));

        let saved = vec![
            StoredSavedFile {
                uri: "content://1".into(),
                name: "pass.pdf".into(),
                mime: "application/pdf".into(),
            },
            StoredSavedFile {
                uri: "content://2".into(),
                name: "pass.pdf".into(),
                mime: "application/pdf".into(),
            },
        ];
        let raw = encode_saved_files(&saved);
        assert_eq!(decode_saved_files(&raw), saved);
        assert_eq!(
            saved_files_by_name(&saved)
                .get("pass.pdf")
                .map(String::as_str),
            Some("content://2")
        );
    }
}
