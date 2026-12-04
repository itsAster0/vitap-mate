//! Thin BoltFFI shell over `vmate-core` and `vmate-domain`.

// The boltffi::export futures (fetch_pages through traced and with_flow) nest
// deeper than the default 128 when the compiler proves them Send.
#![recursion_limit = "256"]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::panic
    )
)]

mod android_log;
mod host;

use std::collections::HashMap;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use futures::FutureExt;

use vmate_domain::account::{SavedAccount, SemesterState, SignIn};
use vmate_domain::activity::{PageFetched, SyncKind, SyncOutcome, SyncResult, TrackEnd};
use vmate_domain::biometric_job::{BiometricRun, BiometricRunEnd, BiometricStep};
use vmate_domain::dev::{CacheScope, PlatformConfig, VtopRecentPage, WebSession};
use vmate_domain::forwarding::Forwarding;
use vmate_domain::foundations::docs::{
    Doc, DocKind, DocReconcile, DocSort, FolderFile, PendingDownload, StoredSavedFile,
};
use vmate_domain::gmail::{GmailAccount, GmailClient, GmailError, GmailGrant, GmailOtp};
use vmate_domain::guides::{GuideError, GuidePage, UpdatesGuide};
use vmate_domain::now::{AssistantAsk, Now, NowTab, OutingUpdate};
use vmate_domain::pages::mess_menu::{MessPreview, MessTable, MessToday};
use vmate_domain::policy::consent::{
    ConsentAnswer, CookieKind, RegnoAnswer, RegnoAsk, RegnoSharing,
};
use vmate_domain::policy::handover_board::{HandoverEffect, HandoverEvent};
use vmate_domain::policy::inspector_runs::{FlowDetail, FlowSummary, LogLevel, Run};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::{CoreError, Problem};
use vmate_domain::policy::route_plan::{Route, RouteStatus};
use vmate_domain::policy::settings_rows::{PrefValue, SettingChange, Settings};
use vmate_domain::policy::sync_health::{SyncHealth, SyncResume};
use vmate_domain::server::{
    ConnectedApps, LiveTopic, MailPhone, NewKey, PairApp, ProofConnectivity, ServerAccount,
    ServerDevice, ServerSignIn, SessionRequest, VaultOptions,
};
use vmate_domain::shell::OtpEntryView;
use vtop_analytics::biometric::BiometricDay;
use vtop_analytics::calendar::AcademicCalendar;
use vtop_analytics::calendar_diff::{CalendarDiff, CalendarRow};
use vtop_analytics::changes_diff::{Change, ChangeKind, NotificationBatch};
use vtop_analytics::course_page::{CoursePage, CourseView, FileLink};
use vtop_analytics::exams::Exams;
use vtop_analytics::grades_plan::{GradeDetails, GradeHistory, Grades, PlanCourse};
use vtop_analytics::marks::Marks;
use vtop_analytics::outing::{
    GeneralOuting, GeneralOutingForm, OutingKind, OutingResult, WeekendOuting, WeekendOutingForm,
};
use vtop_analytics::profile::Profile;
use vtop_analytics::records::{
    Attendance, AttendanceDetail, CourseOutlook, NextClass, Semesters, Timetable, TimetableDay,
};
use vtop_analytics::wrapped::{WrappedReport, WrappedStale};

pub use host::{
    AppEvents, BiometricProgress, CookiePort, LiveListener, NetPort, OtpEntryListener,
    PageListener, SecretPort, ShellListener, SystemPort,
};

boltffi::scaffolding!();

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic across FFI".to_owned()
    }
}

fn log_async_panic(reason: &str) {
    vmate_core::obs::set_sink(android_log::platform_sink());
    let mut fields = HashMap::new();
    fields.insert("reason".to_owned(), reason.to_owned());
    vmate_core::obs::log_event(
        "error".to_owned(),
        "vmate-ffi".to_owned(),
        None,
        "async FFI export panicked".to_owned(),
        fields,
    );
}

async fn catch_async_result_with<T, E, F>(
    fut: F,
    on_panic: impl FnOnce(String) -> E,
) -> Result<T, E>
where
    F: Future<Output = Result<T, E>>,
{
    match AssertUnwindSafe(fut).catch_unwind().await {
        Ok(result) => result,
        Err(payload) => {
            let reason = panic_message(payload);
            log_async_panic(&reason);
            Err(on_panic(reason))
        }
    }
}

async fn catch_async_result<T, F>(fut: F) -> Result<T, CoreError>
where
    F: Future<Output = Result<T, CoreError>>,
{
    catch_async_result_with(fut, |reason| CoreError::Other { reason }).await
}

async fn catch_async_unit<F>(fut: F)
where
    F: Future<Output = ()>,
{
    if let Err(payload) = AssertUnwindSafe(fut).catch_unwind().await {
        let reason = panic_message(payload);
        log_async_panic(&reason);
    }
}

async fn catch_async_default<T, F>(fut: F) -> T
where
    T: Default,
    F: Future<Output = T>,
{
    match AssertUnwindSafe(fut).catch_unwind().await {
        Ok(value) => value,
        Err(payload) => {
            let reason = panic_message(payload);
            log_async_panic(&reason);
            T::default()
        }
    }
}

async fn catch_async_or<T, F>(fut: F, fallback: impl FnOnce(String) -> T) -> T
where
    F: Future<Output = T>,
{
    match AssertUnwindSafe(fut).catch_unwind().await {
        Ok(value) => value,
        Err(payload) => {
            let reason = panic_message(payload);
            log_async_panic(&reason);
            fallback(reason)
        }
    }
}

#[boltffi::export]
pub struct Core(Arc<vmate_core::Core>);

#[boltffi::export]
pub struct SettingsStore(Arc<vmate_core::SettingsStore>);

#[boltffi::export]
pub struct ShellWatch(Arc<vmate_core::ShellWatch>);

#[boltffi::export]
pub struct PageWatch(Arc<vmate_core::PageWatch>);

#[boltffi::export]
pub struct LiveWatch(Arc<vmate_core::LiveWatch>);

#[boltffi::export]
pub struct LogView(Arc<vmate_core::LogView>);

