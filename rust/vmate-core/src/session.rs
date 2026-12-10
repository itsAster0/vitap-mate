//! Sign-in, the OTP prompt, signing in again when VTOP ends the session, and sign-out.

use std::sync::Arc;

use tracing::{info, warn};
use vtop_client::VtopError;
use vtop_client::types::PersistedVtopSession;

use crate::remote::route;
use crate::store::account::{AccountFile, PreparedSeal, SavedPassword};
use crate::store::cookies::SessionCookies;
use crate::{
    ACCOUNT, Account, Core, SESSION, STUDENT_FILES, Session, Slot, demo, obs, traced, traced_sync,
};
use vmate_domain::account::SavedAccount;
use vmate_domain::account::SignIn;
use vmate_domain::client_config::SCOPE_VTOP_LOGIN;
use vmate_domain::foundations::secret::SecretString;
use vmate_domain::policy::problem::{CoreError, OtpRejection};
use vmate_domain::policy::sync_health::SyncResume;

impl Core {
    /// The saved account's username; None without a saved password (one restored from
    /// another phone, which the student types again). A password the Keystore didn't open just
    /// now still counts: it is there, and opens on a later try.
    pub fn signed_in_user(&self, flow: String) -> Option<String> {
        if self.is_demo_preview() {
            return Some(demo::USERNAME.into());
        }
        traced_sync("signed_in_user", &flow, || Ok(self.read_account()))
            .ok()
            .flatten()
            .filter(|saved| !matches!(saved.password, SavedPassword::Gone))
            .map(|saved| saved.username)
    }

    /// The saved username and the registration number VTOP gave (the Gmail sign-in checks the
    /// college account against it). The password is [`Core::saved_password`]'s, and whether
    /// VTOP rejected it the [`vmate_domain::account::AccountStatus`].
    pub fn saved_account(&self, flow: String) -> Option<SavedAccount> {
        if self.is_demo_preview() {
            return Some(SavedAccount {
                username: demo::USERNAME.into(),
                registration_number: Some(demo::USERNAME.into()),
            });
        }
        traced_sync("saved_account", &flow, || Ok(self.read_account()))
            .ok()
            .flatten()
            .map(|account| SavedAccount {
                // An account saved before this field: the saved session has it, if it's this
                // student's.
                registration_number: account.registration_number.or_else(|| {
                    self.read::<PersistedVtopSession>(SESSION)
                        .filter(|saved| saved.username.eq_ignore_ascii_case(&account.username))
                        .and_then(|saved| saved.registration_number)
                }),
                username: account.username,
            })
    }

    /// The saved password, for the Account page only (it opens behind the phone's screen
    /// lock, and fills it in); None when absent. Never logged.
    pub fn saved_password(&self, flow: String) -> Option<String> {
        if self.is_demo_preview() {
            return None;
        }
        traced_sync("saved_password", &flow, || Ok(self.read_account()))
            .ok()
            .flatten()
            .and_then(|saved| saved.password().map(str::to_owned))
    }

    pub async fn sign_in(
        &self,
        flow: String,
        username: String,
        password: String,
    ) -> Result<SignIn, CoreError> {
        let account = Account {
            username: username.trim().to_uppercase(),
            password: SecretString::from(password),
            registration_number: None,
        };
        traced("sign_in", &flow, async {
            if demo::is(&account) && account.password.expose() == demo::PASSWORD {
                return self.sign_in_demo(&flow, account).await;
            }
            self.check_scope(SCOPE_VTOP_LOGIN)?;
            let mut session = Session::new(account, &self.shared)?;
            let outcome = match Box::pin(session.client.login()).await {
                Ok(()) => SignIn::Done,
                Err(VtopError::OTPRequired(message, issued_at)) => {
                    session.begin_otp(message.clone(), issued_at);
                    SignIn::NeedsOtp { message, issued_at }
                }
                Err(error) => return Err(error.into()),
            };
            // VTOP asks for the OTP only after it accepted the password. For the saved
            // account (the Account page fixing a password), keep the new password now, so
            // a cancelled OTP doesn't leave the old, rejected one on disk.
            if outcome != SignIn::Done {
                self.keep_accepted_password(&session.account);
            }
            // VTOP took the password: a rejection the server reported for it is over.
            if self.read_account().is_some_and(|saved| {
                saved
                    .username
                    .eq_ignore_ascii_case(&session.account.username)
            }) {
                self.set_server_rejected(false);
            }
            // Accepted: its cookies become the app's (and the web view's).
            session.cookies.activate(&self.shared.cookies, true);
            let slot = self.install(session);
            if outcome == SignIn::Done {
                let session = slot.read().await;
                obs::set_regno(session.client.registration_number().ok());
                self.save(&slot, &session);
                self.change_sync_health(&flow, |health| {
                    health.resumed_if(SyncResume::PasswordRejected)
                });
            }
            Ok(outcome)
        })
        .await
    }

