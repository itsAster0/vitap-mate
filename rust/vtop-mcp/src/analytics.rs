//! Precomputed analytics attached to MCP tool responses, powered by `vtop-analytics`.
//!
//! Every `enrich_*` helper preserves the raw VTOP JSON fields at the top level via
//! `#[serde(flatten)]` and adds an `analytics` object computed by the exact same
//! calculators the phone app uses.

use std::collections::HashMap;

use serde::Serialize;
use vtop_analytics::biometric::{BiometricDay, PunchKind};
use vtop_analytics::calendar::{CalendarKind, SemesterCalendar};
use vtop_analytics::exams::{Exams, ScheduledPaper};
use vtop_analytics::grades_plan::{
    GradeDetails, GradeHistory, Grades, counts as grade_counts, grade_points, letter_for,
    plan_courses, semester_summary,
};
use vtop_analytics::marks::{Marks, ScoreBand};
use vtop_analytics::outing::{
    GeneralOuting, OutingMoment, OutingRequest, OutingStanding, WeekendOuting,
    general_outing_times, time::outing_date,
};
use vtop_analytics::records::{
    Attendance, AttendanceCourse, AttendanceDetail, AttendanceProjection, CalendarMark, ClassKind,
    ClassSlot, ClassStatus, Debar, THRESHOLD, Timetable, ist_at, ist_day, longest_run,
    next_classes, project_attendance, timetable_days,
};
use vtop_client::dates::{self, IST_OFFSET_SECS, Weekday, iso_date};
use vtop_client::types::{
    AcademicCalendarData, AttendanceData, BiometricData, ExamScheduleData, FullAttendanceData,
    GeneralOutingData, GradeDetailsData, GradeHistoryData, GradeViewData, MarksData, TimetableData,
    WeekendOutingData,
};

/// India Standard Time offset in minutes (UTC+05:30).
const IST_OFFSET_MINUTES: i32 = (IST_OFFSET_SECS / 60) as i32;

/// Keeps every raw VTOP field at the top level while attaching precomputed
/// `vtop-analytics` results under `"analytics"`.
#[derive(Debug, Serialize)]
pub struct Enriched<T, A> {
    #[serde(flatten)]
    pub raw: T,
    pub analytics: A,
}

fn class_kind_str(kind: ClassKind) -> &'static str {
    match kind {
        ClassKind::Theory => "theory",
        ClassKind::Lab => "lab",
    }
}

fn score_band_str(band: ScoreBand) -> &'static str {
    match band {
        ScoreBand::Strong => "strong",
        ScoreBand::Fair => "fair",
        ScoreBand::Low => "low",
        ScoreBand::Absent => "absent",
        ScoreBand::NotPosted => "not_posted",
    }
}

fn calendar_mark_str(mark: CalendarMark) -> &'static str {
    match mark {
        CalendarMark::Exam => "exam",
        CalendarMark::LabFat => "lab_fat",
        CalendarMark::Holiday => "holiday",
        CalendarMark::NoClasses => "no_classes",
        CalendarMark::Special => "special",
        CalendarMark::Classes => "classes",
    }
}

fn calendar_kind_str(kind: &CalendarKind) -> &'static str {
    match kind {
        CalendarKind::Instructional => "instructional",
        CalendarKind::WorkingDay { .. } => "working_day",
        CalendarKind::LabFat => "lab_fat",
        CalendarKind::Holiday => "holiday",
        CalendarKind::NoInstructional => "no_instructional",
        CalendarKind::Exam { .. } => "exam",
        CalendarKind::Other => "other",
    }
}

fn punch_kind_str(kind: PunchKind) -> &'static str {
    match kind {
        PunchKind::Entry => "entry",
        PunchKind::Exit => "exit",
        PunchKind::Other => "other",
    }
}

fn outing_standing_str(standing: OutingStanding) -> &'static str {
    match standing {
        OutingStanding::Pending => "pending",
        OutingStanding::Approved => "approved",
        OutingStanding::Rejected => "rejected",
        OutingStanding::Other => "other",
    }
}

fn format_hhmm(minutes: i32) -> String {
    let clamped = minutes.rem_euclid(1440);
    format!("{:02}:{:02}", clamped / 60, clamped % 60)
}

fn weekday_name_mon0(mon0: i32) -> &'static str {
    u8::try_from(mon0)
        .ok()
        .and_then(Weekday::from_mon0)
        .map_or("Unknown", Weekday::name)
}

