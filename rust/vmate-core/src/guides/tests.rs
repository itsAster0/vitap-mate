use serde_json::json;

use super::*;

#[test]
fn updates_leave_out_newer_releases_and_features() {
    let json = json!({
        "schema": 1,
        "releases": [
            { "version": "3.1.0", "code": 3_001_000, "summary": "Next.", "sections": [] },
            { "version": "3.0.4", "code": 3_000_410, "summary": "Fixes.",
              "sections": [{ "title": "Fixed", "items": ["Login"] }] },
        ],
        "features": [
            { "title": "Pages", "items": ["Marks", { "text": "Wrapped", "since": 3_001_000 }] },
            { "title": "Later", "items": [{ "text": "Chat", "since": 3_001_000 }] },
        ],
    });
    let guide = updates(json, 3_000_410).unwrap();
    assert_eq!(guide.releases.len(), 1);
    assert_eq!(guide.releases[0].sections[0].items, ["Login"]);
    assert_eq!(guide.features.len(), 1);
    assert_eq!(guide.features[0].items, ["Marks"]);
    assert_eq!(
        updates(json!({ "schema": 2 }), 1),
        Err(GuideError::NeedsUpdate)
    );
}

#[test]
fn forwarding_picks_the_step_or_every_untagged_screen() {
    let block = |step: Option<i32>, title: &str| {
        json!({ "type": "step", "step": step, "title": title, "body": "From {sender}",
                "callout": { "icon": "mail-check", "tone": "lab", "text": "Note" } })
    };
    let json = json!({ "schema": 1, "blocks": [
        block(Some(1), "One"), { "type": "callout" }, block(Some(2), "Two"), block(None, "Old"),
    ] });
    let pages = forwarding(json.clone(), "vtop@x", 2).unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(
        (pages[0].title.as_str(), pages[0].body.as_str()),
        ("Two", "From vtop@x")
    );
    assert_eq!(forwarding(json, "s", 3).unwrap()[0].title, "Old");
}

#[test]
fn an_image_path_stays_in_the_guides_folder() {
    assert_eq!(safe("shots/1.webp"), Some("shots/1.webp"));
    for bad in ["", "/etc/x", "../x", "a//b", "a/../../b"] {
        assert_eq!(safe(bad), None);
    }
}
