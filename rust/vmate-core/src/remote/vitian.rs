//! VITian-AP, the college's own app, as a backup for VTOP. The student links it once with the
//! saved password and an emailed OTP; from then on, while VTOP is down or wants a new sign-in,
//! the pages of [`is_supported_spec`] come from VITian's server, mapped into VTOP's page types by
//! [`vitian_proto`]. VTOP stays first whenever it has a live session, and is asked as always when
//! VITian has no answer. Offered only where VITian takes the account ([`vitian_available`]), and
//! off until linked.
//!
//! Requests go straight to the college's server, never through the proxy or our servers. The API
//! key is sealed in [`FILE`] and never logged.

use std::fmt;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{info, warn};
use vitian_proto::wire::{
    AllDayTimetableResponse, AttendanceCalculatorResponse, AttendanceViewResponse,
    ExamScheduleResponse, LoginResponse, MarksResponse, RegisteredCoursesResponse,
    SemesterListResponse, StudentRequest, SubmitOtpResponse, decode_ack, plain_body,
};
use vitian_proto::{
    APP_LOGIN_PATH, AuthRequest, Endpoint, VITIAN_ORIGIN, VitianAttendanceMeta, VitianError,
    build_headers, decode, fill_marks_faculty, map_attendance, map_exam_schedule,
    map_full_attendance, map_marks, map_mentor, map_semesters, map_timetable,
};
use vtop_client::VtopError;
use vtop_client::client::{Hop, TransportError};
use vtop_client::spec::{self, PageSpec, Query};
use vtop_client::types::{
    AttendanceData, ExamScheduleData, FullAttendanceData, MarksData, MentorData, SemesterData,
    TimetableData,
};

use crate::store::account::SavedPassword;
use crate::{Core, PAGES, SEMESTERS, Shared, Slot, demo, traced, transport};
use vmate_domain::client_config::SCOPE_VITIAN_BACKUP;
use vmate_domain::foundations::secret::SecretString;
use vmate_domain::policy::problem::{CoreError, OtpRejection};
use vmate_domain::policy::source_plan::{
    DataSource, SourcePlan, is_fallback_eligible, is_supported_spec,
};
use vmate_domain::vitian::{VitianBackup, VitianStatus, vitian_available};

const SECRET_NAME: &str = "vitian_session";
/// Where [`crate::SecretBox`] keeps [`SECRET_NAME`].
pub(crate) const FILE: &str = "vitian_session.sealed";
/// Beside a semester's pages: the ids its class-by-class attendance is asked for with.
const META: &str = "vitian_attendance_meta.json";

const TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Reuse `studentRegisteredCourse` across a multi-page VITian fallback sweep.
const REGISTERED_COURSES_TTL_S: i64 = 60;
/// Throttle `ShellView` updates for `last_used_at` so a multi-page sweep pushes once.
const LAST_USED_PUSH_INTERVAL_S: i64 = 60;

/// Outcome of attempting a page read through the VITian backup path without forcing a VTOP relogin.
pub(crate) enum SecondaryOutcome<T> {
    Served(T),
    UseVtop,
    VtopNeedsRelogin { slot: Arc<Slot>, seen_logins: u64 },
    VtopFailed(CoreError),
}

/// [`FILE`]'s JSON, sealed.
#[derive(Serialize, Deserialize)]
struct Stored {
    reg_no: String,
    appl_no: String,
    url_path: String,
    api_key: String,
    fcm_token: String,
    /// Unix seconds.
    linked_at: i64,
    enabled: bool,
    /// VITian ended the session; persisted so restarts don't burn another 401 before asking to renew.
    #[serde(default)]
    expired: bool,
}

/// A linked VITian session.
#[derive(Clone)]
struct Link {
    reg_no: String,
    appl_no: String,
    url_path: String,
    api_key: SecretString,
    fcm_token: SecretString,
    linked_at: i64,
    enabled: bool,
    /// VITian ended it; persisted in [`Stored`] until renewed or disconnected.
    expired: bool,
}

impl From<Stored> for Link {
    fn from(stored: Stored) -> Self {
        Self {
            reg_no: stored.reg_no,
            appl_no: stored.appl_no,
            url_path: stored.url_path,
            api_key: stored.api_key.into(),
            fcm_token: stored.fcm_token.into(),
            linked_at: stored.linked_at,
            enabled: stored.enabled,
            expired: stored.expired,
        }
    }
}

impl From<&Link> for Stored {
    fn from(link: &Link) -> Self {
        Self {
            reg_no: link.reg_no.clone(),
            appl_no: link.appl_no.clone(),
            url_path: link.url_path.clone(),
            api_key: link.api_key.expose().to_owned(),
            fcm_token: link.fcm_token.expose().to_owned(),
            linked_at: link.linked_at,
            enabled: link.enabled,
            expired: link.expired,
        }
    }
}

/// A sign-in VITian mailed an OTP for.
#[derive(Clone)]
struct Pending {
    /// As `login` gave it: VITian takes the OTP under no other spelling.
    reg_no: String,
    appl_no: String,
    fcm_token: SecretString,
    /// Unix seconds.
    issued_at: u64,
    message: String,
}

