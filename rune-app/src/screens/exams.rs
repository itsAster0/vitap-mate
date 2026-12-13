//! Port of `features/exams/` (`ExamsScreen.kt`, `ExamTimeline.kt`, `DayHeader.kt`, `GapRow.kt`,
//! `ExamCard.kt`, `CourseLine.kt`): group choice, progress pips, days to come with headers and
//! prep gaps, papers already written folded into joined rows.

use crate::design::SpFont;
use rune::{Edge, El, Phase, Transition, col, el, row, text};
use vtop_analytics::exams::ScheduledPaper;

use crate::design::{
    Choice, Scheme, Tone, WEEKDAYS, connected_choice, dashed_hline, eee_d_mmm, empty_state,
    format_minutes, pips, problem_banner, problem_view, section_card, section_header,
    semester_dropdown, skeleton_list, springs, status_chip, ty, updated_footer_live,
};
use crate::icons::{Icon, lucide};
use crate::state::{AppState, NavDir, SemesterTarget};

fn fmt_time(mins: i32, use_24h: bool) -> String {
    if use_24h {
        let h24 = (mins / 60).rem_euclid(24);
        let m = mins.rem_euclid(60);
        format!("{h24:02}:{m:02}")
    } else {
        format_minutes(mins)
    }
}

enum Line<'a> {
    Header(i32, usize),
    Gap(i32, i32),
    Paper(&'a ScheduledPaper, bool),
}

