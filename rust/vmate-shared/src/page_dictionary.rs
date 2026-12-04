//! The Brotli dictionary a parsed page is packed with between the engine
//! and the phone in "Fetch on the server" mode. A page is mostly field
//! names and VTOP's fixed words (`Embedded Theory`, `CAT-1`, slot names),
//! which a shared dictionary carries instead of every reply: about 30%
//! smaller than plain Brotli on the parser fixtures.
//!
//! `page_dictionary.json` holds those words and each page's shape (its
//! fields, with no values), generated from vtop-client's parser fixtures by
//! `vtop-engine`'s `page_dictionary` tests. The phone names the [`id`] it holds;
//! the engine packs only for the same one, and sends plain JSON otherwise,
//! so an app with an older dictionary still reads every page.

use std::collections::BTreeMap;
use std::io;
use std::sync::OnceLock;

use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The content type of a packed page: Brotli with [`for_page`] as the
/// dictionary, not `Content-Encoding`, so nothing on the way unpacks it.
pub const CONTENT_TYPE: &str = "application/vnd.vmate.page+br";

/// The dictionary file, as committed.
pub const SOURCE: &str = include_str!("page_dictionary.json");

#[derive(Deserialize, Default)]
pub struct Source {
    pub vocabulary: Vec<String>,
    /// Page name → its shape: the fixture with strings emptied, numbers
    /// zeroed and at most two items per list.
    pub shapes: BTreeMap<String, serde_json::Value>,
}

struct Parts {
    id: String,
    vocabulary: Vec<u8>,
    shapes: BTreeMap<String, Vec<u8>>,
}

fn parts() -> &'static Parts {
    static PARTS: OnceLock<Parts> = OnceLock::new();
    PARTS.get_or_init(|| {
        // The JSON is compiled in and checked by the tests; were it ever
        // broken, pages would pack without a dictionary instead.
        let source: Source = serde_json::from_str(SOURCE).unwrap_or_default();
        let compact = |value: &serde_json::Value| serde_json::to_vec(value).unwrap_or_default();
        let digest = Sha256::digest(SOURCE.as_bytes());
        Parts {
            id: hex::encode(digest.get(..6).unwrap_or_default()),
            vocabulary: serde_json::to_vec(&source.vocabulary).unwrap_or_default(),
            shapes: source
                .shapes
                .iter()
                .map(|(name, shape)| (name.clone(), compact(shape)))
                .collect(),
        }
    })
}

/// Which dictionary this build holds: the start of its SHA-256, in hex.
pub fn id() -> &'static str {
    &parts().id
}

/// The dictionary for page `name`: the vocabulary, the other pages' shapes,
/// then its own last, where Brotli reaches it most cheaply. A page without
/// a shape gets every shape.
pub fn for_page(name: &str) -> Vec<u8> {
    let parts = parts();
    let mut dictionary = parts.vocabulary.clone();
    for (page, shape) in &parts.shapes {
        if page != name {
            dictionary.extend_from_slice(shape);
        }
    }
    if let Some(own) = parts.shapes.get(name) {
        dictionary.extend_from_slice(own);
    }
    dictionary
}

/// Page `name` packed with its dictionary (Brotli at best quality); `None` if
/// it cannot be, and the caller sends plain JSON instead.
#[cfg(feature = "compress")]
pub fn pack(name: &str, page: &serde_json::Value) -> Option<Vec<u8>> {
    use brotli::enc::{BrotliEncoderParams, StandardAlloc, interface};
    use brotli::{InputReferenceMut, IoReaderWrapper, IoWriterWrapper};

    let json = serde_json::to_vec(page).ok()?;
    let params = BrotliEncoderParams {
        quality: 11,
        ..Default::default()
    };
    let mut packed = Vec::new();
    let mut no_log = |_: &mut interface::PredictionModeContextMap<InputReferenceMut>,
                      _: &mut [interface::StaticCommand],
                      _: interface::InputPair,
                      _: &mut StandardAlloc| ();
    brotli::BrotliCompressCustomIoCustomDict(
        &mut IoReaderWrapper(&mut json.as_slice()),
        &mut IoWriterWrapper(&mut packed),
        &mut [0; 4096],
        &mut [0; 4096],
        &params,
        StandardAlloc::default(),
        &mut no_log,
        &for_page(name),
        io::Error::new(io::ErrorKind::UnexpectedEof, "Unexpected EOF"),
    )
    .ok()?;
    Some(packed)
}

/// A packed page `name` back as its JSON bytes.
pub fn unpack(name: &str, packed: &[u8]) -> io::Result<Vec<u8>> {
    let mut json = Vec::new();
    brotli_decompressor::BrotliDecompressCustomDict(
        &mut io::Cursor::new(packed),
        &mut json,
        &mut [0; 4096],
        &mut [0; 4096],
        for_page(name),
    )?;
    Ok(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_shape_comes_last() {
        let source: Source = serde_json::from_str(SOURCE).unwrap();
        let Some((name, shape)) = source.shapes.iter().next() else {
            return;
        };
        let dictionary = for_page(name);
        assert!(dictionary.ends_with(&serde_json::to_vec(shape).unwrap()));
        assert!(dictionary.starts_with(&serde_json::to_vec(&source.vocabulary).unwrap()));
        // The same parts in another order.
        assert_eq!(for_page("no_such_page").len(), dictionary.len());
    }

    #[test]
    fn the_id_is_twelve_hex_digits() {
        assert_eq!(id().len(), 12);
        assert!(id().chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn garbage_does_not_unpack() {
        assert!(unpack("timetable", b"not brotli at all").is_err());
    }

    #[test]
    fn id_matches_sha256_prefix_of_source() {
        let digest = Sha256::digest(SOURCE.as_bytes());
        assert_eq!(id(), hex::encode(&digest[..6]));
    }

    #[cfg(feature = "compress")]
    #[test]
    fn pack_and_unpack_round_trip_with_dictionary() {
        let source: Source = serde_json::from_str(SOURCE).unwrap();
        for (name, shape) in &source.shapes {
            let packed = pack(name, shape).unwrap();
            let unpacked = unpack(name, &packed).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&unpacked).unwrap(),
                *shape,
                "{name}"
            );
        }
        // A page without a dedicated shape still round-trips.
        let ad_hoc = serde_json::json!({ "pdf": "JVBERi0xLjQK" });
        let packed = pack("outing_pass", &ad_hoc).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&unpack("outing_pass", &packed).unwrap())
                .unwrap(),
            ad_hoc
        );
    }

    #[cfg(feature = "compress")]
    #[test]
    fn another_pages_dictionary_does_not_unpack_it() {
        let source: Source = serde_json::from_str(SOURCE).unwrap();
        let marks = source.shapes.get("marks").unwrap();
        let packed = pack("marks", marks).unwrap();
        let wrong = unpack("timetable", &packed)
            .ok()
            .and_then(|json| serde_json::from_slice::<serde_json::Value>(&json).ok());
        assert_ne!(wrong.as_ref(), Some(marks));
    }
}
