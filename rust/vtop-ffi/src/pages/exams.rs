//! Exam schedule: each exam (CAT-I, CAT-II, FAT) with its papers dated,
//! timed and sorted, and the papers the timetable shows on their days. Port
//! of the Flutter app's `lib/features/exams/` (`exam_time.dart`,
//! `exam_schedule_page.dart`).

use std::collections::HashSet;

use tracing::info;
use vtop_core::types::{ExamScheduleData, ExamScheduleRecord};

use crate::page_watch::PageId;
use crate::pages::calendar::exam_name;
use crate::pages::records::{self, ExamPaper, TimetableDay};
use crate::{ClassKind, Core, CoreError, traced, traced_sync};

pub(crate) const EXAMS: &str = vtop_core::spec::EXAM_SCHEDULE.file;

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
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

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ExamGroup {
    /// "CAT-I", "FAT".
    pub name: String,
    /// By day and start; papers without a date last.
    pub papers: Vec<ScheduledPaper>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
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

#[uniffi::export]
impl Core {
    /// `semester_id`'s cached exam schedule (empty: the selected semester's).
    pub fn cached_exams(&self, flow: String, semester_id: String) -> Option<Exams> {
        traced_sync("cached_exams", &flow, || {
            Ok(self
                .read_page_in::<ExamScheduleData>(&semester_id, EXAMS)
                .map(|data| logged(Exams::new(data, self.ist_now()))))
        })
        .ok()
        .flatten()
    }

    /// Fetches `semester_id`'s exam schedule (empty: the selected
    /// semester's) and caches it; the timetable's days read their papers
    /// from the selected one's copy.
    pub async fn fetch_exams(&self, flow: String, semester_id: String) -> Result<Exams, CoreError> {
        traced("fetch_exams", &flow, async {
            let data = self
                .fetch_in(PageId::Exams, &vtop_core::spec::EXAM_SCHEDULE, &semester_id)
                .await?;
            Ok(logged(Exams::new(data, self.ist_now())))
        })
        .await
    }
}

fn logged(exams: Exams) -> Exams {
    info!(
        groups = exams.groups.len(),
        papers = exams
            .groups
            .iter()
            .map(|group| group.papers.len())
            .sum::<usize>(),
        opens = exams.opens,
        "exams"
    );
    exams
}

/// Puts each dated paper of `data` on its day in `days`, by start.
pub(crate) fn fill_papers(days: &mut [TimetableDay], data: Option<ExamScheduleData>) {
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
    fn new(data: ExamScheduleData, now: (i32, i32)) -> Self {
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
    fn done(&self, (today, minute): (i32, i32)) -> bool {
        self.day.is_some_and(|day| {
            // Without a time a paper lasts the day, as in the Flutter app.
            day < today || (day == today && self.start.unwrap_or(23 * 60 + 59) <= minute)
        })
    }
}

/// Whether `paper` is written already at unix ms `at_ms` (read in India).
#[uniffi::export]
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
mod tests;
