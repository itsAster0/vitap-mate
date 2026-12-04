//! What's on now and next, in India time, from the saved timetable, exam schedule, attendance
//! and mess timings: one answer for the live updates, In class, the widgets, the Quick Settings
//! tile, the Mess or exams tab, the assistant and the phone calendar. Kotlin only draws it and
//! does the Android part (notifications, the Do Not Disturb rule, the alarm at `wake_at_ms`).

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use tracing::info;

use crate::{Core, traced_sync};
use vmate_domain::pages::calendar_diff::{CalendarDiff, CalendarRow, SyncEvent, calendar_diff};
use vmate_domain::pages::exams::{ExamGroup, ScheduledPaper};
use vmate_domain::pages::mess_menu::{Meal, current_or_next_meal, window_at as window};
use vmate_domain::pages::outing::{OutingRequest, OutingStanding};
use vmate_domain::pages::records::{
    AttendanceCourse, CalendarMark, ClassDay, ClassKind, ClassSlot,
};

impl Core {
    /// [`ist_at`](vmate_domain::pages::records::ist_at) now, by the runtime's clock.
    pub(crate) fn ist_now(&self) -> (i32, i32) {
        vmate_domain::pages::records::ist_at(self.shared.runtime.clock().now_ms())
    }
}
use vmate_domain::policy::settings_rows::MealWindow;
use vmate_domain::policy::settings_rows::Settings;

const DAY: i32 = 1440;
const DAY_MS: i64 = 86_400_000;
const IST_MS: i64 = 19_800_000;
/// Days ahead the next class and In class look.
const AHEAD: i32 = 8;
/// The Mess or exams tab shows a meal from this many minutes before it is served.
const MEAL_LEAD: i32 = 30;
/// Exams show (the tab, the live update) from this many minutes before a paper.
const EXAM_LEAD: i32 = 60;
/// The tab leaves Exams this many minutes after a paper starts.
const EXAM_TAIL: i32 = 20;
/// The live update shows the next class from this many minutes before the day's first.
const CLASS_LEAD: i32 = 30;
/// A live paper's length when VTOP gives no end and no paper of its exam has one.
const EXAM_LENGTH: i32 = 90;
/// A paper's length without an end, for In class and the calendar.
const EXAM_SITTING: i32 = 180;
/// How often the live update's bar moves on.
const TICK: i32 = 5;
/// Days of classes the phone calendar gets.
const CALENDAR_DAYS: i32 = 14;
const OUTINGS_FILE: &str = "live_outings.json";

/// The class on now, else the next one within a week.
#[expect(
    clippy::large_enum_variant,
    reason = "built once per answer, crosses UniFFI by value"
)]
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ClassUp {
    NoTimetable,
    NoneAhead,
    /// `slot` on `day` (days since 1970, India), on now or later; `classes` are that day's.
    Up {
        day: i32,
        slot: ClassSlot,
        on_now: bool,
        classes: Vec<ClassSlot>,
    },
}

/// A dated paper of exam `exam` ("CAT-II"), on `day`; `end` (minutes since midnight) falls back
/// on the exam's paper length. Times are unix ms, None without a time.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct NowPaper {
    pub exam: String,
    pub paper: ScheduledPaper,
    pub day: i32,
    pub end: Option<i32>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

/// The paper the live update shows, from `from_ms` (an hour before it starts) to its end.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ExamNow {
    pub paper: NowPaper,
    pub from_ms: i64,
}

/// A course's attendance advice for its class, when it is close to 75%.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClassAdvice {
    pub text: String,
    /// No class to spare (or debarred), else one or two.
    pub danger: bool,
}

/// The live update's class: on now (`then` the next one today), or next, its bar running from
/// `from_ms` to `to_ms`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LiveClass {
    pub slot: ClassSlot,
    pub on_now: bool,
    pub then: Option<ClassSlot>,
    pub from_ms: i64,
    pub to_ms: i64,
    pub advice: Option<ClassAdvice>,
}

/// The meal being served, else the next one (tomorrow's breakfast after dinner), on `day`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MealNow {
    pub meal: Meal,
    pub day: i32,
    pub started: bool,
    /// Breakfast to Dinner.
    pub windows: Vec<MealWindow>,
}

