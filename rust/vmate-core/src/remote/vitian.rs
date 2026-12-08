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
    /// VITian ended it. Not saved: the first request after a restart finds out again.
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
            expired: false,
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
    link: Option<Link>,
    pending: Option<Pending>,
    plan: SourcePlan,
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
        let Some(regno) = self.vitian_regno() else {
            return VitianBackup::default();
        };
        self.vitian_load();
        let state = self.shared.vitian();
        // A link left by another student is not this one's.
        let link = state
            .link
            .as_ref()
            .filter(|link| link.reg_no.eq_ignore_ascii_case(&regno));
        VitianBackup {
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
            last_used_at: state.plan.last_vitian_at(),
        }
    }

    /// Signs in to VITian with the saved VTOP password; VITian mails an OTP for
    /// [`Core::vitian_submit_otp`].
    pub async fn vitian_connect(&self, flow: String) -> Result<(), CoreError> {
        traced("vitian_connect", &flow, async {
            if self.is_demo() {
                return Err(demo::unavailable());
            }
            let _turn = self.shared.locks.vitian.lock().await;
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
            self.shared.vitian().pending = None;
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
            if let Some(pending) = &mut self.shared.vitian().pending {
                pending.issued_at = now;
            }
            self.push_vitian();
            Ok(())
        })
        .await
    }

    /// Drops the open sign-in; a link from before stays.
    pub fn vitian_cancel_otp(&self, flow: String) {
        crate::span("vitian_cancel_otp", &flow).in_scope(|| {
            self.shared.vitian().pending = None;
            self.push_vitian();
        });
    }

    /// Turns the backup on or off, keeping the link.
    pub async fn vitian_set_enabled(&self, flow: String, enabled: bool) -> Result<(), CoreError> {
        traced("vitian_set_enabled", &flow, async {
            if self.is_demo() {
                return Err(demo::unavailable());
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
    /// Puts [`Core::vitian_backup`] in the shell. Looked at again after, so of two pushes at once
    /// the newer view stays.
    pub(crate) fn push_vitian(&self) {
        let mut backup = self.vitian_backup();
        loop {
            self.events.shell.set_vitian(backup.clone());
            let now = self.vitian_backup();
            if now == backup {
                return;
            }
            backup = now;
        }
    }

    /// VTOP answered or took a sign-in: it comes first again.
    pub(crate) fn vtop_answered(&self) {
        let now = self.shared.unix_now();
        self.shared.vitian().plan.on_vtop_ok(now);
    }

    /// Ends the link's session on VITian's server, best effort. The phone's copy stays.
    pub(crate) async fn vitian_log_out(&self) {
        self.vitian_load();
        let Some(link) = self.shared.vitian().link.clone() else {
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

    /// The signed-in student's regno, when VITian can back this account up.
    fn vitian_regno(&self) -> Option<String> {
        let username = self.student()?;
        let regno = self.saved_regno_of(&username);
        vitian_available(&username, regno.as_deref(), username == demo::USERNAME)
            .then_some(regno)
            .flatten()
    }

    /// Reads [`FILE`] once; a Keystore that fails just now is asked again next time.
    fn vitian_load(&self) {
        if self.shared.vitian().loaded {
            return;
        }
        let Some(secrets) = &self.shared.secrets else {
            return;
        };
        let link = match secrets.open(SECRET_NAME.into()) {
            Ok(bytes) => bytes
                .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok())
                .map(Link::from),
            Err(error) => {
                warn!(%error, "vitian link not opened");
                return;
            }
        };
        let mut state = self.shared.vitian();
        if !state.loaded {
            state.loaded = true;
            state.link = link;
        }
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
                return Ok(());
            }
        }
        // Their sign-out removed the file before it was sealed again.
        self.remove_file(FILE);
        Err(CoreError::NotSignedIn)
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
    /// lives, else from VITian. None (always, with the backup off): sign in to VTOP and ask it.
    pub(crate) async fn page_without_relogin<T: Serialize + DeserializeOwned + Send>(
        &self,
        spec: &PageSpec<T>,
        query: &Query<'_>,
        save: Option<&str>,
    ) -> Result<Option<T>, CoreError> {
        if !is_supported_spec(spec.name) || !self.vitian_backup().is_active() {
            return Ok(None);
        }
        let slot = self.current()?;
        let now = self.shared.unix_now();
        let vtop_first = self.shared.vitian().plan.should_try_vtop_first(now);
        if vtop_first {
            self.ensure_proxy(&transport::flow()).await;
            match self.vtop_live(&slot, spec, query).await {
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
                    return Ok(Some(data));
                }
                Err(VtopError::SessionExpired) => {
                    info!(reason = "session_expired", "vtop expired: asking vitian");
                }
                Err(error) => {
                    let error = CoreError::from(error);
                    if !is_fallback_eligible(&error) {
                        return Err(error);
                    }
                    info!(error = error.kind(), "vtop failed: asking vitian");
                }
            }
        }
        let data = self.vitian_page(&slot, spec, query, save).await;
        if self.is_current(&slot) {
            Ok(data)
        } else {
            Err(CoreError::NotSignedIn)
        }
    }

    /// One VTOP read on the session as it is, and what it says about VTOP noted.
    async fn vtop_live<T>(
        &self,
        slot: &Arc<Slot>,
        spec: &PageSpec<T>,
        query: &Query<'_>,
    ) -> Result<T, VtopError> {
        let session = slot.read().await;
        let result = if session.is_awaiting_otp() {
            // Asking VTOP now would end the sign-in the code is for (see `signed_in!`).
            Err(VtopError::SessionExpired)
        } else {
            session.client.fetch(spec, query).await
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
        result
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
        let link = self.shared.vitian().link.clone()?;
        let page = match self.vitian_read(slot, &link, spec.name, query, save).await {
            Ok(Some(page)) => page,
            Ok(None) => {
                info!(spec = spec.name, "vitian has no such page");
                return None;
            }
            Err(Failed::Vitian(VitianError::SessionExpired)) => {
                warn!(spec = spec.name, "vitian session expired");
                if let Some(now) = &mut self.shared.vitian().link
                    && now.api_key == link.api_key
                {
                    now.expired = true;
                }
                self.push_vitian();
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
        self.shared.vitian().plan.on_vitian_ok(now);
        self.push_vitian();
        info!(
            source = DataSource::Vitian.log_name(),
            spec = spec.name,
            "page fetched from vitian"
        );
        Some(data)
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
                self.vitian_get(link, Endpoint::RegisteredCourses),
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
                self.vitian_get(link, Endpoint::RegisteredCourses),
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
                match self.vitian_get(link, Endpoint::RegisteredCourses).await {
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