/// The core's VITian state ([`Shared::vitian`]).
#[derive(Default)]
pub(crate) struct State {
    /// [`FILE`] was read (or there is nothing to read any more).
    loaded: bool,
    /// Bumped when the student leaves, so an answer still on its way is dropped.
    students: u64,
    /// Bumped on every shell-visible mutation so `push_vitian` only re-reads on concurrent changes.
    epoch: u64,
    link: Option<Link>,
    pending: Option<Pending>,
    plan: SourcePlan,
    /// Throttled `last_used_at` reported by both `ShellView` and [`Core::vitian_backup`].
    last_used_shown: Option<i64>,
    /// Short-lived cache of `studentRegisteredCourse` across a multi-page fallback sweep.
    registered_courses: Option<(i64, RegisteredCoursesResponse)>,
}

impl Shared {
    fn vitian(&self) -> MutexGuard<'_, State> {
        self.vitian.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The student left: their session and what is known of their sources go. [`FILE`] itself is
/// one of [`crate::STUDENT_FILES`].
pub(crate) fn forget(shared: &Shared) {
    let mut state = shared.vitian();
    *state = State {
        loaded: true,
        students: state.students.wrapping_add(1),
        epoch: state.epoch.wrapping_add(1),
        ..State::default()
    };
}

/// Why a call to VITian gave nothing.
enum Failed {
    Transport(TransportError),
    Vitian(VitianError),
}

impl From<TransportError> for Failed {
    fn from(error: TransportError) -> Self {
        Self::Transport(error)
    }
}

impl From<VitianError> for Failed {
    fn from(error: VitianError) -> Self {
        Self::Vitian(error)
    }
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(error) => error.fmt(f),
            Self::Vitian(error) => error.fmt(f),
        }
    }
}

fn other(reason: &str) -> CoreError {
    CoreError::Other {
        reason: reason.into(),
    }
}

/// VITian's own words, else `ours`.
fn words(theirs: String, ours: &str) -> String {
    if theirs.is_empty() {
        ours.into()
    } else {
        theirs
    }
}

impl From<Failed> for CoreError {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::Transport(TransportError::Connect(_)) => Self::Offline,
            Failed::Vitian(VitianError::Rejected(theirs)) => Self::Other {
                reason: words(theirs, "VITian didn't accept that. Try again in a moment."),
            },
            failed => {
                warn!(error = %failed, "vitian sign-in failed");
                other("VITian isn't responding right now. Try again in a moment.")
            }
        }
    }
}

/// Linking, for the settings screen.
impl Core {
    /// The backup as the shell shows it.
    pub fn vitian_backup(&self) -> VitianBackup {
        let (backup, loaded_link) = self.vitian_backup_snapshot_inner(true);
        if loaded_link {
            self.push_vitian_loaded(false);
        }
        backup
    }

    /// Signs in to VITian with the saved VTOP password; VITian mails an OTP for
    /// [`Core::vitian_submit_otp`].
    pub async fn vitian_connect(&self, flow: String) -> Result<(), CoreError> {
        traced("vitian_connect", &flow, async {
            if self.is_demo() {
                return Err(demo::unavailable());
            }
            if !self.feature_flags().vitian_backup {
                return Err(other("VITian backup isn't available right now."));
            }
            self.require_scope(SCOPE_VITIAN_BACKUP)?;
            let _turn = self.shared.locks.vitian.lock().await;
            self.vitian_load();
            let (students, linked) = {
                let state = self.shared.vitian();
                let token = state.link.as_ref().map(|link| link.fcm_token.clone());
                (state.students, token)
            };
            let regno = self
                .vitian_regno()
                .ok_or_else(|| other("VITian backup isn't available for this account."))?;
            let saved = self.read_account().ok_or(CoreError::NotSignedIn)?;
            if saved.rejected {
                // Each wrong password counts towards locking the account.
                return Err(CoreError::InvalidCredentials);
            }
            let password = match saved.password {
                SavedPassword::Open(password) => password,
                SavedPassword::Locked => return Err(CoreError::PasswordLocked),
                SavedPassword::Gone => return Err(CoreError::NotSignedIn),
            };
            // VITian wants a push token: a random one, never the app's, so it can't reach
            // this phone.
            let fcm_token = linked.unwrap_or_else(|| {
                let random = vmate_shared::tokens::hash(&vmate_shared::device_sig::generate_seed());
                random.chars().take(32).collect::<String>().into()
            });
            let request =
                AuthRequest::login(&saved.username, password.expose(), fcm_token.expose())
                    .map_err(Failed::from)?;
            let (status, body) = self.vitian_auth(&request).await?;
            let login = LoginResponse::decode(status, &body).map_err(Failed::from)?;
            if !login.reg_no.eq_ignore_ascii_case(&regno) {
                return Err(other("VITian signed in a different student."));
            }
            let pending = Pending {
                reg_no: login.reg_no.0,
                appl_no: login.student_application_number.0,
                fcm_token,
                issued_at: self.shared.unix_now().unsigned_abs(),
                message: login.otp_msg.0,
            };
            {
                let mut state = self.shared.vitian();
                if state.students != students {
                    return Err(CoreError::NotSignedIn);
                }
                state.pending = Some(pending);
                state.epoch = state.epoch.wrapping_add(1);
            }
            info!("vitian otp sent");
            self.push_vitian();
            Ok(())
        })
        .await
    }

