//! Answers for Android's assistant (app functions): the saved timetable, attendance, exams,
//! marks, grades, outings, academic calendar and mess menu as JSON, read only and never from the
//! network. Kotlin's `AssistantFunctions` checks the setting and the arguments and hands the JSON
//! on; the field names are its schema, described in its KDoc.

use serde_json::{Value, json};

use crate::Core;
use crate::now::{self, ClassUp};
use vmate_domain::pages::mess_menu::{Meal, MessMenu, MessTable, read_mess_menu};
use vmate_domain::pages::outing::OutingKind;
use vmate_domain::pages::records::{self, ClassKind, ClassSlot};
use vmate_domain::policy::settings_rows::MealWindow;

/// What the assistant asked for.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum AssistantAsk {
    /// The class on now, else the next one within a week.
    NextClass,
    Classes {
        days_from_today: i32,
    },
    Attendance,
    AttendancePlan,
    Exams {
        include_past: bool,
    },
    Marks,
    Grades,
    Outings,
    Calendar {
        from_days_from_today: i32,
        days: i32,
    },
    /// A day's menu from the decoded spreadsheet `tables` of document `name`, on the student's
    /// picked sheet (else the first), with their mess timings.
    MessMenu {
        tables: Vec<MessTable>,
        name: String,
        days_from_today: i32,
    },
}

#[uniffi::export]
impl Core {
    /// `ask`'s answer as JSON; `null` when nothing is saved for it.
    pub fn assistant(&self, flow: String, ask: AssistantAsk) -> String {
        let (today, minute) = self.ist_now();
        let insights = self.settings().calculated_insights;
        let answer = match ask {
            AssistantAsk::NextClass => match self.now(flow, now::at(today, minute)).class_up {
                ClassUp::Up { day, slot, .. } => class_json(&slot, day),
                ClassUp::NoTimetable | ClassUp::NoneAhead => Value::Null,
            },
            AssistantAsk::Classes { days_from_today } => {
                let day = today + days_from_today;
                let slots = self
                    .scheduled_days(&flow, day, 1)
                    .and_then(|days| days.into_iter().next())
                    .map(|(_, slots)| slots)
                    .unwrap_or_default();
                slots.iter().map(|s| class_json(s, day)).collect()
            }
            AssistantAsk::Attendance => self
                .cached_attendance(flow)
                .map(|a| a.courses)
                .unwrap_or_default()
                .into_iter()
                .map(|c| {
                    let percent = if insights {
                        c.percent
                    } else {
                        c.reported_percent.unwrap_or(0.0)
                    };
                    json!({
                        "course": c.name, "code": c.code, "lab": c.kind == ClassKind::Lab,
                        "attended": c.attended, "total": c.total, "percent": percent,
                    })
                })
                .collect(),
            AssistantAsk::AttendancePlan => self.attendance_plan_json(flow, insights),
            AssistantAsk::Exams { include_past } => {
                let exams = self.cached_exams(flow, String::new());
                let opens = exams.as_ref().map(|e| e.opens);
                let groups = exams.map(|e| e.groups).unwrap_or_default();
                let mut papers = Vec::new();
                for (i, g) in groups.into_iter().enumerate() {
                    let opened = include_past && i32::try_from(i).ok() == opens;
                    for p in g.papers {
                        let ends = p.end.or(p.start).unwrap_or(1440);
                        let ahead = p
                            .day
                            .is_none_or(|d| d > today || (d == today && ends > minute));
                        if !(ahead || opened) {
                            continue;
                        }
                        papers.push(json!({
                            "exam": g.name, "course": p.name, "code": p.code,
                            "lab": p.kind == ClassKind::Lab, "date": p.day.map(iso),
                            "start": p.start.map(hhmm), "end": p.end.map(hhmm),
                            "reporting": p.reporting.map(hhmm),
                            "session": p.session.unwrap_or_default(),
                            "venue": p.venue.unwrap_or_default(), "seat": p.seat.unwrap_or_default(),
                        }));
                    }
                }
                Value::Array(papers)
            }
            AssistantAsk::Marks => self
                .cached_marks(flow, String::new())
                .map(|m| m.courses)
                .unwrap_or_default()
                .into_iter()
                .map(|m| {
                    let assessments: Vec<Value> = m
                        .assessments
                        .into_iter()
                        .map(|a| {
                            let weighted = if insights {
                                a.weighted
                            } else {
                                a.reported_weighted
                            };
                            json!({
                                "title": a.title, "scored": a.scored, "max": a.max,
                                "weightage": a.weightage, "weighted": weighted, "status": a.status,
                            })
                        })
                        .collect();
                    json!({
                        "course": m.name, "code": m.code, "lab": m.kind == ClassKind::Lab,
                        "weighted": if insights { m.weighted } else { 0.0 },
                        "maxWeighted": if insights { m.max_weighted } else { 0.0 },
                        "percent": m.percent.filter(|_| insights),
                        "assessments": assessments,
                    })
                })
                .collect(),
            AssistantAsk::Grades => self.cached_grade_history(flow).map_or(Value::Null, |g| {
                let semesters: Vec<Value> = g
                    .sessions
                    .into_iter()
                    .map(|s| {
                        let courses: Vec<Value> = s
                            .courses
                            .into_iter()
                            .map(|c| {
                                json!({
                                    "code": c.code, "title": c.title,
                                    "credits": c.credits, "grade": c.grade,
                                })
                            })
                            .collect();
                        json!({
                            "session": s.label, "gpa": s.gpa.filter(|_| insights),
                            "courses": courses,
                        })
                    })
                    .collect();
                json!({
                    "cgpa": g.cgpa, "creditsEarned": g.credits_earned,
                    "creditsRegistered": g.credits_registered, "semesters": semesters,
                })
            }),
            AssistantAsk::Outings => {
                let general = self.cached_general_outing(flow.clone());
                let weekend = self.cached_weekend_outing(flow);
                general
                    .map(|o| o.requests)
                    .unwrap_or_default()
                    .into_iter()
                    .chain(weekend.map(|o| o.requests).unwrap_or_default())
                    .map(|r| {
                        let times: Vec<String> = r
                            .when
                            .into_iter()
                            .filter(|w| insights || w.label.as_deref() != Some("Away"))
                            .map(|w| match w.label {
                                Some(label) => format!("{label}: {}", w.text),
                                None => w.text,
                            })
                            .collect();
                        json!({
                            "weekend": r.kind == OutingKind::Weekend, "place": r.place,
                            "purpose": r.purpose,
                            "standing": format!("{:?}", r.standing).to_lowercase(),
                            "status": r.status, "times": times, "upcoming": r.highlight,
                        })
                    })
                    .collect()
            }
            AssistantAsk::Calendar {
                from_days_from_today,
                days,
            } => {
                let from = today + from_days_from_today;
                self.cached_calendar(flow, String::new())
                    .map(|c| c.months)
                    .unwrap_or_default()
                    .into_iter()
                    .flat_map(|m| m.days)
                    .filter(|d| (from..from + days).contains(&d.day))
                    .filter_map(|d| {
                        let mark = snake(&format!("{:?}", d.mark?));
                        Some(json!({ "date": d.date, "mark": mark, "title": d.title }))
                    })
                    .collect()
            }
            AssistantAsk::MessMenu {
                tables,
                name,
                days_from_today,
            } => {
                let day = today + days_from_today;
                let (year, month, _) = ymd(day);
                let settings = self.settings();
                read_mess_menu(tables, name, year, month).map_or(Value::Null, |menu| {
                    let windows = settings.mess_windows();
                    mess_day(&menu, settings.mess_sheet.as_deref(), &windows, day)
                })
            }
        };
        answer.to_string()
    }
}

