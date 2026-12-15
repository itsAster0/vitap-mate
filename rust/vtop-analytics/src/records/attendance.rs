//! Attendance: debarments, each course's history, and the plan to stay above 75%.

use std::collections::HashMap;

use vtop_proto::types::{self as raw, AttendanceData, FullAttendanceData};

use super::{
    Attendance, AttendanceCourse, AttendanceDetail, AttendancePlan, AttendanceProjection,
    AttendedClass, ClassDay, ClassKind, ClassSlot, ClassStatus, Debar, GoalSplit, PlanDay,
    THRESHOLD, TimetableDay, minutes, person_name, split_course_name,
};
use crate::calendar::{SemesterCalendar, exam_name};

impl Debar {
    /// "CAT - II : Debarred & Permitted" → CAT-II, permitted, next FAT.
    pub fn parse(raw: &str) -> Option<Self> {
        let lower = raw.to_lowercase();
        if !lower.contains("debar") {
            return None;
        }
        let exam = raw
            .split_once(':')
            .map(|(exam, _)| exam_name(exam))
            .filter(|exam| !exam.is_empty());
        let next_exam = match exam.as_deref().unwrap_or_default() {
            "CAT-I" => Some("CAT-II".to_string()),
            "CAT-II" => Some("FAT".to_string()),
            _ => None,
        };
        Some(Self {
            exam,
            permitted: lower.contains("permit"),
            next_exam,
        })
    }

    /// [`AttendanceCourse::debar_line`] for a course standing at `plan`.
    fn line(&self, plan: &Standing, lab: bool) -> String {
        let mut parts = vec![match &self.exam {
            Some(exam) => format!("Debarred for {exam}"),
            None => "Debarred".to_string(),
        }];
        if self.permitted {
            parts.push("Permitted".to_string());
        }
        if let Some(next) = &self.next_exam {
            parts.push(if plan.safe {
                format!("Clear for {next}")
            } else {
                let n = plan.must_attend;
                format!("Clear for {next} after {n}{} more", labs(lab, n))
            });
        }
        parts.join(" · ")
    }
}

/// Puts each held class's status from `histories` (by course code and
/// kind, as [`AttendanceDetail::classes`]) on `days`: the history row of
/// that date with the same slot, else the same start, else the next unused
/// one. Not posted stays none.
pub fn fill_posted(
    days: &mut [TimetableDay],
    histories: &HashMap<(String, ClassKind), Vec<AttendedClass>>,
) {
    for day in days {
        let mut used: HashMap<(String, ClassKind), Vec<usize>> = HashMap::new();
        for class in &mut day.classes {
            if class.state != ClassDay::Held {
                continue;
            }
            let key = (class.slot.code.clone(), class.slot.kind);
            let Some(rows) = histories.get(&key) else {
                continue;
            };
            let used = used.entry(key).or_default();
            let free: Vec<(usize, &AttendedClass)> = rows
                .iter()
                .enumerate()
                .filter(|(i, row)| row.day == day.day && !used.contains(i))
                .collect();
            let pick = free
                .iter()
                .find(|(_, row)| row.slot == class.slot.slot)
                .or_else(|| {
                    free.iter()
                        .find(|(_, row)| row.start == Some(class.slot.start))
                })
                .or_else(|| free.first());
            if let Some((i, row)) = pick {
                used.push(*i);
                class.posted = row.status;
            }
        }
    }
}

/// Whether a saved history matches `course`'s summary: as many classes
/// attended (present or on duty) and listed (posted or not) as VTOP counts,
/// labs twice. A history behind the summary is fetched again.
pub fn history_in_sync(course: &AttendanceCourse, classes: &[AttendedClass]) -> bool {
    let factor = if course.kind == ClassKind::Lab { 2 } else { 1 };
    attended_classes(classes) * factor == course.attended
        && classes.len() as i32 * factor == course.total
}

/// [`history_in_sync`], but a lab's odd period is a row of its own. Both
/// counts round up: rounding attended down, as [`course_sessions`] does, would
/// take a history one session behind the summary for a match.
pub fn sessions_in_sync(course: &AttendanceCourse, classes: &[AttendedClass]) -> bool {
    let periods = if course.kind == ClassKind::Lab { 2 } else { 1 };
    let rows = |count: i32| count.max(0).unsigned_abs().div_ceil(periods) as i32;
    attended_classes(classes) == rows(course.attended) && classes.len() as i32 == rows(course.total)
}

