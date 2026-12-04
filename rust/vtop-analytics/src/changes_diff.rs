//! Comparing two copies of a page: one [`Draft`] per thing that changed, plus the
//! pure change inbox types (`Change`, `ChangeKind`, `NotificationBatch`, `ChangeStore`)
//! and pure migration, priming, deduplication and trimming logic.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use vtop_proto::spec;
use vtop_proto::types::{
    AcademicCalendarData, AttendanceData, CoursePageDetail, ExamScheduleData, ExamScheduleRecord,
    FullAttendanceData, GeneralOutingData, GradeViewData, MarksData, MarksRecordEach,
    TimetableData, TimetableSlot, WeekendOutingData,
};

use crate::outing::time::format_day;
use crate::records::{Attendance, AttendanceCourse, ClassKind, epoch_day};

const ATTENDANCE: &str = spec::ATTENDANCE.file;
const ATTENDANCE_DETAIL: &str = spec::FULL_ATTENDANCE.file;
const MARKS: &str = spec::MARKS.file;
const TIMETABLE: &str = spec::TIMETABLE.file;
const EXAMS: &str = spec::EXAM_SCHEDULE.file;
const GRADES: &str = spec::GRADES.file;
const CALENDAR: &str = spec::ACADEMIC_CALENDAR.file;
const GENERAL: &str = spec::GENERAL_OUTING.file;
const WEEKEND: &str = spec::WEEKEND_OUTING.file;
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
    }
}

/// What [`detect`] needs besides the two copies.
#[derive(Debug, Default)]
pub struct Context {
    /// Course code → name, from the semester's attendance and timetable.
    pub names: BTreeMap<String, String>,
    /// Today in India, days since 1970-01-01.
    pub today: i32,
}

impl Context {
    /// `name` when VTOP gave one, else the course's name from another page, else `code`.
    fn name(&self, name: &str, code: &str) -> String {
        let (name, code) = (name.trim(), code.trim());
        if !name.is_empty() {
            return name.to_string();
        }
        self.names
            .get(code)
            .cloned()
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
        ATTENDANCE | MARKS | TIMETABLE | EXAMS | GRADES | CALENDAR | GENERAL | WEEKEND
    ) || page.starts_with(&format!("{ATTENDANCE_DETAIL}/"))
        || page.starts_with(&format!("{PLANS}/"))
}

/// A change recorded before [`FORMAT`] (title "Attendance posted", body "Course: …") in the
/// current shape; one it can't read stays as it was.
pub fn migrate(mut change: Change) -> Change {
    let what = change.title.trim().to_string();
    let body = change.body.trim().to_string();
    if what.contains("below 75") {
        change.urgent = true;
    }
    // "Exam scheduled" bodies are "<course> <exam>: <when>"; "Exam removed" "<course> <exam>".
    let exam = |rest: &str| -> Option<(String, String, String)> {
        let (head, tail) = rest.split_once(": ").unwrap_or((rest, ""));
        let (course, exam) = head.rsplit_once(' ')?;
        Some((course.to_string(), exam.to_string(), tail.to_string()))
    };
    let (subject, what, detail) = match what.as_str() {
        "Attendance corrected" => {
            let Some((code, rest)) = body.split_once(" on ") else {
                return change;
            };
            let lab = change
                .course_key
                .as_deref()
                .is_some_and(|k| k.ends_with(".lab"));
            (labelled(code, lab), what, rest.to_string())
        }
        "Exam scheduled" | "Exam schedule updated" | "Exam removed" => {
            let Some((course, paper, tail)) = exam(&body) else {
                return change;
            };
            let verb = match what.as_str() {
                "Exam scheduled" => "scheduled",
                "Exam removed" => "removed",
                _ => "updated",
            };
            (course, format!("{paper} {verb}"), tail)
        }
        "Attendance posted"
        | "Attendance below 75%"
        | "Attendance back at 75%"
        | "New marks published"
        | "Marks updated"
        | "Timetable changed"
        | "Grade published"
        | "Grade changed" => {
            let Some((course, rest)) = body.split_once(": ") else {
                return change;
            };
            let what = if what == "New marks published" {
                "New marks".to_string()
            } else {
                what
            };
            (course.to_string(), what, rest.to_string())
        }
        _ => return change,
    };
    change.urgent = change.urgent || what == "Attendance below 75%";
    change.title = subject;
    change.body = if detail.is_empty() {
        what
    } else {
        format!("{what} · {detail}")
    };
    change
}

