//! Interactive Semester Wrapped story deck (`features/wrapped/`):
//! top progress bars with semester header, distinct adjacent slide inks, haptic ticks on every
//! slide change, swipe-down to close (>140dp), interactive Attendance Guessing Game, interactive
//! Sealed Title reveal, rich Bento Summary, and Outro Hub with Jump-to-slide, Copy summary,
//! Switch semester, Replay, and Close.

use crate::design::SpFont;
use rune::{Align, Color, El, Haptic, HapticOutcome, Phase, Transition, col, el, row, text};
use vtop_analytics::wrapped::{WrappedDay, WrappedGuess, WrappedReport, WrappedTitle};

use crate::design::{MONTHS, Scheme, Tone, WEEKDAYS, civil, d_mmm, springs, ty};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};
use crate::state::{AppState, SemesterTarget};

/// Slide colour tone (None = plain surface, used by Summary & Outro).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlideInk {
    Accent,
    Success,
    Warning,
    Danger,
    Lab,
}

impl SlideInk {
    const ALL: [Self; 5] = [
        Self::Accent,
        Self::Success,
        Self::Warning,
        Self::Lab,
        Self::Danger,
    ];

    fn tone(self, sc: Scheme) -> Tone {
        match self {
            Self::Accent => sc.accent,
            Self::Success => sc.success,
            Self::Warning => sc.warning,
            Self::Danger => sc.danger,
            Self::Lab => sc.lab,
        }
    }
}

struct Palette {
    bg: Color,
    shape: Color,
    text: Color,
    on_shape: Color,
    panel: Color,
}

