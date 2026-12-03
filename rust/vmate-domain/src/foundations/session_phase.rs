//! Pure app session phase state machine: where the app is between launch and the shell,
//! moved only by [`next`].

/// Where the app is between start and the shell: one phase at a time, moved only by [`next`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum AppPhase {
    /// The core is starting.
    Booting,
    /// The core didn't start; `message` shows instead of the app.
    BootFailed {
        message: String,
    },
    SignedOut,
    /// Signed in: the saved semester pick is being read (after the last student's things went).
    LoadingAccount {
        user: String,
    },
    /// No semester picked; `first_time`: the setup page (`Onboarding`) follows the pick.
    PickingSemester {
        user: String,
        first_time: bool,
    },
    Onboarding {
        user: String,
    },
    Ready {
        user: String,
    },
}

/// How far this install got with the setup page after the first semester pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Setup {
    /// No semester was picked here yet: the setup page follows the first pick.
    NotYet,
    /// Picked, and the setup page is not done (the app closed on it): it opens again.
    Pending,
    Done,
}

/// What moves [`AppPhase`] on.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SessionEvent {
    BootError {
        message: String,
    },
    /// Core reported who is signed in: `user`, or nobody (`None`).
    Account {
        user: Option<String>,
    },
    /// The saved pick was read: `picked` a semester.
    AccountRead {
        picked: bool,
        setup: Setup,
    },
    /// The semester pick came or went (picked in the sheet, or forgotten).
    PickChanged {
        picked: bool,
        setup: Setup,
    },
    OnboardingDone,
}

impl AppPhase {
    /// The signed-in username, for the avatar; `None` when signed out or booting.
    pub fn user(&self) -> Option<&str> {
        match self {
            Self::Booting | Self::BootFailed { .. } | Self::SignedOut => None,
            Self::LoadingAccount { user }
            | Self::PickingSemester { user, .. }
            | Self::Onboarding { user }
            | Self::Ready { user } => Some(user.as_str()),
        }
    }

    /// Whether a student is signed in (the account may still be loading).
    pub fn signed_in(&self) -> bool {
        self.user().is_some()
    }
}

