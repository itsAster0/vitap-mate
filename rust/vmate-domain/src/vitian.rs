//! Secondary VITian-AP backup data source state and eligibility rules.

/// Connection status of the student's optional VITian-AP backup link.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum VitianStatus {
    #[default]
    Disconnected,
    AwaitingOtp {
        issued_at: u64,
        message: String,
    },
    Connected {
        linked_at: i64,
    },
    Expired {
        linked_at: i64,
    },
}

/// Shell snapshot of the opt-in VITian-AP backup data source.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct VitianBackup {
    /// Shown in Settings only when `registration_number != username` and not in demo mode.
    pub available: bool,
    /// Opt-in toggle (defaults to `false`).
    pub enabled: bool,
    pub status: VitianStatus,
    /// Unix seconds of the last fallback refresh served by VITian.
    pub last_used_at: Option<i64>,
}

impl VitianBackup {
    /// Whether VITian backup is currently eligible and ready to serve fallback reads.
    pub fn is_active(&self) -> bool {
        self.available && self.enabled && matches!(self.status, VitianStatus::Connected { .. })
    }
}

/// Whether the VITian-AP backup setting should be offered for this account.
///
/// Only available to non-demo accounts whose VTOP `username` differs from their
/// `registration_number` (case-insensitively after trimming).
pub fn vitian_available(username: &str, registration_number: Option<&str>, is_demo: bool) -> bool {
    if is_demo {
        return false;
    }
    let user = username.trim();
    let Some(reg) = registration_number.map(str::trim) else {
        return false;
    };
    !user.is_empty() && !reg.is_empty() && !reg.eq_ignore_ascii_case(user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_backup_is_unavailable_disabled_and_inactive() {
        let backup = VitianBackup::default();
        assert!(!backup.available);
        assert!(!backup.enabled);
        assert_eq!(backup.status, VitianStatus::Disconnected);
        assert_eq!(backup.last_used_at, None);
        assert!(!backup.is_active());
    }

    #[test]
    fn is_active_requires_available_enabled_and_connected() {
        let base = VitianBackup {
            available: true,
            enabled: true,
            status: VitianStatus::Connected {
                linked_at: 1_700_000_000,
            },
            last_used_at: None,
        };
        assert!(base.is_active());

        assert!(
            !VitianBackup {
                available: false,
                ..base.clone()
            }
            .is_active()
        );
        assert!(
            !VitianBackup {
                enabled: false,
                ..base.clone()
            }
            .is_active()
        );
        assert!(
            !VitianBackup {
                status: VitianStatus::Disconnected,
                ..base.clone()
            }
            .is_active()
        );
        assert!(
            !VitianBackup {
                status: VitianStatus::AwaitingOtp {
                    issued_at: 1_700_000_000,
                    message: "OTP sent".into(),
                },
                ..base.clone()
            }
            .is_active()
        );
        assert!(
            !VitianBackup {
                status: VitianStatus::Expired {
                    linked_at: 1_700_000_000
                },
                ..base
            }
            .is_active()
        );
    }

    #[test]
    fn vitian_available_enforces_demo_non_empty_and_distinct_regno() {
        // Distinct username and registration number -> available.
        assert!(vitian_available("john.doe", Some("22BCE1234"), false));
        assert!(vitian_available("  john.doe  ", Some(" 22BCE1234 "), false));

        // Same as username (including case-insensitive and whitespace-padded) -> unavailable.
        assert!(!vitian_available("22BCE1234", Some("22BCE1234"), false));
        assert!(!vitian_available("22bce1234", Some("22BCE1234"), false));
        assert!(!vitian_available(
            "  22bce1234 ",
            Some("22BCE1234\t"),
            false
        ));

        // Missing or blank registration number -> unavailable.
        assert!(!vitian_available("john.doe", None, false));
        assert!(!vitian_available("john.doe", Some(""), false));
        assert!(!vitian_available("john.doe", Some("   "), false));

        // Blank username -> unavailable.
        assert!(!vitian_available("", Some("22BCE1234"), false));
        assert!(!vitian_available("   ", Some("22BCE1234"), false));

        // Demo account -> always unavailable even when username != regno.
        assert!(!vitian_available("DEMO2026", Some("22BCE1234"), true));
    }
}
