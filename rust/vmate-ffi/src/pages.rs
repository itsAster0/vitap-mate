//! VTOP page read, fetch, write, calendar, outings, biometric, wrapped and changes exports on
//! [`Core`].

use std::sync::Arc;

use vmate_domain::biometric_job::{BiometricRun, BiometricRunEnd, BiometricStep};
use vmate_domain::policy::problem::{CoreError, Problem};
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
    Attendance, AttendanceDetail, CourseOutlook, NextClass, Timetable, TimetableDay,
};
use vtop_analytics::wrapped::{WrappedReport, WrappedStale};

use crate::host::{self, BiometricProgress};
use crate::{Core, catch_async_or, catch_async_result};

#[boltffi::export]
impl Core {
    // --- Attendance & Timetable ---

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

    // --- Calendar, Marks, Exams, Grades & Profile ---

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

    pub fn calendar_plan(&self, flow: String, at_ms: i64, rows: Vec<CalendarRow>) -> CalendarDiff {
        self.0.calendar_plan(flow, at_ms, rows)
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

    // --- Course Page ---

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

    // --- Outings ---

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

    // --- Biometric & Wrapped ---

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

    // --- Changes ---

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
}