fn attended_classes(classes: &[AttendedClass]) -> i32 {
    classes
        .iter()
        .filter(|class| {
            matches!(
                class.status,
                Some(ClassStatus::Present | ClassStatus::OnDuty)
            )
        })
        .count() as i32
}

/// The last day VTOP's summary covers: the latest class in a history that
/// matches it.
pub fn counted_through(course: &AttendanceCourse, classes: &[AttendedClass]) -> Option<i32> {
    history_in_sync(course, classes)
        .then(|| classes.iter().map(|class| class.day).max())
        .flatten()
}

/// Where a course stands against 75%, with the strict arithmetic of the
/// attendance calculator.
#[derive(Debug, PartialEq)]
pub(super) struct Standing {
    pub(super) safe: bool,
    pub(super) can_skip: i32,
    pub(super) must_attend: i32,
    pub(super) advice: String,
}

/// The standing for `attended` of `total` classes. VTOP's `reported`
/// percentage decides safe or not (it is what debars); the counts only say
/// by how much, and never contradict it.
/// `lab` names the unit in the advice ("Attend 2 labs").
pub(super) fn standing(attended: i32, total: i32, reported: Option<f64>, lab: bool) -> Standing {
    let (a, t) = (i128::from(attended.max(0)), i128::from(total.max(0)));
    let threshold = i128::from(THRESHOLD);
    let complement = 100 - threshold;
    let by_counts = t == 0 || 100 * a >= threshold * t;
    let safe = match reported.filter(|percent| percent.is_finite()) {
        Some(percent) if t > 0 => percent >= f64::from(THRESHOLD),
        _ => by_counts,
    };
    let (can_skip, must_attend) = if safe {
        let skip = if t == 0 {
            0
        } else {
            (100 * a - threshold * t).div_euclid(threshold)
        };
        (i32::try_from(skip.max(0)).unwrap_or(i32::MAX), 0)
    } else {
        let need = (threshold * t - 100 * a + complement - 1).div_euclid(complement);
        (0, i32::try_from(need.max(1)).unwrap_or(i32::MAX))
    };
    let advice = match () {
        _ if t == 0 => "No classes yet".to_string(),
        _ if !safe => format!("Attend {must_attend}{}", labs(lab, must_attend)),
        _ if can_skip == 0 => "Don't skip".to_string(),
        _ => format!("Can skip {can_skip}{}", labs(lab, can_skip)),
    };
    Standing {
        safe,
        can_skip,
        must_attend,
        advice,
    }
}

/// " lab" / " labs" after a count for labs, which count in sessions;
/// nothing for theory.
fn labs(lab: bool, n: i32) -> &'static str {
    match (lab, n) {
        (false, _) => "",
        (true, 1) => " lab",
        (true, _) => " labs",
    }
}

/// The longest run of present or on duty in `classes` (day, start, status),
/// by time; only an absence breaks it, and classes not posted yet or
/// cancelled neither extend nor break it. Its length, first day and last day.
pub fn longest_run(classes: &[(i32, Option<i32>, Option<ClassStatus>)]) -> Option<(i32, i32, i32)> {
    let mut classes = classes.to_vec();
    classes.sort_by_key(|&(day, start, _)| (day, start));
    let (mut best, mut run) = (None, None);
    for (day, _, status) in classes {
        match status {
            None | Some(ClassStatus::Other) => {}
            Some(ClassStatus::Present | ClassStatus::OnDuty) => {
                let (length, first, _) = run.unwrap_or((0, day, day));
                let next = (length + 1, first, day);
                run = Some(next);
                if best.is_none_or(|(most, _, _)| next.0 > most) {
                    best = Some(next);
                }
            }
            Some(ClassStatus::Absent) => run = None,
        }
    }
    best
}

/// The total VTOP's whole-number `reported` percentage of `attended` is
/// over: the largest from `attended` to `total` that gives it, rounded up as
/// VTOP rounds (31 of 34 is 92%). VTOP's total counts classes not posted
/// yet, its percentage does not. `total` when nothing matches.
pub(super) fn counted_total(attended: i32, total: i32, reported: Option<f64>) -> i32 {
    if attended < 0 || total <= 0 {
        return total;
    }
    let Some(percent) = reported.filter(|percent| percent.is_finite() && percent.fract() == 0.0)
    else {
        return total;
    };
    let a = i64::from(attended) * 100;
    (attended.max(1)..=total)
        .rev()
        .find(|&t| {
            let t = i64::from(t);
            ((a + t - 1) / t) as f64 == percent
        })
        .unwrap_or(total)
}

