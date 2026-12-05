use std::fs;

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

#[tokio::test]
async fn oversized_guide_response_is_rejected_without_saving() {
    use std::sync::Arc;
    use vtop_client::client::{HopFuture, HopResponse, Transport};

    #[derive(Debug)]
    struct HugeTransport;
    impl Transport for HugeTransport {
        fn send(&self, hop: Hop) -> HopFuture<'_> {
            Box::pin(async move {
                Ok(HopResponse::whole(
                    200,
                    Vec::new(),
                    hop.url,
                    vec![b'x'; MAX_GUIDE_BYTES + 1],
                ))
            })
        }
    }

    let dir = std::env::temp_dir().join(format!("vmate-core-guides-cap-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let core = Core::for_test_on(
        &dir,
        crate::Shared {
            http: Some(Arc::new(HugeTransport)),
            ..crate::Shared::default()
        },
    );
    let err = core
        .fetch_updates_guide("f".into(), 3_000_000)
        .await
        .unwrap_err();
    assert_eq!(err, GuideError::Unreachable);
    assert!(core.cached_updates_guide(3_000_000).is_none());
    let _ = fs::remove_dir_all(&dir);
}
