//! `account.json`: the saved sign-in, its password sealed by [`PasswordCipher`] (an Android
//! Keystore key) so the file holds only ciphertext. A file from before the cipher (the password
//! in plain text) is sealed and written back once, when the core opens ([`Core::upgrade_account`]).
//! The key never leaves the phone, nor survives an uninstall: a copy restored on another phone (or
//! after a reinstall) can't be opened, so its password is gone and the student types it again. A
//! Keystore that fails for a moment is not that: the password stays on disk and is opened again
//! on the next use. Neither the password nor the sealed text is ever logged.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::{ACCOUNT, Account, Core, Slot, demo, traced_sync};
use vmate_domain::account::AccountStatus;
use vmate_domain::account::RejectedBy;
use vmate_domain::account::Standing;
use vmate_domain::foundations::secret::SecretString;

/// [`PasswordCipher::seal`]'s answer.
pub enum Sealing {
    Sealed {
        sealed: String,
    },
    /// The key can't be used right now (the Keystore failed): nothing is written over the file.
    Unavailable,
}

/// [`PasswordCipher::open`]'s answer.
pub enum Opening {
    Opened {
        plain: String,
    },
    /// Sealed under another key (another phone's, or one an uninstall dropped), or not sealed
    /// text at all: it never opens here, and the student types the password again.
    WrongKey,
    /// The Keystore failed for a moment; the same text may open on the next try.
    Unavailable,
}

/// Seals the saved VTOP password at rest (bridged from [`crate::SecretPort`]).
pub trait PasswordCipher: Send + Sync {
    /// `plain` sealed as opaque text.
    fn seal(&self, plain: String) -> Sealing;
    /// What [`PasswordCipher::seal`] gave back, opened.
    fn open(&self, sealed: String) -> Opening;
}

/// [`ACCOUNT`] on disk. With a cipher the password is in `sealed`; `password` is plain text
/// only in a file from before the cipher (or in host tests, which have none).
#[derive(Clone, Serialize, Deserialize)]
struct Stored {
    username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password: Option<String>,
    /// VTOP rejected the password on a sign-in from this phone (or its server route).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    rejected: bool,
    /// VTOP rejected the password the server keeps (its `credentials_rejected` push). The phone
    /// still signs in with its own; kept until the student signs in again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    server_rejected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    registration_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sealed: Option<String>,
}

/// Whether the status is followed ([`Core::watch_account`]), and the status the shell heard
/// last, so it hears each change once.
#[derive(Default)]
pub(crate) struct Watch {
    on: bool,
    pub(crate) heard: Option<AccountStatus>,
}

/// The saved password as read back. `SecretString` redacts `Debug` and zeroizes on drop.
#[derive(Clone)]
pub(crate) enum SavedPassword {
    Open(SecretString),
    /// None saved, or sealed under a key this phone doesn't have: the student types it again.
    Gone,
    /// Sealed, but the Keystore failed to open it just now: still saved, opened on a later try.
    Locked,
}

/// The saved account as read back.
#[derive(Clone)]
pub(crate) struct Saved {
    pub(crate) username: String,
    pub(crate) rejected: bool,
    pub(crate) registration_number: Option<String>,
    pub(crate) password: SavedPassword,
}

impl Saved {
    /// The account a sign-in can use; None without an open password.
    pub(crate) fn usable(self) -> Option<Account> {
        let SavedPassword::Open(password) = self.password else {
            return None;
        };
        Some(Account {
            password,
            username: self.username,
            registration_number: self.registration_number,
        })
    }

    /// The password, when it opened.
    pub(crate) fn password(&self) -> Option<&str> {
        match &self.password {
            SavedPassword::Open(password) => Some(password.expose()),
            SavedPassword::Gone | SavedPassword::Locked => None,
        }
    }
}

/// The account lock, held. `account.json` is written only under it, and a sign-out forgets it
/// under it too, so a write that checked the session is still signed in can't land after.
pub(crate) struct AccountFile<'a> {
    _held: MutexGuard<'a, ()>,
}

/// The last password sealed or opened and its sealed text, so writing the same password again
/// needs no Keystore (and can't lose it when the Keystore fails), and reads open it once.
#[derive(Default)]
pub(crate) struct Sealed(Mutex<Option<(SecretString, String)>>);

impl Sealed {
    fn plain_for(&self, sealed: &str) -> Option<SecretString> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        last.as_ref()
            .filter(|(_, text)| text == sealed)
            .map(|(plain, _)| plain.clone())
    }

    fn sealed_for(&self, plain: &SecretString) -> Option<String> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        last.as_ref()
            .filter(|(password, _)| password == plain)
            .map(|(_, text)| text.clone())
    }

    fn keep(&self, plain: &SecretString, sealed: &str) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((plain.clone(), sealed.to_owned()));
    }
}