    pub async fn submit_otp(&self, flow: String, code: String) -> Result<(), CoreError> {
        traced("submit_otp", &flow, async {
            let slot = self.current()?;
            let mut session = slot.write().await;
            if session.client.otp_issued_at().is_none() {
                // Another call (auto-fill, the prompt) already got in with a code.
                if !session.is_awaiting_otp() && session.client.is_authenticated() {
                    info!("otp no longer needed: signed in");
                    return Ok(());
                }
                return self.fresh_challenge(&slot, &mut session).await;
            }
            match session.client.submit_security_otp(code.trim()).await {
                Ok(()) => {}
                Err(VtopError::AuthenticationFailed(reason)) => {
                    return Err(CoreError::OtpRejected {
                        kind: OtpRejection::Wrong,
                        reason,
                    });
                }
                Err(VtopError::OtpExpired(reason)) => {
                    return Err(CoreError::OtpRejected {
                        kind: OtpRejection::Expired,
                        reason,
                    });
                }
                // VTOP dropped the sign-in while the prompt was open: start a new one.
                Err(VtopError::SessionExpired) => {
                    return self.fresh_challenge(&slot, &mut session).await;
                }
                Err(error) => return Err(error.into()),
            }
            session.mark_signed_in();
            obs::set_regno(session.client.registration_number().ok());
            self.save(&slot, &session);
            self.change_sync_health(&flow, |health| {
                health.resumed_if(SyncResume::PasswordRejected)
            });
            Ok(())
        })
        .await
    }

    /// Has VTOP mail a new code: when it was mailed (unix seconds), which an open prompt shows
    /// too; None when signing in afresh needed no code.
    pub async fn resend_otp(&self, flow: String) -> Result<Option<u64>, CoreError> {
        traced("resend_otp", &flow, async {
            let slot = self.current()?;
            let mut session = slot.write().await;
            if session.client.otp_issued_at().is_some() {
                match session.client.resend_security_otp().await {
                    Ok(sent_at) => {
                        session.otp_resent(sent_at);
                        return Ok(Some(sent_at));
                    }
                    // VTOP dropped the sign-in: start a new one below.
                    Err(VtopError::SessionExpired) => {}
                    Err(error) => return Err(error.into()),
                }
            }
            // Signing in afresh mails the new code.
            match self.fresh_challenge(&slot, &mut session).await {
                Ok(()) | Err(CoreError::OtpRejected { .. }) => Ok(session.otp_sent_at()),
                Err(error) => Err(error),
            }
        })
        .await
    }

    /// Drops a re-login's pending OTP challenge (the student cancelled the prompt), so the next
    /// fetch that needs a session signs in afresh and VTOP mails a new code, instead of reopening
    /// a challenge VTOP may have dropped meanwhile. The prompt closes, and the calls waiting on
    /// it fail with `OtpRequired`. Nothing pending: the session stays as it is.
    pub async fn cancel_otp(&self, flow: String) -> Result<(), CoreError> {
        traced("cancel_otp", &flow, async {
            let slot = self.current()?;
            let mut session = slot.write().await;
            if session.is_awaiting_otp() {
                session.restart(&self.shared)?;
                info!("pending otp dropped");
            }
            session.otp.close(session.otp_session);
            Ok(())
        })
        .await
    }

    /// Signs in again when the session signed in over `max_age_secs` ago (or when that is
    /// unknown), so a long fetch starts on a fresh one; a newer session asks VTOP nothing.
    /// `OtpRequired` when VTOP wants the emailed code.
    pub async fn ensure_fresh_session(
        &self,
        flow: String,
        max_age_secs: u64,
    ) -> Result<(), CoreError> {
        traced("ensure_fresh_session", &flow, async {
            let slot = self.current()?;
            let mut session = slot.write().await;
            if demo::is(&session.account) {
                return Ok(());
            }
            let age = session
                .client
                .logged_in_at()
                .map(|at| self.shared.unix_now().unsigned_abs().saturating_sub(at));
            if age.is_some_and(|age| age <= max_age_secs) {
                return Ok(());
            }
            info!(age, max_age_secs, "session older than asked");
            let result = self.sign_in_again(&slot, &mut session).await;
            let logins = session.logins;
            drop(session);
            self.after_sign_in_again(&slot, &flow, logins, result).await
        })
        .await
    }