/// What the Mess or exams tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NowTab {
    /// From an hour before a paper today until 20 minutes into it (all day for one without a time).
    Exams,
    /// From half an hour before a meal until it ends, with a mess menu set.
    Meal {
        meal: Meal,
    },
    Menu,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Now {
    /// Days since 1970 and minutes since midnight, in India.
    pub today: i32,
    pub minute: i32,
    pub class_up: ClassUp,
    pub live_class: Option<LiveClass>,
    pub exam_now: Option<ExamNow>,
    /// Dated papers not over yet, soonest first; None without a saved schedule.
    pub papers_ahead: Option<Vec<NowPaper>>,
    pub meal: MealNow,
    pub tab: NowTab,
    /// In class: the class or exam (from its reporting time) on now.
    pub quiet: Option<String>,
    /// When this answer next changes for the live update or In class (as they are set), unix ms.
    pub wake_at_ms: Option<i64>,
}

/// What the live updates do about an outing request (keyed `<kind>.<key>`).
#[expect(
    clippy::large_enum_variant,
    reason = "a few per look, crosses UniFFI by value"
)]
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum OutingUpdate {
    Show { key: String, request: OutingRequest },
    Hide { key: String },
}

#[uniffi::export]
impl Core {
    /// What's on at `at_ms` (unix ms).
    pub fn now(&self, flow: String, at_ms: i64) -> Now {
        let inputs = self.now_inputs(&flow, at_ms);
        let now = now_of(at_ms, &inputs);
        info!(
            classes = inputs.days.as_ref().map(Vec::len),
            papers = now.papers_ahead.as_ref().map(Vec::len),
            live = now.live_class.is_some(),
            exam = now.exam_now.is_some(),
            quiet = now.quiet.is_some(),
            wake_in_min = now.wake_at_ms.map(|w| (w - at_ms) / 60_000),
            "now"
        );
        now
    }

    /// The Mess or exams tab at `at_ms` (unix ms): reads only the exam schedule.
    pub fn now_tab(&self, flow: String, at_ms: i64) -> NowTab {
        let (today, minute) = ist(at_ms);
        let groups = self
            .cached_exams(flow.clone(), String::new())
            .map(|e| e.groups)
            .unwrap_or_default();
        let menu = self.docs_active_mess_menu(flow).is_some();
        tab_of(
            today,
            minute,
            &groups,
            &self.settings().mess_windows(),
            menu,
        )
    }

    /// What the phone calendar sync writes over `rows` at `at_ms`: the next two weeks of
    /// classes, the dated papers and the academic calendar's holidays, exam and no-class days.
    pub fn calendar_plan(&self, flow: String, at_ms: i64, rows: Vec<CalendarRow>) -> CalendarDiff {
        let (today, _) = ist(at_ms);
        let days = self
            .scheduled_days(&flow, today, CALENDAR_DAYS)
            .unwrap_or_default();
        let groups = self
            .cached_exams(flow.clone(), String::new())
            .map(|e| e.groups)
            .unwrap_or_default();
        let marked: Vec<_> = (self
            .cached_calendar(flow, String::new())
            .map(|c| c.months)
            .unwrap_or_default())
        .into_iter()
        .flat_map(|m| m.days)
        .filter_map(|d| Some((d.day, d.mark?, d.title, d.label)))
        .collect();
        let wanted = calendar_events(&days, &groups, marked);
        let events = wanted.len();
        let diff = calendar_diff(rows, wanted, at(today, 0));
        info!(events, "calendar plan");
        diff
    }

    /// The cached outing requests against the last look: one pending for a trip still ahead
    /// (VTOP keeps old ones pending) shows, one that went from pending to decided shows its
    /// outcome, one gone (cancelled) or pending without a trip ahead goes.
    pub fn outing_updates(&self, flow: String) -> Vec<OutingUpdate> {
        traced_sync("outing_updates", &flow, || {
            let requests: Vec<OutingRequest> = (self.cached_general_outing(flow.clone()))
                .map(|o| o.requests)
                .unwrap_or_default()
                .into_iter()
                .chain(
                    self.cached_weekend_outing(flow.clone())
                        .map(|o| o.requests)
                        .unwrap_or_default(),
                )
                .collect();
            let seen = self.read::<SeenOutings>(OUTINGS_FILE);
            let (updates, now) = outing_updates(seen, requests);
            self.write_plain(OUTINGS_FILE, &now);
            info!(updates = updates.len(), "outing updates");
            Ok(updates)
        })
        .unwrap_or_default()
    }
}