    /// Finishes [`Core::vitian_connect`] and turns the backup on. A wrong code
    /// ([`OtpRejection::Wrong`]) leaves the sign-in open for another try.
    pub async fn vitian_submit_otp(&self, flow: String, code: String) -> Result<(), CoreError> {
        traced("vitian_submit_otp", &flow, async {
            let _turn = self.shared.locks.vitian.lock().await;
            let (students, pending) = self.vitian_pending()?;
            let request =
                AuthRequest::submit_otp(&pending.reg_no, &code, pending.fcm_token.expose());
            let (status, body) = self.vitian_auth(&request).await?;
            let signed_in = match SubmitOtpResponse::decode(status, &body) {
                Ok(signed_in) => signed_in,
                Err(VitianError::Rejected(theirs)) => {
                    return Err(CoreError::OtpRejected {
                        kind: OtpRejection::Wrong,
                        reason: words(
                            theirs,
                            "That code didn't work. Check the newest email and try again.",
                        ),
                    });
                }
                Err(error) => return Err(Failed::from(error).into()),
            };
            // The code is spent, whether or not the link can be saved.
            {
                let mut state = self.shared.vitian();
                state.pending = None;
                state.epoch = state.epoch.wrapping_add(1);
            }
            let kept = self.vitian_keep(
                students,
                Link {
                    reg_no: pending.reg_no,
                    appl_no: pending.appl_no,
                    url_path: signed_in.url_path.0,
                    api_key: signed_in.api_key.0.into(),
                    fcm_token: pending.fcm_token,
                    linked_at: self.shared.unix_now(),
                    enabled: true,
                    expired: false,
                },
            );
            self.push_vitian();
            kept?;
            info!("vitian linked");
            Ok(())
        })
        .await
    }

    /// Has VITian mail a new code for the open sign-in.
    pub async fn vitian_resend_otp(&self, flow: String) -> Result<(), CoreError> {
        traced("vitian_resend_otp", &flow, async {
            let _turn = self.shared.locks.vitian.lock().await;
            let (_, pending) = self.vitian_pending()?;
            let request = AuthRequest::resend_otp(&pending.reg_no, pending.fcm_token.expose());
            let (status, body) = self.vitian_auth(&request).await?;
            decode_ack(status, &body).map_err(Failed::from)?;
            let now = self.shared.unix_now().unsigned_abs();
            // None: cancelled meanwhile.
            {
                let mut state = self.shared.vitian();
                if let Some(pending) = &mut state.pending {
                    pending.issued_at = now;
                    state.epoch = state.epoch.wrapping_add(1);
                }
            }
            self.push_vitian();
            Ok(())
        })
        .await
    }

    /// Drops the open sign-in; a link from before stays.
    pub fn vitian_cancel_otp(&self, flow: String) {
        crate::span("vitian_cancel_otp", &flow).in_scope(|| {
            let changed = {
                let mut state = self.shared.vitian();
                let had = state.pending.take().is_some();
                if had {
                    state.epoch = state.epoch.wrapping_add(1);
                }
                had
            };
            if changed {
                self.push_vitian();
            }
        });
    }

    /// Turns the backup on or off, keeping the link.
    pub async fn vitian_set_enabled(&self, flow: String, enabled: bool) -> Result<(), CoreError> {
        traced("vitian_set_enabled", &flow, async {
            if self.is_demo() {
                return Err(demo::unavailable());
            }
            if !self.feature_flags().vitian_backup {
                return Err(other("VITian backup isn't available right now."));
            }
            let _turn = self.shared.locks.vitian.lock().await;
            self.vitian_load();
            let (students, link) = {
                let state = self.shared.vitian();
                (state.students, state.link.clone())
            };
            let link = link.ok_or_else(|| other("Connect VITian first."))?;
            self.vitian_keep(students, Link { enabled, ..link })?;
            info!(enabled, "vitian backup");
            self.push_vitian();
            Ok(())
        })
        .await
    }

    /// Signs out of VITian (best effort) and forgets the link.
    pub async fn vitian_disconnect(&self, flow: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "disconnecting always ends disconnected here"
        )]
        let _ = traced("vitian_disconnect", &flow, async {
            if self.is_demo() {
                // In the demo preview, the link is the saved student's.
                return Err(demo::unavailable());
            }
            let _turn = self.shared.locks.vitian.lock().await;
            self.vitian_log_out().await;
            forget(&self.shared);
            self.remove_file(FILE);
            self.push_vitian();
            Ok(())
        })
        .await;
    }
}

impl Core {
    /// Reads the current snapshot; when `load` is true, returns `true` in the second element if
    /// `vitian_load()` just loaded a sealed link into memory (so callers can sync `ShellHub`).
    fn vitian_backup_snapshot_inner(&self, load: bool) -> (VitianBackup, bool) {
        let (_, _, backup, loaded_link) = self.vitian_backup_with_epochs(load);
        (backup, loaded_link)
    }