#[boltffi::export]
pub struct OtpEntry(Arc<vmate_core::OtpEntry>);

#[boltffi::export]
impl Core {
    #[expect(
        clippy::too_many_arguments,
        reason = "flat constructor avoids callback-bearing structs across FFI"
    )]
    pub fn new(
        flow: String,
        data_dir: String,
        cache_dir: String,
        config: PlatformConfig,
        net: Arc<dyn NetPort>,
        cookies: Arc<dyn CookiePort>,
        secrets: Arc<dyn SecretPort>,
        system: Arc<dyn SystemPort>,
    ) -> Result<Self, CoreError> {
        vmate_core::obs::set_sink(android_log::platform_sink());
        let core = vmate_core::Core::new(
            flow,
            data_dir,
            cache_dir,
            config,
            host::net_port(net),
            host::cookie_port(cookies),
            host::secret_port(secrets),
            host::system_port(system),
        )?;
        Ok(Self(core))
    }

    // --- Semesters ---

    pub fn cached_semesters(&self, flow: String) -> Option<Semesters> {
        self.0.cached_semesters(flow)
    }

    pub async fn fetch_semesters(&self, flow: String) -> Result<Semesters, CoreError> {
        catch_async_result(self.0.fetch_semesters(flow)).await
    }

    pub fn select_semester(&self, flow: String, id: String) -> Result<(), CoreError> {
        self.0.select_semester(flow, id)
    }

    pub fn semester_read_cache(&self, flow: String) -> SemesterState {
        self.0.semester_read_cache(flow)
    }

    pub async fn semester_refresh(&self, flow: String, trigger: String) {
        catch_async_unit(self.0.semester_refresh(flow, trigger)).await;
    }

    pub fn semester_pick(&self, flow: String, id: String) -> Result<bool, CoreError> {
        self.0.semester_pick(flow, id)
    }

    // --- Session & Account ---

    pub fn signed_in_user(&self, flow: String) -> Option<String> {
        self.0.signed_in_user(flow)
    }

    pub fn saved_account(&self, flow: String) -> Option<SavedAccount> {
        self.0.saved_account(flow)
    }

    pub fn saved_password(&self, flow: String) -> Option<String> {
        self.0.saved_password(flow)
    }

    pub async fn sign_in(
        &self,
        flow: String,
        username: String,
        password: String,
    ) -> Result<SignIn, CoreError> {
        catch_async_result(self.0.sign_in(flow, username, password)).await
    }

    pub async fn submit_otp(&self, flow: String, code: String) -> Result<(), CoreError> {
        catch_async_result(self.0.submit_otp(flow, code)).await
    }

    pub async fn resend_otp(&self, flow: String) -> Result<Option<u64>, CoreError> {
        catch_async_result(self.0.resend_otp(flow)).await
    }

    pub async fn cancel_otp(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.cancel_otp(flow)).await
    }

    pub async fn await_otp(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.await_otp(flow)).await
    }

    pub async fn ensure_fresh_session(
        &self,
        flow: String,
        max_age_secs: u64,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.ensure_fresh_session(flow, max_age_secs)).await
    }

    pub async fn sign_out(&self, flow: String, everywhere: bool) {
        catch_async_unit(self.0.sign_out(flow, everywhere)).await;
    }

    pub fn password_rejected_on_server(&self, flow: String) {
        self.0.password_rejected_on_server(flow);
    }

    pub fn follow_account(&self, flow: String) {
        self.0.clone().follow_account(flow);
    }

    pub fn onboarding_done(&self, flow: String) {
        self.0.onboarding_done(flow);
    }

    // --- Events, Shell & WebSocket ---

    pub fn set_events(&self, events: Arc<dyn AppEvents>) {
        self.0.set_events(host::app_events(events));
    }

    pub fn app_shown(&self, flow: String, shown: bool) {
        self.0.app_shown(flow, shown);
    }

    pub fn is_shown(&self) -> bool {
        self.0.is_shown()
    }

    pub fn resumes(&self) -> u32 {
        self.0.resumes()
    }

    pub fn watch_shell(&self, listener: Arc<dyn ShellListener>) -> ShellWatch {
        ShellWatch(self.0.watch_shell(host::shell_listener(listener)))
    }

    pub fn ws_on_open(&self, id: u64) {
        self.0.ws_on_open(id);
    }

    pub fn ws_on_text(&self, id: u64, text: String) {
        self.0.ws_on_text(id, text);
    }

    pub fn ws_on_closed(&self, id: u64, reason: String) {
        self.0.ws_on_closed(id, reason);
    }

    // --- Page Watch, Sync & Schedule ---

    pub fn page_watch(
        &self,
        flow: String,
        page: PageId,
        item: String,
        listener: Arc<dyn PageListener>,
    ) -> PageWatch {
        PageWatch(
            self.0
                .clone()
                .page_watch(flow, page, item, host::page_listener(listener)),
        )
    }

    pub fn cancel_fetches(&self, flow: String) {
        self.0.cancel_fetches(flow);
    }

    pub fn track_start(&self, flow: String, label: String) -> u64 {
        self.0.track_start(flow, label)
    }

    pub fn track_end(&self, flow: String, id: u64, how: TrackEnd) {
        self.0.track_end(flow, id, how);
    }

    pub async fn timetable_calendar_if_old(&self, semester: String) -> bool {
        catch_async_default(self.0.clone().timetable_calendar_if_old(semester)).await
    }

    pub async fn timetable_exams_if_exam_today(&self, semester: String) -> bool {
        catch_async_default(self.0.clone().timetable_exams_if_exam_today(semester)).await
    }

    pub async fn sync(
        &self,
        flow: String,
        kind: SyncKind,
        page_timeout_ms: Option<u64>,
    ) -> SyncResult {
        catch_async_or(self.0.clone().sync(flow, kind, page_timeout_ms), |_| {
            SyncResult {
                outcome: SyncOutcome::Failed,
                fetched: 0,
                failed: 0,
            }
        })
        .await
    }

    pub async fn histories_refresh(
        &self,
        flow: String,
        src: String,
        semester: Option<String>,
        keys: Vec<String>,
    ) -> Vec<String> {
        catch_async_default(self.0.clone().histories_refresh(flow, src, semester, keys)).await
    }

    pub fn sync_health(&self) -> SyncHealth {
        self.0.sync_health()
    }

    pub fn set_sync_health(&self, flow: String, health: SyncHealth) -> SyncHealth {
        self.0.set_sync_health(flow, health)
    }

    pub fn sync_health_resume_if(&self, flow: String, cleared: SyncResume) -> SyncHealth {
        self.0.sync_health_resume_if(flow, cleared)
    }

    pub fn enforce_store_cap(&self, flow: String) {
        self.0.enforce_store_cap(flow);
    }

    // --- VTOP Pages ---

    pub fn cached_attendance(&self, flow: String) -> Option<Attendance> {
        self.0.cached_attendance(flow)
    }

    pub async fn fetch_attendance(&self, flow: String) -> Result<Attendance, CoreError> {
        catch_async_result(self.0.fetch_attendance(flow)).await
    }

    pub fn cached_attendance_detail(
        &self,
        flow: String,
        course_key: String,
    ) -> Option<AttendanceDetail> {
        self.0.cached_attendance_detail(flow, course_key)
    }

    pub async fn fetch_attendance_detail(
        &self,
        flow: String,
        course_key: String,
    ) -> Result<AttendanceDetail, CoreError> {
        catch_async_result(self.0.fetch_attendance_detail(flow, course_key)).await
    }

    pub fn mismatched_attendance_details(&self, flow: String) -> Vec<String> {
        self.0.mismatched_attendance_details(flow)
    }

    pub fn attendance_outlook(&self, flow: String) -> Vec<CourseOutlook> {
        self.0.attendance_outlook(flow)
    }

    pub fn stale_attendance_details(&self, flow: String, from_day: i32, count: i32) -> Vec<String> {
        self.0.stale_attendance_details(flow, from_day, count)
    }

    pub fn cached_timetable(&self, flow: String) -> Option<Timetable> {
        self.0.cached_timetable(flow)
    }

    pub fn next_classes(
        &self,
        flow: String,
        now_unix: i64,
        utc_offset_minutes: i32,
    ) -> Vec<NextClass> {
        self.0.next_classes(flow, now_unix, utc_offset_minutes)
    }

    pub fn timetable_days(&self, flow: String, from_day: i32, count: i32) -> Vec<TimetableDay> {
        self.0.timetable_days(flow, from_day, count)
    }

    pub async fn fetch_timetable(&self, flow: String) -> Result<Timetable, CoreError> {
        catch_async_result(self.0.fetch_timetable(flow)).await
    }

    pub fn cached_calendar(&self, flow: String, semester_id: String) -> Option<AcademicCalendar> {
        self.0.cached_calendar(flow, semester_id)
    }

    pub async fn fetch_calendar(
        &self,
        flow: String,
        semester_id: String,
    ) -> Result<AcademicCalendar, CoreError> {
        catch_async_result(self.0.fetch_calendar(flow, semester_id)).await
    }

    pub fn cached_marks(&self, flow: String, semester_id: String) -> Option<Marks> {
        self.0.cached_marks(flow, semester_id)
    }

    pub async fn fetch_marks(&self, flow: String, semester_id: String) -> Result<Marks, CoreError> {
        catch_async_result(self.0.fetch_marks(flow, semester_id)).await
    }

    pub fn cached_exams(&self, flow: String, semester_id: String) -> Option<Exams> {
        self.0.cached_exams(flow, semester_id)
    }

    pub async fn fetch_exams(&self, flow: String, semester_id: String) -> Result<Exams, CoreError> {
        catch_async_result(self.0.fetch_exams(flow, semester_id)).await
    }

    pub fn cached_grades(&self, flow: String, semester_id: String) -> Option<Grades> {
        self.0.cached_grades(flow, semester_id)
    }

    pub async fn fetch_grades(
        &self,
        flow: String,
        semester_id: String,
    ) -> Result<Grades, CoreError> {
        catch_async_result(self.0.fetch_grades(flow, semester_id)).await
    }

    pub fn cached_grade_details(
        &self,
        flow: String,
        semester_id: String,
        course_id: String,
    ) -> Option<GradeDetails> {
        self.0.cached_grade_details(flow, semester_id, course_id)
    }

    pub async fn fetch_grade_details(
        &self,
        flow: String,
        semester_id: String,
        course_id: String,
    ) -> Result<GradeDetails, CoreError> {
        catch_async_result(self.0.fetch_grade_details(flow, semester_id, course_id)).await
    }

    pub fn cached_grade_history(&self, flow: String) -> Option<GradeHistory> {
        self.0.cached_grade_history(flow)
    }

    pub async fn fetch_grade_history(&self, flow: String) -> Result<GradeHistory, CoreError> {
        catch_async_result(self.0.fetch_grade_history(flow)).await
    }

    pub fn planner_courses(&self, flow: String) -> Vec<PlanCourse> {
        self.0.planner_courses(flow)
    }

    pub fn cached_profile(&self, flow: String) -> Option<Profile> {
        self.0.cached_profile(flow)
    }

    pub async fn fetch_profile(&self, flow: String) -> Result<Profile, CoreError> {
        catch_async_result(self.0.fetch_profile(flow)).await
    }

    pub fn cached_course_page(&self, flow: String) -> Option<CoursePage> {
        self.0.cached_course_page(flow)
    }

    pub async fn fetch_course_page(&self, flow: String) -> Result<CoursePage, CoreError> {
        catch_async_result(self.0.fetch_course_page(flow)).await
    }

    pub fn cached_course_view(
        &self,
        flow: String,
        course_id: String,
        class_id: Option<String>,
        match_timetable: bool,
    ) -> Option<CourseView> {
        self.0
            .cached_course_view(flow, course_id, class_id, match_timetable)
    }

    pub async fn fetch_course_view(
        &self,
        flow: String,
        course_id: String,
        class_id: Option<String>,
        match_timetable: bool,
    ) -> Result<CourseView, CoreError> {
        catch_async_result(
            self.0
                .fetch_course_view(flow, course_id, class_id, match_timetable),
        )
        .await
    }

    pub async fn course_file_link(
        &self,
        flow: String,
        path: String,
    ) -> Result<FileLink, CoreError> {
        catch_async_result(self.0.course_file_link(flow, path)).await
    }

    pub async fn course_plan_link(
        &self,
        flow: String,
        class_id: String,
    ) -> Result<FileLink, CoreError> {
        catch_async_result(self.0.course_plan_link(flow, class_id)).await
    }

    pub fn cached_general_outing(&self, flow: String) -> Option<GeneralOuting> {
        self.0.cached_general_outing(flow)
    }

    pub async fn fetch_general_outing(&self, flow: String) -> Result<GeneralOuting, CoreError> {
        catch_async_result(self.0.fetch_general_outing(flow)).await
    }

    pub fn cached_weekend_outing(&self, flow: String) -> Option<WeekendOuting> {
        self.0.cached_weekend_outing(flow)
    }

    pub async fn fetch_weekend_outing(&self, flow: String) -> Result<WeekendOuting, CoreError> {
        catch_async_result(self.0.fetch_weekend_outing(flow)).await
    }

    pub async fn apply_general_outing(
        &self,
        flow: String,
        form: GeneralOutingForm,
    ) -> Result<OutingResult, CoreError> {
        catch_async_result(self.0.apply_general_outing(flow, form)).await
    }

    pub async fn apply_weekend_outing(
        &self,
        flow: String,
        form: WeekendOutingForm,
    ) -> Result<OutingResult, CoreError> {
        catch_async_result(self.0.apply_weekend_outing(flow, form)).await
    }

    pub async fn cancel_outing(
        &self,
        flow: String,
        kind: OutingKind,
        cancel_id: String,
    ) -> Result<OutingResult, CoreError> {
        catch_async_result(self.0.cancel_outing(flow, kind, cancel_id)).await
    }

    pub async fn outing_pass_link(
        &self,
        flow: String,
        kind: OutingKind,
        pass_id: String,
    ) -> Result<FileLink, CoreError> {
        catch_async_result(self.0.outing_pass_link(flow, kind, pass_id)).await
    }

    pub fn cached_biometric(&self, flow: String, day: i32) -> Option<BiometricDay> {
        self.0.cached_biometric(flow, day)
    }

    pub fn biometric_refetch(&self, flow: String, day: i32) -> bool {
        self.0.biometric_refetch(flow, day)
    }

    pub async fn fetch_biometric(&self, flow: String, day: i32) -> Result<BiometricDay, CoreError> {
        catch_async_result(self.0.fetch_biometric(flow, day)).await
    }

    pub fn cached_biometric_range(&self, flow: String, from: i32, to: i32) -> Vec<BiometricDay> {
        self.0.cached_biometric_range(flow, from, to)
    }

    pub async fn fetch_biometric_range(
        &self,
        flow: String,
        from: i32,
        to: i32,
    ) -> Result<Vec<BiometricDay>, CoreError> {
        catch_async_result(self.0.fetch_biometric_range(flow, from, to)).await
    }

    pub async fn biometric_step(
        &self,
        flow: String,
        semester: String,
        budget_ms: u64,
    ) -> BiometricStep {
        catch_async_or(self.0.biometric_step(flow, semester, budget_ms), |reason| {
            BiometricStep::Failed {
                problem: Problem::of(&CoreError::Other { reason }, "", false),
                fetched: 0,
            }
        })
        .await
    }

    pub async fn biometric_run(
        &self,
        flow: String,
        semester: String,
        total: u32,
        attempt: u32,
        progress: Arc<dyn BiometricProgress>,
    ) -> BiometricRunEnd {
        catch_async_or(
            self.0.biometric_run(
                flow,
                semester,
                total,
                attempt,
                host::biometric_progress(progress),
            ),
            |_| BiometricRunEnd {
                outcome: BiometricRun::GiveUp,
                done: 0,
                total: 0,
            },
        )
        .await
    }

    pub fn cached_wrapped(&self, flow: String) -> Option<WrappedReport> {
        self.0.cached_wrapped(flow)
    }

    pub fn wrapped_stale(&self, flow: String, semester_id: String) -> WrappedStale {
        self.0.wrapped_stale(flow, semester_id)
    }

    pub fn wrapped_missing_days(&self, flow: String) -> Vec<i32> {
        self.0.wrapped_missing_days(flow)
    }

    pub async fn fetch_wrapped_previous(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.fetch_wrapped_previous(flow)).await
    }

    // --- Changes & Now ---

    pub fn changes(&self, flow: String) -> Vec<Change> {
        self.0.changes(flow)
    }

    pub fn changes_to_notify(&self, flow: String) -> NotificationBatch {
        self.0.changes_to_notify(flow)
    }

    pub fn mark_changes_notified(&self, flow: String, at_ms: i64) {
        self.0.mark_changes_notified(flow, at_ms);
    }

    pub fn unseen_changes(&self, flow: String) -> u32 {
        self.0.unseen_changes(flow)
    }

    pub fn unseen_change_ids(&self, flow: String) -> Vec<String> {
        self.0.unseen_change_ids(flow)
    }

    pub fn mark_changes_seen(&self, flow: String) {
        self.0.mark_changes_seen(flow);
    }

    pub fn mark_page_seen(&self, flow: String, kind: ChangeKind) {
        self.0.mark_page_seen(flow, kind);
    }

    pub fn clear_changes(&self, flow: String) {
        self.0.clear_changes(flow);
    }

    pub fn now(&self, flow: String, at_ms: i64) -> Now {
        self.0.now(flow, at_ms)
    }

    pub fn now_tab(&self, flow: String, at_ms: i64) -> NowTab {
        self.0.now_tab(flow, at_ms)
    }

    pub fn calendar_plan(&self, flow: String, at_ms: i64, rows: Vec<CalendarRow>) -> CalendarDiff {
        self.0.calendar_plan(flow, at_ms, rows)
    }

    pub fn outing_updates(&self, flow: String) -> Vec<OutingUpdate> {
        self.0.outing_updates(flow)
    }

    pub fn assistant(&self, flow: String, ask: AssistantAsk) -> String {
        self.0.assistant(flow, ask)
    }

    // --- Docs & Mess Menu ---

    pub fn docs(&self, flow: String) -> Vec<Doc> {
        self.0.docs(flow)
    }

    pub fn docs_sort(&self, flow: String) -> DocSort {
        self.0.docs_sort(flow)
    }

    pub fn docs_sort_set(&self, flow: String, sort: DocSort) {
        self.0.docs_sort_set(flow, sort);
    }

    pub fn docs_query(
        &self,
        flow: String,
        sort: DocSort,
        query: String,
        kind: Option<DocKind>,
    ) -> Vec<Doc> {
        self.0.docs_query(flow, sort, query, kind)
    }

    pub fn doc_add(&self, flow: String, doc: Doc) -> Vec<Doc> {
        self.0.doc_add(flow, doc)
    }

    pub fn doc_rename(&self, flow: String, id: String, name: String) -> Vec<Doc> {
        self.0.doc_rename(flow, id, name)
    }

    pub fn doc_set_mess_menu(&self, flow: String, id: String, on: bool) -> Vec<Doc> {
        self.0.doc_set_mess_menu(flow, id, on)
    }

    pub fn doc_opened(&self, flow: String, id: String, now_ms: i64) -> Vec<Doc> {
        self.0.doc_opened(flow, id, now_ms)
    }

    pub fn doc_save_view(&self, flow: String, id: String, page: i32, zoom: f64) -> Vec<Doc> {
        self.0.doc_save_view(flow, id, page, zoom)
    }

    pub fn doc_remove(&self, flow: String, id: String) -> Option<Doc> {
        self.0.doc_remove(flow, id)
    }

    pub fn docs_active_mess_menu(&self, flow: String) -> Option<Doc> {
        self.0.docs_active_mess_menu(flow)
    }

    pub fn docs_remap(&self, flow: String, moves: HashMap<String, String>) -> Vec<Doc> {
        self.0.docs_remap(flow, moves)
    }

    pub fn docs_replace_all(&self, flow: String, docs: Vec<Doc>) -> Vec<Doc> {
        self.0.docs_replace_all(flow, docs)
    }

    pub fn docs_reconcile(
        &self,
        flow: String,
        files: Vec<FolderFile>,
        now_ms: i64,
    ) -> DocReconcile {
        self.0.docs_reconcile(flow, files, now_ms)
    }

    pub fn docs_download_started(&self, flow: String, id: i64, source: String, name: String) {
        self.0.docs_download_started(flow, id, source, name);
    }

    pub fn docs_download_finished(&self, flow: String, id: i64) {
        self.0.docs_download_finished(flow, id);
    }

    pub fn docs_downloads_pending(
        &self,
        flow: String,
        legacy: HashMap<String, String>,
    ) -> Vec<PendingDownload> {
        self.0.docs_downloads_pending(flow, legacy)
    }

    pub fn downloads_needs_import(&self, flow: String) -> bool {
        self.0.downloads_needs_import(flow)
    }

    pub fn downloads_import(
        &self,
        flow: String,
        files: Vec<StoredSavedFile>,
    ) -> Result<(), CoreError> {
        self.0.downloads_import(flow, files)
    }

    pub fn downloads_saved(&self, flow: String, name: String, uri: String, mime: String) {
        self.0.downloads_saved(flow, name, uri, mime);
    }

    pub fn downloads_moved(&self, flow: String, old_uri: String, new_uri: String) {
        self.0.downloads_moved(flow, old_uri, new_uri);
    }

    pub fn downloads_forget(&self, flow: String, uri: String) {
        self.0.downloads_forget(flow, uri);
    }

    pub fn downloads_saved_list(&self, flow: String) -> Vec<StoredSavedFile> {
        self.0.downloads_saved_list(flow)
    }

    pub fn downloads_saved_by_name(&self, flow: String) -> HashMap<String, String> {
        self.0.downloads_saved_by_name(flow)
    }

    pub fn preview_mess_menu(
        &self,
        flow: String,
        tables: Option<Vec<MessTable>>,
        file_name: String,
        now_ms: i64,
    ) -> MessPreview {
        self.0.preview_mess_menu(flow, tables, file_name, now_ms)
    }

    pub fn mess_menu_use(
        &self,
        flow: String,
        doc_id: String,
        tables: Option<Vec<MessTable>>,
        sheet: Option<String>,
    ) -> Vec<Doc> {
        self.0.mess_menu_use(flow, doc_id, tables, sheet)
    }

    pub fn mess_today(&self, flow: String, at_ms: i64) -> MessToday {
        self.0.mess_today(flow, at_ms)
    }

    pub fn mess_snooze(&self, flow: String, at_ms: i64) {
        self.0.mess_snooze(flow, at_ms);
    }

    // --- Guides, Web & VTOP Recent ---

    pub fn cached_updates_guide(&self, code: i64) -> Option<UpdatesGuide> {
        self.0.cached_updates_guide(code)
    }

    pub async fn fetch_updates_guide(
        &self,
        flow: String,
        code: i64,
    ) -> Result<UpdatesGuide, GuideError> {
        catch_async_result_with(self.0.fetch_updates_guide(flow, code), |_| {
            GuideError::Unreachable
        })
        .await
    }

    pub fn cached_forwarding_guide(&self, sender: String, step: i32) -> Option<Vec<GuidePage>> {
        self.0.cached_forwarding_guide(sender, step)
    }

    pub async fn fetch_forwarding_guide(
        &self,
        flow: String,
        sender: String,
        step: i32,
    ) -> Result<Vec<GuidePage>, GuideError> {
        catch_async_result_with(self.0.fetch_forwarding_guide(flow, sender, step), |_| {
            GuideError::Unreachable
        })
        .await
    }

    pub fn cached_guide_image(&self, path: String) -> Option<String> {
        self.0.cached_guide_image(path)
    }

    pub async fn fetch_guide_image(
        &self,
        flow: String,
        path: String,
    ) -> Result<String, GuideError> {
        catch_async_result_with(self.0.fetch_guide_image(flow, path), |_| {
            GuideError::Unreachable
        })
        .await
    }

    pub fn vtop_recent(&self, flow: String, legacy: Option<String>) -> Vec<VtopRecentPage> {
        self.0.vtop_recent(flow, legacy)
    }

    pub fn vtop_visited(&self, flow: String, page: VtopRecentPage) -> Vec<VtopRecentPage> {
        self.0.vtop_visited(flow, page)
    }

    pub async fn web_session(&self, flow: String, force: bool) -> Result<WebSession, CoreError> {
        catch_async_result(self.0.web_session(flow, force)).await
    }

    // --- Gmail ---

    pub fn gmail_account(&self, flow: String) -> Option<GmailAccount> {
        self.0.gmail_account(flow)
    }

    pub async fn gmail_connect(
        &self,
        flow: String,
        client: GmailClient,
        regno: String,
    ) -> Result<GmailAccount, GmailError> {
        catch_async_result_with(self.0.gmail_connect(flow, client, regno), |reason| {
            GmailError::BadState { reason }
        })
        .await
    }

    pub async fn gmail_disconnect(&self, flow: String) {
        catch_async_unit(self.0.gmail_disconnect(flow)).await;
    }

    pub async fn gmail_set_delete_after_reading(
        &self,
        flow: String,
        on: bool,
    ) -> Option<GmailAccount> {
        catch_async_default(self.0.gmail_set_delete_after_reading(flow, on)).await
    }

    pub async fn gmail_find_otp(
        &self,
        flow: String,
        since_ms: i64,
        tried: Vec<String>,
    ) -> Result<Option<GmailOtp>, GmailError> {
        catch_async_result_with(self.0.gmail_find_otp(flow, since_ms, tried), |reason| {
            GmailError::BadState { reason }
        })
        .await
    }

    pub async fn gmail_tidy_up(&self, flow: String, otp: GmailOtp) {
        catch_async_unit(self.0.gmail_tidy_up(flow, otp)).await;
    }

    // --- Remote, Routes, Consent, Server, Forwarding, Handover & Keys ---

    pub async fn set_push_token(&self, flow: String, token: String) -> Result<(), CoreError> {
        catch_async_result(self.0.set_push_token(flow, token)).await
    }

    pub async fn has_server_identity(&self, flow: String) -> bool {
        catch_async_default(self.0.has_server_identity(flow)).await
    }

    pub async fn wait_server_identity(&self, flow: String) {
        catch_async_unit(self.0.wait_server_identity(flow)).await;
    }

    pub async fn live_watch(
        &self,
        flow: String,
        topic: LiveTopic,
        listener: Arc<dyn LiveListener>,
    ) -> Result<LiveWatch, CoreError> {
        catch_async_result(async move {
            let watch = self
                .0
                .clone()
                .live_watch(flow, topic, host::live_listener(listener))
                .await?;
            Ok(LiveWatch(watch))
        })
        .await
    }

    pub fn live_changes(&self, flow: String, topic: LiveTopic) -> u32 {
        self.0.live_changes(flow, topic)
    }

    pub async fn prove_in_background(
        &self,
        flow: String,
        network: ProofConnectivity,
    ) -> Result<bool, CoreError> {
        catch_async_result(self.0.clone().prove_in_background(flow, network)).await
    }

    pub fn consent_answer(&self, flow: String, id: u64, answer: ConsentAnswer) {
        self.0.consent_answer(flow, id, answer);
    }

    pub fn cookie_consent_remembered(&self, flow: String) -> Vec<CookieKind> {
        self.0.cookie_consent_remembered(flow)
    }

    pub fn remember_cookie_consent(&self, flow: String, kind: CookieKind) -> Result<(), CoreError> {
        self.0.remember_cookie_consent(flow, kind)
    }

    pub fn forget_cookie_consent(&self, flow: String, kind: CookieKind) -> Result<(), CoreError> {
        self.0.forget_cookie_consent(flow, kind)
    }

    pub fn reset_cookie_consent(&self, flow: String) -> Result<(), CoreError> {
        self.0.reset_cookie_consent(flow)
    }

    pub fn route_status(&self, flow: String) -> RouteStatus {
        self.0.route_status(flow)
    }

    pub fn set_route(&self, flow: String, route: Route) -> Result<(), CoreError> {
        self.0.set_route(flow, route)
    }

    pub async fn fetch_pages(
        &self,
        flow: String,
        names: Vec<String>,
    ) -> Result<Vec<PageFetched>, CoreError> {
        catch_async_result(self.0.fetch_pages(flow, names)).await
    }

    pub fn forwarding_status(&self, flow: String) -> Forwarding {
        self.0.forwarding_status(flow)
    }

    pub async fn set_up_forwarding(&self, flow: String) -> Result<Forwarding, CoreError> {
        catch_async_result(self.0.set_up_forwarding(flow)).await
    }

    pub async fn check_forwarding(&self, flow: String) -> Result<Forwarding, CoreError> {
        catch_async_result(self.0.check_forwarding(flow)).await
    }

    pub fn mark_forwarding_done(&self, flow: String) -> Forwarding {
        self.0.mark_forwarding_done(flow)
    }

    pub fn opened_forwarding_confirm(&self, flow: String) -> Forwarding {
        self.0.opened_forwarding_confirm(flow)
    }

    pub fn ignore_forwarding_confirm(&self, flow: String) -> Forwarding {
        self.0.ignore_forwarding_confirm(flow)
    }

    pub fn note_typed_otp(&self, flow: String, at: i64) -> Forwarding {
        self.0.note_typed_otp(flow, at)
    }

    pub fn dismiss_forwarding_hint(&self, flow: String) -> Forwarding {
        self.0.dismiss_forwarding_hint(flow)
    }

    pub async fn fetch_forwarded_otp(
        &self,
        flow: String,
        since: i64,
    ) -> Result<Option<String>, CoreError> {
        catch_async_result(self.0.fetch_forwarded_otp(flow, since)).await
    }

    pub async fn turn_off_forwarding(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.turn_off_forwarding(flow)).await
    }

    pub async fn keep_forwarding(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.keep_forwarding(flow)).await
    }

    pub async fn leave_old_forwarding(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.leave_old_forwarding(flow)).await
    }

    pub fn handover(&self, flow: String, event: HandoverEvent) -> Vec<HandoverEffect> {
        self.0.handover(flow, event)
    }

    pub async fn answer_handover(
        &self,
        flow: String,
        request_id: String,
        attempt: u64,
        limit_secs: u32,
    ) -> Result<(), CoreError> {
        catch_async_result(
            self.0
                .answer_handover(flow, request_id, attempt, limit_secs),
        )
        .await
    }

    pub async fn connected_apps(&self, flow: String) -> Result<ConnectedApps, CoreError> {
        catch_async_result(self.0.connected_apps(flow)).await
    }

    pub async fn link_phone(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.link_phone(flow)).await
    }

    pub async fn create_key(
        &self,
        flow: String,
        outings: bool,
        pair_code: Option<String>,
        name: Option<String>,
    ) -> Result<NewKey, CoreError> {
        catch_async_result(self.0.create_key(flow, outings, pair_code, name)).await
    }

    pub async fn rename_key(
        &self,
        flow: String,
        id: String,
        name: String,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.rename_key(flow, id, name)).await
    }

    pub async fn pair_app(&self, flow: String, code: String) -> Result<Option<PairApp>, CoreError> {
        catch_async_result(self.0.pair_app(flow, code)).await
    }

    pub async fn revoke_key(&self, flow: String, id: String) -> Result<(), CoreError> {
        catch_async_result(self.0.revoke_key(flow, id)).await
    }

    pub async fn move_keys(&self, flow: String, from: Option<String>) -> Result<u32, CoreError> {
        catch_async_result(self.0.move_keys(flow, from)).await
    }

    pub async fn set_key_outings(
        &self,
        flow: String,
        id: String,
        outings: bool,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.set_key_outings(flow, id, outings)).await
    }

    pub async fn set_key_session(
        &self,
        flow: String,
        id: String,
        session: bool,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.set_key_session(flow, id, session)).await
    }

    pub async fn pending_session_requests(
        &self,
        flow: String,
    ) -> Result<Vec<SessionRequest>, CoreError> {
        catch_async_result(self.0.pending_session_requests(flow)).await
    }

    pub async fn regno_sharing(&self, flow: String) -> RegnoSharing {
        catch_async_or(self.0.regno_sharing(flow), |_| RegnoSharing::Declined).await
    }

    pub async fn ask_regno_sharing(
        &self,
        flow: String,
        ask: RegnoAsk,
    ) -> Result<RegnoSharing, CoreError> {
        catch_async_result(self.0.ask_regno_sharing(flow, ask)).await
    }

    pub async fn set_regno_sharing(
        &self,
        flow: String,
        answer: RegnoAnswer,
    ) -> Result<RegnoSharing, CoreError> {
        catch_async_result(self.0.set_regno_sharing(flow, answer)).await
    }

    pub async fn server_account(&self, flow: String) -> Result<ServerAccount, CoreError> {
        catch_async_result(self.0.server_account(flow)).await
    }

    pub async fn server_sign_ins(&self, flow: String) -> Result<Vec<ServerSignIn>, CoreError> {
        catch_async_result(self.0.server_sign_ins(flow)).await
    }

    pub async fn server_device(&self, flow: String) -> Result<ServerDevice, CoreError> {
        catch_async_result(self.0.server_device(flow)).await
    }

    pub async fn forwarding_phones(&self, flow: String) -> Result<Vec<MailPhone>, CoreError> {
        catch_async_result(self.0.forwarding_phones(flow)).await
    }

    pub async fn remove_phone(&self, flow: String, id: String) -> Result<(), CoreError> {
        catch_async_result(self.0.remove_phone(flow, id)).await
    }

    pub async fn send_server_semester(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.send_server_semester(flow)).await
    }

    pub async fn set_server_storage(&self, flow: String, enabled: bool) -> Result<(), CoreError> {
        catch_async_result(self.0.set_server_storage(flow, enabled)).await
    }

    pub async fn set_vault_options(
        &self,
        flow: String,
        options: VaultOptions,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.set_vault_options(flow, options)).await
    }

    pub async fn save_server_password(
        &self,
        flow: String,
        gmail: Option<GmailGrant>,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.save_server_password(flow, gmail)).await
    }

    pub async fn resend_server_password(
        &self,
        flow: String,
        gmail: Option<GmailGrant>,
    ) -> Result<bool, CoreError> {
        catch_async_result(self.0.resend_server_password(flow, gmail)).await
    }

    pub async fn forget_server_password(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.forget_server_password(flow)).await
    }

    pub async fn sign_out_of_server(
        &self,
        flow: String,
        everywhere: bool,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.sign_out_of_server(flow, everywhere)).await
    }

    pub async fn delete_server_account(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.delete_server_account(flow)).await
    }

    pub async fn clear_server_sign_ins(&self, flow: String) -> Result<bool, CoreError> {
        catch_async_result(self.0.clear_server_sign_ins(flow)).await
    }

    pub async fn clear_server_session(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.clear_server_session(flow)).await
    }

    pub async fn remove_forwarding_phone(&self, flow: String, id: String) -> Result<(), CoreError> {
        catch_async_result(self.0.remove_forwarding_phone(flow, id)).await
    }

    pub async fn delete_forwarding_everywhere(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.delete_forwarding_everywhere(flow)).await
    }

    pub async fn delete_server_device(&self, flow: String) -> Result<bool, CoreError> {
        catch_async_result(self.0.delete_server_device(flow)).await
    }

    // --- Developer Tools ---

    pub async fn dev_clear_session(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.dev_clear_session(flow)).await
    }

    pub async fn dev_set_account(
        &self,
        flow: String,
        username: String,
        password: String,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.dev_set_account(flow, username, password)).await
    }

    pub fn dev_clear_cache(&self, flow: String, scope: CacheScope) -> Result<(), CoreError> {
        self.0.dev_clear_cache(flow, scope)
    }

    pub fn dev_reset_semester(&self, flow: String) -> Result<(), CoreError> {
        self.0.dev_reset_semester(flow)
    }

    pub fn dev_clear_attendance(&self, flow: String) -> Result<bool, CoreError> {
        self.0.dev_clear_attendance(flow)
    }

    pub fn dev_drop_latest_history(&self, flow: String) -> Result<u32, CoreError> {
        self.0.dev_drop_latest_history(flow)
    }

    pub fn dev_simulate_changes(&self, flow: String) -> Result<u32, CoreError> {
        self.0.dev_simulate_changes(flow)
    }

    pub async fn dev_cookie_editor_json(&self, flow: String) -> Result<Option<String>, CoreError> {
        catch_async_result(self.0.dev_cookie_editor_json(flow)).await
    }

    pub fn dev_forwarding_server(&self, flow: String) -> String {
        self.0.dev_forwarding_server(flow)
    }

    pub fn dev_set_forwarding_server(
        &self,
        flow: String,
        url: Option<String>,
    ) -> Result<(), CoreError> {
        self.0.dev_set_forwarding_server(flow, url)
    }
}

