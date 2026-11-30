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

/// [`PasswordCipher::seal`]'s answer.
#[derive(uniffi::Enum)]
pub enum Sealing {
    Sealed {
        sealed: String,
    },
    /// The key can't be used right now (the Keystore failed): nothing is written over the file.
    Unavailable,
}

/// [`PasswordCipher::open`]'s answer.
#[derive(uniffi::Enum)]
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

/// Seals the saved VTOP password at rest; Kotlin implements it with an AES-GCM key in the
/// Android Keystore. Called off the main thread; neither call may throw.
#[uniffi::export(with_foreign)]
pub trait PasswordCipher: Send + Sync {
    /// `plain` sealed as opaque text.
    fn seal(&self, plain: String) -> Sealing;
    /// What [`PasswordCipher::seal`] gave back, opened.
    fn open(&self, sealed: String) -> Opening;
}

/// [`ACCOUNT`] on disk. With a cipher the password is in `sealed`; `password` is plain text
/// only in a file from before the cipher (or in host tests, which have none).
#[derive(Serialize, Deserialize)]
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

/// Who is signed in and where their account stands: the app's screens follow it (the login
/// screen or the shell), Kotlin lets go of a student's things when another one's `username`
/// comes, and Settings' "Needs attention", the profile and the sign-in problems read the
/// standing. Rust's alone: Kotlin hears it through [`Core::watch_account`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AccountStatus {
    SignedOut,
    /// `username` (the VTOP login, as saved) is signed in: their account is saved and their
    /// session installed, or their password waits on the Keystore.
    SignedIn {
        username: String,
        standing: Standing,
    },
}

/// Where a signed-in account stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Standing {
    Good,
    /// The demo account: what needs a real VTOP session or the server is hidden.
    Demo,
    /// VTOP rejected the saved password: the student updates it on the Account page.
    PasswordRejected {
        by: RejectedBy,
    },
}

/// Whose sign-in VTOP turned down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RejectedBy {
    /// This phone's (or its server route's): no sign-in is tried with it again.
    Phone,
    /// The server's, with the password it keeps.
    Server,
}

/// Hears every change of [`AccountStatus`]; Kotlin implements it. Called off the main thread.
#[uniffi::export(with_foreign)]
pub trait AccountListener: Send + Sync {
    fn changed(&self, status: AccountStatus);
}

/// The listener and the status it heard last, so it hears each change once.
#[derive(Default)]
pub(crate) struct Watch {
    listener: Option<Arc<dyn AccountListener>>,
    heard: Option<AccountStatus>,
}

/// The saved password as read back. No `Debug`: it holds the password.
#[derive(Clone)]
pub(crate) enum SavedPassword {
    Open(String),
    /// None saved, or sealed under a key this phone doesn't have: the student types it again.
    Gone,
    /// Sealed, but the Keystore failed to open it just now: still saved, opened on a later try.
    Locked,
}

/// The saved account as read back. No `Debug`: it holds the password.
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
            SavedPassword::Open(password) => Some(password),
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
pub(crate) struct Sealed(Mutex<Option<(String, String)>>);

impl Sealed {
    fn plain_for(&self, sealed: &str) -> Option<String> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        last.as_ref()
            .filter(|(_, text)| text == sealed)
            .map(|(plain, _)| plain.clone())
    }

    fn sealed_for(&self, plain: &str) -> Option<String> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        last.as_ref()
            .filter(|(password, _)| password == plain)
            .map(|(_, text)| text.clone())
    }

    fn keep(&self, plain: &str, sealed: &str) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((plain.to_owned(), sealed.to_owned()));
    }
}

impl Core {
    /// The saved account's regno, without opening its password.
    pub(crate) fn saved_regno(&self) -> Option<String> {
        self.read::<Stored>(ACCOUNT)?.registration_number
    }

    /// The saved account. It only reads: a plain-text password is sealed once, by
    /// [`Core::upgrade_account`].
    pub(crate) fn read_account(&self) -> Option<Saved> {
        let stored = self.read::<Stored>(ACCOUNT)?;
        let plain = stored.password.filter(|password| !password.is_empty());
        let password = match (stored.sealed, &self.shared.cipher) {
            (Some(sealed), Some(cipher)) => self.open_sealed(cipher.as_ref(), sealed),
            (Some(_), None) => SavedPassword::Gone,
            (None, _) => plain.map_or(SavedPassword::Gone, SavedPassword::Open),
        };
        Some(Saved {
            username: stored.username,
            rejected: stored.rejected,
            registration_number: stored.registration_number,
            password,
        })
    }

