//! Mail forwarding status, readiness rules and setup sheet state transitions.

/// VTOP's OTP sender used in Gmail forwarding filters.
pub const VTOP_OTP_SENDER: &str = vtop_proto::VTOP_OTP_SENDER;

/// VTOP's OTP sender address, exposed to shells so they never duplicate the literal.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn vtop_otp_sender() -> String {
    VTOP_OTP_SENDER.to_owned()
}

/// Whose Gmail asked to forward, as far as the app can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ConfirmFrom {
    CollegeInbox,
    OwnOther,
    Unknown,
    NotSaid,
}

/// What Gmail's confirmation mail offers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ConfirmBy {
    Code { code: String },
    Link { link: String },
    CodeAndLink { code: String, link: String },
    Neither,
}

/// Gmail's "confirm forwarding" mail.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GmailConfirmation {
    pub confirm_by: ConfirmBy,
    pub requester: Option<String>,
    pub sent_at: i64,
    pub from: ConfirmFrom,
}

/// How far mail forwarding's setup has progressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ForwardingReadiness {
    Off,
    NeedsConfirmation,
    NeedsFilter,
    Ready,
}

/// What forwarding at a given [`ForwardingReadiness`] can be used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ForwardingUses {
    pub usable_for_autofill: bool,
    pub ready_for_sync: bool,
}

impl ForwardingReadiness {
    pub const fn uses(self) -> ForwardingUses {
        ForwardingUses {
            usable_for_autofill: !matches!(self, Self::Off),
            ready_for_sync: matches!(self, Self::NeedsFilter | Self::Ready),
        }
    }
}

/// Step of the Gmail forwarding setup flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SetupStep {
    AddAddress,
    Confirm,
    Filter,
    Rejoining,
}

/// Advisory hint shown on an active forwarding address.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ForwardingHint {
    TypedOtp { at: i64 },
}

/// This phone's mail-forwarding address and setup state.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum Forwarding {
    Off {
        sender: String,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
    },
    Waiting {
        address: String,
        sender: String,
        confirmation: Option<GmailConfirmation>,
        last_mail_at: Option<i64>,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
        step: SetupStep,
        college_mail: Option<String>,
    },
    On {
        address: String,
        sender: String,
        last_otp_at: Option<i64>,
        last_mail_at: Option<i64>,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
        hint: Option<ForwardingHint>,
        confirmation: Option<GmailConfirmation>,
        college_mail: Option<String>,
    },
}

#[cfg_attr(feature = "ffi", boltffi::data(impl))]
impl Forwarding {
    /// What forwarding is good for now (OTP auto-fill, background sync).
    pub fn uses(&self) -> ForwardingUses {
        match self {
            Self::Off { uses, .. } | Self::Waiting { uses, .. } | Self::On { uses, .. } => *uses,
        }
    }

    /// Unix seconds of the latest forwarded mail of either kind.
    pub fn last_mail_at(&self) -> Option<i64> {
        match self {
            Self::Off { .. } => None,
            Self::Waiting { last_mail_at, .. } | Self::On { last_mail_at, .. } => *last_mail_at,
        }
    }

    /// The address the sheet watches for Gmail's mail: while waiting, and not while rejoining,
    /// where the server doesn't know this phone on the address yet.
    pub fn watched_address(&self) -> Option<String> {
        match self {
            Self::Waiting { address, step, .. } if *step != SetupStep::Rejoining => {
                Some(address.clone())
            }
            _ => None,
        }
    }

    /// Whether coming back to the sheet is worth a quiet check: Gmail's mail awaited, a newer
    /// confirmation, or a typed-OTP hint shown.
    pub fn worth_quiet_check(&self) -> bool {
        match self {
            Self::On {
                hint, confirmation, ..
            } => hint.is_some() || confirmation.is_some(),
            _ => self.watched_address().is_some(),
        }
    }
}

impl Default for Forwarding {
    fn default() -> Self {
        Self::Off {
            sender: VTOP_OTP_SENDER.to_owned(),
            readiness: ForwardingReadiness::Off,
            uses: ForwardingReadiness::Off.uses(),
        }
    }
}

/// An action the student starts on mail forwarding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ForwardingOp {
    Setup,
    Check,
    MarkDone,
    Confirm,
    IgnoreConfirm,
    Dismiss,
    TurnOff,
    Delete,
}