/// `store` in the current format.
pub fn upgraded(mut store: ChangeStore) -> ChangeStore {
    if store.format < FORMAT {
        store.changes = store.changes.into_iter().map(migrate).collect();
        store.format = FORMAT;
    }
    store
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

/// Adds `drafts` newest first (skipping one seen within [`DEDUPE_MS`]); how many were added.
pub fn add(
    store: &mut ChangeStore,
    drafts: Vec<Draft>,
    semester: Option<&str>,
    at_ms: i64,
) -> usize {
    let mut fresh = Vec::new();
    for (n, d) in drafts.into_iter().enumerate() {
        let repeat = store
            .changes
            .iter()
            .take_while(|c| at_ms >= c.at_ms && at_ms.saturating_sub(c.at_ms) < DEDUPE_MS)
            .any(|c| {
                c.kind == d.kind
                    && c.title == d.title
                    && c.body == d.body
                    && c.course_key == d.course_key
            });
        if !repeat {
            fresh.push(Change {
                id: format!("{at_ms}-{n}"),
                kind: d.kind,
                at_ms,
                title: d.title,
                body: d.body,
                course_key: d.course_key,
                semester: semester.map(str::to_string),
                urgent: d.urgent,
            });
        }
    }
    let added = fresh.len();
    fresh.append(&mut store.changes);
    fresh.truncate(KEEP);
    store.changes = fresh;
    added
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
        ATTENDANCE => both(old, new).map(|(o, n)| attendance(o, n)),
        MARKS => both(old, new).map(|(o, n)| marks(&o, &n, context)),
        TIMETABLE => both(old, new).map(|(o, n)| timetable(&o, &n, context)),
        EXAMS => both(old, new).map(|(o, n)| exams(&o, &n, context)),
        GRADES => both(old, new).map(|(o, n)| grades(&o, &n, context)),
        CALENDAR => both(old, new).map(|(o, n)| calendar(&o, &n, context.today)),
        GENERAL => both(old, new).map(|(o, n)| general_outing(&o, &n)),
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

fn classes(n: i32) -> String {
    format!("{n} {}", if n == 1 { "class" } else { "classes" })
}

/// "Digital Image Processing (Lab)": attendance is per course and type.
pub fn labelled(name: &str, lab: bool) -> String {
    format!("{name} ({})", if lab { "Lab" } else { "Theory" })
}

fn label(course: &AttendanceCourse) -> String {
    let name = if course.name.trim().is_empty() {
        &course.code
    } else {
        &course.name
    };
    labelled(name.trim(), course.kind == ClassKind::Lab)
}

/// Per course: raw classes posted (more held) and VTOP debarment status changes, from the summary.
fn attendance(old: AttendanceData, new: AttendanceData) -> Vec<Draft> {
    let before: BTreeMap<String, AttendanceCourse> = Attendance::from(old)
        .courses
        .into_iter()
        .map(|c| (c.key.clone(), c))
        .collect();
    let mut out = Vec::new();
    for course in Attendance::from(new).courses {
        let Some(was) = before.get(&course.key) else {
            continue; // A course new to the list: nothing to compare.
        };
        let held = course.total - was.total;
        let present = (course.attended - was.attended).max(0);
        if course.debarred != was.debarred {
            let what = if course.debarred {
                "Debarred"
            } else {
                "No longer debarred"
            };
            let mut d = draft(
                ChangeKind::Attendance,
                &label(&course),
                what,
                &course.raw_debar_status,
                Some(course.key.clone()),
            );
            d.urgent = course.debarred;
            out.push(d);
        }
        if held <= 0 {
            continue;
        }
        let mut parts = Vec::new();
        let absent = (held - present).max(0);
        if present > 0 {
            parts.push(format!("{} present", classes(present)));
        }
        if absent > 0 {
            parts.push(format!("{} absent", classes(absent)));
        }
        if parts.is_empty() {
            parts.push(format!("{} posted", classes(held)));
        }
        if let Some(percent) = course.reported_percent {
            parts.push(format!("now {}%", percent.round()));
        }
        out.push(draft(
            ChangeKind::Attendance,
            &label(&course),
            "Attendance posted",
            &parts.join(", "),
            Some(course.key),
        ));
    }
    out
}

/// A posted class whose status changed (an absence turned on duty, say); new classes are
/// counted by the summary instead.
fn history(
    key: &str,
    old: &FullAttendanceData,
    new: &FullAttendanceData,
    context: &Context,
) -> Vec<Draft> {
    let posted = |status: &str| {
        let s = status.trim();
        !s.is_empty() && s != "-"
    };
    let before: BTreeMap<(String, String), &str> = old
        .records
        .iter()
        .map(|r| ((r.date.clone(), r.slot.clone()), r.status.as_str()))
        .collect();
    let (code, kind) = key.split_once('.').unwrap_or((key, "theory"));
    let subject = labelled(&context.name("", code), kind == "lab");
    new.records
        .iter()
        .filter_map(|r| {
            let was = *before.get(&(r.date.clone(), r.slot.clone()))?;
            (posted(was) && posted(&r.status) && !was.trim().eq_ignore_ascii_case(r.status.trim()))
                .then(|| {
                    let mut d = draft(
                        ChangeKind::Attendance,
                        &subject,
                        "Attendance corrected",
                        &format!(
                            "{}: {} → {}",
                            r.date.trim(),
                            was.trim().to_lowercase(),
                            r.status.trim().to_lowercase()
                        ),
                        Some(key.to_string()),
                    );
                    d.urgent = r.status.trim().eq_ignore_ascii_case("absent");
                    d
                })
        })
        .collect()
}

/// The attendance key a marks or exam row's course would have.
fn key_of(code: &str, course_type: &str) -> String {
    let lab =
        course_type.ends_with("LA") || course_type.ends_with("LO") || course_type.contains("Lab");
    format!("{}.{}", code.trim(), if lab { "lab" } else { "theory" })
}

/// The same score written two ways ("13" and "13.0") is no change.
fn same_score(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if (x - y).abs() < 1e-9)
}

/// A mark published (a new row, or a score where there was none) or changed.
fn marks(old: &MarksData, new: &MarksData, context: &Context) -> Vec<Draft> {
    let entry = |m: &MarksRecordEach| {
        if m.serial.trim().is_empty() {
            m.markstitle.clone()
        } else {
            m.serial.clone()
        }
    };
    let before: BTreeMap<String, BTreeMap<String, &MarksRecordEach>> = old
        .records
        .iter()
        .map(|c| {
            (
                format!("{}|{}", c.coursecode, c.coursetype),
                c.marks.iter().map(|m| (entry(m), m)).collect(),
            )
        })
        .collect();
    let mut out = Vec::new();
    for course in &new.records {
        let Some(was) = before.get(&format!("{}|{}", course.coursecode, course.coursetype)) else {
            continue;
        };
        let name = context.name(&course.coursetitle, &course.coursecode);
        let key = Some(key_of(&course.coursecode, &course.coursetype));
        for mark in &course.marks {
            let score = mark.scoredmark.trim();
            if score.is_empty() {
                continue;
            }
            let (title, max) = (mark.markstitle.trim(), mark.maxmarks.trim());
            match was.get(&entry(mark)).map(|prev| prev.scoredmark.trim()) {
                None | Some("") => out.push(draft(
                    ChangeKind::Marks,
                    &name,
                    "New marks",
                    &format!("{title} {score}/{max}"),
                    key.clone(),
                )),
                Some(prev) if !same_score(prev, score) => out.push(draft(
                    ChangeKind::Marks,
                    &name,
                    "Marks updated",
                    &format!("{title} {prev} → {score}/{max}"),
                    key.clone(),
                )),
                Some(_) => {
                    // The same score now counting for more or less of the course.
                    let Some(prev) = was.get(&entry(mark)) else {
                        continue;
                    };
                    let (from, to) = (prev.weightage.trim(), mark.weightage.trim());
                    if !from.is_empty() && !to.is_empty() && !same_score(from, to) {
                        out.push(draft(
                            ChangeKind::Marks,
                            &name,
                            "Weightage changed",
                            &format!("{title} {from} → {to}"),
                            key.clone(),
                        ));
                    }
                }
            }
        }
    }
    out
}

/// Spaces collapsed and upper case, so "CB  512" and "cb 512" are one room.
fn tidy(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

/// Per course: the slots added and removed, and a room change in place as one line.
fn timetable(old: &TimetableData, new: &TimetableData, context: &Context) -> Vec<Draft> {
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
    // Course code → (name, type, lines).
    let mut courses: BTreeMap<String, (String, String, Vec<String>)> = BTreeMap::new();
    let mut note = |s: &TimetableSlot, line: String| {
        courses
            .entry(s.course_code.trim().to_string())
            .or_insert_with(|| {
                (
                    context.name(&s.name, &s.course_code),
                    s.course_type.clone(),
                    Vec::new(),
                )
            })
            .2
            .push(line);
    };
    for (at, s) in &after {
        match before.get(at) {
            None => {
                let room = room(s);
                note(
                    s,
                    if room.is_empty() {
                        format!("+ {}", when(s))
                    } else {
                        format!("+ {} · {room}", when(s))
                    },
                );
            }
            Some(was) if room(was) != room(s) => {
                note(s, format!("{} room {} → {}", when(s), room(was), room(s)));
            }
            Some(_) => {}
        }
    }
    for (at, s) in &before {
        if !after.contains_key(at) {
            note(s, format!("− {}", when(s)));
        }
    }
    courses
        .into_iter()
        .map(|(code, (name, kind, lines))| {
            draft(
                ChangeKind::Timetable,
                &name,
                "Timetable changed",
                &lines.join(", "),
                Some(key_of(&code, &kind)),
            )
        })
        .collect()
}

/// A paper scheduled, removed, or with a new date, time, venue or seat.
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
                    format!("{}|{exam}", r.course_id),
                    (exam.to_string(), r.clone()),
                )
            })
            .collect()
    };
    let (before, after) = (papers(old), papers(new));
    let mut out = Vec::new();
    let name = |r: &ExamScheduleRecord| context.name(&r.course_name, &r.course_code);
    for (id, (exam, r)) in &after {
        let key = Some(key_of(&r.course_code, &r.course_type));
        let exam = exam.trim();
        match before.get(id) {
            None => {
                // Only what VTOP has posted ("-" or blank means not yet).
                let parts: Vec<&str> = [&r.exam_date, &r.exam_time, &r.venue]
                    .into_iter()
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty() && *s != "-")
                    .collect();
                let when = if parts.is_empty() {
                    "date not posted yet".to_string()
                } else {
                    parts.join(" · ")
                };
                out.push(draft(
                    ChangeKind::Exams,
                    &name(r),
                    &format!("{exam} scheduled"),
                    &when,
                    key,
                ));
            }
            Some((_, was)) => {
                let mut what = Vec::new();
                let unposted = |s: &str| matches!(s.trim(), "" | "-");
                if was.exam_date.trim() != r.exam_date.trim() {
                    what.push(if unposted(&was.exam_date) {
                        format!("date {}", r.exam_date.trim())
                    } else {
                        format!("date {} → {}", was.exam_date.trim(), r.exam_date.trim())
                    });
                }
                if was.exam_time.trim() != r.exam_time.trim() {
                    what.push(format!("time {}", r.exam_time.trim()));
                }
                if was.reporting_time.trim() != r.reporting_time.trim() {
                    what.push(format!("reporting {}", r.reporting_time.trim()));
                }
                if was.venue.trim() != r.venue.trim() {
                    what.push(format!("venue {}", r.venue.trim()));
                }
                if was.seat_location.trim() != r.seat_location.trim()
                    || was.seat_no.trim() != r.seat_no.trim()
                {
                    what.push(
                        format!("seat {} {}", r.seat_location.trim(), r.seat_no.trim())
                            .trim()
                            .to_string(),
                    );
                }
                if !what.is_empty() {
                    out.push(draft(
                        ChangeKind::Exams,
                        &name(r),
                        &format!("{exam} updated"),
                        &what.join(", "),
                        key,
                    ));
                }
            }
        }
    }
    for (id, (exam, r)) in &before {
        if !after.contains_key(id) {
            out.push(draft(
                ChangeKind::Exams,
                &name(r),
                &format!("{} removed", exam.trim()),
                "",
                Some(key_of(&r.course_code, &r.course_type)),
            ));
        }
    }
    out
}

