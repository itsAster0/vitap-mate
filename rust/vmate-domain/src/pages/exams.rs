//! Exam schedule: each exam (CAT-I, CAT-II, FAT) with its papers dated,
//! timed and sorted, and the papers the timetable shows on their days.

use std::collections::HashSet;

use vtop_proto::types::{ExamScheduleData, ExamScheduleRecord};

use crate::pages::calendar::exam_name;
use crate::pages::records::{self, ClassKind, ExamPaper, TimetableDay};

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Exams {
    pub semester_id: String,
    /// Unix seconds.
    pub updated_at: i64,
    /// The exam that happens first, first: by its first paper's day and
    /// start; exams not dated yet last, CAT-I, CAT-II, ..., FAT among them.
    /// Only exams with papers.
    pub groups: Vec<ExamGroup>,
    /// The group to open on: the first with a paper to come or not dated
    /// yet, else the last with dates (as of now in India).
    pub opens: i32,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ExamGroup {
    /// "CAT-I", "FAT".
    pub name: String,
    /// By day and start; papers without a date last.
    pub papers: Vec<ScheduledPaper>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ScheduledPaper {
    /// `<code>.theory` or `<code>.lab` (as `AttendanceCourse::key`), unique
    /// in its group.
    pub key: String,
    pub code: String,
    pub name: String,
    pub kind: ClassKind,
    /// VTOP's "ETH", "TH", "ELA", ...
    pub course_type: String,
    pub slot: String,
    /// Days since 1970-01-01; none until VTOP dates it.
    pub day: Option<i32>,
    /// Minutes since midnight.
    pub start: Option<i32>,
    pub end: Option<i32>,
    pub reporting: Option<i32>,
    /// "FN" / "AN"; none when VTOP gives none (blank or "-"), as for the rest.
    pub session: Option<String>,
    pub venue: Option<String>,
    /// "R6 · C6" for VTOP's "R6C6", else as given.
    pub seat: Option<String>,
    pub seat_no: Option<String>,
}

/// Puts each dated paper of `data` on its day in `days`, by start.
pub fn fill_papers(days: &mut [TimetableDay], data: Option<ExamScheduleData>) {
    let Some(data) = data else {
        return;
    };
    for group in Exams::new(data, (0, 0)).groups {
        for paper in group.papers {
            let Some(day) = paper.day else {
                continue;
            };
            if let Some(target) = days.iter_mut().find(|d| d.day == day) {
                target.papers.push(ExamPaper {
                    name: group.name.clone(),
                    course: paper.name,
                    day,
                    start: paper.start,
                });
            }
        }
    }
    for day in days {
        day.papers
            .sort_by_key(|paper| paper.start.unwrap_or(i32::MAX));
    }
}

impl Exams {
    /// `now`: days since 1970-01-01 and minutes since midnight, in India.
    pub fn new(data: ExamScheduleData, now: (i32, i32)) -> Self {
        let mut groups: Vec<ExamGroup> = data
            .exams
            .into_iter()
            .filter(|group| !group.records.is_empty())
            .map(|group| {
                let mut keys = HashSet::new();
                let mut papers: Vec<ScheduledPaper> = group
                    .records
                    .iter()
                    .map(|record| {
                        let mut paper = ScheduledPaper::from(record);
                        // Two rows of one code and kind would share a key.
                        if !keys.insert(paper.key.clone()) {
                            paper.key = format!("{}.{}", paper.key, paper.slot);
                        }
                        paper
                    })
                    .collect();
                papers.sort_by_key(|paper| {
                    (
                        paper.day.unwrap_or(i32::MAX),
                        paper.start.unwrap_or(i32::MAX),
                    )
                });
                ExamGroup {
                    name: exam_name(&group.exam_type),
                    papers,
                }
            })
            .collect();
        // VTOP lists the FAT before the CAT in some semesters (freshers').
        groups.sort_by_key(|group| {
            let first = group.papers.first().filter(|paper| paper.day.is_some());
            (
                first.and_then(|paper| paper.day).unwrap_or(i32::MAX),
                first.and_then(|paper| paper.start).unwrap_or(i32::MAX),
                rank(&group.name),
            )
        });
        let opens = opens(&groups, now);
        Self {
            semester_id: data.semester_id,
            updated_at: data.update_time as i64,
            groups,
            opens,
        }
    }
}

/// CAT (a semester's only one) or CAT-I, CAT-II, ... first, then FAT, then
/// anything else.
fn rank(name: &str) -> i32 {
    if name == "CAT" {
        return 1;
    }
    match name.strip_prefix("CAT-") {
        Some(roman) => ["I", "II", "III", "IV"]
            .iter()
            .position(|r| *r == roman)
            .map_or(5, |i| i as i32 + 1),
        None if name.contains("FAT") => 10,
        None => 20,
    }
}

impl ScheduledPaper {
    /// Written already at `(today, minute)` in India: its day is past, or today's start has gone.
    /// Not dated yet: still to come.
    pub fn done(&self, (today, minute): (i32, i32)) -> bool {
        self.day.is_some_and(|day| {
            // Without a time a paper lasts the day.
            day < today || (day == today && self.start.unwrap_or(23 * 60 + 59) <= minute)
        })
    }
}

/// Whether `paper` is written already at unix ms `at_ms` (read in India).
#[cfg_attr(feature = "uniffi", uniffi::export)]
pub fn exam_paper_done(paper: ScheduledPaper, at_ms: i64) -> bool {
    paper.done(records::ist_at(at_ms))
}

fn opens(groups: &[ExamGroup], now: (i32, i32)) -> i32 {
    groups
        .iter()
        .position(|group| group.papers.iter().any(|paper| !paper.done(now)))
        .or_else(|| {
            groups
                .iter()
                .rposition(|group| group.papers.iter().any(|paper| paper.day.is_some()))
        })
        .unwrap_or(0) as i32
}

impl From<&ExamScheduleRecord> for ScheduledPaper {
    fn from(record: &ExamScheduleRecord) -> Self {
        let course_type = record.course_type.trim().to_string();
        let lower = course_type.to_lowercase();
        let lab = matches!(lower.as_str(), "ela" | "lo") || lower.contains("lab");
        let code = record.course_code.trim().to_string();
        let (start, end) = record
            .exam_time
            .split_once('-')
            .map_or((None, None), |(start, end)| {
                (records::minutes(start), records::minutes(end))
            });
        Self {
            key: format!("{code}.{}", if lab { "lab" } else { "theory" }),
            name: record.course_name.trim().to_string(),
            kind: if lab {
                ClassKind::Lab
            } else {
                ClassKind::Theory
            },
            slot: value(&record.slot).unwrap_or_default(),
            day: records::history_day(&record.exam_date),
            start: start.or_else(|| records::minutes(&record.exam_time)),
            end,
            reporting: records::minutes(&record.reporting_time),
            session: value(&record.exam_session),
            venue: value(&record.venue),
            seat: value(&record.seat_location).map(|raw| seat(&raw)),
            seat_no: value(&record.seat_no),
            course_type,
            code,
        }
    }
}

/// VTOP's cell; none when blank or "-".
fn value(raw: &str) -> Option<String> {
    let raw = raw.trim();
    (!raw.is_empty() && raw != "-").then(|| raw.to_string())
}

/// "R6C6" → "R6 · C6"; anything else as given.
fn seat(raw: &str) -> String {
    let upper = raw.to_ascii_uppercase();
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    match upper
        .strip_prefix('R')
        .and_then(|rest| rest.split_once('C'))
    {
        Some((row, column)) if digits(row) && digits(column) => format!("R{row} · C{column}"),
        _ => raw.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use vtop_proto::types::PerExamScheduleRecord;

    use super::*;

    fn record(code: &str, kind: &str, date: &str, time: &str) -> ExamScheduleRecord {
        ExamScheduleRecord {
            serial: "1".into(),
            slot: "A1+TA1".into(),
            course_name: format!("{code} name"),
            course_code: code.into(),
            course_type: kind.into(),
            course_id: "AP1".into(),
            exam_date: date.into(),
            exam_session: "FN".into(),
            reporting_time: "09:15 AM".into(),
            exam_time: time.into(),
            venue: "AB1-101".into(),
            seat_location: "R6C6".into(),
            seat_no: "14".into(),
        }
    }

    fn data(groups: Vec<(&str, Vec<ExamScheduleRecord>)>) -> ExamScheduleData {
        ExamScheduleData {
            exams: groups
                .into_iter()
                .map(|(exam_type, records)| PerExamScheduleRecord {
                    exam_type: exam_type.into(),
                    records,
                })
                .collect(),
            semester_id: "AP1".into(),
            update_time: 1_000,
        }
    }

    fn day(date: &str) -> i32 {
        records::epoch_day(date).unwrap()
    }

    #[test]
    fn papers_are_dated_timed_and_sorted() {
        let exams = Exams::new(
            data(vec![
                ("FAT", vec![record("CSE2001", "ETH", "-", "-")]),
                (
                    "CAT2",
                    vec![
                        record("MAT1001", "TH", "11-Aug-2026", "02:00 PM - 03:30 PM"),
                        record("CSE2001", "ETH", "10-Aug-2026", "09:30 AM - 11:00 AM"),
                        record("CSE2001", "ELA", "-", "-"),
                    ],
                ),
                ("CAT1", vec![record("X", "TH", "01-Jul-2026", "")]),
                ("Mid", vec![]),
            ]),
            (day("2026-08-01"), 0),
        );
        let names: Vec<_> = exams.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["CAT-I", "CAT-II", "FAT"]);
        let cat2 = &exams.groups[1].papers;
        let keys: Vec<_> = cat2.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["CSE2001.theory", "MAT1001.theory", "CSE2001.lab"]);
        let first = &cat2[0];
        assert_eq!(first.day, Some(day("2026-08-10")));
        assert_eq!(
            (first.start, first.end, first.reporting),
            (Some(570), Some(660), Some(555))
        );
        assert_eq!(
            (first.seat.as_deref(), first.session.as_deref()),
            (Some("R6 · C6"), Some("FN"))
        );
        assert_eq!(cat2[2].kind, ClassKind::Lab);
        let undated = &exams.groups[2].papers[0];
        assert_eq!(
            (undated.day, undated.start, undated.venue.as_deref()),
            (None, None, Some("AB1-101"))
        );
        // CAT-I is over; CAT-II is still to come.
        assert_eq!(exams.opens, 1);
    }

    #[test]
    fn opens_on_the_next_exam_else_the_last_dated() {
        let schedule = || {
            data(vec![
                (
                    "CAT1",
                    vec![record("A", "TH", "10-Aug-2026", "09:30 AM - 11:00 AM")],
                ),
                ("CAT2", vec![record("A", "TH", "10-Sep-2026", "")]),
            ])
        };
        // Today, before the paper starts.
        assert_eq!(Exams::new(schedule(), (day("2026-08-10"), 9 * 60)).opens, 0);
        assert_eq!(
            Exams::new(schedule(), (day("2026-08-10"), 12 * 60)).opens,
            1
        );
        // Untimed papers last the day.
        assert_eq!(
            Exams::new(schedule(), (day("2026-09-10"), 20 * 60)).opens,
            1
        );
        assert_eq!(Exams::new(schedule(), (day("2026-09-11"), 0)).opens, 1);
        assert_eq!(Exams::new(data(vec![]), (0, 0)).opens, 0);
    }

    #[test]
    fn a_paper_is_done_once_its_start_passes_in_india() {
        let paper = |date: &str, time: &str| ScheduledPaper::from(&record("A", "TH", date, time));
        let timed = paper("10-Aug-2026", "09:30 AM - 11:00 AM");
        let untimed = paper("10-Aug-2026", "");
        let undated = paper("-", "-");
        // Unix ms at `minute` on 2026-08-10 in India (UTC+05:30).
        let at = |days: i32, minute: i64| {
            (i64::from(day("2026-08-10") + days) * 86_400 + minute * 60 - 19_800) * 1000
        };
        for (paper, at_ms, done) in [
            (&timed, at(-1, 23 * 60), false),
            (&timed, at(0, 9 * 60 + 29), false),
            (&timed, at(0, 9 * 60 + 30), true),
            (&timed, at(1, 0), true),
            (&untimed, at(0, 23 * 60 + 58), false),
            (&untimed, at(0, 23 * 60 + 59), true),
            // 00:10 the next day in India is still the 10th in UTC.
            (&untimed, at(1, 10), true),
            (&undated, at(400, 0), false),
        ] {
            assert_eq!(
                exam_paper_done(paper.clone(), at_ms),
                done,
                "{:?} {:?} at {at_ms}",
                paper.day,
                paper.start
            );
        }
    }

    /// Fall 2024-25 (freshers'): one CAT, which VTOP lists after the FAT.
    #[test]
    fn exams_in_date_order() {
        let exams = Exams::new(
            data(vec![
                (
                    "FAT",
                    vec![
                        record("ECE1005", "ETH", "06-Jan-2025", "10:00 AM - 01:00 PM"),
                        record("CHY1008", "ETH", "03-Jan-2025", "10:00 AM - 01:00 PM"),
                    ],
                ),
                (
                    "CAT",
                    vec![
                        record("ENG1006", "ETH", "15-Nov-2024", "02:00 PM - 03:30 PM"),
                        record("STS0101", "TH", "15-Nov-2024", "10:00 AM - 11:00 AM"),
                        record("CHY1008", "ETH", "11-Nov-2024", "10:00 AM - 11:30 AM"),
                    ],
                ),
            ]),
            (day("2026-11-17"), 0),
        );
        let names: Vec<_> = exams.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["CAT", "FAT"]);
        let cat: Vec<_> = exams.groups[0]
            .papers
            .iter()
            .map(|p| p.code.as_str())
            .collect();
        assert_eq!(cat, ["CHY1008", "STS0101", "ENG1006"]);
        assert_eq!(exams.groups[1].papers[0].code, "CHY1008");
        // All over: opens on the last, the FAT.
        assert_eq!(exams.opens, 1);

        // Dated exams by date, whatever their names; undated ones last, CATs first.
        let exams = Exams::new(
            data(vec![
                ("FAT", vec![record("A", "TH", "-", "-")]),
                ("CAT2", vec![record("A", "TH", "-", "-")]),
                (
                    "CAT1",
                    vec![record("A", "TH", "10-Aug-2026", "02:00 PM - 03:30 PM")],
                ),
                (
                    "Mid-Term",
                    vec![record("A", "TH", "10-Aug-2026", "09:30 AM - 11:00 AM")],
                ),
            ]),
            (0, 0),
        );
        let names: Vec<_> = exams.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Mid-Term", "CAT-I", "CAT-II", "FAT"]);
    }

    #[test]
    fn seats_and_dashes() {
        assert_eq!(seat("r12c3"), "R12 · C3");
        assert_eq!(seat("Row 2"), "Row 2");
        assert_eq!(seat("RC"), "RC");
        assert_eq!(value(" - "), None);
        assert_eq!(value("  "), None);
        assert_eq!(value(" AB1-101 ").as_deref(), Some("AB1-101"));
        assert_eq!(rank("CAT-III"), 3);
        assert!(rank("FAT") < rank("Lab"));
        assert!(rank("CAT") < rank("FAT"));
    }

    #[test]
    fn dated_papers_land_on_their_days() {
        let mut days: Vec<TimetableDay> = (day("2026-08-10")..day("2026-08-12"))
            .map(|d| TimetableDay {
                day: d,
                classes: Vec::new(),
                mark: None,
                title: None,
                holds_theory: true,
                last_class_day: false,
                papers: Vec::new(),
                class_days_left: 0,
                upcoming_exam: None,
            })
            .collect();
        fill_papers(
            &mut days,
            Some(data(vec![(
                "CAT1",
                vec![
                    record("B", "TH", "10-Aug-2026", "02:00 PM - 03:30 PM"),
                    record("A", "TH", "10-Aug-2026", "09:30 AM - 11:00 AM"),
                    record("C", "TH", "-", "-"),
                    record("D", "TH", "20-Aug-2026", "09:30 AM - 11:00 AM"),
                ],
            )])),
        );
        let first: Vec<_> = days[0]
            .papers
            .iter()
            .map(|p| (p.name.as_str(), p.course.as_str(), p.start))
            .collect();
        assert_eq!(
            first,
            [
                ("CAT-I", "A name", Some(570)),
                ("CAT-I", "B name", Some(840))
            ]
        );
        assert!(days[1].papers.is_empty());
    }
}