    fn open_sealed(&self, cipher: &dyn PasswordCipher, sealed: String) -> SavedPassword {
        if let Some(plain) = self.shared.sealed.plain_for(&sealed) {
            return SavedPassword::Open(plain);
        }
        match cipher.open(sealed.clone()) {
            Opening::Opened { plain } if !plain.is_empty() => {
                self.shared.sealed.keep(&plain, &sealed);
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

    /// Seals a password saved in plain text by an older version and writes it back; run once,
    /// when the core opens. When the Keystore fails the plain file stays as it is, for the next
    /// start.
    pub(crate) fn upgrade_account(&self) {
        let Some(cipher) = &self.shared.cipher else {
            return;
        };
        let _file = self.lock_account();
        let Some(mut stored) = self.read::<Stored>(ACCOUNT) else {
            return;
        };
        let Some(plain) = stored
            .password
            .take()
            .filter(|password| !password.is_empty())
        else {
            return;
        };
        if stored.sealed.is_some() {
            return;
        }
        match cipher.seal(plain.clone()) {
            Sealing::Sealed { sealed } => {
                self.shared.sealed.keep(&plain, &sealed);
                stored.sealed = Some(sealed);
                self.write(ACCOUNT, &stored);
                info!("saved password sealed");
            }
            Sealing::Unavailable => warn!("saved password not sealed yet: the keystore failed"),
        }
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
        {
            let file = self.lock_account();
            self.write_account_held(&file, account, rejected);
        }
        self.account_changed();
    }

    /// [`Core::write_account`] for `slot`'s sign-in, unless it was signed out or replaced
    /// meanwhile; checked under the lock, so a sign-out can't land between.
    pub(crate) fn write_account_of(&self, slot: &Arc<Slot>, account: &Account, rejected: bool) {
        {
            let file = self.lock_account();
            if !self.is_current(slot) {
                return;
            }
            self.write_account_held(&file, account, rejected);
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
    ) {
        let same = self
            .read::<Stored>(ACCOUNT)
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
            .and_then(|saved| saved.password)
            .filter(|plain| *plain == account.password);
        self.write_stored(&account, rejected, server_rejected, plain);
    }

    /// Flags (or clears) the server's rejection of the saved account's password.
    pub(crate) fn set_server_rejected(&self, rejected: bool) {
        {
            let _file = self.lock_account();
            let Some(mut stored) = self.read::<Stored>(ACCOUNT) else {
                return;
            };
            if stored.server_rejected == rejected {
                return;
            }
            stored.server_rejected = rejected;
            self.write(ACCOUNT, &stored);
        }
        self.account_changed();
    }

    /// Writes `account` with its password sealed; without a cipher (host tests), as it is. The
    /// password sealed last is reused, so the Keystore is asked only for a new one. `plain`:
    /// the file holds this password in plain text, which stays when the Keystore fails.
    fn write_stored(
        &self,
        account: &Account,
        rejected: bool,
        server_rejected: bool,
        plain: Option<String>,
    ) {
        let (password, sealed) = match &self.shared.cipher {
            Some(cipher) => {
                let sealed = self.shared.sealed.sealed_for(&account.password);
                match sealed {
                    Some(sealed) => (None, Some(sealed)),
                    None => match cipher.seal(account.password.clone()) {
                        Sealing::Sealed { sealed } => {
                            self.shared.sealed.keep(&account.password, &sealed);
                            (None, Some(sealed))
                        }
                        Sealing::Unavailable if plain.is_some() => {
                            warn!("password not sealed yet: the keystore failed, kept as it was");
                            (plain, None)
                        }
                        Sealing::Unavailable => {
                            // A new password the Keystore can't take: the old sealed one is
                            // not this one, so the student types it again after a restart.
                            warn!("password not sealed: saved without it");
                            (None, None)
                        }
                    },
                }
            }
            None => (Some(account.password.clone()), None),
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

    /// Where the account stands now, as the listener would hear it.
    #[cfg(test)]
    pub(crate) fn account_status(&self) -> AccountStatus {
        let watch = self
            .shared
            .account_watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.account_status_after(watch.heard.as_ref())
    }

    /// Where the account stands after `heard`: the installed (or locked) student, once their
    /// account is saved; a rejection as saved beside it, this phone's first. A sign-in waiting
    /// for its first OTP has saved nothing yet, so the phone is still whoever `heard` said
    /// (another student, whose account and pages stay until the code is accepted, or nobody).
    fn account_status_after(&self, heard: Option<&AccountStatus>) -> AccountStatus {
        let Some(username) = self.student() else {
            return AccountStatus::SignedOut;
        };
        let Some(stored) = self
            .read::<Stored>(ACCOUNT)
            .filter(|stored| stored.username.eq_ignore_ascii_case(&username))
        else {
            return heard.cloned().unwrap_or(AccountStatus::SignedOut);
        };
        let standing = if username == demo::USERNAME {
            Standing::Demo
        } else if stored.rejected {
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

    /// Tells the listener the status, when it changed since it last heard. The watch's lock is
    /// held throughout, so two changes reach it in order.
    pub(crate) fn account_changed(&self) {
        let mut watch = self
            .shared
            .account_watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(listener) = watch.listener.clone() else {
            return;
        };
        let status = self.account_status_after(watch.heard.as_ref());
        if watch.heard.as_ref() != Some(&status) {
            info!(?status, "account status");
            watch.heard = Some(status.clone());
            listener.changed(status);
        }
    }
}

#[uniffi::export]
impl Core {
    /// Sends `listener` the [`AccountStatus`] now and on every change after; one listener, the
    /// last one given.
    pub fn watch_account(&self, flow: String, listener: Arc<dyn AccountListener>) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("watch_account", &flow, || {
            *self
                .shared
                .account_watch
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Watch {
                listener: Some(listener),
                heard: None,
            };
            self.account_changed();
            Ok(())
        });
    }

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