/// A grade published (one where there was none) or changed.
fn grades(old: &GradeViewData, new: &GradeViewData, context: &Context) -> Vec<Draft> {
    let before: BTreeMap<&str, &str> = old
        .courses
        .iter()
        .map(|c| (c.course_id.as_str(), c.grade.trim()))
        .collect();
    new.courses
        .iter()
        .filter_map(|c| {
            let grade = c.grade.trim();
            if grade.is_empty() || grade == "-" {
                return None;
            }
            let name = context.name(&c.course_title, &c.course_code);
            let key = Some(key_of(&c.course_code, &c.course_type));
            let mut d = match before.get(c.course_id.as_str()).copied() {
                Some(was) if was == grade => return None,
                Some(was) if !was.is_empty() && was != "-" => draft(
                    ChangeKind::Grades,
                    &name,
                    "Grade changed",
                    &format!("{was} → {grade}"),
                    key,
                ),
                // A course new to the list with a grade, or a grade where there was none.
                _ => draft(ChangeKind::Grades, &name, "Grade published", grade, key),
            };
            d.urgent = grade.eq_ignore_ascii_case("F") || grade.eq_ignore_ascii_case("N");
            Some(d)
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

/// A request VTOP decided or changed (pending to accepted, say). New requests are the student's
/// own and old ones dropping off the list are no news.
fn outing_status(
    subject: &str,
    before: &BTreeMap<String, String>,
    now: &[(String, String, String)],
) -> Vec<Draft> {
    now.iter()
        .filter_map(|(serial, status, about)| {
            let was = before.get(serial)?;
            (!was.trim().eq_ignore_ascii_case(status.trim())).then(|| {
                let status = status.trim();
                let mut d = draft(ChangeKind::Outing, subject, status, about, None);
                let lower = status.to_lowercase();
                d.urgent = lower.contains("reject") || lower.contains("cancel");
                d
            })
        })
        .collect()
}

fn general_outing(old: &GeneralOutingData, new: &GeneralOutingData) -> Vec<Draft> {
    let before = old
        .records
        .iter()
        .map(|r| (r.serial.clone(), r.status.clone()))
        .collect();
    let now: Vec<_> = new
        .records
        .iter()
        .map(|r| {
            let about = format!("{}, {}", r.place.trim(), day_label(&r.from_date));
            (r.serial.clone(), r.status.clone(), about)
        })
        .collect();
    outing_status("General outing", &before, &now)
}

fn weekend_outing(old: &WeekendOutingData, new: &WeekendOutingData) -> Vec<Draft> {
    let before = old
        .records
        .iter()
        .map(|r| (r.serial.clone(), r.status.clone()))
        .collect();
    let now: Vec<_> = new
        .records
        .iter()
        .map(|r| {
            let about = format!("{}, {}", r.place.trim(), day_label(&r.date));
            (r.serial.clone(), r.status.clone(), about)
        })
        .collect();
    outing_status("Weekend outing", &before, &now)
}

/// Files the course plan lists now that it did not before (by download path).
fn files(old: &CoursePageDetail, new: &CoursePageDetail, context: &Context) -> Vec<Draft> {
    let paths = |d: &CoursePageDetail| -> BTreeSet<String> {
        d.lectures
            .iter()
            .flat_map(|l| l.materials.iter().map(|m| m.path.clone()))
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
                (m.path.clone(), shown.to_string())
            })
        })
        .filter(|(path, _)| !before.contains(path) && seen.insert(path.clone()))
        .map(|(_, shown)| shown)
        .collect();
    if added.is_empty() {
        return Vec::new();
    }
    let class = &new.class;
    let what = if added.len() == 1 {
        "New file".to_string()
    } else {
        format!("{} new files", added.len())
    };
    let mut shown: Vec<String> = added.iter().take(3).cloned().collect();
    if added.len() > 3 {
        shown.push("…".into());
    }
    vec![draft(
        ChangeKind::Files,
        &context.name(&class.course_title, &class.course_code),
        &what,
        &shown.join(", "),
        Some(key_of(&class.course_code, &class.course_type)),
    )]
}

