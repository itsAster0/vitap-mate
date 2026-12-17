//! Comparing two copies of a page: one [`Draft`] per thing that changed, plus the
//! pure change inbox types (`Change`, `ChangeKind`, `ChangeDelta`, `NotificationBatch`,
//! `ChangeStore`) and pure priming, deduplication and trimming logic.
//!
//! Each diff ignores what VTOP jitters on (spacing, letter case, "15" vs "15.0", "-" for
//! blank) and a table that comes back empty (VTOP failing or between semesters), so the inbox
//! only says what really changed. Where it knows both sides it fills [`ChangeDelta`], so the
//! app draws "78% → 73%" without reading the body.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use vtop_proto::spec;
use vtop_proto::types::{
    AcademicCalendarData, AttendanceData, CoursePageDetail, ExamScheduleData, ExamScheduleRecord,
    FullAttendanceData, GeneralOutingData, GradeViewData, MarksData, MarksRecordEach,
    TimetableData, TimetableSlot, WeekendOutingData,
};

use crate::grades_plan::grade_points;
use crate::outing::time::format_day;
use crate::records::{
    Attendance, AttendanceCourse, ClassKind, THRESHOLD, course_key, epoch_day, history_day,
};

const ATTENDANCE: &str = spec::ATTENDANCE.file;
const ATTENDANCE_DETAIL: &str = spec::FULL_ATTENDANCE.file;
const MARKS: &str = spec::MARKS.file;
const TIMETABLE: &str = spec::TIMETABLE.file;
const EXAMS: &str = spec::EXAM_SCHEDULE.file;
const GRADES: &str = spec::GRADES.file;
const CALENDAR: &str = spec::ACADEMIC_CALENDAR.file;
const GENERAL: &str = spec::GENERAL_OUTING.file;
const WEEKEND: &str = spec::WEEKEND_OUTING.file;
const VACATION: &str = spec::VACATION_OUTING.file;
/// A course's lecture plans (`<class>.json`), where its files are listed.
const PLANS: &str = spec::COURSE_PAGE_DETAIL.file;

/// The semester as `changes.json` spells it for pages kept outside one (outings).
pub const NO_SEMESTER: &str = "-";
/// The same change again within this window is one change.
pub const DEDUPE_MS: i64 = 10 * 60 * 1000;
/// A cap on count besides the app's byte cap.
pub const KEEP: usize = 1000;
/// First-run background notification window when no watermark has been saved yet (24 hours).
pub const FIRST_NOTIFY_WINDOW_MS: i64 = 86_400_000;
/// The title-is-the-subject format of [`Change`].
pub const FORMAT: u8 = 1;
/// An exam moved or dropped this many days ahead (or fewer) is urgent.
pub const EXAM_SOON_DAYS: i32 = 7;

/// What a change is about, for the inbox and the per-kind notification switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ChangeKind {
    Attendance,
    Marks,
    Timetable,
    Exams,
    Grades,
    Outing,
    Files,
    Calendar,
}

pub fn kind_name(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Attendance => "attendance",
        ChangeKind::Marks => "marks",
        ChangeKind::Timetable => "timetable",
        ChangeKind::Exams => "exams",
        ChangeKind::Grades => "grades",
        ChangeKind::Outing => "outing",
        ChangeKind::Files => "files",
        ChangeKind::Calendar => "calendar",
    }
}

/// How a [`ChangeDelta`] reads to the student.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ChangeTone {
    Neutral,
    /// Good news: attendance up, a mark posted, an outing approved.
    Positive,
    /// Worth a look: attendance down but safe, a room or exam moved.
    Warning,
    /// Bad news: below 75%, a failing grade, an outing rejected.
    Danger,
}

/// The values a change moved between ("78%" → "73%"), so the inbox draws them without
/// reading [`Change::body`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ChangeDelta {
    /// What it was; none when the value is new (a mark posted, an exam scheduled).
    #[serde(default)]
    pub before: Option<String>,
    pub after: String,
    /// Which value it is or what the move means: "CAT-2", "FAT", "Below 75%".
    #[serde(default)]
    pub label: Option<String>,
    pub tone: ChangeTone,
}

/// One change, for the inbox and notifications.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Change {
    pub id: String,
    pub kind: ChangeKind,
    /// When it was found (ms since 1970).
    pub at_ms: i64,
    /// What it is about: "Digital Image Processing (Theory)", "General outing".
    pub title: String,
    /// What happened: "Attendance posted · 2 classes present, now 84%".
    pub body: String,
    /// The attendance course it is about ("CSE4007.theory"), for opening it.
    pub course_key: Option<String>,
    /// The semester its page is kept under; none for outings, kept outside any.
    #[serde(with = "stored_semester")]
    pub semester: Option<String>,
    /// Bad news the student should act on (below 75%, an outing rejected).
    #[serde(default)]
    pub urgent: bool,
    /// The values it moved between; none for changes recorded before deltas, or without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<ChangeDelta>,
}

/// How [`Change::semester`] is kept: older apps read a string, [`NO_SEMESTER`] for none.
mod stored_semester {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::NO_SEMESTER;

    pub(super) fn serialize<S: Serializer>(
        semester: &Option<String>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        s.serialize_str(semester.as_deref().unwrap_or(NO_SEMESTER))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
        let semester = String::deserialize(d)?;
        Ok(Some(semester).filter(|s| !s.is_empty() && s != NO_SEMESTER))
    }
}

/// Changes selected for background notification and the watermark to persist once posted.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct NotificationBatch {
    pub changes: Vec<Change>,
    pub watermark_ms: i64,
}

/// A change before it has an id and a time.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub kind: ChangeKind,
    pub title: String,
    pub body: String,
    pub course_key: Option<String>,
    pub urgent: bool,
    pub delta: Option<ChangeDelta>,
}

impl Draft {
    fn delta(
        mut self,
        before: Option<String>,
        after: impl Into<String>,
        label: Option<String>,
        tone: ChangeTone,
    ) -> Self {
        self.delta = Some(ChangeDelta {
            before,
            after: after.into(),
            label,
            tone,
        });
        self
    }

    fn urgent_if(mut self, urgent: bool) -> Self {
        self.urgent = urgent;
        self
    }
}

/// `subject` as the title; `what` and `detail` joined as the body.
pub fn draft(
    kind: ChangeKind,
    subject: &str,
    what: &str,
    detail: &str,
    course_key: Option<String>,
) -> Draft {
    let body = if detail.is_empty() {
        what.to_string()
    } else {
        format!("{what} · {detail}")
    };
    Draft {
        kind,
        title: subject.trim().to_string(),
        body,
        course_key,
        urgent: false,
        delta: None,
    }
}

/// What [`detect`] needs besides the two copies.
#[derive(Debug, Default)]
pub struct Context {
    /// Course code → name, from the semester's attendance, timetable, marks and exams.
    pub names: BTreeMap<String, String>,
    /// Today in India, days since 1970-01-01.
    pub today: i32,
}

impl Context {
    /// `name` when VTOP gave one (not just the code again), else the course's name from
    /// another page, else `code`.
    fn name(&self, name: &str, code: &str) -> String {
        let (name, code) = (squash(name), code.trim());
        if !name.is_empty() && !name.eq_ignore_ascii_case(code) {
            return name;
        }
        self.names
            .get(code)
            .or_else(|| self.names.get(&code.to_uppercase()))
            .map(|n| squash(n))
            .unwrap_or_else(|| code.to_string())
    }
}