/// Attended, held and not-posted counts in sessions: labs meet in two-period
/// sessions VTOP counts twice (an odd held or unposted count rounds up, an odd
/// attended count down).
pub(super) fn course_sessions(
    attended: i32,
    total: i32,
    counted: i32,
    lab: bool,
) -> (i32, i32, i32) {
    let attended = attended.max(0);
    let total = total.max(0);
    let counted = counted.max(0);
    let unposted = (total - counted).max(0);
    if lab {
        (
            attended / 2,
            ((i64::from(counted) + 1) / 2) as i32,
            ((i64::from(unposted) + 1) / 2) as i32,
        )
    } else {
        (attended, counted, unposted)
    }
}

/// Exact attendance percentage (not VTOP's rounded figure) and 75% standing
/// after attending `attend`, missing `skip`, and turning `od` absences into
/// present (sessions for labs).
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn project_attendance(
    course: AttendanceCourse,
    attend: i32,
    skip: i32,
    od: i32,
) -> AttendanceProjection {
    let attend = attend.max(0);
    let skip = skip.max(0);
    let od = od.max(0);
    let (base_attended, base_held, _) = course_sessions(
        course.attended,
        course.total,
        course.counted,
        course.kind == ClassKind::Lab,
    );
    let base_percent = if base_held == 0 {
        0.0
    } else {
        f64::from(base_attended) * 100.0 / f64::from(base_held)
    };
    let total = i64::from(base_held) + i64::from(attend) + i64::from(skip);
    let (percent, safe, attended, total) = if total <= 0 {
        (0.0, true, 0, 0)
    } else {
        let attended = i64::from(base_attended) + i64::from(attend) + i64::from(od);
        let percent = attended as f64 * 100.0 / total as f64;
        (
            percent,
            i128::from(attended) * 100 >= i128::from(total) * i128::from(THRESHOLD),
            i32::try_from(attended).unwrap_or(i32::MAX),
            i32::try_from(total).unwrap_or(i32::MAX),
        )
    };
    let delta = tenths(percent) - tenths(base_percent);
    AttendanceProjection {
        base_percent,
        percent,
        safe,
        attended,
        total,
        base_label: tenths_text(tenths(base_percent)),
        label: tenths_text(tenths(percent)),
        delta_label: (delta != 0).then(|| {
            format!(
                "{}{}",
                if delta > 0 { "+" } else { "−" },
                tenths_text(delta.abs())
            )
        }),
    }
}

/// `percent` in whole tenths, cut rather than rounded (the nudge absorbs float error: 0.7 × 100).
fn tenths(percent: f64) -> i64 {
    if !percent.is_finite() {
        return 0;
    }
    (percent * 10.0 + 1e-6).floor() as i64
}

/// Tenths as text, the decimal left out when it is 0: 749 → "74.9", 750 → "75".
fn tenths_text(tenths: i64) -> String {
    let sign = if tenths < 0 { "−" } else { "" };
    let abs = tenths.unsigned_abs();
    if abs % 10 == 0 {
        format!("{sign}{}", abs / 10)
    } else {
        format!("{sign}{}.{}", abs / 10, abs % 10)
    }
}

/// To finish at `goal`% with `attended` of `held` and `left` still to come:
/// how many must be attended (none when attending all still falls short) and
/// how many can be missed. Strict arithmetic at the chosen goal.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn attendance_goal_split(goal: i32, attended: i32, held: i32, left: i32) -> GoalSplit {
    let (g, a, h, l) = (
        i128::from(goal.max(0)),
        i128::from(attended.max(0)),
        i128::from(held.max(0)),
        i128::from(left.max(0)),
    );
    let total = h + l;
    let need = (g * total - 100 * a + 99).div_euclid(100).max(0);
    GoalSplit {
        must_attend: (need <= l).then_some(i32::try_from(need).unwrap_or(i32::MAX)),
        can_miss: i32::try_from((l - need).clamp(0, l)).unwrap_or(i32::MAX),
    }
}