    /// Reads `(account_epoch, vitian_epoch)` alongside the snapshot so [`Core::push_vitian_loaded`]
    /// only re-reads when account or VITian state moved concurrently.
    fn vitian_backup_with_epochs(&self, load: bool) -> (u64, u64, VitianBackup, bool) {
        let account_epoch = self
            .shared
            .account_epoch
            .load(std::sync::atomic::Ordering::Acquire);
        let Some(regno) = self.vitian_regno() else {
            let vitian_epoch = self.shared.vitian().epoch;
            return (account_epoch, vitian_epoch, VitianBackup::default(), false);
        };
        let loaded_link = if load { self.vitian_load() } else { false };
        let state = self.shared.vitian();
        // A link left by another student is not this one's.
        let link = state
            .link
            .as_ref()
            .filter(|link| link.reg_no.eq_ignore_ascii_case(&regno));
        let backup = VitianBackup {
            available: true,
            enabled: link.is_some_and(|link| link.enabled),
            status: match (&state.pending, link) {
                (Some(pending), _) => VitianStatus::AwaitingOtp {
                    issued_at: pending.issued_at,
                    message: pending.message.clone(),
                },
                (None, Some(link)) if link.expired => VitianStatus::Expired {
                    linked_at: link.linked_at,
                },
                (None, Some(link)) => VitianStatus::Connected {
                    linked_at: link.linked_at,
                },
                (None, None) => VitianStatus::Disconnected,
            },
            last_used_at: state.last_used_shown,
        };
        (account_epoch, state.epoch, backup, loaded_link)
    }

    /// Puts [`Core::vitian_backup`] in the shell, loading the sealed session if needed.
    pub(crate) fn push_vitian(&self) {
        self.push_vitian_loaded(true);
    }

    /// Puts the VITian backup snapshot in the shell; retries only when account or VITian state
    /// changed concurrently while publishing.
    pub(crate) fn push_vitian_loaded(&self, load: bool) {
        loop {
            let (account_epoch, vitian_epoch, backup, _) = self.vitian_backup_with_epochs(load);
            self.events.shell.set_vitian(backup);
            let now_account = self
                .shared
                .account_epoch
                .load(std::sync::atomic::Ordering::Acquire);
            let now_vitian = self.shared.vitian().epoch;
            if now_account == account_epoch && now_vitian == vitian_epoch {
                return;
            }
        }
    }

    /// Spawns background warmup of `vitian_session.sealed` when unloaded and eligible.
    /// No-op during `Core::open` (before `self.me` is installed), so startup never blocks on a
    /// second Keystore IPC or crowds the single async worker before `AppPhase::Ready`.
    pub(crate) fn schedule_vitian_warm(&self) {
        if self.shared.vitian().loaded || self.vitian_regno().is_none() {
            return;
        }
        // No sealed file on disk means no Keystore work is needed; mark loaded without spawning.
        if !self.shared.fs.exists(&self.at(FILE)) {
            let mut state = self.shared.vitian();
            if !state.loaded {
                state.loaded = true;
                state.epoch = state.epoch.wrapping_add(1);
            }
            return;
        }
        let Some(weak) = self.me.get().cloned() else {
            return;
        };
        self.schedule
            .runtime
            .spawn("vitian.warm", async move {
                if let Some(core) = weak.upgrade() {
                    core.warm_vitian();
                }
            })
            .detach();
    }

    /// Loads the sealed VITian session off the startup critical path and refreshes the shell.
    pub(crate) fn warm_vitian(&self) {
        if self.vitian_regno().is_some() {
            self.vitian_load();
            self.push_vitian();
        }
    }

    /// Drops evictable in-memory VITian caches on OS memory pressure.
    pub(crate) fn clear_vitian_cache(&self) {
        self.shared.vitian().registered_courses = None;
    }

    /// VTOP answered or took a sign-in: it comes first again.
    pub(crate) fn vtop_answered(&self) {
        let now = self.shared.unix_now();
        self.shared.vitian().plan.on_vtop_ok(now);
        self.clear_offline_probe();
    }

    /// Ends the link's session on VITian's server, best effort. The phone's copy stays.
    pub(crate) async fn vitian_log_out(&self) {
        self.vitian_load();
        let Some(link) = self
            .shared
            .vitian()
            .link
            .clone()
            .filter(|link| !link.expired)
        else {
            return;
        };
        let done = async {
            let (status, body) = self.vitian_ask(&link, Endpoint::LogOut).await?;
            Ok::<_, Failed>(decode_ack(status, &body)?)
        };
        match done.await {
            Ok(()) => info!("signed out of vitian"),
            Err(error) => info!(%error, "not signed out of vitian"),
        }
    }

    /// The signed-in student's regno, when VITian is enabled by feature flag and can back this
    /// account up.
    fn vitian_regno(&self) -> Option<String> {
        if !self.feature_flags().vitian_backup {
            return None;
        }
        let username = self.student()?;
        let regno = self.saved_regno_of(&username);
        vitian_available(&username, regno.as_deref(), username == demo::USERNAME)
            .then_some(regno)
            .flatten()
    }

