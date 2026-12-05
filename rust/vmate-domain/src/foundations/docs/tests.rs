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
    assert_eq!(kind_of("a.PDF"), DocKind::Pdf);
    assert_eq!(kind_of("x.jpeg"), DocKind::Image);
    assert_eq!(kind_of("menu.xlsx"), DocKind::Spreadsheet);
    assert_eq!(kind_of("notes.md"), DocKind::Text);
    assert_eq!(kind_of("archive.zip"), DocKind::File);
    assert_eq!(kind_of("noext"), DocKind::File);

    assert_eq!(stem_of("Nov Menu.xlsx"), "Nov Menu");
    assert_eq!(stem_of("a.b.pdf"), "a.b");
    assert_eq!(stem_of(".hidden"), ".hidden");
    assert_eq!(stem_of("noext"), "noext");
}

#[test]
fn query_sorts_filters_and_breaks_ties() {
    let sample = sample_docs();
    assert_eq!(
        ids(query_slice(&sample, DocSort::RecentlyOpened, "", None)),
        vec!["c", "a", "d", "b"]
    );
    assert_eq!(
        ids(query_slice(&sample, DocSort::RecentlyAdded, "", None)),
        vec!["d", "a", "c", "b"]
    );
    assert_eq!(
        ids(query_slice(&sample, DocSort::NameAscending, "", None)),
        vec!["d", "c", "a", "b"]
    );
    assert_eq!(
        ids(query_slice(&sample, DocSort::NameDescending, "", None)),
        vec!["b", "a", "c", "d"]
    );
    assert_eq!(
        ids(query_slice(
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
        ids(query_slice(&mixed, DocSort::Largest, "", None)),
        vec!["i", "p", "s", "q"]
    );
    assert_eq!(
        ids(query_slice(&mixed, DocSort::Type, "", None)),
        vec!["q", "p", "i", "s"]
    );
    assert_eq!(
        ids(query_slice(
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
        ids(query_slice(&ties, DocSort::RecentlyAdded, "", None)),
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

#[test]
fn recently_opened_puts_never_opened_last_by_name() {
    assert_eq!(
        ids(query_docs(
            sample_docs(),
            DocSort::RecentlyOpened,
            String::new(),
            None
        )),
        vec!["c", "a", "d", "b"]
    );
}

#[test]
fn other_sorts() {
    assert_eq!(
        ids(query_docs(
            sample_docs(),
            DocSort::RecentlyAdded,
            String::new(),
            None
        )),
        vec!["d", "a", "c", "b"]
    );
    assert_eq!(
        ids(query_docs(
            sample_docs(),
            DocSort::NameAscending,
            String::new(),
            None
        )),
        vec!["d", "c", "a", "b"]
    );
    assert_eq!(
        ids(query_docs(
            sample_docs(),
            DocSort::NameDescending,
            String::new(),
            None
        )),
        vec!["b", "a", "c", "d"]
    );
}

#[test]
fn largest_and_type_sorts() {
    let mixed = vec![
        doc("p", "b pass", 1, None, DocKind::Pdf, 50),
        doc("i", "photo", 1, None, DocKind::Image, 900),
        doc("s", "menu", 1, None, DocKind::Spreadsheet, 50),
        doc("q", "a notes", 1, None, DocKind::Pdf, 10),
    ];
    assert_eq!(
        ids(query_docs(
            mixed.clone(),
            DocSort::Largest,
            String::new(),
            None
        )),
        vec!["i", "p", "s", "q"]
    );
    assert_eq!(
        ids(query_docs(
            mixed.clone(),
            DocSort::Type,
            String::new(),
            None
        )),
        vec!["q", "p", "i", "s"]
    );
    assert_eq!(
        ids(query_docs(
            mixed,
            DocSort::NameAscending,
            String::new(),
            Some(DocKind::Pdf)
        )),
        vec!["q", "p"]
    );
}

#[test]
fn search_ignores_case_and_spaces() {
    assert_eq!(
        ids(query_docs(
            sample_docs(),
            DocSort::NameDescending,
            "  MENU ".into(),
            None
        )),
        vec!["a"]
    );
    assert_eq!(
        ids(query_docs(
            sample_docs(),
            DocSort::RecentlyOpened,
            "e".into(),
            None
        )),
        vec!["c", "a", "d"]
    );
    assert_eq!(
        ids(query_docs(
            sample_docs(),
            DocSort::NameAscending,
            "PASS".into(),
            None
        )),
        vec!["b"]
    );
    assert!(query_docs(sample_docs(), DocSort::NameAscending, "zzz".into(), None).is_empty());
}

#[test]
fn ties_fall_back_to_name_then_id() {
    let same = vec![
        doc("2", "x", 1, None, DocKind::Pdf, 1),
        doc("1", "x", 1, None, DocKind::Pdf, 1),
        doc("3", "a", 1, None, DocKind::Pdf, 1),
    ];
    assert_eq!(
        ids(query_docs(
            same,
            DocSort::RecentlyAdded,
            String::new(),
            None
        )),
        vec!["3", "1", "2"]
    );
}

#[test]
fn the_mess_menu_is_the_newest_marked_one() {
    let mut menus = sample_docs();
    let mut m1 = doc("m1", "Menu Oct", 5, None, DocKind::Spreadsheet, 1);
    m1.as_mess_menu = true;
    let mut m2 = doc("m2", "Menu Nov", 9, None, DocKind::Spreadsheet, 1);
    m2.as_mess_menu = true;
    menus.push(m1);
    menus.push(m2);
    assert_eq!(active_mess_menu(menus).map(|d| d.id), Some("m2".into()));
    assert_eq!(active_mess_menu(sample_docs()), None);
}

#[test]
fn kind_from_extension() {
    assert_eq!(doc_kind_of("a.PDF".into()), DocKind::Pdf);
    assert_eq!(doc_kind_of("x.jpeg".into()), DocKind::Image);
    assert_eq!(doc_kind_of("menu.xlsx".into()), DocKind::Spreadsheet);
    assert_eq!(doc_kind_of("notes.md".into()), DocKind::Text);
    assert_eq!(doc_kind_of("archive.zip".into()), DocKind::File);
    assert_eq!(doc_kind_of("noext".into()), DocKind::File);
}

#[test]
fn non_finite_and_non_positive_zoom_is_rejected_and_sanitized() {
    let mut index = DocIndex::default();
    let mut bad = doc("bad", "Notes", 10, None, DocKind::Pdf, 100);
    bad.zoom = f64::NAN;
    index.add(bad);
    assert_eq!(index.docs[0].zoom, 1.0);

    for bad_zoom in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -1.5] {
        assert!(!index.save_view("bad", 3, bad_zoom), "{bad_zoom:?}");
        assert_eq!(index.docs[0].zoom, 1.0);
        assert_eq!(index.docs[0].page, 0);
    }

    // Even if a caller mutates Doc::zoom directly, encoding never emits JSON `null`.
    index.docs[0].zoom = f64::INFINITY;
    let encoded = encode_doc_index(&index.to_stored());
    assert!(!encoded.contains("\"zoom\":null"), "{encoded}");
    let reloaded = decode_doc_index(&encoded).expect("index remains valid JSON");
    assert_eq!(reloaded.docs.len(), 1);
    assert_eq!(reloaded.docs[0].zoom, 1.0);

    // Legacy index with `"zoom": null` recovers to 1.0 instead of dropping the document.
    let legacy_null = r#"{"sort":"RecentlyOpened","docs":[{"id":"d1","name":"Keep","file":"d1.pdf","zoom":null}]}"#;
    let recovered = decode_doc_index(legacy_null).expect("recovers null zoom");
    assert_eq!(recovered.docs.len(), 1);
    assert_eq!(recovered.docs[0].zoom, 1.0);
}

#[test]
fn replace_all_sanitizes_zoom_and_normalizes_mess_menus() {
    let mut index = DocIndex::default();
    let mut older_menu = doc("m1", "Oct Menu", 10, None, DocKind::Spreadsheet, 100);
    older_menu.as_mess_menu = true;
    older_menu.zoom = f64::NAN;

    let mut newer_menu = doc("m2", "Nov Menu", 20, None, DocKind::Spreadsheet, 100);
    newer_menu.as_mess_menu = true;
    newer_menu.zoom = -2.0;

    let mut notes = doc("n1", "Notes", 30, None, DocKind::Pdf, 50);
    notes.zoom = 1.75;

    let mut bad_inf = doc("n2", "Inf", 40, None, DocKind::Pdf, 50);
    bad_inf.zoom = f64::INFINITY;

    index.replace_all(vec![older_menu, newer_menu, notes, bad_inf]);
    assert_eq!(index.docs().len(), 4);
    assert_eq!(index.docs()[0].zoom, 1.0);
    assert_eq!(index.docs()[1].zoom, 1.0);
    assert_eq!(index.docs()[2].zoom, 1.75);
    assert_eq!(index.docs()[3].zoom, 1.0);
    assert!(!index.docs()[0].as_mess_menu);
    assert!(index.docs()[1].as_mess_menu);
    assert!(!index.docs()[2].as_mess_menu);
    assert!(!index.docs()[3].as_mess_menu);
    assert_eq!(index.active_mess_menu().map(|d| d.id), Some("m2".into()));
}
