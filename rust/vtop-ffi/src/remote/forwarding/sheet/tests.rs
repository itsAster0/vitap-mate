use super::*;
use vmate_domain::contract::ConfirmBy;
use vmate_domain::contract::ConfirmFrom;
use vmate_domain::contract::Forwarding;
use vmate_domain::contract::ForwardingHint;
use vmate_domain::contract::ForwardingOp;
use vmate_domain::contract::ForwardingReadiness;
use vmate_domain::contract::GmailConfirmation;
use vmate_domain::contract::SetupStep;

fn off() -> Forwarding {
    Forwarding::Off {
        sender: "noreply.sdc@vitap.ac.in".into(),
        readiness: ForwardingReadiness::Off,
        uses: ForwardingReadiness::Off.uses(),
    }
}

fn waiting(step: SetupStep) -> Forwarding {
    Forwarding::Waiting {
        address: "otp+x@vmate.aster0.dev".into(),
        sender: "noreply.sdc@vitap.ac.in".into(),
        confirmation: None,
        last_mail_at: Some(10),
        readiness: ForwardingReadiness::NeedsFilter,
        uses: ForwardingReadiness::NeedsFilter.uses(),
        step,
        college_mail: None,
    }
}

fn on(hint: Option<ForwardingHint>, confirmation: Option<GmailConfirmation>) -> Forwarding {
    Forwarding::On {
        address: "otp+x@vmate.aster0.dev".into(),
        sender: "noreply.sdc@vitap.ac.in".into(),
        last_otp_at: Some(20),
        last_mail_at: Some(20),
        readiness: ForwardingReadiness::Ready,
        uses: ForwardingReadiness::Ready.uses(),
        hint,
        confirmation,
        college_mail: None,
    }
}

#[test]
fn one_network_action_at_a_time_and_local_writes_never_mark_busy() {
    let idle = ForwardingPhase::Idle {
        status: Some(waiting(SetupStep::Filter)),
    };
    let busy = idle.start(ForwardingOp::TurnOff).unwrap();
    assert_eq!(busy.busy(), Some(ForwardingOp::TurnOff));
    assert_eq!(busy.start(ForwardingOp::Setup), None);
    for op in [
        ForwardingOp::Confirm,
        ForwardingOp::IgnoreConfirm,
        ForwardingOp::Dismiss,
        ForwardingOp::MarkDone,
    ] {
        assert_eq!(idle.start(op), None, "{op:?}");
    }
}

#[test]
fn results_keep_the_action_until_it_finishes() {
    let busy = ForwardingPhase::Busy {
        op: ForwardingOp::TurnOff,
        status: Some(waiting(SetupStep::Filter)),
    };
    let shown = busy.shown(off());
    assert_eq!(
        shown,
        ForwardingPhase::Busy {
            op: ForwardingOp::TurnOff,
            status: Some(off())
        }
    );
    assert_eq!(
        shown.finish(),
        ForwardingPhase::Idle {
            status: Some(off())
        }
    );
}

#[test]
fn a_quiet_check_on_return_only_when_something_is_awaited() {
    let confirm = GmailConfirmation {
        confirm_by: ConfirmBy::Link {
            link: "https://mail.google.com/c".into(),
        },
        requester: Some("a@vitapstudent.ac.in".into()),
        sent_at: 30,
        from: ConfirmFrom::CollegeInbox,
    };
    assert!(waiting(SetupStep::Filter).worth_quiet_check());
    assert!(!waiting(SetupStep::Rejoining).worth_quiet_check());
    assert!(!on(None, None).worth_quiet_check());
    assert!(on(Some(ForwardingHint::TypedOtp { at: 30 }), None).worth_quiet_check());
    assert!(on(None, Some(confirm)).worth_quiet_check());
    assert!(!off().worth_quiet_check());
}
