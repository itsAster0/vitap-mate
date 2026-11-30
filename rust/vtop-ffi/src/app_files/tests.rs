use super::*;

fn doc() -> StoredDoc {
    StoredDoc {
        id: "doc-1".into(),
        name: "Mess menu".into(),
        file: "Mess menu.xlsx".into(),
        uri: Some("content://media/1".into()),
        kind: "Spreadsheet".into(),
        size: 2048,
        source: "import".into(),
        added_at: 1_700_000_000_000,
        last_opened_at: None,
        as_mess_menu: true,
        page: 2,
        zoom: 1.5,
    }
}

#[test]
fn doc_index_roundtrips() {
    let index = StoredDocIndex {
        sort: "RecentlyAdded".into(),
        docs: vec![doc()],
    };
    let text = r#"{"sort":"RecentlyAdded","docs":[{"id":"doc-1","name":"Mess menu","file":"Mess menu.xlsx","uri":"content://media/1","kind":"Spreadsheet","size":2048,"source":"import","addedAt":1700000000000,"lastOpenedAt":null,"asMessMenu":true,"page":2,"zoom":1.5}]}"#;
    assert_eq!(encode_doc_index(index.clone()), text);
    assert_eq!(decode_doc_index(text.into()), Some(index));
}

#[test]
fn reads_what_older_apps_wrote() {
    // org.json's order and its whole-number zoom; an early index without uri, kind or source.
    let old = r#"{"docs":[{"lastOpenedAt":1700000000500,"zoom":1,"id":"doc-1","name":"Mess menu","file":"doc-1/Mess menu.xlsx","addedAt":5},{"name":"no id","file":"x.pdf"}],"sort":"Gone"}"#;
    let index = decode_doc_index(old.into()).unwrap();
    assert_eq!(index.sort, "Gone");
    assert_eq!(
        index.docs,
        [StoredDoc {
            id: "doc-1".into(),
            name: "Mess menu".into(),
            file: "doc-1/Mess menu.xlsx".into(),
            uri: None,
            kind: String::new(),
            size: 0,
            source: "import".into(),
            added_at: 5,
            last_opened_at: Some(1_700_000_000_500),
            as_mess_menu: false,
            page: 0,
            zoom: 1.0,
        }]
    );
    assert_eq!(
        decode_doc_index("{}".into()),
        Some(StoredDocIndex {
            sort: String::new(),
            docs: vec![],
        })
    );
    assert_eq!(decode_doc_index("not json".into()), None);
}

#[test]
fn a_doc_still_in_app_storage_has_no_uri() {
    let old = StoredDoc {
        uri: None,
        file: "doc-1/Mess menu.xlsx".into(),
        ..doc()
    };
    let index = StoredDocIndex {
        sort: "RecentlyAdded".into(),
        docs: vec![old],
    };
    // Left out, which older apps read as "".
    let text = encode_doc_index(index.clone());
    assert!(!text.contains("uri"), "{text}");
    assert_eq!(decode_doc_index(text.clone()), Some(index.clone()));
    // What older apps wrote for one: "" or null.
    for uri in [r#""uri":"","#, r#""uri":null,"#] {
        let old = text.replace(r#""kind""#, &format!(r#"{uri}"kind""#));
        assert_eq!(decode_doc_index(old), Some(index.clone()));
    }
}

#[test]
fn saved_files_roundtrip_and_read_old_lists() {
    let files = vec![StoredSavedFile {
        uri: "content://tree/a".into(),
        name: "pass.pdf".into(),
        mime: "application/pdf".into(),
    }];
    let text = r#"[{"uri":"content://tree/a","name":"pass.pdf","mime":"application/pdf"}]"#;
    assert_eq!(encode_saved_files(files.clone()), text);
    assert_eq!(decode_saved_files(text.into()), files);
    // org.json's key order, as older apps wrote it.
    let old = r#"[{"mime":"application/pdf","name":"pass.pdf","uri":"content://tree/a"}]"#;
    assert_eq!(decode_saved_files(old.into()), files);
    assert!(decode_saved_files("[]".into()).is_empty());
    assert!(decode_saved_files("garbage".into()).is_empty());
}
