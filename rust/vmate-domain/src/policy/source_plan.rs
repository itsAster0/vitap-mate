//! Data-source selection policy between primary VTOP and secondary VITian-AP backup.
//!
//! Pure with no I/O and no clock, mirroring [`crate::policy::route_plan`]: the caller passes
//! `now` (unix seconds).

use crate::policy::problem::CoreError;

/// Which upstream served (or is serving) a student's page data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum DataSource {
    Vtop,
    Vitian,
}

impl DataSource {
    /// Machine-readable token for structured logs.
    pub const fn log_name(self) -> &'static str {
        match self {
            Self::Vtop => "vtop",
            Self::Vitian => "vitian",
        }
    }

    /// Student-facing label.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Vtop => "VTOP",
            Self::Vitian => "VITian",
        }
    }
}

/// Per-call opt-out for the secondary VITian data source (e.g. Wrapped previous-semester fetches).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SecondaryPolicy {
    #[default]
    Allow,
    Skip,
}

/// How long VTOP is skipped as the first attempt after a VTOP outage (seconds).
pub const VTOP_OUTAGE_SKIP_S: i64 = 5 * 60;

/// Tracks VTOP outage/session state so fetches know whether to try VTOP first or go straight to
/// the VITian backup while VTOP is down or expired.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourcePlan {
    vtop_outage_until: Option<i64>,
    vtop_session_expired: bool,
    last_source: Option<(DataSource, i64)>,
    last_vitian_at: Option<i64>,
}

impl SourcePlan {
    pub const fn new() -> Self {
        Self {
            vtop_outage_until: None,
            vtop_session_expired: false,
            last_source: None,
            last_vitian_at: None,
        }
    }

    /// Whether VTOP should be attempted before falling back to VITian at `now` (unix seconds).
    pub fn should_try_vtop_first(&self, now: i64) -> bool {
        if self.vtop_session_expired {
            return false;
        }
        !self.vtop_outage_until.is_some_and(|until| now < until)
    }

    /// Records a successful VTOP read: clears outage/session-expired state and updates last source.
    pub fn on_vtop_ok(&mut self, now: i64) {
        self.vtop_session_expired = false;
        self.vtop_outage_until = None;
        self.last_source = Some((DataSource::Vtop, now));
    }

    /// Records that the VTOP session expired so subsequent fetches skip VTOP until a fresh VTOP
    /// sign-in/read succeeds.
    pub fn on_vtop_session_expired(&mut self) {
        self.vtop_session_expired = true;
    }

    /// Records a VTOP outage at `now`, skipping VTOP-first attempts for [`VTOP_OUTAGE_SKIP_S`].
    pub fn on_vtop_outage(&mut self, now: i64) {
        self.vtop_outage_until = Some(now.saturating_add(VTOP_OUTAGE_SKIP_S));
    }

    /// Records a successful VITian fallback read at `now`.
    pub fn on_vitian_ok(&mut self, now: i64) {
        self.last_source = Some((DataSource::Vitian, now));
        self.last_vitian_at = Some(now);
    }

    /// Unix seconds of the last successful VITian read, if any.
    pub const fn last_vitian_at(&self) -> Option<i64> {
        self.last_vitian_at
    }

    /// Most recent successful data source and its unix timestamp, if any.
    pub const fn last_source(&self) -> Option<(DataSource, i64)> {
        self.last_source
    }

    /// Resets all tracked state (e.g. on sign-out or account switch).
    pub fn forget(&mut self) {
        *self = Self::new();
    }
}

/// Whether `spec_name` (`vtop_proto::spec::PageSpec::name`) has a live-verified VITian mapper.
pub fn is_supported_spec(spec_name: &str) -> bool {
    matches!(
        spec_name,
        "semesters"
            | "attendance"
            | "full_attendance"
            | "timetable"
            | "marks"
            | "exam_schedule"
            | "mentor"
    )
}