/// Persisted change inbox state (`changes.json`).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeStore {
    /// Newest first.
    pub changes: Vec<Change>,
    /// Changes found after this were not seen yet.
    pub seen_ms: i64,
    /// Per kind, when its page was last opened: its changes up to then count as seen.
    #[serde(default)]
    pub seen_kinds: BTreeMap<ChangeKind, i64>,
    /// Background sync notification watermark (epoch ms); None on first run (24 h lookback).
    #[serde(default)]
    pub notified_ms: Option<i64>,
    /// The pick the primed set is for.
    pub semester: Option<String>,
    /// `<semester>/<file>` written since the pick changed: only these are compared.
    pub primed: BTreeSet<String>,
    /// [`FORMAT`] once the changes read "subject" / "what · detail"; older ones are converted.
    #[serde(default)]
    pub format: u8,
}

impl ChangeStore {
    pub fn unseen_count(&self) -> u32 {
        let unseen = self.changes.iter().filter(|c| self.unseen(c)).count();
        u32::try_from(unseen).unwrap_or(u32::MAX)
    }

    pub fn unseen(&self, change: &Change) -> bool {
        let kind = self.seen_kinds.get(&change.kind).copied().unwrap_or(0);
        change.at_ms > self.seen_ms.max(kind)
    }

    pub fn select_notifications(
        &self,
        now_ms: i64,
        notify_off: &[ChangeKind],
    ) -> NotificationBatch {
        let since = self
            .notified_ms
            .unwrap_or(now_ms.saturating_sub(FIRST_NOTIFY_WINDOW_MS));
        let changes = self
            .changes
            .iter()
            .filter(|c| c.at_ms > since && !notify_off.contains(&c.kind))
            .cloned()
            .collect();
        NotificationBatch {
            changes,
            watermark_ms: now_ms,
        }
    }
}

/// Whether `page` (a file in a semester's pages, or an outing file) is compared.
pub fn compared(page: &str) -> bool {
    matches!(
        page,
        ATTENDANCE | MARKS | TIMETABLE | EXAMS | GRADES | CALENDAR | GENERAL | WEEKEND | VACATION
    ) || page.starts_with(&format!("{ATTENDANCE_DETAIL}/"))
        || page.starts_with(&format!("{PLANS}/"))
}

/// Marks `semester/page` as written; a new pick starts over. Whether it was primed before (so
/// its old copy is worth comparing).
pub fn prime(
    store: &mut ChangeStore,
    picked: Option<&str>,
    semester: Option<&str>,
    page: &str,
) -> bool {
    if store.semester.as_deref() != picked {
        store.semester = picked.map(str::to_string);
        store.primed.clear();
    }
    let semester = semester.unwrap_or(NO_SEMESTER);
    !store.primed.insert(format!("{semester}/{page}"))
}

/// Adds `drafts` newest first; how many were added. A draft that repeats one found within
/// [`DEDUPE_MS`], or earlier in the same batch, is skipped, spacing aside. A change that moves
/// on from one moments ago (78% → 76%, then 76% → 73%) stays its own: each body says what that
/// sync brought, which one merged change would lose.
pub fn add(
    store: &mut ChangeStore,
    drafts: Vec<Draft>,
    semester: Option<&str>,
    at_ms: i64,
) -> usize {
    let recent = |c: &&Change| at_ms >= c.at_ms && at_ms.saturating_sub(c.at_ms) < DEDUPE_MS;
    let mut fresh: Vec<Change> = Vec::new();
    for (n, d) in drafts.into_iter().enumerate() {
        let repeat = fresh
            .iter()
            .chain(store.changes.iter().take_while(recent))
            .any(|c| repeats(c, &d));
        if repeat {
            continue;
        }
        fresh.push(Change {
            id: format!("{at_ms}-{n}"),
            kind: d.kind,
            at_ms,
            title: d.title,
            body: d.body,
            course_key: d.course_key,
            semester: semester.map(str::to_string),
            urgent: d.urgent,
            delta: d.delta,
        });
    }
    let added = fresh.len();
    fresh.append(&mut store.changes);
    fresh.truncate(KEEP);
    store.changes = fresh;
    added
}

/// The same change, spacing aside.
fn repeats(c: &Change, d: &Draft) -> bool {
    c.kind == d.kind
        && c.course_key == d.course_key
        && squash(&c.title) == squash(&d.title)
        && squash(&c.body) == squash(&d.body)
}

/// Drops the oldest changes until the store's JSON fits `max_bytes`.
pub fn trim(store: &mut ChangeStore, max_bytes: u64) {
    let size =
        |store: &ChangeStore| serde_json::to_vec(store).map_or(0, |bytes| bytes.len() as u64);
    let mut total = size(store);
    while total > max_bytes && !store.changes.is_empty() {
        // Roughly how many to drop, so a big trim isn't one serialisation per change.
        let per = total / store.changes.len().max(1) as u64;
        let over = ((total - max_bytes) / per.max(1)).max(1) as usize;
        let keep = store.changes.len().saturating_sub(over);
        store.changes.truncate(keep);
        total = size(store);
    }
}

/// Current page snapshots used to clear past `urgent` flags whose condition no longer holds.
#[derive(Debug, Default)]
pub struct UrgentContext {
    /// Currently selected semester, if any.
    pub picked: Option<String>,
    /// Today in India, days since 1970-01-01 (0 when unknown).
    pub today: i32,
    /// Cached attendance summaries by semester.
    pub attendance: BTreeMap<String, AttendanceData>,
    /// Cached full attendance histories by `(semester, course_key)`.
    pub histories: BTreeMap<(String, String), FullAttendanceData>,
    /// Cached exam schedules by semester.
    pub exams: BTreeMap<String, ExamScheduleData>,
    /// Cached grades by semester.
    pub grades: BTreeMap<String, GradeViewData>,
    /// Cached general outing requests.
    pub general_outing: Option<GeneralOutingData>,
    /// Cached vacation outing requests.
    pub vacation_outing: Option<GeneralOutingData>,
    /// Cached weekend outing requests.
    pub weekend_outing: Option<WeekendOutingData>,
}

/// Which active urgent slot a change occupies, so a newer urgent change for the same thing
/// supersedes older duplicates in "Needs a look".
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum UrgentSlot {
    Debar(String, String),
    AttendanceBelow(String, String),
    AttendanceCorrection(String, String, String),
    Exam(String, String, String),
    Grade(String, String),
    Outing(String, String),
}

struct OutingStandingRow {
    about: String,
    rejected: bool,
    day: Option<i32>,
}

fn attendance_correction_date(body: &str) -> Option<String> {
    body.strip_prefix("Attendance corrected · ")
        .and_then(|rest| rest.split_once(':'))
        .map(|(date, _)| squash(date))
        .filter(|date| !date.is_empty())
}

fn same_history_date(a: &str, b: &str) -> bool {
    match (history_day(a), history_day(b)) {
        (Some(da), Some(db)) => da == db,
        _ => squash(a).eq_ignore_ascii_case(&squash(b)),
    }
}

fn exam_label(change: &Change) -> Option<String> {
    if let Some(label) = change.delta.as_ref().and_then(|d| d.label.as_deref()) {
        let label = tidy(label);
        if !label.is_empty() {
            return Some(label);
        }
    }
    for suffix in [" updated", " removed"] {
        if let Some((head, _)) = change.body.split_once(suffix) {
            let label = tidy(head);
            if !label.is_empty() {
                return Some(label);
            }
        }
    }
    None
}

fn outing_about(body: &str) -> Option<String> {
    body.split_once(" · ")
        .map(|(_, about)| tidy(about))
        .filter(|about| !about.is_empty())
}