#[boltffi::export]
impl SettingsStore {
    pub fn open(dir: String) -> Self {
        Self(vmate_core::SettingsStore::open(dir))
    }

    pub fn get(&self) -> Settings {
        self.0.get()
    }

    pub fn needs_import(&self) -> bool {
        self.0.needs_import()
    }

    pub fn set(&self, change: SettingChange) -> Settings {
        self.0.set(change)
    }

    pub fn import(&self, prefs: HashMap<String, PrefValue>) -> Result<Settings, CoreError> {
        self.0.import(prefs)
    }

    pub fn import_legacy(&self, prefs: HashMap<String, PrefValue>) -> Result<Settings, CoreError> {
        self.0.import_legacy(prefs)
    }
}

#[boltffi::export]
impl ShellWatch {
    pub fn stop(&self) {
        self.0.stop();
    }
}

#[boltffi::export]
impl PageWatch {
    pub async fn refresh(
        &self,
        flow: String,
        trigger: String,
        user: bool,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.clone().refresh(flow, trigger, user)).await
    }

    pub fn reload_cache(&self, flow: String) {
        self.0.reload_cache(flow);
    }

    pub fn shown(&self, on: bool) {
        self.0.shown(on);
    }

    pub fn stop(&self) {
        self.0.stop();
    }

    pub fn key(&self) -> String {
        self.0.key()
    }
}

