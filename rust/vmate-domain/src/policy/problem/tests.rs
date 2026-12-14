use super::*;

fn other(reason: &str) -> CoreError {
    CoreError::Other {
        reason: reason.into(),
    }
}

fn down(reason: &str) -> CoreError {
    CoreError::VtopUnavailable {
        reason: reason.into(),
    }
}

fn rejected(reason: &str) -> CoreError {
    CoreError::OtpRejected {
        kind: OtpRejection::Wrong,
        reason: reason.into(),
    }
}

fn kind(error: CoreError) -> ProblemKind {
    Problem::of(&error, "f1", false).kind
}

#[test]
fn every_core_error_has_a_kind() {
    use ProblemKind as K;
    assert_eq!(kind(CoreError::Offline), K::Offline);
    assert_eq!(kind(down("VTOP returned 502")), K::VtopDown);
    assert_eq!(kind(CoreError::InvalidCredentials), K::SignInNeeded);
    assert_eq!(kind(CoreError::NotSignedIn), K::SignInNeeded);
    let otp = CoreError::OtpRequired {
        reason: "otp sent".into(),
        issued_at: None,
    };
    assert_eq!(kind(otp), K::OtpNeeded);
    assert_eq!(kind(rejected("Invalid OTP")), K::OtpRejected);
    assert_eq!(kind(CoreError::SemesterNeeded), K::SemesterNeeded);
    assert_eq!(
        kind(CoreError::NotInvited {
            reason: "Invite needed".into()
        }),
        K::InviteRequired
    );
    assert_eq!(kind(other("parse error")), K::Unexpected);
    // Kotlin's non-CoreException case; ForwardingOff took that branch too.
    let off = CoreError::ForwardingOff {
        kind: ForwardingOffKind::NotSetUp,
        reason: "off".into(),
    };
    let off = Problem::of(&off, "f1", false);
    assert_eq!(off.kind, K::Unexpected);
    assert_eq!(off.title, "Something went wrong");
    let paused = CoreError::FeaturePaused {
        scope: "vtop_login".into(),
        title: "Sign-in paused on this version".into(),
        reason: "Update Vitap Mate to sign in safely.".into(),
    };
    assert_eq!(paused.kind(), "FeaturePaused");
    assert_eq!(paused.to_string(), "Update Vitap Mate to sign in safely.");
    let paused_problem = Problem::of(&paused, "f2", false);
    assert_eq!(paused_problem.kind, K::FeaturePaused);
    assert_eq!(paused_problem.scope.as_deref(), Some("vtop_login"));
    assert_eq!(paused_problem.title, "Sign-in paused on this version");
    assert_eq!(
        paused_problem.message,
        "Update Vitap Mate to sign in safely."
    );
    assert!(!paused_problem.retryable);
    assert!(paused_problem.toasts(false));
    let bg_paused = Problem {
        user_initiated: false,
        ..paused_problem
    };
    assert!(!bg_paused.toasts(false));
    assert!(bg_paused.toasts(true));
}

#[test]
fn carries_the_flow_and_retryable() {
    let p = Problem::of(&CoreError::Offline, "abc123", false);
    assert_eq!(p.flow, "abc123");
    assert!(p.retryable);
    assert!(!Problem::of(&CoreError::InvalidCredentials, "x", false).retryable);
    assert!(!Problem::of(&CoreError::NotSignedIn, "x", false).retryable);
}

#[test]
fn vtop_down_keeps_vtops_reason_out_of_the_message() {
    for reason in ["VTOP returned 502.", "  Gateway timeout...  ", "  "] {
        let p = Problem::of(&down(reason), "f", false);
        assert_eq!(
            (p.title.as_str(), p.message.as_str()),
            ("VTOP isn't responding", VTOP_DOWN)
        );
    }
}

#[test]
fn otp_rejected_shows_vtop_text_or_a_default() {
    assert_eq!(
        Problem::of(&rejected(" Invalid OTP "), "f", false).message,
        "Invalid OTP"
    );
    assert!(
        Problem::of(&rejected(""), "f", false)
            .message
            .starts_with("That OTP didn't work")
    );
}

