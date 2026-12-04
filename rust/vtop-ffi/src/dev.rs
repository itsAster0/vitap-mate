//! Settings → Developer: put the app in odd states on purpose and tune the
//! client. Port of the Flutter app's `features/developer/debug_page.dart`
//! (Session, Saved data) and its tunables. Never logs cookies or CAs.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::json;
use tracing::{info, warn};

use crate::pages::exams::EXAMS;
use crate::pages::marks::MARKS;

use vtop_core::VtopConfig;
use vtop_core::types::{
    AttendanceData, ExamScheduleData, FullAttendanceData, MarksData, PersistedVtopSession,
    TimetableData,
};

use crate::remote::edge;
use crate::store;
use crate::{
    ATTENDANCE, ATTENDANCE_DETAIL, Account, Core, PAGES, SELECTED, SESSION, Session, Shared,
    TIMETABLE, traced, traced_sync,
};
use vmate_domain::pages::records;
use vmate_domain::policy::problem::CoreError;

/// The Flutter app's Cookie-Editor domain.
pub(crate) const COOKIE_DOMAIN: &str = "vtop.vitap.ac.in";

/// How the client is set up, handed to [`Core::new`] (changes apply from the next launch).
/// (Developer → Inspect Traffic is the app's HTTP stack's: Rust sends nothing itself.)
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DevConfig {
    /// A saved session older than this (minutes since its sign-in) is not restored; 0 = any age.
    pub session_reuse_minutes: u32,
    /// Upper bound for one VTOP request, seconds; 0 = vtop-core's default.
    pub request_timeout_s: u32,
    /// The app is debuggable (`FLAG_DEBUGGABLE`): demo pages may be recorded
    /// (`demo_record.json`). The .so is always a release build, so this comes from the app, not
    /// `debug_assertions`.
    pub debuggable: bool,
    /// Minutes the clock is moved by (`debug.vitapmate.clock_shift_min`, which Kotlin's
    /// `clockMs()` applies too); 0 when unset.
    pub clock_shift_min: i64,
}

/// Whether the app said it is debuggable; false without a platform (host tests).
pub(crate) fn debuggable(shared: &Shared) -> bool {
    shared.dev.as_ref().is_some_and(|c| c.debuggable)
}

/// The client config every new VTOP client gets.
pub(crate) fn vtop_config(shared: &Shared) -> VtopConfig {
    let mut vtop = VtopConfig::default();
    let timeout = shared.dev.as_ref().map(|c| c.request_timeout_s);
    if let Some(seconds) = timeout.filter(|s| *s > 0) {
        vtop.request_timeout = Duration::from_secs(seconds.into());
    }
    vtop
}

/// Whether `saved` may be restored under the session-reuse limit.
pub(crate) fn reusable(shared: &Shared, saved: &PersistedVtopSession) -> bool {
    let minutes = shared.dev.as_ref().map_or(0, |c| c.session_reuse_minutes);
    let now_ms = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64);
    let ok = within(saved.saved_at_epoch_ms, now_ms, minutes);
    if !ok {
        info!(
            minutes,
            "saved session older than the reuse limit, not restored"
        );
    }
    ok
}

fn within(saved_at_ms: u64, now_ms: u64, minutes: u32) -> bool {
    minutes == 0 || now_ms.saturating_sub(saved_at_ms) <= u64::from(minutes) * 60_000
}

/// Which cached pages [`Core::dev_clear_cache`] removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CacheScope {
    /// The selected semester's pages: attendance and its histories, timetable, calendar,
    /// marks and when each was seen, exams, grades.
    Semester,
    /// Every semester's pages, the profile and the grade history.
    All,
}

#[uniffi::export]
impl Core {
    /// Drops the VTOP session (`session.json` and the cookies, the web view's too) but keeps
    /// the account: the next fetch signs in again with the saved password. A pending OTP prompt
    /// goes too.
    pub async fn dev_clear_session(&self, flow: String) -> Result<(), CoreError> {
        traced("dev_clear_session", &flow, async {
            let slot = self.current()?;
            let mut session = slot.write().await;
            session.restart(&self.shared)?;
            self.remove_file(SESSION);
            info!("session dropped; the next fetch signs in again");
            Ok(())
        })
        .await
    }

