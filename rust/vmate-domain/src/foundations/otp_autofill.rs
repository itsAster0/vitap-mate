//! Pure OTP auto-fill source selection and background-sync eligibility rules.
//!
//! One OTP auto-fill source is active at a time: the student picks mail forwarding or Gmail, and
//! only that source fills in the code. The other keeps its setup but is never read.

/// Which source supplies VTOP's emailed OTP codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum AutofillSource {
    Forwarding,
    Gmail,
}

/// Snapshot of the student's auto-fill pick and both sources' current readiness.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AutofillState {
    pub picked: Option<AutofillSource>,
    pub forwarding_usable: bool,
    pub forwarding_ready_for_sync: bool,
    pub gmail_connected: bool,
    pub gmail_needs_reconnect: bool,
}

impl AutofillState {
    /// The active pick; before the student picks one, whichever is set up (forwarding first).
    pub fn selected(&self) -> AutofillSource {
        self.picked
            .unwrap_or(if !self.forwarding_usable && self.gmail_connected {
                AutofillSource::Gmail
            } else {
                AutofillSource::Forwarding
            })
    }

    /// Whether `source` can currently supply OTP codes.
    pub fn ready(&self, source: AutofillSource) -> bool {
        match source {
            AutofillSource::Forwarding => self.forwarding_usable,
            AutofillSource::Gmail => self.gmail_connected && !self.gmail_needs_reconnect,
        }
    }

    /// The source the OTP prompt reads, or `None` when the selected source isn't set up or needs
    /// reconnecting.
    pub fn in_use(&self) -> Option<AutofillSource> {
        let source = self.selected();
        self.ready(source).then_some(source)
    }

    /// Whether background sync can be enabled: OTP auto-fill is in use, and for mail forwarding,
    /// an OTP got through or Gmail's confirmation arrived.
    pub fn background_sync_available(&self) -> bool {
        match self.in_use() {
            None => false,
            Some(AutofillSource::Forwarding) => self.forwarding_ready_for_sync,
            Some(AutofillSource::Gmail) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpicked_defaults_to_forwarding_unless_only_gmail_is_connected() {
        let none = AutofillState::default();
        assert_eq!(none.selected(), AutofillSource::Forwarding);
        assert!(!none.ready(AutofillSource::Forwarding));
        assert!(!none.ready(AutofillSource::Gmail));
        assert_eq!(none.in_use(), None);
        assert!(!none.background_sync_available());

        // Gmail connected while forwarding is off -> selects Gmail.
        let gmail_only = AutofillState {
            gmail_connected: true,
            ..AutofillState::default()
        };
        assert_eq!(gmail_only.selected(), AutofillSource::Gmail);
        assert!(gmail_only.ready(AutofillSource::Gmail));
        assert_eq!(gmail_only.in_use(), Some(AutofillSource::Gmail));
        assert!(gmail_only.background_sync_available());

        // Both set up without an explicit pick -> forwarding wins.
        let both = AutofillState {
            forwarding_usable: true,
            forwarding_ready_for_sync: true,
            gmail_connected: true,
            ..AutofillState::default()
        };
        assert_eq!(both.selected(), AutofillSource::Forwarding);
        assert_eq!(both.in_use(), Some(AutofillSource::Forwarding));
        assert!(both.background_sync_available());
    }

    #[test]
    fn explicit_pick_is_respected_and_does_not_fall_back_to_other_source() {
        let picked_gmail_unready = AutofillState {
            picked: Some(AutofillSource::Gmail),
            forwarding_usable: true,
            forwarding_ready_for_sync: true,
            gmail_connected: false,
            gmail_needs_reconnect: false,
        };
        assert_eq!(picked_gmail_unready.selected(), AutofillSource::Gmail);
        assert!(picked_gmail_unready.ready(AutofillSource::Forwarding));
        assert!(!picked_gmail_unready.ready(AutofillSource::Gmail));
        assert_eq!(picked_gmail_unready.in_use(), None);
        assert!(!picked_gmail_unready.background_sync_available());

        let picked_forwarding_off = AutofillState {
            picked: Some(AutofillSource::Forwarding),
            forwarding_usable: false,
            forwarding_ready_for_sync: false,
            gmail_connected: true,
            gmail_needs_reconnect: false,
        };
        assert_eq!(picked_forwarding_off.selected(), AutofillSource::Forwarding);
        assert!(!picked_forwarding_off.ready(AutofillSource::Forwarding));
        assert!(picked_forwarding_off.ready(AutofillSource::Gmail));
        assert_eq!(picked_forwarding_off.in_use(), None);
        assert!(!picked_forwarding_off.background_sync_available());

        let picked_gmail_ready = AutofillState {
            picked: Some(AutofillSource::Gmail),
            forwarding_usable: true,
            forwarding_ready_for_sync: false,
            gmail_connected: true,
            gmail_needs_reconnect: false,
        };
        assert_eq!(picked_gmail_ready.selected(), AutofillSource::Gmail);
        assert_eq!(picked_gmail_ready.in_use(), Some(AutofillSource::Gmail));
        assert!(picked_gmail_ready.background_sync_available());
    }

    #[test]
    fn gmail_needs_reconnect_stays_selected_but_is_not_ready_or_in_use() {
        let stale_gmail = AutofillState {
            picked: None,
            forwarding_usable: false,
            forwarding_ready_for_sync: false,
            gmail_connected: true,
            gmail_needs_reconnect: true,
        };
        assert_eq!(stale_gmail.selected(), AutofillSource::Gmail);
        assert!(!stale_gmail.ready(AutofillSource::Gmail));
        assert_eq!(stale_gmail.in_use(), None);
        assert!(!stale_gmail.background_sync_available());

        // Reconnect flag alone when disconnected is also never ready.
        let disconnected_reconnect = AutofillState {
            picked: Some(AutofillSource::Gmail),
            gmail_connected: false,
            gmail_needs_reconnect: true,
            ..AutofillState::default()
        };
        assert!(!disconnected_reconnect.ready(AutofillSource::Gmail));
        assert_eq!(disconnected_reconnect.in_use(), None);
    }

    #[test]
    fn forwarding_needs_ready_for_sync_to_allow_background_sync() {
        let waiting_confirmation = AutofillState {
            picked: Some(AutofillSource::Forwarding),
            forwarding_usable: true,
            forwarding_ready_for_sync: false,
            gmail_connected: true,
            gmail_needs_reconnect: false,
        };
        assert_eq!(
            waiting_confirmation.in_use(),
            Some(AutofillSource::Forwarding)
        );
        assert!(!waiting_confirmation.background_sync_available());

        let confirmed = AutofillState {
            forwarding_ready_for_sync: true,
            ..waiting_confirmation
        };
        assert_eq!(confirmed.in_use(), Some(AutofillSource::Forwarding));
        assert!(confirmed.background_sync_available());
    }
}
