//! Property-based & brute-force differential oracle tests for `vtop-analytics`.

use std::collections::{BTreeMap, HashMap};

use proptest::prelude::*;
use vtop_analytics::calendar::SemesterCalendar;
use vtop_analytics::calendar_diff::{CalendarRow, SyncEvent, calendar_diff};
use vtop_analytics::changes_diff::{self, ChangeKind, ChangeStore, Context, Draft, KEEP};
use vtop_analytics::grades_plan::{
    GradeDetails, PlannedCourse, TargetOutlook, parse_credits, plan_gpa,
};
use vtop_analytics::marks::{Marks, MarksCourse};
use vtop_analytics::records::{
    AttendanceCourse, ClassKind, ClassSlot, attendance_goal_split, project_attendance,
    timetable_days,
};
use vtop_proto::spec;
use vtop_proto::types::{
    AcademicCalendarData, CalendarEntry, GradeDetailMark, GradeDetailsData, MarksData, MarksRecord,
    MarksRecordEach,
};

fn synthetic_course(attended: i32, total: i32, counted: i32, kind: ClassKind) -> AttendanceCourse {
    AttendanceCourse {
        key: format!(
            "CSE1001.{}",
            if kind == ClassKind::Lab {
                "lab"
            } else {
                "theory"
            }
        ),
        course_id: "AP2026".into(),
        course_type: if kind == ClassKind::Lab { "ELA" } else { "ETH" }.into(),
        code: "CSE1001".into(),
        name: "Course".into(),
        kind,
        category: "PC".into(),
        faculty: "Faculty".into(),
        attended,
        total,
        counted,
        sessions_attended: attended.max(0),
        sessions_held: counted.max(0),
        sessions_unposted: (total - counted).max(0),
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
    }
}

fn any_f64_with_edge_cases() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
        Just(0.0),
        Just(-0.0),
        Just(1e308),
        Just(-1e308),
        -20.0f64..20.0,
    ]
}

fn grade_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("S".to_string()),
        Just("A".to_string()),
        Just("B".to_string()),
        Just("C".to_string()),
        Just("D".to_string()),
        Just("E".to_string()),
        Just("F".to_string()),
        Just("N".to_string()),
        Just("n".to_string()),
        Just("P".to_string()),
        Just("?".to_string()),
    ]
}

fn sync_event_strategy() -> impl Strategy<Value = SyncEvent> {
    (
        prop_oneof![
            Just("k1".to_string()),
            Just("k2".to_string()),
            Just("k3".to_string()),
            Just("k4".to_string()),
            Just("k5".to_string()),
        ],
        prop_oneof![Just("Class A".to_string()), Just("Class B".to_string())],
        0i64..200,
        1i64..50,
        any::<bool>(),
    )
        .prop_map(|(key, title, start, dur, all_day)| SyncEvent {
            key,
            title,
            start,
            end: start + dur,
            all_day,
            location: "AB1".into(),
            description: String::new(),
        })
}

fn calendar_row_strategy() -> impl Strategy<Value = CalendarRow> {
    (1i64..1000, prop::option::of(sync_event_strategy()))
        .prop_map(|(id, event)| CalendarRow { id, event })
}

