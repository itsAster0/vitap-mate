//! Replays the checked-in minimized fuzz corpus for all 4 `vtop-proof` fuzz targets
//! (`http_frame`, `pattern_match`, `reveal_json`, `tls12_verify`) under normal `cargo test`.

use std::fs;
use std::path::Path;
use std::time::Duration;

use vtop_proof::content::{Content, binding};
use vtop_proof::protocol::RevealMessage;
use vtop_proof::{UnixTime, http, pattern, tls12};

fn corpus_files(subdir: &str) -> Vec<(String, Vec<u8>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("corpus")
        .join(subdir);
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("missing corpus dir {}: {e}", dir.display()))
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let bytes = fs::read(&path).unwrap();
            (name, bytes)
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!entries.is_empty(), "empty corpus dir {}", dir.display());
    entries
}

#[test]
fn replay_http_frame_corpus() {
    for (name, data) in corpus_files("http_frame") {
        let res = http::frame(&data);
        if name.starts_with("valid_") {
            assert!(res.is_ok(), "{name} should frame cleanly: {res:?}");
        } else {
            assert!(res.is_err(), "{name} should be rejected: {res:?}");
        }
    }
}

#[test]
fn replay_pattern_match_corpus() {
    let stmt = Content::new(binding(
        "00112233445566778899aabbccddeeff",
        "0123456789abcdef0123456789abcdef",
    ))
    .statement()
    .unwrap();
    for (name, data) in corpus_files("pattern_match") {
        assert!(
            pattern::match_plain(&data, &stmt.request).is_err(),
            "{name} should not match request"
        );
        assert!(
            pattern::match_plain(&data, &stmt.page).is_err(),
            "{name} should not match page"
        );
    }
}

#[test]
fn replay_reveal_json_corpus() {
    for (name, data) in corpus_files("reveal_json") {
        let text = String::from_utf8_lossy(&data);
        let parsed = RevealMessage::from_json(&text).and_then(|msg| msg.scalar());
        if name.starts_with("valid") {
            assert!(parsed.is_ok(), "{name} should decode cleanly: {parsed:?}");
        } else {
            assert!(parsed.is_err(), "{name} should be rejected: {parsed:?}");
        }
    }
}

#[test]
fn replay_tls12_verify_corpus() {
    let stmt = Content::new(binding(
        "00112233445566778899aabbccddeeff",
        "0123456789abcdef0123456789abcdef",
    ))
    .statement()
    .unwrap();
    let now = UnixTime::since_unix_epoch(Duration::from_secs(1_760_000_000));
    let mut seeds: Vec<Vec<u8>> = corpus_files("tls12_verify")
        .into_iter()
        .map(|(_, bytes)| bytes)
        .collect();
    // Additional synthetic edge cases: truncated records, zero-length records, bad content types.
    seeds.push(vec![]);
    seeds.push(vec![0x16, 0x03, 0x03, 0x00, 0x00]);
    seeds.push(vec![0xff, 0x03, 0x03, 0x00, 0x01, 0x00]);
    seeds.push(vec![0x16, 0x03, 0x03, 0xff, 0xff, 0x01]);
    for data in seeds {
        let scalar: [u8; 32] = data
            .get(..32)
            .and_then(|s| s.try_into().ok())
            .unwrap_or([1u8; 32]);
        let split = data
            .get(32..34)
            .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
            .unwrap_or(0);
        let rest = data.get(34..).unwrap_or(&data);
        let at = split.min(rest.len());
        let (c2s, s2c) = rest.split_at(at);
        // Must never panic on arbitrary or adversarial wire bytes.
        assert!(tls12::verify_with_anchors(c2s, s2c, &scalar, &stmt, &[], now).is_err());
    }
}
