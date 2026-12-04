use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use super::*;
use vmate_domain::activity::ActivityRun;
use vmate_domain::policy::settings_rows::{SettingChange, ThemeMode};
use vmate_domain::policy::sync_health::{PauseReason, SyncHealth};
use vmate_domain::shell::OtpChallenge;

/// Sends each view's version; the first call waits for `gate` (when given) or panics (`panics`).
struct Heard {
    versions: Mutex<Sender<u64>>,
    gate: Mutex<Option<Receiver<()>>>,
    panics: AtomicBool,
}

impl ShellListener for Heard {
    fn on_shell(&self, view: ShellView) {
        let gate = self.gate.lock().unwrap().take();
        self.versions.lock().unwrap().send(view.version).unwrap();
        if let Some(gate) = gate {
            gate.recv().unwrap();
        }
        assert!(!self.panics.swap(false, Ordering::SeqCst), "the app threw");
    }
}

fn heard(gate: Option<Receiver<()>>, panics: bool) -> (Arc<Heard>, Receiver<u64>) {
    let (versions, heard) = channel();
    let listener = Heard {
        versions: Mutex::new(versions),
        gate: Mutex::new(gate),
        panics: AtomicBool::new(panics),
    };
    (Arc::new(listener), heard)
}

/// A core of its own, so no other test's settings reach its shell.
fn core(name: &str) -> Core {
    let dir = std::env::temp_dir().join(format!("vmate-core-shell-{name}-{}", std::process::id()));
    Core::for_test(dir)
}

#[test]
fn only_a_change_bumps_the_version() {
    let hub = ShellHub::default();
    hub.update(|view| view.unseen_changes = 3);
    assert_eq!((hub.view().version, hub.view().unseen_changes), (1, 3));
    hub.update(|view| view.unseen_changes = 3);
    hub.update(|view| view.version = 9);
    assert_eq!(hub.view().version, 1, "nothing changed");
}

#[test]
fn a_slow_listener_skips_to_the_latest_view_and_never_goes_back() {
    let core = core("slow");
    let start = core.events.shell.view().version;
    let (release, gate) = channel();
    let (listener, versions) = heard(Some(gate), false);
    let _watch = core.watch_shell(listener);
    assert_eq!(versions.recv().unwrap(), start, "the view now, at once");
    // Three changes while the listener is busy with the first view.
    for count in 1..=3 {
        core.events.shell.update(|view| view.unseen_changes = count);
    }
    release.send(()).unwrap();
    assert_eq!(versions.recv().unwrap(), start + 3, "only the latest");
    core.events.shell.update(|view| view.unseen_changes = 4);
    assert_eq!(versions.recv().unwrap(), start + 4);
}

#[test]
fn a_listener_that_throws_keeps_its_watch() {
    let core = core("throws");
    let (listener, versions) = heard(None, true);
    let _watch = core.watch_shell(listener);
    let first = versions.recv().unwrap();
    core.events.shell.update(|view| view.unseen_changes += 1);
    assert_eq!(versions.recv().unwrap(), first + 1);
    assert!(core.events.shell.watching());
}

#[test]
fn each_change_reaches_the_view() {
    let core = core("changes");
    let view = || core.events.shell.view();
    core.settings.set(SettingChange::ThemeMode {
        value: ThemeMode::Dark,
    });
    assert_eq!(view().settings.theme_mode, ThemeMode::Dark);

    core.set_sync_health(
        "f".into(),
        SyncHealth::Paused {
            reason: PauseReason::NoCode,
        },
    );
    assert_eq!(view().sync_paused, Some(PauseReason::NoCode.text()));
    core.set_sync_health("f".into(), SyncHealth::Active { otp_misses: 0 });
    assert_eq!(view().sync_paused, None);

    let run = core.track_start("f".into(), "Refreshing calendar".into());
    assert!(matches!(view().activity[..], [ref entry] if entry.run == ActivityRun::Running));
    core.track_end("f".into(), run, vmate_domain::activity::TrackEnd::Done);
    assert!(!matches!(view().activity[0].run, ActivityRun::Running));

    let challenge = OtpChallenge {
        id: 1,
        message: "Additional verification is required.".into(),
        issued_at: 7,
    };
    (core.events.shell.otp_listener())(Some(challenge.clone()));
    assert_eq!(view().otp, Some(challenge));

    let doc = Doc {
        id: "doc-1".into(),
        name: "Syllabus".into(),
        file: "syllabus.pdf".into(),
        uri: Some("content://downloads/1".into()),
        kind: vmate_domain::foundations::docs::DocKind::Pdf,
        size: 1234,
        source: "import".into(),
        added_at: 100,
        last_opened_at: None,
        as_mess_menu: false,
        page: 0,
        zoom: 1.0,
    };
    core.doc_add("f".into(), doc.clone());
    assert_eq!(view().docs, vec![doc]);
    core.doc_remove("f".into(), "doc-1".into());
    assert!(view().docs.is_empty());

    let gmail = GmailAccount {
        email: "student@vitapstudent.ac.in".into(),
        client: vmate_domain::gmail::GmailClient {
            id: "cid".into(),
            secret: None,
            project: "proj".into(),
        },
        refresh_token: "tok".into(),
        delete_after_reading: true,
        grant_ends_at_ms: 0,
        ended: false,
        needs_reconnect: false,
        days_left: None,
    };
    core.events.shell.set_gmail(Some(gmail.clone()));
    assert_eq!(view().gmail, Some(gmail));
    futures_lite::future::block_on(core.gmail_disconnect("f".into()));
    assert_eq!(view().gmail, None);

    assert!(matches!(view().forwarding, Forwarding::Off { .. }));
}