/// Clears `urgent` on changes (ordered newest first) whose alert condition is resolved in
/// `ctx` or superseded by a newer urgent change for the same subject. The historical change
/// row and its delta stay intact; returns `true` if any `urgent` flag changed.
pub fn resolve_urgent(changes: &mut [Change], ctx: &UrgentContext) -> bool {
    if !changes.iter().any(|c| c.urgent) {
        return false;
    }

    let attendance: BTreeMap<&str, BTreeMap<String, AttendanceCourse>> = ctx
        .attendance
        .iter()
        .filter(|(_, data)| !data.records.is_empty())
        .map(|(sem, data)| {
            let courses = Attendance::from(data.clone())
                .courses
                .into_iter()
                .map(|c| (c.key.clone(), c))
                .collect();
            (sem.as_str(), courses)
        })
        .collect();

    let exams: BTreeMap<&str, BTreeMap<(String, String), Option<i32>>> = ctx
        .exams
        .iter()
        .filter(|(_, data)| !data.exams.is_empty())
        .map(|(sem, data)| {
            let mut map = BTreeMap::new();
            for group in &data.exams {
                let exam = tidy(&group.exam_type);
                for r in &group.records {
                    map.insert(
                        (key_of(&r.course_code, &r.course_type), exam.clone()),
                        history_day(&r.exam_date),
                    );
                }
            }
            (sem.as_str(), map)
        })
        .collect();

    let grades: BTreeMap<&str, BTreeMap<String, String>> = ctx
        .grades
        .iter()
        .filter(|(_, data)| !data.courses.is_empty())
        .map(|(sem, data)| {
            let map = data
                .courses
                .iter()
                .map(|c| (key_of(&c.course_code, &c.course_type), tidy(&c.grade)))
                .collect();
            (sem.as_str(), map)
        })
        .collect();

    let general_rows = |data: &GeneralOutingData| -> Vec<OutingStandingRow> {
        data.records
            .iter()
            .map(|r| OutingStandingRow {
                about: tidy(&format!("{}, {}", r.place.trim(), day_label(&r.from_date))),
                rejected: crate::outing::view::standing(&r.status)
                    == crate::outing::OutingStanding::Rejected,
                day: epoch_day(&r.to_date).or_else(|| epoch_day(&r.from_date)),
            })
            .collect()
    };
    let general = ctx.general_outing.as_ref().map(general_rows);
    let vacation = ctx.vacation_outing.as_ref().map(general_rows);
    let weekend = ctx.weekend_outing.as_ref().map(|data| {
        data.records
            .iter()
            .map(|r| OutingStandingRow {
                about: tidy(&format!("{}, {}", r.place.trim(), day_label(&r.date))),
                rejected: crate::outing::view::standing(&r.status)
                    == crate::outing::OutingStanding::Rejected,
                day: epoch_day(&r.date),
            })
            .collect::<Vec<_>>()
    });

    let mut seen: BTreeSet<UrgentSlot> = BTreeSet::new();
    let mut changed = false;

    for c in changes.iter_mut() {
        if !c.urgent {
            continue;
        }
        let stale_sem = ctx
            .picked
            .as_deref()
            .is_some_and(|picked| c.semester.as_deref().is_some_and(|sem| sem != picked));
        let sem = c.semester.as_deref();
        let key = c.course_key.as_deref();

        let (resolved, slot) = match c.kind {
            ChangeKind::Attendance => {
                let course = sem
                    .and_then(|s| attendance.get(s))
                    .and_then(|courses| key.and_then(|k| courses.get(k)));
                if c.body.starts_with("Debarred") {
                    let resolved = stale_sem || course.is_some_and(|course| !course.debarred);
                    let slot = sem
                        .zip(key)
                        .map(|(s, k)| UrgentSlot::Debar(s.into(), k.into()));
                    (resolved, slot)
                } else if c.body.starts_with("Attendance corrected") {
                    let date = attendance_correction_date(&c.body);
                    let zero_absences = course
                        .is_some_and(|course| course.total > 0 && course.attended >= course.total);
                    let history_fixed =
                        sem.zip(key)
                            .zip(date.as_deref())
                            .is_some_and(|((s, k), date)| {
                                ctx.histories
                                    .get(&(s.to_string(), k.to_string()))
                                    .filter(|h| !h.records.is_empty())
                                    .is_some_and(|h| {
                                        !h.records.iter().any(|r| {
                                            same_history_date(&r.date, date)
                                                && tidy(&r.status) == "ABSENT"
                                        })
                                    })
                            });
                    let slot = sem
                        .zip(key)
                        .zip(date)
                        .map(|((s, k), d)| UrgentSlot::AttendanceCorrection(s.into(), k.into(), d));
                    (stale_sem || zero_absences || history_fixed, slot)
                } else {
                    let resolved = stale_sem || course.is_some_and(|course| course.safe);
                    let slot = sem
                        .zip(key)
                        .map(|(s, k)| UrgentSlot::AttendanceBelow(s.into(), k.into()));
                    (resolved, slot)
                }
            }
            ChangeKind::Exams => {
                let label = exam_label(c);
                let paper_day = sem
                    .and_then(|s| exams.get(s))
                    .and_then(|map| {
                        key.zip(label.as_deref())
                            .and_then(|(k, l)| map.get(&(k.to_string(), l.to_string())))
                            .copied()
                    })
                    .flatten();
                let detect_day =
                    i32::try_from(vtop_proto::dates::ist_day_and_minute(c.at_ms).0).unwrap_or(0);
                let past_paper = ctx.today > 0 && paper_day.is_some_and(|day| day < ctx.today);
                let upcoming_soon = ctx.today > 0
                    && paper_day
                        .is_some_and(|day| (ctx.today..=ctx.today + EXAM_SOON_DAYS).contains(&day));
                let window_passed = ctx.today > 0
                    && ctx.today > detect_day.saturating_add(EXAM_SOON_DAYS)
                    && !upcoming_soon;
                let slot = sem
                    .zip(key)
                    .zip(label)
                    .map(|((s, k), l)| UrgentSlot::Exam(s.into(), k.into(), l));
                (stale_sem || past_paper || window_passed, slot)
            }
            ChangeKind::Grades => {
                // Grades can belong to the previous semester after switching picks, so only
                // clear when the cached grade for that semester is no longer failing.
                let grade = sem
                    .and_then(|s| grades.get(s))
                    .and_then(|map| key.and_then(|k| map.get(k)));
                let resolved = grade.is_some_and(|g| posted(g) && !matches!(g.as_str(), "F" | "N"));
                let slot = sem
                    .zip(key)
                    .map(|(s, k)| UrgentSlot::Grade(s.into(), k.into()));
                (resolved, slot)
            }
            ChangeKind::Outing => {
                let rows = match c.title.as_str() {
                    "General outing" => general.as_deref(),
                    "Vacation request" => vacation.as_deref(),
                    "Weekend outing" => weekend.as_deref(),
                    _ => None,
                };
                let about = outing_about(&c.body);
                let resolved = match (rows.filter(|r| !r.is_empty()), about.as_deref()) {
                    (Some(rows), Some(about)) => !rows.iter().any(|r| {
                        r.about == about
                            && r.rejected
                            && (ctx.today <= 0 || r.day.is_none_or(|d| d >= ctx.today))
                    }),
                    _ => false,
                };
                let slot = about.map(|a| UrgentSlot::Outing(c.title.clone(), a));
                (resolved, slot)
            }
            _ => (false, None),
        };

        if resolved || slot.is_some_and(|s| !seen.insert(s)) {
            c.urgent = false;
            changed = true;
        }
    }

    changed
}

/// One copy of a page to compare, decoded as the page's type.
pub trait Version {
    fn decode<T: DeserializeOwned + Clone + Send + Sync + 'static>(&self) -> Option<T>;
}

/// Its JSON.
impl<B: AsRef<[u8]> + ?Sized> Version for B {
    fn decode<T: DeserializeOwned + Clone + Send + Sync + 'static>(&self) -> Option<T> {
        serde_json::from_slice(self.as_ref()).ok()
    }
}