fn resolve_palette(ink: Option<SlideInk>, sc: Scheme) -> Palette {
    match ink {
        Some(i) => {
            let t = i.tone(sc);
            Palette {
                bg: t.subtle,
                shape: t.base,
                text: t.on_subtle,
                on_shape: sc.surface,
                panel: sc.surface.alpha(if sc.dark { 0.45 } else { 0.62 }),
            }
        }
        None => Palette {
            bg: sc.surface,
            shape: sc.primary,
            text: sc.on_surface,
            on_shape: sc.surface,
            panel: sc.surface_container,
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlideKind {
    Opening,
    Attendance,
    Streak,
    Mosaic,
    Courses,
    CloseCall,
    Rhythm,
    Time,
    Ffcs,
    Exams,
    Marks,
    Grades,
    Degree,
    Campus,
    Mixtape,
    Title,
    Summary,
    Outro,
}

/// One slide in the Wrapped story deck.
pub struct Slide {
    pub name: &'static str,
    label: &'static str,
    ink: Option<SlideInk>,
    semester_line: bool,
    kind: SlideKind,
}

fn title_label(t: WrappedTitle) -> &'static str {
    match t {
        WrappedTitle::Topper => "The Topper",
        WrappedTitle::GhostGenius => "The Ghost Genius",
        WrappedTitle::ExamClutch => "The Exam Clutch",
        WrappedTitle::Perfectionist => "The Perfectionist",
        WrappedTitle::Comeback => "The Comeback",
        WrappedTitle::EdgeWalker => "The 75% Tactician",
        WrappedTitle::IronStreak => "The Iron Streak",
        WrappedTitle::EarlyRegular => "The 8 AM Regular",
        WrappedTitle::Regular => "The Regular",
        WrappedTitle::ClubCaptain => "The Club Captain",
        WrappedTitle::LabRat => "The Lab Rat",
        WrappedTitle::Explorer => "The Explorer",
        WrappedTitle::Stairmaster => "The Stairmaster",
        WrappedTitle::NightOwl => "The Night Owl",
        WrappedTitle::SteadyCruiser => "The Steady Cruiser",
    }
}

fn title_reason(t: WrappedTitle, r: &WrappedReport) -> String {
    match t {
        WrappedTitle::Topper => r
            .grades
            .as_ref()
            .map(|g| format!("A {:.2} GPA this semester", g.gpa)),
        WrappedTitle::GhostGenius => r.grades.as_ref().and_then(|g| {
            r.attendance
                .as_ref()
                .map(|a| format!("{}% attendance, and still a {:.2} GPA", a.percent, g.gpa))
        }),
        WrappedTitle::ExamClutch => r
            .marks
            .as_ref()
            .and_then(|m| m.cat_change)
            .map(|c| format!("Up {c} points from CAT-1 to CAT-2, on average")),
        WrappedTitle::Perfectionist => r.full_marks.as_ref().map(|f| {
            format!(
                "{} out of {}",
                count(f.count, "full mark"),
                count(f.of, "assessment")
            )
        }),
        WrappedTitle::Comeback => r.comeback.as_ref().map(|c| {
            format!(
                "From {}% in {} to {}% at the end",
                c.low_percent,
                month_name(c.low_day),
                c.final_percent
            )
        }),
        WrappedTitle::EdgeWalker => r.close_call.as_ref().map(|c| {
            format!(
                "{} got down to {} to spare, and you never slipped under 75%",
                short_course(&c.course),
                count_es(c.spare.unwrap_or(0), "class", "classes")
            )
        }),
        WrappedTitle::IronStreak => r
            .streak
            .as_ref()
            .map(|s| format!("{} classes in a row without a miss", s.length)),
        WrappedTitle::EarlyRegular => r
            .habits
            .as_ref()
            .and_then(|h| h.early_percent)
            .map(|p| format!("{p}% of your 8 AM classes, attended")),
        WrappedTitle::Regular => r
            .attendance
            .as_ref()
            .map(|a| format!("{}% attendance, all semester", a.percent)),
        WrappedTitle::ClubCaptain => r.on_duty.as_ref().map(|o| {
            format!(
                "{} classes on OD across {}",
                o.classes,
                count(o.days, "day")
            )
        }),
        WrappedTitle::LabRat => r.time.as_ref().map(|t| {
            format!(
                "{} of your {} class hours in labs",
                (t.lab_minutes + 30) / 60,
                (t.minutes + 30) / 60
            )
        }),
        WrappedTitle::Explorer => r
            .outings
            .as_ref()
            .map(|o| format!("{} trips off campus", o.leaves + o.weekends)),
        WrappedTitle::Stairmaster => r
            .moves
            .as_ref()
            .map(|m| format!("{} floors climbed between classes", m.floors)),
        WrappedTitle::NightOwl => r
            .day_half
            .as_ref()
            .map(|d| format!("{}% of your classes started at 2 PM or later", d.percent)),
        WrappedTitle::SteadyCruiser => r.attendance.as_ref().map(|a| {
            format!(
                "{}% across {}, no drama",
                a.percent,
                count(r.courses, "course")
            )
        }),
    }
    .unwrap_or_else(|| "You did this semester your own way.".into())
}

fn title_short(t: WrappedTitle, r: &WrappedReport) -> String {
    match t {
        WrappedTitle::Topper => r.grades.as_ref().map(|g| format!("GPA {:.2}", g.gpa)),
        WrappedTitle::GhostGenius => r.grades.as_ref().and_then(|g| {
            r.attendance
                .as_ref()
                .map(|a| format!("{}%, GPA {:.2}", a.percent, g.gpa))
        }),
        WrappedTitle::ExamClutch => r
            .marks
            .as_ref()
            .and_then(|m| m.cat_change)
            .map(|c| format!("CAT-2 +{c}")),
        WrappedTitle::Perfectionist => r.full_marks.as_ref().map(|f| count(f.count, "full mark")),
        WrappedTitle::Comeback => r
            .comeback
            .as_ref()
            .map(|c| format!("{}% → {}%", c.low_percent, c.final_percent)),
        WrappedTitle::EdgeWalker => r.close_call.as_ref().map(|c| {
            format!(
                "{} to spare",
                count_es(c.spare.unwrap_or(0), "class", "classes")
            )
        }),
        WrappedTitle::IronStreak => r.streak.as_ref().map(|s| format!("{} in a row", s.length)),
        WrappedTitle::EarlyRegular => r
            .habits
            .as_ref()
            .and_then(|h| h.early_percent)
            .map(|p| format!("8 AM: {p}%")),
        WrappedTitle::Regular | WrappedTitle::SteadyCruiser => {
            r.attendance.as_ref().map(|a| format!("{}% att", a.percent))
        }
        WrappedTitle::ClubCaptain => r.on_duty.as_ref().map(|o| format!("{} on OD", o.classes)),
        WrappedTitle::LabRat => r
            .time
            .as_ref()
            .map(|t| format!("{}h labs", (t.lab_minutes + 30) / 60)),
        WrappedTitle::Explorer => r
            .outings
            .as_ref()
            .map(|o| count(o.leaves + o.weekends, "trip")),
        WrappedTitle::Stairmaster => r.moves.as_ref().map(|m| format!("{} floors", m.floors)),
        WrappedTitle::NightOwl => r.day_half.as_ref().map(|d| format!("{}% PM", d.percent)),
    }
    .unwrap_or_default()
}

fn count(n: i32, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn count_es(n: i32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn month_name(day: i32) -> &'static str {
    let (_, m, _) = civil(day);
    MONTHS.get(m.saturating_sub(1)).copied().unwrap_or("Month")
}

fn short_course(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed
        .split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    if w.len() <= 3 && w.chars().all(|c| c.is_ascii_uppercase()) {
                        w.to_string()
                    } else {
                        format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase())
                    }
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn first_name(s: &AppState) -> Option<String> {
    let raw = s.profile.as_ref()?.name.trim();
    if raw.is_empty() {
        return None;
    }
    let parts: Vec<&str> = raw.split_whitespace().collect();
    let pick = parts.get(1).or_else(|| parts.first())?;
    let mut chars = pick.chars();
    let first = chars.next()?;
    Some(format!(
        "{}{}",
        first.to_uppercase(),
        chars.as_str().to_lowercase()
    ))
}

fn guess_label(g: &WrappedGuess) -> String {
    match g.to {
        Some(to) => format!("{}–{}%", g.from, to),
        None => format!("{}%+", g.from),
    }
}

fn fallback_guesses(percent: i32) -> Vec<WrappedGuess> {
    let buckets = [(60, Some(74)), (75, Some(82)), (83, Some(89)), (90, None)];
    buckets
        .into_iter()
        .map(|(from, to)| {
            let hi = to.unwrap_or(100);
            let off = if percent < from {
                percent - from
            } else if percent > hi {
                percent - hi
            } else {
                0
            };
            WrappedGuess { from, to, off }
        })
        .collect()
}

/// Builds the full Compose-parity story deck in `Slides.kt` order with `distinctInks` re-toning
/// so no two neighbouring slides share a colour.
pub fn slides(r: &WrappedReport) -> Vec<Slide> {
    let mut story: Vec<Slide> = vec![Slide {
        name: "opening",
        label: "Opening",
        ink: Some(SlideInk::Accent),
        semester_line: true,
        kind: SlideKind::Opening,
    }];
    if r.attendance.as_ref().is_some_and(|a| a.counted > 0) {
        story.push(Slide {
            name: "attendance",
            label: "Attendance",
            ink: Some(SlideInk::Success),
            semester_line: true,
            kind: SlideKind::Attendance,
        });
    }
    if r.streak.is_some() {
        story.push(Slide {
            name: "streak",
            label: "Streak",
            ink: Some(SlideInk::Warning),
            semester_line: true,
            kind: SlideKind::Streak,
        });
    }
    if r.mosaic.as_ref().is_some_and(|m| m.class_days > 0) {
        story.push(Slide {
            name: "mosaic",
            label: "Days",
            ink: Some(SlideInk::Lab),
            semester_line: true,
            kind: SlideKind::Mosaic,
        });
    }
    if r.attendance.as_ref().is_some_and(|a| {
        !a.best.trim().is_empty() && !a.least.trim().is_empty() && a.best != a.least
    }) {
        story.push(Slide {
            name: "courses",
            label: "Courses",
            ink: Some(SlideInk::Success),
            semester_line: true,
            kind: SlideKind::Courses,
        });
    }
    if r.close_call.is_some() {
        story.push(Slide {
            name: "close_call",
            label: "Close call",
            ink: Some(SlideInk::Danger),
            semester_line: true,
            kind: SlideKind::CloseCall,
        });
    }
    if r.day_half.is_some()
        || r.habits.as_ref().is_some_and(|h| {
            h.worst_weekday.is_some() || h.quietest_weekday.is_some() || h.early_percent.is_some()
        })
    {
        story.push(Slide {
            name: "rhythm",
            label: "Rhythm",
            ink: Some(SlideInk::Lab),
            semester_line: true,
            kind: SlideKind::Rhythm,
        });
    }
    if r.time.as_ref().is_some_and(|t| t.minutes > 0) {
        story.push(Slide {
            name: "time",
            label: "Time",
            ink: Some(SlideInk::Accent),
            semester_line: true,
            kind: SlideKind::Time,
        });
    }
    if r.ffcs.is_some() {
        story.push(Slide {
            name: "ffcs",
            label: "FFCS",
            ink: Some(SlideInk::Warning),
            semester_line: true,
            kind: SlideKind::Ffcs,
        });
    }
    if r.exams.as_ref().is_some_and(|e| e.cats + e.fats > 0) {
        story.push(Slide {
            name: "exams",
            label: "Exams",
            ink: Some(SlideInk::Danger),
            semester_line: true,
            kind: SlideKind::Exams,
        });
    }
    if r.marks.as_ref().is_some_and(|m| {
        m.best_cat.is_some()
            || m.best_course.is_some()
            || m.cat_change.is_some_and(|c| c > 0)
            || m.most_improved.is_some()
    }) || r.assessments.is_some()
    {
        story.push(Slide {
            name: "marks",
            label: "Marks",
            ink: Some(SlideInk::Lab),
            semester_line: true,
            kind: SlideKind::Marks,
        });
    }
    if r.grades.is_some() {
        story.push(Slide {
            name: "grades",
            label: "Grades",
            ink: Some(SlideInk::Success),
            semester_line: true,
            kind: SlideKind::Grades,
        });
    }
    if r.cgpa.is_some() || r.degree.is_some() {
        story.push(Slide {
            name: "degree",
            label: "CGPA",
            ink: Some(SlideInk::Accent),
            semester_line: true,
            kind: SlideKind::Degree,
        });
    }
    if r.outings.is_some() || r.campus.is_some() || r.moves.is_some() {
        story.push(Slide {
            name: "campus",
            label: "Campus",
            ink: Some(SlideInk::Warning),
            semester_line: true,
            kind: SlideKind::Campus,
        });
    }
    if r.mixtape.is_some() {
        story.push(Slide {
            name: "mixtape",
            label: "Mixtape",
            ink: Some(SlideInk::Lab),
            semester_line: true,
            kind: SlideKind::Mixtape,
        });
    }
    story.push(Slide {
        name: "title",
        label: "Title",
        ink: Some(SlideInk::Accent),
        semester_line: true,
        kind: SlideKind::Title,
    });

    // Ensure no two consecutive story slides share the same tone (`distinctInks` in `Slides.kt`).
    for i in 1..story.len() {
        let prev = story[i - 1].ink;
        let cur = story[i].ink;
        let next = story.get(i + 1).and_then(|s| s.ink);
        if cur.is_some() && cur == prev {
            if let Some(alt) = SlideInk::ALL
                .into_iter()
                .find(|&cand| Some(cand) != prev && Some(cand) != next)
            {
                story[i].ink = Some(alt);
            }
        }
    }

    story.push(Slide {
        name: "summary",
        label: "Summary",
        ink: None,
        semester_line: false,
        kind: SlideKind::Summary,
    });
    story.push(Slide {
        name: "outro",
        label: "Outro",
        ink: None,
        semester_line: false,
        kind: SlideKind::Outro,
    });
    story
}

fn plain_summary_text(r: &WrappedReport, name: Option<&str>) -> String {
    let mut lines = Vec::new();
    let header = match name {
        Some(n) => format!(
            "{n}'s {} Wrapped — {}",
            r.semester_name,
            title_label(r.title)
        ),
        None => format!("{} Wrapped — {}", r.semester_name, title_label(r.title)),
    };
    lines.push(header);
    if let Some(a) = &r.attendance {
        lines.push(format!(
            "Attendance: {}% ({}/{} classes{})",
            a.percent,
            a.attended,
            a.counted,
            if a.on_duty > 0 {
                format!(", {} OD", a.on_duty)
            } else {
                String::new()
            }
        ));
    }
    if let Some(st) = &r.streak {
        lines.push(format!("Longest streak: {} classes in a row", st.length));
    }
    if let Some(t) = &r.time {
        let day = WEEKDAYS
            .get(t.busiest_weekday.clamp(0, 6) as usize)
            .copied()
            .unwrap_or("Monday");
        lines.push(format!(
            "Time in class: {} hours ({} classes, busiest {day})",
            (t.minutes + 30) / 60,
            t.classes
        ));
    }
    if let Some(g) = &r.grades {
        lines.push(format!("Semester GPA: {:.2}", g.gpa));
    }
    if let Some(c) = &r.cgpa {
        lines.push(format!(
            "CGPA: {:.2} ({:.0} credits)",
            c.after, c.credits_total
        ));
    }
    lines.push("Made with Vitap Mate".into());
    lines.join("\n")
}

fn chip(label: impl Into<String>, p: &Palette) -> El {
    el().px(12.0)
        .py(6.0)
        .radius(999.0)
        .fill(p.text.alpha(0.14))
        .child(
            text(label.into())
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(p.text)
                .truncate(),
        )
}

fn stat_card(value: String, label: &str, p: &Palette) -> El {
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .px(14.0)
        .py(12.0)
        .gap(3.0)
        .radius(18.0)
        .fill(p.panel)
        .child(
            text(value)
                .sp(ty::TITLE_LARGE_EMPH)
                .color(p.shape)
                .truncate(),
        )
        .child(
            text(label.to_string())
                .sp(ty::LABEL_MEDIUM)
                .color(p.text.alpha(0.85))
                .wrap(),
        )
}

fn render_opening(r: &WrappedReport, name: Option<&str>, p: &Palette) -> El {
    let short = r
        .semester_name
        .split_whitespace()
        .next()
        .unwrap_or(&r.semester_name)
        .to_string();
    let badge_text = format!(
        "{}{}",
        short.chars().next().unwrap_or('F').to_uppercase(),
        civil(r.first_day).0 % 100
    );
    let facts = [
        (r.span_days > 0).then(|| count(r.span_days, "day")),
        (r.courses > 0).then(|| count(r.courses, "course")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    let hero = el().w_full().grow(1.0).min_h(190.0).center().child(
        el().size(280.0, 210.0)
            .child(
                expressive_badge(BadgeShape::Cookie4, 42.0, p.shape.alpha(0.45), el())
                    .absolute(6.0, 152.0),
            )
            .child(
                expressive_badge(BadgeShape::Clover4, 82.0, p.text.alpha(0.85), el())
                    .absolute(190.0, 4.0)
                    .rotate(12.0_f32.to_radians()),
            )
            .child(
                expressive_badge(BadgeShape::Burst, 66.0, p.shape.alpha(0.55), el())
                    .absolute(202.0, 134.0),
            )
            .child(
                expressive_badge(
                    BadgeShape::Cookie9,
                    170.0,
                    p.shape,
                    text(badge_text)
                        .sp(ty::DISPLAY_LARGE_EMPH)
                        .color(p.on_shape),
                )
                .absolute(36.0, 18.0)
                .rotate(-8.0_f32.to_radians()),
            ),
    );

    let mut ticker = row().w_full().gap(6.0);
    for code in r.course_codes.iter().take(4) {
        ticker = ticker.child(
            el().h(28.0)
                .px(10.0)
                .radius(14.0)
                .fill(p.panel)
                .center()
                .child(text(code.clone()).sp(ty::LABEL_MEDIUM_SEMI).color(p.text)),
        );
    }

    let sub = match name {
        Some(n) => format!("{n}, let's check the receipts."),
        None => "Let's check the receipts.".to_string(),
    };

    let mut body = col().w_full().h_full().gap(10.0);
    if !facts.is_empty() {
        body = body.child(
            row()
                .px(14.0)
                .py(7.0)
                .gap(8.0)
                .center_y()
                .radius(999.0)
                .fill(p.text.alpha(0.14))
                .child(el().size(8.0, 8.0).radius(4.0).fill(p.shape))
                .child(text(facts).sp(ty::LABEL_MEDIUM_SEMI).color(p.text)),
        );
    }
    body = body.child(hero);
    if !r.course_codes.is_empty() {
        body = body.child(ticker);
    }
    body.child(
        text(format!("{short},\nwrapped"))
            .sp(ty::WRAPPED_H)
            .color(p.text)
            .wrap()
            .mt(6.0),
    )
    .child(
        text(sub)
            .sp(ty::BODY_LARGE)
            .color(p.text.alpha(0.84))
            .wrap(),
    )
}

/// Interactive Attendance Guessing Game slide (`SlidesIntro.kt:122-266`).
fn render_attendance(s: &AppState, r: &WrappedReport, p: &Palette) -> El {
    let Some(a) = &r.attendance else {
        return el();
    };
    let guesses = if a.guesses.is_empty() {
        fallback_guesses(a.percent)
    } else {
        a.guesses.clone()
    };
    let revealed = s.wrapped_guess_revealed;
    let picked_idx = s.wrapped_guess.and_then(|i| usize::try_from(i).ok());
    let picked = picked_idx.and_then(|i| guesses.get(i));

    let (kicker, heading, sub) = if !revealed {
        (
            "Before the big number".to_string(),
            "Guess your\nattendance".to_string(),
            if r.courses > 1 {
                format!("All {} courses together, OD counts as present.", r.courses)
            } else {
                "OD counts as present.".to_string()
            },
        )
    } else if let Some(g) = picked {
        let (h, b) = if g.off == 0 {
            (
                "Nailed it",
                "Spot on. You know your attendance.".to_string(),
            )
        } else if g.off > 0 {
            (
                "You undersold\nyourself",
                format!("Off by {}. Modest, and a little wrong.", g.off),
            )
        } else {
            (
                "A little\noptimistic",
                format!("Off by {}. Optimism is free.", -g.off),
            )
        };
        (format!("You guessed {}", guess_label(g)), h.to_string(), b)
    } else {
        (
            "Your attendance".to_string(),
            "You showed up.".to_string(),
            format!(
                "{} of {} classes attended{}",
                a.attended,
                a.counted,
                if r.courses > 1 {
                    format!(", across all {} courses", r.courses)
                } else {
                    String::new()
                }
            ),
        )
    };

    // Non-interactive middle hero (leaves center clear for `wrapped.next` tap-through!).
    let hero = el()
        .w_full()
        .grow(1.0)
        .min_h(150.0)
        .center()
        .child(if !revealed {
            expressive_badge(
                BadgeShape::Cookie9,
                168.0,
                p.shape,
                text("?").sp(ty::HERO_PERCENT).color(p.on_shape),
            )
        } else {
            expressive_badge(
                BadgeShape::Clover4,
                178.0,
                p.shape,
                text(format!("{}%", a.percent))
                    .sp(ty::DISPLAY_LARGE_EMPH)
                    .color(p.on_shape),
            )
            .rotate(-6.0_f32.to_radians())
        });

    // 2×2 interactive guess pills
    let mut pills = col().w_full().gap(8.0);
    for (row_idx, chunk) in guesses.chunks(2).enumerate() {
        let mut r_el = row().w_full().gap(8.0);
        for (col_idx, g) in chunk.iter().enumerate() {
            let idx = row_idx * 2 + col_idx;
            let hit = revealed && g.off == 0;
            let miss = revealed && picked_idx == Some(idx) && !hit;
            let lbl = guess_label(g);
            let is_hit = g.off == 0;
            let mut btn = col()
                .key(format!("wrapped.guess.{idx}"))
                .role("button")
                .label(format!("Guess {lbl}"))
                .grow(1.0)
                .shrink()
                .h(52.0)
                .px(10.0)
                .center()
                .gap(2.0)
                .radius(if hit { 16.0 } else { 26.0 })
                .fill(if hit {
                    p.shape
                } else if miss {
                    Color::TRANSPARENT
                } else {
                    p.panel
                });
            if miss {
                btn = btn.border(2.0, p.text.alpha(0.55));
            }
            if revealed && !hit && !miss {
                btn = btn.opacity(0.35);
            }
            if !revealed {
                btn = btn.focusable(true).press_scale(0.95).on_press(
                    move |st: &mut AppState, tx: &mut rune::Tx| {
                        st.wrapped_guess = Some(idx as i32);
                        st.wrapped_guess_revealed = true;
                        if st.settings.haptics {
                            if is_hit {
                                tx.haptic(Haptic::Notify(HapticOutcome::Success));
                            } else {
                                tx.haptic(Haptic::Selection);
                            }
                        }
                    },
                );
            }
            let mut inner = row().center_y().gap(6.0);
            if hit {
                inner = inner.child(lucide(Icon::Check, 16.0, p.on_shape));
            } else if miss {
                inner = inner.child(lucide(Icon::X, 15.0, p.text));
            }
            inner = inner.child(text(lbl).sp(ty::TITLE_SMALL_EMPH).color(if hit {
                p.on_shape
            } else {
                p.text
            }));
            btn = btn.child(inner);
            if miss {
                btn = btn.child(
                    text("your guess")
                        .sp(ty::LABEL_SMALL)
                        .color(p.text.alpha(0.8)),
                );
            }
            r_el = r_el.child(btn);
        }
        pills = pills.child(r_el);
    }

    let caption = if !revealed {
        "Tap one. VTOP already knows.".to_string()
    } else if a.on_duty > 0 {
        format!(
            "{} of {} classes, {} on OD",
            a.attended, a.counted, a.on_duty
        )
    } else {
        format!("{} of {} classes attended", a.attended, a.counted)
    };

    let mut content = col()
        .w_full()
        .h_full()
        .gap(8.0)
        .child(
            text(kicker)
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(text(heading).sp(ty::WRAPPED_H).color(p.text).wrap())
        .child(
            text(sub)
                .sp(ty::BODY_MEDIUM)
                .color(p.text.alpha(0.85))
                .wrap(),
        )
        .child(hero)
        .child(pills)
        .child(
            text(caption)
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(p.text.alpha(0.85))
                .align(Align::Center)
                .w_full()
                .mt(4.0),
        );

    if !revealed {
        content = content.child(
            row().w_full().justify_end().mt(4.0).child(
                row()
                    .key("wrapped.skip")
                    .role("button")
                    .label("Skip")
                    .focusable(true)
                    .h(40.0)
                    .px(16.0)
                    .gap(6.0)
                    .center()
                    .radius(20.0)
                    .fill(p.text.alpha(0.14))
                    .press_scale(0.95)
                    .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
                        st.wrapped_guess = None;
                        st.wrapped_guess_revealed = true;
                        if st.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                    })
                    .child(text("Skip").sp(ty::LABEL_LARGE_EMPH).color(p.text)),
            ),
        );
    } else if a.on_duty > 0 {
        let od_text = if let Some(o) = &r.on_duty {
            format!("{} on OD · {}", o.classes, count(o.days, "day"))
        } else {
            format!("{} classes on OD", a.on_duty)
        };
        content = content.child(row().w_full().center().mt(2.0).child(chip(od_text, p)));
    }
    content
}

fn render_streak(r: &WrappedReport, p: &Palette) -> El {
    let Some(st) = &r.streak else {
        return el();
    };
    let total = st.total.max(st.length).max(1);
    let share = ((st.length as f32 / total as f32) * 100.0).round() as i32;
    let before = st.offset.max(0) as f32;
    let run = st.length.max(1) as f32;
    let after = (total - st.offset.max(0) - st.length).max(0) as f32;

    let mut run_bar = row().w_full().h(36.0).radius(14.0).fill(p.text.alpha(0.14));
    if before > 0.0 {
        run_bar = run_bar.child(el().h(36.0).grow(before).shrink());
    }
    run_bar = run_bar.child(el().h(36.0).grow(run).shrink().radius(14.0).fill(p.shape));
    if after > 0.0 {
        run_bar = run_bar.child(el().h(36.0).grow(after).shrink());
    }

    let mut body = col()
        .w_full()
        .h_full()
        .gap(10.0)
        .child(
            text("Longest streak")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            text(format!("{}", st.length))
                .sp(ty::HERO_PERCENT)
                .color(p.shape)
                .mt(8.0),
        )
        .child(
            text("classes in a row")
                .sp(ty::HEADLINE_LARGE_EMPH)
                .color(p.text),
        )
        .child(
            text(format!(
                "Your longest run without a miss, {} to {}",
                d_mmm(st.first_day),
                d_mmm(st.last_day)
            ))
            .sp(ty::BODY_LARGE)
            .color(p.text.alpha(0.84))
            .wrap(),
        )
        .child(el().grow(1.0))
        .child(run_bar)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(
                    text(d_mmm(r.first_day))
                        .sp(ty::LABEL_MEDIUM)
                        .color(p.text.alpha(0.75)),
                )
                .child(
                    text(d_mmm(r.last_day))
                        .sp(ty::LABEL_MEDIUM)
                        .color(p.text.alpha(0.75)),
                ),
        )
        .child(
            text(format!("{} of {} classes, {}%", st.length, total, share))
                .sp(ty::TITLE_SMALL_EMPH)
                .color(p.text),
        );

    if st.perfect_weeks > 0 {
        let mut pips = row().gap(5.0);
        for _ in 0..st.perfect_weeks.min(16) {
            pips = pips.child(el().size(12.0, 24.0).radius(6.0).fill(p.shape));
        }
        body = body
            .child(
                text(count(st.perfect_weeks, "perfect week"))
                    .sp(ty::LABEL_LARGE_EMPH)
                    .color(p.text)
                    .mt(6.0),
            )
            .child(pips);
    }
    body
}

fn render_mosaic(r: &WrappedReport, p: &Palette) -> El {
    let Some(m) = &r.mosaic else {
        return el();
    };
    let present = m
        .days
        .iter()
        .filter(|d| matches!(d, WrappedDay::AllPresent | WrappedDay::OnDuty))
        .count();
    let mixed = m
        .days
        .iter()
        .filter(|d| matches!(d, WrappedDay::Mixed))
        .count();
    let absent = m
        .days
        .iter()
        .filter(|d| matches!(d, WrappedDay::AllAbsent))
        .count();

    let mut grid = col().w_full().gap(4.0);
    let visible_days: Vec<WrappedDay> = m
        .days
        .iter()
        .copied()
        .filter(|d| !matches!(d, WrappedDay::Outside))
        .take(98)
        .collect();
    for week in visible_days.chunks(14) {
        let mut r_el = row().w_full().gap(4.0);
        for &d in week {
            let color = match d {
                WrappedDay::AllPresent => p.shape,
                WrappedDay::OnDuty => p.shape.alpha(0.75),
                WrappedDay::Mixed => p.shape.alpha(0.45),
                WrappedDay::AllAbsent => p.text.alpha(0.28),
                WrappedDay::Holiday | WrappedDay::Exam => p.text.alpha(0.18),
                WrappedDay::NoClass | WrappedDay::Outside => p.text.alpha(0.08),
            };
            r_el = r_el.child(el().grow(1.0).shrink().h(16.0).radius(5.0).fill(color));
        }
        grid = grid.child(r_el);
    }

    let mut tiles = row()
        .w_full()
        .gap(8.0)
        .child(stat_card(format!("{present}"), "all-present days", p))
        .child(stat_card(format!("{mixed}"), "mixed days", p))
        .child(stat_card(format!("{absent}"), "full-miss days", p));

    if let Some(best_idx) = m.best_month.and_then(|i| usize::try_from(i).ok())
        && let Some(bm) = m.months.get(best_idx)
        && let Some(pct) = bm.percent
    {
        let mname = MONTHS
            .get((bm.month - 1).clamp(0, 11) as usize)
            .copied()
            .unwrap_or("Month");
        tiles = row()
            .w_full()
            .gap(8.0)
            .child(stat_card(format!("{mname} {pct}%"), "best month", p))
            .child(stat_card(format!("{present}"), "all-present days", p));
    }

    col()
        .w_full()
        .h_full()
        .gap(12.0)
        .child(
            text("Semester mosaic")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            text(format!("{}\nwith classes.", count(m.class_days, "day")))
                .sp(ty::WRAPPED_H)
                .color(p.text)
                .wrap(),
        )
        .child(el().grow(1.0))
        .child(grid)
        .child(tiles)
}

fn render_courses(r: &WrappedReport, p: &Palette) -> El {
    let Some(a) = &r.attendance else {
        return el();
    };
    let mut body = col()
        .w_full()
        .h_full()
        .gap(12.0)
        .child(
            text("Most attended")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            row()
                .w_full()
                .gap(14.0)
                .center_y()
                .child(expressive_badge(
                    BadgeShape::Cookie7,
                    82.0,
                    p.shape,
                    text(format!("{}%", a.best_percent))
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(p.on_shape),
                ))
                .child(
                    text(short_course(&a.best))
                        .sp(ty::HEADLINE_SMALL_EMPH)
                        .color(p.text)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        );

    for runner in a.top.iter().skip(1).take(2) {
        body = body.child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .radius(18.0)
                .fill(p.panel)
                .child(
                    text(format!("{}%", runner.percent))
                        .sp(ty::TITLE_MEDIUM_EMPH)
                        .color(p.shape),
                )
                .child(
                    text(short_course(&runner.name))
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(p.text)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        );
    }

    if !r.never_missed.is_empty() {
        let lbl = if r.never_missed.len() == 1 {
            format!("Never missed: {}", short_course(&r.never_missed[0]))
        } else {
            format!("Never missed in {} courses", r.never_missed.len())
        };
        body = body.child(chip(lbl, p));
    }

    body.child(el().grow(1.0)).child(
        col()
            .w_full()
            .padding(16.0)
            .gap(8.0)
            .radius(24.0)
            .fill(p.panel)
            .child(
                text("Least attended")
                    .sp(ty::LABEL_LARGE_EMPH)
                    .color(p.text.alpha(0.75)),
            )
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(
                        el().px(14.0).py(8.0).radius(16.0).fill(p.shape).child(
                            text(format!("{}%", a.least_percent))
                                .sp(ty::TITLE_LARGE_EMPH)
                                .color(p.on_shape),
                        ),
                    )
                    .child(
                        text(short_course(&a.least))
                            .sp(ty::TITLE_MEDIUM_EMPH)
                            .color(p.text)
                            .wrap()
                            .grow(1.0)
                            .shrink(),
                    ),
            ),
    )
}

fn render_close_call(r: &WrappedReport, p: &Palette) -> El {
    let Some(c) = &r.close_call else {
        return el();
    };
    let course = short_course(&c.course);
    let (hero_val, hero_sub, detail) = match c.spare {
        Some(0) => (
            "0".to_string(),
            "classes to spare".to_string(),
            format!(
                "{course} on {}: any miss and it was under 75%.",
                d_mmm(c.day)
            ),
        ),
        Some(sp) => (
            format!("{sp}"),
            if sp == 1 {
                "class to spare".to_string()
            } else {
                "classes to spare".to_string()
            },
            format!(
                "{course} on {}: you could miss just {} and stay at 75%.",
                d_mmm(c.day),
                count_es(sp, "more class", "more classes")
            ),
        ),
        None => (
            format!("{}%", c.percent),
            "your lowest".to_string(),
            format!(
                "You dipped to {}% in {course} on {}. You finished at {}%.",
                c.percent,
                d_mmm(c.day),
                c.final_percent
            ),
        ),
    };
    let frac = ((c.percent - 50) as f32 / 50.0).clamp(0.05, 1.0);
    let gauge = row()
        .w_full()
        .h(34.0)
        .radius(14.0)
        .fill(p.text.alpha(0.14))
        .child(el().h(34.0).grow(frac).shrink().radius(14.0).fill(p.shape))
        .child(el().h(34.0).grow((1.0 - frac).max(0.01)).shrink());

    col()
        .w_full()
        .h_full()
        .gap(10.0)
        .child(
            text("Close call")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(text(hero_val).sp(ty::HERO_PERCENT).color(p.shape).mt(8.0))
        .child(text(hero_sub).sp(ty::HEADLINE_LARGE_EMPH).color(p.text))
        .child(
            text(detail)
                .sp(ty::BODY_LARGE)
                .color(p.text.alpha(0.85))
                .wrap(),
        )
        .child(el().grow(1.0))
        .child(gauge)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text("50%").sp(ty::LABEL_MEDIUM).color(p.text.alpha(0.75)))
                .child(text("75%").sp(ty::LABEL_MEDIUM_SEMI).color(p.text))
                .child(text("100%").sp(ty::LABEL_MEDIUM).color(p.text.alpha(0.75))),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .mt(8.0)
                .child(stat_card(format!("{}%", c.percent), "that day", p))
                .child(stat_card(
                    format!("{}%", c.final_percent),
                    "where it finished",
                    p,
                )),
        )
}

fn render_rhythm(r: &WrappedReport, p: &Palette) -> El {
    let mut body = col().w_full().h_full().gap(10.0);
    if let Some(d) = &r.day_half {
        body = body
            .child(
                text(format!("{}%", d.percent))
                    .sp(ty::HERO_PERCENT)
                    .color(p.shape),
            )
            .child(
                text(if d.morning {
                    "A morning person"
                } else {
                    "An afternoon person"
                })
                .sp(ty::HEADLINE_LARGE_EMPH)
                .color(p.text),
            )
            .child(
                text(format!(
                    "{} of {} started {}",
                    d.classes,
                    count_es(d.total, "class", "classes"),
                    if d.morning {
                        "before noon"
                    } else {
                        "at 2 PM or later"
                    }
                ))
                .sp(ty::BODY_MEDIUM)
                .color(p.text.alpha(0.85))
                .wrap(),
            );
        if !d.by_hour.is_empty() {
            let max_v = d.by_hour.iter().copied().max().unwrap_or(1).max(1);
            let mut chart = row().w_full().h(88.0).gap(4.0);
            for (i, &n) in d.by_hour.iter().enumerate() {
                let on = if d.morning { i < 4 } else { i >= 6 };
                let bar_h = ((n as f32 / max_v as f32) * 80.0).max(6.0);
                chart = chart.child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .h_full()
                        .child(el().grow(1.0))
                        .child(el().w_full().h(bar_h).radius(6.0).fill(if on {
                            p.shape
                        } else {
                            p.text.alpha(0.18)
                        })),
                );
            }
            body = body.child(chart.mt(8.0)).child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text("8 AM").sp(ty::LABEL_SMALL).color(p.text.alpha(0.75)))
                    .child(text("noon").sp(ty::LABEL_SMALL).color(p.text.alpha(0.75)))
                    .child(text("2 PM").sp(ty::LABEL_SMALL).color(p.text.alpha(0.75)))
                    .child(text("6 PM").sp(ty::LABEL_SMALL).color(p.text.alpha(0.75))),
            );
        }
    } else {
        body = body.child(text("Your class rhythm").sp(ty::WRAPPED_H).color(p.text));
    }

    body = body.child(el().grow(1.0));
    if let Some(h) = &r.habits {
        let mut cards = row().w_full().gap(8.0);
        let mut has_card = false;
        if let Some(w) = h.worst_weekday.filter(|_| h.worst_weekday_misses > 0) {
            let day = WEEKDAYS
                .get(w.clamp(0, 6) as usize)
                .copied()
                .unwrap_or("Mon");
            cards = cards.child(stat_card(
                day.to_string(),
                &format!("worst day, {} misses", h.worst_weekday_misses),
                p,
            ));
            has_card = true;
        }
        if let Some(q) = h.quietest_weekday {
            let day = WEEKDAYS
                .get(q.clamp(0, 6) as usize)
                .copied()
                .unwrap_or("Fri");
            cards = cards.child(stat_card(day.to_string(), "quietest weekday", p));
            has_card = true;
        }
        if has_card {
            body = body.child(cards);
        }
        if let Some(early) = h.early_percent.filter(|_| h.early_classes > 0) {
            body = body.child(
                row()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(14.0)
                    .center_y()
                    .radius(20.0)
                    .fill(p.panel)
                    .child(
                        text(format!("{early}%"))
                            .sp(ty::HEADLINE_MEDIUM_EMPH)
                            .color(p.shape),
                    )
                    .child(
                        text("of your 8 AM classes attended")
                            .sp(ty::LABEL_LARGE)
                            .color(p.text)
                            .wrap()
                            .grow(1.0)
                            .shrink(),
                    ),
            );
        }
    }
    body
}

