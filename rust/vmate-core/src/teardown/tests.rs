use std::fs;
use std::sync::{Arc, Mutex};

use crate::host::{PlatformCleanup, SystemPort};
use crate::{Core, Shared};
use vmate_domain::account::SemesterState;
use vmate_domain::foundations::session_phase::{AppPhase, Setup};
use vmate_domain::policy::page_state::PageActivity;
use vmate_domain::policy::settings_rows::SettingChange;
use vmate_domain::server::ProofConnectivity;
use vtop_analytics::records::Semesters;

/// Each cleanup asked of the platform.
#[derive(Default)]
struct Told {
    cleanups: Mutex<Vec<PlatformCleanup>>,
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
    fn factory_pack(&self) -> Option<Vec<u8>> {
        Some(crate::script::test_factory_pack().to_vec())
    }

    fn on_platform_cleanup(&self, kind: PlatformCleanup) {
        self.cleanups.lock().unwrap().push(kind);
    }
}

fn core(name: &str) -> (Arc<Core>, Arc<Told>, std::path::PathBuf) {
    let dir =
        std::env::temp_dir().join(format!("vmate-core-teardown-{name}-{}", std::process::id()));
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
    (core, told, dir)
}

fn user(user: &str) -> String {
    user.to_owned()
}

#[test]
fn a_first_sign_in_picks_onboards_and_signing_out_ends_it() {
    let (core, _told, dir) = core("phase");
    let phase = || core.events.shell.view().phase.clone();
    assert_eq!(phase(), AppPhase::Booting);
    futures_lite::future::block_on(core.clone().on_account(Some(user("22BCE1"))));
    assert_eq!(
        phase(),
        AppPhase::PickingSemester {
            user: user("22BCE1"),
            first_time: true,
        }
    );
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
    assert_eq!(core.settings().setup, Setup::Pending);
    assert_eq!(
        phase(),
        AppPhase::Onboarding {
            user: user("22BCE1")
        }
    );
    core.onboarding_done("f".into());
    assert_eq!(core.settings().setup, Setup::Done);
    assert_eq!(
        phase(),
        AppPhase::Ready {
            user: user("22BCE1")
        }
    );
    // A forgotten pick opens the picker again, not the setup page.
    core.pick_changed(&ready(None));
    assert_eq!(
        phase(),
        AppPhase::PickingSemester {
            user: user("22BCE1"),
            first_time: false,
        }
    );
    futures_lite::future::block_on(core.clone().on_account(None));
    assert_eq!(phase(), AppPhase::SignedOut);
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
    futures_lite::future::block_on(core.clone().on_account(Some(user("22BCE0001"))));
    assert!(photo.exists());
    futures_lite::future::block_on(core.clone().on_account(Some(user("22BCE0002"))));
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