/// Whether a live VTOP failure should fall back to the secondary VITian data source.
///
/// Exhaustively matches every [`CoreError`] variant so adding a new error forces an explicit
/// fallback decision.
pub fn is_fallback_eligible(error: &CoreError) -> bool {
    match error {
        // Network, VTOP availability/timeout, server/parse/session-expired errors (VtopError maps
        // server/parse/session-expired/invalid-response/captcha into CoreError::Other).
        CoreError::Offline | CoreError::VtopUnavailable { .. } | CoreError::Other { .. } => true,

        // Auth, OTP, account/consent/configuration, and server-side gating errors do not fall back.
        CoreError::InvalidCredentials
        | CoreError::OtpRequired { .. }
        | CoreError::OtpRejected { .. }
        | CoreError::NotSignedIn
        | CoreError::PasswordLocked
        | CoreError::SemesterNeeded
        | CoreError::ConsentDenied
        | CoreError::RegnoNotShared
        | CoreError::NotInvited { .. }
        | CoreError::ForwardingOff { .. }
        | CoreError::FeaturePaused { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::problem::{ForwardingOffKind, OtpRejection};
    use vtop_proto::VtopError;

    const NOW: i64 = 1_700_000_000;

    #[test]
    fn data_source_names() {
        assert_eq!(DataSource::Vtop.log_name(), "vtop");
        assert_eq!(DataSource::Vtop.display_name(), "VTOP");
        assert_eq!(DataSource::Vitian.log_name(), "vitian");
        assert_eq!(DataSource::Vitian.display_name(), "VITian");
    }

    #[test]
    fn source_plan_initial_and_vtop_ok() {
        let mut plan = SourcePlan::default();
        assert_eq!(plan, SourcePlan::new());
        assert!(plan.should_try_vtop_first(NOW));
        assert_eq!(plan.last_source(), None);
        assert_eq!(plan.last_vitian_at(), None);

        plan.on_vtop_ok(NOW);
        assert!(plan.should_try_vtop_first(NOW));
        assert_eq!(plan.last_source(), Some((DataSource::Vtop, NOW)));
        assert_eq!(plan.last_vitian_at(), None);
    }

    #[test]
    fn source_plan_session_expired_skips_vtop_until_vtop_ok() {
        let mut plan = SourcePlan::new();
        plan.on_vtop_session_expired();

        assert!(!plan.should_try_vtop_first(NOW));
        assert!(!plan.should_try_vtop_first(NOW + VTOP_OUTAGE_SKIP_S * 10));

        // A VITian read records its timestamp without clearing session_expired.
        plan.on_vitian_ok(NOW + 5);
        assert!(!plan.should_try_vtop_first(NOW + 10));
        assert_eq!(plan.last_source(), Some((DataSource::Vitian, NOW + 5)));
        assert_eq!(plan.last_vitian_at(), Some(NOW + 5));

        // A fresh VTOP success restores VTOP-first and preserves last_vitian_at.
        plan.on_vtop_ok(NOW + 20);
        assert!(plan.should_try_vtop_first(NOW + 20));
        assert_eq!(plan.last_source(), Some((DataSource::Vtop, NOW + 20)));
        assert_eq!(plan.last_vitian_at(), Some(NOW + 5));
    }

    #[test]
    fn source_plan_outage_skips_for_five_minutes_then_resumes() {
        let mut plan = SourcePlan::new();
        plan.on_vtop_outage(NOW);

        assert!(!plan.should_try_vtop_first(NOW));
        assert!(!plan.should_try_vtop_first(NOW + VTOP_OUTAGE_SKIP_S - 1));
        assert!(plan.should_try_vtop_first(NOW + VTOP_OUTAGE_SKIP_S));
        assert!(plan.should_try_vtop_first(NOW + VTOP_OUTAGE_SKIP_S + 1));

        // on_vtop_ok clears an active outage immediately.
        plan.on_vtop_outage(NOW + 1_000);
        assert!(!plan.should_try_vtop_first(NOW + 1_010));
        plan.on_vtop_ok(NOW + 1_010);
        assert!(plan.should_try_vtop_first(NOW + 1_010));
    }

    #[test]
    fn source_plan_outage_saturates_at_i64_max() {
        let mut plan = SourcePlan::new();
        plan.on_vtop_outage(i64::MAX);
        assert!(!plan.should_try_vtop_first(i64::MAX - 1));
        assert!(plan.should_try_vtop_first(i64::MAX));
    }

    #[test]
    fn source_plan_forget_resets_all_fields() {
        let mut plan = SourcePlan::new();
        plan.on_vtop_session_expired();
        plan.on_vtop_outage(NOW);
        plan.on_vitian_ok(NOW + 10);

        plan.forget();

        assert_eq!(plan, SourcePlan::default());
        assert!(plan.should_try_vtop_first(NOW));
        assert_eq!(plan.last_source(), None);
        assert_eq!(plan.last_vitian_at(), None);
    }

    #[test]
    fn is_supported_spec_matches_exact_seven_specs() {
        const SUPPORTED: [&str; 7] = [
            "semesters",
            "attendance",
            "full_attendance",
            "timetable",
            "marks",
            "exam_schedule",
            "mentor",
        ];
        const UNSUPPORTED: [&str; 14] = [
            "grades",
            "academic_calendar",
            "grade_details",
            "grade_history",
            "biometric",
            "profile",
            "general_outing",
            "weekend_outing",
            "vacation_outing",
            "course_page_courses",
            "course_page_classes",
            "course_page_detail",
            "faculty_directory",
            "faculty_detail",
        ];

        for name in SUPPORTED {
            assert!(is_supported_spec(name), "{name} should be supported");
        }
        for name in UNSUPPORTED {
            assert!(!is_supported_spec(name), "{name} should not be supported");
        }

        // Every spec in vtop-proto must be accounted for in SUPPORTED or UNSUPPORTED.
        for name in vtop_proto::spec::names() {
            assert_eq!(
                is_supported_spec(name),
                SUPPORTED.contains(&name),
                "unexpected support status for vtop-proto spec {name}"
            );
            assert!(
                SUPPORTED.contains(&name) || UNSUPPORTED.contains(&name),
                "spec {name} missing from test coverage"
            );
        }

        assert!(!is_supported_spec(""));
        assert!(!is_supported_spec("unknown"));
        assert!(!is_supported_spec("ATTENDANCE"));
    }

    #[test]
    fn is_fallback_eligible_covers_every_core_error_variant() {
        let cases: [(CoreError, bool); 14] = [
            (CoreError::Offline, true),
            (
                CoreError::VtopUnavailable {
                    reason: "502 Bad Gateway".into(),
                },
                true,
            ),
            (
                CoreError::Other {
                    reason: "parse error".into(),
                },
                true,
            ),
            (CoreError::InvalidCredentials, false),
            (
                CoreError::OtpRequired {
                    reason: "OTP sent".into(),
                    issued_at: Some(1_700_000_000),
                },
                false,
            ),
            (
                CoreError::OtpRejected {
                    kind: OtpRejection::Wrong,
                    reason: "Invalid OTP".into(),
                },
                false,
            ),
            (CoreError::NotSignedIn, false),
            (CoreError::PasswordLocked, false),
            (CoreError::SemesterNeeded, false),
            (CoreError::ConsentDenied, false),
            (CoreError::RegnoNotShared, false),
            (
                CoreError::NotInvited {
                    reason: "invite only".into(),
                },
                false,
            ),
            (
                CoreError::ForwardingOff {
                    kind: ForwardingOffKind::NotSetUp,
                    reason: "off".into(),
                },
                false,
            ),
            (
                CoreError::FeaturePaused {
                    scope: "page:attendance".into(),
                    title: "Attendance refresh paused".into(),
                    reason: "Update Vitap Mate.".into(),
                },
                false,
            ),
        ];

        for (error, expected) in cases {
            assert_eq!(
                is_fallback_eligible(&error),
                expected,
                "unexpected fallback eligibility for {error:?}"
            );
        }

        // Verify live VtopError conversions map to the expected fallback decision.
        assert!(is_fallback_eligible(&CoreError::from(
            VtopError::NetworkError
        )));
        assert!(is_fallback_eligible(&CoreError::from(
            VtopError::VtopUnavailable("timeout".into())
        )));
        assert!(is_fallback_eligible(&CoreError::from(
            VtopError::VtopServerError("500".into())
        )));
        assert!(is_fallback_eligible(&CoreError::from(
            VtopError::SessionExpired
        )));
        assert!(is_fallback_eligible(&CoreError::from(
            VtopError::ParseError("unexpected html".into())
        )));
        assert!(!is_fallback_eligible(&CoreError::from(
            VtopError::InvalidCredentials
        )));
        assert!(!is_fallback_eligible(&CoreError::from(
            VtopError::OTPRequired("sent".into(), 1_700_000_000)
        )));
        assert!(!is_fallback_eligible(&CoreError::from(
            VtopError::OtpExpired("expired".into())
        )));
    }
}