/// The changes between two copies of `page`; none when either doesn't parse.
pub fn detect(
    page: &str,
    old: &(impl Version + ?Sized),
    new: &(impl Version + ?Sized),
    context: &Context,
) -> Vec<Draft> {
    fn both<T: DeserializeOwned + Clone + Send + Sync + 'static>(
        old: &(impl Version + ?Sized),
        new: &(impl Version + ?Sized),
    ) -> Option<(T, T)> {
        Some((old.decode()?, new.decode()?))
    }
    match page {
        ATTENDANCE => both(old, new).map(|(o, n)| attendance(o, n, context)),
        MARKS => both(old, new).map(|(o, n)| marks(&o, &n, context)),
        TIMETABLE => both(old, new).map(|(o, n)| timetable(&o, &n, context)),
        EXAMS => both(old, new).map(|(o, n)| exams(&o, &n, context)),
        GRADES => both(old, new).map(|(o, n)| grades(&o, &n, context)),
        CALENDAR => both(old, new).map(|(o, n)| calendar(&o, &n, context.today)),
        GENERAL => both(old, new).map(|(o, n)| general_outing("General outing", &o, &n)),
        VACATION => both(old, new).map(|(o, n)| general_outing("Vacation request", &o, &n)),
        WEEKEND => both(old, new).map(|(o, n)| weekend_outing(&o, &n)),
        _ if page.starts_with(&format!("{PLANS}/")) => {
            both(old, new).map(|(o, n)| files(&o, &n, context))
        }
        _ => page
            .strip_prefix(&format!("{ATTENDANCE_DETAIL}/"))
            .and_then(|name| name.strip_suffix(".json"))
            .and_then(|key| both(old, new).map(|(o, n)| history(key, &o, &n, context))),
    }
    .unwrap_or_default()
}

/// Runs of spaces as one, ends trimmed: what VTOP's spacing jitter can't change.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// [`squash`]ed and upper case, so "CB  512" and "cb 512" are one room.
fn tidy(s: &str) -> String {
    squash(s).to_uppercase()
}

/// Upper case with all whitespace stripped, so "AB 2 114" and "AB2 114" compare equal.
fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Upper case with whitespace and hyphens stripped, for comparing rooms and venues
/// ("AB-2 114", "AB 2 114", "AB2-114").
fn venue_key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_uppercase)
        .collect()
}

/// VTOP filled it in: not blank, not "-".
fn posted(s: &str) -> bool {
    !matches!(s.trim(), "" | "-")
}

/// [`compact`], with "-" as blank: the form two copies of a field are compared in.
fn same_field(a: &str, b: &str) -> bool {
    let norm = |s: &str| if posted(s) { compact(s) } else { String::new() };
    norm(a) == norm(b)
}

/// Timetable room comparison key: ignores spaces, hyphens, case and VTOP's trailing `"ALL"`
/// class-group suffix on the block.
fn timetable_room_key(s: &TimetableSlot) -> String {
    let block = s.block.trim();
    let block = block
        .rsplit_once(char::is_whitespace)
        .filter(|(_, tail)| tail.eq_ignore_ascii_case("ALL"))
        .map_or(block, |(head, _)| head);
    let mut key = venue_key(block);
    key.push_str(&venue_key(&s.room_no));
    key
}

/// "13.50" as "13.5" and "15.0" as "15"; text that is no number as VTOP gave it.
fn short_num(raw: &str) -> String {
    let raw = raw.trim();
    match raw.parse::<f64>() {
        Ok(n) if n.is_finite() => {
            let fixed = format!("{n:.2}");
            let short = fixed.trim_end_matches('0').trim_end_matches('.');
            if short == "-0" { "0" } else { short }.to_string()
        }
        _ => raw.to_string(),
    }
}

fn classes(n: i32) -> String {
    format!("{n} {}", if n == 1 { "class" } else { "classes" })
}

fn percent_text(percent: f64) -> String {
    format!("{}%", percent.round())
}

/// "Digital Image Processing (Lab)": attendance is per course and type.
pub fn labelled(name: &str, lab: bool) -> String {
    format!("{name} ({})", if lab { "Lab" } else { "Theory" })
}

fn label(course: &AttendanceCourse, context: &Context) -> String {
    labelled(
        &context.name(&course.name, &course.code),
        course.kind == ClassKind::Lab,
    )
}

/// Per course: raw classes posted (more held) and VTOP debarment status changes, from the
/// summary. Attendance falling below 75% (or further below) is urgent.
fn attendance(old: AttendanceData, new: AttendanceData, context: &Context) -> Vec<Draft> {
    let before: BTreeMap<String, AttendanceCourse> = Attendance::from(old)
        .courses
        .into_iter()
        .map(|c| (c.key.clone(), c))
        .collect();
    let line = f64::from(THRESHOLD);
    let below = format!("Below {THRESHOLD}%");
    let mut out = Vec::new();
    for course in Attendance::from(new).courses {
        let Some(was) = before.get(&course.key) else {
            continue; // A course new to the list: nothing to compare.
        };
        let subject = label(&course, context);
        if course.debarred != was.debarred {
            let what = if course.debarred {
                "Debarred"
            } else {
                "No longer debarred"
            };
            out.push(
                draft(
                    ChangeKind::Attendance,
                    &subject,
                    what,
                    &course.raw_debar_status,
                    Some(course.key.clone()),
                )
                .urgent_if(course.debarred),
            );
        }
        let held = course.total - was.total;
        if held <= 0 {
            continue;
        }
        // More present than held means an earlier class was corrected too; its history page
        // records that, so only the new classes are counted here.
        let present = (course.attended - was.attended).clamp(0, held);
        let absent = held - present;
        let mut parts = Vec::new();
        if present > 0 {
            parts.push(format!("{} present", classes(present)));
        }
        if absent > 0 {
            parts.push(format!("{} absent", classes(absent)));
        }
        if let Some(percent) = course.reported_percent {
            parts.push(format!("now {}", percent_text(percent)));
        }
        // A course with no classes before has no figure to compare with.
        let from = (was.total > 0).then_some(was.percent);
        let to = course.percent;
        let (what, tone, flag, urgent) = match from {
            Some(f) if to < line && f >= line => (
                format!("Attendance below {THRESHOLD}%"),
                ChangeTone::Danger,
                Some(below.clone()),
                true,
            ),
            Some(f) if to < line && to < f => (
                "Attendance posted".into(),
                ChangeTone::Danger,
                Some(below.clone()),
                true,
            ),
            _ if to < line => (
                "Attendance posted".into(),
                ChangeTone::Warning,
                Some(below.clone()),
                false,
            ),
            Some(f) if f < line => (
                format!("Attendance back at {THRESHOLD}%"),
                ChangeTone::Positive,
                Some(format!("Back at {THRESHOLD}%")),
                false,
            ),
            Some(f) if to < f => ("Attendance posted".into(), ChangeTone::Warning, None, false),
            Some(f) if to == f => ("Attendance posted".into(), ChangeTone::Neutral, None, false),
            _ => (
                "Attendance posted".into(),
                ChangeTone::Positive,
                None,
                false,
            ),
        };
        out.push(
            draft(
                ChangeKind::Attendance,
                &subject,
                &what,
                &parts.join(", "),
                Some(course.key),
            )
            .delta(from.map(percent_text), percent_text(to), flag, tone)
            .urgent_if(urgent),
        );
    }
    out
}

/// Removes and returns the first remaining item in `pool` matching `pred`.
fn take_first<T>(pool: &mut [Option<T>], mut pred: impl FnMut(&T) -> bool) -> Option<T> {
    pool.iter_mut().find_map(|slot| slot.take_if(|v| pred(v)))
}

