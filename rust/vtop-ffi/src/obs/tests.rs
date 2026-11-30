use std::sync::Arc;

use super::*;

#[test]
fn secret_names_are_caught_and_plain_ones_kept() {
    for name in [
        "cookie",
        "cookies",
        "password",
        "otp",
        "otp_code",
        "pair_code",
        "csrf",
        "csrf_token",
        "token",
        "refresh_token",
        "key",
        "api_key",
        "seal_secret",
        "sealed",
        "session",
        "session_id",
        "external.cookie",
    ] {
        assert!(secret_name(name), "{name} kept");
    }
    for name in [
        "flow",
        "status",
        "code",
        "status_code",
        "error_code",
        "http_code",
        "path",
        "regno",
        "keyword",
        "monkey",
        "outcome",
        "ms",
    ] {
        assert!(!secret_name(name), "{name} redacted");
    }
}

/// Records each event's fields as the pipeline does.
struct Capture(Arc<Mutex<Map<String, Value>>>);

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        event.record(&mut Fields(&mut locked(&self.0)));
    }
}

#[test]
fn secret_text_fields_are_redacted() {
    let seen = Arc::new(Mutex::new(Map::new()));
    let subscriber = tracing_subscriber::registry().with(Capture(seen.clone()));
    tracing::subscriber::with_default(subscriber, || {
        let csrf = "csrf-secret";
        tracing::info!(
            flow = "f-1",
            status = 403,
            code = "mailbox_not_found",
            cookies = 3,
            password = "hunter2",
            otp_code = "493817",
            ?csrf,
            session = %"JSESSIONID=abc",
            "edge refused"
        );
    });
    let seen = locked(&seen);
    let text = Value::Object(seen.clone()).to_string();
    for secret in ["hunter2", "493817", "csrf-secret", "JSESSIONID"] {
        assert!(!text.contains(secret), "{secret} logged: {text}");
    }
    assert_eq!(seen["flow"], "f-1");
    assert_eq!(seen["status"], 403);
    assert_eq!(seen["code"], "mailbox_not_found");
    assert_eq!(seen["cookies"], 3);
    assert_eq!(seen["password"], REDACTED);
    assert_eq!(seen["message"], "edge refused");
}

#[test]
fn kotlin_secret_fields_are_redacted() {
    let fields = HashMap::from([
        ("password".to_string(), "hunter2".to_string()),
        ("otp_code".to_string(), "493817".to_string()),
        ("session".to_string(), "JSESSIONID=abc".to_string()),
        ("code".to_string(), "mailbox_not_found".to_string()),
        ("status".to_string(), "403".to_string()),
    ]);
    let seen = kotlin_fields(Some("f-1".into()), fields);
    let text = Value::Object(seen.clone()).to_string();
    for secret in ["hunter2", "493817", "JSESSIONID"] {
        assert!(!text.contains(secret), "{secret} logged: {text}");
    }
    assert_eq!(seen["password"], REDACTED);
    assert_eq!(seen["flow"], "f-1");
    assert_eq!(seen["code"], "mailbox_not_found");
    assert_eq!(seen["status"], "403");
}