fn pass_fail_counts(counts: &[vtop_analytics::grades_plan::GradeCount]) -> (i32, i32) {
    let mut passed = 0;
    let mut failed = 0;
    for entry in counts {
        match entry.grade.as_str() {
            "S" | "A" | "B" | "C" | "D" | "E" | "P" => passed += entry.count,
            "F" | "N" => failed += entry.count,
            _ => {}
        }
    }
    (passed, failed)
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

// ---------------------------------------------------------------------------
// Attendance
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct AttendanceAnalytics {
    pub threshold: i32,
    pub total_courses: usize,
    pub safe_courses: usize,
    pub below_threshold_courses: usize,
    pub debarred_courses: usize,
    pub courses: Vec<AttendanceCourseAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct AttendanceCourseAnalytics {
    pub key: String,
    pub course_id: String,
    pub course_type: String,
    pub code: String,
    pub name: String,
    pub kind: &'static str,
    pub faculty: String,
    pub attended: i32,
    pub total: i32,
    pub counted: i32,
    pub sessions_attended: i32,
    pub sessions_held: i32,
    pub sessions_unposted: i32,
    pub vtop_percent: f64,
    pub reported_percent: Option<f64>,
    pub exact_percent: f64,
    pub exact_label: String,
    pub safe: bool,
    pub can_skip: i32,
    pub must_attend: i32,
    pub advice: String,
    pub debarred: bool,
    pub debar: Option<DebarAnalytics>,
    pub debar_line: Option<String>,
    pub if_skip_next: ProjectionAnalytics,
    pub if_attend_next: ProjectionAnalytics,
}

#[derive(Debug, Serialize)]
pub struct DebarAnalytics {
    pub exam: Option<String>,
    pub permitted: bool,
    pub next_exam: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProjectionAnalytics {
    pub percent: f64,
    pub label: String,
    pub delta_label: Option<String>,
    pub safe: bool,
    pub attended: i32,
    pub total: i32,
}

impl From<Debar> for DebarAnalytics {
    fn from(debar: Debar) -> Self {
        Self {
            exam: debar.exam,
            permitted: debar.permitted,
            next_exam: debar.next_exam,
        }
    }
}

impl From<AttendanceProjection> for ProjectionAnalytics {
    fn from(projection: AttendanceProjection) -> Self {
        Self {
            percent: round2(projection.percent),
            label: projection.label,
            delta_label: projection.delta_label,
            safe: projection.safe,
            attended: projection.attended,
            total: projection.total,
        }
    }
}

pub fn enrich_attendance(data: AttendanceData) -> Enriched<AttendanceData, AttendanceAnalytics> {
    let view = Attendance::from(data.clone());
    let mut safe_courses = 0;
    let mut below_threshold_courses = 0;
    let mut debarred_courses = 0;
    let courses: Vec<AttendanceCourseAnalytics> = view
        .courses
        .into_iter()
        .map(|course| {
            if course.safe {
                safe_courses += 1;
            } else {
                below_threshold_courses += 1;
            }
            if course.debarred {
                debarred_courses += 1;
            }
            let current = project_attendance(course.clone(), 0, 0, 0);
            let skip_next = project_attendance(course.clone(), 0, 1, 0);
            let attend_next = project_attendance(course.clone(), 1, 0, 0);
            AttendanceCourseAnalytics {
                key: course.key,
                course_id: course.course_id,
                course_type: course.course_type,
                code: course.code,
                name: course.name,
                kind: class_kind_str(course.kind),
                faculty: course.faculty,
                attended: course.attended,
                total: course.total,
                counted: course.counted,
                sessions_attended: course.sessions_attended,
                sessions_held: course.sessions_held,
                sessions_unposted: course.sessions_unposted,
                vtop_percent: round2(course.percent),
                reported_percent: course.reported_percent,
                exact_percent: round2(current.base_percent),
                exact_label: current.base_label,
                safe: course.safe,
                can_skip: course.can_skip,
                must_attend: course.must_attend,
                advice: course.advice,
                debarred: course.debarred,
                debar: course.debar.map(DebarAnalytics::from),
                debar_line: course.debar_line,
                if_skip_next: ProjectionAnalytics::from(skip_next),
                if_attend_next: ProjectionAnalytics::from(attend_next),
            }
        })
        .collect();
    let analytics = AttendanceAnalytics {
        threshold: THRESHOLD,
        total_courses: courses.len(),
        safe_courses,
        below_threshold_courses,
        debarred_courses,
        courses,
    };
    Enriched {
        raw: data,
        analytics,
    }
}

// ---------------------------------------------------------------------------
// Full Attendance
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct FullAttendanceAnalytics {
    pub total_sessions: usize,
    pub present: i32,
    pub on_duty: i32,
    pub absent: i32,
    pub unposted: usize,
    pub other: usize,
    pub streak: i32,
    pub longest_streak: Option<StreakAnalytics>,
    pub last_missed_date: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StreakAnalytics {
    pub length: i32,
    pub first_date: String,
    pub last_date: String,
}

pub fn enrich_full_attendance(
    data: FullAttendanceData,
) -> Enriched<FullAttendanceData, FullAttendanceAnalytics> {
    let stub = AttendanceCourse {
        key: String::new(),
        course_id: data.course_id.clone(),
        course_type: data.course_type.clone(),
        code: String::new(),
        name: String::new(),
        kind: ClassKind::Theory,
        category: String::new(),
        faculty: String::new(),
        attended: 0,
        total: 0,
        counted: 0,
        sessions_attended: 0,
        sessions_held: 0,
        sessions_unposted: 0,
        percent: 0.0,
        reported_percent: None,
        safe: true,
        can_skip: 0,
        must_attend: 0,
        advice: String::new(),
        debarred: false,
        debar: None,
        debar_line: None,
        raw_debar_status: String::new(),
    };
    let detail = AttendanceDetail::new(stub, data.clone(), Vec::new());
    let run_input: Vec<(i32, Option<i32>, Option<ClassStatus>)> = detail
        .classes
        .iter()
        .map(|class| (class.day, class.start, class.status))
        .collect();
    let longest_streak = longest_run(&run_input).map(|(length, first, last)| StreakAnalytics {
        length,
        first_date: iso_date(i64::from(first)),
        last_date: iso_date(i64::from(last)),
    });
    let unposted = detail
        .classes
        .iter()
        .filter(|class| class.status.is_none())
        .count();
    let other = detail
        .classes
        .iter()
        .filter(|class| class.status == Some(ClassStatus::Other))
        .count();
    let analytics = FullAttendanceAnalytics {
        total_sessions: detail.classes.len(),
        present: detail.present,
        on_duty: detail.on_duty,
        absent: detail.absent,
        unposted,
        other,
        streak: detail.streak,
        longest_streak,
        last_missed_date: detail.last_missed.map(|day| iso_date(i64::from(day))),
    };
    Enriched {
        raw: data,
        analytics,
    }
}

// ---------------------------------------------------------------------------
// Grades, Grade Details, Grade History
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct GradeCountAnalytics {
    pub grade: String,
    pub count: i32,
}

#[derive(Debug, Serialize)]
pub struct GradesAnalytics {
    pub gpa: Option<f64>,
    pub letter: Option<String>,
    pub credits: f64,
    pub total_courses: usize,
    pub passed_courses: i32,
    pub failed_courses: i32,
    pub counts: Vec<GradeCountAnalytics>,
    pub courses: Vec<GradeCourseAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct GradeCourseAnalytics {
    pub course_id: String,
    pub code: String,
    pub title: String,
    pub course_type: String,
    pub grading_type: String,
    pub total: String,
    pub grade: String,
    pub grade_points: Option<f64>,
    pub credits: Option<f64>,
}

pub fn enrich_grades(
    data: GradeViewData,
    history: Option<GradeHistoryData>,
) -> Enriched<GradeViewData, GradesAnalytics> {
    let grades = Grades::new(data.clone(), &data.semester_id);
    let history = history.map(GradeHistory::from);
    let summary = semester_summary(grades.courses.clone(), history);
    let (passed_courses, failed_courses) = pass_fail_counts(&summary.counts);
    let courses: Vec<GradeCourseAnalytics> = grades
        .courses
        .into_iter()
        .zip(summary.course_credits)
        .map(|(course, credits)| GradeCourseAnalytics {
            grade_points: grade_points(&course.grade),
            course_id: course.course_id,
            code: course.code,
            title: course.title,
            course_type: course.course_type,
            grading_type: course.grading_type,
            total: course.total,
            grade: course.grade,
            credits,
        })
        .collect();
    let counts = summary
        .counts
        .into_iter()
        .map(|entry| GradeCountAnalytics {
            grade: entry.grade,
            count: entry.count,
        })
        .collect();
    let analytics = GradesAnalytics {
        gpa: summary.gpa.map(round2),
        letter: summary.gpa.map(|gpa| letter_for(gpa).to_string()),
        credits: summary.credits,
        total_courses: courses.len(),
        passed_courses,
        failed_courses,
        counts,
        courses,
    };
    Enriched {
        raw: data,
        analytics,
    }
}

#[derive(Debug, Serialize)]
pub struct GradeDetailsAnalytics {
    pub grand_total: String,
    pub placeholder: bool,
    pub cutoffs: Vec<GradeCutoffAnalytics>,
    pub sections: Vec<MarkSectionAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct GradeCutoffAnalytics {
    pub grade: String,
    pub range: String,
}

#[derive(Debug, Serialize)]
pub struct MarkSectionAnalytics {
    pub title: String,
    pub total: String,
    pub marks: Vec<GradeMarkAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct GradeMarkAnalytics {
    pub title: String,
    pub scored: String,
    pub max: String,
    pub weighted: String,
    pub weightage: String,
    pub percent: Option<f64>,
    pub band: &'static str,
}

pub fn enrich_grade_details(
    data: GradeDetailsData,
) -> Enriched<GradeDetailsData, GradeDetailsAnalytics> {
    let details = GradeDetails::from(data.clone());
    let analytics = GradeDetailsAnalytics {
        grand_total: details.grand_total,
        placeholder: details.placeholder,
        cutoffs: details
            .cutoffs
            .into_iter()
            .map(|cutoff| GradeCutoffAnalytics {
                grade: cutoff.grade,
                range: cutoff.range,
            })
            .collect(),
        sections: details
            .sections
            .into_iter()
            .map(|section| MarkSectionAnalytics {
                title: section.title,
                total: section.total,
                marks: section
                    .marks
                    .into_iter()
                    .map(|mark| GradeMarkAnalytics {
                        title: mark.title,
                        scored: mark.scored,
                        max: mark.max,
                        weighted: mark.weighted,
                        weightage: mark.weightage,
                        percent: mark.percent.map(round2),
                        band: score_band_str(mark.band),
                    })
                    .collect(),
            })
            .collect(),
    };
    Enriched {
        raw: data,
        analytics,
    }
}

#[derive(Debug, Serialize)]
pub struct GradeHistoryAnalytics {
    pub cgpa: String,
    pub credits_earned: String,
    pub credits_registered: String,
    pub course_count: i32,
    pub passed_courses: i32,
    pub failed_courses: i32,
    pub mix: Vec<GradeCountAnalytics>,
    pub filters: Vec<GradeCountAnalytics>,
    pub sessions: Vec<GradeSessionAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct GradeSessionAnalytics {
    pub month: String,
    pub label: String,
    pub short: String,
    pub gpa: Option<f64>,
    pub letter: Option<String>,
    pub credits: f64,
    pub course_count: usize,
    pub passed_courses: i32,
    pub failed_courses: i32,
    pub counts: Vec<GradeCountAnalytics>,
}

pub fn enrich_grade_history(
    data: GradeHistoryData,
) -> Enriched<GradeHistoryData, GradeHistoryAnalytics> {
    let history = GradeHistory::from(data.clone());
    let (passed_courses, failed_courses) = pass_fail_counts(&history.filters);
    let sessions = history
        .sessions
        .into_iter()
        .map(|session| {
            let counts_raw = grade_counts(session.courses.iter().map(|c| c.grade.as_str()));
            let (passed, failed) = pass_fail_counts(&counts_raw);
            let credits: f64 = session
                .courses
                .iter()
                .filter_map(|course| {
                    let credit = course.credits?;
                    (course.grade != "N" && grade_points(&course.grade).is_some() && credit > 0.0)
                        .then_some(credit)
                })
                .sum();
            GradeSessionAnalytics {
                month: session.month,
                label: session.label,
                short: session.short,
                gpa: session.gpa.map(round2),
                letter: session.gpa.map(|gpa| letter_for(gpa).to_string()),
                credits,
                course_count: session.courses.len(),
                passed_courses: passed,
                failed_courses: failed,
                counts: counts_raw
                    .into_iter()
                    .map(|entry| GradeCountAnalytics {
                        grade: entry.grade,
                        count: entry.count,
                    })
                    .collect(),
            }
        })
        .collect();
    let analytics = GradeHistoryAnalytics {
        cgpa: history.cgpa,
        credits_earned: history.credits_earned,
        credits_registered: history.credits_registered,
        course_count: history.course_count,
        passed_courses,
        failed_courses,
        mix: history
            .mix
            .into_iter()
            .map(|entry| GradeCountAnalytics {
                grade: entry.grade,
                count: entry.count,
            })
            .collect(),
        filters: history
            .filters
            .into_iter()
            .map(|entry| GradeCountAnalytics {
                grade: entry.grade,
                count: entry.count,
            })
            .collect(),
        sessions,
    };
    Enriched {
        raw: data,
        analytics,
    }
}

// ---------------------------------------------------------------------------
// Timetable
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct TimetableAnalytics {
    pub total_credits: f64,
    pub courses: Vec<PlannedCourseSummary>,
    pub days: Vec<TimetableWeekdayAnalytics>,
    pub today: TimetableTodayAnalytics,
    pub next_classes: Vec<NextClassAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct PlannedCourseSummary {
    pub code: String,
    pub name: String,
    pub credits: f64,
}

#[derive(Debug, Serialize)]
pub struct TimetableWeekdayAnalytics {
    pub weekday: &'static str,
    pub slots: Vec<TimetableSlotAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct TimetableTodayAnalytics {
    pub date: String,
    pub weekday: &'static str,
    pub slots: Vec<TimetableSlotAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct TimetableSlotAnalytics {
    pub start: String,
    pub end: String,
    pub start_minutes: i32,
    pub end_minutes: i32,
    pub code: String,
    pub name: String,
    pub kind: &'static str,
    pub slot: String,
    pub room: String,
    pub block: String,
    pub faculty: String,
    pub credits: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct NextClassAnalytics {
    pub code: String,
    pub kind: &'static str,
    pub days_ahead: i32,
    pub date: String,
    pub weekday: &'static str,
    pub start: String,
    pub start_minutes: i32,
}

impl From<&ClassSlot> for TimetableSlotAnalytics {
    fn from(slot: &ClassSlot) -> Self {
        Self {
            start: format_hhmm(slot.start),
            end: format_hhmm(slot.end),
            start_minutes: slot.start,
            end_minutes: slot.end,
            code: slot.code.clone(),
            name: slot.name.clone(),
            kind: class_kind_str(slot.kind),
            slot: slot.slot.clone(),
            room: slot.room.clone(),
            block: slot.block.clone(),
            faculty: slot.faculty.clone(),
            credits: slot.credits,
        }
    }
}

pub fn enrich_timetable(
    data: TimetableData,
    now_unix: i64,
) -> Enriched<TimetableData, TimetableAnalytics> {
    let timetable = Timetable::from(data.clone());
    let (today_day, _) = ist_at(now_unix * 1000);
    let planned = plan_courses(&data);
    let total_credits: f64 = planned.iter().map(|course| course.credits).sum();
    let courses = planned
        .into_iter()
        .map(|course| PlannedCourseSummary {
            code: course.code,
            name: course.name,
            credits: course.credits,
        })
        .collect();
    let days = Weekday::ALL
        .into_iter()
        .filter_map(|weekday| {
            let slots: Vec<TimetableSlotAnalytics> = timetable
                .slots
                .iter()
                .filter(|slot| slot.day == i32::from(weekday.mon0()))
                .map(TimetableSlotAnalytics::from)
                .collect();
            (!slots.is_empty()).then(|| TimetableWeekdayAnalytics {
                weekday: weekday.name(),
                slots,
            })
        })
        .collect();
    let today_slots = timetable_days(&timetable.slots, today_day, 1, None)
        .into_iter()
        .next()
        .map(|day| {
            day.classes
                .iter()
                .map(|class| TimetableSlotAnalytics::from(&class.slot))
                .collect()
        })
        .unwrap_or_default();
    let today = TimetableTodayAnalytics {
        date: iso_date(i64::from(today_day)),
        weekday: dates::weekday(i64::from(today_day)).name(),
        slots: today_slots,
    };
    let next_classes = next_classes(&timetable.slots, now_unix, IST_OFFSET_MINUTES, None)
        .into_iter()
        .map(|next| {
            let target_day = i64::from(today_day + next.days_ahead);
            NextClassAnalytics {
                code: next.code,
                kind: class_kind_str(next.kind),
                days_ahead: next.days_ahead,
                date: iso_date(target_day),
                weekday: dates::weekday(target_day).name(),
                start: format_hhmm(next.start),
                start_minutes: next.start,
            }
        })
        .collect();
    let analytics = TimetableAnalytics {
        total_credits,
        courses,
        days,
        today,
        next_classes,
    };
    Enriched {
        raw: data,
        analytics,
    }
}

// ---------------------------------------------------------------------------
// Marks
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct MarksAnalytics {
    pub courses: Vec<MarksCourseAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct MarksCourseAnalytics {
    pub key: String,
    pub code: String,
    pub name: String,
    pub kind: &'static str,
    pub course_type: String,
    pub faculty: String,
    pub slot: String,
    pub weighted: f64,
    pub max_weighted: f64,
    pub remaining_weightage: f64,
    pub percent: Option<f64>,
    pub band: &'static str,
    pub assessments: Vec<AssessmentAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct AssessmentAnalytics {
    pub title: String,
    pub scored: Option<f64>,
    pub max: f64,
    pub weightage: Option<f64>,
    pub weighted: Option<f64>,
    pub reported_weighted: Option<f64>,
    pub percent: Option<f64>,
    pub band: &'static str,
    pub status: String,
    pub remark: Option<String>,
    pub reevaluation: bool,
}

pub fn enrich_marks(data: MarksData) -> Enriched<MarksData, MarksAnalytics> {
    let seen = HashMap::new();
    let view = Marks::new(data.clone(), &seen);
    let courses = view
        .courses
        .into_iter()
        .map(|course| MarksCourseAnalytics {
            key: course.key,
            code: course.code,
            name: course.name,
            kind: class_kind_str(course.kind),
            course_type: course.course_type,
            faculty: course.faculty,
            slot: course.slot,
            weighted: course.weighted,
            max_weighted: course.max_weighted,
            remaining_weightage: round2((100.0 - course.max_weighted).max(0.0)),
            percent: course.percent.map(round2),
            band: score_band_str(course.band),
            assessments: course
                .assessments
                .into_iter()
                .map(|assessment| AssessmentAnalytics {
                    title: assessment.title,
                    scored: assessment.scored,
                    max: assessment.max,
                    weightage: assessment.weightage,
                    weighted: assessment.weighted,
                    reported_weighted: assessment.reported_weighted,
                    percent: assessment.percent.map(round2),
                    band: score_band_str(assessment.band),
                    status: assessment.status,
                    remark: assessment.remark,
                    reevaluation: assessment.reevaluation,
                })
                .collect(),
        })
        .collect();
    Enriched {
        raw: data,
        analytics: MarksAnalytics { courses },
    }
}

// ---------------------------------------------------------------------------
// Exam Schedule
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct ExamScheduleAnalytics {
    pub today: String,
    pub next_group: Option<String>,
    pub next_paper: Option<NextExamPaperAnalytics>,
    pub groups: Vec<ExamGroupAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct ExamGroupAnalytics {
    pub name: String,
    pub papers: Vec<ScheduledPaperAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct ScheduledPaperAnalytics {
    pub key: String,
    pub code: String,
    pub name: String,
    pub kind: &'static str,
    pub course_type: String,
    pub slot: String,
    pub date: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub reporting: Option<String>,
    pub session: Option<String>,
    pub venue: Option<String>,
    pub seat: Option<String>,
    pub seat_no: Option<String>,
    pub done: bool,
}

#[derive(Debug, Serialize)]
pub struct NextExamPaperAnalytics {
    pub exam: String,
    pub code: String,
    pub name: String,
    pub kind: &'static str,
    pub date: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub reporting: Option<String>,
    pub session: Option<String>,
    pub venue: Option<String>,
    pub seat: Option<String>,
    pub seat_no: Option<String>,
}

fn paper_analytics(paper: &ScheduledPaper, now_ist: (i32, i32)) -> ScheduledPaperAnalytics {
    ScheduledPaperAnalytics {
        key: paper.key.clone(),
        code: paper.code.clone(),
        name: paper.name.clone(),
        kind: class_kind_str(paper.kind),
        course_type: paper.course_type.clone(),
        slot: paper.slot.clone(),
        date: paper.day.map(|day| iso_date(i64::from(day))),
        start: paper.start.map(format_hhmm),
        end: paper.end.map(format_hhmm),
        reporting: paper.reporting.map(format_hhmm),
        session: paper.session.clone(),
        venue: paper.venue.clone(),
        seat: paper.seat.clone(),
        seat_no: paper.seat_no.clone(),
        done: paper.done(now_ist),
    }
}

pub fn enrich_exam_schedule(
    data: ExamScheduleData,
    now_unix: i64,
) -> Enriched<ExamScheduleData, ExamScheduleAnalytics> {
    let now_ist = ist_at(now_unix * 1000);
    let exams = Exams::new(data.clone(), now_ist);
    let next_group = exams
        .groups
        .get(exams.opens as usize)
        .map(|group| group.name.clone());
    let next_paper = exams
        .groups
        .iter()
        .flat_map(|group| {
            group
                .papers
                .iter()
                .map(move |paper| (group.name.as_str(), paper))
        })
        .find(|(_, paper)| !paper.done(now_ist))
        .map(|(exam, paper)| NextExamPaperAnalytics {
            exam: exam.to_string(),
            code: paper.code.clone(),
            name: paper.name.clone(),
            kind: class_kind_str(paper.kind),
            date: paper.day.map(|day| iso_date(i64::from(day))),
            start: paper.start.map(format_hhmm),
            end: paper.end.map(format_hhmm),
            reporting: paper.reporting.map(format_hhmm),
            session: paper.session.clone(),
            venue: paper.venue.clone(),
            seat: paper.seat.clone(),
            seat_no: paper.seat_no.clone(),
        });
    let groups = exams
        .groups
        .iter()
        .map(|group| ExamGroupAnalytics {
            name: group.name.clone(),
            papers: group
                .papers
                .iter()
                .map(|paper| paper_analytics(paper, now_ist))
                .collect(),
        })
        .collect();
    let analytics = ExamScheduleAnalytics {
        today: iso_date(i64::from(now_ist.0)),
        next_group,
        next_paper,
        groups,
    };
    Enriched {
        raw: data,
        analytics,
    }
}

// ---------------------------------------------------------------------------
// Academic Calendar
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct AcademicCalendarAnalytics {
    pub today: String,
    pub first_class_day: Option<String>,
    pub last_class_day: Option<String>,
    pub class_days_left: i32,
    pub today_status: TodayCalendarStatus,
    pub upcoming_exam: Option<CalendarExamStart>,
    pub next_holiday: Option<CalendarHoliday>,
    pub exam_spans: Vec<CalendarExamSpan>,
    pub events: Vec<CalendarEventAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct TodayCalendarStatus {
    pub holds_theory: bool,
    pub holds_lab: bool,
    pub weekday_order: &'static str,
    pub mark: Option<&'static str>,
    pub title: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CalendarExamStart {
    pub name: String,
    pub date: String,
}

#[derive(Debug, Serialize)]
pub struct CalendarHoliday {
    pub date: String,
    pub title: String,
}

#[derive(Debug, Serialize)]
pub struct CalendarExamSpan {
    pub name: String,
    pub first_date: String,
    pub last_date: String,
}

#[derive(Debug, Serialize)]
pub struct CalendarEventAnalytics {
    pub first_date: String,
    pub last_date: String,
    pub kind: &'static str,
    pub mark: &'static str,
    pub title: String,
    pub follows_weekday: Option<&'static str>,
}

pub fn enrich_academic_calendar(
    data: AcademicCalendarData,
    now_unix: i64,
) -> Enriched<AcademicCalendarData, AcademicCalendarAnalytics> {
    let today = ist_day(now_unix * 1000);
    let calendar = SemesterCalendar::of(&data);
    let view = calendar.view(&data, today);
    let (mark, title) = calendar
        .mark_on(today)
        .map_or((None, None), |(mark, title)| {
            (Some(calendar_mark_str(mark)), Some(title))
        });
    let analytics = AcademicCalendarAnalytics {
        today: iso_date(i64::from(today)),
        first_class_day: calendar
            .first_class_day()
            .map(|day| iso_date(i64::from(day))),
        last_class_day: calendar
            .last_class_day()
            .map(|day| iso_date(i64::from(day))),
        class_days_left: view.days_left,
        today_status: TodayCalendarStatus {
            holds_theory: calendar.holds_classes(today, false),
            holds_lab: calendar.holds_classes(today, true),
            weekday_order: weekday_name_mon0(calendar.weekday_of(today)),
            mark,
            title,
        },
        upcoming_exam: calendar
            .upcoming_exam(today)
            .map(|(day, name)| CalendarExamStart {
                name,
                date: iso_date(i64::from(day)),
            }),
        next_holiday: view.next_holiday.map(|holiday| CalendarHoliday {
            date: holiday.date,
            title: holiday.title,
        }),
        exam_spans: calendar
            .exam_spans()
            .into_iter()
            .map(|(name, first, last)| CalendarExamSpan {
                name,
                first_date: iso_date(i64::from(first)),
                last_date: iso_date(i64::from(last)),
            })
            .collect(),
        events: calendar
            .events()
            .into_iter()
            .map(|event| CalendarEventAnalytics {
                first_date: event.first_date,
                last_date: event.last_date,
                kind: calendar_kind_str(&event.kind),
                mark: calendar_mark_str(event.mark),
                title: event.title,
                follows_weekday: match event.kind {
                    CalendarKind::WorkingDay { follows } => follows.map(weekday_name_mon0),
                    _ => None,
                },
            })
            .collect(),
    };
    Enriched {
        raw: data,
        analytics,
    }
}

// ---------------------------------------------------------------------------
// Biometric
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct BiometricDayAnalytics {
    pub complete: bool,
    pub entries: i32,
    pub exits: i32,
    pub total_punches: usize,
    pub punches: Vec<BiometricPunchAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct BiometricPunchAnalytics {
    pub time: String,
    pub minute: Option<i32>,
    pub kind: &'static str,
    pub place: String,
    pub venue: String,
}

fn parse_dmy_day(raw: &str) -> Option<i32> {
    let mut parts = raw.trim().split('/');
    let day: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let year: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(dates::day_number(day, month, year) as i32)
}

pub fn enrich_biometric(data: BiometricData) -> Enriched<BiometricData, BiometricDayAnalytics> {
    let day = parse_dmy_day(&data.requested_date)
        .or_else(|| {
            data.records
                .first()
                .and_then(|record| parse_dmy_day(&record.punch_date))
        })
        .unwrap_or(0);
    let view = BiometricDay::new(day, &data);
    let analytics = BiometricDayAnalytics {
        complete: view.complete,
        entries: view.entries,
        exits: view.exits,
        total_punches: view.punches.len(),
        punches: view
            .punches
            .into_iter()
            .map(|punch| BiometricPunchAnalytics {
                time: punch.time,
                minute: punch.minute,
                kind: punch_kind_str(punch.kind),
                place: punch.place,
                venue: punch.venue,
            })
            .collect(),
    };
    Enriched {
        raw: data,
        analytics,
    }
}

// ---------------------------------------------------------------------------
// Outings
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct OutingFactAnalytics {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Serialize)]
pub struct OutingWhenAnalytics {
    pub label: Option<String>,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct OutingRequestAnalytics {
    pub place: String,
    pub purpose: String,
    pub status: String,
    pub standing: &'static str,
    pub status_label: String,
    pub highlight: Option<String>,
    pub when: Vec<OutingWhenAnalytics>,
    pub pass_id: Option<String>,
    pub cancel_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OutingMomentAnalytics {
    pub date: String,
    pub weekday: &'static str,
    pub time: String,
}

#[derive(Debug, Serialize)]
pub struct GeneralOutingAnalytics {
    pub open: bool,
    pub notice: String,
    pub hostel: Option<String>,
    pub out_window: Option<String>,
    pub in_window: Option<String>,
    pub first_date: String,
    pub last_date: String,
    pub earliest_leaving: OutingMomentAnalytics,
    pub default_return: OutingMomentAnalytics,
    pub facts: Vec<OutingFactAnalytics>,
    pub pending_count: usize,
    pub approved_count: usize,
    pub requests: Vec<OutingRequestAnalytics>,
}

#[derive(Debug, Serialize)]
pub struct OfferedDateAnalytics {
    pub date: String,
    pub iso_date: String,
    pub weekday: &'static str,
}

#[derive(Debug, Serialize)]
pub struct WeekendOutingAnalytics {
    pub open: bool,
    pub notice: String,
    pub hostel: Option<String>,
    pub parent_contact: Option<String>,
    pub days_label: String,
    pub offered_dates: Vec<OfferedDateAnalytics>,
    pub facts: Vec<OutingFactAnalytics>,
    pub pending_count: usize,
    pub approved_count: usize,
    pub requests: Vec<OutingRequestAnalytics>,
}

fn outing_date_str(day: i32) -> String {
    outing_date(day).map_or_else(|_| iso_date(i64::from(day)), |d| d.as_str().to_string())
}

fn moment_analytics(moment: OutingMoment) -> OutingMomentAnalytics {
    OutingMomentAnalytics {
        date: outing_date_str(moment.day),
        weekday: dates::weekday(i64::from(moment.day)).name(),
        time: format_hhmm(moment.minute),
    }
}

fn request_analytics(request: OutingRequest) -> OutingRequestAnalytics {
    OutingRequestAnalytics {
        place: request.place,
        purpose: request.purpose,
        status: request.status,
        standing: outing_standing_str(request.standing),
        status_label: request.status_label,
        highlight: request.highlight,
        when: request
            .when
            .into_iter()
            .map(|when| OutingWhenAnalytics {
                label: when.label,
                text: when.text,
            })
            .collect(),
        pass_id: request.pass_id,
        cancel_id: request.cancel_id,
    }
}

pub fn enrich_general_outing(
    data: GeneralOutingData,
    now_unix: i64,
) -> Enriched<GeneralOutingData, GeneralOutingAnalytics> {
    let now_ms = now_unix * 1000;
    let now_ist = ist_at(now_ms);
    let view = GeneralOuting::new(data.clone(), now_ist);
    let defaults = general_outing_times(view.rules.clone(), now_ms);
    let pending_count = view
        .requests
        .iter()
        .filter(|req| req.standing == OutingStanding::Pending)
        .count();
    let approved_count = view
        .requests
        .iter()
        .filter(|req| req.standing == OutingStanding::Approved)
        .count();
    let analytics = GeneralOutingAnalytics {
        open: view.open,
        notice: view.notice,
        hostel: view.hostel,
        out_window: view.out_window,
        in_window: view.in_window,
        first_date: outing_date_str(view.first_day),
        last_date: outing_date_str(view.last_day),
        earliest_leaving: moment_analytics(defaults.leaving),
        default_return: moment_analytics(defaults.returning),
        facts: view
            .facts
            .into_iter()
            .map(|fact| OutingFactAnalytics {
                label: fact.label,
                value: fact.value,
            })
            .collect(),
        pending_count,
        approved_count,
        requests: view.requests.into_iter().map(request_analytics).collect(),
    };
    Enriched {
        raw: data,
        analytics,
    }
}

pub fn enrich_weekend_outing(
    data: WeekendOutingData,
    now_unix: i64,
) -> Enriched<WeekendOutingData, WeekendOutingAnalytics> {
    let now_ist = ist_at(now_unix * 1000);
    let view = WeekendOuting::new(data.clone(), now_ist);
    let pending_count = view
        .requests
        .iter()
        .filter(|req| req.standing == OutingStanding::Pending)
        .count();
    let approved_count = view
        .requests
        .iter()
        .filter(|req| req.standing == OutingStanding::Approved)
        .count();
    let analytics = WeekendOutingAnalytics {
        open: view.open,
        notice: view.notice,
        hostel: view.hostel,
        parent_contact: view.parent_contact,
        days_label: view.days_label,
        offered_dates: view
            .dates
            .into_iter()
            .map(|day| OfferedDateAnalytics {
                date: outing_date_str(day),
                iso_date: iso_date(i64::from(day)),
                weekday: dates::weekday(i64::from(day)).name(),
            })
            .collect(),
        facts: view
            .facts
            .into_iter()
            .map(|fact| OutingFactAnalytics {
                label: fact.label,
                value: fact.value,
            })
            .collect(),
        pending_count,
        approved_count,
        requests: view.requests.into_iter().map(request_analytics).collect(),
    };
    Enriched {
        raw: data,
        analytics,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use vtop_client::dates::ist_unix_ms;
    use vtop_client::types::{
        AttendanceRecord, BiometricRecord, CalendarEntry, ClassKind as RawClassKind,
        ExamScheduleRecord, FullAttendanceRecord, GeneralOutingRecord, GradeCourseRecord,
        GradeDetailMark, GradeHistoryCgpa, GradeHistoryRecord, GradeHistoryStudentInfo, GradeRange,
        MarksRecord, MarksRecordEach, OutingOption, OutingStudent, PerExamScheduleRecord,
        TimetableCourse, TimetableSlot, WeekendOutingRecord,
    };

    use super::*;

    fn to_json<T: Serialize>(value: &T) -> Value {
        serde_json::to_value(value).unwrap()
    }

    /// Unix seconds at `hour:minute` IST on `YYYY-MM-DD`.
    fn ist_unix(iso: &str, hour: i32, minute: i32) -> i64 {
        let day = dates::parse_iso_date(iso).unwrap();
        ist_unix_ms(day, hour * 60 + minute) / 1_000
    }

    #[test]
    fn attendance_enrichment_preserves_raw_and_computes_buffers_and_projections() {
        let data = AttendanceData {
            semester_id: "AP2026271".into(),
            update_time: 1_700_000_000,
            records: vec![
                // Safe theory course: 18/20 = 90%, can skip 4.
                AttendanceRecord {
                    serial: "1".into(),
                    category: "PC".into(),
                    course_name: "CSE2001 - Data Structures - Embedded Theory".into(),
                    course_code: "CSE2001".into(),
                    course_type: "ETH".into(),
                    faculty_detail: "SHAIK WASIM AKRAM - SCOPE".into(),
                    classes_attended: "18".into(),
                    total_classes: "20".into(),
                    attendance_percentage: "90".into(),
                    attendence_fat_cat: String::new(),
                    debar_status: "-".into(),
                    course_id: "C1".into(),
                },
                // Lab below 75%: 14/20 periods = 7/10 sessions -> must attend 2 labs; debarred & permitted.
                AttendanceRecord {
                    serial: "2".into(),
                    category: "PC".into(),
                    course_name: "CSE2001 - Data Structures Lab - Embedded Lab".into(),
                    course_code: "CSE2001".into(),
                    course_type: "ELA".into(),
                    faculty_detail: "ANITA RAO - SCOPE".into(),
                    classes_attended: "14".into(),
                    total_classes: "20".into(),
                    attendance_percentage: "70".into(),
                    attendence_fat_cat: String::new(),
                    debar_status: "CAT - II : Debarred & Permitted".into(),
                    course_id: "C2".into(),
                },
                // Boundary case: 29/39 = 74.36% exact, VTOP rounds up to 75% (safe by VTOP, don't skip).
                AttendanceRecord {
                    serial: "3".into(),
                    category: "UC".into(),
                    course_name: "MAT1001 - Calculus - Theory Only".into(),
                    course_code: "MAT1001".into(),
                    course_type: "TH".into(),
                    faculty_detail: "RAVI KUMAR - SAS".into(),
                    classes_attended: "29".into(),
                    total_classes: "39".into(),
                    attendance_percentage: "75".into(),
                    attendence_fat_cat: String::new(),
                    debar_status: "".into(),
                    course_id: "C3".into(),
                },
            ],
        };

        let json = to_json(&enrich_attendance(data));
        // Raw fields preserved at top level.
        assert_eq!(json["semester_id"], "AP2026271");
        assert_eq!(json["records"].as_array().unwrap().len(), 3);
        assert_eq!(json["records"][0]["course_code"], "CSE2001");

        let analytics = &json["analytics"];
        assert_eq!(analytics["threshold"], 75);
        assert_eq!(analytics["total_courses"], 3);
        assert_eq!(analytics["safe_courses"], 2);
        assert_eq!(analytics["below_threshold_courses"], 1);
        assert_eq!(analytics["debarred_courses"], 1);

        let theory = &analytics["courses"][0];
        assert_eq!(theory["key"], "CSE2001.theory");
        assert_eq!(theory["safe"], true);
        assert_eq!(theory["can_skip"], 4);
        assert_eq!(theory["must_attend"], 0);
        assert_eq!(theory["advice"], "Can skip 4");
        assert_eq!(theory["if_skip_next"]["safe"], true);
        assert_eq!(theory["if_skip_next"]["attended"], 18);
        assert_eq!(theory["if_skip_next"]["total"], 21);

        let lab = &analytics["courses"][1];
        assert_eq!(lab["kind"], "lab");
        assert_eq!(lab["sessions_attended"], 7);
        assert_eq!(lab["sessions_held"], 10);
        assert_eq!(lab["safe"], false);
        assert_eq!(lab["must_attend"], 2);
        assert_eq!(lab["advice"], "Attend 2 labs");
        assert_eq!(lab["debarred"], true);
        assert_eq!(lab["debar"]["exam"], "CAT-II");
        assert_eq!(lab["debar"]["permitted"], true);
        assert_eq!(lab["debar"]["next_exam"], "FAT");
        assert_eq!(
            lab["debar_line"],
            "Debarred for CAT-II · Permitted · Clear for FAT after 2 labs more"
        );
        assert_eq!(lab["if_attend_next"]["attended"], 8);
        assert_eq!(lab["if_attend_next"]["total"], 11);

        let boundary = &analytics["courses"][2];
        assert_eq!(boundary["vtop_percent"], 75.0);
        assert_eq!(boundary["exact_percent"], 74.36);
        assert_eq!(boundary["exact_label"], "74.3");
        assert_eq!(boundary["safe"], true);
        assert_eq!(boundary["can_skip"], 0);
        assert_eq!(boundary["advice"], "Don't skip");
        assert_eq!(boundary["if_skip_next"]["safe"], false);
    }

    #[test]
    fn full_attendance_enrichment_computes_counts_and_streaks() {
        let data = FullAttendanceData {
            semester_id: "AP2026271".into(),
            course_id: "C1".into(),
            course_type: "ETH".into(),
            update_time: 100,
            records: vec![
                FullAttendanceRecord {
                    serial: "1".into(),
                    date: "01-Jul-2026".into(),
                    slot: "A1".into(),
                    day_time: "WED / 09:00-09:50".into(),
                    status: "Present".into(),
                    remark: String::new(),
                },
                FullAttendanceRecord {
                    serial: "2".into(),
                    date: "02-Jul-2026".into(),
                    slot: "A1".into(),
                    day_time: "THU / 09:00-09:50".into(),
                    status: "On Duty".into(),
                    remark: "Club".into(),
                },
                FullAttendanceRecord {
                    serial: "3".into(),
                    date: "03-Jul-2026".into(),
                    slot: "A1".into(),
                    day_time: "FRI / 09:00-09:50".into(),
                    status: "Absent".into(),
                    remark: String::new(),
                },
                FullAttendanceRecord {
                    serial: "4".into(),
                    date: "04-Jul-2026".into(),
                    slot: "A1".into(),
                    day_time: "SAT / 09:00-09:50".into(),
                    status: "Present".into(),
                    remark: String::new(),
                },
                FullAttendanceRecord {
                    serial: "5".into(),
                    date: "06-Jul-2026".into(),
                    slot: "A1".into(),
                    day_time: "MON / 09:00-09:50".into(),
                    status: "".into(),
                    remark: String::new(),
                },
            ],
        };

        let json = to_json(&enrich_full_attendance(data));
        assert_eq!(json["records"].as_array().unwrap().len(), 5);
        let analytics = &json["analytics"];
        assert_eq!(analytics["total_sessions"], 5);
        assert_eq!(analytics["present"], 2);
        assert_eq!(analytics["on_duty"], 1);
        assert_eq!(analytics["absent"], 1);
        assert_eq!(analytics["unposted"], 1);
        assert_eq!(analytics["streak"], 1);
        assert_eq!(analytics["last_missed_date"], "2026-07-03");
        assert_eq!(analytics["longest_streak"]["length"], 2);
        assert_eq!(analytics["longest_streak"]["first_date"], "2026-07-01");
        assert_eq!(analytics["longest_streak"]["last_date"], "2026-07-02");
    }

    fn sample_history() -> GradeHistoryData {
        GradeHistoryData {
            student: GradeHistoryStudentInfo {
                reg_no: "22BCE0001".into(),
                name: "Test Student".into(),
                programme_branch: "B.Tech CSE".into(),
                programme_mode: "Regular".into(),
                study_system: "FFCS".into(),
                gender: "M".into(),
                year_joined: "2022".into(),
                edu_status: "Active".into(),
                school: "SCOPE".into(),
                campus: "AP".into(),
            },
            records: vec![
                GradeHistoryRecord {
                    serial: "1".into(),
                    course_code: "CSE2001".into(),
                    course_title: "Data Structures".into(),
                    course_type: "ETL".into(),
                    credits: "4.0".into(),
                    grade: "S".into(),
                    exam_month: "Nov-2025".into(),
                    result_declared: "Dec-2025".into(),
                    course_distribution: "PC".into(),
                    attempts: vec![],
                },
                GradeHistoryRecord {
                    serial: "2".into(),
                    course_code: "MAT1001".into(),
                    course_title: "Calculus".into(),
                    course_type: "TH".into(),
                    credits: "3.0".into(),
                    grade: "A".into(),
                    exam_month: "Nov-2025".into(),
                    result_declared: "Dec-2025".into(),
                    course_distribution: "UC".into(),
                    attempts: vec![],
                },
                GradeHistoryRecord {
                    serial: "3".into(),
                    course_code: "PHY1001".into(),
                    course_title: "Physics".into(),
                    course_type: "TH".into(),
                    credits: "2.0".into(),
                    grade: "F".into(),
                    exam_month: "Nov-2025".into(),
                    result_declared: "Dec-2025".into(),
                    course_distribution: "UC".into(),
                    attempts: vec![],
                },
                GradeHistoryRecord {
                    serial: "4".into(),
                    course_code: "EXC1001".into(),
                    course_title: "Club".into(),
                    course_type: "PJT".into(),
                    credits: "1.0".into(),
                    grade: "P".into(),
                    exam_month: "Nov-2025".into(),
                    result_declared: "Dec-2025".into(),
                    course_distribution: "NC".into(),
                    attempts: vec![],
                },
            ],
            cgpa: GradeHistoryCgpa {
                credits_registered: "10.0".into(),
                credits_earned: "8.0".into(),
                cgpa: "7.44".into(),
                s_grades: "1".into(),
                a_grades: "1".into(),
                b_grades: "0".into(),
                c_grades: "0".into(),
                d_grades: "0".into(),
                e_grades: "0".into(),
                f_grades: "1".into(),
                n_grades: "0".into(),
            },
            update_time: 100,
        }
    }

    #[test]
    fn grades_enrichment_computes_exact_semester_gpa_credits_and_pass_fail() {
        let grades = GradeViewData {
            semester_id: "AP2025261".into(),
            semesters: vec![],
            update_time: 100,
            courses: vec![
                GradeCourseRecord {
                    serial: "1".into(),
                    course_code: "CSE2001".into(),
                    course_title: "Data Structures".into(),
                    course_type: "ETL".into(),
                    grading_type: "RG".into(),
                    grand_total: "92".into(),
                    grade: "S".into(),
                    course_id: "C1".into(),
                },
                GradeCourseRecord {
                    serial: "2".into(),
                    course_code: "MAT1001".into(),
                    course_title: "Calculus".into(),
                    course_type: "TH".into(),
                    grading_type: "RG".into(),
                    grand_total: "84".into(),
                    grade: "A".into(),
                    course_id: "C2".into(),
                },
                GradeCourseRecord {
                    serial: "3".into(),
                    course_code: "PHY1001".into(),
                    course_title: "Physics".into(),
                    course_type: "TH".into(),
                    grading_type: "AG".into(),
                    grand_total: "35".into(),
                    grade: "F".into(),
                    course_id: "C3".into(),
                },
                GradeCourseRecord {
                    serial: "4".into(),
                    course_code: "EXC1001".into(),
                    course_title: "Club".into(),
                    course_type: "PJT".into(),
                    grading_type: "".into(),
                    grand_total: "-".into(),
                    grade: "P".into(),
                    course_id: "C4".into(),
                },
            ],
        };

        let with_history = to_json(&enrich_grades(grades.clone(), Some(sample_history())));
        // Raw fields preserved.
        assert_eq!(with_history["courses"].as_array().unwrap().len(), 4);
        assert_eq!(with_history["semester_id"], "AP2025261");

        // (4*10 + 3*9 + 2*0) / (4 + 3 + 2) = 67 / 9 = 7.444... -> 7.44; P is excluded from GPA.
        let analytics = &with_history["analytics"];
        assert_eq!(analytics["gpa"], 7.44);
        assert_eq!(analytics["letter"], "C");
        assert_eq!(analytics["credits"], 9.0);
        assert_eq!(analytics["passed_courses"], 3);
        assert_eq!(analytics["failed_courses"], 1);
        assert_eq!(analytics["courses"][0]["credits"], 4.0);
        assert_eq!(analytics["courses"][0]["grade_points"], 10.0);
        assert_eq!(analytics["courses"][3]["grade_points"], Value::Null);

        // Without history, GPA is null but grade counts & pass/fail remain exact.
        let without_history = to_json(&enrich_grades(grades, None));
        assert_eq!(without_history["analytics"]["gpa"], Value::Null);
        assert_eq!(without_history["analytics"]["credits"], 0.0);
        assert_eq!(without_history["analytics"]["passed_courses"], 3);
        assert_eq!(without_history["analytics"]["failed_courses"], 1);

        // Grade history computes per-session GPA and pass/fail breakdown too.
        let history_json = to_json(&enrich_grade_history(sample_history()));
        assert_eq!(history_json["analytics"]["passed_courses"], 3);
        assert_eq!(history_json["analytics"]["failed_courses"], 1);
        assert_eq!(history_json["analytics"]["sessions"][0]["gpa"], 7.44);
        assert_eq!(history_json["analytics"]["sessions"][0]["credits"], 9.0);
    }

    #[test]
    fn grade_details_enrichment_normalizes_cutoffs_and_deduplicates_reeval() {
        let data = GradeDetailsData {
            semester_id: "AP2025261".into(),
            course_id: "C1".into(),
            class_number: "CL1".into(),
            class_course_type: "ETH".into(),
            grand_total: "86".into(),
            marks: vec![
                GradeDetailMark {
                    serial: "1".into(),
                    mark_title: "ETH • CAT-1".into(),
                    max_mark: "50".into(),
                    weightage: "15".into(),
                    status: "Present".into(),
                    scored_mark: "30".into(),
                    weightage_mark: "9".into(),
                },
                GradeDetailMark {
                    serial: "2".into(),
                    mark_title: "ETH • CAT-1 Re-Evaluation".into(),
                    max_mark: "50".into(),
                    weightage: "15".into(),
                    status: "Present".into(),
                    scored_mark: "40".into(),
                    weightage_mark: "12".into(),
                },
            ],
            grade_ranges: vec![
                GradeRange {
                    grade: "S".into(),
                    range: ">=90".into(),
                },
                GradeRange {
                    grade: "A".into(),
                    range: ">=80 and <90".into(),
                },
            ],
            update_time: 100,
        };
        let json = to_json(&enrich_grade_details(data));
        assert_eq!(json["grand_total"], "86");
        assert_eq!(json["analytics"]["cutoffs"][0]["range"], "≥90");
        assert_eq!(json["analytics"]["cutoffs"][1]["range"], "80–90");
        assert_eq!(json["analytics"]["sections"][0]["title"], "ETH");
        assert_eq!(json["analytics"]["sections"][0]["total"], "12 / 15");
    }

    #[test]
    fn timetable_enrichment_merges_lab_slots_and_computes_today_and_next() {
        let data = TimetableData {
            semester_id: "AP2026271".into(),
            update_time: 100,
            slots: vec![
                TimetableSlot {
                    serial: "1".into(),
                    day: "MON".into(),
                    slot: "L1".into(),
                    course_code: "CSE2001".into(),
                    course_type: "ELA".into(),
                    room_no: "LAB-1".into(),
                    block: "AB1".into(),
                    start_time: "14:00".into(),
                    end_time: "14:50".into(),
                    name: "Data Structures Lab".into(),
                    kind: RawClassKind::Lab,
                    faculty: "ANITA RAO - SCOPE".into(),
                    credits: "1".into(),
                },
                TimetableSlot {
                    serial: "2".into(),
                    day: "MON".into(),
                    slot: "L2".into(),
                    course_code: "CSE2001".into(),
                    course_type: "ELA".into(),
                    room_no: "LAB-1".into(),
                    block: "AB1".into(),
                    start_time: "14:50".into(),
                    end_time: "15:40".into(),
                    name: "Data Structures Lab".into(),
                    kind: RawClassKind::Lab,
                    faculty: "ANITA RAO - SCOPE".into(),
                    credits: "1".into(),
                },
                TimetableSlot {
                    serial: "3".into(),
                    day: "MON".into(),
                    slot: "A1".into(),
                    course_code: "CSE2001".into(),
                    course_type: "ETH".into(),
                    room_no: "101".into(),
                    block: "AB1".into(),
                    start_time: "09:00".into(),
                    end_time: "09:50".into(),
                    name: "Data Structures".into(),
                    kind: RawClassKind::Theory,
                    faculty: "SHAIK WASIM AKRAM - SCOPE".into(),
                    credits: "3".into(),
                },
            ],
            courses: vec![
                TimetableCourse {
                    course_code: "CSE2001".into(),
                    name: "Data Structures".into(),
                    course_type: "ETH".into(),
                    credits: "3".into(),
                },
                TimetableCourse {
                    course_code: "CSE2001".into(),
                    name: "Data Structures".into(),
                    course_type: "ELA".into(),
                    credits: "1".into(),
                },
            ],
        };

        // Monday 2026-11-02 at 10:00 IST (theory at 09:00 already started; lab at 14:00 is next).
        let now = ist_unix("2026-11-02", 10, 0);
        let json = to_json(&enrich_timetable(data, now));
        assert_eq!(json["slots"].as_array().unwrap().len(), 3);

        let analytics = &json["analytics"];
        assert_eq!(analytics["total_credits"], 4.0);
        assert_eq!(analytics["courses"][0]["credits"], 4.0);

        let monday = &analytics["days"][0];
        assert_eq!(monday["weekday"], "Monday");
        // Ordered by start time, and L1+L2 merged into one 100-min session.
        assert_eq!(monday["slots"].as_array().unwrap().len(), 2);
        assert_eq!(monday["slots"][0]["slot"], "A1");
        assert_eq!(monday["slots"][0]["start"], "09:00");
        assert_eq!(monday["slots"][1]["slot"], "L1+L2");
        assert_eq!(monday["slots"][1]["start"], "14:00");
        assert_eq!(monday["slots"][1]["end"], "15:40");

        assert_eq!(analytics["today"]["date"], "2026-11-02");
        assert_eq!(analytics["today"]["slots"].as_array().unwrap().len(), 2);
        // Soonest next class is today's lab at 14:00 (0 days ahead), then next Monday's theory (7 days ahead).
        assert_eq!(analytics["next_classes"][0]["kind"], "lab");
        assert_eq!(analytics["next_classes"][0]["days_ahead"], 0);
        assert_eq!(analytics["next_classes"][0]["start"], "14:00");
        assert_eq!(analytics["next_classes"][1]["kind"], "theory");
        assert_eq!(analytics["next_classes"][1]["days_ahead"], 7);
    }

    #[test]
    fn marks_exam_calendar_biometric_and_outing_enrichments_work() {
        // Marks: deduplicates re-evaluation keeping the better score.
        let marks = MarksData {
            semester_id: "AP2026271".into(),
            update_time: 100,
            records: vec![MarksRecord {
                serial: "1".into(),
                coursecode: "CSE2001".into(),
                coursetitle: "Data Structures".into(),
                coursetype: "Embedded Theory".into(),
                faculity: "SHAIK WASIM AKRAM".into(),
                slot: "A1".into(),
                marks: vec![
                    MarksRecordEach {
                        serial: "1".into(),
                        markstitle: "CAT-1".into(),
                        maxmarks: "50".into(),
                        weightage: "15".into(),
                        status: "Present".into(),
                        scoredmark: "35".into(),
                        weightagemark: "10.5".into(),
                        remark: String::new(),
                    },
                    MarksRecordEach {
                        serial: "2".into(),
                        markstitle: "CAT-1 Re-Evaluation".into(),
                        maxmarks: "50".into(),
                        weightage: "15".into(),
                        status: "Present".into(),
                        scoredmark: "45".into(),
                        weightagemark: "13.5".into(),
                        remark: String::new(),
                    },
                ],
            }],
        };
        let marks_json = to_json(&enrich_marks(marks));
        assert_eq!(marks_json["analytics"]["courses"][0]["weighted"], 13.5);
        assert_eq!(marks_json["analytics"]["courses"][0]["max_weighted"], 15.0);
        assert_eq!(
            marks_json["analytics"]["courses"][0]["remaining_weightage"],
            85.0
        );
        assert_eq!(marks_json["analytics"]["courses"][0]["band"], "strong");

        // Exam schedule: sorts CAT before FAT and identifies next paper.
        let exams = ExamScheduleData {
            semester_id: "AP2026271".into(),
            update_time: 100,
            exams: vec![
                PerExamScheduleRecord {
                    exam_type: "FAT".into(),
                    records: vec![ExamScheduleRecord {
                        serial: "1".into(),
                        slot: "A1".into(),
                        course_name: "Data Structures".into(),
                        course_code: "CSE2001".into(),
                        course_type: "ETH".into(),
                        course_id: "C1".into(),
                        exam_date: "15-Dec-2026".into(),
                        exam_session: "FN".into(),
                        reporting_time: "09:15 AM".into(),
                        exam_time: "09:30 AM - 12:30 PM".into(),
                        venue: "AB1-101".into(),
                        seat_location: "R6C6".into(),
                        seat_no: "12".into(),
                    }],
                },
                PerExamScheduleRecord {
                    exam_type: "CAT1".into(),
                    records: vec![ExamScheduleRecord {
                        serial: "1".into(),
                        slot: "A1".into(),
                        course_name: "Data Structures".into(),
                        course_code: "CSE2001".into(),
                        course_type: "ETH".into(),
                        course_id: "C1".into(),
                        exam_date: "10-Oct-2026".into(),
                        exam_session: "FN".into(),
                        reporting_time: "09:15 AM".into(),
                        exam_time: "09:30 AM - 11:00 AM".into(),
                        venue: "AB1-101".into(),
                        seat_location: "R2C4".into(),
                        seat_no: "5".into(),
                    }],
                },
            ],
        };
        let exams_json = to_json(&enrich_exam_schedule(exams, ist_unix("2026-10-12", 12, 0)));
        assert_eq!(exams_json["analytics"]["groups"][0]["name"], "CAT-I");
        assert_eq!(
            exams_json["analytics"]["groups"][0]["papers"][0]["done"],
            true
        );
        assert_eq!(exams_json["analytics"]["next_group"], "FAT");
        assert_eq!(exams_json["analytics"]["next_paper"]["exam"], "FAT");
        assert_eq!(exams_json["analytics"]["next_paper"]["seat"], "R6 · C6");

        // Academic calendar: detects day-order override, remaining class days, holiday and exam.
        let cal = AcademicCalendarData {
            semester_id: "AP2026271".into(),
            update_time: 100,
            entries: vec![
                CalendarEntry {
                    date: "2026-11-07".into(),
                    kind: "Instructional Day".into(),
                    group: "General (Semester)".into(),
                    note: "Monday Day Order".into(),
                },
                CalendarEntry {
                    date: "2026-11-09".into(),
                    kind: "Holiday".into(),
                    group: "General (Semester)".into(),
                    note: "Festival".into(),
                },
                CalendarEntry {
                    date: "2026-11-10".into(),
                    kind: "Instructional Day".into(),
                    group: "General (Semester)".into(),
                    note: "WorkingDay".into(),
                },
                CalendarEntry {
                    date: "2026-11-12".into(),
                    kind: "CAT - II".into(),
                    group: "General (Semester)".into(),
                    note: String::new(),
                },
            ],
        };
        let cal_json = to_json(&enrich_academic_calendar(cal, ist_unix("2026-11-07", 8, 0)));
        assert_eq!(cal_json["analytics"]["today_status"]["holds_theory"], true);
        assert_eq!(
            cal_json["analytics"]["today_status"]["weekday_order"],
            "Monday"
        );
        assert_eq!(cal_json["analytics"]["class_days_left"], 1);
        assert_eq!(cal_json["analytics"]["next_holiday"]["title"], "Festival");
        assert_eq!(cal_json["analytics"]["upcoming_exam"]["name"], "CAT-II");

        // Biometric: sorts newest-first and classifies entries/exits.
        let bio = BiometricData {
            requested_date: "18/07/2026".into(),
            update_time: ist_unix("2026-07-19", 1, 0) as u64,
            records: vec![
                BiometricRecord {
                    serial: "1".into(),
                    punch_date: "18/07/2026".into(),
                    punch_time: "08:05:00".into(),
                    venue: "AB1-FACE-IN-2".into(),
                },
                BiometricRecord {
                    serial: "2".into(),
                    punch_date: "18/07/2026".into(),
                    punch_time: "19:30:00".into(),
                    venue: "MH2-FACE-OUT-5".into(),
                },
            ],
        };
        let bio_json = to_json(&enrich_biometric(bio));
        assert_eq!(bio_json["analytics"]["complete"], true);
        assert_eq!(bio_json["analytics"]["entries"], 1);
        assert_eq!(bio_json["analytics"]["exits"], 1);
        assert_eq!(bio_json["analytics"]["punches"][0]["place"], "MH2");
        assert_eq!(bio_json["analytics"]["punches"][0]["kind"], "exit");

        // Outings: general & weekend analytics.
        let student = OutingStudent {
            registration_number: "22BCE0001".into(),
            name: "Student".into(),
            application_no: "1".into(),
            gender: "M".into(),
            hostel_block: "MH-2".into(),
            room_number: "911".into(),
            parent_contact_number: "9876543210".into(),
        };
        let general = GeneralOutingData {
            student: Some(student.clone()),
            notice: String::new(),
            records: vec![GeneralOutingRecord {
                serial: "1".into(),
                place: "Guntur".into(),
                purpose: "Home".into(),
                from_date: "2026-11-08".into(),
                from_time: "09:00 AM".into(),
                to_date: "2026-11-08".into(),
                to_time: "06:00 PM".into(),
                status: "Waiting for Mentor's Approval".into(),
                pass_id: String::new(),
                cancel_id: "L1".into(),
            }],
            out_hours: (6..=22).collect(),
            in_hours: (6..=20).collect(),
            place_max_length: 50,
            purpose_max_length: 50,
            max_days_ahead: 30,
            max_days_away: 0,
            update_time: 100,
        };
        // Saturday 2026-11-07 10:00 IST -> general outing on 2026-11-08 is TOMORROW.
        let now_sat = ist_unix("2026-11-07", 10, 0);
        let gen_json = to_json(&enrich_general_outing(general, now_sat));
        assert_eq!(gen_json["analytics"]["open"], true);
        assert_eq!(gen_json["analytics"]["hostel"], "MH-2 · Room 911");
        assert_eq!(gen_json["analytics"]["pending_count"], 1);
        assert_eq!(gen_json["analytics"]["requests"][0]["standing"], "pending");
        assert_eq!(
            gen_json["analytics"]["requests"][0]["highlight"],
            "TOMORROW"
        );
        assert_eq!(
            gen_json["analytics"]["earliest_leaving"]["date"],
            "08-Nov-2026"
        );

        let weekend = WeekendOutingData {
            student: Some(student),
            notice: String::new(),
            records: vec![WeekendOutingRecord {
                serial: "1".into(),
                hostel_block: "MH-2".into(),
                room_number: "911".into(),
                place: "Vijayawada".into(),
                purpose: "Movie".into(),
                time_slot: "9:30 AM- 3:30PM".into(),
                date: "2026-11-08".into(),
                status: "Accepted".into(),
                pass_id: "P1".into(),
                cancel_id: String::new(),
            }],
            places: vec![OutingOption {
                value: "Vijayawada".into(),
                label: "Vijayawada".into(),
            }],
            time_slots: vec![OutingOption {
                value: "9:30 AM- 3:30PM".into(),
                label: "9:30 AM- 3:30PM".into(),
            }],
            purpose_max_length: 50,
            max_days_ahead: 6,
            // VTOP lists Monday (1), and on Saturday the app adds Sunday (0) tomorrow.
            weekdays: vec![1],
            update_time: 100,
        };
        let wk_json = to_json(&enrich_weekend_outing(weekend, now_sat));
        assert_eq!(wk_json["analytics"]["open"], true);
        assert_eq!(wk_json["analytics"]["approved_count"], 1);
        assert_eq!(wk_json["analytics"]["requests"][0]["standing"], "approved");
        assert_eq!(wk_json["analytics"]["requests"][0]["highlight"], "TOMORROW");
        assert_eq!(
            wk_json["analytics"]["offered_dates"][0]["date"],
            "08-Nov-2026"
        );
        assert_eq!(
            wk_json["analytics"]["offered_dates"][0]["weekday"],
            "Sunday"
        );
    }
}
