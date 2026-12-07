//! Semester Wrapped: reads the selected semester's cached pages for
//! [`vtop_analytics::wrapped::build`]. Logs say which facts exist, never their values.

use std::collections::HashMap;

use tracing::info;
use vtop_analytics::biometric::BiometricDay;
use vtop_analytics::calendar::SemesterCalendar;
use vtop_analytics::records::Attendance;
use vtop_analytics::wrapped::{
    WrappedInputs, WrappedReport, WrappedStale, build, missing_biometric_days, previous_semester,
    wrapped_stale,
};
use vtop_client::types::{
    AcademicCalendarData, AttendanceData, GeneralOutingData, SemesterData, TimetableData,
    WeekendOutingData,
};

use crate::pages::outing;
use crate::{ATTENDANCE, CALENDAR, Core, PAGES, SEMESTERS, TIMETABLE, traced, traced_sync};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::settings_rows::TunableKey;
use vmate_domain::policy::source_plan::SecondaryPolicy;

impl Core {
    /// The selected semester's story; none until its classes are over (today after the last
    /// instructional day) or without a calendar. No network.
    pub fn cached_wrapped(&self, flow: String) -> Option<WrappedReport> {
        traced_sync("cached_wrapped", &flow, || {
            Ok(self.wrapped(&flow, self.ist_now().0))
        })
        .ok()
        .flatten()
    }

    /// Which of the grades of `semester_id` and the grade history to fetch for the story: not
    /// saved, or saved while the story lacks them (no grade posted, no CGPA) and older than
    /// [`TunableKey::WrappedRefetch`].
    pub fn wrapped_stale(&self, flow: String, semester_id: String) -> WrappedStale {
        let max_age = i64::from(self.settings().tunable(TunableKey::WrappedRefetch)) * 3600;
        let now = self.shared.runtime.clock().now_ms() / 1000;
        let report = self.cached_wrapped(flow.clone());
        wrapped_stale(
            self.cached_grades(flow.clone(), semester_id)
                .map(|g| g.updated_at),
            self.cached_grade_history(flow).map(|g| g.updated_at),
            report.as_ref(),
            now,
            max_age,
        )
    }

    /// The selected semester's class days up to today without a complete cached biometric
    /// copy. No network.
    pub fn wrapped_missing_days(&self, flow: String) -> Vec<i32> {
        traced_sync("wrapped_missing_days", &flow, || {
            let today = self.ist_now().0;
            let calendar = self.read_page::<AcademicCalendarData>(CALENDAR);
            let class_days = calendar
                .as_ref()
                .map_or_default(|data| SemesterCalendar::of(data).class_days());
            let cached = self.biometric_days(class_days.into_iter().filter(|&day| day <= today));
            let missing = missing_biometric_days(calendar.as_ref(), today, &cached);
            info!(missing = missing.len(), "wrapped missing days");
            Ok(missing)
        })
        .unwrap_or_default()
    }

    /// Fetches the next older semester's attendance into its own pages folder when it isn't
    /// cached: one VTOP request, none without an older semester.
    pub async fn fetch_wrapped_previous(&self, flow: String) -> Result<(), CoreError> {
        traced("fetch_wrapped_previous", &flow, async {
            let Some((previous, _)) = self
                .read_kept::<SemesterData>(SEMESTERS)
                .and_then(|list| previous_semester(&list, &self.pick(&list)?))
            else {
                info!("no older semester");
                return Ok(());
            };
            let path = format!("{PAGES}/{previous}/{ATTENDANCE}");
            if self.read_kept::<AttendanceData>(&path).is_some() {
                info!("older semester's attendance cached");
                return Ok(());
            }
            let data = self
                .saved_with(
                    // VITian's attendance is the running semester's.
                    SecondaryPolicy::Skip,
                    None,
                    &vtop_client::spec::ATTENDANCE,
                    Some(&previous),
                    &[],
                    Some(path),
                )
                .await?;
            info!(courses = data.records.len(), "older semester's attendance");
            Ok(())
        })
        .await
    }
}