impl Core {
    /// Reads and caches sealed `account.json` via [`crate::store::decoded::Decoded`] (Level 6) so
    /// startup and per-fetch metadata checks cost a `stat` instead of repeated file reads and
    /// JSON parses. Legacy plaintext-password files bypass `Decoded` so raw passwords never linger
    /// in the general cache.
    fn read_stored(&self) -> Option<Arc<Stored>> {
        if let Some(cached) =
            self.shared
                .decoded
                .read_arc(&*self.shared.fs, &self.at(ACCOUNT), |bytes| {
                    serde_json::from_slice::<Stored>(bytes)
                        .inspect_err(|error| warn!(file = ACCOUNT, %error, "unreadable"))
                        .ok()
                        .filter(|stored| stored.password.as_deref().is_none_or(str::is_empty))
                })
        {
            return Some(cached);
        }
        self.read::<Stored>(ACCOUNT).map(Arc::new)
    }

    /// The saved `(username, registration_number)` without opening the password.
    pub(crate) fn saved_account_identity(&self) -> Option<(String, Option<String>)> {
        let stored = self.read_stored()?;
        Some((stored.username.clone(), stored.registration_number.clone()))
    }

    /// The saved account's regno, without opening its password.
    pub(crate) fn saved_regno(&self) -> Option<String> {
        self.read_stored()?.registration_number.clone()
    }

    /// The regno saved for `username`; None when the saved account is another's.
    pub(crate) fn saved_regno_of(&self, username: &str) -> Option<String> {
        self.read_stored()
            .filter(|stored| stored.username.eq_ignore_ascii_case(username))?
            .registration_number
            .clone()
    }

    /// The saved account. It only reads: a plain-text password is sealed once, by
    /// [`Core::upgrade_account`].
    pub(crate) fn read_account(&self) -> Option<Saved> {
        let stored = self.read_stored()?;
        let plain = stored
            .password
            .as_deref()
            .filter(|password| !password.is_empty())
            .map(|password| SecretString::from(password.to_owned()));
        let password = match (stored.sealed.as_deref(), &self.shared.cipher) {
            (Some(sealed), Some(cipher)) => self.open_sealed(cipher.as_ref(), sealed),
            (Some(_), None) => SavedPassword::Gone,
            (None, _) => plain.map_or(SavedPassword::Gone, SavedPassword::Open),
        };
        Some(Saved {
            username: stored.username.clone(),
            rejected: stored.rejected,
            registration_number: stored.registration_number.clone(),
            password,
        })
    }

    fn open_sealed(&self, cipher: &dyn PasswordCipher, sealed: &str) -> SavedPassword {
        if let Some(plain) = self.shared.sealed.plain_for(sealed) {
            return SavedPassword::Open(plain);
        }
        match cipher.open(sealed.to_owned()) {
            Opening::Opened { plain } if !plain.is_empty() => {
                let plain = SecretString::from(plain);
                self.shared.sealed.keep(&plain, sealed);
                SavedPassword::Open(plain)
            }
            Opening::Opened { .. } => SavedPassword::Gone,
            Opening::WrongKey => {
                warn!("saved password not opened (another phone's key): asked again");
                SavedPassword::Gone
            }
            Opening::Unavailable => {
                warn!("saved password not opened: the keystore failed, kept for the next try");
                SavedPassword::Locked
            }
        }
    }
}

/// Pre-sealed password computed outside `locks.account` so `PasswordCipher::seal` (Keystore JNI)
/// never runs while holding a file lock.
pub(crate) enum PreparedSeal {
    /// No platform cipher (host tests): password is stored as-is.
    Plain,
    /// Platform cipher present: `Some(sealed)` on success, `None` when Keystore was unavailable.
    Cipher(Option<String>),
}

impl Core {
    /// Seals `password` outside `locks.account` (reusing the cached ciphertext when unchanged).
    pub(crate) fn prepare_sealed(&self, password: &SecretString) -> PreparedSeal {
        let Some(cipher) = &self.shared.cipher else {
            return PreparedSeal::Plain;
        };
        if let Some(sealed) = self.shared.sealed.sealed_for(password) {
            return PreparedSeal::Cipher(Some(sealed));
        }
        match cipher.seal(password.expose().to_owned()) {
            Sealing::Sealed { sealed } => {
                self.shared.sealed.keep(password, &sealed);
                PreparedSeal::Cipher(Some(sealed))
            }
            Sealing::Unavailable => PreparedSeal::Cipher(None),
        }
    }

    /// The username currently saved in `account.json` without opening its sealed password.
    pub(crate) fn saved_username(&self) -> Option<String> {
        self.read_stored().map(|stored| stored.username.clone())
    }