fn render_time(r: &WrappedReport, sc: Scheme, p: &Palette) -> El {
    let Some(t) = &r.time else {
        return el();
    };
    let hours = (t.minutes + 30) / 60;
    let lab_hours = (t.lab_minutes + 30) / 60;
    let theory_hours = (hours - lab_hours).max(0);
    let busiest = WEEKDAYS
        .get(t.busiest_weekday.clamp(0, 6) as usize)
        .copied()
        .unwrap_or("Monday");

    let mut body = col()
        .w_full()
        .h_full()
        .gap(10.0)
        .child(
            text("Time in class")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            el().w_full().h(120.0).center().child(
                el().w(260.0)
                    .h(100.0)
                    .radius(50.0)
                    .fill(p.shape)
                    .rotate(-6.0_f32.to_radians())
                    .center()
                    .child(
                        text(format!("{hours}"))
                            .sp(ty::HERO_PERCENT)
                            .color(p.on_shape),
                    ),
            ),
        )
        .child(
            text(if hours == 1 {
                "hour in class"
            } else {
                "hours in class"
            })
            .sp(ty::HEADLINE_LARGE_EMPH)
            .color(p.text),
        )
        .child(
            text(format!(
                "{} sat through, the most on {busiest}s",
                count_es(t.classes, "class", "classes")
            ))
            .sp(ty::BODY_LARGE)
            .color(p.text.alpha(0.85))
            .wrap(),
        );

    if lab_hours > 0 && theory_hours > 0 {
        body = body.child(
            row()
                .w_full()
                .h(40.0)
                .gap(4.0)
                .mt(6.0)
                .child(
                    el().grow(theory_hours as f32)
                        .shrink()
                        .h_full()
                        .radius(14.0)
                        .fill(p.shape)
                        .center()
                        .child(
                            text(format!("Theory {theory_hours}h"))
                                .sp(ty::LABEL_MEDIUM_SEMI)
                                .color(p.on_shape)
                                .truncate(),
                        ),
                )
                .child(
                    el().grow(lab_hours as f32)
                        .shrink()
                        .h_full()
                        .radius(14.0)
                        .fill(sc.lab.base)
                        .center()
                        .child(
                            text(format!("Labs {lab_hours}h"))
                                .sp(ty::LABEL_MEDIUM_SEMI)
                                .color(sc.surface)
                                .truncate(),
                        ),
                ),
        );
    }

    body = body.child(el().grow(1.0));
    if let Some(pl) = &r.places {
        let mut cards = row().w_full().gap(8.0);
        let mut any = false;
        if let Some(room) = pl.room.as_deref().filter(|s| !s.trim().is_empty()) {
            let rh = (pl.room_minutes + 30) / 60;
            cards = cards.child(stat_card(
                room.to_string(),
                &format!("your room, {}", count(rh, "hour")),
                p,
            ));
            any = true;
        }
        if let Some(fac) = pl.faculty.as_deref().filter(|s| !s.trim().is_empty()) {
            let fh = (pl.faculty_minutes + 30) / 60;
            cards = cards.child(stat_card(
                short_course(fac),
                &format!("{} together", count(fh, "hour")),
                p,
            ));
            any = true;
        }
        if any {
            body = body.child(cards);
        }
    }
    body
}

