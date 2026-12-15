//! OD-pending marks: classes the student was on duty for but VTOP still shows
//! absent, marked locally until the OD posts. Pure logic over the saved marks
//! ([`crate::policy::settings_rows::Settings::od_marks`]) and a course's class
//! history; nothing here leaves the phone.

use serde::{Deserialize, Serialize};
use vtop_analytics::records::{AttendanceCourse, AttendedClass, ClassStatus, history_in_sync};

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

/// `marks` with every mark in `toggle` flipped: present ones removed, absent
/// ones added. A calendar tap toggles a day's absent classes together; a
/// history row toggles one class.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn od_marks_toggle(marks: Vec<OdMark>, toggle: Vec<OdMark>) -> Vec<OdMark> {
    let marks = normalize_od_marks(marks);
    let toggle = normalize_od_marks(toggle);
    let mut out: Vec<OdMark> = marks
        .iter()
        .filter(|mark| !toggle.contains(mark))
        .cloned()
        .collect();
    // A toggle of a mixed set unmarks the marked and marks the rest.
    out.extend(toggle.into_iter().filter(|mark| !marks.contains(mark)));
    normalize_od_marks(out)
}

/// `marks` after seeing `course_key`'s fresh history: a mark whose class now
/// shows present or on duty has posted (the OD applied, or VTOP corrected the
/// row), so it clears itself. Marks still absent, not posted, marked other,
/// or missing from the history stay: a partial fetch must never silently
/// delete the student's mark.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn od_marks_reconciled(
    marks: Vec<OdMark>,
    course_key: String,
    classes: Vec<AttendedClass>,
) -> Vec<OdMark> {
    normalize_od_marks(marks)
        .into_iter()
        .filter(|mark| {
            !classes.iter().any(|class| {
                mark.matches(&course_key, class)
                    && matches!(
                        class.status,
                        Some(ClassStatus::Present | ClassStatus::OnDuty)
                    )
            })
        })
        .collect()
}

/// How many of `course`'s marks still count as pending OD: the marked classes
/// VTOP still shows absent. This seeds the calculator's "OD pending" stepper
/// and the "with OD" projection, so it must never double-count: when the
/// summary and the history disagree (the OD has posted in one but not yet the
/// other), it counts nothing until they agree again. A mark whose class has
/// posted also stops counting even before [`od_marks_reconciled`] drops it.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn od_pending_count(
    marks: Vec<OdMark>,
    course: AttendanceCourse,
    classes: Vec<AttendedClass>,
) -> i32 {
    if !history_in_sync(&course, &classes) {
        return 0;
    }
    normalize_od_marks(marks)
        .iter()
        .filter(|mark| {
            classes.iter().any(|class| {
                mark.matches(&course.key, class) && class.status == Some(ClassStatus::Absent)
            })
        })
        .count() as i32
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
    fn toggle_marks_then_unmarks_a_day() {
        let day = vec![mark(10, "A1", Some(540)), mark(10, "B1", Some(660))];
        let marked = od_marks_toggle(Vec::new(), day.clone());
        assert_eq!(marked, day);
        assert_eq!(od_marks_toggle(marked, day), Vec::new());
    }

    #[test]
    fn toggle_mixed_set_flips_each_mark() {
        let existing = vec![mark(10, "A1", Some(540))];
        let toggle = vec![mark(10, "A1", Some(540)), mark(10, "B1", Some(660))];
        assert_eq!(
            od_marks_toggle(existing, toggle),
            vec![mark(10, "B1", Some(660))]
        );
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
            od_marks_reconciled(marks, "CSE2007.theory".to_owned(), classes),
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
            od_marks_reconciled(vec![other.clone()], "CSE2007.theory".to_owned(), classes),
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
            kind: vtop_analytics::records::ClassKind::Theory,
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
            od_marks_reconciled(marks, "CSE2007.theory".to_owned(), after),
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
            od_marks_reconciled(marks.clone(), "CSE2007.theory".to_owned(), classes.clone()),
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
            od_marks_reconciled(
                marks.clone(),
                "CSE2007.theory".to_owned(),
                applied_morning.clone()
            ),
            vec![afternoon]
        );
        assert_eq!(od_pending_count(marks, course(1, 2), applied_morning), 1);
    }
}