    /// Seals a password saved in plain text by an older version and writes it back; run once,
    /// when the core opens. When the Keystore fails the plain file stays as it is, for the next
    /// start.
    pub(crate) fn upgrade_account(&self) {
        let Some(cipher) = &self.shared.cipher else {
            return;
        };
        let Some(plain) = self
            .read_stored()
            .filter(|stored| stored.sealed.is_none())
            .and_then(|stored| {
                stored
                    .password
                    .as_deref()
                    .filter(|password| !password.is_empty())
                    .map(|password| SecretString::from(password.to_owned()))
            })
        else {
            return;
        };
        // Seal outside `locks.account` so Keystore JNI never runs while holding a file lock.
        let sealed = match cipher.seal(plain.expose().to_owned()) {
            Sealing::Sealed { sealed } => {
                self.shared.sealed.keep(&plain, &sealed);
                sealed
            }
            Sealing::Unavailable => {
                warn!("saved password not sealed yet: the keystore failed");
                return;
            }
        };
        let _file = self.lock_account();
        let Some(stored) = self.read_stored() else {
            return;
        };
        if stored.sealed.is_some() || stored.password.as_deref() != Some(plain.expose()) {
            return;
        }
        let mut stored = (*stored).clone();
        stored.password = None;
        stored.sealed = Some(sealed);
        self.write(ACCOUNT, &stored);
        info!("saved password sealed");
    }

    pub(crate) fn lock_account(&self) -> AccountFile<'_> {
        AccountFile {
            _held: self
                .shared
                .locks
                .account
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        }
    }

    /// Writes `account`, `rejected` when VTOP turned its password down. The same student's
    /// registration number (when `account` has none: it is only known once signed in) and the
    /// server's rejection stay.
    pub(crate) fn write_account(&self, account: &Account, rejected: bool) {
        let sealed = self.prepare_sealed(&account.password);
        {
            let file = self.lock_account();
            self.write_account_held(&file, account, rejected, sealed);
        }
        self.account_changed();
    }

    /// [`Core::write_account`] for `slot`'s sign-in, unless it was signed out or replaced
    /// meanwhile; checked via strict L2 (`self.slot`) → L3 (`locks.account`) lock ordering.
    pub(crate) fn write_account_of(&self, slot: &Arc<Slot>, account: &Account, rejected: bool) {
        let sealed = self.prepare_sealed(&account.password);
        {
            let Some(file) = self.lock_account_if_current(slot) else {
                return;
            };
            self.write_account_held(&file, account, rejected, sealed);
        }
        self.account_changed();
    }

    /// [`Core::write_account`] with the lock held and nothing announced: the caller says so
    /// ([`Core::account_changed`]) once it let go of the lock.
    pub(crate) fn write_account_held(
        &self,
        _file: &AccountFile<'_>,
        account: &Account,
        rejected: bool,
        sealed: PreparedSeal,
    ) {
        let same = self
            .read_stored()
            .filter(|saved| saved.username.eq_ignore_ascii_case(&account.username));
        let mut account = account.clone();
        if account.registration_number.is_none() {
            account.registration_number = same
                .as_ref()
                .and_then(|saved| saved.registration_number.clone());
        }
        let server_rejected = same.as_ref().is_some_and(|saved| saved.server_rejected);
        // A plain-text password from an older version, not sealed yet: kept as it is if the
        // Keystore can't seal it now either.
        let plain = same
            .as_deref()
            .and_then(|saved| saved.password.as_deref())
            .filter(|plain| *plain == account.password.expose())
            .map(|plain| SecretString::from(plain.to_owned()));
        self.write_stored(&account, rejected, server_rejected, plain, sealed);
        self.shared
            .account_epoch
            .fetch_add(1, std::sync::atomic::Ordering::Release);
    }

    /// Flags (or clears) the server's rejection of the saved account's password.
    pub(crate) fn set_server_rejected(&self, rejected: bool) {
        {
            let _file = self.lock_account();
            let Some(stored) = self.read_stored() else {
                return;
            };
            if stored.server_rejected == rejected {
                return;
            }
            let mut stored = (*stored).clone();
            stored.server_rejected = rejected;
            self.write(ACCOUNT, &stored);
            self.shared
                .account_epoch
                .fetch_add(1, std::sync::atomic::Ordering::Release);
        }
        self.account_changed();
    }

    /// Writes `account` with its pre-sealed password; without a cipher (host tests), as it is.
    /// `plain`: the file holds this password in plain text, which stays when the Keystore fails.
    fn write_stored(
        &self,
        account: &Account,
        rejected: bool,
        server_rejected: bool,
        plain: Option<SecretString>,
        prepared: PreparedSeal,
    ) {
        let (password, sealed) = match prepared {
            PreparedSeal::Cipher(Some(sealed)) => (None, Some(sealed)),
            PreparedSeal::Cipher(None) if plain.is_some() => {
                warn!("password not sealed yet: the keystore failed, kept as it was");
                (plain.map(|p| p.expose().to_owned()), None)
            }
            PreparedSeal::Cipher(None) => {
                // A new password the Keystore can't take: the old sealed one is not this one, so
                // the student types it again after a restart.
                warn!("password not sealed: saved without it");
                (None, None)
            }
            PreparedSeal::Plain => (Some(account.password.expose().to_owned()), None),
        };
        let stored = Stored {
            username: account.username.clone(),
            password,
            rejected,
            server_rejected,
            registration_number: account.registration_number.clone(),
            sealed,
        };
        self.write(ACCOUNT, &stored);
    }

    /// Reads the current slot username (L2) and matching saved account metadata (disk) outside L5
    /// `account_watch` so `account_watch` never nests `Core::slot`.
    fn read_account_snapshot(&self) -> (Option<String>, Option<Arc<Stored>>) {
        let Some(username) = self.student() else {
            return (None, None);
        };
        let stored = self
            .read_stored()
            .filter(|stored| stored.username.eq_ignore_ascii_case(&username));
        (Some(username), stored)
    }

    /// Where the account stands now, as the shell would hear it.
    #[cfg(test)]
    pub(crate) fn account_status(&self) -> AccountStatus {
        let snapshot = self.read_account_snapshot();
        let watch = self
            .shared
            .account_watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        status_from(snapshot, watch.heard.as_ref())
    }

    /// Puts the status in the shell, when it changed since it last heard. Reads L2 `Core::slot`
    /// and `account.json` outside L5 `account_watch`, retrying if `account_epoch` advances
    /// concurrently so changes still reach the shell in order without inverting L5 → L2.
    /// The VITian backup goes with the account (it is offered by its regno), so it follows here
    /// without triggering synchronous Keystore decrypt on startup.
    pub(crate) fn account_changed(&self) {
        self.push_vitian_loaded(false);
        self.schedule_vitian_warm();
        loop {
            let epoch = self
                .shared
                .account_epoch
                .load(std::sync::atomic::Ordering::Acquire);
            let snapshot = self.read_account_snapshot();
            let mut watch = self
                .shared
                .account_watch
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if !watch.on {
                return;
            }
            if self
                .shared
                .account_epoch
                .load(std::sync::atomic::Ordering::Acquire)
                != epoch
            {
                continue;
            }
            let status = status_from(snapshot, watch.heard.as_ref());
            if watch.heard.as_ref() != Some(&status) {
                info!(?status, "account status");
                watch.heard = Some(status.clone());
                self.account_heard(&status);
                self.events
                    .shell
                    .update(|view| view.account = status.clone());
            }
            return;
        }
    }

    /// Follows the [`AccountStatus`] in the shell, from the status now (the core does at open).
    pub(crate) fn watch_account(&self) {
        *self
            .shared
            .account_watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Watch {
            on: true,
            heard: None,
        };
        self.account_changed();
    }
}

