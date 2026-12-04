//! The forwarding sheet's view of the address: the last status Rust gave, and the student's
//! action running, if any. Kotlin's `MailForwarding` holds one and asks it what may run.

use vmate_domain::contract::{Forwarding, ForwardingOp};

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

#[cfg(test)]
mod tests;
