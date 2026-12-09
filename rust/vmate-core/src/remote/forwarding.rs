//! Mail forwarding: thin async I/O and disk driver over [`vmate_domain::forwarding`]'s pure state
//! machine. Gmail forwards VTOP's OTP mail to `otp+<id>@<domain>`; the edge Worker reads it, seals the code to this install's X25519 seal
//! key (`device.json`, see [`crate::device`]; `vmate_shared::mail_seal`, the mailbox id as
//! associated data) and the server keeps the latest box for 5 minutes, which the app reads from
//! `mail:inbox`. Codes and mail contents are never logged.

use std::sync::{Arc, PoisonError};

use serde::Deserialize;
use serde_json::{Value, json};
use tracing::{debug, info, warn};
use vmate_domain::forwarding::{
    AfterRejoinAction, Forwarding, InboxUpdate, LeaveEntry, LeaveErrorAction, MailPayload,
    MailRegnoInput, Mailbox, MailboxState, MarkDoneOutcome, Progress, PullErrorAction,
    QueuedLeaveAction, RejoinApply, RejoinOutcome, Setup, StoredMailbox, after_rejoin_action,
    decide_queued_leave, leave_error_action, otp_window, pull_error_action, resolve_mail_regno,
    view, view_enriched,
};
use vmate_domain::foundations::secret::SecretString;
use vmate_domain::policy::problem::{CoreError, ForwardingOffKind};
use vmate_domain::policy::server_code::ServerCode;
use vmate_domain::policy::settings_rows::{OtpSource, SettingChange};
use vmate_shared::mail_seal;
use vtop_client::spec;
use vtop_client::types::StudentProfile;

use crate::remote::backend::Kind;
use crate::{Core, PAGES, Slot, traced, traced_sync};

pub(crate) const FILE: &str = "forwarding.json";
/// Addresses this phone still has to leave on the edge, kept past sign-out (not a student
/// file): signed out, or with another student signed in, it must stop getting the last one's
/// OTPs. Left by [`Core::leave_old_forwarding`].
pub(crate) const LEAVE_FILE: &str = "forwarding_leave.json";
/// What the setup sheet remembers beside [`FILE`]: kept apart because older apps read that
/// file and refuse fields they don't know.
pub(crate) const PROGRESS_FILE: &str = "forwarding_progress.json";

/// Opens a box sealed to this install's seal key for mailbox `id`; the reason it couldn't is
/// logged, never the content. Zeroizes the plaintext buffer after parsing.
fn open_box(seal_secret: &SecretString, id: &str, sealed: &str) -> Option<MailPayload> {
    let mut plaintext = mail_seal::open(seal_secret.expose(), id, sealed)
        .inspect_err(|error| warn!(?error, "forwarded box not opened"))
        .ok()?;
    let parsed = serde_json::from_slice(&plaintext)
        .inspect_err(|_| warn!("forwarded box holds an unknown payload"))
        .ok();
    plaintext.fill(0);
    std::hint::black_box(&plaintext);
    parsed
}

fn string_field(body: &Value, key: &str) -> Result<String, CoreError> {
    body[key]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| CoreError::Other {
            reason: "Something went wrong talking to Vitap Mate. Try again in a moment.".into(),
        })
}

