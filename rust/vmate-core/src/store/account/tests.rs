use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::Shared;
use vmate_domain::policy::problem::CoreError;

/// Reverses the text behind a tag; `open` fails for another phone's tag, and both fail
/// while the Keystore is `down`.
struct Fake {
    tag: &'static str,
    down: AtomicBool,
}

impl Fake {
    fn new(tag: &'static str) -> Arc<Self> {
        Arc::new(Self {
            tag,
            down: AtomicBool::new(false),
        })
    }

    fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }
}

impl PasswordCipher for Fake {
    fn seal(&self, plain: String) -> Sealing {
        if self.down.load(Ordering::SeqCst) {
            return Sealing::Unavailable;
        }
        Sealing::Sealed {
            sealed: format!("{}:{}", self.tag, plain.chars().rev().collect::<String>()),
        }
    }
    fn open(&self, sealed: String) -> Opening {
        if self.down.load(Ordering::SeqCst) {
            return Opening::Unavailable;
        }
        match sealed
            .strip_prefix(self.tag)
            .and_then(|rest| rest.strip_prefix(':'))
        {
            Some(text) => Opening::Opened {
                plain: text.chars().rev().collect(),
            },
            None => Opening::WrongKey,
        }
    }
}

fn dir(name: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("vmate-core-account-{name}-{}", std::process::id()));
    // A leftover from an earlier run, if any.
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn shared(cipher: &Arc<Fake>) -> Shared {
    Shared {
        cipher: Some(cipher.clone() as Arc<dyn PasswordCipher>),
        ..Shared::default()
    }
}

fn core(name: &str, cipher: &Arc<Fake>) -> Core {
    Core::for_test_on(dir(name), shared(cipher))
}

/// [`Core::open`] on `dir`, as the app starts.
fn open(dir: &std::path::Path, cipher: &Arc<Fake>) -> Arc<Core> {
    Core::open(
        "f".into(),
        dir.to_string_lossy().into(),
        crate::tests::shared_cache(),
        shared(cipher),
    )
    .unwrap()
}

fn file(core: &Core) -> String {
    fs::read_to_string(core.at(ACCOUNT)).unwrap()
}

fn account(password: &str) -> Account {
    Account {
        username: "22BCE0001".into(),
        password: password.into(),
        registration_number: Some("22BCE0001".into()),
    }
}

/// The status in the shell, as it changes ([`Core::watch_account`] follows it).
struct Heard {
    shell: Arc<crate::shell::ShellHub>,
    last: Mutex<Option<AccountStatus>>,
}

impl Heard {
    fn watch(core: &Core) -> Self {
        core.watch_account();
        Self {
            shell: core.events.shell.clone(),
            last: Mutex::default(),
        }
    }

    /// The status when it changed since the last take.
    fn take(&self) -> Vec<AccountStatus> {
        let now = self.shell.view().account.clone();
        let mut last = self.last.lock().unwrap();
        if last.as_ref() == Some(&now) {
            return Vec::new();
        }
        *last = Some(now.clone());
        vec![now]
    }
}

/// 22BCE0001 signed in, as `standing`.
fn signed_in(standing: Standing) -> AccountStatus {
    AccountStatus::SignedIn {
        username: "22BCE0001".into(),
        standing,
    }
}

const PHONE: Standing = Standing::PasswordRejected {
    by: RejectedBy::Phone,
};
const SERVER: Standing = Standing::PasswordRejected {
    by: RejectedBy::Server,
};