    /// Signs out, in the one order that leaves nothing behind: off the server while the identity
    /// lasts ([`Core::sign_out_of_server`], for every phone on the account with `everywhere`) and
    /// off VITian,
    /// then everything on this phone ([`Core::sign_out_here`]), then off the forwarding
    /// addresses left behind ([`Core::leave_old_forwarding`]), then what was kept for the student
    /// ([`Core::forget_student`]) and the web view's cookies. Each server step is best effort
    /// and queued for later when offline, so this always ends signed out here.
    pub async fn sign_out(&self, flow: String, everywhere: bool) {
        if self.exit_demo_preview() {
            return;
        }
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced already logs the error, and each step is best effort"
        )]
        let _ = traced("sign_out", &flow, async {
            let (server, ()) = futures::join!(
                self.sign_out_of_server(flow.clone(), everywhere),
                self.vitian_log_out(),
            );
            if let Err(error) = server {
                info!(error = error.kind(), "server sign-out not done");
            }
            self.sign_out_here(&flow);
            if let Err(error) = self.leave_old_forwarding(flow.clone()).await {
                info!(error = error.kind(), "old addresses not left yet");
            }
            Ok(())
        })
        .await;
        self.forget_student(&flow).await;
        // Rust cleared VTOP's cookies; the web view may hold others from this session.
        self.platform_cleanup(crate::host::PlatformCleanup::ClearWebViewCookies);
    }
}

