//! OD-pending marks: classes the student was on duty for but VTOP still shows
//! absent, marked locally until the OD posts. Pure logic over the saved marks
//! ([`crate::policy::settings_rows::Settings::od_marks`]) and a course's class
//! history; nothing here leaves the phone.

use serde::{Deserialize, Serialize};
use vtop_analytics::records::{
    AttendanceCourse, AttendedClass, ClassStatus, history_in_sync, project_attendance,
};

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

/// The marks of `course_key` whose class `classes` now shows present or on
/// duty: the OD applied, or VTOP corrected the row, so they can go. Marks
/// still absent, not posted, marked other, or missing from the history are not
/// listed: a partial fetch must never silently delete the student's mark.
pub fn od_posted_marks(
    marks: &[OdMark],
    course_key: &str,
    classes: &[AttendedClass],
) -> Vec<OdMark> {
    marks
        .iter()
        .filter(|mark| {
            let shows = |posted: &[ClassStatus]| {
                classes.iter().any(|class| {
                    mark.matches(course_key, class)
                        && class.status.is_some_and(|status| posted.contains(&status))
                })
            };
            shows(&[ClassStatus::Present, ClassStatus::OnDuty]) && !shows(&[ClassStatus::Absent])
        })
        .cloned()
        .collect()
}

/// A course's marks counted into its attendance, by [`AttendanceCourse::key`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct CourseOdPending {
    pub key: String,
    /// Always above zero.
    pub count: i32,
    /// The percentage with them attended, without the sign ("85.7").
    pub label: String,
}

/// A course's marks whose class VTOP still shows absent.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OdPending {
    /// The marks to show. One from another semester matches no class.
    pub marks: Vec<OdMark>,
    /// `None` without marks, or while VTOP's percentage and the history
    /// disagree: the OD has posted in one but not yet the other, the percentage
    /// leaves an absence out, or a lab has an odd period, which no count of
    /// whole sessions matches.
    pub counted: Option<CourseOdPending>,
}

/// What of `marks` is still pending in `course`, by its history `classes`.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn course_od_pending(
    marks: Vec<OdMark>,
    course: AttendanceCourse,
    classes: Vec<AttendedClass>,
) -> OdPending {
    let absent: Vec<_> = classes
        .iter()
        .filter(|class| class.status == Some(ClassStatus::Absent))
        .collect();
    let marked = |class: &AttendedClass| marks.iter().any(|mark| mark.matches(&course.key, class));
    let count = absent.iter().filter(|class| marked(class)).count() as i32;
    let marks = marks
        .iter()
        .filter(|mark| absent.iter().any(|class| mark.matches(&course.key, class)))
        .cloned()
        .collect();
    let absences = course.sessions_held - course.sessions_attended;
    let counted = (count > 0
        && absent.len() as i32 <= absences
        && history_in_sync(&course, &classes))
    .then(|| CourseOdPending {
        key: course.key.clone(),
        count,
        label: project_attendance(course, 0, 0, count).label,
    });
    OdPending { marks, counted }
}

#[cfg(test)]
mod tests {
    use vtop_analytics::records::ClassKind;

    use super::*;

    fn mark(day: i32, slot: &str, start: Option<i32>) -> OdMark {
        OdMark {
            course_key: "CSE2007.theory".to_owned(),
            day,
            slot: slot.to_owned(),
            start,
        }
    }