#[tokio::test]
async fn the_status_is_heard_on_each_change_and_survives_a_restart() {
    let cipher = Fake::new("phone-a");
    let dir = dir("status");
    let core = open(&dir, &cipher);
    let heard = Heard::watch(&core);
    assert_eq!(heard.take(), [AccountStatus::SignedOut]);
    // Signed out, the server's push has nothing to flag.
    core.password_rejected_on_server("f".into());
    assert!(heard.take().is_empty());

    let session = crate::Session::new(account("pw-1"), &core.shared).unwrap();
    core.write_account(&session.account, false);
    core.install(session);
    assert_eq!(heard.take(), [signed_in(Standing::Good)]);
    core.password_rejected_on_server("f".into());
    assert_eq!(heard.take(), [signed_in(SERVER)]);
    // Written again (a sign-in saving the registration number): the server's flag stays.
    core.write_account(&account("pw-1"), false);
    assert!(heard.take().is_empty());
    drop(core);

    // As after the process died: read back from account.json.
    let core = open(&dir, &cipher);
    assert_eq!(core.account_status(), signed_in(SERVER));
    core.write_account(&account("pw-1"), true);
    assert_eq!(
        core.account_status(),
        signed_in(PHONE),
        "this phone's first"
    );
    assert!(
        !core.current().unwrap().read().await.is_password_rejected(),
        "the open session went on as it was"
    );
    let core = open(&dir, &cipher);
    assert!(
        core.current().unwrap().read().await.is_password_rejected(),
        "a restored session doesn't sign in with a rejected password"
    );
    core.set_server_rejected(false);
    core.write_account(&account("pw-2"), false);
    assert_eq!(core.account_status(), signed_in(Standing::Good));
    core.sign_out_here("f");
    assert_eq!(core.account_status(), AccountStatus::SignedOut);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_sign_in_counts_once_its_account_is_saved() {
    let core = core("status-pending", &Fake::new("phone-a"));
    let heard = Heard::watch(&core);
    assert_eq!(heard.take(), [AccountStatus::SignedOut]);
    // Waiting for its first OTP: the login screen stays.
    let slot = core.install(crate::Session::new(account("pw-1"), &core.shared).unwrap());
    assert!(heard.take().is_empty());
    core.save(&slot, &*slot.read().await);
    assert_eq!(heard.take(), [signed_in(Standing::Good)]);

    // Another student's sign-in waiting for its OTP: the phone is still the last one's.
    let other = Account {
        username: "22BCE0002".into(),
        ..account("pw-2")
    };
    let slot = core.install(crate::Session::new(other, &core.shared).unwrap());
    assert!(heard.take().is_empty());
    assert_eq!(core.account_status(), signed_in(Standing::Good));
    core.save(&slot, &*slot.read().await);
    assert_eq!(
        heard.take(),
        [AccountStatus::SignedIn {
            username: "22BCE0002".into(),
            standing: Standing::Good,
        }]
    );
    core.sign_out_here("f");
    assert_eq!(heard.take(), [AccountStatus::SignedOut]);
    let _ = fs::remove_dir_all(&core.dir);
}

/// Signs `core` out on another thread when asked to seal, as a sign-out landing in the
/// middle of a save does; seals like [`Fake`].
struct SignOutWhileSealing {
    core: Mutex<Option<std::sync::Weak<Core>>>,
    signing_out: Mutex<Option<std::thread::JoinHandle<()>>>,
    past_install: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl PasswordCipher for SignOutWhileSealing {
    fn seal(&self, plain: String) -> Sealing {
        let core = self
            .core
            .lock()
            .unwrap()
            .take()
            .and_then(|core| core.upgrade());
        if let Some(core) = core {
            *self.signing_out.lock().unwrap() =
                Some(std::thread::spawn(move || core.sign_out_here("sign_out")));
            // The sign-out has dropped the session (its status heard) before the save goes
            // on to write.
            let past = self.past_install.lock().unwrap().take();
            if let Some(past) = past {
                past.recv().unwrap();
            }
        }
        Sealing::Sealed { sealed: plain }
    }
    fn open(&self, sealed: String) -> Opening {
        Opening::Opened { plain: sealed }
    }
}

/// Tells `to` once it hears the student signed out.
struct HearsSignOut(Mutex<std::sync::mpsc::Sender<()>>);

impl crate::shell::ShellListener for HearsSignOut {
    fn on_shell(&self, view: crate::shell::ShellView) {
        if view.account == AccountStatus::SignedOut {
            // The test may have stopped listening; nothing else waits on it.
            let _ = self.0.lock().unwrap().send(());
        }
    }
}

#[tokio::test]
async fn a_sign_out_during_a_save_still_ends_signed_out_on_disk() {
    let dir = dir("save-race");
    let (told, past) = std::sync::mpsc::channel();
    let cipher = Arc::new(SignOutWhileSealing {
        core: Mutex::new(None),
        signing_out: Mutex::new(None),
        past_install: Mutex::new(Some(past)),
    });
    let core = Core::for_test_on(
        &dir,
        Shared {
            cipher: Some(cipher.clone() as Arc<dyn PasswordCipher>),
            ..Shared::default()
        },
    )
    .into_arc();
    let session = crate::Session::new(account("pw-1"), &core.shared).unwrap();
    let slot = core.install(session);
    core.watch_account();
    core.watch_shell_for_test(Arc::new(HearsSignOut(Mutex::new(told))));
    *cipher.core.lock().unwrap() = Some(Arc::downgrade(&core));

    core.save(&slot, &*slot.read().await);
    let signing_out = cipher.signing_out.lock().unwrap().take().unwrap();
    signing_out.join().unwrap();
    assert!(!core.at(ACCOUNT).exists(), "the account came back");
    assert!(!core.at(crate::SESSION).exists(), "the session came back");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn another_student_starts_without_the_last_ones_rejections() {
    let core = core("status-other", &Fake::new("phone-a"));
    core.write_account(&account("pw-1"), true);
    core.set_server_rejected(true);
    let other = Account {
        username: "22BCE0002".into(),
        ..account("pw-2")
    };
    core.write_account(&other, false);
    assert_eq!(
        file(&core),
        r#"{"username":"22BCE0002","registration_number":"22BCE0001","sealed":"phone-a:2-wp"}"#
    );
    let _ = fs::remove_dir_all(&core.dir);
}

#[test]
fn a_file_from_before_the_flags_reads_as_not_rejected() {
    let core = core("status-old", &Fake::new("phone-a"));
    fs::write(
        core.at(ACCOUNT),
        r#"{"username":"22BCE0001","sealed":"phone-a:1-wp"}"#,
    )
    .unwrap();
    let saved = core.read_account().unwrap();
    assert!(!saved.rejected && saved.password() == Some("pw-1"));
    core.set_server_rejected(true);
    assert_eq!(
        file(&core),
        r#"{"username":"22BCE0001","server_rejected":true,"sealed":"phone-a:1-wp"}"#
    );
    let _ = fs::remove_dir_all(&core.dir);
}

const PLAIN: &str = r#"{"username":"22BCE0001","password":"pw-secret-1","rejected":true}"#;

#[test]
fn a_plain_password_is_sealed_when_the_core_opens_and_reads_only_read() {
    let cipher = Fake::new("phone-a");
    let dir = dir("migrate");
    fs::write(dir.join(ACCOUNT), PLAIN).unwrap();
    // A read never writes: the upgrade is the core's, once, under the account lock.
    let reader = Core::for_test_on(&dir, shared(&cipher));
    let saved = reader.read_account().unwrap();
    assert!(saved.password() == Some("pw-secret-1") && saved.rejected);
    assert_eq!(file(&reader), PLAIN);

    let core = open(&dir, &cipher);
    let saved = file(&core);
    assert!(
        !saved.contains("pw-secret-1") && !saved.contains("\"password\""),
        "{saved}"
    );
    assert!(saved.contains("1-terces-wp"), "{saved}");
    assert_eq!(core.read_account().unwrap().password(), Some("pw-secret-1"));
    assert!(core.current().is_ok());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_seal_keeps_the_plain_password_for_the_next_start() {
    let cipher = Fake::new("phone-a");
    cipher.set_down(true);
    let dir = dir("migrate-down");
    fs::write(dir.join(ACCOUNT), PLAIN).unwrap();
    let core = open(&dir, &cipher);
    assert_eq!(file(&core), PLAIN);
    assert!(core.current().is_ok(), "signed in on the plain password");
    drop(core);

    cipher.set_down(false);
    let core = open(&dir, &cipher);
    assert!(file(&core).contains("\"sealed\":\"phone-a:1-terces-wp\""));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rewriting_a_plain_password_while_the_keystore_fails_keeps_it() {
    let cipher = Fake::new("phone-a");
    cipher.set_down(true);
    let dir = dir("plain-down");
    fs::write(dir.join(ACCOUNT), PLAIN).unwrap();
    let core = open(&dir, &cipher);
    // As a sign-in on the plain password saves the registration number.
    let mut same = account("pw-secret-1");
    same.registration_number = None;
    core.write_account(&same, false);
    assert_eq!(
        file(&core),
        r#"{"username":"22BCE0001","password":"pw-secret-1"}"#,
        "kept as it was, for the next start to seal"
    );
    // Another password the Keystore can't take is still not saved in plain text.
    core.write_account(&account("pw-2"), false);
    assert!(!file(&core).contains("pw-2") && !file(&core).contains("password"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn writing_the_same_password_while_the_keystore_fails_keeps_it() {
    let cipher = Fake::new("phone-a");
    let core = core("rewrite-down", &cipher);
    core.write_account(&account("pw-1"), false);
    let sealed = file(&core);
    cipher.set_down(true);
    // As a rejected password is flagged, or the registration number saved.
    core.write_account(&account("pw-1"), true);
    assert_eq!(
        file(&core),
        sealed.replace(
            "\"username\":\"22BCE0001\",",
            "\"username\":\"22BCE0001\",\"rejected\":true,"
        )
    );
    // A new password the Keystore can't take isn't saved in plain text.
    core.write_account(&account("pw-2"), false);
    assert!(!file(&core).contains("pw-2") && !file(&core).contains("sealed"));
    let _ = fs::remove_dir_all(&core.dir);
}

#[test]
fn a_keystore_that_fails_at_start_keeps_the_student_signed_in() {
    let cipher = Fake::new("phone-a");
    let first = core("locked", &cipher);
    first.write_account(&account("pw-1"), false);
    cipher.set_down(true);
    let core = open(&first.dir, &cipher);
    assert_eq!(
        core.signed_in_user("f".into()).as_deref(),
        Some("22BCE0001")
    );
    assert_eq!(core.saved_password("f".into()), None);
    assert!(matches!(core.current(), Err(CoreError::PasswordLocked)));
    assert!(file(&core).contains("sealed"), "the password stays saved");

    cipher.set_down(false);
    assert!(core.current().is_ok(), "opened on a later try");
    assert_eq!(core.saved_password("f".into()).as_deref(), Some("pw-1"));
    let _ = fs::remove_dir_all(&first.dir);
}

#[test]
fn a_locked_password_that_turns_out_gone_is_heard_as_signed_out() {
    let cipher = Fake::new("phone-a");
    let first = core("locked-gone", &cipher);
    first.write_account(&account("pw-1"), false);
    cipher.set_down(true);
    let core = open(&first.dir, &cipher);
    let heard = Heard::watch(&core);
    assert_eq!(
        heard.take(),
        [signed_in(Standing::Good)],
        "while it waits on the Keystore"
    );
    // Opened again on the next call, it is another phone's after all.
    fs::write(
        core.at(ACCOUNT),
        r#"{"username":"22BCE0001","sealed":"phone-b:1-wp"}"#,
    )
    .unwrap();
    cipher.set_down(false);
    assert!(matches!(core.current(), Err(CoreError::NotSignedIn)));
    assert_eq!(heard.take(), [AccountStatus::SignedOut]);
    let _ = fs::remove_dir_all(&first.dir);
}

#[test]
fn another_phones_copy_has_no_password_and_signs_in_nobody() {
    let first = core("restore-a", &Fake::new("phone-a"));
    first.write_account(&account("pw-secret-1"), false);
    // As a backup restores it on a new phone, whose Keystore has another key.
    let other = Fake::new("phone-b");
    let second = core("restore-b", &other);
    fs::write(second.at(ACCOUNT), file(&first)).unwrap();

    let account = second.read_account().unwrap();
    assert!(matches!(account.password, SavedPassword::Gone));
    assert_eq!(account.registration_number.as_deref(), Some("22BCE0001"));
    let opened = open(&second.dir, &other);
    assert_eq!(opened.signed_in_user("f".into()), None);
    assert!(matches!(opened.current(), Err(CoreError::NotSignedIn)));
    let _ = fs::remove_dir_all(&first.dir);
    let _ = fs::remove_dir_all(&second.dir);
}

#[test]
fn the_stored_form_roundtrips_and_an_empty_password_is_none() {
    let core = core("stored", &Fake::new("phone-a"));
    core.write_account(&account("pw-1"), true);
    assert_eq!(
        file(&core),
        r#"{"username":"22BCE0001","rejected":true,"registration_number":"22BCE0001","sealed":"phone-a:1-wp"}"#
    );
    let saved = core.read_account().unwrap();
    assert!(saved.rejected && saved.password() == Some("pw-1"));
    // A plain file with an empty password (never sealed) has none, and isn't rewritten.
    let plain = r#"{"username":"22BCE0001","password":""}"#;
    fs::write(core.at(ACCOUNT), plain).unwrap();
    assert!(core.read_account().unwrap().usable().is_none());
    core.upgrade_account();
    assert_eq!(file(&core), plain);
    let _ = fs::remove_dir_all(&core.dir);
}

#[tokio::test]
async fn a_regno_vtop_gives_is_saved_with_the_account() {
    let dir = std::env::temp_dir().join(format!("vmate-core-keep-regno-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // Signed in, VTOP's regno known to the session, an account saved without one.
    let core = crate::test_edge::signed_in(&dir, "http://127.0.0.1:9".into());
    let account = Account {
        username: "22BCE0001".into(),
        password: "pw".into(),
        registration_number: None,
    };
    core.write_account(&account, false);
    assert_eq!(core.saved_regno(), None);
    let slot = core.current().unwrap();
    core.keep_regno(&slot).await;
    assert_eq!(core.saved_regno().as_deref(), Some("22BCE0001"));
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_restore_saves_the_regno_the_saved_session_has() {
    let core = core("restore-regno", &Fake::new("phone-a"));
    let account = Account {
        username: "STUDENT314".into(),
        password: "pw".into(),
        registration_number: None,
    };
    let session = |username: &str| {
        serde_json::json!({
            "username": username, "saved_at_epoch_ms": 0, "cookies": null,
            "csrf_token": null, "registration_number": "22BCE0001",
        })
    };
    // Restored and installed the way `Core::new` does; the regno is saved by the first
    // `keep_regno`, never while the slot's lock is held.
    let restore = || {
        let signed = core.restore_saved().unwrap();
        *core.slot.lock().unwrap() = signed;
        assert_eq!(core.saved_regno(), None);
        core.current().unwrap()
    };
    core.write_account(&account, false);
    fs::write(core.at(crate::SESSION), session("student314").to_string()).unwrap();
    let slot = restore();
    core.keep_regno(&slot).await;
    assert_eq!(core.saved_regno().as_deref(), Some("22BCE0001"));
    let _ = fs::remove_dir_all(&core.dir);
}
