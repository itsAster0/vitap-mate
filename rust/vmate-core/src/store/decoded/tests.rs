use super::*;

#[test]
fn a_copy_forgotten_while_parsing_is_not_kept() {
    let dir = std::env::temp_dir().join(format!("vmate-core-decoded-gen-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("page.json");
    fs::write(&path, "1").unwrap();
    let decoded = Decoded::default();
    let read = decoded.read(&path, |bytes| {
        // A write lands while this read parses, outside the lock.
        decoded.forget(&path);
        Some(bytes.to_vec())
    });
    assert_eq!(read.as_deref(), Some(&b"1"[..]));
    assert_eq!(decoded.kept(&path), 0);
    // Undisturbed, the next read is kept.
    decoded.read(&path, |bytes| Some(bytes.to_vec()));
    assert_eq!(decoded.kept(&path), 1);
    fs::remove_dir_all(&dir).unwrap();
}