/// The course's plans from `today` at `minute` (local, India): classes of
/// its kind in `slots` on each day `calendar` holds them (a lab session is
/// one slot), today's only when not started; until the next exam and until
/// the last class day. Not posted: what VTOP lists as such, plus the classes
/// held after `counted_through` (the last day VTOP's summary covers) up to
/// now. Strict 75% arithmetic, like the calculator.
pub fn attendance_plans(
    course: &AttendanceCourse,
    slots: &[ClassSlot],
    calendar: &SemesterCalendar,
    today: i32,
    minute: i32,
    counted_through: Option<i32>,
) -> Vec<AttendancePlan> {
    let Some(last) = calendar.last_class_day() else {
        return Vec::new();
    };
    let lab = course.kind == ClassKind::Lab;
    let (attended, held, unposted) =
        course_sessions(course.attended, course.total, course.counted, lab);
    let mine: Vec<&ClassSlot> = slots
        .iter()
        .filter(|slot| slot.code == course.code && slot.kind == course.kind)
        .collect();
    let meetings = |day: i32| -> Vec<&&ClassSlot> {
        let weekday = calendar.weekday_of(day);
        mine.iter().filter(|slot| slot.day == weekday).collect()
    };
    // With none counted, an empty history has no last day: VTOP counts
    // nothing before the first class day, so every class since is unposted.
    // Once its kind's classes are over a course VTOP never counted is not
    // tracked there, so nothing is left to post.
    // shortcut: a course added in Add/Drop counts the days before it joined,
    // until VTOP posts its first class; upgrade if VTOP gives a join date.
    let counted_through = counted_through.or_else(|| {
        (course.total == 0 && (today..=last).any(|day| calendar.holds_classes(day, lab)))
            .then(|| calendar.first_class_day())
            .flatten()
            .map(|day| day - 1)
    });
    // Held since the summary's last day, not on VTOP yet.
    let unposted = unposted
        + counted_through
            .filter(|&through| through < today)
            .map_or(0, |through| {
                (through + 1..=today.min(last))
                    .filter(|&day| calendar.holds_classes(day, lab))
                    .map(|day| {
                        meetings(day)
                            .into_iter()
                            .filter(|slot| day < today || slot.start <= minute)
                            .count() as i32
                    })
                    .sum()
            });
    let upcoming = |until_day: i32| -> Vec<PlanDay> {
        (today..until_day.min(last + 1))
            .filter(|&day| calendar.holds_classes(day, lab))
            .map(|day| {
                let weekday = calendar.weekday_of(day);
                let classes = mine
                    .iter()
                    .filter(|slot| slot.day == weekday && (day > today || slot.start > minute))
                    .count() as i32;
                PlanDay { day, classes }
            })
            .filter(|day| day.classes > 0)
            .collect()
    };
    let plan = |until: Option<String>, until_day: i32| {
        let days = upcoming(until_day);
        let upcoming: i32 = days.iter().map(|day| day.classes).sum();
        let left = upcoming + unposted;
        let split = attendance_goal_split(THRESHOLD, attended, held, left);
        let (a, t, l) = (i64::from(attended), i64::from(held), i64::from(left));
        let total = t + l;
        AttendancePlan {
            semester_over: until.is_none() && left == 0,
            until,
            until_day,
            attended,
            held,
            upcoming,
            unposted,
            can_miss: split.can_miss,
            must_attend: split.must_attend,
            best_percent: if total == 0 {
                0.0
            } else {
                (a + l) as f64 / total as f64 * 100.0
            },
            days,
        }
    };
    let mut plans = Vec::new();
    if let Some((day, name)) = calendar
        .upcoming_exam(today)
        .filter(|(day, _)| *day <= last)
    {
        plans.push(plan(Some(name), day));
    }
    plans.push(plan(None, last + 1));
    plans
}