pub fn view(s: &AppState, sc: Scheme) -> El {
    let mut root = col().key("exams-screen").w_full().gap(0.0);
    if s.settings.semester_picker {
        root = root.child(semester_dropdown(s, SemesterTarget::Exams, sc).mb(10.0));
    }

    if s.exams.is_none() {
        if s.page_loading.contains("exams") || s.syncing {
            return root.child(skeleton_list(sc, 4));
        }
        if let Some(err) = s.page_error.get("exams") {
            return root.child(problem_view(
                sc,
                "exams-error",
                "Couldn't load exam schedule",
                err.clone(),
                |s| s.refresh_current_page(),
            ));
        }
    }

    let Some(exams) = s.exams.as_ref().filter(|e| !e.groups.is_empty()) else {
        return root.child(empty_state(
            sc,
            "exams-empty",
            Icon::CalendarX,
            "No exam schedule yet",
            "",
        ));
    };

    if let Some(err) = s.page_error.get("exams") {
        root = root.child(problem_banner(sc, err.clone(), |s| s.refresh_current_page()).mb(10.0));
    }

    let sel = s.selected_exam_group.min(exams.groups.len() - 1);
    let group = &exams.groups[sel];
    let now = (s.today, s.now_min);
    let (today, minute) = now;
    let insights = s.settings.calculated_insights;

    let group_count = exams.groups.len();
    if group_count > 1 {
        let choice = connected_choice(
            sc,
            "exams.group",
            sc.content_w,
            exams
                .groups
                .iter()
                .map(|g| Choice::new(g.name.to_lowercase(), g.name.clone(), None))
                .collect(),
            sel,
            false,
            |s: &mut AppState, i| {
                s.select_exam_group(i);
            },
        );
        root = root.child(choice.mb(8.0));
    }

    let dated: Vec<&ScheduledPaper> = group.papers.iter().filter(|p| p.day.is_some()).collect();
    let written = dated.iter().filter(|p| p.done(now)).count();
    let to_go = dated.len().saturating_sub(written);
    if insights && !dated.is_empty() {
        let progress = col()
            .key("exams.progress")
            .w_full()
            .px(4.0)
            .pt(4.0)
            .pb(8.0)
            .gap(4.0)
            .child(
                text(format!("{to_go} to go · {written} written"))
                    .sp(ty::LABEL_LARGE)
                    .color(sc.on_surface_variant),
            )
            .child(pips(
                dated.len(),
                written,
                sc.accent.base,
                sc.surface_container_highest,
            ));
        root = root.child(progress);
    }

    // `ExamTimeline.lines`: headers only from today on; prep gaps between future days when
    // insights are enabled.
    let next = dated.iter().copied().find(|p| !p.done(now));
    let mut days: Vec<i32> = dated.iter().filter_map(|p| p.day).collect();
    days.sort_unstable();
    days.dedup();
    let mut lines: Vec<Line> = Vec::new();
    for (i, &day) in days.iter().enumerate() {
        if day >= today {
            if insights
                && let Some(&prev) = i.checked_sub(1).and_then(|j| days.get(j))
                && prev >= today
                && day - prev > 1
            {
                lines.push(Line::Gap(day, day - prev - 1));
            }
            lines.push(Line::Header(
                day,
                dated.iter().filter(|p| p.day == Some(day)).count(),
            ));
        }
        for p in dated.iter().filter(|p| p.day == Some(day)) {
            lines.push(Line::Paper(p, next.is_some_and(|n| n.key == p.key)));
        }
    }
    let open_key = |p: &ScheduledPaper| format!("{}/{}", group.name, p.key);
    let folded: Vec<bool> = lines
        .iter()
        .map(|l| {
            matches!(l, Line::Paper(p, _) if p.done(now) && !s.exams_open.contains(&open_key(p)))
        })
        .collect();

    let mut list = col()
        .key(format!("exams.timeline.{}", group.name))
        .w_full()
        .pt(4.0);
    for (i, line) in lines.iter().enumerate() {
        let above = folded[i] && i > 0 && folded[i - 1];
        let below = folded[i] && folded.get(i + 1).copied().unwrap_or(false);
        let top = if i == 0 {
            0.0
        } else if above {
            2.0
        } else {
            8.0
        };
        list = list.child(
            match line {
                Line::Header(day, n) => day_header(*day, today, *n, sc),
                Line::Gap(day, n) => gap_row(*day, *n, sc),
                Line::Paper(p, is_next) => {
                    let w = p.done(now);
                    let r = if above { 4.0 } else { 16.0 };
                    let b = if below { 4.0 } else { 16.0 };
                    let corners = [r, r, b, b];
                    if w {
                        let key = open_key(p);
                        let is_open = s.exams_open.contains(&key);
                        written_card(p, today, is_open, corners, s.use_24h, sc).on_press(
                            move |s: &mut AppState| {
                                if !s.exams_open.remove(&key) {
                                    s.exams_open.insert(key.clone());
                                }
                            },
                        )
                    } else {
                        full_card(p, today, minute, *is_next, corners, s.use_24h, sc)
                    }
                }
            }
            .mt(top),
        );
    }

    let undated: Vec<&ScheduledPaper> = group.papers.iter().filter(|p| p.day.is_none()).collect();
    if !undated.is_empty() {
        let mut card = section_card(sc, "exams.undated.card").gap(12.0);
        for (i, p) in undated.iter().enumerate() {
            if i > 0 {
                card = card.child(crate::design::divider(sc));
            }
            card = card.child(course_line(p, sc));
        }
        list = list.child(
            col()
                .key("exams.undated")
                .w_full()
                .pt(8.0)
                .gap(4.0)
                .child(section_header(
                    sc,
                    "Date not announced",
                    Some(format!(
                        "{} {}",
                        undated.len(),
                        if undated.len() == 1 {
                            "course"
                        } else {
                            "courses"
                        }
                    )),
                ))
                .child(card),
        );
    }

    list = list.child(updated_footer_live(
        sc,
        s.page_updated_ms.get("exams").copied(),
        s.now_ms,
        s.page_loading.contains("exams"),
    ));

    if group_count > 1 {
        list = list
            .claims_drag_axis(true)
            .on_drag(move |st: &mut AppState, drag, tx| {
                if drag.phase != Phase::Up {
                    return;
                }
                if drag.dx.abs() > 48.0 && drag.dx.abs() > drag.dy.abs() * 1.2 {
                    let target = if drag.dx < 0.0 {
                        (sel + 1).min(group_count - 1)
                    } else {
                        sel.saturating_sub(1)
                    };
                    if target != sel {
                        st.select_exam_group(target);
                        if st.settings.haptics {
                            tx.haptic(rune::Haptic::Selection);
                        }
                    }
                }
            });
    }

    let group_tr = match s.exams_dir {
        NavDir::Forward => Transition::push(Edge::Trailing),
        NavDir::Back => Transition::push(Edge::Leading),
    };
    root.child(list.transition(group_tr).motion(springs::default_spatial()))
}