    /// Replaces the saved username and password in place, without asking VTOP (Developer → Set
    /// credentials without checking), and clears `rejected` so the next re-login tries them.
    /// Everything else stays: the session's cookies and reg no, the semester, every cached page.
    /// With no account yet, one is made with just these.
    pub async fn dev_set_account(
        &self,
        flow: String,
        username: String,
        password: String,
    ) -> Result<(), CoreError> {
        traced("dev_set_account", &flow, async {
            let mut account = Account {
                username: username.trim().to_uppercase(),
                password,
                registration_number: None,
            };
            // Keep the known registration number when updating credentials for the same student,
            // so server identity checks don't lose it before the next VTOP page fetch.
            if let Some(saved) = self
                .read_account()
                .filter(|saved| saved.username.eq_ignore_ascii_case(&account.username))
            {
                account.registration_number = saved.registration_number;
            }
            let fresh = Session::new(account.clone(), &self.shared)?;
            match self.current() {
                Ok(slot) => {
                    let mut session = slot.write().await;
                    // The session moves to a client holding the new credentials; cookies in
                    // the shared store stay there.
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "moves to the new local client; nothing leaves the phone"
                    )]
                    let mut saved = session.client.export_persisted_session(0);
                    if session.cookies.is_shared() {
                        saved.cookies = None;
                    }
                    self.restore(&fresh, Some(saved));
                    (session.client, session.cookies) = (fresh.client, fresh.cookies);
                    session.account = account.clone();
                    self.rename_student(&slot, &account.username);
                    if session.is_password_rejected() {
                        session.phase = crate::SessionPhase::Active;
                    }
                }
                Err(_) => {
                    self.restore(&fresh, self.read::<PersistedVtopSession>(SESSION));
                    self.install(fresh);
                }
            }
            self.write_account(&account, false);
            info!("credentials replaced without signing in");
            Ok(())
        })
        .await
    }

    /// Removes cached pages (see [`CacheScope`]); the account, session, semester list and pick
    /// stay, so open pages fetch again.
    pub fn dev_clear_cache(&self, flow: String, scope: CacheScope) -> Result<(), CoreError> {
        traced_sync("dev_clear_cache", &flow, || {
            match scope {
                CacheScope::All => self.forget(&[]),
                CacheScope::Semester => {
                    let Some(semester) = self.selected_semester() else {
                        info!("no semester picked: nothing to clear");
                        return Ok(());
                    };
                    let folder = self.at(PAGES).join(semester);
                    remove_dir(&folder);
                    self.shared.decoded.forget(&folder);
                }
            }
            info!(?scope, "cache cleared");
            Ok(())
        })
    }

    /// Forgets the semester pick (pages stay cached per semester): the app asks for one again.
    pub fn dev_reset_semester(&self, flow: String) -> Result<(), CoreError> {
        traced_sync("dev_reset_semester", &flow, || {
            self.remove_file(SELECTED);
            info!("semester pick forgotten");
            Ok(())
        })
    }

    /// Saves the selected semester's attendance with no courses, as before VTOP posts any (the
    /// Flutter app's Clear Attendance); a refresh restores it. False when none is saved.
    pub fn dev_clear_attendance(&self, flow: String) -> Result<bool, CoreError> {
        traced_sync("dev_clear_attendance", &flow, || {
            let Some(path) = self.page_path(ATTENDANCE) else {
                return Ok(false);
            };
            let Some(mut data) = self.read_kept::<AttendanceData>(&path) else {
                return Ok(false);
            };
            data.records.clear();
            self.write(&path, &data);
            info!("attendance cleared");
            Ok(true)
        })
    }

    /// Removes the newest class from every saved course history of the selected semester, so
    /// it disagrees with the summary (the Flutter app's Drop Latest History Entry); a refresh
    /// restores it. Returns how many histories changed.
    pub fn dev_drop_latest_history(&self, flow: String) -> Result<u32, CoreError> {
        traced_sync("dev_drop_latest_history", &flow, || {
            let Some(dir) = self.page_path(ATTENDANCE_DETAIL) else {
                return Ok(0);
            };
            let mut dropped = 0;
            for entry in fs::read_dir(self.at(&dir)).into_iter().flatten().flatten() {
                let file = format!("{dir}/{}", entry.file_name().to_string_lossy());
                let Some(mut data) = self.read_kept::<FullAttendanceData>(&file) else {
                    continue;
                };
                if drop_latest(&mut data) {
                    self.write(&file, &data);
                    dropped += 1;
                }
            }
            info!(dropped, "latest history entries dropped");
            Ok(dropped)
        })
    }

    /// Rolls the selected semester's saved pages back by one change each, without recording
    /// it, so the next fetch finds real differences for the change inbox and its
    /// notifications: a course's last class unposted (attendance), its newest score blanked
    /// (marks), one slot removed (timetable), one exam removed (exams). Returns how many pages
    /// changed; a refresh restores them all.
    pub fn dev_simulate_changes(&self, flow: String) -> Result<u32, CoreError> {
        traced_sync("dev_simulate_changes", &flow, || {
            let mut changed = 0;
            if let Some(path) = self.page_path(ATTENDANCE)
                && let Some(mut data) = self.read_kept::<AttendanceData>(&path)
                && let Some(record) = data.records.iter_mut().find(|r| {
                    r.classes_attended.parse::<u32>().is_ok_and(|a| a > 0)
                        && r.total_classes.parse::<u32>().is_ok_and(|t| t > 1)
                })
            {
                let attended = record.classes_attended.parse::<u32>().unwrap_or(1) - 1;
                let total = record.total_classes.parse::<u32>().unwrap_or(2) - 1;
                record.classes_attended = attended.to_string();
                record.total_classes = total.to_string();
                record.attendance_percentage = (attended * 100).div_ceil(total).to_string();
                self.write_plain(&path, &data);
                changed += 1;
            }
            if let Some(path) = self.page_path(MARKS)
                && let Some(mut data) = self.read_kept::<MarksData>(&path)
                && let Some(mark) = data
                    .records
                    .iter_mut()
                    .flat_map(|r| r.marks.iter_mut())
                    .rfind(|m| !m.scoredmark.trim().is_empty())
            {
                mark.scoredmark.clear();
                mark.weightagemark.clear();
                self.write_plain(&path, &data);
                changed += 1;
            }
            if let Some(path) = self.page_path(TIMETABLE)
                && let Some(mut data) = self.read_kept::<TimetableData>(&path)
                && !data.slots.is_empty()
            {
                data.slots.remove(0);
                self.write_plain(&path, &data);
                changed += 1;
            }
            if let Some(path) = self.page_path(EXAMS)
                && let Some(mut data) = self.read_kept::<ExamScheduleData>(&path)
                && let Some(exam) = data.exams.iter_mut().find(|e| !e.records.is_empty())
            {
                exam.records.remove(0);
                self.write_plain(&path, &data);
                changed += 1;
            }
            info!(changed, "pages rolled back for the change inbox");
            Ok(changed)
        })
    }

    /// The client's VTOP cookies as Cookie-Editor JSON (the Flutter app's Copy Saved Cookies),
    /// for a browser; None without cookies. Only how many is logged.
    pub async fn dev_cookie_editor_json(&self, flow: String) -> Result<Option<String>, CoreError> {
        traced("dev_cookie_editor_json", &flow, async {
            let slot = self.current()?;
            #[expect(
                clippy::disallowed_methods,
                reason = "returned to Developer for the student to copy; Rust sends it nowhere"
            )]
            let header = slot.read().await.client.cookie_header().unwrap_or_default();
            let cookies = cookie_editor(&header);
            info!(cookies = cookies.len(), "cookies for cookie-editor");
            Ok((!cookies.is_empty()).then(|| {
                serde_json::to_string_pretty(&cookies).unwrap_or_else(|_| "[]".to_string())
            }))
        })
        .await
    }

    /// The edge new mail-forwarding addresses are made on (`forwarding_server`, else the
    /// default).
    pub fn dev_forwarding_server(&self, flow: String) -> String {
        traced_sync("dev_forwarding_server", &flow, || {
            Ok(self.forwarding_server())
        })
        .unwrap_or_default()
    }

    /// Points new forwarding setups at `url` (e.g. `http://127.0.0.1:8787`); None or blank
    /// goes back to the default. An existing address keeps its server.
    pub fn dev_set_forwarding_server(
        &self,
        flow: String,
        url: Option<String>,
    ) -> Result<(), CoreError> {
        traced_sync("dev_set_forwarding_server", &flow, || {
            match url
                .as_deref()
                .map(|url| url.trim().trim_end_matches('/'))
                .filter(|url| !url.is_empty())
            {
                Some(url) => {
                    if !(url.starts_with("http://") || url.starts_with("https://")) {
                        return Err(CoreError::Other {
                            reason: "the server must start with http:// or https://".to_string(),
                        });
                    }
                    let line = format!("{url}\n");
                    store::write_atomic(&self.at(edge::SERVER_FILE), line.as_bytes())?;
                    info!(server = url, "forwarding server set");
                }
                None => {
                    self.remove_file(edge::SERVER_FILE);
                    info!("forwarding server back to the default");
                }
            }
            self.on_server_changed();
            Ok(())
        })
    }
}

