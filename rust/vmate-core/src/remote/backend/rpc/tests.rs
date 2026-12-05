use super::*;

#[test]
fn convex_errors_keep_their_code_and_text() {
    let error = CallError::Convex {
        message: "Uncaught ConvexError".into(),
        data: json!({ "code": "key_limit", "error": "Too many keys." }),
    };
    match edge_error("keys:create", error) {
        EdgeError::Status { code, message } => {
            assert_eq!(
                (code.as_str(), message.as_str()),
                ("key_limit", "Too many keys.")
            );
        }
        EdgeError::Offline => panic!("offline"),
    }
    assert!(matches!(
        edge_error("x:y", CallError::Closed),
        EdgeError::Offline
    ));
}

#[tokio::test]
async fn refresh_refused_with_device_removed_reaches_caller_as_device_removed() {
    let dir = std::env::temp_dir().join(format!(
        "vmate-core-rpc-device-removed-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let edge = Arc::new(std::sync::Mutex::new(crate::test_edge::Edge::default()));
    let server = crate::test_edge::serve(edge.clone()).await;
    let core = crate::test_edge::signed_in(&dir, server.clone());
    crate::test_edge::keep_token(&core, &server);
    let address = json!({
        "server": server,
        "id": crate::test_edge::ID,
        "address": format!("otp+{}@vmate.test", crate::test_edge::ID),
        "joined": true,
    });
    core.write(crate::remote::forwarding::FILE, &address);
    edge.lock()
        .unwrap()
        .canned
        .entry("auth:token".into())
        .or_default()
        .push_back((
            403,
            json!({
                "code": "device_removed",
                "error": "This phone was removed on another device.",
            }),
        ));
    let err = core
        .device_call(
            "f",
            Kind::Query,
            "mail:inbox",
            json!({ "id": crate::test_edge::ID }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.server_code(), Some(&ServerCode::DeviceRemoved));
    assert!(core.device().refresh.is_none());
    assert!(core.saved_mailbox().is_none());

    // A later call with no identity is Unauthenticated, not stuck on DeviceRemoved.
    let later = core
        .device_call(
            "f2",
            Kind::Query,
            "mail:inbox",
            json!({ "id": crate::test_edge::ID }),
        )
        .await
        .unwrap_err();
    assert_eq!(later.server_code(), Some(&ServerCode::Unauthenticated));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn engine_backed_convex_paths_get_engine_timeout() {
    for path in ["sessions:answer", "account:saveCredentials", "app:login"] {
        assert!(is_engine_path(path), "{path}");
    }
    for path in ["mail:inbox", "keys:list", "vtop:attendance"] {
        assert!(!is_engine_path(path), "{path}");
    }
}
