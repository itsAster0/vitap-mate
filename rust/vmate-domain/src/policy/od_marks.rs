//! OD-pending marks: classes the student was on duty for but VTOP still shows
//! absent, marked locally until the OD posts. Pure logic over the saved marks
//! ([`crate::policy::settings_rows::Settings::od_marks`]) and a course's class
//! history; nothing here leaves the phone.

use serde::{Deserialize, Serialize};
use vtop_analytics::records::{AttendanceCourse, AttendedClass, ClassKind, ClassStatus};

/// One class marked "OD pending": the course's key
/// ([`vtop_analytics::records::AttendanceCourse::key`]), the epoch day, and the
/// class's slot and start as VTOP's history lists them. The epoch day keeps a
/// mark from ever matching another semester's classes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OdMark {
    pub course_key: String,
    /// Days since 1970-01-01.
    pub day: i32,
    /// "A1", or "L10+L11" for a lab.
    pub slot: String,
    /// Minutes since midnight, when VTOP gives the time.
    pub start: Option<i32>,
}

impl OdMark {
    fn matches(&self, course_key: &str, class: &AttendedClass) -> bool {
        self.course_key == course_key
            && self.day == class.day
            && self.slot == class.slot
            && self.start == class.start
    }
}

/// `marks` cleaned: blank course keys dropped, trimmed, deduped, sorted, so
/// the stored list is stable and never grows duplicates.
pub fn normalize_od_marks(marks: Vec<OdMark>) -> Vec<OdMark> {
    let mut out: Vec<OdMark> = marks
        .into_iter()
        .map(|mark| OdMark {
            course_key: mark.course_key.trim().to_owned(),
            slot: mark.slot.trim().to_owned(),
            ..mark
        })
        .filter(|mark| !mark.course_key.is_empty())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `marks` after a tap on the `tapped` classes (a calendar day's absent ones, or
/// one history row): marks them all, or unmarks them all when any is marked, as
/// the day already shows "OD" then.
pub fn tap_od_marks(marks: Vec<OdMark>, tapped: Vec<OdMark>) -> Vec<OdMark> {
    let tapped = normalize_od_marks(tapped);
    let mut out = normalize_od_marks(marks);
    if tapped.iter().any(|mark| out.contains(mark)) {
        out.retain(|mark| !tapped.contains(mark));
    } else {
        out.extend(tapped);
    }
    normalize_od_marks(out)
}

/// The marks of `course_key` whose class `classes` now shows present or on
/// duty: the OD applied, or VTOP corrected the row, so they can go. Marks
/// still absent, not posted, marked other, or missing from the history are not
/// listed: a partial fetch must never silently delete the student's mark.
pub fn od_posted_marks(
    marks: &[OdMark],
    course_key: &str,
    classes: &[AttendedClass],
) -> Vec<OdMark> {
    with_status(marks, course_key, classes, |status| {
        matches!(status, ClassStatus::Present | ClassStatus::OnDuty)
    })
}

/// The marks of `course_key` to show: those whose class `classes` still shows
/// absent. A mark from another semester matches no class, so it never shows.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn od_pending_marks(
    marks: Vec<OdMark>,
    course_key: String,
    classes: Vec<AttendedClass>,
) -> Vec<OdMark> {
    with_status(&marks, &course_key, &classes, |status| {
        status == ClassStatus::Absent
    })
}

fn with_status(
    marks: &[OdMark],
    course_key: &str,
    classes: &[AttendedClass],
    wanted: impl Fn(ClassStatus) -> bool,
) -> Vec<OdMark> {
    marks
        .iter()
        .filter(|mark| {
            classes
                .iter()
                .any(|class| mark.matches(course_key, class) && class.status.is_some_and(&wanted))
        })
        .cloned()
        .collect()
}

/// How many of `course`'s marks still count as pending OD: the marked classes
/// VTOP still shows absent. This seeds the calculator's "OD pending" stepper
/// and the "with OD" projection, so it must never double-count: when the
/// summary and the history disagree (the OD has posted in one but not yet the
/// other), it counts nothing until they agree again. They are compared in
/// sessions, as the projection counts, so a lab VTOP posted half of (an odd
/// period count) still agrees. A mark whose class has posted also stops
/// counting even before it is cleared ([`od_posted_marks`]).
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn od_pending_count(
    marks: Vec<OdMark>,
    course: AttendanceCourse,
    classes: Vec<AttendedClass>,
) -> i32 {
    let posted = |class: &&AttendedClass| {
        matches!(
            class.status,
            Some(ClassStatus::Present | ClassStatus::OnDuty)
        )
    };
    let listed = if course.kind == ClassKind::Lab {
        (course.total + 1) / 2
    } else {
        course.total
    };
    if classes.iter().filter(posted).count() as i32 != course.sessions_attended
        || classes.len() as i32 != listed
    {
        return 0;
    }
    od_pending_marks(marks, course.key, classes).len() as i32
}

/// One course's [`od_pending_count`] for the list, by [`AttendanceCourse::key`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct CourseOdPending {
    pub key: String,
    pub count: i32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(day: i32, slot: &str, start: Option<i32>) -> OdMark {
        OdMark {
            course_key: "CSE2007.theory".to_owned(),
            day,
            slot: slot.to_owned(),
            start,
        }
    }

    /// `marks` without the ones `course_key`'s history says posted.
    fn reconciled(
        marks: Vec<OdMark>,
        course_key: String,
        classes: Vec<AttendedClass>,
    ) -> Vec<OdMark> {
        let posted = od_posted_marks(&marks, &course_key, &classes);
        marks.into_iter().filter(|m| !posted.contains(m)).collect()
    }

    fn class(
        day: i32,
        slot: &str,
        start: Option<i32>,
        status: Option<ClassStatus>,
    ) -> AttendedClass {
        AttendedClass {
            day,
            weekday: 0,
            slot: slot.to_owned(),
            start,
            end: None,
            status,
            remark: String::new(),
        }
    }

    #[test]
    fn normalize_trims_dedupes_and_drops_blanks() {
        let messy = vec![
            mark(10, " A1 ", Some(540)),
            mark(10, "A1", Some(540)),
            OdMark {
                course_key: "  ".to_owned(),
                day: 11,
                slot: "A1".to_owned(),
                start: None,
            },
        ];
        assert_eq!(normalize_od_marks(messy), vec![mark(10, "A1", Some(540))]);
    }

    #[test]
    fn tapping_marks_then_unmarks_a_day() {
        let day = vec![mark(10, "A1", Some(540)), mark(10, "B1", Some(660))];
        let marked = tap_od_marks(Vec::new(), day.clone());
        assert_eq!(marked, day);
        assert_eq!(tap_od_marks(marked, day), Vec::new());
    }

    #[test]
    fn tapping_a_partly_marked_day_unmarks_it() {
        let existing = vec![mark(10, "A1", Some(540)), mark(11, "A1", Some(540))];
        let day = vec![mark(10, "A1", Some(540)), mark(10, "B1", Some(660))];
        assert_eq!(tap_od_marks(existing, day), vec![mark(11, "A1", Some(540))]);
    }

    #[test]
    fn reconciled_clears_only_posted_marks() {
        let marks = vec![
            mark(10, "A1", Some(540)),
            mark(11, "A1", Some(540)),
            mark(12, "A1", Some(540)),
            mark(13, "A1", Some(540)),
            mark(14, "A1", Some(540)),
        ];
        let classes = vec![
            class(10, "A1", Some(540), Some(ClassStatus::OnDuty)),
            class(11, "A1", Some(540), Some(ClassStatus::Present)),
            class(12, "A1", Some(540), Some(ClassStatus::Absent)),
            class(13, "A1", Some(540), None),
            // Day 14 missing from the history: kept.
        ];
        assert_eq!(
            reconciled(marks, "CSE2007.theory".to_owned(), classes),
            vec![
                mark(12, "A1", Some(540)),
                mark(13, "A1", Some(540)),
                mark(14, "A1", Some(540)),
            ]
        );
    }

    #[test]
    fn reconciled_leaves_other_courses_alone() {
        let mut other = mark(10, "A1", Some(540));
        other.course_key = "CSE1005.theory".to_owned();
        let classes = vec![class(10, "A1", Some(540), Some(ClassStatus::OnDuty))];
        assert_eq!(
            reconciled(vec![other.clone()], "CSE2007.theory".to_owned(), classes),
            vec![other]
        );
    }

    fn course(attended: i32, total: i32) -> AttendanceCourse {
        AttendanceCourse {
            key: "CSE2007.theory".to_owned(),
            course_id: String::new(),
            course_type: String::new(),
            code: "CSE2007".to_owned(),
            name: String::new(),
            kind: ClassKind::Theory,
            category: String::new(),
            faculty: String::new(),
            attended,
            total,
            counted: total,
            sessions_attended: attended,
            sessions_held: total,
            sessions_unposted: 0,
            percent: 0.0,
            reported_percent: None,
            safe: false,
            can_skip: 0,
            must_attend: 0,
            advice: String::new(),
            debarred: false,
            debar: None,
            debar_line: None,
            raw_debar_status: String::new(),
        }
    }

    #[test]
    fn pending_to_applied_transition_clears_mark_same_refresh() {
        // Before: VTOP shows absent, the local mark is the only OD signal.
        let marks = vec![mark(10, "A1", Some(540))];
        let before = vec![class(10, "A1", Some(540), Some(ClassStatus::Absent))];
        assert_eq!(od_pending_count(marks.clone(), course(0, 1), before), 1);
        // The refresh that brings the applied OD clears the mark outright:
        // no stale "OD pending" label, no manual cleanup.
        let after = vec![class(10, "A1", Some(540), Some(ClassStatus::OnDuty))];
        assert_eq!(
            reconciled(marks, "CSE2007.theory".to_owned(), after),
            Vec::new()
        );
    }

    #[test]
    fn double_count_check_counts_the_class_exactly_once_at_every_stage() {
        let marks = vec![mark(10, "A1", Some(540))];
        let absent = vec![class(10, "A1", Some(540), Some(ClassStatus::Absent))];
        let applied = vec![class(10, "A1", Some(540), Some(ClassStatus::OnDuty))];
        // Before: summary 0/1, mark adds the one pending class.
        assert_eq!(
            od_pending_count(marks.clone(), course(0, 1), absent.clone()),
            1
        );
        // Transition, summary first: VTOP summary already counts it (1/1)
        // while the history still shows absent. Counting the mark too would
        // double-count, so it counts nothing until they agree.
        assert_eq!(od_pending_count(marks.clone(), course(1, 1), absent), 0);
        // Transition, history first: history shows on duty, summary still
        // 0/1. The mark no longer matches an absent class, so nothing extra
        // is counted on top of either figure.
        assert_eq!(
            od_pending_count(marks.clone(), course(0, 1), applied.clone()),
            0
        );
        // After: both agree at 1/1 and the mark is gone.
        assert_eq!(od_pending_count(marks, course(1, 1), applied), 0);
    }

    #[test]
    fn still_absent_stays_marked_and_counted() {
        let marks = vec![mark(10, "A1", Some(540))];
        let classes = vec![class(10, "A1", Some(540), Some(ClassStatus::Absent))];
        assert_eq!(
            reconciled(marks.clone(), "CSE2007.theory".to_owned(), classes.clone()),
            marks
        );
        assert_eq!(od_pending_count(marks, course(0, 1), classes), 1);
    }

    #[test]
    fn partial_day_od_counts_and_clears_per_class() {
        // Half-day OD: morning class marked, afternoon class absent unmarked.
        let morning = mark(10, "A1", Some(540));
        let afternoon = mark(10, "B1", Some(840));
        let classes = vec![
            class(10, "A1", Some(540), Some(ClassStatus::Absent)),
            class(10, "B1", Some(840), Some(ClassStatus::Absent)),
        ];
        assert_eq!(
            od_pending_count(vec![morning.clone()], course(0, 2), classes.clone()),
            1
        );
        // Both marked; VTOP applies only the morning one. Only it clears,
        // the afternoon mark stays pending and keeps counting.
        let applied_morning = vec![
            class(10, "A1", Some(540), Some(ClassStatus::OnDuty)),
            class(10, "B1", Some(840), Some(ClassStatus::Absent)),
        ];
        let marks = vec![morning, afternoon.clone()];
        assert_eq!(
            reconciled(
                marks.clone(),
                "CSE2007.theory".to_owned(),
                applied_morning.clone()
            ),
            vec![afternoon]
        );
        assert_eq!(od_pending_count(marks, course(1, 2), applied_morning), 1);
    }

    #[test]
    fn marks_of_another_semester_or_course_are_not_pending() {
        let classes = vec![class(10, "A1", Some(540), Some(ClassStatus::Absent))];
        let this = mark(10, "A1", Some(540));
        let last_semester = mark(-170, "A1", Some(540));
        let mut other_course = this.clone();
        other_course.course_key = "CSE1005.theory".to_owned();
        assert_eq!(
            od_pending_marks(
                vec![last_semester, this.clone(), other_course],
                "CSE2007.theory".to_owned(),
                classes
            ),
            vec![this]
        );
    }

    #[test]
    fn an_odd_lab_count_still_counts_pending_sessions() {
        // VTOP counts 5 of 8 periods: two full sessions and half of one.
        let mut lab = course(5, 8);
        lab.kind = ClassKind::Lab;
        lab.sessions_attended = 2;
        lab.sessions_held = 4;
        let session = |day, status| class(day, "L10+L11", Some(590), Some(status));
        let classes = vec![
            session(10, ClassStatus::Present),
            session(11, ClassStatus::Present),
            session(12, ClassStatus::Absent),
            session(13, ClassStatus::Absent),
        ];
        let marks = vec![mark(12, "L10+L11", Some(590))];
        assert_eq!(
            od_pending_count(marks.clone(), lab.clone(), classes.clone()),
            1
        );
        // The summary has the OD already, the history not yet.
        lab.attended = 7;
        lab.sessions_attended = 3;
        assert_eq!(od_pending_count(marks, lab, classes), 0);
    }
}
