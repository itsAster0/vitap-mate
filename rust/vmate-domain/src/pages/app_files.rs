//! Files the Kotlin side keeps for its own screens: the Docs index (`files/docs/index.json`) and
//! the download folder's list of what the app saved (`downloads` preferences, key `saved`).
//! Re-exports the single stored shapes from [`crate::foundations::docs`] with owned codec
//! entrypoints for the FFI layer. No I/O.

use crate::foundations::docs;
pub use crate::foundations::docs::{StoredDoc, StoredDocIndex, StoredSavedFile};

/// The Docs index in `raw`; None when it doesn't read at all.
#[cfg_attr(feature = "uniffi", uniffi::export)]
pub fn decode_doc_index(raw: String) -> Option<StoredDocIndex> {
    docs::decode_doc_index(&raw)
}

#[cfg_attr(feature = "uniffi", uniffi::export)]
pub fn encode_doc_index(index: StoredDocIndex) -> String {
    docs::encode_doc_index(&index)
}

/// The saved files in `raw`; empty when it doesn't read (older apps did the same).
#[cfg_attr(feature = "uniffi", uniffi::export)]
pub fn decode_saved_files(raw: String) -> Vec<StoredSavedFile> {
    docs::decode_saved_files(&raw)
}

#[cfg_attr(feature = "uniffi", uniffi::export)]
pub fn encode_saved_files(files: Vec<StoredSavedFile>) -> String {
    docs::encode_saved_files(&files)
}

#[cfg(test)]
mod tests;