fn render_ffcs(r: &WrappedReport, p: &Palette) -> El {
    let Some(f) = &r.ffcs else {
        return el();
    };
    col()
        .w_full()
        .h_full()
        .gap(12.0)
        .child(
            text("Your FFCS grade")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            el().w_full()
                .grow(1.0)
                .min_h(160.0)
                .center()
                .child(expressive_badge(
                    BadgeShape::Sunny,
                    172.0,
                    p.shape,
                    text(format!("{:?}", f.grade))
                        .sp(ty::HERO_PERCENT)
                        .color(p.on_shape),
                )),
        )
        .child(
            text(format!("Scored {}/100", f.score))
                .sp(ty::HEADLINE_LARGE_EMPH)
                .color(p.text),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(stat_card(format!("{}", f.early), "8 AMs / week", p))
                .child(stat_card(
                    format!("{}/{}", f.lunch_free_days, f.class_days),
                    "free lunches",
                    p,
                ))
                .child(stat_card(format!("{}", f.free_days.len()), "free days", p)),
        )
}

fn render_exams(r: &WrappedReport, p: &Palette) -> El {
    let Some(e) = &r.exams else {
        return el();
    };
    let total = e.cats + e.fats;
    let hours = (e.minutes + 30) / 60;
    let mut body = col()
        .w_full()
        .h_full()
        .gap(10.0)
        .child(
            text("Exams")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            row()
                .w_full()
                .gap(14.0)
                .center_y()
                .child(text(format!("{total}")).sp(ty::HERO_PERCENT).color(p.shape))
                .child(
                    text(if total == 1 {
                        "exam\nsat"
                    } else {
                        "exams\nsat"
                    })
                    .sp(ty::HEADLINE_LARGE_EMPH)
                    .color(p.text)
                    .wrap(),
                ),
        )
        .child(
            text(format!(
                "{} and {}{}",
                count(e.cats, "CAT"),
                count(e.fats, "FAT"),
                if hours > 0 {
                    format!(", {} under the clock", count(hours, "hour"))
                } else {
                    String::new()
                }
            ))
            .sp(ty::BODY_LARGE)
            .color(p.text.alpha(0.85))
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .mt(8.0)
                .center_y()
                .child(expressive_badge(
                    BadgeShape::Clover4,
                    84.0,
                    p.shape,
                    text(format!("{} CAT", e.cats))
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(p.on_shape),
                ))
                .child(expressive_badge(
                    BadgeShape::Cookie7,
                    78.0,
                    p.panel,
                    text(format!("{} FAT", e.fats))
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(p.text),
                ))
                .child(if hours > 0 {
                    el().px(16.0).py(12.0).radius(999.0).fill(p.shape).child(
                        text(format!("{hours}h"))
                            .sp(ty::TITLE_LARGE_EMPH)
                            .color(p.on_shape),
                    )
                } else {
                    el()
                }),
        );

    body = body.child(el().grow(1.0));
    if let Some(c) = &r.crunch {
        body = body.child(
            text(format!(
                "Crunch week, {} to {}",
                d_mmm(c.first_day),
                d_mmm(c.last_day)
            ))
            .sp(ty::LABEL_LARGE_EMPH)
            .color(p.text.alpha(0.85)),
        );
        let mut days_row = row().w_full().gap(6.0);
        for (i, &n) in c.by_day.iter().take(7).enumerate() {
            let wd = WEEKDAYS[crate::design::weekday(c.first_day + i as i32)];
            let mut dots = col().grow(1.0).shrink().center().gap(4.0);
            for _ in 0..n.min(4) {
                dots = dots.child(el().size(14.0, 14.0).radius(7.0).fill(p.shape));
            }
            dots = dots.child(text(&wd[..1]).sp(ty::LABEL_MEDIUM_SEMI).color(if n > 0 {
                p.text
            } else {
                p.text.alpha(0.45)
            }));
            days_row = days_row.child(dots);
        }
        body = body.child(days_row);
    }

    let mut minis = row().w_full().gap(8.0);
    let mut any_mini = false;
    if let Some(v) = e
        .top_venue
        .as_deref()
        .filter(|v| !v.trim().is_empty() && *v != "-")
    {
        minis = minis.child(stat_card(v.to_string(), "most of your papers", p));
        any_mini = true;
    }
    if let Some(c) = &r.crunch {
        minis = minis.child(stat_card(count(c.exam_days, "day"), "with an exam", p));
        any_mini = true;
    }
    if any_mini {
        body = body.child(minis);
    }
    body
}