fn paper_name(p: &ScheduledPaper) -> String {
    if p.name.trim().is_empty() {
        p.code.clone()
    } else {
        p.name.clone()
    }
}

fn join_non_blank(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn paper_a11y_label(
    p: &ScheduledPaper,
    written: bool,
    open: bool,
    next: bool,
    use_24h: bool,
) -> String {
    let mut parts = vec![paper_name(p)];
    if let Some(d) = p.day {
        parts.push(eee_d_mmm(d));
    }
    if let Some(st) = p.start {
        parts.push(fmt_time(st, use_24h));
    }
    if let Some(v) = &p.venue {
        parts.push(v.clone());
    }
    if next {
        parts.push("next".into());
    }
    if written {
        parts.push(if open { "expanded" } else { "finished" }.into());
    }
    parts.join(", ")
}

/// `CourseLine.kt`: single-row undated course with name left and code right.
fn course_line(p: &ScheduledPaper, sc: Scheme) -> El {
    row()
        .key(format!("exams.undated.{}", p.key))
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            text(paper_name(p))
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface)
                .grow(1.0)
                .shrink()
                .truncate(),
        )
        .child(
            text(p.code.clone())
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant),
        )
}

fn days_tone(day: i32, today: i32, sc: Scheme) -> (String, Tone) {
    match day - today {
        0 => ("Today".into(), sc.danger),
        1 => ("Tomorrow".into(), sc.warning),
        n => (format!("In {n} days"), sc.accent),
    }
}

/// `DayHeader.kt`'s `DateBlock`.
fn date_block(day: i32, tone: Tone) -> El {
    let (_, _, d) = crate::design::civil(day);
    col()
        .min_w(46.0)
        .min_h(50.0)
        .px(6.0)
        .py(4.0)
        .radius(16.0)
        .fill(tone.subtle)
        .center()
        .child(
            text(WEEKDAYS[crate::design::weekday(day)][..3].to_uppercase())
                .sp(ty::LABEL_SMALL)
                .color(tone.on_subtle),
        )
        .child(
            text(format!("{d}"))
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(tone.on_subtle),
        )
}

fn day_header(day: i32, today: i32, count: usize, sc: Scheme) -> El {
    let (label, tone) = days_tone(day, today, sc);
    let mut r = row()
        .key(format!("exams.day.{day}"))
        .w_full()
        .px(2.0)
        .pt(12.0)
        .pb(4.0)
        .center_y()
        .child(date_block(day, tone))
        .child(
            text(eee_d_mmm(day).to_uppercase())
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface)
                .ml(12.0),
        )
        .child(status_chip(label, tone, false, sc.card).ml(8.0))
        .child(el().grow(1.0));
    if count > 1 {
        r = r.child(
            text(format!("{count} exams"))
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant),
        );
    }
    r
}

/// `GapRow.kt`: full-width dashed line behind a centered prep-gap pill.
fn gap_row(day: i32, n: i32, sc: Scheme) -> El {
    el().key(format!("exams.gap.{day}"))
        .w_full()
        .pt(4.0)
        .center()
        .child(
            row()
                .w_full()
                .h_full()
                .absolute(0.0, 0.0)
                .center_y()
                .child(dashed_hline(sc.content_w, sc.outline_variant)),
        )
        .child(
            row()
                .px(12.0)
                .py(4.0)
                .gap(4.0)
                .center_y()
                .radius(999.0)
                .fill(sc.surface_container_high)
                .child(lucide(Icon::BookOpenCheck, 12.0, sc.on_surface_variant))
                .child(
                    text(format!(
                        "{n} {} to prepare",
                        if n == 1 { "day" } else { "days" }
                    ))
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.on_surface_variant),
                ),
        )
}