impl From<AttendanceData> for Attendance {
    fn from(data: AttendanceData) -> Self {
        let course = |record: raw::AttendanceRecord| {
            let attended = record
                .classes_attended
                .trim()
                .parse::<i32>()
                .unwrap_or(0)
                .max(0);
            let total = record
                .total_classes
                .trim()
                .parse::<i32>()
                .unwrap_or(0)
                .max(0);
            let lab = vtop_proto::classify_course_type(&record.course_type)
                == vtop_proto::CourseTypeKind::Lab;
            let reported: Option<f64> = record
                .attendance_percentage
                .replace('%', "")
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|percent| percent.is_finite());
            let counted = counted_total(attended, total, reported);
            let (sessions_attended, sessions_held, sessions_unposted) =
                course_sessions(attended, total, counted, lab);
            let plan = standing(sessions_attended, sessions_held, reported, lab);
            let computed = if counted == 0 {
                0.0
            } else {
                f64::from(attended) / f64::from(counted) * 100.0
            };
            let (code, name) = split_course_name(&record.course_name, &record.course_code);
            let debar = Debar::parse(&record.debar_status);
            let debar_line = debar.as_ref().map(|debar| debar.line(&plan, lab));
            let raw_debar_status = match record.debar_status.trim() {
                "" | "-" => String::new(),
                text => text.to_string(),
            };
            AttendanceCourse {
                key: super::course_key(&code, &record.course_type),
                code,
                name,
                kind: if lab {
                    ClassKind::Lab
                } else {
                    ClassKind::Theory
                },
                category: record.category,
                faculty: person_name(&record.faculty_detail),
                attended,
                total,
                counted,
                sessions_attended,
                sessions_held,
                sessions_unposted,
                percent: reported.unwrap_or(computed),
                reported_percent: reported,
                safe: plan.safe,
                can_skip: plan.can_skip,
                must_attend: plan.must_attend,
                advice: plan.advice,
                debarred: debar.is_some(),
                debar,
                debar_line,
                raw_debar_status,
                course_id: record.course_id,
                course_type: record.course_type,
            }
        };
        Self {
            semester_id: data.semester_id,
            updated_at: data.update_time as i64,
            courses: data.records.into_iter().map(course).collect(),
        }
    }
}

impl AttendanceDetail {
    pub fn new(
        course: AttendanceCourse,
        data: FullAttendanceData,
        plans: Vec<AttendancePlan>,
    ) -> Self {
        let mut classes: Vec<AttendedClass> = data
            .records
            .into_iter()
            .filter_map(|record| {
                let day = history_day(&record.date)?;
                // "WED / 11:00-12:40"
                let time = record.day_time.rsplit('/').next().unwrap_or_default();
                let (start, end) = time.split_once('-').unzip();
                Some(AttendedClass {
                    day,
                    weekday: i32::from(vtop_proto::dates::weekday(i64::from(day)).mon0()),
                    slot: record.slot,
                    start: start.and_then(minutes),
                    end: end.and_then(minutes),
                    status: match record.status.to_lowercase().replace(' ', "").as_str() {
                        "present" => Some(ClassStatus::Present),
                        "onduty" => Some(ClassStatus::OnDuty),
                        "absent" => Some(ClassStatus::Absent),
                        "notposted" | "" => None,
                        _ => Some(ClassStatus::Other),
                    },
                    remark: record.remark,
                })
            })
            .collect();
        classes.sort_by_key(|class| (std::cmp::Reverse(class.day), std::cmp::Reverse(class.start)));
        let posted = || classes.iter().filter_map(|class| class.status);
        let count = |status| posted().filter(|&posted| posted == status).count() as i32;
        Self {
            course,
            updated_at: data.update_time as i64,
            present: count(ClassStatus::Present),
            on_duty: count(ClassStatus::OnDuty),
            absent: count(ClassStatus::Absent),
            streak: posted()
                .filter(|&status| status != ClassStatus::Other)
                .take_while(|status| matches!(status, ClassStatus::Present | ClassStatus::OnDuty))
                .count() as i32,
            last_missed: classes
                .iter()
                .find(|class| class.status == Some(ClassStatus::Absent))
                .map(|class| class.day),
            classes,
            plans,
        }
    }
}

/// A history date, "19-11-2025" or "01-Jul-2026", as days since 1970-01-01.
pub fn history_day(raw: &str) -> Option<i32> {
    let mut parts = raw.trim().split('-').map(str::trim);
    let day: i64 = parts.next()?.parse().ok()?;
    let month_part = parts.next()?;
    let month: i64 = match month_part.parse::<u32>() {
        Ok(month) => i64::from(month),
        Err(_) => i64::from(vtop_proto::dates::parse_month_prefix_ci(month_part)?),
    };
    let year: i64 = parts.next()?.parse().ok()?;
    if !(-1_000_000..=1_000_000).contains(&year) {
        return None;
    }
    let max_day = vtop_proto::dates::days_in_month(year, month)?;
    if !(1..=max_day).contains(&day) {
        return None;
    }
    i32::try_from(vtop_proto::dates::day_number(day, month, year)).ok()
}