fn render_marks(r: &WrappedReport, p: &Palette) -> El {
    let mut body = col().w_full().h_full().gap(10.0);
    if let Some(best) = r.marks.as_ref().and_then(|m| m.best_cat.as_ref()) {
        body = body.child(
            row()
                .w_full()
                .gap(14.0)
                .center_y()
                .child(expressive_badge(
                    BadgeShape::Burst,
                    124.0,
                    p.shape,
                    text(format!("{}%", best.percent))
                        .sp(ty::DISPLAY_SMALL)
                        .color(p.on_shape),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(4.0)
                        .child(
                            text("Your best CAT")
                                .sp(ty::HEADLINE_SMALL_EMPH)
                                .color(p.text),
                        )
                        .child(
                            text(format!("{} in {}", best.exam, short_course(&best.course)))
                                .sp(ty::BODY_MEDIUM)
                                .color(p.text.alpha(0.85))
                                .wrap(),
                        ),
                ),
        );
    } else {
        body = body.child(text("Your marks").sp(ty::WRAPPED_H).color(p.text));
    }
    body = body.child(el().grow(1.0));
    if let Some(m) = &r.marks {
        if let Some(course) = m.best_course.as_deref().filter(|s| !s.trim().is_empty()) {
            body = body.child(stat_card(
                format!("{}% · {}", m.best_course_percent, short_course(course)),
                "Best course by marks",
                p,
            ));
        }
        if let Some(change) = m.cat_change.filter(|&c| c > 0) {
            body = body.child(stat_card(
                format!("+{change} pts"),
                "Average jump from CAT-1 to CAT-2",
                p,
            ));
        } else if let Some(rise) = &m.most_improved {
            body = body.child(stat_card(
                format!("+{} pts · {}", rise.points, short_course(&rise.course)),
                "Biggest jump from CAT-1 to CAT-2",
                p,
            ));
        }
    }
    if let Some(a) = &r.assessments {
        let full = r.full_marks.as_ref().map(|f| f.count).unwrap_or(0);
        body = body.child(stat_card(
            format!("{full} / {}", a.total),
            "Full marks out of posted assessments",
            p,
        ));
    }
    body
}

fn render_grades(r: &WrappedReport, p: &Palette) -> El {
    let Some(g) = &r.grades else {
        return el();
    };
    let mix: Vec<_> = g.mix.iter().filter(|m| m.count > 0).collect();
    let mut split = row().w_full().h(42.0).gap(3.0);
    for (i, m) in mix.iter().enumerate() {
        let alpha = (1.0 - (i as f32) * 0.16).max(0.28);
        split = split.child(
            el().grow(m.count as f32)
                .shrink()
                .h_full()
                .radius(12.0)
                .fill(p.shape.alpha(alpha))
                .center()
                .child(
                    text(format!("{} ×{}", m.grade, m.count))
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(if i < 2 { p.on_shape } else { p.text })
                        .truncate(),
                ),
        );
    }
    let mut chips = row().w_full().gap(8.0);
    if g.s_count > 0 {
        chips = chips.child(chip(
            if g.s_record {
                format!("{}, your most in a semester", count(g.s_count, "S grade"))
            } else {
                count(g.s_count, "S grade")
            },
            p,
        ));
    }
    if let Some(c) = &r.cgpa
        && c.credits_semester > 0.0
    {
        chips = chips.child(chip(format!("{:.0} credits earned", c.credits_semester), p));
    }

    let mut body = col()
        .w_full()
        .h_full()
        .gap(12.0)
        .child(
            text("Grades")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            el().w_full()
                .grow(1.0)
                .min_h(170.0)
                .center()
                .child(expressive_badge(
                    BadgeShape::Clover4,
                    200.0,
                    p.shape,
                    text(format!("{:.2}", g.gpa))
                        .sp(ty::DISPLAY_LARGE_EMPH)
                        .color(p.on_shape),
                )),
        )
        .child(
            text("Semester GPA")
                .sp(ty::HEADLINE_LARGE_EMPH)
                .color(p.text),
        );
    if !mix.is_empty() {
        body = body.child(split);
    }
    body.child(chips)
}

fn render_degree(r: &WrappedReport, p: &Palette) -> El {
    let cgpa_after = r
        .cgpa
        .as_ref()
        .map(|c| c.after)
        .or_else(|| r.degree.as_ref().and_then(|d| d.cgpa))
        .unwrap_or(0.0);
    let heading = match r.cgpa.as_ref().and_then(|c| c.before) {
        Some(b) if cgpa_after >= b => format!("Up to {:.2}.", cgpa_after),
        Some(_) => format!("Now {:.2}.", cgpa_after),
        None => format!("{:.2} so far.", cgpa_after),
    };
    let mut body = col()
        .w_full()
        .h_full()
        .gap(10.0)
        .child(
            text("Your CGPA")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            el().w_full()
                .grow(1.0)
                .min_h(160.0)
                .center()
                .child(expressive_badge(
                    BadgeShape::Sunny,
                    188.0,
                    p.shape,
                    text(format!("{:.2}", cgpa_after))
                        .sp(ty::DISPLAY_LARGE_EMPH)
                        .color(p.on_shape),
                )),
        )
        .child(text(heading).sp(ty::WRAPPED_H).color(p.text));

    if let Some(d) = &r.degree
        && d.rank > 0
    {
        body = body.child(chip(
            format!(
                "#{} of {} graded semesters",
                d.rank,
                d.semesters.len().max(1)
            ),
            p,
        ));
    }
    if let Some(c) = &r.cgpa {
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .child(stat_card(
                    format!("{:.0}", c.credits_semester),
                    "credits this sem",
                    p,
                ))
                .child(stat_card(
                    format!("{:.0}", c.credits_total),
                    "credits total",
                    p,
                )),
        );
    }
    body
}

