use super::*;

fn mark(
    title: &str,
    max: &str,
    weightage: &str,
    status: &str,
    scored: &str,
    weighted: &str,
) -> MarksRecordEach {
    MarksRecordEach {
        serial: String::new(),
        markstitle: title.into(),
        maxmarks: max.into(),
        weightage: weightage.into(),
        status: status.into(),
        scoredmark: scored.into(),
        weightagemark: weighted.into(),
        remark: String::new(),
    }
}

fn record(code: &str, kind: &str, marks: Vec<MarksRecordEach>) -> MarksRecord {
    MarksRecord {
        serial: "1".into(),
        coursecode: code.into(),
        coursetitle: "Analysis of Algorithms".into(),
        coursetype: kind.into(),
        faculity: "BILEESH P BABU".into(),
        slot: "A2+TA2".into(),
        marks,
    }
}

fn data(records: Vec<MarksRecord>) -> MarksData {
    MarksData {
        records,
        semester_id: "AP1".into(),
        update_time: 1_000,
    }
}

#[test]
fn courses_are_keyed_like_attendance_with_totals_so_far() {
    let marks = Marks::new(
        data(vec![
            record(
                "SWE2009",
                "Embedded Theory",
                vec![
                    mark("CAT1", "50", "15", "Present", "43.0", "12.9"),
                    mark("CAT2", "50", "15", "Present", "48.0", "14.4"),
                    mark("QUIZ1", "10", "10", "Present", "10.0", "10"),
                ],
            ),
            record("SWE2009", "Embedded Lab", vec![]),
            record("SWE2009", "Embedded Project", vec![]),
            record("CSE4007", "Lab Only", vec![]),
        ]),
        &HashMap::new(),
    );
    let keys: Vec<_> = marks.courses.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "SWE2009.theory",
            "SWE2009.lab",
            "SWE2009.project",
            "CSE4007.lab"
        ]
    );
    assert_eq!(marks.courses[2].kind, ClassKind::Lab);
    let theory = &marks.courses[0];
    assert_eq!((theory.weighted, theory.max_weighted), (37.3, 40.0));
    assert_eq!(theory.band, ScoreBand::Strong);
    assert_eq!(theory.faculty, "Bileesh P Babu");
    assert_eq!(theory.assessments[0].percent, Some(86.0));
    // Nothing assessed yet.
    let lab = &marks.courses[1];
    assert_eq!(
        (lab.percent, lab.band, lab.latest),
        (None, ScoreBand::NotPosted, None)
    );
}

#[test]
fn unposted_and_absent_marks() {
    let course = MarksCourse::new(
        record(
            "MAT1001",
            "Theory Only",
            vec![
                mark("CAT1", "50", "15", "Absent", "", ""),
                mark("CAT2", "50", "15", "", "", ""),
                mark("Quiz", "10", "0", "Present", "8", ""),
            ],
        ),
        &HashMap::new(),
    );
    let [absent, unposted, unweighted] = &course.assessments[..] else {
        panic!("three assessments");
    };
    assert_eq!(
        (
            absent.band,
            absent.scored,
            absent.weighted,
            absent.reported_weighted
        ),
        (ScoreBand::Absent, None, None, None)
    );
    assert_eq!(
        (unposted.band, unposted.scored, unposted.reported_weighted),
        (ScoreBand::NotPosted, None, None)
    );
    assert_eq!(
        (
            unweighted.weightage,
            unweighted.weighted,
            unweighted.reported_weighted,
            unweighted.percent
        ),
        (None, None, None, Some(80.0))
    );
    // The absence counts against the total; the unposted CAT does not.
    assert_eq!(
        (course.weighted, course.max_weighted, course.band),
        (0.0, 15.0, ScoreBand::Low)
    );
    assert_eq!(course.latest, Some(2));
}

#[test]
fn a_reevaluation_counts_once_the_better_mark() {
    let course = MarksCourse::new(
        record(
            "X",
            "Theory Only",
            vec![
                mark("CAT1", "50", "15", "Present", "20", "6"),
                mark("CAT1 Re-Evaluation", "50", "15", "Present", "30", "9"),
                mark("Quiz", "10", "10", "Present", "5", ""),
            ],
        ),
        &HashMap::new(),
    );
    assert!(course.assessments[1].reevaluation && !course.assessments[0].reevaluation);
    // VTOP's weighted mark is blank for the quiz: worked out, while reported_weighted stays None.
    assert_eq!(course.assessments[0].reported_weighted, Some(6.0));
    assert_eq!(course.assessments[2].weighted, Some(5.0));
    assert_eq!(course.assessments[2].reported_weighted, None);
    assert_eq!((course.weighted, course.max_weighted), (14.0, 25.0));
    assert!(!is_reevaluation("Prerevaluation") && is_reevaluation("re evaluation CAT2"));
    assert!(is_reevaluation("Report Re-Evaluation"));
    assert_eq!(normalized(&strip_reevaluation("CAT2 reevaluation")), "cat2");
}

#[test]
fn the_latest_is_the_last_seen_posted() {
    let marks = data(vec![record(
        "X",
        "Theory Only",
        vec![
            mark("CAT1", "50", "15", "Present", "40", "12"),
            mark("QUIZ1", "10", "10", "Present", "8", "8"),
        ],
    )]);
    let mut seen = HashMap::new();
    assert!(note_posted(&marks, &mut seen));
    assert!(!note_posted(&marks, &mut seen), "seen already");
    // One fetch saw both: the last in order.
    assert_eq!(Marks::new(marks.clone(), &seen).courses[0].latest, Some(1));
    seen.insert("X.theory/CAT1".into(), 2_000);
    let course = &Marks::new(marks, &seen).courses[0];
    assert_eq!(course.latest, Some(0));
    assert_eq!(course.assessments[0].posted_at, Some(2_000));
}

#[test]
fn a_remark_repeating_the_score_is_dropped() {
    let mut repeated = mark("CAT1", "50", "15", "Present", "35.0", "10.5");
    repeated.remark = "35".into();
    assert_eq!(Assessment::from(&repeated).remark, None);
    repeated.remark = "  ".into();
    assert_eq!(Assessment::from(&repeated).remark, None);
    repeated.remark = "Good".into();
    assert_eq!(Assessment::from(&repeated).remark.as_deref(), Some("Good"));
}

#[test]
fn round2_avoids_overflow_on_huge_finite_values() {
    assert_eq!(round2(12.345), 12.35);
    assert_eq!(round2(f64::NAN), 0.0);
    assert_eq!(round2(f64::INFINITY), 0.0);
    assert_eq!(round2(f64::NEG_INFINITY), 0.0);

    let huge = 1e307;
    assert!(round2(huge).is_finite());
    assert_eq!(round2(huge), huge);
    assert!(round2(-huge).is_finite());
    assert_eq!(round2(-huge), -huge);
}