/// A posted class whose status changed (an absence turned on duty, say); new classes are
/// counted by the summary instead. Rows are matched per `(date, slot)` with unchanged copies
/// cancelled first, so duplicate slots on the same day never overwrite each other.
fn history(
    key: &str,
    old: &FullAttendanceData,
    new: &FullAttendanceData,
    context: &Context,
) -> Vec<Draft> {
    let at = |date: &str, slot: &str| (squash(date), tidy(slot));
    let mut old_by_slot: BTreeMap<(String, String), Vec<&str>> = BTreeMap::new();
    for r in &old.records {
        old_by_slot
            .entry(at(&r.date, &r.slot))
            .or_default()
            .push(r.status.as_str());
    }
    let mut new_by_slot: BTreeMap<(String, String), Vec<(&str, &str)>> = BTreeMap::new();
    let mut order: Vec<(String, String)> = Vec::new();
    for r in &new.records {
        let slot_key = at(&r.date, &r.slot);
        if !new_by_slot.contains_key(&slot_key) {
            order.push(slot_key.clone());
        }
        new_by_slot
            .entry(slot_key)
            .or_default()
            .push((r.date.as_str(), r.status.as_str()));
    }
    let absent = |status: &str| tidy(status) == "ABSENT";
    let (code, kind) = key.split_once('.').unwrap_or((key, "theory"));
    let subject = labelled(&context.name("", code), kind == "lab");
    let mut out = Vec::new();
    for slot_key in order {
        let Some(old_list) = old_by_slot.get(&slot_key) else {
            continue;
        };
        let Some(new_list) = new_by_slot.get(&slot_key) else {
            continue;
        };
        let mut old_pool: Vec<Option<&str>> = old_list.iter().copied().map(Some).collect();
        let mut remaining: Vec<(&str, &str)> = Vec::new();
        for &(date, status) in new_list {
            if take_first(&mut old_pool, |was| same_field(was, status)).is_none() {
                remaining.push((date, status));
            }
        }
        for (date, status) in remaining {
            if !posted(status) {
                continue;
            }
            let Some(was) = take_first(&mut old_pool, |was| posted(was)) else {
                continue;
            };
            let (was, now) = (squash(was), squash(status));
            let tone = match (absent(&was), absent(&now)) {
                (false, true) => ChangeTone::Danger,
                (true, false) => ChangeTone::Positive,
                _ => ChangeTone::Neutral,
            };
            out.push(
                draft(
                    ChangeKind::Attendance,
                    &subject,
                    "Attendance corrected",
                    &format!(
                        "{}: {} → {}",
                        date.trim(),
                        was.to_lowercase(),
                        now.to_lowercase()
                    ),
                    Some(key.to_string()),
                )
                .delta(Some(was), now.clone(), None, tone)
                .urgent_if(absent(&now)),
            );
        }
    }
    out
}

/// The attendance key a marks or exam row's course would have.
fn key_of(code: &str, course_type: &str) -> String {
    course_key(code, course_type)
}

/// The same score written two ways ("13" and "13.0") is no change.
fn same_score(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    a.eq_ignore_ascii_case(b)
        || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if (x - y).abs() < 1e-9)
}

/// A score that says the student got nothing: zero, or marked absent.
fn nothing_scored(score: &str) -> bool {
    match score.trim().parse::<f64>() {
        Ok(n) => n.abs() < 1e-9,
        Err(_) => matches!(tidy(score).as_str(), "A" | "AB" | "ABSENT"),
    }
}

fn same_mark_spec(a: &MarksRecordEach, b: &MarksRecordEach) -> bool {
    same_score(&a.maxmarks, &b.maxmarks) && same_score(&a.weightage, &b.weightage)
}

fn same_mark_row(a: &MarksRecordEach, b: &MarksRecordEach) -> bool {
    let (pa, pb) = (posted(&a.scoredmark), posted(&b.scoredmark));
    pa == pb && (!pa || same_score(&a.scoredmark, &b.scoredmark)) && same_mark_spec(a, b)
}

/// Pairs one course's old and new marks by normalized title (never by VTOP's row `serial`),
/// cancelling unchanged rows first so inserting or reordering items (including duplicate titles
/// like two "Quiz" rows) never confuses one assessment's score with another's.
fn pair_course_marks<'a>(
    old_marks: &'a [MarksRecordEach],
    new_marks: &'a [MarksRecordEach],
) -> Vec<(Option<&'a MarksRecordEach>, &'a MarksRecordEach)> {
    let mut old_by_title: BTreeMap<String, Vec<&MarksRecordEach>> = BTreeMap::new();
    for m in old_marks {
        old_by_title.entry(tidy(&m.markstitle)).or_default().push(m);
    }
    let mut new_by_title: BTreeMap<String, Vec<&MarksRecordEach>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for m in new_marks {
        let title = tidy(&m.markstitle);
        if !new_by_title.contains_key(&title) {
            order.push(title.clone());
        }
        new_by_title.entry(title).or_default().push(m);
    }
    let mut pairs = Vec::new();
    for title in order {
        let Some(new_list) = new_by_title.get(&title) else {
            continue;
        };
        let mut old_pool: Vec<Option<&MarksRecordEach>> = old_by_title
            .get(&title)
            .into_iter()
            .flatten()
            .copied()
            .map(Some)
            .collect();

        // Pass 1: cancel identical rows so untouched assessments never fire.
        let mut pending: Vec<&MarksRecordEach> = Vec::new();
        for &nm in new_list {
            if take_first(&mut old_pool, |om| same_mark_row(om, nm)).is_none()
                && posted(&nm.scoredmark)
            {
                pending.push(nm);
            }
        }

        // Pass 2: match remaining posted rows against unused old rows with the same max/weightage.
        let mut matched: Vec<(&MarksRecordEach, Option<&MarksRecordEach>)> = pending
            .into_iter()
            .map(|nm| {
                let prev = take_first(&mut old_pool, |om| same_mark_spec(om, nm));
                (nm, prev)
            })
            .collect();

        // Pass 3: pair any leftover posted rows against leftover old rows of the same title.
        for (nm, prev) in &mut matched {
            if prev.is_none() {
                *prev = take_first(&mut old_pool, |_| true);
            }
            pairs.push((*prev, *nm));
        }
    }
    pairs
}

/// A mark published (a new row, or a score where there was none) or changed.
fn marks(old: &MarksData, new: &MarksData, context: &Context) -> Vec<Draft> {
    let course = |code: &str, kind: &str| format!("{}|{}", tidy(code), tidy(kind));
    let before: BTreeMap<String, &[MarksRecordEach]> = old
        .records
        .iter()
        .map(|c| (course(&c.coursecode, &c.coursetype), c.marks.as_slice()))
        .collect();
    let mut out = Vec::new();
    for c in &new.records {
        let Some(&was) = before.get(&course(&c.coursecode, &c.coursetype)) else {
            continue;
        };
        let name = context.name(&c.coursetitle, &c.coursecode);
        let key = Some(key_of(&c.coursecode, &c.coursetype));
        for (prev, mark) in pair_course_marks(was, &c.marks) {
            let title = squash(&mark.markstitle);
            let (score, max) = (short_num(&mark.scoredmark), short_num(&mark.maxmarks));
            let out_of = |s: &str, m: &str| {
                if m.is_empty() {
                    s.to_string()
                } else {
                    format!("{s}/{m}")
                }
            };
            match prev.filter(|p| posted(&p.scoredmark)) {
                None => {
                    let tone = if nothing_scored(&score) {
                        ChangeTone::Danger
                    } else {
                        ChangeTone::Positive
                    };
                    out.push(
                        draft(
                            ChangeKind::Marks,
                            &name,
                            "New marks",
                            &format!("{title} {}", out_of(&score, &max)),
                            key.clone(),
                        )
                        .delta(
                            None,
                            out_of(&score, &max),
                            Some(title),
                            tone,
                        ),
                    );
                }
                Some(p) if !same_score(&p.scoredmark, &mark.scoredmark) => {
                    let prev_score = short_num(&p.scoredmark);
                    let prev_max = short_num(&p.maxmarks);
                    let tone = match (prev_score.parse::<f64>(), score.parse::<f64>()) {
                        _ if nothing_scored(&score) => ChangeTone::Danger,
                        (Ok(a), Ok(b)) if b > a => ChangeTone::Positive,
                        (Ok(_), Ok(_)) => ChangeTone::Warning,
                        _ => ChangeTone::Neutral,
                    };
                    out.push(
                        draft(
                            ChangeKind::Marks,
                            &name,
                            "Marks updated",
                            &format!("{title} {prev_score} → {}", out_of(&score, &max)),
                            key.clone(),
                        )
                        .delta(
                            Some(out_of(&prev_score, &prev_max)),
                            out_of(&score, &max),
                            Some(title),
                            tone,
                        ),
                    );
                }
                Some(p) => {
                    // The same score now counting for more or less of the course.
                    let (from, to) = (p.weightage.trim(), mark.weightage.trim());
                    if !from.is_empty() && !to.is_empty() && !same_score(from, to) {
                        let (from, to) = (short_num(from), short_num(to));
                        out.push(
                            draft(
                                ChangeKind::Marks,
                                &name,
                                "Weightage changed",
                                &format!("{title} {from} → {to}"),
                                key.clone(),
                            )
                            .delta(
                                Some(from),
                                to,
                                Some(title),
                                ChangeTone::Neutral,
                            ),
                        );
                    }
                }
            }
        }
    }
    out
}