/// `phase` after `event`; an event that doesn't apply leaves `phase` unchanged.
pub fn next(phase: AppPhase, event: SessionEvent) -> AppPhase {
    match event {
        SessionEvent::BootError { message } => match phase {
            AppPhase::Booting => AppPhase::BootFailed { message },
            other => other,
        },
        SessionEvent::Account { user } => match phase {
            AppPhase::BootFailed { .. } => phase,
            _ => match user {
                None => AppPhase::SignedOut,
                Some(incoming) => {
                    // The same student (their status changed): where they are stays.
                    if phase
                        .user()
                        .is_some_and(|current| current.eq_ignore_ascii_case(&incoming))
                    {
                        phase
                    } else {
                        // Signed in, or another student over the last one: their pick is read again.
                        AppPhase::LoadingAccount { user: incoming }
                    }
                }
            },
        },
        SessionEvent::AccountRead { picked, setup } => match phase {
            AppPhase::LoadingAccount { user } => {
                if !picked {
                    AppPhase::PickingSemester {
                        user,
                        first_time: setup != Setup::Done,
                    }
                } else if setup == Setup::Pending {
                    AppPhase::Onboarding { user }
                } else {
                    AppPhase::Ready { user }
                }
            }
            other => other,
        },
        SessionEvent::PickChanged { picked, setup } => match phase {
            AppPhase::PickingSemester { user, first_time } if picked => {
                if first_time {
                    AppPhase::Onboarding { user }
                } else {
                    AppPhase::Ready { user }
                }
            }
            AppPhase::Ready { user } if !picked => AppPhase::PickingSemester {
                user,
                first_time: setup != Setup::Done,
            },
            other => other,
        },
        SessionEvent::OnboardingDone => match phase {
            AppPhase::Onboarding { user } => AppPhase::Ready { user },
            other => other,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(events: impl IntoIterator<Item = SessionEvent>) -> AppPhase {
        events.into_iter().fold(AppPhase::Booting, next)
    }

    fn out() -> SessionEvent {
        SessionEvent::Account { user: None }
    }

    fn account(user: &str) -> SessionEvent {
        SessionEvent::Account {
            user: Some(user.to_owned()),
        }
    }

    #[test]
    fn start_signed_out_then_sign_in_pick_and_onboard() {
        assert_eq!(AppPhase::SignedOut, run([out()]));
        assert_eq!(
            AppPhase::LoadingAccount {
                user: "22BCE1".into()
            },
            run([out(), account("22BCE1")])
        );
        let picking = run([
            out(),
            account("22BCE1"),
            SessionEvent::AccountRead {
                picked: false,
                setup: Setup::NotYet,
            },
        ]);
        assert_eq!(
            AppPhase::PickingSemester {
                user: "22BCE1".into(),
                first_time: true,
            },
            picking
        );
        let onboarding = next(
            picking,
            SessionEvent::PickChanged {
                picked: true,
                setup: Setup::NotYet,
            },
        );
        assert_eq!(
            AppPhase::Onboarding {
                user: "22BCE1".into()
            },
            onboarding
        );
        assert_eq!(
            AppPhase::Ready {
                user: "22BCE1".into()
            },
            next(onboarding, SessionEvent::OnboardingDone)
        );
    }

    #[test]
    fn start_signed_in_with_a_pick_goes_straight_to_the_shell() {
        assert_eq!(
            AppPhase::Ready { user: "u".into() },
            run([
                account("u"),
                SessionEvent::AccountRead {
                    picked: true,
                    setup: Setup::NotYet,
                },
            ])
        );
        // Onboarded before: the picker leads to the shell, not the setup page.
        let picking = run([
            account("u"),
            SessionEvent::AccountRead {
                picked: false,
                setup: Setup::Done,
            },
        ]);
        assert_eq!(
            AppPhase::Ready { user: "u".into() },
            next(
                picking,
                SessionEvent::PickChanged {
                    picked: true,
                    setup: Setup::Done,
                },
            )
        );
    }

    #[test]
    fn a_setup_page_left_open_opens_again_after_a_restart() {
        assert_eq!(
            AppPhase::Onboarding { user: "u".into() },
            run([
                account("u"),
                SessionEvent::AccountRead {
                    picked: true,
                    setup: Setup::Pending,
                },
            ])
        );
        assert_eq!(
            AppPhase::PickingSemester {
                user: "u".into(),
                first_time: true,
            },
            run([
                account("u"),
                SessionEvent::AccountRead {
                    picked: false,
                    setup: Setup::Pending,
                },
            ])
        );
    }

    #[test]
    fn a_forgotten_pick_opens_the_picker_again_and_sign_out_ends_any_phase() {
        let ready = run([
            account("u"),
            SessionEvent::AccountRead {
                picked: true,
                setup: Setup::Done,
            },
        ]);
        assert_eq!(
            AppPhase::PickingSemester {
                user: "u".into(),
                first_time: false,
            },
            next(
                ready.clone(),
                SessionEvent::PickChanged {
                    picked: false,
                    setup: Setup::Done,
                },
            )
        );
        for phase in [
            AppPhase::LoadingAccount { user: "u".into() },
            AppPhase::PickingSemester {
                user: "u".into(),
                first_time: true,
            },
            AppPhase::Onboarding { user: "u".into() },
            ready,
        ] {
            assert_eq!(AppPhase::SignedOut, next(phase, out()));
        }
    }

    #[test]
    fn another_student_reads_their_pick_again_and_the_same_one_stays() {
        let ready = run([
            account("u"),
            SessionEvent::AccountRead {
                picked: true,
                setup: Setup::Done,
            },
        ]);
        assert_eq!(ready, next(ready.clone(), account("U")));
        assert_eq!(
            AppPhase::LoadingAccount { user: "v".into() },
            next(ready, account("v"))
        );
        let onboarding = AppPhase::Onboarding { user: "u".into() };
        assert_eq!(onboarding, next(onboarding.clone(), account("u")));
    }

    #[test]
    fn events_that_dont_apply_change_nothing() {
        let failed = run([SessionEvent::BootError {
            message: "no core".into(),
        }]);
        assert_eq!(
            AppPhase::BootFailed {
                message: "no core".into()
            },
            failed
        );
        assert_eq!(failed, next(failed.clone(), account("u")));
        assert_eq!(failed, next(failed.clone(), out()));
        assert_eq!(
            AppPhase::SignedOut,
            run([
                out(),
                SessionEvent::AccountRead {
                    picked: true,
                    setup: Setup::Done,
                },
            ])
        );
        // The pick watch's first value, while the account is still read, waits for AccountRead.
        assert_eq!(
            AppPhase::LoadingAccount { user: "u".into() },
            run([
                account("u"),
                SessionEvent::PickChanged {
                    picked: true,
                    setup: Setup::Done,
                },
            ])
        );
        assert_eq!(
            AppPhase::Ready { user: "u".into() },
            run([
                account("u"),
                SessionEvent::AccountRead {
                    picked: true,
                    setup: Setup::Done,
                },
                SessionEvent::BootError {
                    message: "late error".into(),
                },
            ])
        );
        assert_eq!(
            AppPhase::Ready { user: "u".into() },
            next(
                AppPhase::Ready { user: "u".into() },
                SessionEvent::OnboardingDone
            )
        );
    }

    #[test]
    fn user_and_signed_in_helpers_cover_every_phase() {
        let unsigned = [
            AppPhase::Booting,
            AppPhase::BootFailed {
                message: "boom".into(),
            },
            AppPhase::SignedOut,
        ];
        for phase in unsigned {
            assert_eq!(phase.user(), None);
            assert!(!phase.signed_in());
        }

        let signed = [
            AppPhase::LoadingAccount {
                user: "22BCE1".into(),
            },
            AppPhase::PickingSemester {
                user: "22BCE1".into(),
                first_time: false,
            },
            AppPhase::Onboarding {
                user: "22BCE1".into(),
            },
            AppPhase::Ready {
                user: "22BCE1".into(),
            },
        ];
        for phase in signed {
            assert_eq!(phase.user(), Some("22BCE1"));
            assert!(phase.signed_in());
        }
    }
}