fn render_campus(r: &WrappedReport, p: &Palette) -> El {
    let mut body = col()
        .w_full()
        .h_full()
        .gap(12.0)
        .child(
            text("Campus life")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(text("Life around\ncampus.").sp(ty::WRAPPED_H).color(p.text))
        .child(el().grow(1.0));

    if let Some(o) = &r.outings {
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .child(stat_card(
                    format!("{}", o.leaves + o.weekends),
                    "approved outings",
                    p,
                ))
                .child(stat_card(count(o.days_away, "day"), "away from campus", p)),
        );
    }
    if let Some(c) = &r.campus {
        let mut r_el = row().w_full().gap(8.0);
        if let Some(e) = &c.earliest_entry {
            r_el = r_el.child(stat_card(e.clone(), "earliest entry", p));
        }
        if let Some(l) = &c.latest_return {
            r_el = r_el.child(stat_card(l.clone(), "latest return", p));
        }
        body = body.child(r_el);
    }
    if let Some(m) = &r.moves {
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .child(stat_card(format!("{}", m.floors), "floors climbed", p))
                .child(stat_card(format!("{}", m.rooms), "distinct rooms", p)),
        );
    }
    body
}

fn render_mixtape(r: &WrappedReport, p: &Palette) -> El {
    let Some(m) = &r.mixtape else {
        return el();
    };
    let mut tracks = col().w_full().gap(6.0);
    for tr in m.tracks.iter().take(5) {
        tracks = tracks.child(
            row()
                .w_full()
                .px(12.0)
                .py(9.0)
                .gap(10.0)
                .center_y()
                .radius(14.0)
                .fill(p.panel)
                .child(
                    text(format!("{:02}", tr.number))
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(p.shape),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(tr.title.clone())
                                .sp(ty::LABEL_LARGE_EMPH)
                                .color(p.text)
                                .truncate(),
                        )
                        .child(
                            text(tr.stat_line.clone())
                                .sp(ty::BODY_SMALL)
                                .color(p.text.alpha(0.78))
                                .truncate(),
                        ),
                )
                .child(
                    text(tr.duration.clone())
                        .sp(ty::LABEL_MEDIUM)
                        .color(p.text.alpha(0.75)),
                ),
        );
    }
    col()
        .w_full()
        .h_full()
        .gap(10.0)
        .child(
            text(format!("{} · {}", m.stamp, m.genre))
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            text(m.album_title.clone())
                .sp(ty::HEADLINE_LARGE_EMPH)
                .color(p.text)
                .wrap(),
        )
        .child(el().grow(1.0))
        .child(tracks)
        .child(
            text(format!(
                "Runtime {}{}",
                m.total_duration,
                if m.no_skips { " · No skips" } else { "" }
            ))
            .sp(ty::LABEL_MEDIUM_SEMI)
            .color(p.text.alpha(0.8)),
        )
}

/// Interactive Sealed Title slide (`SlidesSummary.kt:75-229`).
fn render_title(s: &AppState, r: &WrappedReport, p: &Palette) -> El {
    if !s.wrapped_title_unsealed {
        let seal = el()
            .key("wrapped.unseal")
            .role("button")
            .label("Unseal your title")
            .focusable(true)
            .size(196.0, 196.0)
            .radius(98.0)
            .border(6.0, p.text.alpha(0.22))
            .center()
            .press_scale(0.93)
            .motion(springs::default_spatial())
            .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
                st.wrapped_title_unsealed = true;
                if st.settings.haptics {
                    tx.haptic(Haptic::Notify(HapticOutcome::Success));
                }
            })
            .child(expressive_badge(
                BadgeShape::Cookie9,
                148.0,
                p.shape,
                lucide(Icon::Lock, 44.0, p.on_shape),
            ))
            .child(expressive_badge(BadgeShape::Burst, 34.0, p.text, el()).absolute(152.0, 18.0));

        return col()
            .w_full()
            .h_full()
            .gap(10.0)
            .child(
                text("One more before the summary")
                    .sp(ty::LABEL_LARGE_EMPH)
                    .color(p.text.alpha(0.82)),
            )
            .child(
                text("Your semester\nearned a title")
                    .sp(ty::WRAPPED_H)
                    .color(p.text)
                    .wrap(),
            )
            .child(
                text("Tap the seal to reveal it")
                    .sp(ty::BODY_LARGE)
                    .color(p.text.alpha(0.84)),
            )
            .child(el().w_full().grow(1.0).center().child(seal))
            .child(
                row().w_full().justify_end().child(
                    row()
                        .key("wrapped.skip")
                        .role("button")
                        .label("Tap to unseal")
                        .focusable(true)
                        .h(40.0)
                        .px(16.0)
                        .center()
                        .radius(20.0)
                        .fill(p.text.alpha(0.14))
                        .press_scale(0.95)
                        .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
                            st.wrapped_title_unsealed = true;
                            if st.settings.haptics {
                                tx.haptic(Haptic::Notify(HapticOutcome::Success));
                            }
                        })
                        .child(text("Tap to unseal").sp(ty::LABEL_LARGE_EMPH).color(p.text)),
                ),
            );
    }

    let heading = title_label(r.title).replacen(' ', "\n", 1);
    let reason = title_reason(r.title, r);
    let mut traits: Vec<_> = r
        .traits
        .iter()
        .filter(|t| t.title != WrappedTitle::SteadyCruiser)
        .collect();
    if traits.is_empty() && !r.traits.is_empty() {
        traits.push(&r.traits[0]);
    }

    let mut body = col()
        .w_full()
        .h_full()
        .gap(10.0)
        .child(
            text("Unsealed. You are")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(p.text.alpha(0.82)),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    text(heading)
                        .sp(ty::WRAPPED_H)
                        .color(p.text)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                )
                .child(expressive_badge(
                    BadgeShape::Burst,
                    72.0,
                    p.shape,
                    lucide(Icon::Award, 30.0, p.on_shape),
                )),
        )
        .child(
            text(reason)
                .sp(ty::BODY_LARGE)
                .color(p.text.alpha(0.86))
                .wrap(),
        );

    if let Some(second) = traits.get(1) {
        let energy = title_label(second.title).trim_start_matches("The ");
        body = body.child(
            row()
                .px(12.0)
                .py(7.0)
                .gap(8.0)
                .center_y()
                .radius(999.0)
                .fill(p.shape)
                .child(
                    text(format!("with {energy} energy"))
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(p.on_shape),
                ),
        );
    }

    body = body.child(el().grow(1.0));
    if traits.len() > 1 {
        let mut panel = col()
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(10.0)
            .radius(24.0)
            .fill(p.panel)
            .child(
                text("Your top traits")
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(p.text.alpha(0.8)),
            );
        for (i, tr) in traits.iter().take(3).enumerate() {
            let badge = [BadgeShape::Cookie9, BadgeShape::Clover4, BadgeShape::Burst][i % 3];
            let frac = (tr.score.clamp(8, 100) as f32) / 100.0;
            panel = panel.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(expressive_badge(badge, 26.0, p.shape, el()))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .gap(4.0)
                            .child(
                                row()
                                    .w_full()
                                    .justify_between()
                                    .child(
                                        text(title_label(tr.title).trim_start_matches("The "))
                                            .sp(ty::LABEL_LARGE_EMPH)
                                            .color(p.text)
                                            .truncate(),
                                    )
                                    .child(
                                        text(title_short(tr.title, r))
                                            .sp(ty::LABEL_SMALL)
                                            .color(p.text.alpha(0.75)),
                                    ),
                            )
                            .child(
                                row()
                                    .w_full()
                                    .h(7.0)
                                    .radius(3.5)
                                    .fill(p.text.alpha(0.14))
                                    .child(
                                        el().h(7.0).grow(frac).shrink().radius(3.5).fill(p.shape),
                                    )
                                    .child(el().h(7.0).grow((1.0 - frac).max(0.01)).shrink()),
                            ),
                    ),
            );
        }
        body = body.child(panel);
    }
    body
}