/// Days from today on whose entries changed: one change listing them.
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
            let note = e.note.trim();
            let text = if note.is_empty() {
                e.kind.trim().to_string()
            } else {
                format!("{} ({note})", e.kind.trim())
            };
            let list = out.entry(day).or_default();
            if !list.contains(&text) {
                list.push(text);
            }
        }
        out.into_iter()
            .map(|(day, mut list)| {
                list.sort();
                (day, list.join(", "))
            })
            .collect()
    };
    let (before, after) = (days(old), days(new));
    let mut lines = Vec::new();
    for (day, text) in &after {
        let when = format_day(*day, "EEE d MMM");
        match before.get(day) {
            None => lines.push(format!("{when}: {text}")),
            Some(was) if was != text => lines.push(format!("{when}: {was} → {text}")),
            Some(_) => {}
        }
    }
    for (day, was) in &before {
        if !after.contains_key(day) {
            lines.push(format!("{}: {was} removed", format_day(*day, "EEE d MMM")));
        }
    }
    if lines.is_empty() {
        return Vec::new();
    }
    let what = if lines.len() == 1 {
        "Day changed".to_string()
    } else {
        format!("{} days changed", lines.len())
    };
    vec![draft(
        ChangeKind::Calendar,
        "Academic calendar",
        &what,
        &lines.join("; "),
        None,
    )]
}