/// What changed in one course's timetable.
#[derive(Default)]
struct CourseSlots {
    name: String,
    kind: String,
    /// "TUE 09:00", with the room when known.
    added: Vec<(String, String)>,
    removed: Vec<String>,
    /// (room before, room after) → when; a lab's two slots moving together are one line.
    moved: BTreeMap<(String, String), Vec<String>>,
    faculty: Option<(String, String)>,
}

impl CourseSlots {
    fn into_draft(self, code: &str) -> Draft {
        let mut lines = Vec::new();
        for (when, room) in &self.added {
            lines.push(if room.is_empty() {
                format!("+ {when}")
            } else {
                format!("+ {when} · {room}")
            });
        }
        for ((from, to), whens) in &self.moved {
            lines.push(format!("{} room {from} → {to}", whens.join(", ")));
        }
        if let Some((from, to)) = &self.faculty {
            lines.push(format!("faculty {from} → {to}"));
        }
        for when in &self.removed {
            lines.push(format!("− {when}"));
        }
        let d = draft(
            ChangeKind::Timetable,
            &self.name,
            "Timetable changed",
            &lines.join(", "),
            Some(key_of(code, &self.kind)),
        );
        let only_moved = self.added.is_empty() && self.removed.is_empty();
        match (
            self.added.as_slice(),
            self.removed.as_slice(),
            self.moved.len(),
            &self.faculty,
        ) {
            (_, _, 1, None) if only_moved => {
                let ((from, to), whens) = self.moved.into_iter().next().unwrap_or_default();
                d.delta(Some(from), to, Some(whens.join(", ")), ChangeTone::Warning)
            }
            ([], [], 0, Some((from, to))) => d.delta(
                Some(from.clone()),
                to.clone(),
                Some("Faculty".into()),
                ChangeTone::Warning,
            ),
            ([(when, _)], [], 0, None) => d.delta(
                None,
                when.clone(),
                Some("Class added".into()),
                ChangeTone::Neutral,
            ),
            ([], [when], 0, None) => d.delta(
                None,
                when.clone(),
                Some("Class removed".into()),
                ChangeTone::Warning,
            ),
            ([(to, _)], [from], 0, None) => d.delta(
                Some(from.clone()),
                to.clone(),
                Some("Moved".into()),
                ChangeTone::Warning,
            ),
            _ => {
                let n = lines.len();
                d.delta(None, format!("{n} changes"), None, ChangeTone::Warning)
            }
        }
    }
}

/// Per course: the slots added and removed, a room change in place, and a new faculty, as one
/// change. A blank table on either side (VTOP failing, or before registration) is no news.
fn timetable(old: &TimetableData, new: &TimetableData, context: &Context) -> Vec<Draft> {
    if old.slots.is_empty() || new.slots.is_empty() {
        return Vec::new();
    }
    // Where and when, then the room.
    let place = |s: &TimetableSlot| {
        format!(
            "{}|{}|{}|{}|{}",
            tidy(&s.day),
            tidy(&s.start_time),
            tidy(&s.end_time),
            tidy(&s.slot),
            tidy(&s.course_code)
        )
    };
    let room = |s: &TimetableSlot| tidy(&format!("{} {}", s.block, s.room_no));
    let before: BTreeMap<String, &TimetableSlot> =
        old.slots.iter().map(|s| (place(s), s)).collect();
    let after: BTreeMap<String, &TimetableSlot> = new.slots.iter().map(|s| (place(s), s)).collect();
    let when = |s: &TimetableSlot| format!("{} {}", s.day.trim(), s.start_time.trim());
    let mut courses: BTreeMap<String, CourseSlots> = BTreeMap::new();
    fn entry<'a>(
        courses: &'a mut BTreeMap<String, CourseSlots>,
        s: &TimetableSlot,
        context: &Context,
    ) -> &'a mut CourseSlots {
        courses
            .entry(tidy(&s.course_code))
            .or_insert_with(|| CourseSlots {
                name: context.name(&s.name, &s.course_code),
                kind: s.course_type.clone(),
                ..CourseSlots::default()
            })
    }
    for (at, s) in &after {
        match before.get(at) {
            None => entry(&mut courses, s, context)
                .added
                .push((when(s), room(s))),
            Some(was) => {
                if timetable_room_key(was) != timetable_room_key(s) {
                    entry(&mut courses, s, context)
                        .moved
                        .entry((room(was), room(s)))
                        .or_default()
                        .push(when(s));
                }
                if posted(&was.faculty)
                    && posted(&s.faculty)
                    && !same_field(&was.faculty, &s.faculty)
                {
                    entry(&mut courses, s, context)
                        .faculty
                        .get_or_insert_with(|| (squash(&was.faculty), squash(&s.faculty)));
                }
            }
        }
    }
    for (at, s) in &before {
        if !after.contains_key(at) {
            entry(&mut courses, s, context).removed.push(when(s));
        }
    }
    courses
        .into_iter()
        .map(|(code, slots)| slots.into_draft(&code))
        .collect()
}

/// A paper's date ("16 Nov", else as VTOP wrote it) and time, as far as VTOP posted them.
fn exam_when(r: &ExamScheduleRecord) -> String {
    let date = history_day(&r.exam_date).map_or_else(
        || r.exam_date.trim().to_string(),
        |day| format_day(day, "d MMM"),
    );
    let parts: Vec<String> = [date, r.exam_time.trim().to_string()]
        .into_iter()
        .filter(|s| posted(s))
        .collect();
    if parts.is_empty() {
        "Date not posted".into()
    } else {
        parts.join(" · ")
    }
}