impl Core {
    fn attendance_plan_json(&self, flow: String, insights: bool) -> Value {
        if !insights {
            return json!([]);
        }
        let skips = self.settings().effective_skip_advice();
        let courses = self
            .cached_attendance(flow.clone())
            .map(|a| a.courses)
            .unwrap_or_default();
        self.attendance_outlook(flow)
            .into_iter()
            .map(|o| {
                let a = courses.iter().find(|c| c.key == o.key);
                let p = o.plan;
                let advice = a
                    .filter(|a| !a.safe || skips)
                    .map(|a| a.advice.clone())
                    .unwrap_or_default();
                let code = a.map_or_else(
                    || o.key.split('.').next().unwrap_or_default().to_owned(),
                    |a| a.code.clone(),
                );
                json!({
                    "course": a.map(|a| a.name.clone()).unwrap_or_default(), "code": code,
                    "lab": o.key.ends_with(".lab"), "until": p.until.unwrap_or_default(),
                    "untilDate": iso(p.until_day), "attended": p.attended, "held": p.held,
                    "upcoming": p.upcoming, "unposted": p.unposted,
                    "canMiss": if skips { p.can_miss } else { 0 },
                    "mustAttend": p.must_attend, "bestPercent": p.best_percent,
                    "advice": advice, "debarred": a.is_some_and(|a| a.debarred),
                })
            })
            .collect()
    }
}

/// `day`'s meals on the picked sheet; null when the menu doesn't cover that day.
fn mess_day(menu: &MessMenu, picked: Option<&str>, windows: &[MealWindow], day: i32) -> Value {
    let Some(sheet) = menu
        .sheets
        .iter()
        .find(|s| Some(s.name.as_str()) == picked)
        .or_else(|| menu.sheets.first())
    else {
        return Value::Null;
    };
    let (_, month, dom) = ymd(day);
    if menu.month.is_some_and(|m| m != month) || !sheet.has_day(dom) {
        return Value::Null;
    }
    let meals: Vec<Value> = [Meal::Breakfast, Meal::Lunch, Meal::Snacks, Meal::Dinner]
        .into_iter()
        .zip(windows)
        .map(|(meal, w)| {
            let dishes: Vec<Value> = sheet
                .items_for(dom, meal)
                .into_iter()
                .map(|i| json!({ "name": i.name, "nonVeg": i.non_veg }))
                .collect();
            json!({
                "meal": meal.label(), "start": hhmm(w.start), "end": hhmm(w.end), "dishes": dishes,
            })
        })
        .collect();
    json!({ "date": iso(day), "sheet": sheet.name, "meals": meals })
}

fn class_json(s: &ClassSlot, day: i32) -> Value {
    let room: Vec<&str> = [s.room.as_str(), s.block.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
    json!({
        "course": s.name, "code": s.code, "date": iso(day), "start": hhmm(s.start),
        "end": hhmm(s.end), "room": room.join(" "), "faculty": s.faculty,
        "lab": s.kind == ClassKind::Lab,
    })
}

/// YYYY-MM-DD.
fn iso(day: i32) -> String {
    records::civil_date(i64::from(day))
}

/// (year, month 1–12, day of month).
fn ymd(day: i32) -> (i32, i32, i32) {
    let iso = iso(day);
    let mut parts = iso.split('-').map(|p| p.parse().unwrap_or(1));
    let mut next = || parts.next().unwrap_or(1);
    (next(), next(), next())
}

/// HH:MM on a 24-hour clock.
fn hhmm(minutes: i32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// `LabFat` → `lab_fat`.
fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests;