#[boltffi::export]
impl LiveWatch {
    pub fn stop(&self) {
        self.0.stop();
    }
}

#[boltffi::export]
impl LogView {
    pub fn new(cache_dir: String, max: u32) -> Self {
        Self(vmate_core::LogView::new(cache_dir, max))
    }

    pub fn poll(&self) -> bool {
        self.0.poll()
    }

    pub fn has_flows(&self) -> bool {
        self.0.has_flows()
    }

    pub fn flows(&self, min: LogLevel, text: String) -> Vec<FlowSummary> {
        self.0.flows(min, text)
    }

    pub fn flow(&self, id: String, min: LogLevel) -> Option<FlowDetail> {
        self.0.flow(id, min)
    }

    pub fn runs(&self, since: i64, otp_pending: bool, older: bool) -> Vec<Run> {
        self.0.runs(since, otp_pending, older)
    }
}

#[boltffi::export]
impl OtpEntry {
    pub fn new(message: String, issued_at: u64, listener: Arc<dyn OtpEntryListener>) -> Self {
        Self(vmate_core::OtpEntry::new(
            message,
            issued_at,
            host::otp_entry_listener(listener),
        ))
    }

    pub fn view(&self) -> OtpEntryView {
        self.0.view()
    }

    pub fn start(&self, core: &Core, flow: String) {
        self.0.clone().start(core.0.clone(), flow);
    }

