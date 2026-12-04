use std::fs;
use std::sync::{Arc, Mutex};

use crate::events::AppEvents;
use crate::host::{PlatformCleanup, SystemPort};
use crate::remote::consent::ConsentAsk;
use crate::{Core, Shared};
use vmate_domain::contract::{ActivityEntry, ProofConnectivity, SemesterState};
use vmate_domain::foundations::session_phase::AppPhase;
use vmate_domain::pages::records::Semesters;
use vmate_domain::policy::handover_board::HandoverStatus;
use vmate_domain::policy::page_state::PageActivity;
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::settings_rows::SettingChange;
use vmate_domain::policy::sync_health::SyncHealth;

/// What the app was told: each phase, and each cleanup asked of the platform.
#[derive(Default)]
struct Told {
    phases: Mutex<Vec<AppPhase>>,
    cleanups: Mutex<Vec<PlatformCleanup>>,
}

impl AppEvents for Told {
    fn on_background_problem(&self, _problem: Problem) {}
    fn on_activity(&self, _entries: Vec<ActivityEntry>) {}
    fn on_consent(&self, _ask: ConsentAsk) {}
    fn on_handover_status(&self, _flow: String, _request_id: String, _status: HandoverStatus) {}
    fn is_flow_unattended(&self, _flow: String) -> bool {
        false
    }
    fn on_semesters(&self, _state: SemesterState) {}
    fn on_sync_health(&self, _health: SyncHealth, _paused: Option<String>) {}
    fn on_fetch_all(&self, _running: bool) {}
    fn on_unseen_changes(&self, _count: u32) {}
    fn on_phase(&self, phase: AppPhase) {
        self.phases.lock().unwrap().push(phase);
    }
}

impl SystemPort for Told {
    fn open_url(&self, _url: String) {}
    fn connectivity(&self) -> ProofConnectivity {
        // No proof in tests: it would ask the server.
        ProofConnectivity {
            unmetered: false,
            validated: false,
            cellular: false,
        }
    }
    fn trust_roots(&self) -> Vec<Vec<u8>> {
        Vec::new()
    }
    fn on_platform_cleanup(&self, kind: PlatformCleanup) {
        self.cleanups.lock().unwrap().push(kind);
    }
}

fn core(name: &str) -> (Arc<Core>, Arc<Told>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("vtop-ffi-teardown-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let told = Arc::new(Told::default());
    let core = Arc::new(Core::for_test_on(
        &dir,
        Shared {
            system: Some(told.clone()),
            ..Shared::default()
        },
    ));
    core.set_events(told.clone());
    (core, told, dir)
}

fn user(user: &str) -> String {
    user.to_owned()
}

#[test]
fn a_first_sign_in_picks_onboards_and_signing_out_ends_it() {
    let (core, told, dir) = core("phase");
    smol::block_on(core.clone().on_account(Some(user("22BCE1"))));
    let picking = AppPhase::PickingSemester {
        user: user("22BCE1"),
        first_time: true,
    };
    assert_eq!(core.settings().student.as_deref(), Some("22BCE1"));
    let ready = |selected: Option<&str>| SemesterState::Ready {
        semesters: Semesters {
            items: Vec::new(),
            selected: selected.map(str::to_owned),
            updated_at: 0,
        },
        activity: PageActivity::Idle,
    };
    core.pick_changed(&ready(Some("s1")));
    assert!(core.settings().onboarding_pending);
    core.onboarding_done("f".into());
    let s = core.settings();
    assert_eq!((s.onboarded, s.onboarding_pending), (true, false));
    // A forgotten pick opens the picker again, not the setup page.
    core.pick_changed(&ready(None));
    smol::block_on(core.clone().on_account(None));
    assert_eq!(
        *told.phases.lock().unwrap(),
        [
            AppPhase::Booting,
            AppPhase::LoadingAccount {
                user: user("22BCE1")
            },
            picking,
            AppPhase::Onboarding {
                user: user("22BCE1")
            },
            AppPhase::Ready {
                user: user("22BCE1")
            },
            AppPhase::PickingSemester {
                user: user("22BCE1"),
                first_time: false,
            },
            AppPhase::SignedOut,
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn another_student_loses_the_last_ones_photo_and_setup() {
    let (core, told, dir) = core("switch");
    assert!(!core.is_another_student("22BCE0001"));
    let photo = dir.join("avatar.jpg");
    fs::write(&photo, b"jpg").unwrap();
    core.settings.set(SettingChange::Student {
        value: Some("22bce0001".into()),
    });
    core.settings.set(SettingChange::AvatarPath {
        value: Some(photo.to_string_lossy().into_owned()),
    });
    assert!(!core.is_another_student("22BCE0001"));
    assert!(core.is_another_student("22BCE0002"));
    // The same student again keeps it all.
    smol::block_on(core.clone().on_account(Some(user("22BCE0001"))));
    assert!(photo.exists());
    smol::block_on(core.clone().on_account(Some(user("22BCE0002"))));
    assert!(!photo.exists());
    let s = core.settings();
    assert_eq!(
        (s.student.as_deref(), s.avatar_path),
        (Some("22BCE0002"), None)
    );
    let cleanups = told.cleanups.lock().unwrap().clone();
    let forgot: Vec<_> = cleanups
        .into_iter()
        .filter(|kind| *kind != PlatformCleanup::MailSourcesChanged)
        .collect();
    assert_eq!(
        forgot,
        [
            PlatformCleanup::StudentForgotten,
            PlatformCleanup::RescheduleBackgroundSync,
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}