/// A paper scheduled, removed, or with a new date, time, venue or seat. Moving or dropping a
/// paper within [`EXAM_SOON_DAYS`] is urgent.
fn exams(old: &ExamScheduleData, new: &ExamScheduleData, context: &Context) -> Vec<Draft> {
    type Paper<'a> = (&'a str, &'a ExamScheduleRecord);
    let papers = |data: &'_ ExamScheduleData| -> BTreeMap<String, (String, ExamScheduleRecord)> {
        data.exams
            .iter()
            .flat_map(|group| {
                group
                    .records
                    .iter()
                    .map(move |r| (group.exam_type.as_str(), r))
            })
            .map(|(exam, r): Paper<'_>| {
                (
                    format!("{}|{}", tidy(&r.course_id), tidy(exam)),
                    (squash(exam), r.clone()),
                )
            })
            .collect()
    };
    let (before, after) = (papers(old), papers(new));
    let today = context.today;
    let soon = |r: &ExamScheduleRecord| {
        history_day(&r.exam_date).is_some_and(|day| (today..=today + EXAM_SOON_DAYS).contains(&day))
    };
    let mut out = Vec::new();
    let name = |r: &ExamScheduleRecord| context.name(&r.course_name, &r.course_code);
    for (id, (exam, r)) in &after {
        let key = Some(key_of(&r.course_code, &r.course_type));
        match before.get(id) {
            None => {
                // Only what VTOP has posted ("-" or blank means not yet).
                let parts: Vec<&str> = [&r.exam_date, &r.exam_time, &r.venue]
                    .into_iter()
                    .map(|s| s.trim())
                    .filter(|s| posted(s))
                    .collect();
                let when = if parts.is_empty() {
                    "date not posted yet".to_string()
                } else {
                    parts.join(" · ")
                };
                out.push(
                    draft(
                        ChangeKind::Exams,
                        &name(r),
                        &format!("{exam} scheduled"),
                        &when,
                        key,
                    )
                    .delta(
                        None,
                        exam_when(r),
                        Some(exam.clone()),
                        ChangeTone::Neutral,
                    ),
                );
            }
            Some((_, was)) => {
                let mut what = Vec::new();
                let date_moved = !same_field(&was.exam_date, &r.exam_date);
                let time_moved = !same_field(&was.exam_time, &r.exam_time);
                if date_moved {
                    what.push(if posted(&was.exam_date) {
                        format!("date {} → {}", was.exam_date.trim(), r.exam_date.trim())
                    } else {
                        format!("date {}", r.exam_date.trim())
                    });
                }
                if time_moved {
                    what.push(format!("time {}", r.exam_time.trim()));
                }
                if !same_field(&was.reporting_time, &r.reporting_time) {
                    what.push(format!("reporting {}", r.reporting_time.trim()));
                }
                let venue_moved = venue_key(&was.venue) != venue_key(&r.venue);
                if venue_moved {
                    what.push(format!("venue {}", r.venue.trim()));
                }
                let seat = squash(&format!("{} {}", r.seat_location, r.seat_no));
                let seat_moved = !same_field(&was.seat_location, &r.seat_location)
                    || !same_field(&was.seat_no, &r.seat_no);
                if seat_moved {
                    what.push(format!("seat {seat}").trim().to_string());
                }
                if what.is_empty() {
                    continue;
                }
                let label = Some(exam.clone());
                let rescheduled = (date_moved && posted(&was.exam_date))
                    || (time_moved && posted(&was.exam_time));
                let d = draft(
                    ChangeKind::Exams,
                    &name(r),
                    &format!("{exam} updated"),
                    &what.join(", "),
                    key,
                );
                out.push(if rescheduled {
                    d.delta(
                        Some(exam_when(was)),
                        exam_when(r),
                        label,
                        ChangeTone::Warning,
                    )
                    .urgent_if(soon(was) || soon(r))
                } else if date_moved || time_moved {
                    d.delta(None, exam_when(r), label, ChangeTone::Neutral)
                } else if venue_moved && posted(&r.venue) {
                    let before = posted(&was.venue).then(|| squash(&was.venue));
                    d.delta(before, squash(&r.venue), label, ChangeTone::Neutral)
                } else if seat_moved && posted(&seat) {
                    d.delta(None, format!("Seat {seat}"), label, ChangeTone::Neutral)
                } else {
                    d
                });
            }
        }
    }
    // VTOP shows one exam's schedule at a time: a whole exam leaving the list (or the list
    // coming back blank) is it moving on, not papers cancelled, and a past paper is done.
    let exams_now: BTreeSet<&str> = after.values().map(|(exam, _)| exam.as_str()).collect();
    for (id, (exam, r)) in &before {
        let past = history_day(&r.exam_date).is_some_and(|day| day < today);
        if after.contains_key(id) || past || !exams_now.contains(exam.as_str()) {
            continue;
        }
        out.push(
            draft(
                ChangeKind::Exams,
                &name(r),
                &format!("{exam} removed"),
                "",
                Some(key_of(&r.course_code, &r.course_type)),
            )
            .delta(
                Some(exam_when(r)),
                "Removed",
                Some(exam.clone()),
                ChangeTone::Danger,
            )
            .urgent_if(soon(r)),
        );
    }
    out
}

/// A grade published (one where there was none) or changed. A failing grade (F, N) is urgent.
fn grades(old: &GradeViewData, new: &GradeViewData, context: &Context) -> Vec<Draft> {
    let before: BTreeMap<String, String> = old
        .courses
        .iter()
        .map(|c| (tidy(&c.course_id), tidy(&c.grade)))
        .collect();
    let failing = |g: &str| matches!(g, "F" | "N");
    new.courses
        .iter()
        .filter_map(|c| {
            let grade = tidy(&c.grade);
            if !posted(&grade) {
                return None;
            }
            let name = context.name(&c.course_title, &c.course_code);
            let key = Some(key_of(&c.course_code, &c.course_type));
            let tone_of = |g: &str| {
                if failing(g) {
                    ChangeTone::Danger
                } else {
                    ChangeTone::Positive
                }
            };
            let d = match before.get(&tidy(&c.course_id)) {
                Some(was) if *was == grade => return None,
                Some(was) if posted(was) => {
                    let tone = match (grade_points(was), grade_points(&grade)) {
                        _ if failing(&grade) => ChangeTone::Danger,
                        (Some(a), Some(b)) if b > a => ChangeTone::Positive,
                        (Some(a), Some(b)) if b < a => ChangeTone::Warning,
                        _ => ChangeTone::Neutral,
                    };
                    draft(
                        ChangeKind::Grades,
                        &name,
                        "Grade changed",
                        &format!("{was} → {grade}"),
                        key,
                    )
                    .delta(Some(was.clone()), grade.clone(), None, tone)
                }
                // A course new to the list with a grade, or a grade where there was none.
                _ => draft(ChangeKind::Grades, &name, "Grade published", &grade, key).delta(
                    None,
                    grade.clone(),
                    None,
                    tone_of(&grade),
                ),
            };
            Some(d.urgent_if(failing(&grade)))
        })
        .collect()
}

/// "22 Nov" for a `YYYY-MM-DD`, else the text as VTOP gave it.
fn day_label(date: &str) -> String {
    epoch_day(date).map_or_else(
        || date.trim().to_string(),
        |day| format_day(day, "EEE d MMM"),
    )
}

/// One outing request identified by its booking id (when VTOP gave one on the pass or cancel
/// button) and its stable content fields — never by `S.No` (`serial`), which shifts whenever a
/// newer request is prepended to `#BookingRequests`.
struct OutingRow {
    booking_id: String,
    key: String,
    status: String,
    about: String,
}

fn outing_booking_id(pass_id: &str, cancel_id: &str) -> String {
    let pass = tidy(pass_id);
    if !pass.is_empty() {
        pass
    } else {
        tidy(cancel_id)
    }
}

