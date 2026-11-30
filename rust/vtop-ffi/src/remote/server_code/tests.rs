use std::collections::BTreeSet;

use super::*;

#[test]
fn codes_roundtrip_and_unknown_ones_are_kept() {
    for code in ServerCode::KNOWN {
        assert_eq!(ServerCode::parse(code.as_str()), code);
    }
    let other = ServerCode::parse("stale_time");
    assert_eq!(other, ServerCode::Unknown("stale_time".into()));
    assert_eq!(other.as_str(), "stale_time");
}

#[test]
fn the_shared_list_names_every_code() {
    let json: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../vtop-shared/vectors/server_codes.json"
    ))
    .unwrap();
    let listed: BTreeSet<&str> = ["backend", "engine", "phone"]
        .iter()
        .flat_map(|group| json[group].as_array().unwrap())
        .map(|code| code.as_str().unwrap())
        .collect();
    let known: BTreeSet<&str> = ServerCode::KNOWN.iter().map(ServerCode::as_str).collect();
    assert_eq!(listed, known);
    for code in &listed {
        assert!(
            !matches!(ServerCode::parse(code), ServerCode::Unknown(_)),
            "{code}"
        );
    }
}

#[test]
fn refused_tokens_and_signed_out_already() {
    assert!(ServerCode::RefreshReused.is_token_refused());
    assert!(!ServerCode::ServerError.is_token_refused());
    assert!(!ServerCode::Unauthenticated.is_token_refused());
    assert!(ServerCode::Unauthenticated.is_signed_out_already());
    assert!(ServerCode::DeviceRemoved.is_signed_out_already());
    assert!(!ServerCode::NotFound.is_signed_out_already());
}