impl Core {
    /// Classes per day from `from` for `count` days, in start order; None without a saved
    /// timetable. With calculated insights the academic calendar applies, else the weekday's.
    pub(crate) fn scheduled_days(
        &self,
        flow: &str,
        from: i32,
        count: i32,
    ) -> Option<Vec<(i32, Vec<ClassSlot>)>> {
        let timetable = self.cached_timetable(flow.to_owned())?;
        let mut days: Vec<(i32, Vec<ClassSlot>)> = if self.settings().calculated_insights {
            self.timetable_days(flow.to_owned(), from, count)
                .into_iter()
                .map(|d| {
                    let slots = d.classes.into_iter().filter(|c| c.state != ClassDay::Off);
                    (d.day, slots.map(|c| c.slot).collect())
                })
                .collect()
        } else {
            (from..from + count)
                .map(|day| {
                    // Slots count weekdays from Monday, `dates::weekday` from Sunday.
                    let weekday = (i32::from(vtop_core::dates::weekday(i64::from(day))) + 6) % 7;
                    let slots = timetable.slots.iter().filter(|s| s.day == weekday);
                    (day, slots.cloned().collect())
                })
                .collect()
        };
        for (_, slots) in &mut days {
            slots.sort_by_key(|s| s.start);
        }
        Some(days)
    }

    fn now_inputs(&self, flow: &str, at_ms: i64) -> Inputs {
        let settings = self.settings();
        let attendance = if settings.calculated_insights {
            (self
                .cached_attendance(flow.to_owned())
                .map(|a| a.courses)
                .unwrap_or_default())
            .into_iter()
            .map(|c| (c.key.clone(), c))
            .collect()
        } else {
            HashMap::new()
        };
        Inputs {
            mess_menu: self.docs_active_mess_menu(flow.to_owned()).is_some(),
            days: self.scheduled_days(flow, ist(at_ms).0, AHEAD),
            exams: self
                .cached_exams(flow.to_owned(), String::new())
                .map(|e| e.groups),
            attendance,
            settings,
        }
    }
}

/// What [`now_of`] reads.
pub(crate) struct Inputs {
    pub(crate) days: Option<Vec<(i32, Vec<ClassSlot>)>>,
    pub(crate) exams: Option<Vec<ExamGroup>>,
    /// By `AttendanceCourse::key`; empty without calculated insights.
    pub(crate) attendance: HashMap<String, AttendanceCourse>,
    pub(crate) settings: Settings,
    /// Whether a mess menu is set: without one the tab never names a meal.
    pub(crate) mess_menu: bool,
}

