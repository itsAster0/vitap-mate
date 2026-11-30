use super::*;

#[test]
fn reads_a_message_json() {
    // "Your OTP is 401295" in URL-safe base64.
    let json = r#"{"id":"m1","internalDate":"1763700000000","snippet":"",
        "payload":{"headers":[{"name":"From","value":"VTOP <noreply.sdc@vitap.ac.in>"}],
        "body":{"size":18,"data":"WW91ciBPVFAgaXMgNDAxMjk1"}}}"#;
    assert_eq!(
        gmail_otp(json.to_string(), 1_763_699_990).as_deref(),
        Some("401295")
    );
    assert_eq!(gmail_otp(json.to_string(), -30).as_deref(), Some("401295"));
    assert_eq!(gmail_otp(json.to_string(), 1_763_700_001), None);
    assert_eq!(gmail_otp("not json".to_string(), 0), None);
}
