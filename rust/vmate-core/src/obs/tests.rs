use std::collections::HashSet;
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
        "s-api-key",
        "S-API-KEY",
        "S-KEY-USER",
        "encData",
        "userEnc",
        "mpin",
        "fcm_token",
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

#[derive(Default)]
struct MockSink {
    logs: Mutex<Vec<(String, String)>>,
    traces: Mutex<Vec<String>>,
}

impl LogSink for MockSink {
    fn log(&self, level: &str, line: &str) {
        locked(&self.logs).push((level.to_owned(), line.to_owned()));
    }

    fn trace_begin(&self, name: &str) {
        locked(&self.traces).push(format!("begin:{name}"));
    }

    fn trace_end(&self) {
        locked(&self.traces).push("end".to_owned());
    }
}

#[test]
fn pipeline_uses_log_sink_and_per_instance_span_regno() {
    let sink = Arc::new(MockSink::default());
    let subscriber = tracing_subscriber::registry().with(Pipeline::new(sink.clone()));
    tracing::subscriber::with_default(subscriber, || {
        let outer = tracing::info_span!("core", src = "core.fetch", regno = "22BCE9999");
        let _outer_guard = outer.enter();
        let inner = tracing::info_span!("page", src = "page.attendance", outcome = "ok");
        let _inner_guard = inner.enter();
        tracing::info!(flow = "ab12cd34", "loaded");
    });

    let traces = locked(&sink.traces).clone();
    assert_eq!(
        traces,
        vec!["begin:core.fetch", "begin:page.attendance", "end", "end",]
    );

    let logs = locked(&sink.logs).clone();
    assert!(
        logs.iter().any(|(level, line)| {
            level == "info"
                && line.contains("page.attendance loaded")
                && line.contains("regno=22BCE9999")
                && line.contains("flow=ab12cd34")
        }),
        "event line missing per-instance regno: {logs:?}"
    );
    assert!(
        logs.iter().any(|(level, line)| {
            level == "info"
                && line.contains("page.attendance done")
                && line.contains("regno=22BCE9999")
        }),
        "closed child span did not inherit regno: {logs:?}"
    );
}

#[test]
fn span_regno_overrides_global_regno_in_json_line() {
    let mut fields = Map::new();
    fields.insert("regno".into(), "22BCE7777".into());
    fields.insert("flow".into(), "f-1".into());
    let (_, line) = format_line("info", "core", "hi", fields);
    assert_eq!(line["regno"], "22BCE7777");
}

#[test]
fn mint_flow_id_matches_eight_lowercase_hex_chars_and_varies() {
    let mut seen = HashSet::new();
    for _ in 0..64 {
        let id = mint_flow_id("page.refresh");
        assert_eq!(id.len(), 8, "unexpected length for {id}");
        assert!(
            id.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "not lowercase hex: {id}"
        );
        seen.insert(id);
    }
    assert_eq!(seen.len(), 64);
}

#[test]
fn seeded_flow_ids_are_reproducible_and_scoped_per_thread() {
    let first = with_seeded_flow_ids(42, || {
        vec![
            mint_flow_id("sync"),
            mint_flow_id("sync"),
            mint_flow_id("page"),
        ]
    });
    let second = with_seeded_flow_ids(42, || {
        vec![
            mint_flow_id("sync"),
            mint_flow_id("sync"),
            mint_flow_id("page"),
        ]
    });
    let different_seed = with_seeded_flow_ids(99, || {
        vec![
            mint_flow_id("sync"),
            mint_flow_id("sync"),
            mint_flow_id("page"),
        ]
    });
    assert_eq!(first, second);
    assert_ne!(first, different_seed);
    for id in &first {
        assert_eq!(id.len(), 8);
        assert!(
            id.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "unexpected flow id {id}"
        );
    }
    assert_ne!(first[0], first[1]);
}

#[test]
fn ring_log_bounds_bytes_and_returns_complete_recent_lines() {
    let mut ring = RingLog::new(32);
    assert_eq!(ring.recent(100), None);
    assert!(ring.snapshot_if_changed(0).is_none());

    ring.push(b"{\"n\":1}\n".to_vec());
    ring.push(b"{\"n\":2}\n".to_vec());
    ring.push(b"{\"n\":3}\n".to_vec());
    ring.push(b"{\"n\":4}\n".to_vec());
    assert_eq!(ring.total_bytes, 32);

    // Fifth line evicts the oldest so total stays within cap.
    ring.push(b"{\"n\":5}\n".to_vec());
    assert_eq!(ring.total_bytes, 32);
    assert_eq!(
        ring.recent(100).as_deref(),
        Some("{\"n\":2}\n{\"n\":3}\n{\"n\":4}\n{\"n\":5}")
    );
    // Bounded tail returns only complete lines that fit within max_bytes.
    assert_eq!(ring.recent(16).as_deref(), Some("{\"n\":4}\n{\"n\":5}"));
    assert_eq!(ring.recent(15).as_deref(), Some("{\"n\":5}"));

    let (seq, snap) = ring.snapshot_if_changed(0).unwrap();
    assert_eq!(seq, 5);
    assert_eq!(snap.len(), 4);
    assert!(ring.snapshot_if_changed(seq).is_none());

    ring.trim_to(16);
    assert_eq!(ring.total_bytes, 16);
    assert_eq!(ring.recent(100).as_deref(), Some("{\"n\":4}\n{\"n\":5}"));
}
