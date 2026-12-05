use std::fs;

use super::*;
use crate::store::fs::{InMemoryFs, RealFs};

#[test]
fn a_copy_forgotten_while_parsing_is_not_kept() {
    let dir = std::env::temp_dir().join(format!("vmate-core-decoded-gen-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("page.json");
    fs::write(&path, "1").unwrap();
    let real_fs = RealFs::new();
    let decoded = Decoded::default();
    let read = decoded.read_arc(&real_fs, &path, |bytes| {
        // A write lands while this read parses, outside the lock.
        decoded.forget(&path);
        Some(bytes.to_vec())
    });
    assert_eq!(read.as_deref().map(Vec::as_slice), Some(&b"1"[..]));
    assert_eq!(decoded.kept(&path), 0);
    // Undisturbed, the next read is kept.
    decoded.read_arc(&real_fs, &path, |bytes| Some(bytes.to_vec()));
    assert_eq!(decoded.kept(&path), 1);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn in_memory_fs_stamp_invalidates_cached_copy_on_external_overwrite() {
    let mem = InMemoryFs::new();
    let path = PathBuf::from("/mem/pages/AP1/attendance.json");
    mem.write_raw(&path, b"v1");
    let decoded = Decoded::default();
    let mut parses = 0_usize;
    let first = decoded.read_arc(&mem, &path, |bytes| {
        parses += 1;
        Some(bytes.to_vec())
    });
    let second = decoded.read_arc(&mem, &path, |bytes| {
        parses += 1;
        Some(bytes.to_vec())
    });
    assert_eq!(first.as_deref().map(Vec::as_slice), Some(&b"v1"[..]));
    assert_eq!(second.as_deref().map(Vec::as_slice), Some(&b"v1"[..]));
    assert_eq!(parses, 1, "second read hits cache");

    // Same-length overwrite still bumps inode in InMemoryFs so Decoded re-reads.
    mem.corrupt_file(&path, b"v2");
    let third = decoded.read_arc(&mem, &path, |bytes| {
        parses += 1;
        Some(bytes.to_vec())
    });
    assert_eq!(third.as_deref().map(Vec::as_slice), Some(&b"v2"[..]));
    assert_eq!(parses, 2, "overwrite invalidates cache via FileStamp");

    decoded.clear();
    assert_eq!(decoded.kept(&path), 0, "clear evicts all decoded entries");
}