    pub fn stop(&self) {
        self.0.stop();
    }

    pub async fn submit(&self, core: &Core, flow: String, code: String) -> Result<bool, CoreError> {
        catch_async_result(self.0.submit(core.0.clone(), flow, code)).await
    }

    pub async fn resend(&self, core: &Core, flow: String) -> bool {
        catch_async_default(self.0.resend(core.0.clone(), flow)).await
    }

    pub fn autofill(&self, core: &Core, src: String) {
        self.0.clone().autofill(core.0.clone(), src);
    }

    pub fn reissued(&self, issued_at: u64) {
        self.0.reissued(issued_at);
    }
}

// --- Exported free functions ---

#[boltffi::export]
pub fn obs_init(data_dir: String) {
    vmate_core::obs::init(data_dir, android_log::platform_sink());
}

#[boltffi::export]
pub fn log_event(
    level: String,
    src: String,
    flow: Option<String>,
    msg: String,
    fields: HashMap<String, String>,
) {
    vmate_core::obs::set_sink(android_log::platform_sink());
    vmate_core::log_event(level, src, flow, msg, fields);
}

#[boltffi::export]
pub fn activity_save(cache_dir: String, since: i64) {
    vmate_core::activity_save(cache_dir, since);
}

#[boltffi::export]
pub fn gmail_parse_client(bytes: Vec<u8>) -> Result<GmailClient, GmailError> {
    vmate_core::gmail_parse_client(bytes)
}

#[boltffi::export]
pub fn gmail_otp(message_json: String, since: i64) -> Option<String> {
    vmate_core::gmail_otp(message_json, since)
}

#[boltffi::export]
pub fn otp_lifetime_secs() -> u32 {
    vmate_core::otp_lifetime_secs()
}

#[boltffi::export]
pub fn biometric_backoff_secs() -> u64 {
    vmate_core::biometric_backoff_secs()
}

#[boltffi::export]
pub fn default_server() -> String {
    vmate_core::default_server()
}

#[boltffi::export]
pub fn pair_code(text: String) -> Option<String> {
    vmate_core::pair_code(text)
}

#[boltffi::export]
pub fn batched_pages() -> Vec<String> {
    vmate_core::batched_pages()
}

#[boltffi::export]
pub fn vtop_intermediate_ca() -> String {
    vmate_core::vtop_intermediate_ca()
}