/// A request VTOP decided or changed (pending to accepted, say). New requests are the student's
/// own and old ones dropping off the list are no news.
fn outing_status(subject: &str, old: &[OutingRow], now: &[OutingRow]) -> Vec<Draft> {
    let same_identity = |a: &OutingRow, b: &OutingRow| {
        (!a.booking_id.is_empty() && a.booking_id == b.booking_id) || a.key == b.key
    };
    let mut old_pool: Vec<Option<&OutingRow>> = old.iter().map(Some).collect();

    // Pass 1: cancel unchanged requests first so row shifts never cross-match statuses.
    let mut pending: Vec<&OutingRow> = Vec::new();
    for nr in now {
        let matched = take_first(&mut old_pool, |or| {
            same_identity(or, nr) && same_field(&or.status, &nr.status)
        });
        if matched.is_none() && posted(&nr.status) {
            pending.push(nr);
        }
    }

    let mut out = Vec::new();
    for nr in pending {
        // Pass 2: match by booking id, then by content key.
        let prev = (!nr.booking_id.is_empty())
            .then(|| take_first(&mut old_pool, |or| or.booking_id == nr.booking_id))
            .flatten()
            .or_else(|| take_first(&mut old_pool, |or| or.key == nr.key));
        let Some(prev) = prev else {
            continue;
        };
        let was = &prev.status;
        if same_field(was, &nr.status) {
            continue;
        }
        let status = squash(&nr.status);
        let standing = crate::outing::view::standing(&status);
        let bad = standing == crate::outing::OutingStanding::Rejected;
        let tone = match standing {
            crate::outing::OutingStanding::Approved => ChangeTone::Positive,
            crate::outing::OutingStanding::Rejected => ChangeTone::Danger,
            crate::outing::OutingStanding::Pending | crate::outing::OutingStanding::Other => {
                ChangeTone::Neutral
            }
        };
        let before = posted(was).then(|| squash(was));
        out.push(
            draft(ChangeKind::Outing, subject, &status, &nr.about, None)
                .delta(before, status.clone(), None, tone)
                .urgent_if(bad),
        );
    }
    out
}

/// A general outing's or a vacation's (`title`) requests that moved on.
fn general_outing(title: &str, old: &GeneralOutingData, new: &GeneralOutingData) -> Vec<Draft> {
    let rows = |data: &GeneralOutingData| -> Vec<OutingRow> {
        data.records
            .iter()
            .map(|r| OutingRow {
                booking_id: outing_booking_id(&r.pass_id, &r.cancel_id),
                key: format!(
                    "{}|{}|{}|{}|{}|{}",
                    tidy(&r.from_date),
                    tidy(&r.from_time),
                    tidy(&r.to_date),
                    tidy(&r.to_time),
                    tidy(&r.place),
                    tidy(&r.purpose)
                ),
                status: r.status.clone(),
                about: format!("{}, {}", r.place.trim(), day_label(&r.from_date)),
            })
            .collect()
    };
    outing_status(title, &rows(old), &rows(new))
}

fn weekend_outing(old: &WeekendOutingData, new: &WeekendOutingData) -> Vec<Draft> {
    let rows = |data: &WeekendOutingData| -> Vec<OutingRow> {
        data.records
            .iter()
            .map(|r| OutingRow {
                booking_id: outing_booking_id(&r.pass_id, &r.cancel_id),
                key: format!(
                    "{}|{}|{}|{}",
                    tidy(&r.date),
                    tidy(&r.time_slot),
                    tidy(&r.place),
                    tidy(&r.purpose)
                ),
                status: r.status.clone(),
                about: format!("{}, {}", r.place.trim(), day_label(&r.date)),
            })
            .collect()
    };
    outing_status("Weekend outing", &rows(old), &rows(new))
}

/// Files the course plan lists now that it did not before (by download path).
fn files(old: &CoursePageDetail, new: &CoursePageDetail, context: &Context) -> Vec<Draft> {
    let paths = |d: &CoursePageDetail| -> BTreeSet<String> {
        d.lectures
            .iter()
            .flat_map(|l| l.materials.iter().map(|m| m.path.trim().to_string()))
            .collect()
    };
    let before = paths(old);
    let mut seen = BTreeSet::new();
    let added: Vec<String> = new
        .lectures
        .iter()
        .flat_map(|l| {
            l.materials.iter().map(move |m| {
                let label = m.label.trim();
                let topic = l.topic.trim();
                let shown = if !topic.is_empty() { topic } else { label };
                (m.path.trim().to_string(), shown.to_string())
            })
        })
        .filter(|(path, _)| !path.is_empty() && !before.contains(path) && seen.insert(path.clone()))
        .map(|(_, shown)| shown)
        .collect();
    if added.is_empty() {
        return Vec::new();
    }
    let class = &new.class;
    let (what, count) = if added.len() == 1 {
        ("New file".to_string(), "+1 file".to_string())
    } else {
        (
            format!("{} new files", added.len()),
            format!("+{} files", added.len()),
        )
    };
    let mut shown: Vec<String> = added.iter().take(3).cloned().collect();
    if added.len() > 3 {
        shown.push("…".into());
    }
    vec![
        draft(
            ChangeKind::Files,
            &context.name(&class.course_title, &class.course_code),
            &what,
            &shown.join(", "),
            Some(key_of(&class.course_code, &class.course_type)),
        )
        .delta(None, count, None, ChangeTone::Positive),
    ]
}

/// A day off: a holiday, a vacation, or no classes.
fn day_off(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("holiday") || text.contains("vacation") || text.contains("no instructional")
}

/// Days from today on whose entries changed: one change listing them. A calendar that comes
/// back with nothing from today on, where it had days, is VTOP failing, not every day dropped.
fn calendar(old: &AcademicCalendarData, new: &AcademicCalendarData, today: i32) -> Vec<Draft> {
    let days = |data: &AcademicCalendarData| -> BTreeMap<i32, String> {
        let mut out: BTreeMap<i32, Vec<String>> = BTreeMap::new();
        for e in &data.entries {
            let Some(day) = epoch_day(&e.date) else {
                continue;
            };
            if day < today {
                continue;
            }
            let (kind, note) = (squash(&e.kind), squash(&e.note));
            let text = if note.is_empty() {
                kind
            } else {
                format!("{kind} ({note})")
            };
            let list = out.entry(day).or_default();
            if !list.iter().any(|t| t.eq_ignore_ascii_case(&text)) {
                list.push(text);
            }
        }
        out.into_iter()
            .map(|(day, mut list)| {
                list.sort_by_key(|t| t.to_lowercase());
                (day, list.join(", "))
            })
            .collect()
    };
    let (before, after) = (days(old), days(new));
    if after.is_empty() {
        return Vec::new();
    }
    // (line, before, after, day, tone) for each day that changed.
    let mut lines: Vec<(String, Option<String>, String, String, ChangeTone)> = Vec::new();
    for (day, text) in &after {
        let when = format_day(*day, "EEE d MMM");
        let tone = |was: Option<&str>| match (was.is_some_and(day_off), day_off(text)) {
            (false, true) => ChangeTone::Positive,
            (true, false) => ChangeTone::Warning,
            _ => ChangeTone::Neutral,
        };
        match before.get(day) {
            None => lines.push((
                format!("{when}: {text}"),
                None,
                text.clone(),
                when,
                tone(None),
            )),
            Some(was) if !was.eq_ignore_ascii_case(text) => lines.push((
                format!("{when}: {was} → {text}"),
                Some(was.clone()),
                text.clone(),
                when,
                tone(Some(was)),
            )),
            Some(_) => {}
        }
    }
    for (day, was) in &before {
        if !after.contains_key(day) {
            let when = format_day(*day, "EEE d MMM");
            let tone = if day_off(was) {
                ChangeTone::Warning
            } else {
                ChangeTone::Neutral
            };
            lines.push((
                format!("{when}: {was} removed"),
                Some(was.clone()),
                "Removed".into(),
                when,
                tone,
            ));
        }
    }
    let n = lines.len();
    let (what, delta) = match lines.as_slice() {
        [] => return Vec::new(),
        [(_, before, after, when, tone)] => (
            "Day changed".to_string(),
            (before.clone(), after.clone(), Some(when.clone()), *tone),
        ),
        _ => (
            format!("{n} days changed"),
            (None, format!("{n} days"), None, ChangeTone::Neutral),
        ),
    };
    let body: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
    let (before, after, label, tone) = delta;
    vec![
        draft(
            ChangeKind::Calendar,
            "Academic calendar",
            &what,
            &body.join("; "),
            None,
        )
        .delta(before, after, label, tone),
    ]
}
#[cfg(test)]
mod tests;