impl Core {
    fn wrapped(&self, flow: &str, today: i32) -> Option<WrappedReport> {
        let list = self.read_kept::<SemesterData>(SEMESTERS)?;
        let semester_id = self.pick(&list)?;
        let calendar = self.read_page::<AcademicCalendarData>(CALENDAR)?;
        let semester = SemesterCalendar::of(&calendar);
        let (Some(first_day), Some(last_day)) =
            (semester.first_class_day(), semester.last_class_day())
        else {
            info!("no class days in the calendar");
            return None;
        };
        let attendance = self.read_page::<AttendanceData>(ATTENDANCE);
        let histories: HashMap<String, _> = attendance
            .clone()
            .map_or_default(|data| Attendance::from(data).courses)
            .iter()
            .filter_map(|course| Some((course.key.clone(), self.cached_history(course)?)))
            .collect();
        let timetable = self.read_page::<TimetableData>(TIMETABLE);
        let grade_history = self.cached_grade_history(flow.to_string());
        let own_grades = self.cached_grades(flow.to_string(), semester_id.clone());
        let previous = previous_semester(&list, &semester_id);
        let previous_attendance = previous.as_ref().and_then(|(id, _)| {
            self.read_kept::<AttendanceData>(&format!("{PAGES}/{id}/{ATTENDANCE}"))
        });
        let exams = self.cached_exams(flow.to_string(), String::new());
        let marks = self.cached_marks(flow.to_string(), String::new());
        let general_outing =
            self.read_kept::<GeneralOutingData>(&format!("{PAGES}/{}", outing::GENERAL));
        let weekend_outing =
            self.read_kept::<WeekendOutingData>(&format!("{PAGES}/{}", outing::WEEKEND));
        // Class days and every day the outings window reads.
        let window_end = semester.last_listed_day().unwrap_or(last_day);
        let biometric_days = self.biometric_days(first_day..=window_end);
        // The tape's seed: the student and semester, so it plays the same every time.
        let regno = self
            .saved_regno()
            .or_else(|| grade_history.as_ref().map(|h| h.reg_no.clone()))
            .unwrap_or_default();
        let semester_name = list
            .semesters
            .iter()
            .find(|semester| semester.id == semester_id)
            .map_or("", |semester| semester.name.as_str());
        let Some(report) = build(&WrappedInputs {
            semester_id: &semester_id,
            semester_name,
            today,
            regno: &regno,
            calendar: &calendar,
            attendance: attendance.as_ref(),
            histories: &histories,
            timetable: timetable.as_ref(),
            grade_history: grade_history.as_ref(),
            own_grades: own_grades.as_ref(),
            previous_semester_name: previous.as_ref().map(|(_, name)| name.as_str()),
            previous_attendance: previous_attendance.as_ref(),
            exams: exams.as_ref(),
            marks: marks.as_ref(),
            general_outing: general_outing.as_ref(),
            weekend_outing: weekend_outing.as_ref(),
            biometric_days: &biometric_days,
        }) else {
            info!(days_left = last_day + 1 - today, "classes not over");
            return None;
        };
        info!(
            courses = report.courses,
            classes = histories.values().map(Vec::len).sum::<usize>(),
            biometric_days = biometric_days.values().filter(|day| day.complete).count(),
            attendance = report.attendance.is_some(),
            mosaic = report.mosaic.is_some(),
            arc = report.arc.is_some(),
            on_duty = report.on_duty.is_some(),
            streak = report.streak.is_some(),
            comeback = report.comeback.is_some(),
            close_call = report.close_call.is_some(),
            traps = report.traps.is_some(),
            ffcs = report.ffcs.is_some(),
            habits = report.habits.is_some(),
            day_half = report.day_half.is_some(),
            time = report.time.is_some(),
            places = report.places.is_some(),
            marks = report.marks.is_some(),
            full_marks = report.full_marks.is_some(),
            assessments = report.assessments.is_some(),
            exams = report.exams.is_some(),
            crunch = report.crunch.is_some(),
            grades = report.grades.is_some(),
            cgpa = report.cgpa.is_some(),
            degree = report.degree.is_some(),
            roi = report.roi.is_some(),
            mixtape = report.mixtape.is_some(),
            outings = report.outings.is_some(),
            hostel = report.hostel.is_some(),
            moves = report.moves.is_some(),
            previous = report.previous.is_some(),
            traits = report.traits.len(),
            "wrapped"
        );
        Some(report)
    }

    /// The cached biometric copies of `days`, by day.
    fn biometric_days(&self, days: impl IntoIterator<Item = i32>) -> HashMap<i32, BiometricDay> {
        days.into_iter()
            .filter_map(|day| Some((day, BiometricDay::new(day, &self.cached_day(day)?))))
            .collect()
    }
}

#[cfg(test)]
mod tests;
