//! The forwarding sheet's view of the address: the last status Rust gave, and the student's
//! action running, if any. Kotlin's `MailForwarding` holds one and asks it what may run.

use super::{Forwarding, ForwardingUses, SetupStep};

/// An action the student starts on the address. A local one only writes the phone's own progress
/// file (Rust orders it with the rest), so it never waits for, or is turned away by, an action on
/// the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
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

#[uniffi::export]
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

/// The sheet's state: `status` is None before it loaded.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ForwardingPhase {
    Idle {
        status: Option<Forwarding>,
    },
    Busy {
        op: ForwardingOp,
        status: Option<Forwarding>,
    },
}

#[uniffi::export]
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

#[uniffi::export]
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

#[cfg(test)]
mod tests;
