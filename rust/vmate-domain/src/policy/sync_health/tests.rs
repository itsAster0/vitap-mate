use super::*;

fn refused(code: &str) -> PauseReason {
    PauseReason::GmailRefused {
        code: Some(code.into()),
    }
}

fn off(kind: Option<ForwardingOffKind>) -> PauseReason {
    PauseReason::ForwardingOff { kind }
}

fn paused(reason: PauseReason) -> SyncHealth {
    SyncHealth::Paused { reason }
}

fn active(otp_misses: u32) -> SyncHealth {
    SyncHealth::Active { otp_misses }
}

#[test]
fn parses_saved_values_and_old_texts() {
    assert_eq!(active(0), SyncHealth::parse(None, 0));
    assert_eq!(active(1), SyncHealth::parse(None, 1));
    assert_eq!(active(0), SyncHealth::parse(Some(""), -3));
    assert_eq!(
        paused(PauseReason::NoCode),
        SyncHealth::parse(Some("no_code"), 1)
    );
    assert_eq!(
        paused(PauseReason::GmailRefused { code: None }),
        SyncHealth::parse(Some("gmail_refused"), 0)
    );
    assert_eq!(
        paused(off(None)),
        SyncHealth::parse(Some("forwarding_off"), 0)
    );
    assert_eq!(
        paused(PauseReason::GmailReconnect),
        SyncHealth::parse(Some("Gmail needs reconnecting"), 0)
    );
    assert_eq!(
        paused(PauseReason::PasswordRejected),
        SyncHealth::parse(Some("VTOP turned down your password"), 0)
    );
    assert_eq!(
        paused(PauseReason::NotSetUp),
        SyncHealth::parse(Some("OTP auto-fill isn't set up"), 0)
    );
    assert_eq!(
        paused(refused("invalid_grant")),
        SyncHealth::parse(Some("Gmail refused: invalid_grant"), 0)
    );
    assert_eq!(
        paused(off(Some(ForwardingOffKind::AddressDeleted))),
        SyncHealth::parse(
            Some("Your forwarding address no longer exists. Set it up again."),
            0
        )
    );
    assert_eq!(
        paused(off(Some(ForwardingOffKind::DeviceRemoved))),
        SyncHealth::parse(
            Some("This phone was removed from your account. Sign in again."),
            0
        )
    );
    assert_eq!(
        paused(off(Some(ForwardingOffKind::NeedsSignIn))),
        SyncHealth::parse(Some("Mail forwarding reconnects once you're signed in."), 0)
    );
    assert_eq!(
        paused(PauseReason::OtpFailed),
        SyncHealth::parse(Some("something new"), 0)
    );
}

#[test]
fn pause_reason_stored_roundtrip() {
    let all = [
        PauseReason::NotSetUp,
        PauseReason::GmailReconnect,
        PauseReason::GmailRefused { code: None },
        refused("invalid_grant"),
        PauseReason::NoCode,
        PauseReason::CodeRefused,
        off(None),
        off(Some(ForwardingOffKind::NotSetUp)),
        off(Some(ForwardingOffKind::NeedsSignIn)),
        off(Some(ForwardingOffKind::AddressDeleted)),
        off(Some(ForwardingOffKind::DeviceRemoved)),
        PauseReason::PasswordRejected,
        PauseReason::OtpFailed,
    ];
    for reason in all {
        assert_eq!(reason, PauseReason::parse(&reason.id()));
        let (saved, misses) = paused(reason.clone()).stored();
        assert_eq!(paused(reason), SyncHealth::parse(saved.as_deref(), misses));
    }
    let (saved, misses) = active(1).stored();
    assert_eq!(active(1), SyncHealth::parse(saved.as_deref(), misses));
}

#[test]
fn texts_name_the_reason() {
    assert_eq!(
        "Gmail refused: invalid_grant",
        refused("invalid_grant").text()
    );
    assert_eq!(
        "Gmail refused the request",
        PauseReason::GmailRefused { code: None }.text()
    );
    assert_eq!(
        "This phone was removed from your account. Sign in again",
        off(Some(ForwardingOffKind::DeviceRemoved)).text()
    );
    assert_eq!(
        "Your forwarding address no longer exists. Set it up again",
        off(Some(ForwardingOffKind::AddressDeleted)).text()
    );
    assert_eq!(
        "Mail forwarding reconnects once you're signed in",
        off(Some(ForwardingOffKind::NeedsSignIn)).text()
    );
    assert_eq!(
        "Mail forwarding is off",
        off(Some(ForwardingOffKind::NotSetUp)).text()
    );
}

#[test]
fn two_missed_codes_in_a_row_pause() {
    let once = SyncHealth::OK.after_otp(Some(PauseReason::NoCode));
    assert_eq!(active(1), once);
    assert_eq!(
        paused(PauseReason::NoCode),
        once.clone().after_otp(Some(PauseReason::NoCode))
    );
    assert_eq!(once, once.clone().after_otp(None));
    assert_eq!(
        paused(PauseReason::CodeRefused),
        once.after_otp(Some(PauseReason::CodeRefused))
    );
    assert_eq!(
        paused(PauseReason::NoCode),
        paused(refused("invalid_grant")).after_otp(Some(PauseReason::NoCode))
    );
}

#[test]
fn resumes_only_for_what_was_fixed() {
    let gmail = paused(refused("invalid_grant"));
    assert_eq!(SyncHealth::OK, gmail.resumed_if(SyncResume::Gmail));
    let password = paused(PauseReason::PasswordRejected);
    assert_eq!(password, password.clone().resumed_if(SyncResume::Gmail));
    assert_eq!(
        SyncHealth::OK,
        password.resumed_if(SyncResume::PasswordRejected)
    );
    assert_eq!(active(1), active(1).resumed_if(SyncResume::Gmail));
}