    /// Reads [`FILE`] once; a Keystore that fails just now is asked again next time.
    /// Returns `true` if a sealed link was newly loaded into memory.
    fn vitian_load(&self) -> bool {
        if self.shared.vitian().loaded {
            return false;
        }
        let Some(secrets) = &self.shared.secrets else {
            let mut state = self.shared.vitian();
            if !state.loaded {
                state.loaded = true;
                state.epoch = state.epoch.wrapping_add(1);
            }
            return false;
        };
        let link = match secrets.open(SECRET_NAME.into()) {
            Ok(bytes) => bytes
                .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok())
                .map(Link::from),
            Err(error) => {
                warn!(%error, "vitian link not opened");
                return false;
            }
        };
        let mut state = self.shared.vitian();
        if !state.loaded {
            let loaded_link = link.is_some();
            state.loaded = true;
            state.link = link;
            state.epoch = state.epoch.wrapping_add(1);
            return loaded_link;
        }
        false
    }

    /// Seals `link`, then uses it, unless the student it is for (`students`) left meanwhile.
    /// The caller holds `locks.vitian`.
    fn vitian_keep(&self, students: u64, link: Link) -> Result<(), CoreError> {
        let secrets = self.shared.secrets.as_ref();
        let bytes = serde_json::to_vec(&Stored::from(&link)).ok();
        let sealed = secrets
            .zip(bytes)
            .map(|(secrets, bytes)| secrets.seal(SECRET_NAME.into(), bytes));
        if !matches!(sealed, Some(Ok(()))) {
            warn!("vitian link not sealed");
            return Err(other("Couldn't save the VITian link. Try again."));
        }
        {
            let mut state = self.shared.vitian();
            if state.students == students {
                state.loaded = true;
                state.link = Some(link);
                state.registered_courses = None;
                state.epoch = state.epoch.wrapping_add(1);
                return Ok(());
            }
        }
        // Their sign-out removed the file before it was sealed again.
        self.remove_file(FILE);
        Err(CoreError::NotSignedIn)
    }

    /// Persists `expired = true` to [`FILE`] without clobbering a concurrent renew or sign-out.
    async fn vitian_persist_expired(&self, students: u64, expired_link: Link) {
        let _turn = self.shared.locks.vitian.lock().await;
        let still_same = {
            let state = self.shared.vitian();
            state.students == students
                && state
                    .link
                    .as_ref()
                    .is_some_and(|now| now.api_key == expired_link.api_key && now.expired)
        };
        if !still_same {
            return;
        }
        let Some(secrets) = self.shared.secrets.as_ref() else {
            return;
        };
        let Ok(bytes) = serde_json::to_vec(&Stored::from(&expired_link)) else {
            return;
        };
        if let Err(error) = secrets.seal(SECRET_NAME.into(), bytes) {
            warn!(%error, "vitian expired state not sealed");
        }
    }

    fn vitian_pending(&self) -> Result<(u64, Pending), CoreError> {
        let state = self.shared.vitian();
        let pending = state.pending.clone();
        Ok((
            state.students,
            pending.ok_or_else(|| other("That sign-in ended. Connect VITian again."))?,
        ))
    }

    /// One POST to VITian: its status and body.
    async fn vitian_post(
        &self,
        url: String,
        body: String,
        link: Option<&Link>,
    ) -> Result<(u16, String), Failed> {
        let http = match &self.shared.http {
            Some(http) => http.clone(),
            None => vtop_client::client::default_transport(&crate::dev::vtop_config(&self.shared))
                .map_err(|error| TransportError::Other(error.to_string()))?,
        };
        let started_ms = self.shared.runtime.clock().now_ms();
        let headers = build_headers(
            started_ms,
            link.map_or("", |link| link.api_key.expose()),
            link.map(|link| link.reg_no.as_str()),
        )?;
        let place = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .unwrap_or(&url)
            .split('?')
            .next()
            .unwrap_or(&url)
            .to_owned();
        let answer = match http
            .send(Hop {
                method: "POST".into(),
                url,
                headers,
                body: body.into_bytes(),
                timeout: TIMEOUT,
                connect_timeout: CONNECT_TIMEOUT,
                download_to: None,
                retry: true,
            })
            .await
        {
            Ok(answer) => answer,
            Err(error) => {
                let ms = (self.shared.runtime.clock().now_ms() - started_ms).max(0);
                warn!(target: "rust.network", "failed {place} {ms}ms: {error}");
                return Err(error.into());
            }
        };
        let status = answer.status;
        let body = answer.bytes().await?;
        let ms = (self.shared.runtime.clock().now_ms() - started_ms).max(0);
        info!(
            target: "rust.network",
            "response {place} {status} {}B {ms}ms",
            body.len()
        );
        Ok((status, String::from_utf8_lossy(&body).into_owned()))
    }

    async fn vitian_auth(&self, request: &AuthRequest) -> Result<(u16, String), Failed> {
        let url = format!("{VITIAN_ORIGIN}{APP_LOGIN_PATH}");
        self.vitian_post(url, request.body()?, None).await
    }

    async fn vitian_ask(&self, link: &Link, endpoint: Endpoint) -> Result<(u16, String), Failed> {
        let body = plain_body(&StudentRequest {
            appl_no: &link.appl_no,
        })?;
        self.vitian_post(endpoint.url(&link.url_path), body, Some(link))
            .await
    }

    async fn vitian_get<R: DeserializeOwned>(
        &self,
        link: &Link,
        endpoint: Endpoint,
    ) -> Result<R, Failed> {
        let (status, body) = self.vitian_ask(link, endpoint).await?;
        Ok(decode(status, &body)?)
    }
}