#[cfg_attr(feature = "ffi", boltffi::data(impl))]
impl ForwardingOp {
    /// Names its flow, `forwarding.<tag>`.
    pub fn tag(&self) -> String {
        match self {
            Self::Setup => "setup",
            Self::Check => "check",
            Self::MarkDone => "done",
            Self::Confirm => "confirm",
            Self::IgnoreConfirm => "ignore",
            Self::Dismiss => "dismiss",
            Self::TurnOff => "off",
            Self::Delete => "delete",
        }
        .to_owned()
    }

    pub fn local(&self) -> bool {
        matches!(
            self,
            Self::MarkDone | Self::Confirm | Self::IgnoreConfirm | Self::Dismiss
        )
    }
}

/// The forwarding sheet's state: `status` is None before it loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ForwardingPhase {
    Idle {
        status: Option<Forwarding>,
    },
    Busy {
        op: ForwardingOp,
        status: Option<Forwarding>,
    },
}

#[cfg_attr(feature = "ffi", boltffi::data(impl))]
impl ForwardingPhase {
    pub fn status(&self) -> Option<Forwarding> {
        match self {
            Self::Idle { status } | Self::Busy { status, .. } => status.clone(),
        }
    }

    /// The student's action running, if any.
    pub fn busy(&self) -> Option<ForwardingOp> {
        match self {
            Self::Idle { .. } => None,
            Self::Busy { op, .. } => Some(*op),
        }
    }

    /// Network `op` starting; None while another runs (one at a time), and for a local one,
    /// which never marks the sheet busy.
    pub fn start(&self, op: ForwardingOp) -> Option<ForwardingPhase> {
        match self {
            Self::Idle { status } if !op.local() => Some(Self::Busy {
                op,
                status: status.clone(),
            }),
            _ => None,
        }
    }

    /// `value` read from Rust, keeping the action running.
    pub fn shown(&self, value: Forwarding) -> ForwardingPhase {
        let status = Some(value);

        match self {
            Self::Idle { .. } => Self::Idle { status },
            Self::Busy { op, .. } => Self::Busy { op: *op, status },
        }
    }

    pub fn finish(&self) -> ForwardingPhase {
        Self::Idle {
            status: self.status(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forwarding_off() -> Forwarding {
        Forwarding::Off {
            sender: VTOP_OTP_SENDER.into(),
            readiness: ForwardingReadiness::Off,
            uses: ForwardingReadiness::Off.uses(),
        }
    }

    fn forwarding_waiting(step: SetupStep) -> Forwarding {
        Forwarding::Waiting {
            address: "otp+x@vmate.aster0.dev".into(),
            sender: VTOP_OTP_SENDER.into(),
            confirmation: None,
            last_mail_at: Some(10),
            readiness: ForwardingReadiness::NeedsFilter,
            uses: ForwardingReadiness::NeedsFilter.uses(),
            step,
            college_mail: None,
        }
    }

    fn forwarding_on(
        hint: Option<ForwardingHint>,
        confirmation: Option<GmailConfirmation>,
    ) -> Forwarding {
        Forwarding::On {
            address: "otp+x@vmate.aster0.dev".into(),
            sender: VTOP_OTP_SENDER.into(),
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
    fn readiness_uses_rules() {
        assert_eq!(
            ForwardingReadiness::NeedsFilter.uses(),
            ForwardingUses {
                usable_for_autofill: true,
                ready_for_sync: true,
            }
        );
        assert_eq!(
            ForwardingReadiness::NeedsConfirmation.uses(),
            ForwardingUses {
                usable_for_autofill: true,
                ready_for_sync: false,
            }
        );
    }

    #[test]
    fn one_network_action_at_a_time_and_local_writes_never_mark_busy() {
        let idle = ForwardingPhase::Idle {
            status: Some(forwarding_waiting(SetupStep::Filter)),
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
            status: Some(forwarding_waiting(SetupStep::Filter)),
        };
        let shown = busy.shown(forwarding_off());
        assert_eq!(
            shown,
            ForwardingPhase::Busy {
                op: ForwardingOp::TurnOff,
                status: Some(forwarding_off())
            }
        );
        assert_eq!(
            shown.finish(),
            ForwardingPhase::Idle {
                status: Some(forwarding_off())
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
        assert!(forwarding_waiting(SetupStep::Filter).worth_quiet_check());
        assert!(!forwarding_waiting(SetupStep::Rejoining).worth_quiet_check());
        assert!(!forwarding_on(None, None).worth_quiet_check());
        assert!(forwarding_on(Some(ForwardingHint::TypedOtp { at: 30 }), None).worth_quiet_check());
        assert!(forwarding_on(None, Some(confirm)).worth_quiet_check());
        assert!(!forwarding_off().worth_quiet_check());
    }
}