    fn pending_count(
        marks: Vec<OdMark>,
        course: AttendanceCourse,
        classes: Vec<AttendedClass>,
    ) -> i32 {
        course_od_pending(marks, course, classes)
            .counted
            .map_or(0, |counted| counted.count)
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
        assert_eq!(pending_count(marks.clone(), course(0, 1), before), 1);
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
            pending_count(marks.clone(), course(0, 1), absent.clone()),
            1
        );
        // Transition, summary first: VTOP summary already counts it (1/1)
        // while the history still shows absent. Counting the mark too would
        // double-count, so it counts nothing until they agree.
        assert_eq!(pending_count(marks.clone(), course(1, 1), absent), 0);
        // Transition, history first: history shows on duty, summary still
        // 0/1. The mark no longer matches an absent class, so nothing extra
        // is counted on top of either figure.
        assert_eq!(
            pending_count(marks.clone(), course(0, 1), applied.clone()),
            0
        );
        // After: both agree at 1/1 and the mark is gone.
        assert_eq!(pending_count(marks, course(1, 1), applied), 0);
    }

    #[test]
    fn still_absent_stays_marked_and_counted() {
        let marks = vec![mark(10, "A1", Some(540))];
        let classes = vec![class(10, "A1", Some(540), Some(ClassStatus::Absent))];
        assert_eq!(
            reconciled(marks.clone(), "CSE2007.theory".to_owned(), classes.clone()),
            marks
        );
        assert_eq!(pending_count(marks, course(0, 1), classes), 1);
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
            pending_count(vec![morning.clone()], course(0, 2), classes.clone()),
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
        assert_eq!(pending_count(marks, course(1, 2), applied_morning), 1);
    }

    #[test]
    fn marks_of_another_semester_or_course_are_not_pending() {
        let classes = vec![class(10, "A1", Some(540), Some(ClassStatus::Absent))];
        let this = mark(10, "A1", Some(540));
        let last_semester = mark(-170, "A1", Some(540));
        let mut other_course = this.clone();
        other_course.course_key = "CSE1005.theory".to_owned();
        assert_eq!(
            course_od_pending(
                vec![last_semester, this.clone(), other_course],
                course(0, 1),
                classes
            )
            .marks,
            vec![this]
        );
    }

    /// A lab's summary in periods, and its history: `present` sessions, then
    /// `absent` ones with the first marked.
    fn lab_pending(attended: i32, total: i32, present: i32, absent: i32) -> OdPending {
        let mut lab = course(attended, total);
        lab.kind = ClassKind::Lab;
        lab.sessions_attended = attended / 2;
        lab.sessions_held = (total + 1) / 2;
        let classes = (0..present + absent)
            .map(|day| {
                let status = if day < present {
                    ClassStatus::Present
                } else {
                    ClassStatus::Absent
                };
                class(day, "L10+L11", Some(590), Some(status))
            })
            .collect();
        course_od_pending(vec![mark(present, "L10+L11", Some(590))], lab, classes)
    }

    #[test]
    fn a_lab_counts_only_whole_sessions() {
        assert_eq!(
            lab_pending(6, 8, 3, 1).counted,
            Some(CourseOdPending {
                key: "CSE2007.theory".to_owned(),
                count: 1,
                label: "100".to_owned(),
            })
        );
        for (attended, total, present, absent) in [
            (5, 8, 3, 1),   // an odd period attended
            (5, 9, 3, 2),   // and one held
            (6, 9, 3, 2),   // VTOP posted half of the OD: +1 would count it twice
            (15, 17, 8, 1), // rounds to 88.8%, under VTOP's own 89%
            (8, 8, 3, 1),   // the summary has the whole OD, the history not yet
        ] {
            let pending = lab_pending(attended, total, present, absent);
            assert_eq!(pending.counted, None, "{attended}/{total}");
            assert_eq!(pending.marks.len(), 1, "{attended}/{total} still shows");
        }
    }

    #[test]
    fn an_absence_the_percentage_leaves_out_is_not_counted() {
        // The history lists 10 classes, but VTOP's percentage is over 9.
        for (present, absent) in [(9, 1), (8, 2)] {
            let mut behind = course(present, 10);
            behind.counted = 9;
            behind.sessions_held = 9;
            behind.sessions_unposted = 1;
            let classes: Vec<_> = (1..=10)
                .map(|day| {
                    let status = if day <= present {
                        ClassStatus::Present
                    } else {
                        ClassStatus::Absent
                    };
                    class(day, "A1", Some(540), Some(status))
                })
                .collect();
            let marks = vec![mark(10, "A1", Some(540))];
            assert_eq!(
                pending_count(marks.clone(), behind, classes.clone()),
                0,
                "{absent} absent"
            );
            assert_eq!(pending_count(marks, course(present, 10), classes), 1);
        }
    }

    #[test]
    fn rows_alike_in_every_field_share_a_mark() {
        let row = |status| class(10, "A1", None, Some(status));
        let marks = vec![mark(10, "A1", None)];
        // Both absent: one mark, two classes.
        let absent = vec![row(ClassStatus::Absent), row(ClassStatus::Absent)];
        assert_eq!(pending_count(marks.clone(), course(0, 2), absent), 2);
        // One posted: the other is still absent, so the mark stays.
        let half = vec![row(ClassStatus::OnDuty), row(ClassStatus::Absent)];
        assert_eq!(od_posted_marks(&marks, "CSE2007.theory", &half), []);
        assert_eq!(pending_count(marks, course(1, 2), half), 1);
    }
}