impl Core {
    /// `file`'s path under the selected semester's pages.
    fn page_path(&self, file: &str) -> Option<String> {
        Some(format!("{PAGES}/{}/{file}", self.selected_semester()?))
    }
}

/// Removes the newest class (by its date; the first of a day's when tied) from `data`.
fn drop_latest(data: &mut FullAttendanceData) -> bool {
    let latest = data
        .records
        .iter()
        .enumerate()
        .filter_map(|(index, record)| Some((records::history_day(&record.date)?, index)))
        .max_by_key(|&(day, index)| (day, std::cmp::Reverse(index)));
    latest
        .map(|(_, index)| data.records.remove(index))
        .is_some()
}

/// A `Cookie` header as Cookie-Editor's import list, as the Flutter app's
/// `cookieEditorCookiesFromHeader`.
fn cookie_editor(header: &str) -> Vec<serde_json::Value> {
    header
        .split(';')
        .enumerate()
        .filter_map(|(index, part)| {
            let (name, value) = part.split_once('=')?;
            let (name, value) = (name.trim(), value.trim());
            (!name.is_empty() && !value.is_empty()).then(|| {
                json!({
                    "domain": COOKIE_DOMAIN, "hostOnly": true, "httpOnly": false,
                    "name": name, "path": "/", "sameSite": "unspecified", "secure": true,
                    "session": true, "storeId": "0", "value": value, "id": index + 1,
                })
            })
        })
        .collect()
}

fn remove_dir(path: &Path) {
    if let Err(error) = fs::remove_dir_all(path)
        && error.kind() != ErrorKind::NotFound
    {
        warn!(%error, "not removed");
    }
}

#[cfg(test)]
mod tests;