pub(crate) fn now_of(at_ms: i64, inputs: &Inputs) -> Now {
    let (today, minute) = ist(at_ms);
    let days = inputs.days.as_deref().unwrap_or_default();
    let groups = inputs.exams.as_deref().unwrap_or_default();
    let todays = days
        .iter()
        .find(|(d, _)| *d == today)
        .map_or(&[][..], |(_, s)| s);
    let windows = inputs.settings.mess_windows();

    let class_up = match &inputs.days {
        None => ClassUp::NoTimetable,
        Some(days) => days
            .iter()
            .find_map(|(day, slots)| {
                let slot = slots.iter().find(|s| *day > today || s.end > minute)?;
                Some(ClassUp::Up {
                    day: *day,
                    slot: slot.clone(),
                    on_now: *day == today && slot.start <= minute,
                    classes: slots.clone(),
                })
            })
            .unwrap_or(ClassUp::NoneAhead),
    };

    // Timed papers from today on, by start, in minutes from today's midnight.
    let mut live_papers: Vec<(i32, i32, NowPaper)> = groups
        .iter()
        .flat_map(|g| {
            let length = g
                .papers
                .iter()
                .find_map(|p| Some(p.end? - p.start?))
                .unwrap_or(EXAM_LENGTH);
            g.papers.iter().filter_map(move |p| {
                let day = p.day.filter(|d| *d >= today)?;
                let start = p.start?;
                let end = p.end.unwrap_or(start + length);
                let base = (day - today) * DAY;
                Some((base + start, base + end, paper(g, p, Some(end))))
            })
        })
        .collect();
    live_papers.sort_by_key(|(start, ..)| *start);
    let live_paper =
        (live_papers.iter()).find(|(start, end, _)| start - EXAM_LEAD <= minute && minute < *end);
    let exam_now = live_paper.map(|(start, _, p)| ExamNow {
        paper: p.clone(),
        from_ms: at(today, start - EXAM_LEAD),
    });

    let advice =
        |slot: &ClassSlot| advice(&inputs.settings, inputs.attendance.get(&course_key(slot)));
    let current = todays.iter().find(|s| s.start <= minute && minute < s.end);
    let next = todays.iter().find(|s| s.start > minute);
    let before = todays.iter().rev().find(|s| s.end <= minute);
    let (live_class, live_wake) = if let Some((start, end, _)) = live_paper {
        let wake = if minute < *start { *start } else { *end };
        (None, Some(wake.min(minute + TICK)))
    } else if let Some(c) = current {
        let then = todays.iter().find(|s| s.start >= c.end).cloned();
        let live = live(c, true, then, c.start, c.end, today, advice(c));
        (Some(live), Some(c.end.min(minute + TICK)))
    } else if let Some(n) = next.filter(|n| before.is_some() || n.start - minute <= CLASS_LEAD) {
        let from = before.map_or(n.start - CLASS_LEAD, |b| b.end);
        (
            Some(live(n, false, None, from, n.start, today, advice(n))),
            Some(n.start.min(minute + TICK)),
        )
    } else {
        let later = days
            .iter()
            .find(|(d, s)| *d > today && !s.is_empty())
            .and_then(|(d, s)| Some((d - today) * DAY + s.first()?.start));
        (
            None,
            next.map(|n| n.start).or(later).map(|m| m - CLASS_LEAD),
        )
    };
    let exam_wake = live_papers
        .iter()
        .map(|(s, ..)| s - EXAM_LEAD)
        .find(|m| *m > minute);
    let live_wake = [live_wake, exam_wake].into_iter().flatten().min();

    let (quiet, quiet_wake) = quiet(today, minute, days, groups);

    let papers_ahead = inputs.exams.as_ref().map(|groups| {
        let mut ahead: Vec<NowPaper> = groups
            .iter()
            .flat_map(|g| {
                g.papers.iter().filter_map(move |p| {
                    let day = p.day?;
                    let ends = p.end.or(p.start).unwrap_or(DAY);
                    (day > today || (day == today && ends > minute)).then(|| paper(g, p, p.end))
                })
            })
            .collect();
        ahead.sort_by_key(|p| (p.day, p.paper.start.unwrap_or(i32::MIN)));
        ahead
    });

    let next_meal = current_or_next_meal(minute, windows.clone());
    let meal = MealNow {
        meal: next_meal.unwrap_or(Meal::Breakfast),
        day: today + i32::from(next_meal.is_none()),
        started: next_meal.is_some_and(|m| minute >= window(&windows, m).start),
        windows: windows.clone(),
    };

    let s = &inputs.settings;
    let wakes = [
        live_wake.filter(|_| s.live_updates),
        quiet_wake.filter(|_| s.class_mode),
    ];
    Now {
        today,
        minute,
        class_up,
        live_class,
        exam_now,
        papers_ahead,
        meal,
        tab: tab_of(today, minute, groups, &windows, inputs.mess_menu),
        quiet,
        wake_at_ms: wakes.into_iter().flatten().min().map(|m| at(today, m)),
    }
}

/// In class: the class or exam on now (the one ending last), and the minute (from today's
/// midnight) of the next flip. Exams count from their reporting time.
fn quiet(
    today: i32,
    minute: i32,
    days: &[(i32, Vec<ClassSlot>)],
    groups: &[ExamGroup],
) -> (Option<String>, Option<i32>) {
    let mut spans: Vec<(i32, i32, i32, String)> = days
        .iter()
        .flat_map(|(day, slots)| {
            slots
                .iter()
                .map(move |s| (*day, s.start, s.end, s.name.clone()))
        })
        .collect();
    for g in groups {
        for p in &g.papers {
            let (Some(day), Some(start)) = (
                p.day.filter(|d| (today..today + AHEAD).contains(d)),
                p.start,
            ) else {
                continue;
            };
            let from = p.reporting.map_or(start, |r| r.min(start));
            spans.push((
                day,
                from,
                p.end.unwrap_or(start + EXAM_SITTING),
                format!("{}, {}", g.name, p.name),
            ));
        }
    }
    spans.sort_by_key(|(day, start, ..)| (*day, *start));
    let current = (spans.iter())
        .filter(|(day, start, end, _)| *day == today && *start <= minute && minute < *end)
        .max_by_key(|(_, _, end, _)| *end);
    let wake = current.map(|(_, _, end, _)| *end).or_else(|| {
        (spans.iter())
            .find(|(day, start, ..)| *day > today || *start > minute)
            .map(|(day, start, ..)| (day - today) * DAY + start)
    });
    (current.map(|(.., name)| name.clone()), wake)
}

