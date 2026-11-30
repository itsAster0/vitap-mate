//! Files the Kotlin side keeps for its own screens: the Docs index (`files/docs/index.json`) and
//! the download folder's list of what the app saved (`downloads` preferences, key `saved`).
//! Kotlin reads and writes them only through these codecs, so each has one stored shape, still
//! read from what older apps wrote, with roundtrip tests here. No I/O.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::warn;

/// The Docs index: the library's sort and every document, newest last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct StoredDocIndex {
    /// The Kotlin `DocSort` name; empty when unknown, and the app uses its default.
    #[serde(default)]
    pub sort: String,
    /// Read one by one: a document that doesn't read is dropped, not the index.
    #[serde(default, deserialize_with = "readable_docs")]
    pub docs: Vec<StoredDoc>,
}

/// One saved document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct StoredDoc {
    pub id: String,
    pub name: String,
    /// Its file name in the download folder (the kind and type come from it).
    pub file: String,
    /// None only for a document still in app storage from before. Older apps wrote that as "",
    /// and read a missing one as "", so none is left out.
    #[serde(
        default,
        deserialize_with = "blank_is_none",
        skip_serializing_if = "Option::is_none"
    )]
    pub uri: Option<String>,
    /// The Kotlin `DocKind` name; empty or unknown, the app takes it from [`StoredDoc::file`].
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default = "imported")]
    pub source: String,
    #[serde(default)]
    pub added_at: i64,
    #[serde(default)]
    pub last_opened_at: Option<i64>,
    #[serde(default)]
    pub as_mess_menu: bool,
    #[serde(default)]
    pub page: i32,
    #[serde(default = "whole")]
    pub zoom: f64,
}

fn imported() -> String {
    "import".into()
}

fn whole() -> f64 {
    1.0
}

fn blank_is_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.filter(|uri| !uri.is_empty()))
}

fn readable_docs<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<StoredDoc>, D::Error> {
    let docs = Vec::<Value>::deserialize(d)?;
    Ok(docs
        .into_iter()
        .filter_map(|doc| {
            serde_json::from_value(doc)
                .inspect_err(|error| warn!(%error, "docs index: a document dropped"))
                .ok()
        })
        .collect())
}

/// A file the app saved in the download folder, so a folder change moves it (and only it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct StoredSavedFile {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mime: String,
}

/// The Docs index in `raw`; None when it doesn't read at all.
#[uniffi::export]
pub fn decode_doc_index(raw: String) -> Option<StoredDocIndex> {
    serde_json::from_str(&raw)
        .inspect_err(|error| warn!(%error, "docs index unreadable"))
        .ok()
}

#[uniffi::export]
pub fn encode_doc_index(index: StoredDocIndex) -> String {
    serde_json::to_string(&index).unwrap_or_default()
}

/// The saved files in `raw`; empty when it doesn't read (older apps did the same).
#[uniffi::export]
pub fn decode_saved_files(raw: String) -> Vec<StoredSavedFile> {
    serde_json::from_str(&raw)
        .inspect_err(|error| warn!(%error, "saved files unreadable"))
        .unwrap_or_default()
}

#[uniffi::export]
pub fn encode_saved_files(files: Vec<StoredSavedFile>) -> String {
    serde_json::to_string(&files).unwrap_or_default()
}

#[cfg(test)]
mod tests;