impl Core {
    /// Forgets the account, session, cache, change inbox, connection choice and mail-forwarding address, and queues the
    /// address to be left on the edge (a sign-in can join it again there). Logs stay.
    pub(crate) fn sign_out_here(&self, flow: &str) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("sign_out_here", flow, || {
            self.uninstall();
            self.schedule.cancel_all();
            // Left on the edge by `leave_old_forwarding`, which `sign_out` calls next.
            self.queue_leave();
            self.shared.cookies.sign_out();
            self.forget(&[&STUDENT_FILES[..], &[ACCOUNT, SESSION, route::FILE]].concat());
            route::forget(&self.shared);
            obs::set_regno(None);
            self.push_forwarding();
            Ok(())
        });
    }

    /// The client has no OTP challenge left to take a code for (the app restarted, or a call
    /// dropped it): signs in afresh. Ok when VTOP lets it in without a code; when VTOP mails a
    /// new one, `OtpRejected` saying so, so the prompt stays open and auto-fill takes the new
    /// code instead of failing on a challenge that is gone. A rejected password asks VTOP
    /// nothing.
    pub(crate) async fn fresh_challenge(
        &self,
        slot: &Arc<Slot>,
        session: &mut Session,
    ) -> Result<(), CoreError> {
        warn!("no otp challenge left to answer; signing in again");
        session.restart(&self.shared)?;
        match self.log_in(slot, session).await {
            Err(CoreError::OtpRequired { .. }) => Err(CoreError::OtpRejected {
                kind: OtpRejection::SignInEnded,
                reason: "That sign-in had ended. VTOP sent a new code; use the newest email."
                    .into(),
            }),
            result => result,
        }
    }

    pub(crate) async fn relogin(&self, slot: &Arc<Slot>, seen: u64) -> Result<(), CoreError> {
        let flow = crate::transport::flow();
        // Passive refresh over cached data with no OTP auto-fill: don't trigger a fresh VTOP
        // login (which mails an unsolicited OTP and interrupts cached reading). If an OTP prompt
        // is already open for this session, fall through and wait on it instead.
        if crate::sync::flight::is_passive_cached_screen()
            && self.autofill_state(&flow).in_use().is_none()
        {
            let pending_prompt = {
                let session = slot.read().await;
                if session.logins != seen {
                    return Ok(());
                }
                self.shared.otp.is_shown(session.otp_session)
            };
            if !pending_prompt {
                info!(
                    "session expired on passive cached refresh without otp auto-fill; deferring login"
                );
                return Err(CoreError::OtpRequired {
                    reason: "Verify with an email code to load updates.".into(),
                    issued_at: None,
                });
            }
        }
        let (logins, result) = {
            let mut session = slot.write().await;
            if session.logins != seen {
                return Ok(()); // Another call already signed in again.
            }
            info!("session expired");
            let result = self.sign_in_again(slot, &mut session).await;
            (session.logins, result)
        };
        self.after_sign_in_again(slot, &flow, logins, result).await
    }

    /// A sign-in again's `result`, with the session's lock let go: one that wants the OTP
    /// waits for it when the student watches `flow` ([`Core::wait_for_otp`]).
    async fn after_sign_in_again(
        &self,
        slot: &Arc<Slot>,
        flow: &str,
        logins: u64,
        result: Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        match result {
            Err(failed @ CoreError::OtpRequired { .. }) => {
                self.wait_for_otp(slot, flow, logins, failed).await
            }
            result => result,
        }
    }

    /// Signs `session` in again with the saved password; an open OTP challenge or a
    /// rejected password answers without asking VTOP.
    pub(crate) async fn sign_in_again(
        &self,
        slot: &Arc<Slot>,
        session: &mut Session,
    ) -> Result<(), CoreError> {
        if !self.is_current(slot) {
            // Replaced or signed out meanwhile: its cookies are gone; never sign it in.
            return Err(CoreError::NotSignedIn);
        }
        if let Some((message, sent_at)) = session.otp_challenge() {
            // The challenge still open (no new mail): its issue time, so auto-fill knows how
            // long its code is good.
            return Err(CoreError::OtpRequired {
                reason: message.to_owned(),
                issued_at: Some(sent_at),
            });
        }
        self.log_in(slot, session).await
    }

    /// One sign-in with the saved password, shared by [`Core::sign_in_again`] and
    /// [`Core::fresh_challenge`]: none for a rejected password or a session signed out
    /// meanwhile; VTOP's OTP opens the prompt (`OtpRequired`), and its no marks the password
    /// rejected ([`Core::reject_password`]).
    async fn log_in(&self, slot: &Arc<Slot>, session: &mut Session) -> Result<(), CoreError> {
        self.is_current(slot).ok_or(CoreError::NotSignedIn)?;
        // A paused sign-in never retries in the background: repeated failures lock the account.
        self.require_scope(SCOPE_VTOP_LOGIN)?;
        if session.is_password_rejected() {
            info!("the saved password was rejected, not signing in again");
            return Err(CoreError::InvalidCredentials);
        }
        info!("signing in again");
        match Box::pin(session.client.login()).await {
            Ok(()) => {}
            Err(VtopError::OTPRequired(message, issued_at)) => {
                session.begin_otp(message.clone(), issued_at);
                return Err(VtopError::OTPRequired(message, issued_at).into());
            }
            Err(VtopError::InvalidCredentials) => {
                self.reject_password(slot, session);
                return Err(CoreError::InvalidCredentials);
            }
            Err(error) => return Err(error.into()),
        }
        session.mark_signed_in();
        obs::set_regno(session.client.registration_number().ok());
        self.save(slot, session);
        Ok(())
    }

    /// Saves the regno VTOP gave `slot`'s session (on checking restored cookies, say) when the
    /// account has none or another: it's the student's id wherever the regno counts, never the
    /// username.
    pub(crate) async fn keep_regno(&self, slot: &Arc<Slot>) {
        let session = slot.read().await;
        // Don't persist or announce a half-done sign-in before VTOP accepts its OTP.
        if session.is_awaiting_otp() {
            return;
        }
        let Some(regno) = (session.client.registration_number().ok())
            .or_else(|| session.account.registration_number.clone())
        else {
            return;
        };
        if self.saved_regno().as_deref() != Some(regno.as_str()) {
            info!("saving the regno VTOP gave");
            self.save(slot, &session);
            self.on_access_regno_updated(&regno);
        }
    }

    pub(crate) fn save(&self, slot: &Arc<Slot>, session: &Session) {
        // Seal password outside `locks.account` so Keystore JNI never runs while holding a lock.
        let sealed = self.prepare_sealed(&session.account.password);
        let should_flush = {
            // Strict L2 (`self.slot`) → L3 (`locks.account`) order: a sign-out after this check
            // waits for the writes below and forgets them; one before leaves nothing to write.
            let Some(file) = self.lock_account_if_current(slot) else {
                return;
            };
            self.save_held(&file, session, sealed)
        };
        if should_flush {
            // Flush CookieManager outside `locks.account` so CookiePort JNI never runs under a lock.
            session.cookies.flush();
        }
        if session.client.is_authenticated() {
            // Every sign-in ends here: VTOP comes before its backup again.
            self.vtop_answered();
        }
        self.account_changed();
        self.push_forwarding();
    }

    fn save_held(&self, file: &AccountFile<'_>, session: &Session, sealed: PreparedSeal) -> bool {
        // Another student signed in over the saved one ("Sign in again"): the last one's
        // semesters, pick and pages are not theirs. Check `saved_username()` (no Keystore JNI).
        if self
            .saved_username()
            .is_some_and(|saved| !saved.eq_ignore_ascii_case(&session.account.username))
        {
            info!("another account signed in: cached pages and forwarding address dropped");
            self.queue_leave();
            self.schedule.cancel_all();
            self.forget_held(file, &STUDENT_FILES);
            // The JWT names the last student: set aside to sign out of their account, while the
            // next server call proves this one.
            self.set_aside_identity();
        }
        let saved_at_ms = u64::try_from(self.shared.runtime.clock().now_ms()).unwrap_or(0);
        let mut account = session.account.clone();
        if let Ok(regno) = session.client.registration_number() {
            account.registration_number = Some(regno);
        }
        self.write_account_held(file, &account, session.is_password_rejected(), sealed);
        #[expect(
            clippy::disallowed_methods,
            reason = "saved to session.json on the phone; nothing leaves it"
        )]
        let mut saved = session.client.export_persisted_session(saved_at_ms);
        let should_flush = session.cookies.is_shared();
        if should_flush {
            // The shared store keeps (and saves) them; flush runs after releasing `locks.account`.
            saved.cookies = None;
        }
        self.write(SESSION, &saved);
        should_flush
    }

    /// Restores `saved` into `session`'s in-memory client without calling `CookiePort` or writing
    /// `session.json`, returning the cookie activation work for [`Core::finish_restore_cookies`].
    pub(crate) fn restore_client_only(
        &self,
        session: &Session,
        saved: Option<PersistedVtopSession>,
    ) -> PendingCookieRestore {
        let carry = saved.as_ref().is_none_or(|saved| saved.cookies.is_some());
        if let Some(saved) = &saved {
            obs::set_regno(saved.registration_number.clone());
            match session.client.restore_persisted_session(saved) {
                Ok(()) => info!(
                    cookies_in_file = saved.cookies.is_some(),
                    "session restored"
                ),
                Err(error) => warn!(%error, "saved session not restored"),
            }
        }
        PendingCookieRestore {
            cookies: session.cookies.clone(),
            carry,
        }
    }

    /// Completes cookie activation (calling `CookiePort`) outside `self.slot`.
    pub(crate) fn finish_restore_cookies(&self, pending: PendingCookieRestore) {
        pending
            .cookies
            .activate(&self.shared.cookies, pending.carry);
    }

    /// Restores `saved` into `session` (not installed yet) and makes it the shared store's
    /// session. Without cookies in `saved`, the store's are this session's and stay; no `saved`:
    /// the store starts empty.
    pub(crate) fn restore(&self, session: &Session, saved: Option<PersistedVtopSession>) {
        let pending = self.restore_client_only(session, saved);
        self.finish_restore_cookies(pending);
    }

    /// Saves `account`'s password over the saved account's when it's the same username
    /// (another username is another account, saved only once signed in).
    pub(crate) fn keep_accepted_password(&self, account: &Account) {
        // Open and seal outside `locks.account` so Keystore JNI never runs under a file lock.
        let Some(saved) = self.read_account() else {
            return;
        };
        if saved.username != account.username
            || (saved.password() == Some(account.password.expose()) && !saved.rejected)
        {
            return;
        }
        let sealed = self.prepare_sealed(&account.password);
        {
            // Re-check username under `locks.account`: a sign-out meanwhile leaves nothing to
            // save over (no Keystore JNI needed for the username check).
            let file = self.lock_account();
            if self.saved_username().as_deref() != Some(account.username.as_str()) {
                return;
            }
            info!("password accepted before the otp: saved");
            self.write_account_held(&file, account, false, sealed);
        }
        self.account_changed();
        self.push_forwarding();
    }

    /// VTOP rejected `session`'s saved password: its cookies go, no sign-in is tried with it
    /// again, its prompt closes (the calls waiting on it end) and, unless it was signed out or
    /// replaced meanwhile, the saved account says so.
    pub(crate) fn reject_password(&self, slot: &Arc<Slot>, session: &mut Session) {
        warn!("VTOP rejected the saved password; no more sign-ins with it");
        session.mark_password_rejected();
        self.write_account_of(slot, &session.account, true);
    }
}

/// Cookie activation deferred until after `self.slot` is released.
pub(crate) struct PendingCookieRestore {
    cookies: Arc<SessionCookies>,
    carry: bool,
}

#[cfg(test)]
mod tests;