/// Pages.
impl Core {
    /// With the backup on, `spec`'s page without a new VTOP sign-in: from VTOP while its session
    /// lives, else from VITian. Tells [`Core::page_here`] whether VITian answered, VTOP already
    /// failed (skipping a redundant retry), VTOP only needs a relogin (skipping a wasted
    /// pre-relogin page fetch), or to use the normal VTOP path.
    pub(crate) async fn page_without_relogin<T: Serialize + DeserializeOwned + Send>(
        &self,
        spec: &PageSpec<T>,
        query: &Query<'_>,
        save: Option<&str>,
    ) -> Result<SecondaryOutcome<T>, CoreError> {
        if !is_supported_spec(spec.name) || !self.feature_flags().vitian_backup {
            return Ok(SecondaryOutcome::UseVtop);
        }
        // Fast path: once loaded, an inactive backup skips `vitian_regno()` / account reads.
        {
            let state = self.shared.vitian();
            if state.loaded
                && (state.pending.is_some()
                    || state
                        .link
                        .as_ref()
                        .is_none_or(|link| !link.enabled || link.expired))
            {
                return Ok(SecondaryOutcome::UseVtop);
            }
        }
        if !self.vitian_backup().is_active() {
            return Ok(SecondaryOutcome::UseVtop);
        }
        let slot = self.current()?;
        let now = self.shared.unix_now();
        let vtop_first = self.shared.vitian().plan.should_try_vtop_first(now);
        if vtop_first {
            self.ensure_proxy(&transport::flow()).await;
            let (result, seen_logins) = self.vtop_live(&slot, spec, query).await;
            match result {
                Ok(data) => {
                    if !self.is_current(&slot) {
                        return Err(CoreError::NotSignedIn);
                    }
                    self.keep_regno(&slot).await;
                    self.record_demo(spec.name, query.semester, query.args, &data);
                    info!(
                        source = DataSource::Vtop.log_name(),
                        spec = spec.name,
                        "page fetched from vtop"
                    );
                    return Ok(SecondaryOutcome::Served(data));
                }
                Err(VtopError::SessionExpired) => {
                    info!(reason = "session_expired", "vtop expired: asking vitian");
                    let data = self.vitian_page(&slot, spec, query, save).await;
                    if !self.is_current(&slot) {
                        return Err(CoreError::NotSignedIn);
                    }
                    return Ok(match data {
                        Some(data) => SecondaryOutcome::Served(data),
                        None => SecondaryOutcome::VtopNeedsRelogin { slot, seen_logins },
                    });
                }
                Err(error) => {
                    let error = self.vtop_error(error).await;
                    if !is_fallback_eligible(&error) {
                        return Err(error);
                    }
                    info!(error = error.kind(), "vtop failed: asking vitian");
                    let data = self.vitian_page(&slot, spec, query, save).await;
                    if !self.is_current(&slot) {
                        return Err(CoreError::NotSignedIn);
                    }
                    return Ok(match data {
                        Some(data) => SecondaryOutcome::Served(data),
                        None => SecondaryOutcome::VtopFailed(error),
                    });
                }
            }
        }
        let data = self.vitian_page(&slot, spec, query, save).await;
        if !self.is_current(&slot) {
            return Err(CoreError::NotSignedIn);
        }
        Ok(match data {
            Some(data) => SecondaryOutcome::Served(data),
            None => SecondaryOutcome::UseVtop,
        })
    }

    /// With VTOP paused for `spec` by a kill-switch: the page from VITian alone, never VTOP; None
    /// when the backup is off, paused, or has no answer.
    pub(crate) async fn vitian_only<T: DeserializeOwned>(
        &self,
        spec: &PageSpec<T>,
        query: &Query<'_>,
        save: Option<&str>,
    ) -> Result<Option<T>, CoreError> {
        if !is_supported_spec(spec.name)
            || !self.feature_flags().vitian_backup
            || !self.vitian_backup().is_active()
        {
            return Ok(None);
        }
        let slot = self.current()?;
        let data = self.vitian_page(&slot, spec, query, save).await;
        if !self.is_current(&slot) {
            return Err(CoreError::NotSignedIn);
        }
        Ok(data)
    }

    /// One VTOP read on the session as it is, noting the outcome and the session's `logins`
    /// counter so the caller can relogin directly if needed.
    async fn vtop_live<T: DeserializeOwned>(
        &self,
        slot: &Arc<Slot>,
        spec: &PageSpec<T>,
        query: &Query<'_>,
    ) -> (Result<T, VtopError>, u64) {
        let session = slot.read().await;
        let seen_logins = session.logins;
        let result = if session.is_awaiting_otp() {
            // Asking VTOP now would end the sign-in the code is for (see `signed_in!`).
            Err(VtopError::SessionExpired)
        } else {
            self.fetch_live(&session.client, spec, query).await
        };
        // Noted before the session is let go, so a sign-in waiting for it is noted after.
        let now = self.shared.unix_now();
        let plan = &mut self.shared.vitian().plan;
        match &result {
            Ok(_) => plan.on_vtop_ok(now),
            Err(VtopError::SessionExpired) => plan.on_vtop_session_expired(),
            Err(error) if is_fallback_eligible(&error.clone().into()) => plan.on_vtop_outage(now),
            Err(_) => {}
        }
        (result, seen_logins)
    }