/// `ExamCard.kt` for a paper already written: toggles smoothly between folded row and full details
/// on `springs::default_spatial()`, rotating the chevron 0° ↔ 180°.
fn written_card(
    p: &ScheduledPaper,
    today: i32,
    open: bool,
    corners: [f32; 4],
    use_24h: bool,
    sc: Scheme,
) -> El {
    let muted = sc.on_surface_variant;
    let chevron = el()
        .key(format!("exams.chevron.{}", p.key))
        .size(18.0, 18.0)
        .ml(8.0)
        .center()
        .rotate(if open { std::f32::consts::PI } else { 0.0 })
        .rotate_motion(springs::default_spatial())
        .child(lucide(Icon::ChevronDown, 16.0, muted));

    let header = if open {
        let lead = if let Some(d) = p.day
            && d < today
        {
            row()
                .px(10.0)
                .py(4.0)
                .gap(4.0)
                .center_y()
                .radius(999.0)
                .fill(sc.accent.subtle)
                .child(lucide(Icon::Calendar, 13.0, sc.accent.on_subtle))
                .child(
                    text(eee_d_mmm(d))
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.accent.on_subtle),
                )
        } else {
            row()
                .gap(6.0)
                .center_y()
                .child(lucide(Icon::CircleCheck, 15.0, muted))
                .child(text("Written").sp(ty::LABEL_MEDIUM).color(muted))
        };
        row()
            .w_full()
            .px(16.0)
            .pt(14.0)
            .pb(6.0)
            .center_y()
            .child(lead)
            .child(el().grow(1.0).shrink())
            .child(chevron)
    } else {
        let mut info = col().grow(1.0).shrink().min_w(0.0).gap(1.0).child(
            text(paper_name(p))
                .sp(ty::BODY_MEDIUM)
                .color(muted)
                .truncate(),
        );
        if let Some(v) = &p.venue {
            info = info.child(text(v.clone()).sp(ty::LABEL_MEDIUM).color(muted).truncate());
        }
        let lead = match p.day {
            Some(d) if d < today => date_block(d, sc.neutral),
            _ => lucide(Icon::CircleCheck, 16.0, muted),
        };
        let mut r = row()
            .w_full()
            .px(16.0)
            .py(12.0)
            .center_y()
            .child(lead)
            .child(info.ml(12.0));
        if let Some(st) = p.start {
            r = r.child(
                text(fmt_time(st, use_24h))
                    .sp(ty::LABEL_MEDIUM)
                    .color(muted)
                    .ml(12.0),
            );
        }
        r.child(chevron)
    };

    let mut card = col()
        .key(format!("exams.paper.{}", p.key))
        .role("button")
        .label(paper_a11y_label(p, true, open, false, use_24h))
        .focusable(true)
        .w_full()
        .corners(corners)
        .fill(sc.card)
        .press_scale(0.99)
        .motion(springs::default_spatial())
        .child(header);

    if open {
        card = card.child(
            col()
                .key(format!("exams.body.{}", p.key))
                .w_full()
                .px(16.0)
                .pb(16.0)
                .transition(Transition::opacity())
                .motion(springs::default_spatial())
                .child(paper_details(p, false, use_24h, sc)),
        );
    }
    card
}

/// `ExamCard.kt` open for an upcoming paper: Next chip + countdown, title/time, facts grid.
fn full_card(
    p: &ScheduledPaper,
    today: i32,
    minute: i32,
    next: bool,
    corners: [f32; 4],
    use_24h: bool,
    sc: Scheme,
) -> El {
    let mut card = col()
        .key(format!("exams.paper.{}", p.key))
        .label(paper_a11y_label(p, false, true, next, use_24h))
        .w_full()
        .padding(16.0)
        .corners(corners)
        .fill(if next { sc.accent.subtle } else { sc.card })
        .motion(springs::default_spatial());

    if next {
        let mut r = row()
            .pb(12.0)
            .gap(8.0)
            .center_y()
            .child(status_chip("Next", sc.accent, true, sc.card));
        // The day header already says how many days away; count down only on the exam day.
        if let (Some(d), Some(st)) = (p.day, p.start)
            && d == today
            && st > minute
        {
            r = r.child(
                text(format!("in {}", minutes_long(st - minute)))
                    .sp(ty::LABEL_LARGE)
                    .color(sc.accent.on_subtle),
            );
        }
        card = card.child(r);
    }

    card.child(paper_details(p, next, use_24h, sc))
}