fn tab_of(
    today: i32,
    minute: i32,
    groups: &[ExamGroup],
    windows: &[MealWindow],
    menu: bool,
) -> NowTab {
    let exam = groups
        .iter()
        .flat_map(|g| &g.papers)
        .filter(|p| p.day == Some(today))
        .any(|p| {
            p.start
                .is_none_or(|s| (s - EXAM_LEAD..s + EXAM_TAIL).contains(&minute))
        });
    if exam {
        return NowTab::Exams;
    }
    if !menu {
        return NowTab::Menu;
    }
    Meal::ALL
        .into_iter()
        .find(|m| {
            let w = window(windows, *m);
            (w.start - MEAL_LEAD..w.end).contains(&minute)
        })
        .map_or(NowTab::Menu, |meal| NowTab::Meal { meal })
}

/// Shown when it is close to 75% (no class to spare, or one or two with skip advice on).
fn advice(settings: &Settings, course: Option<&AttendanceCourse>) -> Option<ClassAdvice> {
    let course = course.filter(|_| settings.calculated_insights)?;
    let skips = settings.effective_skip_advice();
    let danger =
        course.total > 0 && (!course.safe || course.debarred || (skips && course.can_skip == 0));
    (!course.advice.is_empty() && (danger || (skips && (1..=2).contains(&course.can_skip)))).then(
        || ClassAdvice {
            text: course.advice.clone(),
            danger,
        },
    )
}

fn live(
    slot: &ClassSlot,
    on_now: bool,
    then: Option<ClassSlot>,
    from: i32,
    to: i32,
    today: i32,
    advice: Option<ClassAdvice>,
) -> LiveClass {
    LiveClass {
        slot: slot.clone(),
        on_now,
        then,
        from_ms: at(today, from),
        to_ms: at(today, to),
        advice,
    }
}

fn paper(group: &ExamGroup, p: &ScheduledPaper, end: Option<i32>) -> NowPaper {
    let day = p.day.unwrap_or_default();
    NowPaper {
        exam: group.name.clone(),
        paper: p.clone(),
        day,
        end,
        start_ms: p.start.map(|m| at(day, m)),
        end_ms: end.map(|m| at(day, m)),
    }
}

fn course_key(slot: &ClassSlot) -> String {
    format!(
        "{}.{}",
        slot.code,
        if slot.kind == ClassKind::Lab {
            "lab"
        } else {
            "theory"
        }
    )
}

/// Days since 1970 and minutes since midnight in India at `at_ms`.
pub(crate) fn ist(at_ms: i64) -> (i32, i32) {
    let ms = at_ms + IST_MS;
    (
        ms.div_euclid(DAY_MS) as i32,
        (ms.rem_euclid(DAY_MS) / 60_000) as i32,
    )
}

/// Unix ms of `minute` past midnight in India on `day` (a minute past 1440 is a later day).
pub(crate) fn at(day: i32, minute: i32) -> i64 {
    i64::from(day) * DAY_MS + i64::from(minute) * 60_000 - IST_MS
}