/// Mail forwarding calls; each takes the caller's flow id first.
impl Core {
    /// This phone's forwarding address and how far its setup got. No network.
    pub fn forwarding_status(&self, flow: String) -> Forwarding {
        traced_sync("forwarding_status", &flow, || Ok(self.forwarding_view()))
            .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// Gives this phone a forwarding address. A student who already has one (made on another
    /// phone) joins it, so their Gmail filter keeps working; otherwise a new address is made for
    /// them. Does nothing when this phone already has one.
    pub async fn set_up_forwarding(&self, flow: String) -> Result<Forwarding, CoreError> {
        traced("set_up_forwarding", &flow, async {
            if !self.feature_flags().mail_forwarding {
                return Err(CoreError::ForwardingOff {
                    kind: ForwardingOffKind::NotSetUp,
                    reason: "Mail forwarding isn't available right now.".into(),
                });
            }
            let slot = self.current()?;
            // The demo account has no address to forward to.
            crate::demo::refuse(&slot.read().await.account)?;
            // A signed-out student's address first, as it may be the one this sign-in joins.
            self.leave_queued(&flow).await;
            if self.mailbox_state() != MailboxState::Off {
                info!("already set up");
                return Ok(self.forwarding_view());
            }
            let server = self.forwarding_server();
            let body = self
                .account_call(
                    &flow,
                    Kind::Mutation,
                    "mail:register",
                    "Set up mail forwarding",
                    true,
                    json!({}),
                )
                .await??;
            let mailbox = Mailbox {
                server,
                id: string_field(&body, "id")?,
                address: string_field(&body, "address")?,
            };
            self.save_new_mailbox(&slot, mailbox)?;
            self.settings.set(SettingChange::OtpSource {
                value: Some(OtpSource::Forwarding),
            });
            Ok(self.forwarding_view())
        })
        .await
    }

    /// Pulls the latest forwarded mail (the server keeps it 5 minutes): Gmail's confirmation while
    /// setting up, or an OTP.
    pub async fn check_forwarding(&self, flow: String) -> Result<Forwarding, CoreError> {
        traced("check_forwarding", &flow, async {
            if !self.feature_flags().mail_forwarding {
                return Err(CoreError::ForwardingOff {
                    kind: ForwardingOffKind::NotSetUp,
                    reason: "Mail forwarding isn't available right now.".into(),
                });
            }
            // Kept to rejoin (the student shared their regno again since): the student asked,
            // so it may prove who they are.
            if self.mailbox_state().is_needs_rejoin()
                && self.identity_shared().await
                && self.rejoin_kept(&flow, true).await? == RejoinOutcome::NoAddress
            {
                return Err(CoreError::ForwardingOff {
                    kind: ForwardingOffKind::AddressDeleted,
                    reason:
                        "Your forwarding address was deleted. Set up mail forwarding again to resume."
                            .into(),
                });
            }
            self.pull(&flow).await?;
            Ok(self.forwarding_view())
        })
        .await
    }

    /// Marks forwarding set up once Gmail's confirmation has reached the address: VTOP doesn't
    /// send an OTP on every sign-in, so the app can't verify the Gmail filter right away. Does
    /// nothing before confirmation (or without an address). No network.
    pub fn mark_forwarding_done(&self, flow: String) -> Forwarding {
        traced_sync("mark_forwarding_done", &flow, || {
            self.update_mailbox(|state| {
                let (next, outcome) = state.mark_done(&self.progress());
                match outcome {
                    MarkDoneOutcome::ConfirmNotOpened => {
                        info!("not marked done: confirmation not opened");
                    }
                    MarkDoneOutcome::MarkedDone => info!("forwarding marked done"),
                    MarkDoneOutcome::NotReady => {}
                }
                next
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// The student opened Gmail's confirm link (from the sheet or the notification): Gmail
    /// sends nothing after the click, so this moves the sheet on to the filter. No network.
    pub fn opened_forwarding_confirm(&self, flow: String) -> Forwarding {
        traced_sync("opened_forwarding_confirm", &flow, || {
            self.update_progress(|state, progress| {
                if progress.note_confirm_opened(state) {
                    info!("confirm link opened");
                }
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// Sets the shown Gmail confirmation aside (another Gmail asked, say), so it stops holding
    /// the sheet at Confirm; a later one shows again. No network.
    pub fn ignore_forwarding_confirm(&self, flow: String) -> Forwarding {
        traced_sync("ignore_forwarding_confirm", &flow, || {
            self.update_progress(|state, progress| {
                if progress.note_confirm_ignored(state) {
                    info!("confirmation set aside");
                }
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// VTOP took an OTP the student typed for the round VTOP issued at `at` (unix seconds,
    /// VTOP's clock) while forwarding was on: the sheet suggests a look at the filter until an
    /// OTP of that round or a later one is forwarded. Changes nothing else. No network.
    pub fn note_typed_otp(&self, flow: String, at: i64) -> Forwarding {
        traced_sync("note_typed_otp", &flow, || {
            self.update_progress(|state, progress| {
                if progress.note_typed_otp(state, at) {
                    info!("typed otp noted");
                }
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// Hides the typed-OTP hint until the student types another OTP. No network.
    pub fn dismiss_forwarding_hint(&self, flow: String) -> Forwarding {
        traced_sync("dismiss_forwarding_hint", &flow, || {
            self.update_progress(|_, progress| {
                progress.dismiss_hint();
                info!("hint dismissed");
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// The forwarded OTP for the pending challenge (sent after VTOP's time for it), else one
    /// sent since `since` (unix seconds, the phone's clock), if one is in the inbox; for the OTP
    /// prompt, which calls it every few seconds. Never logs the code.
    pub async fn fetch_forwarded_otp(
        &self,
        flow: String,
        since: i64,
    ) -> Result<Option<String>, CoreError> {
        traced("fetch_forwarded_otp", &flow, async {
            if !self.feature_flags().mail_forwarding {
                return Err(CoreError::ForwardingOff {
                    kind: ForwardingOffKind::NotSetUp,
                    reason: "Mail forwarding isn't available right now.".into(),
                });
            }
            let pending = match self.current() {
                Ok(slot) => slot.read().await.client.otp_issued_at(),
                Err(_) => None,
            };
            let (since, slack) = otp_window(pending, since);
            let payload = self.pull(&flow).await?;
            let code = payload.as_ref().and_then(|p| p.otp_since(since, slack));
            info!(found = code.is_some(), "forwarded otp");
            Ok(code.map(str::to_string))
        })
        .await
    }

    /// Takes this phone off its address and forgets it. The edge deletes the address when no
    /// other phone uses it; mail forwarded to it is rejected from then on.
    pub async fn turn_off_forwarding(&self, flow: String) -> Result<(), CoreError> {
        traced(
            "turn_off_forwarding",
            &flow,
            self.leave_forwarding(&flow, false),
        )
        .await
    }

    /// Rejoins an address kept from the v2 edge, proving who the student is once (the proof sends
    /// no cookie). Does nothing once joined, without an address, or for one on another server.
    pub async fn keep_forwarding(&self, flow: String) -> Result<(), CoreError> {
        traced("keep_forwarding", &flow, async {
            if !self.feature_flags().mail_forwarding {
                return Ok(());
            }
            // At an open nobody asked for forwarding: no sheet, only an answer given already.
            let prove = self.identity_shared().await;
            self.rejoin_kept(&flow, prove).await.map(drop)
        })
        .await
    }

    /// Takes this phone off the addresses a sign-out (or another student signing in) left
    /// behind. Best effort: an address not left yet stays queued for the next call.
    pub async fn leave_old_forwarding(&self, flow: String) -> Result<(), CoreError> {
        traced("leave_old_forwarding", &flow, async {
            self.send_kept_sign_out(&flow).await;
            self.leave_with_identity(&flow).await;
            Ok(())
        })
        .await
    }
}

impl Core {
    /// Pushes the current [`Forwarding`] view into [`crate::shell::ShellHub`].
    pub(crate) fn push_forwarding(&self) {
        self.events.shell.set_forwarding(self.forwarding_view());
    }

    /// The saved address; Off without one (or with a file that doesn't read).
    fn mailbox_state(&self) -> MailboxState {
        let Some(stored) = self.read::<StoredMailbox>(FILE) else {
            return MailboxState::Off;
        };
        MailboxState::from_stored(stored, &self.progress()).unwrap_or_else(|error| {
            warn!(error, "forwarding.json not used");
            MailboxState::Off
        })
    }

    /// Saves `state`; Off removes the file. The caller holds `Locks::forwarding` and calls
    /// [`Core::push_forwarding`] AFTER releasing it (avoiding L3 → L2 inversion into `Core::slot`).
    fn store_mailbox(&self, state: &MailboxState) {
        let Some(stored) = state.stored() else {
            self.remove_file(FILE);
            self.remove_file(PROGRESS_FILE);
            return;
        };
        self.write(FILE, &stored);
        if let Some(updated) = self
            .progress()
            .sync_newer_confirmation(&stored.id, state.newer_confirmation())
        {
            self.write(PROGRESS_FILE, &updated);
        }
    }

    async fn rejoin_kept(&self, flow: &str, prove: bool) -> Result<RejoinOutcome, CoreError> {
        let state = self.mailbox_state();
        let Some(id) = state
            .kept_rejoin_id(&self.forwarding_server())
            .map(str::to_owned)
        else {
            return Ok(RejoinOutcome::Later);
        };
        let outcome = self.rejoin(flow, &id, false, prove).await?;
        if outcome == RejoinOutcome::NoAddress {
            self.forget_forwarding(&id);
        }
        Ok(outcome)
    }

    /// The saved state through `next`, under the forwarding lock; written only when it changed.
    fn update_mailbox(&self, next: impl FnOnce(MailboxState) -> MailboxState) -> MailboxState {
        let (after, changed) = {
            let _lock = self
                .shared
                .locks
                .forwarding
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let before = self.mailbox_state();
            let after = next(before.clone());
            let changed = after != before;
            if changed {
                self.store_mailbox(&after);
            }
            (after, changed)
        };
        if changed {
            self.push_forwarding();
        }
        after
    }

    /// Saves the address `mail:register` gave while `slot` was signed in, unless this phone got
    /// one meanwhile. Checks `slot` in strict L2 (`self.slot`) → L3 (`locks.forwarding`) order.
    fn save_new_mailbox(&self, slot: &Arc<Slot>, mailbox: Mailbox) -> Result<(), CoreError> {
        let saved = {
            let Some(_lock) = self.lock_forwarding_if_current(slot) else {
                // Signed out (or another student signed in) during the call: this install is on
                // the address now, and the next student mustn't get its OTPs.
                info!("signed out while setting up: address queued to leave");
                self.queue_leave_of(&mailbox);
                return Err(CoreError::NotSignedIn);
            };
            if self.mailbox_state() != MailboxState::Off {
                info!("set up meanwhile");
                false
            } else {
                // A progress file left for this id (a crash, or an older app) isn't this setup's.
                self.remove_file(PROGRESS_FILE);
                self.store_mailbox(&MailboxState::Joined {
                    mailbox,
                    setup: Setup::NEW,
                });
                info!("forwarding address set up");
                true
            }
        };
        if saved {
            self.push_forwarding();
        }
        Ok(())
    }

    async fn rejoin(
        &self,
        flow: &str,
        from: &str,
        joined: bool,
        prove: bool,
    ) -> Result<RejoinOutcome, CoreError> {
        let args = if joined {
            json!({ "fromId": from })
        } else {
            json!({})
        };
        let body = match self
            .account_call(
                flow,
                Kind::Mutation,
                "mail:join",
                "Keep mail forwarding",
                prove,
                args,
            )
            .await
        {
            Ok(answer) => answer?,
            Err(CoreError::ConsentDenied | CoreError::NotSignedIn | CoreError::RegnoNotShared) => {
                info!("no identity yet: rejoined later");
                return Ok(RejoinOutcome::Later);
            }
            Err(error) => return Err(error),
        };
        if body.is_null() {
            info!("the student has no address any more");
            return Ok(RejoinOutcome::NoAddress);
        }
        let to = Mailbox {
            server: self.forwarding_server(),
            id: string_field(&body, "id")?,
            address: string_field(&body, "address")?,
        };
        let mut applied = false;
        self.update_mailbox(|state| {
            let (next, outcome) = state.rejoined(from, to);
            match outcome {
                RejoinApply::MovedAddress => {
                    warn!("rejoined a different address");
                    applied = true;
                }
                RejoinApply::KeptAddress => applied = true,
                RejoinApply::Unchanged => {}
            }
            next
        });
        if applied {
            info!("forwarding address rejoined");
            Ok(RejoinOutcome::Joined)
        } else {
            info!("forwarding changed meanwhile, not rejoined");
            Ok(RejoinOutcome::Later)
        }
    }

    /// Queues this phone's address to be left; called before the student's files are forgotten.
    pub(crate) fn queue_leave(&self) {
        let _lock = self
            .shared
            .locks
            .forwarding
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(mailbox) = self.mailbox_state().mailbox() {
            self.queue_leave_of(mailbox);
        }
    }

    fn queue_leave_of(&self, mailbox: &Mailbox) {
        let _lock = self
            .shared
            .locks
            .forwarding_leave
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut queue = self.read::<Vec<LeaveEntry>>(LEAVE_FILE).unwrap_or_default();
        if !queue.iter().any(|leave| leave.id == mailbox.id) {
            queue.push(LeaveEntry {
                server: mailbox.server.clone(),
                id: mailbox.id.clone(),
            });
            self.write(LEAVE_FILE, &queue);
            info!("address queued to leave");
        }
    }

    /// [`Core::leave_queued`] as the student this install proved to be, never proving.
    pub(crate) async fn leave_with_identity(&self, flow: &str) {
        match self
            .identity(flow, "Leave an old forwarding address", false)
            .await
        {
            Ok(()) => self.leave_queued(flow).await,
            Err(error) => info!(%error, "old addresses wait for an identity"),
        }
    }

    /// Leaves the queued addresses with the JWT already set; one that fails stays queued.
    pub(crate) async fn leave_queued(&self, flow: &str) {
        let queue = self.read::<Vec<LeaveEntry>>(LEAVE_FILE).unwrap_or_default();
        let current_server = self.forwarding_server();
        let mut done = Vec::new();
        for leave in queue {
            let active = self.mailbox_state();
            match decide_queued_leave(&leave, active.id(), &current_server) {
                QueuedLeaveAction::DropActive => {
                    done.push(leave);
                    continue;
                }
                QueuedLeaveAction::DropOtherServer => {
                    info!("old address on another server dropped");
                    done.push(leave);
                    continue;
                }
                QueuedLeaveAction::Send => {}
            }
            let body = json!({ "id": leave.id });
            match self
                .jwt_call(flow, Kind::Mutation, "mail:leave", body)
                .await
            {
                Ok(_) => info!("left an old address"),
                Err(error) if error.is(&ServerCode::MailboxNotFound) => {
                    info!("old address already gone");
                }
                Err(error) => {
                    warn!(code = error.code(), "old address not left yet");
                    continue;
                }
            }
            done.push(leave);
        }
        if done.is_empty() {
            return;
        }
        let _lock = self
            .shared
            .locks
            .forwarding_leave
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut queue = self.read::<Vec<LeaveEntry>>(LEAVE_FILE).unwrap_or_default();
        queue.retain(|leave| !done.contains(leave));
        if queue.is_empty() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a file already gone is the goal"
            )]
            let _ = self.shared.fs.remove_file(&self.at(LEAVE_FILE));
        } else {
            self.write(LEAVE_FILE, &queue);
        }
    }

    /// The address is kept to rejoin: the server doesn't know this install on it yet.
    pub(crate) fn forwarding_rejoining(&self) -> bool {
        self.mailbox_state().is_needs_rejoin()
    }

    /// Promotes a `NeedsRejoin` address `id` to `Joined` (keeping its setup) once the server
    /// answers a call for it, proving this install is already on it.
    pub(crate) fn promote_joined(&self, id: &str) {
        self.update_mailbox(|state| {
            let (next, promoted) = state.promote_joined(id);
            if promoted {
                info!("on the address: rejoined");
            }
            next
        });
    }

    /// This phone's address as `(server, mailbox id, address)`, if it has one.
    pub(crate) fn saved_mailbox(&self) -> Option<(String, String, String)> {
        self.mailbox_state().mailbox().map(|mailbox| {
            (
                mailbox.server.clone(),
                mailbox.id.clone(),
                mailbox.address.clone(),
            )
        })
    }

    /// Takes this phone off its address (deleting it for every phone with `everywhere`) and
    /// forgets it here.
    pub(crate) async fn leave_forwarding(
        &self,
        flow: &str,
        everywhere: bool,
    ) -> Result<(), CoreError> {
        let state = self.mailbox_state();
        let Some(id) = state.id().map(str::to_string) else {
            return Ok(());
        };
        let rejoining = state.is_needs_rejoin();
        let body = json!({ "id": id, "everywhere": everywhere });
        match self
            .device_call(flow, Kind::Mutation, "mail:remove", body)
            .await
        {
            Ok(_) => info!(everywhere, "left the address"),
            Err(error) => match leave_error_action(error.server_code(), rejoining, everywhere) {
                LeaveErrorAction::ForgetAlreadyGone => {
                    info!(code = error.code(), "address already gone");
                }
                LeaveErrorAction::ForgetNotOnAddress => {
                    info!("not on the address: forgotten here");
                }
                LeaveErrorAction::Fail => return Err(error.into()),
            },
        }
        self.forget_forwarding(&id);
        Ok(())
    }

    fn forwarding_view(&self) -> Forwarding {
        let state = self.mailbox_state();
        let progress = self.progress();
        let profile = self.read_kept::<StudentProfile>(&format!("{PAGES}/{}", spec::PROFILE.file));
        let regno = self.mail_regno(profile.as_ref());
        view_enriched(&state, &progress, regno.as_deref(), profile.as_ref())
    }

    fn mail_regno(&self, profile: Option<&StudentProfile>) -> Option<String> {
        #[derive(Deserialize)]
        struct Named {
            username: String,
            #[serde(default)]
            registration_number: Option<String>,
        }
        let student = self.student();
        let account = self.saved_account_identity();
        let session = self.read::<Named>(crate::SESSION);
        let server = self.forwarding_server();
        let device = self.device();
        resolve_mail_regno(MailRegnoInput {
            student: student.as_deref(),
            account_username: account.as_ref().map(|(username, _)| username.as_str()),
            account_regno: account.as_ref().and_then(|(_, regno)| regno.as_deref()),
            session_username: session.as_ref().map(|s| s.username.as_str()),
            session_regno: session
                .as_ref()
                .and_then(|s| s.registration_number.as_deref()),
            profile_regno: profile.map(|p| p.registration_number.as_str()),
            refresh_server: device.refresh.as_ref().map(|r| r.server.as_str()),
            refresh_regno: device.refresh.as_ref().map(|r| r.regno.as_str()),
            current_server: &server,
            demo_username: crate::demo::USERNAME,
        })
    }

    fn progress(&self) -> Progress {
        self.read::<Progress>(PROGRESS_FILE).unwrap_or_default()
    }

    fn update_progress(&self, next: impl FnOnce(&MailboxState, &mut Progress)) {
        let changed = {
            let _lock = self
                .shared
                .locks
                .forwarding
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let state = self.mailbox_state();
            let Some(id) = state.id() else {
                return;
            };
            let mut progress = self.progress().for_id(id);
            let before = progress.clone();
            next(&state, &mut progress);
            let changed = progress != before;
            if changed {
                self.write(PROGRESS_FILE, &progress);
            }
            changed
        };
        if changed {
            self.push_forwarding();
        }
    }

    /// The latest box in this phone's inbox, opened and recorded; None without an address, a
    /// box, or one that opens. An address the edge no longer knows is forgotten here.
    async fn pull(&self, flow: &str) -> Result<Option<MailPayload>, CoreError> {
        let mut rejoined = false;
        loop {
            let state = self.mailbox_state();
            let joined = state.is_joined();
            let Some(id) = state.id().map(str::to_string) else {
                return Err(CoreError::ForwardingOff {
                    kind: ForwardingOffKind::NotSetUp,
                    reason: "Mail forwarding is off.".into(),
                });
            };
            let error = match self
                .device_call(flow, Kind::Query, "mail:inbox", json!({ "id": id }))
                .await
            {
                Ok(inbox) => {
                    if !joined {
                        self.promote_joined(&id);
                    }
                    return Ok(self.open_inbox(&id, &inbox));
                }
                Err(error) => error,
            };
            match pull_error_action(error.server_code(), rejoined) {
                PullErrorAction::TryRejoin => {
                    match Box::pin(self.rejoin(flow, &id, joined, false)).await {
                        Ok(outcome) => match after_rejoin_action(outcome) {
                            AfterRejoinAction::RetryInbox => {
                                rejoined = true;
                                continue;
                            }
                            AfterRejoinAction::ForgetAndFail(err) => {
                                self.forget_forwarding(&id);
                                return Err(err);
                            }
                            AfterRejoinAction::Fail(err) => return Err(err),
                        },
                        Err(err) => return Err(err),
                    }
                }
                PullErrorAction::ForgetAndFail(err) => {
                    self.forget_forwarding(&id);
                    return Err(err);
                }
                PullErrorAction::Fail(err) => return Err(err),
                PullErrorAction::Passthrough => return Err(error.into()),
            }
        }
    }

    fn open_inbox(&self, id: &str, inbox: &Value) -> Option<MailPayload> {
        let seal_secret = &self.device().seal_secret;
        let kept_confirmation = inbox
            .get("confirmation")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .and_then(|sealed| open_box(seal_secret, id, sealed));
        if kept_confirmation.is_some() {
            debug!("gmail confirmation kept on the edge");
        }
        let latest = inbox
            .get("sealed")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .and_then(|sealed| open_box(seal_secret, id, sealed));
        if let Some(payload) = &latest {
            info!(
                kind = payload.kind(),
                sent_at = payload.sent_at(),
                "forwarded mail"
            );
        } else {
            debug!("inbox empty");
        }
        let update = InboxUpdate {
            kept_confirmation,
            latest: latest.clone(),
            confirmed_at: inbox.get("confirmedAt").and_then(Value::as_i64),
            last_otp_at: inbox.get("lastOtpAt").and_then(Value::as_i64),
        };
        self.update_mailbox(|state| state.apply_inbox(id, &update));
        latest
    }

    /// This install is signed out of the server, the student's account and address staying:
    /// the address is kept to rejoin once they share their registration number again.
    pub(crate) fn unjoin_forwarding(&self) {
        let state = self.update_mailbox(MailboxState::unjoined);
        if state.is_needs_rejoin() {
            info!("forwarding kept to rejoin");
        }
    }

    pub(crate) fn forget_any_forwarding(&self) {
        if let Some(id) = self.mailbox_state().id() {
            self.forget_forwarding(id);
        }
    }

    pub(crate) fn forget_forwarding(&self, id: &str) {
        self.update_mailbox(|state| {
            let (next, forgotten) = state.forget_if_id(id);
            if forgotten {
                info!("forwarding forgotten");
            }
            next
        });
    }
}

#[cfg(test)]
mod tests;