fn paper_details(p: &ScheduledPaper, next: bool, use_24h: bool, sc: Scheme) -> El {
    let mut time = col().items_end();
    time = time.child(
        text(
            p.start
                .map(|m| fmt_time(m, use_24h))
                .or_else(|| p.session.clone())
                .unwrap_or_else(|| "–".into()),
        )
        .sp(ty::TITLE_MEDIUM_EMPH)
        .color(sc.on_surface),
    );
    if let Some(end) = p.end {
        time = time.child(
            text(format!("to {}", fmt_time(end, use_24h)))
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant),
        );
    }

    let sub = join_non_blank(&[&p.code, &p.slot]);
    let mut title_col = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(paper_name(p))
            .sp(ty::TITLE_MEDIUM)
            .color(sc.on_surface)
            .wrap()
            .max_lines(2),
    );
    if !sub.is_empty() {
        title_col = title_col.child(
            text(sub)
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant)
                .truncate(),
        );
    }

    let mut body = col().w_full().child(
        row()
            .w_full()
            .gap(12.0)
            .items_start()
            .child(title_col)
            .child(time),
    );

    let mut facts: Vec<(&str, String, Option<&'static str>)> = Vec::new();
    if let Some(v) = &p.venue {
        facts.push(("Venue", v.clone(), Some("Venue copied")));
    }
    if let Some(v) = &p.seat_no {
        facts.push(("Seat no.", v.clone(), Some("Seat number copied")));
    }
    if let Some(v) = &p.seat {
        facts.push(("Seat", v.clone(), Some("Seat copied")));
    }
    if let Some(v) = p.reporting {
        facts.push(("Report", fmt_time(v, use_24h), None));
    }
    if facts.is_empty() {
        return body;
    }

    let tile_bg = if next {
        sc.card
    } else {
        sc.surface_container_high
    };
    let mut grid = col()
        .w_full()
        .mt(12.0)
        .gap(4.0)
        .radius(16.0)
        .clip_rounded(16.0);
    for (ri, pair) in facts.chunks(2).enumerate() {
        let mut r = row().w_full().gap(4.0);
        for (ci, (label, value, copy_msg)) in pair.iter().enumerate() {
            let large = next && (*label == "Venue" || *label == "Seat no.");
            let is_seat = *label == "Seat no." || *label == "Seat";
            let mut label_row = row().w_full().center_y().gap(4.0).child(
                text(label.to_uppercase())
                    .sp(ty::LABEL_SMALL)
                    .color(sc.on_surface_variant)
                    .grow(1.0)
                    .shrink()
                    .truncate(),
            );
            if is_seat {
                label_row =
                    label_row.child(lucide(Icon::Copy, 11.0, sc.on_surface_variant.alpha(0.7)));
            }
            let mut tile = col()
                .key(format!("exams.fact.{}.{ri}.{ci}", p.key))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .px(12.0)
                .py(8.0)
                .gap(2.0)
                .radius(4.0)
                .fill(tile_bg)
                .child(label_row)
                .child(
                    text(value.clone())
                        .sp(if large {
                            ty::TITLE_LARGE_EMPH
                        } else {
                            ty::TITLE_SMALL
                        })
                        .color(sc.on_surface)
                        .truncate(),
                );
            if let Some(msg) = copy_msg {
                let copy_val = value.clone();
                let copy_toast = *msg;
                tile = tile
                    .role("button")
                    .label(format!("Copy {label} {value}"))
                    .focusable(true)
                    .press_scale(0.97)
                    .on_press(move |s: &mut AppState| {
                        s.copy_text(&copy_val, copy_toast);
                    });
            }
            r = r.child(tile);
        }
        if pair.len() == 1 {
            r = r.child(el().grow(1.0).shrink());
        }
        grid = grid.child(r);
    }
    body = body.child(grid);
    body
}

/// `formatMinutes` in `TimeFormat.kt`: "1 hr 5 min".
fn minutes_long(minutes: i32) -> String {
    let (h, m) = (minutes / 60, minutes % 60);
    match (h, m) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} hr"),
        (h, m) => format!("{h} hr {m} min"),
    }
}