/// Classes, dated papers and runs of marked days (day, mark, title, label), each with its key.
fn calendar_events(
    days: &[(i32, Vec<ClassSlot>)],
    groups: &[ExamGroup],
    mut marked: Vec<(i32, CalendarMark, String, String)>,
) -> Vec<SyncEvent> {
    let join = |sep: &str, parts: &[&str]| {
        parts
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(sep)
    };
    let mut events: Vec<SyncEvent> = days
        .iter()
        .flat_map(|(day, slots)| {
            slots.iter().map(move |s| SyncEvent {
                key: format!("class.{day}.{}.{}", s.start, s.code),
                title: s.name.clone(),
                start: at(*day, s.start),
                end: at(*day, s.end),
                all_day: false,
                location: join(" ", &[&s.block, &s.room]),
                description: join(" · ", &[&s.slot, &s.faculty, &s.code]),
            })
        })
        .collect();
    for g in groups {
        for p in &g.papers {
            let Some(day) = p.day else { continue };
            let reporting = p
                .reporting
                .map(|r| format!("Reporting {:02}:{:02}", r / 60, r % 60))
                .unwrap_or_default();
            let seat = p
                .seat
                .as_ref()
                .map(|s| format!("Seat {s}"))
                .unwrap_or_default();
            let seat_no = p
                .seat_no
                .as_ref()
                .map(|s| format!("Seat no. {s}"))
                .unwrap_or_default();
            let (start, end, all_day) = match p.start {
                None => (i64::from(day) * DAY_MS, i64::from(day + 1) * DAY_MS, true),
                Some(start) => (
                    at(day, start),
                    at(day, p.end.unwrap_or(start + EXAM_SITTING)),
                    false,
                ),
            };
            events.push(SyncEvent {
                key: format!("exam.{}.{}", g.name, p.key),
                title: format!("{}: {}", g.name, p.name),
                start,
                end,
                all_day,
                location: p.venue.clone().unwrap_or_default(),
                description: join(" · ", &[&reporting, &seat, &seat_no, &p.slot, &p.code]),
            });
        }
    }
    // A run of days with one title (a week of CATs) is one all-day event.
    marked.retain(|(_, mark, ..)| {
        matches!(
            mark,
            CalendarMark::Holiday
                | CalendarMark::Exam
                | CalendarMark::LabFat
                | CalendarMark::NoClasses
        )
    });
    let mut by_day: BTreeMap<i32, (String, String)> = BTreeMap::new();
    for (day, _, title, label) in marked {
        by_day.entry(day).or_insert((title, label));
    }
    let mut runs: Vec<(i32, i32, String, String)> = Vec::new();
    for (day, (title, label)) in by_day {
        match runs.last_mut() {
            Some((_, last, t, _)) if *last + 1 == day && *t == title => *last = day,
            _ => runs.push((day, day, title, label)),
        }
    }
    events.extend(
        runs.into_iter()
            .map(|(first, last, title, label)| SyncEvent {
                key: format!("day.{first}"),
                title: if title.is_empty() {
                    label.clone()
                } else {
                    title
                },
                start: i64::from(first) * DAY_MS,
                end: i64::from(last + 1) * DAY_MS,
                all_day: true,
                location: String::new(),
                description: label,
            }),
    );
    events
}

/// [`OUTINGS_FILE`]: the standing each request had at the last look.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SeenOutings {
    #[serde(default)]
    standings: BTreeMap<String, StoredStanding>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredStanding {
    Pending,
    Approved,
    Rejected,
    Other,
}

impl From<OutingStanding> for StoredStanding {
    fn from(standing: OutingStanding) -> Self {
        match standing {
            OutingStanding::Pending => Self::Pending,
            OutingStanding::Approved => Self::Approved,
            OutingStanding::Rejected => Self::Rejected,
            OutingStanding::Other => Self::Other,
        }
    }
}

pub(crate) fn outing_updates(
    seen: Option<SeenOutings>,
    requests: Vec<OutingRequest>,
) -> (Vec<OutingUpdate>, SeenOutings) {
    let was = seen.unwrap_or_default().standings;
    let mut now = SeenOutings::default();
    let mut updates = Vec::new();
    for request in requests {
        let key = format!("{:?}.{}", request.kind, request.key).to_lowercase();
        let standing = StoredStanding::from(request.standing);
        let pending = standing == StoredStanding::Pending;
        now.standings.insert(key.clone(), standing);
        if pending && request.highlight.is_none() {
            updates.push(OutingUpdate::Hide { key });
        } else if pending
            || was
                .get(&key)
                .is_some_and(|w| *w == StoredStanding::Pending && *w != standing)
        {
            // Pending for a trip still ahead (also newly applied), or just decided.
            updates.push(OutingUpdate::Show { key, request });
        }
    }
    for (key, standing) in was {
        if standing == StoredStanding::Pending && !now.standings.contains_key(&key) {
            updates.push(OutingUpdate::Hide { key });
        }
    }
    (updates, now)
}