    /// `spec`'s page from VITian; None when it has none or fails, which is only logged. A session
    /// VITian ended shows as expired and never asks for an OTP by itself.
    async fn vitian_page<T: DeserializeOwned>(
        &self,
        slot: &Arc<Slot>,
        spec: &PageSpec<T>,
        query: &Query<'_>,
        save: Option<&str>,
    ) -> Option<T> {
        if self.paused_for(SCOPE_VITIAN_BACKUP).is_some() {
            info!(spec = spec.name, "vitian backup paused");
            return None;
        }
        let link = self.shared.vitian().link.clone()?;
        let page = match self.vitian_read(slot, &link, spec.name, query, save).await {
            Ok(Some(page)) => page,
            Ok(None) => {
                info!(spec = spec.name, "vitian has no such page");
                return None;
            }
            Err(Failed::Vitian(VitianError::SessionExpired)) => {
                warn!(spec = spec.name, "vitian session expired");
                let expired_link = {
                    let mut state = self.shared.vitian();
                    if let Some(now) = &mut state.link
                        && now.api_key == link.api_key
                        && !now.expired
                    {
                        now.expired = true;
                        let snapshot = now.clone();
                        state.epoch = state.epoch.wrapping_add(1);
                        Some((state.students, snapshot))
                    } else {
                        None
                    }
                };
                if let Some((students, expired_link)) = expired_link {
                    self.push_vitian();
                    self.vitian_persist_expired(students, expired_link).await;
                }
                return None;
            }
            Err(error) => {
                warn!(spec = spec.name, %error, "vitian failed");
                return None;
            }
        };
        let data = serde_json::from_value(page)
            .inspect_err(|error| warn!(spec = spec.name, %error, "vitian page unreadable"))
            .ok()?;
        // Not for a student who left meanwhile.
        if !self.is_current(slot) {
            return None;
        }
        let now = self.shared.unix_now();
        let should_push = {
            let mut state = self.shared.vitian();
            state.plan.on_vitian_ok(now);
            let push = state.last_used_shown.is_none_or(|prev| {
                now.saturating_sub(prev) >= LAST_USED_PUSH_INTERVAL_S || now < prev
            });
            if push {
                state.last_used_shown = Some(now);
                state.epoch = state.epoch.wrapping_add(1);
            }
            push
        };
        if should_push {
            self.push_vitian();
        }
        info!(
            source = DataSource::Vitian.log_name(),
            spec = spec.name,
            "page fetched from vitian"
        );
        Some(data)
    }

    /// `studentRegisteredCourse`, cached for [`REGISTERED_COURSES_TTL_S`] so a multi-page
    /// VITian fallback sweep fetches it once across attendance, timetable, and marks.
    async fn vitian_registered_courses(
        &self,
        link: &Link,
    ) -> Result<RegisteredCoursesResponse, Failed> {
        let now = self.shared.unix_now();
        let students = {
            let state = self.shared.vitian();
            if let Some((at, cached)) = &state.registered_courses
                && now >= *at
                && now.saturating_sub(*at) < REGISTERED_COURSES_TTL_S
            {
                return Ok(cached.clone());
            }
            state.students
        };
        let fetched: RegisteredCoursesResponse =
            self.vitian_get(link, Endpoint::RegisteredCourses).await?;
        let fetched_at = self.shared.unix_now();
        let mut state = self.shared.vitian();
        if state.students == students
            && state
                .link
                .as_ref()
                .is_some_and(|current| current.api_key == link.api_key)
        {
            state.registered_courses = Some((fetched_at, fetched.clone()));
        }
        Ok(fetched)
    }