proptest! {
    #[test]
    fn attendance_goal_split_matches_brute_force_oracle_and_is_monotone(
        goal in 0i32..=100,
        held in 0i32..=60,
        attended in 0i32..=60,
        left in 0i32..=60,
    ) {
        let split = attendance_goal_split(goal, attended, held, left);
        let total = i64::from(held) + i64::from(left);
        let oracle = (0..=left).find(|&m| (i64::from(attended) + i64::from(m)) * 100 >= i64::from(goal) * total);
        prop_assert_eq!(split.must_attend, oracle);
        prop_assert_eq!(split.can_miss, oracle.map_or(0, |m| left - m));
        if let Some(must) = split.must_attend {
            prop_assert_eq!(must + split.can_miss, left);
            if goal == 75 {
                let proj = project_attendance(
                    synthetic_course(attended, held, held, ClassKind::Theory),
                    must,
                    split.can_miss,
                    0,
                );
                prop_assert!(proj.safe);
            }
        }

        // Monotonicity: raising goal never reduces must_attend or raises can_miss.
        if goal < 100 {
            let harder = attendance_goal_split(goal + 1, attended, held, left);
            prop_assert!(harder.can_miss <= split.can_miss);
            match (split.must_attend, harder.must_attend) {
                (Some(a), Some(b)) => prop_assert!(a <= b),
                (None, Some(_)) => prop_assert!(false, "higher goal became reachable"),
                _ => {}
            }
        }
        // Monotonicity: attending one more class never raises must_attend or lowers can_miss.
        let easier = attendance_goal_split(goal, attended + 1, held, left);
        prop_assert!(easier.can_miss >= split.can_miss);
        match (split.must_attend, easier.must_attend) {
            (Some(a), Some(b)) => prop_assert!(b <= a),
            (Some(_), None) => prop_assert!(false, "more attended became unreachable"),
            _ => {}
        }
    }

    #[test]
    fn attendance_goal_split_survives_extreme_and_negative_inputs(
        goal in any::<i32>(),
        attended in any::<i32>(),
        held in any::<i32>(),
        left in any::<i32>(),
    ) {
        let split = attendance_goal_split(goal, attended, held, left);
        prop_assert!(split.can_miss >= 0);
        if let Some(must) = split.must_attend {
            prop_assert!(must >= 0);
            prop_assert!(must <= left.max(0));
            prop_assert_eq!(must + split.can_miss, left.max(0));
        } else {
            prop_assert_eq!(split.can_miss, 0);
        }
    }

    #[test]
    fn project_attendance_is_monotone_clamps_negatives_and_keeps_75_parity(
        attended in -20i32..=120,
        total in -20i32..=120,
        counted in -20i32..=120,
        lab in any::<bool>(),
        attend in -10i32..=50,
        skip in -10i32..=50,
        od in -10i32..=20,
    ) {
        let kind = if lab { ClassKind::Lab } else { ClassKind::Theory };
        let course = synthetic_course(attended, total, counted, kind);
        let p = project_attendance(course.clone(), attend, skip, od);

        prop_assert!(p.base_percent.is_finite());
        prop_assert!(p.percent.is_finite());
        prop_assert!(p.attended >= 0);
        prop_assert!(p.total >= 0);
        prop_assert!(!p.base_label.contains(".-"));
        prop_assert!(!p.label.contains(".-"));

        // Exact 75% integer parity.
        let expected_safe = p.total == 0 || i64::from(p.attended) * 4 >= i64::from(p.total) * 3;
        prop_assert_eq!(p.safe, expected_safe);

        // Clamping negative inputs matches zero.
        let clamped = project_attendance(course.clone(), attend.max(0), skip.max(0), od.max(0));
        prop_assert_eq!(p.clone(), clamped);

        // Monotonicity: more od never hurts; more skip never helps (for non-empty denominator);
        // more attend never hurts when attended <= total.
        if p.total > 0 {
            let more_od = project_attendance(course.clone(), attend, skip, od.max(0) + 1);
            prop_assert!(more_od.percent >= p.percent - 1e-12);
            if p.safe {
                prop_assert!(more_od.safe);
            }

            let more_skip = project_attendance(course.clone(), attend, skip.max(0) + 1, od);
            prop_assert!(more_skip.percent <= p.percent + 1e-12);
            if !p.safe {
                prop_assert!(!more_skip.safe);
            }
        }
        if p.attended <= p.total {
            let more_attend = project_attendance(course, attend.max(0) + 1, skip, od);
            prop_assert!(more_attend.percent >= p.percent - 1e-12);
            if p.safe {
                prop_assert!(more_attend.safe);
            }
        }
    }

    #[test]
    fn plan_gpa_always_produces_finite_outputs_and_consistent_algebra(
        courses in prop::collection::vec((any_f64_with_edge_cases(), grade_strategy()), 0..12),
        cgpa in prop_oneof![
            Just("NaN".to_string()),
            Just("inf".to_string()),
            Just("-1".to_string()),
            Just("11".to_string()),
            Just("".to_string()),
            (0u32..=1000).prop_map(|n| format!("{:.2}", f64::from(n) / 100.0)),
        ],
        completed in prop_oneof![
            Just("0".to_string()),
            Just("".to_string()),
            Just("9".repeat(400)),
            (1u32..=200).prop_map(|n| n.to_string()),
        ],
        target in prop::option::of(any_f64_with_edge_cases()),
    ) {
        let planned: Vec<PlannedCourse> = courses
            .into_iter()
            .map(|(credits, grade)| PlannedCourse { credits, grade })
            .collect();
        let completed_num = parse_credits(&completed).unwrap_or(0.0);
        let plan = plan_gpa(planned, cgpa, completed, target);

        prop_assert!(plan.semester_gpa.is_finite());
        prop_assert!(plan.credits.is_finite());
        prop_assert!(plan.credits >= 0.0);
        prop_assert!(plan.delta.is_finite());
        prop_assert!(plan.target.is_finite());
        if let Some(c) = plan.current {
            prop_assert!(c.is_finite() && (0.0..=10.0).contains(&c));
        }
        if let Some(p) = plan.projected {
            prop_assert!(p.is_finite());
        }
        if let Some(n) = plan.needed {
            prop_assert!(n.is_finite());
        }
        prop_assert!((0.0..=10.0 + 1e-9).contains(&plan.semester_gpa));

        // Algebraic projection and target-solving identities.
        if let (Some(c), Some(p)) = (plan.current, plan.projected) {
            prop_assert!((plan.delta - (p - c)).abs() <= 1e-12);
            let total_credits = completed_num + plan.credits;
            if total_credits > 0.0 && total_credits.is_finite() {
                if plan.credits > 0.0 {
                    let lo = c.min(plan.semester_gpa);
                    let hi = c.max(plan.semester_gpa);
                    prop_assert!(p >= lo - 1e-9 && p <= hi + 1e-9);
                }
                let expected = (c * completed_num + plan.semester_gpa * plan.credits) / total_credits;
                if expected.is_finite() {
                    prop_assert!((p - expected).abs() <= 1e-9 * (1.0 + expected.abs()));
                }
            } else if total_credits == 0.0 {
                prop_assert_eq!(p, 0.0);
            }
        }
        if let (Some(c), Some(n)) = (plan.current, plan.needed) {
            prop_assert!(plan.credits > 0.0);
            let total_credits = completed_num + plan.credits;
            if plan.target.abs() <= 1e6 && total_credits <= 1e6 && n.abs() <= 1e6 {
                let reconstructed = (c * completed_num + n * plan.credits) / total_credits;
                prop_assert!(
                    (reconstructed - plan.target).abs() <= 1e-6 * (1.0 + plan.target.abs()),
                    "needed={n} did not reconstruct target={} (got {reconstructed})",
                    plan.target
                );
            }
        }

        // Outlook matches needed cleanly.
        match (plan.needed, plan.outlook) {
            (None, None) => {}
            (Some(n), Some(TargetOutlook::Reached)) => prop_assert!(n <= 0.0),
            (Some(n), Some(TargetOutlook::OnTrack)) => {
                prop_assert!(n > 0.0 && n <= plan.semester_gpa + 0.0001);
            }
            (Some(n), Some(TargetOutlook::OutOfReach)) => prop_assert!(n > 10.0),
            (Some(n), Some(TargetOutlook::Needs)) => {
                prop_assert!(n > plan.semester_gpa + 0.0001 && n <= 10.0);
            }
            other => prop_assert!(false, "mismatched needed/outlook: {other:?}"),
        }
    }

    #[test]
    fn calendar_diff_is_idempotent_after_applying_operations(
        rows in prop::collection::vec(calendar_row_strategy(), 0..15),
        wanted in prop::collection::vec(sync_event_strategy(), 0..15),
        from in 0i64..200,
    ) {
        // Deduplicate row ids as Android CalendarContract row ids are unique.
        let mut unique_rows = Vec::new();
        let mut used_ids = std::collections::HashSet::new();
        for row in rows {
            if used_ids.insert(row.id) {
                unique_rows.push(row);
            }
        }

        let diff = calendar_diff(unique_rows.clone(), wanted.clone(), from);

        // Apply diff to a simulated calendar store.
        let delete_set: std::collections::HashSet<i64> = diff.delete.iter().copied().collect();
        let update_map: HashMap<i64, Option<SyncEvent>> =
            diff.update.into_iter().map(|r| (r.id, r.event)).collect();

        let mut next_rows: Vec<CalendarRow> = unique_rows
            .into_iter()
            .filter(|r| !delete_set.contains(&r.id))
            .map(|r| CalendarRow {
                id: r.id,
                event: update_map.get(&r.id).cloned().unwrap_or(r.event),
            })
            .collect();

        let start_id = next_rows.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        for (offset, event) in diff.insert.into_iter().enumerate() {
            next_rows.push(CalendarRow {
                id: start_id + offset as i64,
                event: Some(event),
            });
        }

        // Second diff against the same wanted/from must be completely empty.
        let second = calendar_diff(next_rows, wanted, from);
        prop_assert!(second.insert.is_empty(), "second insert: {:?}", second.insert);
        prop_assert!(second.update.is_empty(), "second update: {:?}", second.update);
        prop_assert!(second.delete.is_empty(), "second delete: {:?}", second.delete);
    }

    #[test]
    fn changes_diff_store_caps_dedupe_and_backwards_clock_never_panics(
        events in prop::collection::vec(
            (
                0usize..4,
                -1_000_000_000i64..1_000_000_000,
                prop_oneof![Just("title-a"), Just("title-b")],
                prop_oneof![Just("body-1"), Just("body-2")],
            ),
            0..40,
        ),
        max_bytes in 0u64..4096,
    ) {
        let kinds = [
            ChangeKind::Attendance,
            ChangeKind::Marks,
            ChangeKind::Timetable,
            ChangeKind::Grades,
        ];
        let mut store = ChangeStore::default();
        for (kind_idx, at_ms, title, body) in events {
            let draft = Draft {
                kind: kinds[kind_idx],
                title: title.to_string(),
                body: body.to_string(),
                course_key: None,
                urgent: false,
                delta: None,
            };
            changes_diff::add(&mut store, vec![draft], Some("AP2026"), at_ms);
            prop_assert!(store.changes.len() <= KEEP);
        }

        // Diffing identical JSON always yields zero drafts.
        let sample = serde_json::to_vec(&AcademicCalendarData {
            entries: vec![CalendarEntry {
                date: "2026-11-05".into(),
                kind: "Instructional Day".into(),
                group: "All".into(),
                note: "Working Day".into(),
            }],
            semester_id: "AP2026".into(),
            update_time: 100,
        })
        .unwrap();
        let ctx = Context {
            names: BTreeMap::new(),
            today: 20_762,
        };
        prop_assert!(changes_diff::detect(spec::ACADEMIC_CALENDAR.file, &sample, &sample, &ctx).is_empty());

        // Trimming respects byte budget whenever any change remains.
        changes_diff::trim(&mut store, max_bytes);
        if !store.changes.is_empty() {
            let bytes = serde_json::to_vec(&store).unwrap().len() as u64;
            prop_assert!(bytes <= max_bytes);
        }
    }

    #[test]
    fn timetable_days_count_day_sequence_and_class_days_left_monotone(
        from_day in 20_700i32..20_800,
        count in -5i32..40,
        slot_days in prop::collection::vec(0i32..7, 0..10),
    ) {
        let slots: Vec<ClassSlot> = slot_days
            .into_iter()
            .enumerate()
            .map(|(i, day)| ClassSlot {
                day,
                start: 480 + (i as i32) * 60,
                end: 530 + (i as i32) * 60,
                code: format!("CSE{i}"),
                name: format!("Course {i}"),
                kind: if i % 2 == 0 {
                    ClassKind::Theory
                } else {
                    ClassKind::Lab
                },
                room: "101".into(),
                block: "AB1".into(),
                slot: format!("A{i}"),
                faculty: "Faculty".into(),
                credits: Some(3.0),
            })
            .collect();

        let cal = SemesterCalendar::of(&AcademicCalendarData {
            entries: vec![
                CalendarEntry {
                    date: "2026-10-01".into(),
                    kind: "Instructional Day".into(),
                    group: "All".into(),
                    note: "Working Day".into(),
                },
                CalendarEntry {
                    date: "2026-11-14".into(),
                    kind: "Instructional Day".into(),
                    group: "All".into(),
                    note: "Last Instructional Day".into(),
                },
            ],
            semester_id: "AP2026".into(),
            update_time: 1,
        });

        let days = timetable_days(&slots, from_day, count, Some(&cal));
        prop_assert_eq!(days.len(), count.max(0) as usize);
        for (idx, day) in days.iter().enumerate() {
            prop_assert_eq!(day.day, from_day + idx as i32);
            prop_assert!(day.class_days_left >= 0);
        }
        for pair in days.windows(2) {
            prop_assert!(pair[0].class_days_left >= pair[1].class_days_left);
        }
    }

    #[test]
    fn marks_totals_are_arbitrary_permutation_invariant(
        (forward, permuted) in prop::collection::vec((1u32..50, 1u32..30, any::<bool>()), 1..12)
            .prop_flat_map(|scores| {
                let mut entries: Vec<(usize, u32, u32, bool)> = Vec::new();
                for (i, (s, w, with_reeval)) in scores.into_iter().enumerate() {
                    entries.push((i, s, w, false));
                    if with_reeval {
                        entries.push((i, (s + 7) % 50 + 1, w, true));
                    }
                }
                (Just(entries.clone()), Just(entries).prop_shuffle())
            }),
    ) {
        let make_records = |items: Vec<(usize, u32, u32, bool)>| {
            MarksData {
                semester_id: "AP2026".into(),
                update_time: 1,
                records: vec![MarksRecord {
                    serial: "1".into(),
                    coursecode: "CSE1001".into(),
                    coursetitle: "Test".into(),
                    coursetype: "Embedded Theory".into(),
                    faculity: "Prof".into(),
                    slot: "A1".into(),
                    marks: items
                        .into_iter()
                        .map(|(i, s, w, reeval)| MarksRecordEach {
                            serial: i.to_string(),
                            markstitle: if reeval {
                                format!("Assessment-{i:02} Re-Evaluation")
                            } else {
                                format!("Assessment-{i:02}")
                            },
                            maxmarks: "50".into(),
                            weightage: w.to_string(),
                            status: "Present".into(),
                            scoredmark: format!("{s}.33"),
                            weightagemark: format!("{:.2}", f64::from(s) / 50.0 * f64::from(w)),
                            remark: String::new(),
                        })
                        .collect(),
                }],
            }
        };

        let seen = HashMap::new();
        let m1: MarksCourse = Marks::new(make_records(forward), &seen).courses.remove(0);
        let m2: MarksCourse = Marks::new(make_records(permuted), &seen).courses.remove(0);

        prop_assert_eq!(m1.weighted.to_bits(), m2.weighted.to_bits());
        prop_assert_eq!(m1.max_weighted.to_bits(), m2.max_weighted.to_bits());
        prop_assert_eq!(m1.percent.map(f64::to_bits), m2.percent.map(f64::to_bits));
    }

    #[test]
    fn grade_details_weighted_total_is_permutation_invariant_and_dedupes_reeval(
        (forward, permuted) in prop::collection::vec((0u32..400, 0u32..300, any::<bool>(), 0u32..400), 1..10)
            .prop_flat_map(|rows| {
                let mut entries: Vec<(usize, u32, u32, bool)> = Vec::new();
                for (i, (wm, w, with_reeval, reeval_wm)) in rows.into_iter().enumerate() {
                    entries.push((i, wm, w, false));
                    if with_reeval {
                        entries.push((i, reeval_wm, w, true));
                    }
                }
                (Just(entries.clone()), Just(entries).prop_shuffle())
            }),
    ) {
        let to_details = |items: Vec<(usize, u32, u32, bool)>| {
            GradeDetails::from(GradeDetailsData {
                semester_id: "AP2026".into(),
                course_id: "CSE1001".into(),
                class_number: "AP202601".into(),
                class_course_type: "ETH".into(),
                grand_total: "80".into(),
                grade_ranges: Vec::new(),
                marks: items
                    .into_iter()
                    .map(|(i, wm_tenths, w_tenths, reeval)| GradeDetailMark {
                        serial: i.to_string(),
                        mark_title: if reeval {
                            format!("ETH • CAT-{i:02} Re-Evaluation")
                        } else {
                            format!("ETH • CAT-{i:02}")
                        },
                        max_mark: "50".into(),
                        weightage: format!("{:.1}", f64::from(w_tenths) / 10.0),
                        status: "Present".into(),
                        scored_mark: "40".into(),
                        weightage_mark: format!("{:.1}", f64::from(wm_tenths) / 10.0),
                    })
                    .collect(),
                update_time: 1,
            })
        };

        let d1 = to_details(forward.clone());
        let d2 = to_details(permuted);
        prop_assert_eq!(d1.sections.len(), 1);
        prop_assert_eq!(d2.sections.len(), 1);
        let t1 = &d1.sections[0].total;
        let t2 = &d2.sections[0].total;
        prop_assert_eq!(t1, t2);
        prop_assert!(!t1.contains("NaN") && !t1.contains("inf"));

        // Expected total: per assessment index, max of original & re-eval weightage_mark and weightage.
        let mut best: BTreeMap<usize, (f64, f64)> = BTreeMap::new();
        for (i, wm_tenths, w_tenths, _) in forward {
            let wm = format!("{:.1}", f64::from(wm_tenths) / 10.0)
                .parse::<f64>()
                .unwrap();
            let w = format!("{:.1}", f64::from(w_tenths) / 10.0)
                .parse::<f64>()
                .unwrap();
            let entry = best.entry(i).or_insert((0.0, 0.0));
            entry.0 = entry.0.max(wm);
            entry.1 = entry.1.max(w);
        }
        let (gained, possible) = best
            .values()
            .fold((0.0, 0.0), |(g, p), (gm, pm)| (g + gm, p + pm));
        if gained == 0.0 {
            prop_assert!(t1.is_empty(), "expected empty total when gained == 0, got {t1:?}");
        } else if possible > 0.0 {
            prop_assert!(t1.contains(" / "), "expected 'gained / possible', got {t1:?}");
        } else {
            prop_assert!(!t1.is_empty() && !t1.contains(" / "), "got {t1:?}");
        }
    }
}