/// Rich Bento Summary slide (`SlidesSummary.kt:235-275`).
fn render_summary(r: &WrappedReport, name: Option<&str>, sc: Scheme) -> El {
    let heading = match name {
        Some(n) => format!("{n}'s {}", r.semester_name),
        None => format!("Your {}", r.semester_name),
    };
    let sub = format!(
        "{} to {} · {} · {}",
        d_mmm(r.first_day),
        d_mmm(r.last_day),
        count(r.courses, "course"),
        count(r.class_day_count, "class day")
    );
    let summary_copy = plain_summary_text(r, name);

    let tile = |val: String, lbl: String, tone: Tone, key_solid: bool| {
        let (bg, v_col, l_col) = if key_solid {
            (tone.base, sc.surface, sc.surface.alpha(0.9))
        } else {
            (tone.subtle, tone.base, tone.on_subtle)
        };
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .min_h(66.0)
            .px(12.0)
            .py(10.0)
            .gap(2.0)
            .radius(18.0)
            .fill(bg)
            .child(text(val).sp(ty::TITLE_LARGE_EMPH).color(v_col).truncate())
            .child(text(lbl).sp(ty::LABEL_MEDIUM).color(l_col).wrap())
    };

    let mut tiles: Vec<El> = Vec::new();
    if let Some(a) = &r.attendance {
        tiles.push(tile(
            format!("{}%", a.percent),
            format!(
                "attendance{}",
                if a.on_duty > 0 {
                    format!(", {} OD", a.on_duty)
                } else {
                    String::new()
                }
            ),
            sc.success,
            false,
        ));
    }
    if let Some(st) = &r.streak {
        tiles.push(tile(
            format!("{}", st.length),
            "classes in a row".into(),
            sc.warning,
            false,
        ));
    }
    if let Some(t) = &r.time
        && t.minutes > 0
    {
        let wd = WEEKDAYS
            .get(t.busiest_weekday.clamp(0, 6) as usize)
            .copied()
            .unwrap_or("Mon");
        tiles.push(tile(
            format!("{}h", (t.minutes + 30) / 60),
            format!("in class, busiest {}", &wd[..3]),
            sc.accent,
            false,
        ));
    }
    if let Some(e) = &r.exams
        && e.cats + e.fats > 0
    {
        tiles.push(tile(
            format!("{}", e.cats + e.fats),
            format!("{} CAT · {} FAT", e.cats, e.fats),
            sc.danger,
            false,
        ));
    }
    if let Some(g) = &r.grades {
        tiles.push(tile(
            format!("{:.2}", g.gpa),
            if g.s_count > 0 {
                format!("GPA, {}", count(g.s_count, "S grade"))
            } else {
                "semester GPA".into()
            },
            sc.success,
            true,
        ));
    }
    if let Some(c) = &r.cgpa {
        tiles.push(tile(
            format!("{:.2}", c.after),
            format!("CGPA · {:.0} credits", c.credits_total),
            sc.lab,
            false,
        ));
    }

    let mut grid = col().w_full().gap(6.0);
    let mut iter = tiles.into_iter();
    while let Some(a) = iter.next() {
        let mut r_el = row().w_full().gap(6.0).child(a);
        if let Some(b) = iter.next() {
            r_el = r_el.child(b);
        }
        grid = grid.child(r_el);
    }

    col()
        .w_full()
        .h_full()
        .gap(10.0)
        .child(
            text(heading)
                .sp(ty::HEADLINE_SMALL_EMPH)
                .color(sc.on_surface)
                .wrap(),
        )
        .child(
            text(sub)
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(12.0)
                .gap(10.0)
                .center_y()
                .justify_between()
                .radius(18.0)
                .fill(sc.accent.base)
                .child(
                    text(title_label(r.title))
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(sc.surface)
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    text(title_short(r.title, r))
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.surface.alpha(0.9)),
                ),
        )
        .child(grid)
        .child(el().grow(1.0))
        .child(
            row().w_full().justify_end().child(
                row()
                    .key("wrapped.share")
                    .role("button")
                    .label("Copy summary")
                    .focusable(true)
                    .h(46.0)
                    .px(18.0)
                    .gap(8.0)
                    .center()
                    .radius(23.0)
                    .fill(sc.primary)
                    .press_scale(0.95)
                    .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                        if st.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        st.copy_text(&summary_copy, "Wrapped summary copied");
                    })
                    .child(lucide(Icon::Share2, 17.0, sc.on_primary))
                    .child(
                        text("Copy summary")
                            .sp(ty::LABEL_LARGE_EMPH)
                            .color(sc.on_primary),
                    ),
            ),
        )
}

/// Interactive Outro Hub slide (`SlidesOutro.kt:35-159`): Jump-to-slide, Share summary,
/// Switch semester, Replay from the start, and Close.
fn render_outro(r: &WrappedReport, deck: &[Slide], name: Option<&str>, sc: Scheme) -> El {
    let heading = match name {
        Some(n) => format!("That's a wrap,\n{n}"),
        None => "That's a wrap".to_string(),
    };
    let summary_idx = deck
        .iter()
        .position(|s| s.kind == SlideKind::Summary)
        .unwrap_or(0);
    let summary_copy = plain_summary_text(r, name);

    let mut chips = row().w_full().gap(6.0).child(
        el().px(12.0)
            .py(6.0)
            .radius(999.0)
            .fill(sc.accent.subtle)
            .child(
                text(title_label(r.title))
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.accent.on_subtle),
            ),
    );
    if let Some(a) = &r.attendance {
        chips = chips.child(
            el().px(12.0)
                .py(6.0)
                .radius(999.0)
                .fill(sc.success.subtle)
                .child(
                    text(format!("{}% attendance", a.percent))
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.success.on_subtle),
                ),
        );
    }

    // Jump-to-slide quick pills
    let jump_targets: Vec<(usize, &'static str)> = deck
        .iter()
        .enumerate()
        .filter(|(_, s)| !matches!(s.kind, SlideKind::Outro))
        .take(6)
        .map(|(i, s)| (i, s.label))
        .collect();
    let mut jump_row_1 = row().w_full().gap(6.0);
    let mut jump_row_2 = row().w_full().gap(6.0);
    for (pos, &(idx, lbl)) in jump_targets.iter().enumerate() {
        let pill = el()
            .key(format!("wrapped.jump.{idx}"))
            .role("button")
            .label(format!("Jump to {lbl}"))
            .focusable(true)
            .grow(1.0)
            .shrink()
            .h(34.0)
            .px(8.0)
            .radius(17.0)
            .fill(sc.surface_container_high)
            .center()
            .press_scale(0.95)
            .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                if st.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                st.wrapped_slide = idx;
                let sem_key = st.full_semester_label();
                st.wrapped_slides_by_sem.insert(sem_key, idx);
            })
            .child(
                text(lbl)
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.on_surface)
                    .truncate(),
            );
        if pos < 3 {
            jump_row_1 = jump_row_1.child(pill);
        } else {
            jump_row_2 = jump_row_2.child(pill);
        }
    }

    let hub_tile =
        |key: &'static str, tone: Tone, icon: Icon, title: &'static str, sub: &'static str| {
            col()
                .key(key)
                .role("button")
                .label(title)
                .focusable(true)
                .grow(1.0)
                .shrink()
                .min_h(112.0)
                .padding(14.0)
                .gap(6.0)
                .radius(24.0)
                .fill(tone.subtle)
                .press_scale(0.96)
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    38.0,
                    tone.base,
                    lucide(icon, 18.0, sc.surface),
                ))
                .child(el().grow(1.0))
                .child(text(title).sp(ty::TITLE_SMALL_EMPH).color(tone.base))
                .child(
                    text(sub)
                        .sp(ty::BODY_SMALL)
                        .color(tone.on_subtle.alpha(0.85))
                        .wrap(),
                )
        };

    let share_tile = hub_tile(
        "wrapped.outro.share",
        sc.accent,
        Icon::Share2,
        "Share summary",
        "Share or copy your semester recap",
    )
    .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
        if st.settings.haptics {
            tx.haptic(Haptic::Selection);
        }
        st.share_text("Semester Wrapped", &summary_copy);
    });

    let summary_tile = hub_tile(
        "wrapped.outro.summary",
        sc.lab,
        Icon::Sparkles,
        "View summary",
        "Jump back to your Bento recap",
    )
    .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
        if st.settings.haptics {
            tx.haptic(Haptic::Selection);
        }
        st.wrapped_slide = summary_idx;
        let sem_key = st.full_semester_label();
        st.wrapped_slides_by_sem.insert(sem_key, summary_idx);
    });

    let switch_tile = hub_tile(
        "wrapped.outro.semester",
        sc.warning,
        Icon::CalendarRange,
        "Switch semester",
        "Pick another semester",
    )
    .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
        if st.settings.haptics {
            tx.haptic(Haptic::Selection);
        }
        st.pop();
        st.semester_sheet_target = Some(SemesterTarget::Global);
    });

    let close_tile = hub_tile(
        "wrapped.outro.close",
        sc.success,
        Icon::Check,
        "Done",
        "Close Semester Wrapped",
    )
    .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
        if st.settings.haptics {
            tx.haptic(Haptic::Selection);
        }
        st.pop();
    });

    let replay_btn = row()
        .key("wrapped.outro.replay")
        .role("button")
        .label("Replay from the start")
        .focusable(true)
        .w_full()
        .h(46.0)
        .center()
        .gap(8.0)
        .radius(23.0)
        .fill(sc.surface_container)
        .press_scale(0.97)
        .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
            if st.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            st.wrapped_slide = 0;
            st.wrapped_guess = None;
            st.wrapped_guess_revealed = false;
            st.wrapped_title_unsealed = false;
            let sem_key = st.full_semester_label();
            st.wrapped_slides_by_sem.insert(sem_key, 0);
        })
        .child(lucide(Icon::RefreshCw, 17.0, sc.on_surface))
        .child(
            text("Replay from the start")
                .sp(ty::LABEL_LARGE_EMPH)
                .color(sc.on_surface),
        );

    let mut body = col()
        .w_full()
        .h_full()
        .gap(10.0)
        .child(text(heading).sp(ty::WRAPPED_H).color(sc.on_surface).wrap())
        .child(chips)
        .child(
            text("Jump to a slide")
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(sc.on_surface_variant)
                .mt(4.0),
        )
        .child(jump_row_1);
    if jump_targets.len() > 3 {
        body = body.child(jump_row_2);
    }
    body.child(el().grow(1.0))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(share_tile)
                .child(summary_tile),
        )
        .child(row().w_full().gap(8.0).child(switch_tile).child(close_tile))
        .child(replay_btn)
}