#[cfg(test)]
mod tests {
    use serde::Serialize;
    use vtop_proto::types::{
        AttendanceRecord, ClassKind as RawClassKind, ExamScheduleRecord, FullAttendanceRecord,
        GradeCourseRecord, MarksRecord, MarksRecordEach, PerExamScheduleRecord, TimetableSlot,
    };

    use super::*;

    fn json(value: &impl Serialize) -> Vec<u8> {
        serde_json::to_vec(value).unwrap()
    }

    fn dt(page: &str, old: &[u8], new: &[u8]) -> Vec<Draft> {
        detect(page, old, new, &Context::default())
    }

    fn att(attended: &str, total: &str, percent: &str) -> AttendanceData {
        AttendanceData {
            records: vec![AttendanceRecord {
                serial: "1".into(),
                category: String::new(),
                course_name: "CSE4007 - Digital Image Processing".into(),
                course_code: "CSE4007".into(),
                course_type: "ETH".into(),
                faculty_detail: String::new(),
                classes_attended: attended.into(),
                total_classes: total.into(),
                attendance_percentage: percent.into(),
                attendence_fat_cat: String::new(),
                debar_status: String::new(),
                course_id: "AM_CSE4007".into(),
            }],
            semester_id: "S".into(),
            update_time: 0,
        }
    }

    #[test]
    fn attendance_posted_is_verbatim() {
        let posted = dt(
            ATTENDANCE,
            &json(&att("30", "36", "84%")),
            &json(&att("31", "38", "82%")),
        );
        assert_eq!(posted.len(), 1);
        assert_eq!(posted[0].title, "Digital Image Processing (Theory)");
        assert_eq!(
            posted[0].body,
            "Attendance posted · 1 class present, 1 class absent, now 82%"
        );
        assert_eq!(posted[0].course_key.as_deref(), Some("CSE4007.theory"));
        assert!(!posted[0].urgent);

        let down = dt(
            ATTENDANCE,
            &json(&att("27", "36", "75%")),
            &json(&att("27", "37", "73%")),
        );
        assert_eq!(down[0].body, "Attendance posted · 1 class absent, now 73%");
        assert!(!down[0].urgent);

        let mut lab_old = att("18", "20", "");
        lab_old.records[0].course_type = "ELA".into();
        let mut lab_new = att("20", "22", "");
        lab_new.records[0].course_type = "ELA".into();
        let lab = dt(ATTENDANCE, &json(&lab_old), &json(&lab_new));
        assert_eq!(lab[0].body, "Attendance posted · 2 classes present");
    }