    /// The page named `name` as JSON; None when VITian has nothing for that semester. What
    /// VITian leaves out comes from the copy cached at `save`.
    async fn vitian_read(
        &self,
        slot: &Arc<Slot>,
        link: &Link,
        name: &str,
        query: &Query<'_>,
        save: Option<&str>,
    ) -> Result<Option<Value>, Failed> {
        let semester = query.semester.unwrap_or_default();
        let now = self.shared.unix_now().unsigned_abs();
        if name == spec::SEMESTERS.name {
            let resp: SemesterListResponse = self.vitian_get(link, Endpoint::SemesterList).await?;
            let Some(mut list) = map_semesters(&resp, now) else {
                return Ok(None);
            };
            // Only adds: a shorter list would drop the student's pick, another order the
            // semester before it.
            if let Some(saved) = self.read_kept::<SemesterData>(SEMESTERS) {
                list.semesters
                    .retain(|new| saved.semesters.iter().all(|old| old.id != new.id));
                list.semesters.extend(saved.semesters);
            }
            return Ok(json(Some(list)));
        }
        if name == spec::ATTENDANCE.name {
            let (resp, registered) = futures::try_join!(
                self.vitian_get::<AttendanceViewResponse>(link, Endpoint::AttendanceView),
                self.vitian_registered_courses(link),
            )?;
            let existing = self.vitian_existing::<AttendanceData>(save);
            let mapped = map_attendance(&resp, &registered, semester, existing.as_deref(), now);
            return Ok(json(mapped.map(|(data, metas)| {
                self.vitian_keep_metas(slot, semester, &metas);
                data
            })));
        }
        if name == spec::FULL_ATTENDANCE.name {
            let arg = |name| {
                let found = query.args.iter().find(|(key, _)| *key == name);
                found.map_or("", |(_, value)| *value)
            };
            let (course_id, course_type) = (arg("course_id"), arg("course_type"));
            let Some(meta) = self
                .vitian_meta(slot, link, semester, course_id, course_type)
                .await?
            else {
                return Ok(None);
            };
            let body = plain_body(&meta.request(&link.appl_no))?;
            let url = Endpoint::AttendanceCalculator.url(&link.url_path);
            let (status, body) = self.vitian_post(url, body, Some(link)).await?;
            let resp: AttendanceCalculatorResponse = decode(status, &body)?;
            let existing = self.vitian_existing::<FullAttendanceData>(save);
            return Ok(json(map_full_attendance(
                &resp,
                semester,
                course_id,
                course_type,
                existing.as_deref(),
                now,
            )));
        }
        if name == spec::TIMETABLE.name {
            // VITian names a class by all its course's slots ("A1+TA1"): without VTOP's own
            // labels to go by, the next VTOP copy would read as a changed timetable.
            let Some(existing) = self.vitian_existing::<TimetableData>(save) else {
                return Ok(None);
            };
            let (resp, registered) = futures::try_join!(
                self.vitian_get::<AllDayTimetableResponse>(link, Endpoint::AllDayTimetable),
                self.vitian_registered_courses(link),
            )?;
            return Ok(json(map_timetable(
                &resp,
                &registered,
                semester,
                Some(&existing),
                now,
            )));
        }
        if name == spec::MARKS.name {
            let resp: MarksResponse = self.vitian_get(link, Endpoint::ActiveSemMarks).await?;
            let existing = self.vitian_existing::<MarksData>(save);
            let mut marks = map_marks(&resp, semester, existing.as_deref(), now);
            if let Some(marks) = &mut marks
                && marks.records.iter().any(|r| r.faculity.is_empty())
            {
                // Marks without the faculty's name are still worth having.
                match self.vitian_registered_courses(link).await {
                    Ok(registered) => fill_marks_faculty(marks, &registered),
                    Err(error) => info!(%error, "faculty not named"),
                }
            }
            return Ok(json(marks));
        }
        if name == spec::EXAM_SCHEDULE.name {
            let resp: ExamScheduleResponse = self.vitian_get(link, Endpoint::ExamSchedule).await?;
            let existing = self.vitian_existing::<ExamScheduleData>(save);
            return Ok(json(map_exam_schedule(
                &resp,
                semester,
                existing.as_deref(),
                now,
            )));
        }
        if name == spec::MENTOR.name {
            let (detail, messages) = futures::try_join!(
                self.vitian_get(link, Endpoint::ProctorDetail),
                self.vitian_get(link, Endpoint::ProctorMessage),
            )?;
            let existing = self.vitian_existing::<MentorData>(save);
            return Ok(json(map_mentor(
                &detail,
                &messages,
                existing.as_deref(),
                now,
            )));
        }
        Ok(None)
    }

    /// The page as cached at `save`.
    fn vitian_existing<T: DeserializeOwned + Send + Sync + 'static>(
        &self,
        save: Option<&str>,
    ) -> Option<Arc<T>> {
        self.read_kept_arc(save?)
    }

    /// What `course_id`'s classes are asked for with: as saved, else from VITian's attendance.
    async fn vitian_meta(
        &self,
        slot: &Arc<Slot>,
        link: &Link,
        semester: &str,
        course_id: &str,
        course_type: &str,
    ) -> Result<Option<VitianAttendanceMeta>, Failed> {
        let find = |metas: Vec<VitianAttendanceMeta>| {
            metas
                .into_iter()
                .find(|meta| meta.course_id == course_id && meta.course_type == course_type)
        };
        if let Some(meta) = self.read(&meta_file(semester)).and_then(find) {
            return Ok(Some(meta));
        }
        let resp: AttendanceViewResponse = self.vitian_get(link, Endpoint::AttendanceView).await?;
        let unnamed = RegisteredCoursesResponse {
            course_page: Vec::new(),
        };
        Ok(
            map_attendance(&resp, &unnamed, semester, None, 0).and_then(|(_, metas)| {
                self.vitian_keep_metas(slot, semester, &metas);
                find(metas)
            }),
        )
    }

    fn vitian_keep_metas(&self, slot: &Arc<Slot>, semester: &str, metas: &[VitianAttendanceMeta]) {
        // Not back into the folder a sign-out cleared.
        if self.is_current(slot) {
            let file = meta_file(semester);
            self.make_folder_of(&file);
            self.write_plain(&file, &metas);
        }
    }
}

fn meta_file(semester: &str) -> String {
    format!("{PAGES}/{semester}/{META}")
}

fn json(page: Option<impl Serialize>) -> Option<Value> {
    serde_json::to_value(page?).ok()
}

#[cfg(test)]
mod tests;