/// Computes the [`AccountStatus`] from a pre-read `(student, stored)` snapshot and the last
/// `heard` status (used while a sign-in is waiting for its first OTP before saving `account.json`).
fn status_from(
    (student, stored): (Option<String>, Option<Arc<Stored>>),
    heard: Option<&AccountStatus>,
) -> AccountStatus {
    let Some(username) = student else {
        return AccountStatus::SignedOut;
    };
    // Temporary demo preview (from InviteGate) installs DEMO2026 in memory without overwriting
    // the real student's saved `account.json` on disk.
    if username == demo::USERNAME {
        return AccountStatus::SignedIn {
            username,
            standing: Standing::Demo,
        };
    }
    let Some(stored) = stored else {
        return heard.cloned().unwrap_or(AccountStatus::SignedOut);
    };
    let standing = if stored.rejected {
        Standing::PasswordRejected {
            by: RejectedBy::Phone,
        }
    } else if stored.server_rejected {
        Standing::PasswordRejected {
            by: RejectedBy::Server,
        }
    } else {
        Standing::Good
    };
    AccountStatus::SignedIn { username, standing }
}

impl Core {
    /// VTOP rejected the password the server keeps (its `credentials_rejected` push): kept with
    /// the account, so Settings flags it after a restart too, until the student signs in again.
    pub fn password_rejected_on_server(&self, flow: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("password_rejected_on_server", &flow, || {
            if self.has_account() {
                self.set_server_rejected(true);
            }
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests;