pub fn view(s: &AppState, sc: Scheme) -> El {
    let Some(r) = &s.wrapped else {
        let close_bar = row().w_full().px(16.0).pt(12.0).justify_end().child(
            el().key("wrapped.close")
                .role("button")
                .label("Close")
                .size(36.0, 36.0)
                .radius(18.0)
                .center()
                .focusable(true)
                .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
                    if st.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    st.pop();
                })
                .child(lucide(Icon::X, 22.0, sc.on_surface)),
        );
        let body = if s.wrapped_loading {
            crate::design::empty_state(
                sc,
                "wrapped.loading",
                Icon::RefreshCw,
                "Loading Wrapped…",
                "Putting together your semester recap.",
            )
        } else if let Some(err) = &s.wrapped_error {
            crate::design::problem_view(
                sc,
                "wrapped.error",
                "Couldn't load Wrapped",
                err.clone(),
                |st: &mut AppState| st.fetch_wrapped_previous_now(),
            )
        } else {
            crate::design::empty_state(
                sc,
                "wrapped.empty",
                Icon::Sparkles,
                "Nothing to wrap yet",
                "Wrapped opens once this semester's classes wrap up.",
            )
        };
        return col()
            .key("wrapped")
            .w_full()
            .h_full()
            .fill(sc.background)
            .child(close_bar)
            .child(body);
    };
    let deck = slides(r);
    let n = deck.len();
    let at = s.wrapped_slide.min(n - 1);
    let slide = &deck[at];
    let p = resolve_palette(slide.ink, sc);
    let name = first_name(s);

    let mut bars = row().key("wrapped.bars").w_full().h(3.0).gap(3.0);
    for i in 0..n {
        bars = bars.child(el().grow(1.0).shrink().h(3.0).radius(1.5).fill(if i <= at {
            p.text
        } else {
            p.text.alpha(0.28)
        }));
    }

    let slide_body = match slide.kind {
        SlideKind::Opening => render_opening(r, name.as_deref(), &p),
        SlideKind::Attendance => render_attendance(s, r, &p),
        SlideKind::Streak => render_streak(r, &p),
        SlideKind::Mosaic => render_mosaic(r, &p),
        SlideKind::Courses => render_courses(r, &p),
        SlideKind::CloseCall => render_close_call(r, &p),
        SlideKind::Rhythm => render_rhythm(r, &p),
        SlideKind::Time => render_time(r, sc, &p),
        SlideKind::Ffcs => render_ffcs(r, &p),
        SlideKind::Exams => render_exams(r, &p),
        SlideKind::Marks => render_marks(r, &p),
        SlideKind::Grades => render_grades(r, &p),
        SlideKind::Degree => render_degree(r, &p),
        SlideKind::Campus => render_campus(r, &p),
        SlideKind::Mixtape => render_mixtape(r, &p),
        SlideKind::Title => render_title(s, r, &p),
        SlideKind::Summary => render_summary(r, name.as_deref(), sc),
        SlideKind::Outro => render_outro(r, &deck, name.as_deref(), sc),
    };

    let has_status_strip = s.wrapped_loading || s.wrapped_error.is_some();
    let content = col()
        .key(format!("wrapped.slide.{}", slide.name))
        .w_full()
        .h_full()
        .px(22.0)
        .pt(if has_status_strip {
            116.0
        } else if slide.semester_line {
            70.0
        } else {
            56.0
        })
        .pb(24.0)
        .transition(Transition::asymmetric(
            Transition::scale(0.92).combined(Transition::opacity()),
            Transition::scale(1.06).combined(Transition::opacity()),
        ))
        .child(slide_body);

    let last = n - 1;
    let nav_layer = row()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(
            el().key("wrapped.back")
                .role("button")
                .label("Previous")
                .grow(1.0)
                .h_full()
                .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                    let prev = st.wrapped_slide.min(last);
                    let next = prev.saturating_sub(1);
                    if next != prev {
                        st.wrapped_slide = next;
                        let sem_key = st.full_semester_label();
                        st.wrapped_slides_by_sem.insert(sem_key, next);
                        if st.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                    }
                }),
        )
        .child(
            el().key("wrapped.next")
                .role("button")
                .label("Next")
                .grow(2.0)
                .h_full()
                .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                    let prev = st.wrapped_slide.min(last);
                    let next = (prev + 1).min(last);
                    if next != prev {
                        st.wrapped_slide = next;
                        let sem_key = st.full_semester_label();
                        st.wrapped_slides_by_sem.insert(sem_key, next);
                        if st.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                    }
                }),
        );

    let mut header = col()
        .absolute(0.0, 0.0)
        .w_full()
        .px(16.0)
        .pt(12.0)
        .gap(4.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(bars.grow(1.0).shrink())
                .child(
                    el().key("wrapped.close")
                        .role("button")
                        .label("Close")
                        .size(36.0, 36.0)
                        .radius(18.0)
                        .fill(Color::BLACK.alpha(0.0))
                        .center()
                        .focusable(true)
                        .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
                            if st.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            st.pop();
                        })
                        .child(lucide(Icon::X, 22.0, p.text)),
                ),
        );
    if slide.semester_line {
        header = header.child(
            text(r.semester_name.clone())
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(p.text.alpha(0.72))
                .px(6.0),
        );
    }
    if s.wrapped_loading {
        header = header.child(
            row()
                .key("wrapped.loading.strip")
                .w_full()
                .mt(4.0)
                .px(12.0)
                .py(7.0)
                .gap(8.0)
                .center_y()
                .radius(14.0)
                .fill(p.text.alpha(0.14))
                .child(lucide(Icon::RefreshCw, 14.0, p.text))
                .child(
                    text("Loading previous semester…")
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(p.text)
                        .truncate(),
                ),
        );
    } else if let Some(err) = &s.wrapped_error {
        header = header.child(
            row()
                .key("wrapped.error.strip")
                .w_full()
                .mt(4.0)
                .px(12.0)
                .py(6.0)
                .gap(8.0)
                .center_y()
                .radius(14.0)
                .fill(sc.warning.subtle)
                .child(lucide(Icon::TriangleAlert, 15.0, sc.warning.on_subtle))
                .child(
                    text(err.clone())
                        .sp(ty::LABEL_MEDIUM)
                        .color(sc.warning.on_subtle)
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    el().key("wrapped.error.retry")
                        .role("button")
                        .label("Retry")
                        .focusable(true)
                        .px(10.0)
                        .py(4.0)
                        .radius(10.0)
                        .fill(sc.warning.base)
                        .press_scale(0.95)
                        .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
                            if st.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            st.fetch_wrapped_previous_now();
                        })
                        .child(text("Retry").sp(ty::LABEL_SMALL).color(sc.background)),
                ),
        );
    }

    let mut root = el()
        .key("wrapped")
        .w_full()
        .h_full()
        .fill(p.bg)
        .motion(springs::default_effects())
        .on_drag(|st: &mut AppState, d, tx| match d.phase {
            Phase::Down | Phase::Move => {
                st.wrapped_drag_y = d.dy.max(0.0);
            }
            Phase::Up => {
                let close = st.wrapped_drag_y > 140.0;
                st.wrapped_drag_y = 0.0;
                if close {
                    if st.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    st.pop();
                }
            }
        })
        .child(nav_layer)
        .child(content)
        .child(header);

    if s.wrapped_drag_y > 0.5 {
        let drag_y = s.wrapped_drag_y.max(0.0);
        let frac = (drag_y / 800.0).clamp(0.0, 1.0);
        let scale = 1.0 - frac * 0.12;
        let tx_x = (sc.content_w + 32.0) * (1.0 - scale) * 0.5;
        root = root
            .clip_rounded(28.0)
            .transform_matrix([scale, 0.0, 0.0, scale, tx_x, drag_y]);
    }
    root
}
