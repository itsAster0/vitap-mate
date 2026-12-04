use super::*;

#[test]
fn kept_sign_out_format_roundtrips() {
    // An older version's file: the refresh token alone.
    let old = json!({ "server": "https://s", "token": "vrt_1", "regno": "22BCE0001" });
    let kept = KeptSignOut::from(serde_json::from_value::<StoredKeptSignOut>(old).unwrap());
    assert_eq!(kept.refresh.token.expose(), "vrt_1");
    assert!(!kept.everywhere);
    let text = json!({
        "server": "https://s", "token": "vrt_1", "regno": "22BCE0001", "everywhere": true,
    });
    let kept =
        KeptSignOut::from(serde_json::from_value::<StoredKeptSignOut>(text.clone()).unwrap());
    assert!(kept.everywhere);
    assert_eq!(
        serde_json::to_value(StoredKeptSignOut::from(&kept)).unwrap(),
        text
    );
}
