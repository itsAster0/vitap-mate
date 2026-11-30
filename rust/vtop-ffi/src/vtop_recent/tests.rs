use super::*;

fn page(url: &str) -> VtopRecentPage {
    VtopRecentPage {
        url: url.into(),
        title: url.to_uppercase(),
        section: String::new(),
    }
}

#[test]
fn reads_the_flutter_json_for_its_student_only() {
    let stored: StoredRecent = serde_json::from_str(
        r#"{"user":"23BCE1234","pages":[{"url":"a","title":"A","section":"S"},{"url":"","title":"x"}]}"#,
    )
    .unwrap();
    assert_eq!(
        stored.of("23bce1234"),
        vec![VtopRecentPage {
            url: "a".into(),
            title: "A".into(),
            section: "S".into()
        }]
    );
    assert!(StoredRecent::default().of("23BCE9999").is_empty());
}

#[test]
fn a_visit_goes_first_once_and_six_stay() {
    let mut stored = StoredRecent::default();
    for url in ["a", "b", "c", "d", "e", "f", "g", "c"] {
        stored = stored.visited("23bce1234", page(url));
    }
    assert_eq!(stored.user, "23BCE1234");
    let urls: Vec<&str> = stored.pages.iter().map(|page| page.url.as_str()).collect();
    assert_eq!(urls, ["c", "g", "f", "e", "d", "b"]);
}
