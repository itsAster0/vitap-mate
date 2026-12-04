use super::*;

#[tokio::test]
async fn signed_out_has_no_web_session() {
    // Not `Core::new`: that starts the process-wide log, which another test owns.
    let core =
        Core::for_test(std::env::temp_dir().join(format!("vmate-core-web-{}", std::process::id())));
    assert_eq!(
        core.web_session("f-web".into(), false).await,
        Err(CoreError::NotSignedIn)
    );
    assert_eq!(
        core.web_session("f-web".into(), true).await,
        Err(CoreError::NotSignedIn)
    );
}