    #[test]
    fn debarred_is_its_own_change() {
        let mut debarred = att("20", "36", "56%");
        debarred.records[0].debar_status = "FAT : Debarred".into();
        let out = dt(ATTENDANCE, &json(&att("20", "36", "56%")), &json(&debarred));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].body, "Debarred · FAT : Debarred");
        assert!(out[0].urgent);
        let back = dt(ATTENDANCE, &json(&debarred), &json(&att("20", "36", "56%")));
        assert_eq!(back[0].body, "No longer debarred");
    }

    #[test]
    fn unchanged_data_records_nothing() {
        let a = json(&att("30", "36", "84%"));
        assert!(dt(ATTENDANCE, &a, &a).is_empty());
        let t = json(&tt(vec![slot("MON", "08:00", "321")]));
        assert!(dt(TIMETABLE, &t, &t).is_empty());
        assert!(dt("unknown.json", &a, &a).is_empty());
    }

    #[test]
    fn history_corrections() {
        let rec = |status: &str| FullAttendanceRecord {
            serial: "1".into(),
            date: "03-Nov-2026".into(),
            slot: "B2".into(),
            day_time: String::new(),
            status: status.into(),
            remark: String::new(),
        };
        let data = |status: &str| FullAttendanceData {
            records: vec![rec(status)],
            semester_id: "S".into(),
            update_time: 0,
            course_id: "AM_CSE4007".into(),
            course_type: "ETH".into(),
        };
        let page = format!("{ATTENDANCE_DETAIL}/CSE4007.theory.json");
        let fixed = dt(&page, &json(&data("Absent")), &json(&data("On Duty")));
        assert_eq!(fixed.len(), 1);
        assert_eq!(fixed[0].title, "CSE4007 (Theory)");
        assert_eq!(
            fixed[0].body,
            "Attendance corrected · 03-Nov-2026: absent → on duty"
        );
        let named = Context {
            names: [(
                "CSE4007".to_string(),
                "Digital Image Processing".to_string(),
            )]
            .into(),
            today: 0,
        };
        let fixed = detect(
            &page,
            &json(&data("Absent")),
            &json(&data("On Duty")),
            &named,
        );
        assert_eq!(fixed[0].title, "Digital Image Processing (Theory)");
        assert!(dt(&page, &json(&data("")), &json(&data("Present"))).is_empty());
    }

    fn marks_of(score: &str, titles: &[&str]) -> MarksData {
        MarksData {
            records: vec![MarksRecord {
                serial: "1".into(),
                coursecode: "CSE4007".into(),
                coursetitle: "Digital Image Processing".into(),
                coursetype: "ETH".into(),
                faculity: String::new(),
                slot: String::new(),
                marks: titles
                    .iter()
                    .enumerate()
                    .map(|(i, t)| MarksRecordEach {
                        serial: format!("{}", i + 1),
                        markstitle: (*t).into(),
                        maxmarks: "50".into(),
                        weightage: String::new(),
                        status: String::new(),
                        scoredmark: score.into(),
                        weightagemark: String::new(),
                        remark: String::new(),
                    })
                    .collect(),
            }],
            semester_id: "S".into(),
            update_time: 0,
        }
    }

    #[test]
    fn marks_published_and_updated() {
        let new = dt(
            MARKS,
            &json(&marks_of("40", &["CAT-1"])),
            &json(&marks_of("40", &["CAT-1", "CAT-2"])),
        );
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].title, "Digital Image Processing");
        assert_eq!(new[0].body, "New marks · CAT-2 40/50");
        let filled = dt(
            MARKS,
            &json(&marks_of("", &["CAT-1"])),
            &json(&marks_of("41", &["CAT-1"])),
        );
        assert_eq!(filled[0].body, "New marks · CAT-1 41/50");
        let changed = dt(
            MARKS,
            &json(&marks_of("40", &["CAT-1"])),
            &json(&marks_of("42", &["CAT-1"])),
        );
        assert_eq!(changed[0].body, "Marks updated · CAT-1 40 → 42/50");
        let mut reweighed = marks_of("40", &["CAT-1"]);
        reweighed.records[0].marks[0].weightage = "15".into();
        let mut was = marks_of("40", &["CAT-1"]);
        was.records[0].marks[0].weightage = "10".into();
        let out = dt(MARKS, &json(&was), &json(&reweighed));
        assert_eq!(out[0].body, "Weightage changed · CAT-1 10 → 15");
        assert!(
            dt(
                MARKS,
                &json(&marks_of("40", &["CAT-1"])),
                &json(&marks_of("40.0", &["CAT-1"]))
            )
            .is_empty()
        );
        assert!(
            dt(
                MARKS,
                &json(&marks_of("", &["CAT-1"])),
                &json(&marks_of("", &["CAT-1", "CAT-2"]))
            )
            .is_empty()
        );
    }

    fn slot(day: &str, start: &str, room: &str) -> TimetableSlot {
        TimetableSlot {
            serial: String::new(),
            day: day.into(),
            slot: "A1".into(),
            course_code: "CSE4007".into(),
            course_type: "ETH".into(),
            room_no: room.into(),
            block: "CB".into(),
            start_time: start.into(),
            end_time: String::new(),
            name: "Digital Image Processing".into(),
            kind: RawClassKind::Theory,
            faculty: String::new(),
            credits: String::new(),
        }
    }

    fn tt(slots: Vec<TimetableSlot>) -> TimetableData {
        TimetableData {
            slots,
            courses: vec![],
            semester_id: "S".into(),
            update_time: 0,
        }
    }

    #[test]
    fn timetable_moves_are_one_change_per_course() {
        let moved = dt(
            TIMETABLE,
            &json(&tt(vec![slot("MON", "08:00", "321")])),
            &json(&tt(vec![slot("MON", "08:00", "512")])),
        );
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].title, "Digital Image Processing");
        assert_eq!(
            moved[0].body,
            "Timetable changed · MON 08:00 room CB 321 → CB 512"
        );
        let mut spaced = slot("MON", "08:00", " 321 ");
        spaced.block = "cb".into();
        assert!(
            dt(
                TIMETABLE,
                &json(&tt(vec![slot("MON", "08:00", "321")])),
                &json(&tt(vec![spaced]))
            )
            .is_empty()
        );
        let added = dt(
            TIMETABLE,
            &json(&tt(vec![slot("MON", "08:00", "321")])),
            &json(&tt(vec![
                slot("MON", "08:00", "321"),
                slot("TUE", "09:00", "321"),
            ])),
        );
        assert_eq!(added[0].body, "Timetable changed · + TUE 09:00 · CB 321");
    }

    fn exam(date: &str, venue: &str) -> ExamScheduleData {
        ExamScheduleData {
            exams: vec![PerExamScheduleRecord {
                records: vec![ExamScheduleRecord {
                    serial: String::new(),
                    slot: String::new(),
                    course_name: "Digital Image Processing".into(),
                    course_code: "CSE4007".into(),
                    course_type: "ETH".into(),
                    course_id: "AM_CSE4007".into(),
                    exam_date: date.into(),
                    exam_session: String::new(),
                    reporting_time: String::new(),
                    exam_time: "10:00".into(),
                    venue: venue.into(),
                    seat_location: String::new(),
                    seat_no: String::new(),
                }],
                exam_type: "FAT".into(),
            }],
            semester_id: "S".into(),
            update_time: 0,
        }
    }

    #[test]
    fn exams_added_changed_removed() {
        let empty = ExamScheduleData {
            exams: vec![],
            semester_id: "S".into(),
            update_time: 0,
        };
        let added = dt(EXAMS, &json(&empty), &json(&exam("16-Nov-2026", "")));
        assert_eq!(added[0].title, "Digital Image Processing");
        assert_eq!(added[0].body, "FAT scheduled · 16-Nov-2026 · 10:00");
        let unposted = dt(EXAMS, &json(&empty), &json(&exam("-", "-")));
        assert_eq!(unposted[0].body, "FAT scheduled · 10:00");
        let moved = dt(
            EXAMS,
            &json(&exam("16-Nov-2026", "")),
            &json(&exam("18-Nov-2026", "CB 101")),
        );
        assert_eq!(
            moved[0].body,
            "FAT updated · date 16-Nov-2026 → 18-Nov-2026, venue CB 101"
        );
        let posted = dt(
            EXAMS,
            &json(&exam("-", "")),
            &json(&exam("16-Nov-2026", "")),
        );
        assert_eq!(posted[0].body, "FAT updated · date 16-Nov-2026");
        let removed = dt(EXAMS, &json(&exam("16-Nov-2026", "")), &json(&empty));
        assert_eq!(removed[0].body, "FAT removed");
    }

    fn grade(g: &str) -> GradeViewData {
        GradeViewData {
            courses: vec![GradeCourseRecord {
                serial: String::new(),
                course_code: "CSE4007".into(),
                course_title: "Digital Image Processing".into(),
                course_type: "ETH".into(),
                grading_type: String::new(),
                grand_total: String::new(),
                grade: g.into(),
                course_id: "AM_CSE4007".into(),
            }],
            semesters: vec![],
            semester_id: "S".into(),
            update_time: 0,
        }
    }

    #[test]
    fn grades_published_and_changed() {
        let out = dt(GRADES, &json(&grade("")), &json(&grade("A")));
        assert_eq!(
            (out[0].title.as_str(), out[0].body.as_str()),
            ("Digital Image Processing", "Grade published · A")
        );
        let out = dt(GRADES, &json(&grade("B")), &json(&grade("A")));
        assert_eq!(out[0].body, "Grade changed · B → A");
        assert!(dt(GRADES, &json(&grade("")), &json(&grade("F")))[0].urgent);
        assert!(dt(GRADES, &json(&grade("A")), &json(&grade("A"))).is_empty());
    }

    fn general(status: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "student": null, "notice": "", "out_hours": [], "in_hours": [],
            "place_max_length": 0, "purpose_max_length": 0, "max_days_ahead": 0,
            "max_days_away": 0, "update_time": 0,
            "records": [{
                "serial": "7", "place": "Vijayawada", "purpose": "", "from_date": "2026-11-22",
                "from_time": "", "to_date": "", "to_time": "", "status": status, "pass_id": "",
            }],
        }))
        .unwrap()
    }

    #[test]
    fn outings_decided() {
        let out = dt(GENERAL, &general("Pending"), &general("Accepted"));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, ChangeKind::Outing);
        assert_eq!(out[0].title, "General outing");
        assert_eq!(out[0].body, "Accepted · Vijayawada, Sun 22 Nov");
        assert!(!out[0].urgent);
        assert!(dt(GENERAL, &general("Pending"), &general("Rejected"))[0].urgent);
        assert!(dt(GENERAL, &general("Pending"), &general("pending")).is_empty());
    }

    fn plan(paths: &[&str]) -> Vec<u8> {
        let lectures: Vec<_> = paths
            .iter()
            .map(|p| {
                serde_json::json!({
                    "serial": "1", "date": "", "day": "", "topic": format!("Topic {p}"),
                    "materials": [{ "label": "Download", "path": p }],
                })
            })
            .collect();
        serde_json::to_vec(&serde_json::json!({
            "semester_id": "S", "course_id": "AM_CSE4007", "all_materials_path": "",
            "general_materials_path": "", "syllabus_path": "", "has_course_plan": true,
            "update_time": 0, "lectures": lectures,
            "class": {
                "class_id": "C1", "erp_id": "", "class_group": "", "course_code": "CSE4007",
                "course_title": "Digital Image Processing", "course_type": "Embedded Theory",
                "slot": "", "faculty": "", "faculty_school": "",
            },
        }))
        .unwrap()
    }

    #[test]
    fn new_course_files() {
        let page = format!("{PLANS}/C1.json");
        let out = dt(&page, &plan(&["a"]), &plan(&["a", "b", "c"]));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].title, "Digital Image Processing");
        assert_eq!(out[0].body, "2 new files · Topic b, Topic c");
        assert!(dt(&page, &plan(&["a", "b"]), &plan(&["a"])).is_empty());
    }

    fn cal(entries: &[(&str, &str, &str)]) -> Vec<u8> {
        let entries: Vec<_> = entries
            .iter()
            .map(|(date, kind, note)| {
                serde_json::json!({
                    "date": date, "kind": kind, "group": "General (Semester)", "note": note,
                })
            })
            .collect();
        serde_json::to_vec(&serde_json::json!({
            "entries": entries, "semester_id": "S", "update_time": 0,
        }))
        .unwrap()
    }

    #[test]
    fn calendar_days_from_today_on() {
        let context = Context {
            names: BTreeMap::new(),
            today: epoch_day("2026-11-21").unwrap(),
        };
        let old = cal(&[
            ("2026-11-10", "Instructional Day", ""),
            ("2026-11-22", "Instructional Day", ""),
        ]);
        let new = cal(&[
            ("2026-11-10", "Holiday", ""),
            ("2026-11-22", "Holiday", "Deepavali"),
        ]);
        let out = detect(CALENDAR, &old, &new, &context);
        assert_eq!(out.len(), 1, "a past day is no news");
        assert_eq!(out[0].title, "Academic calendar");
        assert_eq!(
            out[0].body,
            "Day changed · Sun 22 Nov: Instructional Day → Holiday (Deepavali)"
        );
        assert!(detect(CALENDAR, &new, &new, &context).is_empty());
    }

    #[test]
    fn old_changes_read_subject_first() {
        let old = |title: &str, body: &str, key: Option<&str>| Change {
            id: "1".into(),
            kind: ChangeKind::Attendance,
            at_ms: 1,
            title: title.into(),
            body: body.into(),
            course_key: key.map(str::to_string),
            semester: Some("S".into()),
            urgent: false,
        };
        let c = migrate(old(
            "Attendance below 75%",
            "Digital Image Processing (Theory): 1 class absent, now 74%",
            None,
        ));
        assert_eq!(c.title, "Digital Image Processing (Theory)");
        assert_eq!(c.body, "Attendance below 75% · 1 class absent, now 74%");
        assert!(c.urgent);
        let c = migrate(old(
            "Attendance corrected",
            "CSE4007 on 03-Nov-2026: absent → on duty",
            Some("CSE4007.lab"),
        ));
        assert_eq!(c.title, "CSE4007 (Lab)");
        assert_eq!(
            c.body,
            "Attendance corrected · 03-Nov-2026: absent → on duty"
        );
        let c = migrate(old(
            "Exam scheduled",
            "Digital Image Processing FAT: 16-Nov-2026 · 10:00",
            None,
        ));
        assert_eq!(c.title, "Digital Image Processing");
        assert_eq!(c.body, "FAT scheduled · 16-Nov-2026 · 10:00");
        let c = migrate(old("Exam removed", "Digital Image Processing FAT", None));
        assert_eq!(c.body, "FAT removed");
        let c = migrate(old(
            "New marks published",
            "Digital Image Processing: CAT-2 40/50",
            None,
        ));
        assert_eq!(c.body, "New marks · CAT-2 40/50");
        let legacy = migrate(old("Attendance below 75%", "now 74%", None));
        assert!(legacy.urgent);
        let new = old("General outing", "Accepted · Vijayawada, Sun 22 Nov", None);
        assert_eq!(migrate(new.clone()), new);
        let store = upgraded(ChangeStore {
            changes: vec![old(
                "Grade changed",
                "Digital Image Processing: B → A",
                None,
            )],
            ..ChangeStore::default()
        });
        assert_eq!(store.format, FORMAT);
        assert_eq!(store.changes[0].body, "Grade changed · B → A");
        assert_eq!(upgraded(store).changes[0].body, "Grade changed · B → A");
    }

    #[test]
    fn store_primes_dedupes_and_trims() {
        let mut store = ChangeStore::default();
        assert!(!prime(&mut store, Some("S"), Some("S"), ATTENDANCE));
        assert!(prime(&mut store, Some("S"), Some("S"), ATTENDANCE));
        assert!(!prime(&mut store, Some("T"), Some("T"), ATTENDANCE));
        assert!(!prime(&mut store, Some("T"), None, GENERAL));
        assert!(store.primed.contains(&format!("-/{GENERAL}")));
        let d = |body: &str| draft(ChangeKind::Marks, "Course", body, "", None);
        assert_eq!(add(&mut store, vec![d("a")], Some("S"), 1_000), 1);
        assert_eq!(add(&mut store, vec![d("a"), d("b")], Some("S"), 2_000), 1);
        assert_eq!(store.changes[0].body, "b");
        for n in 0..200 {
            add(
                &mut store,
                vec![d(&format!("change {n}"))],
                Some("S"),
                10_000_000 + n,
            );
        }
        trim(&mut store, 4_000);
        assert!(serde_json::to_vec(&store).unwrap().len() <= 4_000);
        assert!(!store.changes.is_empty());
        assert_eq!(store.changes[0].body, "change 199", "the newest stays");
    }

    #[test]
    fn change_semester_reads_and_writes_as_older_apps_did() {
        let change = |semester: Option<&str>| Change {
            id: "1-0".into(),
            kind: ChangeKind::Outing,
            at_ms: 1,
            title: "General outing".into(),
            body: "Approved".into(),
            course_key: None,
            semester: semester.map(str::to_string),
            urgent: false,
        };
        let outing = r#"{"id":"1-0","kind":"Outing","at_ms":1,"title":"General outing","body":"Approved","course_key":null,"semester":"-","urgent":false}"#;
        assert_eq!(serde_json::to_string(&change(None)).unwrap(), outing);
        assert_eq!(
            serde_json::from_str::<Change>(outing).unwrap(),
            change(None)
        );
        let picked = outing.replace(r#""semester":"-""#, r#""semester":"S""#);
        assert_eq!(serde_json::to_string(&change(Some("S"))).unwrap(), picked);
        assert_eq!(
            serde_json::from_str::<Change>(&picked).unwrap(),
            change(Some("S"))
        );
        let empty = outing.replace(r#""semester":"-""#, r#""semester":"""#);
        assert_eq!(
            serde_json::from_str::<Change>(&empty).unwrap(),
            change(None)
        );
    }
}