#[test]
fn only_user_initiated_problems_toast_unless_background_errors_are_on() {
    let offline = Problem::of(&CoreError::Offline, "f", false);
    let otp = Problem::of(
        &CoreError::OtpRequired {
            reason: "otp sent".into(),
            issued_at: None,
        },
        "f",
        false,
    );
    let background = |p: &Problem| Problem {
        user_initiated: false,
        ..p.clone()
    };
    assert!(offline.toasts(false));
    assert!(!background(&offline).toasts(false));
    assert!(!otp.toasts(false));
    assert!(background(&offline).toasts(true));
    assert!(!background(&otp).toasts(true));
}

#[test]
fn unexpected_never_shows_internals() {
    let p = Problem::of(&other("serde: missing field `x` at line 3"), "f", false);
    assert!(!p.message.contains("serde"));
}

#[test]
fn server_failures_blame_the_server_and_keep_their_flow() {
    let offline = Problem::of(&CoreError::Offline, "s1", true);
    assert_eq!(offline.flow, "s1");
    assert!(offline.message.contains("Vitap Mate") && !offline.message.contains("VTOP"));
    assert_eq!(
        Problem::of(&other(" Proof rejected "), "s2", true).message,
        "Proof rejected"
    );
    assert!(
        Problem::of(&other(""), "s3", true)
            .message
            .starts_with("Something went wrong")
    );
}

#[test]
fn server_other_shows_reason() {
    let server = Problem::of(&other("Rate limited"), "s", true);
    assert_eq!(
        (server.title.as_str(), server.message.as_str()),
        ("Something went wrong", "Rate limited")
    );
    let vtop = Problem::of(&other("Rate limited"), "s", false);
    assert_eq!(
        (vtop.title.as_str(), vtop.message.as_str()),
        ("Something went wrong", UNEXPECTED)
    );
}

#[test]
fn not_loaded_is_quiet_and_retryable() {
    let p = Problem::not_loaded("f");
    assert_eq!(p.title, "Couldn't finish loading");
    assert_eq!(
        p.message,
        "Loading was interrupted. Pull to refresh and try again."
    );
    assert!(p.retryable && !p.user_initiated);
    assert!(!p.toasts(false));
}

#[test]
fn from_vtop_classifies_network_error_using_connectivity() {
    assert_eq!(
        CoreError::from_vtop(VtopError::NetworkError, false),
        CoreError::Offline
    );
    let outage = CoreError::from_vtop(VtopError::NetworkError, true);
    assert!(matches!(outage, CoreError::VtopUnavailable { .. }));
    assert_eq!(Problem::of(&outage, "f", false).kind, ProblemKind::VtopDown);
    // Other errors are unaffected by connectivity.
    assert_eq!(
        CoreError::from_vtop(VtopError::InvalidCredentials, true),
        CoreError::InvalidCredentials
    );
    assert_eq!(
        CoreError::from_vtop(VtopError::VtopUnavailable("503".into()), false),
        CoreError::VtopUnavailable {
            reason: "503".into()
        }
    );
    // Timeouts classify as Offline when live internet is absent, VtopUnavailable when online.
    let timeout = || VtopError::VtopUnavailable(VTOP_TIMEOUT_REASON.into());
    assert!(CoreError::needs_connectivity_probe(
        &VtopError::NetworkError
    ));
    assert!(CoreError::needs_connectivity_probe(&timeout()));
    assert!(!CoreError::needs_connectivity_probe(
        &VtopError::VtopUnavailable("VTOP is down right now".into())
    ));
    assert_eq!(CoreError::from_vtop(timeout(), false), CoreError::Offline);
    assert_eq!(
        CoreError::from_vtop(timeout(), true),
        CoreError::VtopUnavailable {
            reason: VTOP_TIMEOUT_REASON.into()
        }
    );
}
