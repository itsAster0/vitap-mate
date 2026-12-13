//! Port of `features/timetable/` (`TimetableScreen.kt`, `AgendaView.kt`, `AgendaDay.kt`,
//! `WeekStrip.kt`, `DayHeading.kt`, `DayBar.kt`, `FocusCard.kt`, `FreeDayCard.kt`,
//! `DaySummary.kt`, `WeekAhead.kt`, `AttendanceWatch.kt`, `GapRow.kt`, `ClassItem.kt`,
//! `AttendancePill.kt`, `RoomTile.kt`, `WeeklyGrid.kt`, and `ClassSheet.kt`), driven by
//! `Core::timetable_days`.

use crate::design::SpFont;
use rune::{Align, Color, Edge, El, Phase, Shape, Transition, canvas, col, el, row, text};
use vtop_analytics::records::{
    AttendanceCourse, CalendarMark, ClassDay, ClassKind, ClassSlot, ClassStatus, DayClass,
    THRESHOLD, TimetableDay,
};

use crate::design::{
    ButtonKind, Scheme, Tone, WEEKDAYS, button, civil, compact_minutes, d_mmm, d_mmmm,
    dashed_vline, eee_d_mmm, eeee, empty_state, format_minutes, monday_of, problem_banner,
    problem_view, ring, row_corners, section_card, segmented_corners, short_time, skeleton_box,
    springs, status_chip, ty, updated_footer_live, wavy_progress_bar, weekday,
};
use crate::icons::{BadgeShape, Icon, TimelineNodeState, expressive_badge, lucide, timeline_node};
use crate::state::{AppState, NavDir, TimetableMode};

/// `AgendaView.kt`: classes split into groups at breaks this long.
const MIN_BREAK: i32 = 20;
const TIME_W: f32 = 64.0;
const RAIL_W: f32 = 22.0;
const RAIL_GAP: f32 = 6.0;
const NODE_TOP: f32 = 13.0;
const NODE: f32 = 18.0;
const WATCH_MAX: usize = 4;

/// `AgendaDay.kt`: one day as the agenda reads it.
struct Agenda<'a> {
    day: &'a TimetableDay,
    insights: bool,
    is_today: bool,
    past: bool,
    minute_now: i32,
    current: Option<usize>,
    next: Option<usize>,
    meeting: Vec<usize>,
    lab_fats: Vec<usize>,
    clashes: Vec<usize>,
}

impl<'a> Agenda<'a> {
    fn new(day: &'a TimetableDay, today: i32, minute_now: i32, insights: bool) -> Self {
        let is_today = day.day == today;
        let past = day.day < today;
        let meeting: Vec<usize> = (0..day.classes.len())
            .filter(|&i| !insights || day.classes[i].state != ClassDay::Off)
            .collect();
        let lab_fats: Vec<usize> = if insights {
            meeting
                .iter()
                .copied()
                .filter(|&i| day.classes[i].state == ClassDay::LabFat)
                .collect()
        } else {
            Vec::new()
        };
        let clashes: Vec<usize> = if insights {
            meeting
                .iter()
                .copied()
                .filter(|&i| {
                    let a = &day.classes[i].slot;
                    meeting.iter().copied().any(|j| {
                        if i == j {
                            return false;
                        }
                        let b = &day.classes[j].slot;
                        a.start < b.end && b.start < a.end
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        let (mut current, mut next) = (None, None);
        if is_today {
            current = meeting.iter().copied().find(|&i| {
                let s = &day.classes[i].slot;
                s.start <= minute_now && s.end > minute_now
            });
            next = meeting
                .iter()
                .copied()
                .find(|&i| day.classes[i].slot.start > minute_now);
        } else if !past {
            next = meeting.first().copied();
        }
        Self {
            day,
            insights,
            is_today,
            past,
            minute_now,
            current,
            next,
            meeting,
            lab_fats,
            clashes,
        }
    }

    fn state_of(&self, i: usize) -> TimelineNodeState {
        let c = &self.day.classes[i];
        let live = self.is_today && (!self.insights || c.state != ClassDay::Off);
        if self.current == Some(i) {
            TimelineNodeState::Now
        } else if self.next == Some(i) && live {
            TimelineNodeState::Next
        } else if self.past || (live && c.slot.end <= self.minute_now) {
            TimelineNodeState::Done
        } else {
            TimelineNodeState::Later
        }
    }

    fn done(&self) -> bool {
        !self.meeting.is_empty() && self.current.is_none() && self.next.is_none()
    }

    fn remaining(&self) -> usize {
        if self.is_today {
            self.meeting
                .iter()
                .filter(|&&i| self.day.classes[i].slot.end > self.minute_now)
                .count()
        } else if self.past {
            0
        } else {
            self.meeting.len()
        }
    }

    /// A class day where only labs are off (after the Lab FAT) is no day off.
    fn day_off(&self) -> Option<(CalendarMark, String)> {
        if !self.insights {
            return None;
        }
        let mark = self.day.mark?;
        if self.meeting.is_empty() && !self.day.classes.is_empty() && !self.day.holds_theory {
            Some((mark, self.day.title.clone().unwrap_or_default()))
        } else {
            None
        }
    }

    fn free_reason(&self) -> Option<(CalendarMark, String)> {
        if !self.insights {
            return None;
        }
        if let Some(off) = self.day_off() {
            return Some(off);
        }
        let mark = self.day.mark?;
        if self.meeting.is_empty()
            && !matches!(
                mark,
                CalendarMark::Classes | CalendarMark::Special | CalendarMark::LabFat
            )
        {
            Some((mark, self.day.title.clone().unwrap_or_default()))
        } else {
            None
        }
    }

    fn note(&self) -> Option<String> {
        if !self.insights {
            return None;
        }
        if !self.meeting.is_empty() && self.day.last_class_day {
            return Some("Last class day".into());
        }
        if let Some((_, title)) = self.day_off() {
            return (!title.trim().is_empty()).then_some(title);
        }
        let mark = self.day.mark?;
        if mark == CalendarMark::Classes
            || (mark == CalendarMark::LabFat && self.lab_fats.is_empty())
            || !self.day.named
        {
            return None;
        }
        self.day.title.clone().filter(|t| !t.trim().is_empty())
    }

    fn note_is_lab_fat(&self) -> bool {
        self.insights
            && self.day.is_lab_fat
            && self.note().is_some()
            && self.note().as_deref() == self.day.title.as_deref()
    }

    fn is_clash(&self, i: usize) -> bool {
        self.insights && self.clashes.contains(&i)
    }

    fn is_last_class(&self, c: &DayClass) -> bool {
        self.insights && c.state == ClassDay::Held && c.last_class
    }

    fn gap_before(&self, i: usize) -> i32 {
        self.day.classes[i].slot.start - self.day.classes[i - 1].slot.end
    }
}

pub fn on_accent(sc: Scheme) -> Color {
    if sc.dark { sc.surface } else { sc.on_primary }
}

/// Formats minutes from midnight in 12-hour (`9:00 AM`) or 24-hour (`09:00`) notation.
fn fmt_time(mins: i32, use_24h: bool) -> String {
    if use_24h {
        let h24 = (mins / 60).rem_euclid(24);
        let m = mins.rem_euclid(60);
        format!("{h24:02}:{m:02}")
    } else {
        format_minutes(mins)
    }
}

/// Compact time for grid blocks & gutter now-pill (`9:00` or `09:00`).
fn fmt_short_time(mins: i32, use_24h: bool) -> String {
    if use_24h {
        let h24 = (mins / 60).rem_euclid(24);
        let m = mins.rem_euclid(60);
        format!("{h24:02}:{m:02}")
    } else {
        short_time(mins)
    }
}

/// Per-second FocusCard countdown matching `Countdown.kt` (`h:mm:ss` when >= 1h, `m:ss` when < 1h).
fn format_countdown_secs(target_min: i32, now_ms: i64) -> String {
    let india_sec_of_day = ((now_ms / 1000) + 330 * 60).rem_euclid(86_400);
    let target_sec = i64::from(target_min) * 60;
    let secs = (target_sec - india_sec_of_day).max(0);
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Attendance course for a slot, respecting `calculated_insights` and requiring `total > 0`
/// so a new course never shows "0%".
fn course_for_slot<'a>(
    s: &'a AppState,
    code: &str,
    kind: ClassKind,
) -> Option<&'a AttendanceCourse> {
    if !s.settings.calculated_insights {
        return None;
    }
    s.course_for(code, kind).filter(|c| c.total > 0)
}

fn round_pct(percent: f64) -> i32 {
    percent.round() as i32
}

fn icon_status_chip(
    label: impl Into<String>,
    icon: Option<Icon>,
    tone: Tone,
    solid: bool,
    card_bg: Color,
) -> El {
    let fg = if solid { card_bg } else { tone.on_subtle };
    let bg = if solid { tone.base } else { tone.subtle };
    let mut r = row()
        .px(10.0)
        .py(4.0)
        .radius(999.0)
        .fill(bg)
        .center_y()
        .gap(5.0);
    if let Some(ic) = icon {
        r = r.child(lucide(ic, 13.0, fg));
    }
    r.child(text(label.into()).sp(ty::LABEL_MEDIUM_SEMI).color(fg))
}

fn day_label_relative(day: i32, today: i32) -> String {
    if day == today {
        "Today".into()
    } else if day == today + 1 {
        "Tomorrow".into()
    } else if day == today - 1 {
        "Yesterday".into()
    } else {
        eee_d_mmm(day)
    }
}

fn jump_to_day(s: &mut AppState, day: i32, tx: Option<&mut rune::Tx>) {
    let base_monday = monday_of(s.today);
    s.tt_week_offset = if day >= base_monday + 7 { 1 } else { 0 };
    s.select_day(day, tx);
}

fn timetable_skeleton(sc: Scheme) -> El {
    let mut strip = row().w_full().gap(6.0);
    for i in 0..7 {
        strip = strip.child(
            skeleton_box(sc, 0.0, 64.0, 22.0)
                .key(format!("tt-skel-day-{i}"))
                .grow(1.0)
                .shrink(),
        );
    }
    let hero = col()
        .key("tt-skel-hero")
        .w_full()
        .padding(20.0)
        .gap(12.0)
        .radius(28.0)
        .fill(sc.card)
        .child(skeleton_box(sc, 72.0, 22.0, 11.0))
        .child(skeleton_box(sc, 210.0, 22.0, 8.0))
        .child(skeleton_box(sc, 150.0, 14.0, 6.0))
        .child(skeleton_box(sc, 0.0, 10.0, 5.0));
    let mut rows = col().w_full().gap(10.0);
    for i in 0..3 {
        rows = rows.child(
            row()
                .key(format!("tt-skel-row-{i}"))
                .w_full()
                .gap(10.0)
                .center_y()
                .child(skeleton_box(sc, 52.0, 40.0, 10.0))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .padding(14.0)
                        .gap(8.0)
                        .radius(22.0)
                        .fill(sc.card)
                        .child(skeleton_box(sc, 180.0, 16.0, 6.0))
                        .child(skeleton_box(sc, 110.0, 12.0, 6.0)),
                ),
        );
    }
    col()
        .key("tt-skeleton")
        .w_full()
        .gap(16.0)
        .child(strip)
        .child(skeleton_box(sc, 160.0, 28.0, 8.0))
        .child(hero)
        .child(rows)
}

pub fn view(s: &AppState, sc: Scheme) -> El {
    let mut root = col().key("timetable-screen").w_full().gap(0.0);
    let loading = s.page_loading.contains("timetable");
    let err = s.page_error.get("timetable");
    let has_slots = s.timetable.as_ref().is_some_and(|t| !t.slots.is_empty());
    let has_data = has_slots && !s.days.is_empty();

    if loading && !has_data {
        return root.child(timetable_skeleton(sc));
    }
    if let Some(msg) = err
        && !has_data
    {
        return root.child(problem_view(
            sc,
            "tt-error",
            "Couldn't load timetable",
            msg.clone(),
            |s| s.refresh_current_page(),
        ));
    }
    if !has_data {
        return root.child(
            empty_state(
                sc,
                "tt-empty",
                Icon::CalendarX,
                "No timetable yet",
                "VTOP has no classes for this semester yet. Tap Refresh to check again.",
            )
            .child(
                button(
                    sc,
                    "tt-empty.refresh",
                    "Refresh",
                    Some(Icon::RefreshCw),
                    ButtonKind::Tonal,
                )
                .mt(8.0)
                .on_press(|s: &mut AppState| s.refresh_current_page()),
            ),
        );
    }

    if let Some(msg) = err {
        root = root.child(problem_banner(sc, msg.clone(), |s| s.refresh_current_page()).mb(10.0));
    }

    if s.tt_mode == TimetableMode::Week {
        let week_mode = col()
            .key("timetable-mode-week")
            .w_full()
            .transition(Transition::opacity())
            .motion(springs::default_spatial())
            .child(weekly_grid(s, sc))
            .child(updated_footer_live(
                sc,
                s.page_updated_ms.get("timetable").copied(),
                s.now_ms,
                s.page_loading.contains("timetable"),
            ));
        return root.child(week_mode);
    }

    let day = match s.day(s.selected_day).or_else(|| s.days.first()) {
        Some(d) => d,
        None => return root.child(week_strip(s, sc)),
    };
    let insights = s.settings.calculated_insights;
    let d = Agenda::new(day, s.today, s.now_min, insights);
    let mut body = col().key(format!("agenda-{}", day.day)).w_full().gap(0.0);

    let mut head_block = col().w_full().px(4.0).child(day_heading(&d, s.use_24h, sc));
    if !d.meeting.is_empty() {
        head_block = head_block.child(day_bar(&d, sc).mt(12.0));
    }
    body = body.child(head_block).child(el().h(16.0));

    // Hero: FocusCard, a finished-day summary, or a free day.
    if d.done() {
        body = body.child(day_summary(&d, insights, sc));
    } else if d.current.is_some() || d.next.is_some() {
        body = body.child(focus_card(s, &d, sc));
    } else {
        body = body.child(free_day(&d, insights, s.use_24h, sc));
    }

    if !day.classes.is_empty() {
        let n = d.meeting.len();
        let trailing = if n == 0 {
            if d.is_today {
                "None meet today".into()
            } else {
                "None meet".into()
            }
        } else if d.is_today && (1..n).contains(&d.remaining()) {
            format!("{} of {n} left", d.remaining())
        } else {
            format!("{n} {}", if n == 1 { "class" } else { "classes" })
        };
        body = body.child(section_title(
            if d.is_today { "Classes" } else { "Schedule" },
            Some(trailing),
            sc,
        ));

        // Groups split at breaks of MIN_BREAK or more (a day off is one group).
        let day_off = d.day_off().is_some();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for i in 0..day.classes.len() {
            if i == 0 || (!day_off && d.gap_before(i) >= MIN_BREAK) {
                groups.push(vec![i]);
            } else if let Some(g) = groups.last_mut() {
                g.push(i);
            }
        }
        let total = day.classes.len();
        let mut list = col().key("tt-timeline").w_full();
        for (g, group) in groups.iter().enumerate() {
            let i0 = group[0];
            if i0 > 0 {
                let prev = &day.classes[i0 - 1].slot;
                let next = &day.classes[i0].slot;
                let is_now =
                    d.is_today && !day_off && prev.end <= s.now_min && next.start > s.now_min;
                let st = d.state_of(i0);
                let done = matches!(st, TimelineNodeState::Done | TimelineNodeState::Now);
                list = list.child(gap_row(
                    g, prev.end, next.start, is_now, done, s.now_min, s.use_24h, sc,
                ));
            }
            for (k, &i) in group.iter().enumerate() {
                let c = &day.classes[i];
                let state = d.state_of(i);
                let corners = segmented_corners(k, group.len(), 22.0, 6.0);
                list = list.child(class_item(
                    s,
                    &d,
                    c,
                    i,
                    total,
                    state,
                    corners,
                    k + 1 == group.len(),
                    sc,
                ));
            }
        }
        body = body.child(list);
    }

    // Only show WeekAhead + AttendanceWatch on empty/free days (`AgendaView.kt:198`).
    if day.classes.is_empty() {
        body = body.child(week_ahead(s, day.day, insights, sc));
        if insights {
            if let Some(watch) = attendance_watch(s, sc) {
                body = body.child(watch);
            }
        }
    }

    body = body.child(
        updated_footer_live(
            sc,
            s.page_updated_ms.get("timetable").copied(),
            s.now_ms,
            s.page_loading.contains("timetable"),
        )
        .mt(12.0),
    );

    let min_day = s.days.first().map(|td| td.day).unwrap_or(day.day);
    let max_day = s.days.last().map(|td| td.day).unwrap_or(day.day);
    let cur_day = day.day;
    let swipeable =
        body.mt(12.0)
            .claims_drag_axis(true)
            .on_drag(move |st: &mut AppState, drag, tx| {
                if drag.phase != Phase::Up {
                    return;
                }
                if drag.dx.abs() > 48.0 && drag.dx.abs() > drag.dy.abs() * 1.2 {
                    let target = if drag.dx < 0.0 {
                        (cur_day + 1).min(max_day)
                    } else {
                        (cur_day - 1).max(min_day)
                    };
                    if target != cur_day {
                        jump_to_day(st, target, Some(tx));
                    }
                }
            });

    let day_tr = match s.day_dir {
        NavDir::Forward => Transition::push(Edge::Trailing),
        NavDir::Back => Transition::push(Edge::Leading),
    };
    let agenda_mode = col()
        .key("timetable-mode-agenda")
        .w_full()
        .transition(Transition::opacity())
        .motion(springs::default_spatial())
        .child(week_strip(s, sc))
        .child(swipeable.transition(day_tr).motion(springs::tab_slide()));
    root.child(agenda_mode)
}

fn section_title(title: &str, trailing: Option<String>, sc: Scheme) -> El {
    let mut r = row()
        .w_full()
        .px(4.0)
        .pt(24.0)
        .pb(10.0)
        .justify_between()
        .center_y()
        .child(
            text(title.to_string())
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.on_surface),
        );
    if let Some(tr) = trailing {
        r = r.child(text(tr).sp(ty::LABEL_LARGE).color(sc.on_surface_variant));
    }
    r
}

/// `WeekStrip.kt`: 7-day strip with Week 0 / Week 1 switching (arrows + horizontal swipe),
/// sliding primary pill, today ring, class dots, and warning exam dot.
/// `WeekStrip.kt` day cell: 8dp + labelMedium + 2dp + titleMedium + 3dp + 4dp dots + 8dp.
const STRIP_H: f32 = 68.0;

fn week_strip(s: &AppState, sc: Scheme) -> El {
    let base_monday = monday_of(s.today);
    let has_next_week = s.days.len() > 7;
    let week = if has_next_week {
        s.tt_week_offset.clamp(0, 1)
    } else {
        0
    };
    let monday = base_monday + week * 7;
    let selected_rel = s.selected_day - monday;
    let total_w = sc.content_w;
    let slot_w = total_w / 7.0;

    let insights = s.settings.calculated_insights;
    let mut strip_wrap = el().key("week-strip").w_full().h(STRIP_H);
    if (0..7).contains(&selected_rel) {
        strip_wrap = strip_wrap.child(
            el().key("week-pill")
                .absolute(selected_rel as f32 * slot_w + 2.0, 0.0)
                .w(slot_w - 4.0)
                .h(STRIP_H)
                .radius(22.0)
                .fill(sc.primary)
                .lead(springs::pill_lead(), springs::pill_trail())
                .motion(springs::default_spatial()),
        );
    }

    let mut strip = row().key("week-days").w_full();
    for i in 0..7 {
        let date = monday + i;
        let selected = date == s.selected_day;
        let is_today = date == s.today;
        let td = s.day(date);
        let count = td
            .map(|d| {
                if insights {
                    d.classes
                        .iter()
                        .filter(|c| c.state != ClassDay::Off)
                        .count()
                } else {
                    d.classes.len()
                }
            })
            .unwrap_or(0);
        let has_papers = insights && td.is_some_and(|d| !d.papers.is_empty());
        let free = count == 0 && !has_papers;
        let (label_c, num_c) = if selected {
            (sc.on_primary, sc.on_primary)
        } else if is_today {
            (sc.primary, sc.primary)
        } else if free {
            (sc.on_surface_variant.alpha(0.75), sc.on_surface_variant)
        } else {
            (sc.on_surface_variant, sc.on_surface)
        };
        let dot_c = if selected {
            sc.on_primary
        } else {
            sc.on_surface_variant.alpha(0.8)
        };
        let mut dots = row().h(4.0).mt(3.0).center().gap(2.0);
        for _ in 0..count.min(5) {
            dots = dots.child(el().size(4.0, 4.0).radius(2.0).fill(dot_c));
        }
        if has_papers {
            dots = dots.child(el().size(4.0, 4.0).radius(2.0).fill(sc.warning.base));
        }
        let (_, _, dn) = civil(date);
        let cell_radius = if selected || is_today { 22.0 } else { 12.0 };
        let mut cell = col()
            .key(format!("day-{i}"))
            .role("tab")
            .label(format!(
                "{}, {}, {count} {}",
                eeee(date),
                d_mmmm(date),
                if count == 1 { "class" } else { "classes" }
            ))
            .checked(selected)
            .focusable(true)
            .grow(1.0)
            .shrink()
            .ml(2.0)
            .mr(2.0)
            .h(STRIP_H)
            .py(8.0)
            .center()
            .radius(cell_radius)
            .motion(springs::default_spatial())
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                jump_to_day(s, date, Some(tx));
            })
            .child(
                text(&WEEKDAYS[i as usize][..3])
                    .sp(ty::LABEL_MEDIUM)
                    .color(label_c),
            )
            .child(
                text(format!("{dn}"))
                    .sp(ty::nums(ty::TITLE_MEDIUM_EMPH))
                    .color(num_c)
                    .mt(2.0),
            )
            .child(dots);
        if is_today && !selected {
            cell = cell.border(1.5, sc.primary);
        }
        strip = strip.child(cell);
    }

    strip_wrap
        .child(strip)
        .claims_drag_axis(true)
        .on_drag(move |st: &mut AppState, drag, tx| {
            if !has_next_week || drag.phase != Phase::Up {
                return;
            }
            if drag.dx.abs() > 40.0 && drag.dx.abs() > drag.dy.abs() {
                let next_week = if drag.dx < 0.0 {
                    (week + 1).min(1)
                } else {
                    (week - 1).max(0)
                };
                if next_week != week {
                    let offset_in_week = (st.selected_day - (base_monday + week * 7)).clamp(0, 6);
                    let target = base_monday + next_week * 7 + offset_in_week;
                    st.tt_week_offset = next_week;
                    st.select_day(target, Some(tx));
                }
            }
        })
}

/// `DayHeading.kt`: "Today" or the weekday with inline note chip, "EEEE, d MMMM  ·  first – last"
/// subtitle, and a tonal "Today" jump button when viewing another day.
fn day_heading(d: &Agenda, use_24h: bool, sc: Scheme) -> El {
    let title = if d.is_today {
        "Today".to_string()
    } else {
        eeee(d.day.day).to_string()
    };
    let mut summary = d_mmmm(d.day.day);
    if !d.meeting.is_empty() {
        let first_start = d
            .meeting
            .iter()
            .map(|&i| d.day.classes[i].slot.start)
            .min()
            .unwrap_or(0);
        let last_end = d
            .meeting
            .iter()
            .map(|&i| d.day.classes[i].slot.end)
            .max()
            .unwrap_or(0);
        summary = format!(
            "{summary}  ·  {} – {}",
            fmt_time(first_start, use_24h),
            fmt_time(last_end, use_24h)
        );
    }
    let sub = if d.is_today {
        format!("{}, {summary}", eeee(d.day.day))
    } else {
        summary
    };
    let mut headline = row()
        .center_y()
        .gap(8.0)
        .child(text(title).sp(ty::DISPLAY_SMALL_EMPH).color(sc.on_surface));
    if let Some(note) = d.note() {
        let is_lab_fat = d.note_is_lab_fat();
        let tone = if is_lab_fat { sc.warning } else { sc.accent };
        let icon = is_lab_fat.then_some(Icon::FlaskConical);
        headline = headline.child(icon_status_chip(note, icon, tone, false, sc.card));
    }
    // Measured against Kotlin: its 30sp display line sits ~4dp lower and ~4dp above the summary.
    let left = col()
        .grow(1.0)
        .shrink()
        .pt(4.0)
        .gap(4.0)
        .child(headline)
        .child(
            text(sub)
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .truncate(),
        );
    let mut header = row()
        .key("day-heading")
        .w_full()
        .center_y()
        .gap(8.0)
        .child(left);
    if !d.is_today {
        header = header.child(
            button(
                sc,
                "timetable.today",
                "Today",
                Some(Icon::Undo2),
                ButtonKind::Tonal,
            )
            .h(36.0)
            .px(12.0)
            .radius(18.0)
            .transition(Transition::opacity().combined(Transition::scale(0.88)))
            .motion(springs::fast_spatial())
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| jump_to_day(s, s.today, Some(tx))),
        );
    }
    header
}

/// `DayBar.kt`: the day's classes on a 12dp line, filled up to now with a now marker.
fn day_bar(d: &Agenda, sc: Scheme) -> El {
    let slots: Vec<&ClassSlot> = d.meeting.iter().map(|&i| &d.day.classes[i].slot).collect();
    day_bar_for_slots(
        "day-bar",
        &slots,
        d.is_today.then_some(d.minute_now),
        None,
        (sc.content_w - 8.0).max(200.0),
        sc,
    )
}

fn day_bar_for_slots(
    key: &str,
    slots: &[&ClassSlot],
    now: Option<i32>,
    span: Option<(i32, i32)>,
    width_px: f32,
    sc: Scheme,
) -> El {
    let start = span
        .map(|(a, _)| a)
        .unwrap_or_else(|| slots.iter().map(|s| s.start).min().unwrap_or(0));
    let end = span
        .map(|(_, b)| b)
        .unwrap_or_else(|| slots.iter().map(|s| s.end).max().unwrap_or(start + 60));
    let len = (end - start).max(1) as f32;
    let w = width_px.max(120.0);
    let h = 12.0_f32;
    let bh = 6.0_f32;
    let top = (h - bh) / 2.0;
    let x = |m: i32| ((m - start) as f32 / len).clamp(0.0, 1.0) * w;
    let mut sh = Shape::new().rounded_rect(
        [0.0, h / 2.0 - 1.0, w, 2.0],
        1.0,
        sc.surface_container_highest,
    );
    for s in slots {
        let tone = if s.kind == ClassKind::Lab {
            sc.lab
        } else {
            sc.accent
        };
        let left = x(s.start) + 1.0;
        let seg_w = (x(s.end) - x(s.start) - 2.0).max(bh);
        sh = sh.rounded_rect(
            [left, top, seg_w, bh],
            bh / 2.0,
            if now.is_none() {
                tone.base
            } else {
                tone.subtle
            },
        );
        if let Some(m) = now.filter(|m| *m > s.start) {
            let done = ((m - s.start) as f32 / (s.end - s.start).max(1) as f32).clamp(0.0, 1.0);
            let fw = seg_w * done;
            if fw > 1.0 {
                sh = sh.rounded_rect([left, top, fw, bh], (bh / 2.0).min(fw / 2.0), tone.base);
            }
        }
    }
    if let Some(m) = now.filter(|m| (start..=end).contains(m)) {
        sh = sh.rounded_rect([x(m) - 1.5, 0.0, 3.0, h], 1.5, sc.on_surface);
    }
    canvas(sh.view_box(w, h)).key(key.to_string()).w_full().h(h)
}

/// `FocusCard.kt`: the class under way (or the next one) with countdown and what's next.
fn focus_card(s: &AppState, d: &Agenda, sc: Scheme) -> El {
    let i = d.current.or(d.next).unwrap_or(0);
    let c = &d.day.classes[i];
    let sl = &c.slot;
    let live = d.current.is_some();
    let insights = s.settings.calculated_insights;
    let (container, content) = if live {
        (sc.accent.base, on_accent(sc))
    } else if d.is_today {
        (sc.accent.subtle, sc.accent.on_subtle)
    } else {
        (sc.surface_container_low, sc.on_surface)
    };
    let secondary = if d.is_today {
        content.alpha(0.82)
    } else {
        sc.on_surface_variant
    };
    let first = d.meeting.first() == Some(&i);
    let label = if live {
        "Now".to_string()
    } else if !d.is_today {
        format!("First class · {}", day_label_relative(d.day.day, s.today))
    } else if first {
        "First class".into()
    } else {
        "Next".into()
    };
    let chip = if live {
        status_chip(
            label,
            Tone {
                base: content,
                subtle: content,
                on_subtle: container,
            },
            false,
            sc.card,
        )
    } else {
        status_chip(label, sc.accent, d.is_today, sc.card)
    };

    let mut left = col()
        .grow(1.0)
        .shrink()
        .gap(0.0)
        .child(
            text(sl.name.clone())
                .sp(ty::HEADLINE_SMALL_EMPH)
                .color(content)
                .wrap()
                .max_lines(3),
        )
        .child(
            text(format!(
                "{} – {} · {}",
                fmt_time(sl.start, s.use_24h),
                fmt_time(sl.end, s.use_24h),
                compact_minutes(sl.end - sl.start)
            ))
            .sp(ty::BODY_MEDIUM)
            .color(secondary)
            .mt(4.0),
        );
    if !sl.faculty.trim().is_empty() {
        left = left.child(
            text(sl.faculty.clone())
                .sp(ty::BODY_MEDIUM)
                .color(secondary)
                .truncate(),
        );
    }

    let lab_fat = insights && c.state == ClassDay::LabFat;
    let last_class = d.is_last_class(c);
    let clash = d.is_clash(i);
    let att = (!lab_fat)
        .then(|| course_for_slot(s, &sl.code, sl.kind))
        .flatten();
    if lab_fat || last_class || clash {
        let mut tags = row().gap(8.0).center_y().mt(10.0);
        if lab_fat {
            tags = tags.child(icon_status_chip(
                "Lab FAT",
                Some(Icon::FlaskConical),
                sc.warning,
                false,
                sc.card,
            ));
        }
        if last_class {
            tags = tags.child(status_chip("Last class", sc.accent, false, sc.card));
        }
        if clash {
            tags = tags.child(icon_status_chip(
                "Clash",
                Some(Icon::TriangleAlert),
                sc.danger,
                false,
                sc.card,
            ));
        }
        left = left.child(tags);
    }
    if let Some(a) = att {
        let mut pill = attendance_pill(a, s.settings.effective_skip_advice(), sc);
        if d.is_today {
            pill = pill.pl(6.0).pr(9.0).py(3.0).radius(999.0).fill(sc.surface);
        }
        left = left.child(row().mt(10.0).child(pill));
    }

    let room_bg = if live {
        on_accent(sc)
    } else if d.is_today {
        sc.surface
    } else {
        sc.surface_container_highest
    };
    let room_ink = if live { sc.accent.base } else { content };
    let room_size = if live { 92.0 } else { 84.0 };
    let room_label = if sl.room.trim().is_empty() {
        "–".to_string()
    } else {
        sl.room.clone()
    };
    let mut room = col().items_center().gap(4.0).child(expressive_badge(
        BadgeShape::Cookie9,
        room_size,
        room_bg,
        text(room_label)
            .sp(ty::HEADLINE_SMALL_EMPH)
            .color(room_ink)
            .truncate(),
    ));
    if !sl.block.trim().is_empty() {
        room = room.child(
            text(sl.block.clone())
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(secondary),
        );
    }

    let day_num = d.day.day;
    let mut card = col()
        .key("timetable.focus")
        .role("button")
        .label(format!("Open {}", sl.name))
        .focusable(true)
        .w_full()
        .padding(20.0)
        .radius(28.0)
        .fill(container)
        .press_scale(0.985)
        .motion(springs::default_spatial())
        .on_press(move |s: &mut AppState| s.class_sheet = Some((day_num, i)))
        .child(row().child(chip))
        .child(row().w_full().mt(10.0).gap(12.0).child(left).child(room));

    if d.is_today {
        let target = if live { sl.end } else { sl.start };
        card = card.child(
            row()
                .key("focus-countdown")
                .mt(16.0)
                .gap(8.0)
                .items_end()
                .child(
                    text(format_countdown_secs(target, s.now_ms))
                        .sp(ty::DISPLAY_MEDIUM_EMPH)
                        .color(content),
                )
                .child(
                    text(if live {
                        "until it ends"
                    } else {
                        "until it starts"
                    })
                    .sp(ty::TITLE_SMALL)
                    .color(content)
                    .pb(6.0),
                ),
        );
    }
    if live {
        let india_sec_of_day = ((s.now_ms / 1000) + 330 * 60).rem_euclid(86_400);
        let span_secs = i64::from((sl.end - sl.start).max(1)) * 60;
        let elapsed_secs = (india_sec_of_day - i64::from(sl.start) * 60).clamp(0, span_secs);
        let frac = elapsed_secs as f32 / span_secs as f32;
        card = card
            .child(wavy_progress(frac, content, content.alpha(0.24), sc.content_w - 48.0).mt(12.0));
        if let Some(n) = d.next {
            let ns = &d.day.classes[n].slot;
            let gap = ns.start - d.minute_now;
            card = card.child(
                row()
                    .key("timetable.focus.next")
                    .role("button")
                    .label(format!("Open {}", ns.name))
                    .focusable(true)
                    .w_full()
                    .mt(14.0)
                    .px(14.0)
                    .py(12.0)
                    .gap(8.0)
                    .center_y()
                    .radius(20.0)
                    .fill(content.alpha(0.12))
                    .on_press(move |s: &mut AppState| s.class_sheet = Some((day_num, n)))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .child(text("Up next").sp(ty::LABEL_MEDIUM).color(content))
                            .child(
                                text(ns.name.clone())
                                    .sp(ty::TITLE_SMALL_EMPH)
                                    .color(content)
                                    .truncate(),
                            )
                            .child(
                                text(format!(
                                    "{} · Room {}",
                                    fmt_time(ns.start, s.use_24h),
                                    ns.room
                                ))
                                .sp(ty::BODY_SMALL)
                                .color(content)
                                .truncate(),
                            ),
                    )
                    .child(
                        text(if gap <= 0 {
                            "now".into()
                        } else {
                            format!("in {}", compact_minutes(gap))
                        })
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(content),
                    ),
            );
        }
    }
    card
}

/// M3 Expressive `LinearWavyProgressIndicator`: animated GPU wave up to `frac`, flat track after it.
fn wavy_progress(frac: f32, color: Color, track: Color, _w: f32) -> El {
    wavy_progress_bar("focus-wave", Some(frac), track, color)
}

/// `RoomTile.kt`: the room number big over its block.
fn room_tile(room: &str, block: &str, fill: Color, ink: Color, size: f32, block_c: Color) -> El {
    let room_label = if room.trim().is_empty() {
        "–".to_string()
    } else {
        room.to_string()
    };
    let mut t = col()
        .size(size, size)
        .radius(if size > 70.0 { 22.0 } else { 20.0 })
        .fill(fill)
        .px(4.0)
        .center()
        .gap(1.0)
        .child(
            text(room_label)
                .sp(if size > 80.0 {
                    ty::TITLE_LARGE_EMPH
                } else {
                    ty::ROOM_NUM
                })
                .color(ink)
                .truncate(),
        );
    if !block.trim().is_empty() {
        t = t.child(
            text(block.to_string())
                .sp(ty::LABEL_SMALL)
                .color(block_c)
                .truncate(),
        );
    }
    t
}

/// `FreeDayCard.kt`: hero card for exam days, holidays, calendar no-class days, and free days.
fn free_day(d: &Agenda, insights: bool, use_24h: bool, sc: Scheme) -> El {
    let papers = if insights {
        d.day.papers.as_slice()
    } else {
        &[]
    };
    let exam = papers.first();
    let off = d.free_reason();
    let mark = if exam.is_some() {
        Some(CalendarMark::Exam)
    } else {
        off.as_ref().map(|(m, _)| *m)
    };
    let (icon, tone) = match mark {
        Some(CalendarMark::Exam) => (Icon::Pencil, sc.warning),
        Some(CalendarMark::Holiday) => (Icon::PartyPopper, sc.success),
        None => (Icon::Sun, sc.accent),
        Some(_) => (Icon::CalendarOff, sc.accent),
    };
    let title = if let Some(paper) = exam {
        if papers.len() > 1 {
            format!("{} +{} more", paper.course, papers.len() - 1)
        } else {
            paper.course.clone()
        }
    } else if let Some((_, ref t)) = off {
        if t.trim().is_empty() {
            "No classes".into()
        } else {
            t.clone()
        }
    } else if d.day.classes.is_empty() {
        "No classes".into()
    } else {
        "Free day".into()
    };
    let eyebrow: Option<String> = match mark {
        Some(CalendarMark::Holiday) if d.day.named => Some("Holiday".into()),
        Some(CalendarMark::Exam) => Some(match exam {
            Some(p) => match p.start {
                Some(st) => format!("{} · {}", p.name, fmt_time(st, use_24h)),
                None => p.name.clone(),
            },
            None => "Exam · no classes".into(),
        }),
        Some(CalendarMark::Holiday) | None => None,
        Some(_) => Some("No classes".into()),
    };

    let mut facts = Vec::new();
    if insights {
        if d.day.class_days_left > 0 {
            facts.push(format!(
                "{} class {} left",
                d.day.class_days_left,
                if d.day.class_days_left == 1 {
                    "day"
                } else {
                    "days"
                }
            ));
        }
        if let Some(ex) = &d.day.upcoming_exam {
            facts.push(format!("{} starts {}", ex.name, eee_d_mmm(ex.day)));
        }
    }

    let mut info = col().grow(1.0).shrink().gap(0.0);
    if let Some(eb) = eyebrow {
        info = info.child(row().mb(6.0).child(status_chip(eb, tone, true, sc.surface)));
    }
    info = info.child(
        text(title)
            .sp(ty::HEADLINE_SMALL_EMPH)
            .color(tone.on_subtle)
            .wrap()
            .max_lines(2),
    );
    if !facts.is_empty() {
        info = info.child(
            text(facts.join(" · "))
                .sp(ty::BODY_SMALL)
                .color(tone.on_subtle.alpha(0.85))
                .truncate(),
        );
    }

    row()
        .key("tt-free-day")
        .w_full()
        .px(16.0)
        .py(20.0)
        .gap(14.0)
        .center_y()
        .radius(28.0)
        .fill(tone.subtle)
        .child(expressive_badge(
            BadgeShape::Cookie9,
            72.0,
            tone.base,
            lucide(icon, 28.0, sc.surface),
        ))
        .child(info)
}

/// `DaySummary.kt`: finished day with Cookie9 count badge, per-class posted bar, and legend chips.
fn day_summary(d: &Agenda, show_posted: bool, sc: Scheme) -> El {
    let n = d.meeting.len();
    let mut heading_ty = ty::DISPLAY_SMALL;
    heading_ty.weight = 800.0;
    heading_ty.line_height = 31.2;
    let mut count_ty = ty::nums(ty::HEADLINE_LARGE_EMPH);
    count_ty.size = 28.0;
    count_ty.weight = 800.0;
    count_ty.line_height = 28.0;
    let mut card = section_card(sc, "tt-day-done")
        .fill(sc.surface_container_low)
        .px(18.0)
        .py(20.0)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(
                    text(if d.is_today {
                        "Done\nfor today"
                    } else {
                        "Classes\ndone"
                    })
                    .sp(heading_ty)
                    .color(sc.on_surface)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
                )
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    78.0,
                    sc.surface_container_high,
                    col()
                        .items_center()
                        .child(text(format!("{n}")).sp(count_ty).color(sc.on_surface))
                        .child(
                            text(if n == 1 { "class" } else { "classes" })
                                .sp(ty::LABEL_SMALL)
                                .color(sc.on_surface_variant),
                        ),
                )),
        );

    if show_posted && n > 0 {
        let mut present_n = 0usize;
        let mut od_n = 0usize;
        let mut absent_n = 0usize;
        let mut fat_n = 0usize;
        let mut pending_n = 0usize;

        let icon_sz = if n > 7 { 14.0 } else { 18.0 };
        let mut bar = row().w_full().mt(2.0).gap(if n > 8 { 2.0 } else { 3.0 });
        for (idx, &ci) in d.meeting.iter().enumerate() {
            let c = &d.day.classes[ci];
            let (fill, glyph): (Color, El) = if c.state == ClassDay::LabFat {
                fat_n += 1;
                (
                    sc.warning.base,
                    lucide(Icon::FlaskConical, icon_sz, sc.surface),
                )
            } else {
                match c.posted {
                    Some(ClassStatus::Present) => {
                        present_n += 1;
                        (sc.success.base, lucide(Icon::Check, icon_sz, sc.surface))
                    }
                    Some(ClassStatus::OnDuty) => {
                        od_n += 1;
                        (
                            sc.accent.base,
                            lucide(Icon::BadgeCheck, icon_sz, sc.surface),
                        )
                    }
                    Some(ClassStatus::Absent) => {
                        absent_n += 1;
                        (sc.danger.base, lucide(Icon::X, icon_sz, sc.surface))
                    }
                    Some(ClassStatus::Other) => (
                        sc.on_surface_variant,
                        lucide(Icon::Minus, icon_sz, sc.surface),
                    ),
                    None => {
                        pending_n += 1;
                        let dot_sz = if n > 7 { 3.0 } else { 3.5 };
                        let dots = row()
                            .gap(3.0)
                            .center()
                            .child(
                                el().size(dot_sz, dot_sz)
                                    .radius(dot_sz * 0.5)
                                    .fill(sc.on_surface_variant),
                            )
                            .child(
                                el().size(dot_sz, dot_sz)
                                    .radius(dot_sz * 0.5)
                                    .fill(sc.on_surface_variant),
                            )
                            .child(
                                el().size(dot_sz, dot_sz)
                                    .radius(dot_sz * 0.5)
                                    .fill(sc.on_surface_variant),
                            );
                        (sc.surface_container_highest, dots)
                    }
                }
            };
            bar = bar.child(
                el().grow(1.0)
                    .shrink()
                    .h(46.0)
                    .corners(row_corners(idx, n, 23.0, 8.0))
                    .fill(fill)
                    .center()
                    .child(glyph),
            );
        }
        card = card.child(bar);

        let mut legend_items: Vec<(usize, &str, Color, Color)> = Vec::new();
        if present_n > 0 {
            legend_items.push((
                present_n,
                "present",
                sc.success.subtle,
                sc.success.on_subtle,
            ));
        }
        if od_n > 0 {
            legend_items.push((od_n, "on duty", sc.accent.subtle, sc.accent.on_subtle));
        }
        if absent_n > 0 {
            legend_items.push((absent_n, "absent", sc.danger.subtle, sc.danger.on_subtle));
        }
        if fat_n > 0 {
            legend_items.push((
                fat_n,
                if fat_n == 1 { "Lab FAT" } else { "Lab FATs" },
                sc.warning.subtle,
                sc.warning.on_subtle,
            ));
        }
        if pending_n > 0 {
            legend_items.push((
                pending_n,
                "not posted yet",
                sc.surface_container_high,
                sc.on_surface_variant,
            ));
        }
        if !legend_items.is_empty() {
            let mut legend_col = col().w_full().gap(6.0);
            for chunk in legend_items.chunks(3) {
                let mut r = row().gap(6.0);
                for &(cnt, lbl, bg, fg) in chunk {
                    r = r.child(
                        row()
                            .pl(10.0)
                            .pr(12.0)
                            .py(6.0)
                            .radius(999.0)
                            .fill(bg)
                            .gap(4.0)
                            .center_y()
                            .child(
                                text(format!("{cnt}"))
                                    .sp(ty::nums(ty::LABEL_LARGE_EMPH))
                                    .color(fg),
                            )
                            .child(text(lbl).sp(ty::LABEL_MEDIUM).color(fg)),
                    );
                }
                legend_col = legend_col.child(r);
            }
            card = card.child(legend_col);
        }
    }
    card
}

/// `WeekAhead.kt`: next 7 days on free/holiday/weekend days, with tappable jump to any day.
struct AheadRow<'a> {
    date: i32,
    till: Option<i32>,
    title: String,
    detail: Option<String>,
    tone: Option<Tone>,
    slots: Vec<&'a ClassSlot>,
}

fn week_ahead(s: &AppState, from: i32, insights: bool, sc: Scheme) -> El {
    let mut rows: Vec<AheadRow<'_>> = Vec::new();
    for date in (from + 1)..=(from + 7) {
        let day = s.day(date);
        let papers = if insights {
            day.map(|d| d.papers.as_slice()).unwrap_or(&[])
        } else {
            &[]
        };
        let meeting: Vec<&DayClass> = day
            .map(|d| {
                d.classes
                    .iter()
                    .filter(|c| !insights || c.state != ClassDay::Off)
                    .collect()
            })
            .unwrap_or_default();

        if !papers.is_empty() {
            let paper = &papers[0];
            let mut parts = Vec::new();
            if let Some(st) = paper.start {
                parts.push(fmt_time(st, s.use_24h));
            }
            if papers.len() > 1 {
                parts.push(format!("+{} more", papers.len() - 1));
            }
            rows.push(AheadRow {
                date,
                till: None,
                title: format!("{} · {}", paper.name, paper.course),
                detail: (!parts.is_empty()).then(|| parts.join("  ·  ")),
                tone: Some(sc.warning),
                slots: Vec::new(),
            });
        } else if !meeting.is_empty() {
            let first_s = meeting.iter().map(|c| c.slot.start).min().unwrap_or(0);
            let last_e = meeting.iter().map(|c| c.slot.end).max().unwrap_or(0);
            let mut fats: Vec<&str> = if insights {
                meeting
                    .iter()
                    .filter(|c| c.state == ClassDay::LabFat)
                    .map(|c| c.slot.code.as_str())
                    .collect()
            } else {
                Vec::new()
            };
            fats.sort_unstable();
            fats.dedup();
            let mut parts = vec![format!(
                "{} – {}",
                fmt_time(first_s, s.use_24h),
                fmt_time(last_e, s.use_24h)
            )];
            if !fats.is_empty() {
                parts.push(format!("Lab FAT {}", fats.join(", ")));
            }
            if insights && day.is_some_and(|d| d.last_class_day) {
                parts.push("Last class day".into());
            }
            rows.push(AheadRow {
                date,
                till: None,
                title: format!(
                    "{} {}",
                    meeting.len(),
                    if meeting.len() == 1 {
                        "class"
                    } else {
                        "classes"
                    }
                ),
                detail: Some(parts.join("  ·  ")),
                tone: None,
                slots: meeting.iter().map(|c| &c.slot).collect(),
            });
        } else {
            let mark = if insights {
                day.and_then(|d| d.mark)
            } else {
                None
            };
            let named_mark = matches!(
                mark,
                Some(CalendarMark::Holiday | CalendarMark::NoClasses | CalendarMark::Exam)
            );
            let title = if named_mark {
                day.and_then(|d| d.title.clone())
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| "No classes".into())
            } else {
                "No classes".into()
            };
            if let Some(prev) = rows.last_mut()
                && prev.slots.is_empty()
                && prev.title == title
                && date - 1 == prev.till.unwrap_or(prev.date)
            {
                prev.till = Some(date);
                continue;
            }
            let detail = if mark == Some(CalendarMark::Holiday) && day.is_some_and(|d| d.named) {
                Some("Holiday".into())
            } else {
                None
            };
            let tone = match mark {
                Some(CalendarMark::Holiday) => Some(sc.success),
                Some(CalendarMark::Exam) => Some(sc.warning),
                _ => None,
            };
            rows.push(AheadRow {
                date,
                till: None,
                title,
                detail,
                tone,
                slots: Vec::new(),
            });
        }
    }

    // Extend a trailing run of identical off days through the loaded window.
    if insights
        && let Some(tail) = rows.last_mut()
        && tail.slots.is_empty()
    {
        let mut till = tail.till.unwrap_or(tail.date);
        while let Some(next) = s.day(till + 1) {
            let has_meeting = next.classes.iter().any(|c| c.state != ClassDay::Off);
            if next.mark.is_none()
                || next.title.as_deref() != Some(tail.title.as_str())
                || has_meeting
            {
                break;
            }
            till += 1;
        }
        if till != tail.date {
            tail.till = Some(till);
        }
    }

    let span = {
        let mut min_s = i32::MAX;
        let mut max_e = i32::MIN;
        for r in &rows {
            for sl in &r.slots {
                min_s = min_s.min(sl.start);
                max_e = max_e.max(sl.end);
            }
        }
        (min_s < max_e).then_some((min_s, max_e))
    };

    let mut card = col()
        .w_full()
        .py(8.0)
        .radius(24.0)
        .fill(sc.surface_container_low);
    let bar_w = (sc.content_w - 94.0).max(120.0);
    for r in rows {
        let can_open = s.day(r.date).is_some();
        let (_, _, dn) = civil(r.date);
        let badge_bg = r
            .tone
            .map(|t| t.subtle)
            .unwrap_or(sc.surface_container_high);
        let badge_top = r.tone.map(|t| t.on_subtle).unwrap_or(sc.on_surface_variant);
        let badge_num = r.tone.map(|t| t.on_subtle).unwrap_or(sc.on_surface);
        // `ThemeBadge(Icon)`: 48dp wide, at least 48dp tall, its text padded 6dp top and bottom.
        let date_box = col()
            .w(48.0)
            .min_h(48.0)
            .py(6.0)
            .radius(14.0)
            .fill(badge_bg)
            .center()
            .child(
                text(&WEEKDAYS[weekday(r.date)][..3])
                    .sp(ty::LABEL_SMALL)
                    .color(badge_top),
            )
            .child(
                text(format!("{dn}"))
                    .sp(ty::nums(ty::TITLE_MEDIUM_EMPH))
                    .color(badge_num),
            );

        let mut detail_parts = Vec::new();
        if let Some(till) = r.till {
            detail_parts.push(format!("Till {}", eee_d_mmm(till)));
        }
        if let Some(det) = &r.detail
            && !det.is_empty()
        {
            detail_parts.push(det.clone());
        }
        let mut right = col().grow(1.0).shrink().child(
            text(r.title)
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface)
                .truncate(),
        );
        if !detail_parts.is_empty() {
            right = right.child(
                text(detail_parts.join("  ·  "))
                    .sp(ty::BODY_SMALL)
                    .color(sc.on_surface_variant)
                    .truncate(),
            );
        }
        if !r.slots.is_empty() {
            right = right.child(
                day_bar_for_slots(
                    &format!("ahead-bar-{}", r.date),
                    &r.slots,
                    None,
                    span,
                    bar_w,
                    sc,
                )
                .mt(4.0),
            );
        }

        let target_date = r.date;
        let mut item = row()
            .key(format!("timetable.weekahead.{}", r.date))
            .w_full()
            .px(16.0)
            .py(8.0)
            .gap(14.0)
            .center_y()
            .child(date_box)
            .child(right);
        if can_open {
            item = item
                .role("button")
                .label(format!("Open {}", eeee(target_date)))
                .focusable(true)
                .press_scale(0.98)
                .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                    jump_to_day(st, target_date, Some(tx));
                });
        }
        card = card.child(item);
    }

    col()
        .key("timetable.weekahead")
        .w_full()
        .child(section_title(
            "Week ahead",
            Some(format!("{} – {}", d_mmm(from + 1), d_mmm(from + 7))),
            sc,
        ))
        .child(card)
}

/// `AttendanceWatch.kt`: courses below 75% or on the edge, tappable to open their course sheet.
fn attendance_watch(s: &AppState, sc: Scheme) -> Option<El> {
    let att = s.attendance.as_ref()?;
    let mut counted: Vec<&AttendanceCourse> = att.courses.iter().filter(|c| c.total > 0).collect();
    if counted.is_empty() {
        return None;
    }
    counted.sort_by(|a, b| a.percent.total_cmp(&b.percent));
    let skips = s.settings.effective_skip_advice();
    let watch: Vec<&AttendanceCourse> = counted
        .iter()
        .copied()
        .filter(|c| !c.safe || (skips && c.can_skip == 0))
        .collect();

    let course_row = |c: &AttendanceCourse, override_title: Option<String>| -> El {
        let tone = pill_tone(c, sc);
        let code = if c.kind == ClassKind::Lab {
            format!("{} lab", c.code)
        } else {
            c.code.clone()
        };
        let pct = round_pct(c.percent);
        let key = c.key.clone();
        let (head, sub) = match &override_title {
            Some(t) => (t.clone(), format!("Lowest: {code} · {pct}%")),
            None => (code, c.name.clone()),
        };
        let mut r = row()
            .key(format!("timetable.watch.{}", c.key))
            .role("button")
            .label(format!("Open {}", c.name))
            .focusable(true)
            .w_full()
            .py(6.0)
            .gap(14.0)
            .center_y()
            .press_scale(0.98)
            .on_press(move |st: &mut AppState| st.open_course_sheet(key.clone()))
            .child(ring(
                32.0,
                4.0,
                (c.percent / 100.0) as f32,
                tone.subtle,
                tone.base,
            ))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(1.0)
                    .child(
                        text(head)
                            .sp(ty::TITLE_SMALL_EMPH)
                            .color(sc.on_surface)
                            .truncate(),
                    )
                    .child(
                        text(sub)
                            .sp(ty::BODY_SMALL)
                            .color(sc.on_surface_variant)
                            .truncate(),
                    ),
            );
        if override_title.is_none() {
            let tail = if !skips {
                format!("{pct}%")
            } else if !c.safe {
                format!("{pct}% · need {}", c.must_attend)
            } else {
                format!("{pct}% · don't skip")
            };
            r = r.child(text(tail).sp(ty::LABEL_LARGE_EMPH).color(tone.on_subtle));
        }
        r
    };

    let mut card = col()
        .w_full()
        .padding(16.0)
        .gap(6.0)
        .radius(24.0)
        .fill(sc.surface_container_low);
    if watch.is_empty() {
        card = card.child(course_row(
            counted[0],
            Some(format!("All courses above {THRESHOLD}%")),
        ));
    } else {
        for c in watch.iter().take(WATCH_MAX) {
            card = card.child(course_row(c, None));
        }
    }

    Some(
        col()
            .key("timetable.watch")
            .w_full()
            .child(section_title(
                "Attendance",
                (!watch.is_empty()).then(|| format!("{} to watch", watch.len())),
                sc,
            ))
            .child(card),
    )
}

/// `GapRow.kt`: a dashed rail, coffee badge on the rail, and "Free until X · Nm [left]".
#[expect(clippy::too_many_arguments, reason = "mirrors GapRow's parameters")]
fn gap_row(
    g: usize,
    from: i32,
    to: i32,
    is_now: bool,
    done: bool,
    now: i32,
    use_24h: bool,
    sc: Scheme,
) -> El {
    let ink = if is_now {
        sc.primary
    } else {
        sc.on_surface_variant
    };
    let left = if is_now {
        (to - now).max(0)
    } else {
        (to - from).max(0)
    };
    let dur = if is_now {
        format!("· {} left", compact_minutes(left))
    } else {
        format!("· {}", compact_minutes(left))
    };
    let rail = if done {
        sc.accent.base
    } else {
        sc.outline_variant
    };
    row()
        .key(format!("gap-{g}"))
        .w_full()
        .h(44.0)
        .center_y()
        .child(el().w(TIME_W))
        .child(
            el().w(RAIL_W)
                .h(44.0)
                .center()
                .child(dashed_vline(44.0, 4.0, rail).absolute((RAIL_W - 4.0) / 2.0, 0.0))
                .child(
                    el().size(20.0, 20.0)
                        .radius(10.0)
                        .fill(sc.surface)
                        .center()
                        .child(lucide(Icon::Coffee, 13.0, ink)),
                ),
        )
        .child(el().w(RAIL_GAP))
        .child(
            row()
                .grow(1.0)
                .shrink()
                .px(10.0)
                .gap(5.0)
                .center_y()
                .child(
                    text(format!("Free until {}", fmt_time(to, use_24h)))
                        .sp(if is_now {
                            ty::LABEL_LARGE_EMPH
                        } else {
                            ty::LABEL_LARGE
                        })
                        .color(ink),
                )
                .child(text(dur).sp(ty::BODY_MEDIUM).color(sc.on_surface_variant)),
        )
}

/// `AttendancePill.kt`: a 14dp ring, the rounded percentage and (when skip advice is on) a hint.
pub fn attendance_pill(a: &AttendanceCourse, show_skip: bool, sc: Scheme) -> El {
    let tone = pill_tone(a, sc);
    let pct = round_pct(a.percent);
    let mut r = row()
        .gap(6.0)
        .center_y()
        .child(ring(
            14.0,
            2.5,
            (a.percent / 100.0) as f32,
            tone.subtle,
            tone.base,
        ))
        .child(
            text(format!("{pct}%"))
                .sp(ty::nums(ty::LABEL_MEDIUM_SEMI))
                .color(tone.on_subtle),
        );
    if show_skip {
        let hint = if !a.safe {
            format!("need {}", a.must_attend)
        } else if a.can_skip == 0 {
            "don't skip".into()
        } else {
            format!("skip {}", a.can_skip)
        };
        r = r.child(text(hint).sp(ty::LABEL_SMALL).color(sc.on_surface_variant));
    }
    r
}

pub fn pill_tone(a: &AttendanceCourse, sc: Scheme) -> Tone {
    if !a.safe {
        sc.danger
    } else if a.can_skip == 0 {
        sc.warning
    } else {
        sc.success
    }
}

fn compact_nospace(mins: i32) -> String {
    compact_minutes(mins.max(0)).replace(' ', "")
}

/// `ClassItem.kt`: time column, rail and node, and the class card with live progress fill.
#[expect(clippy::too_many_arguments, reason = "mirrors ClassItem's parameters")]
fn class_item(
    s: &AppState,
    d: &Agenda,
    c: &DayClass,
    index: usize,
    total: usize,
    state: TimelineNodeState,
    corners: [f32; 4],
    last_in_group: bool,
    sc: Scheme,
) -> El {
    let sl = &c.slot;
    let insights = s.settings.calculated_insights;
    let live = state == TimelineNodeState::Now;
    let off = insights && c.state == ClassDay::Off;
    let lab_fat = insights && c.state == ClassDay::LabFat;
    let show_posted = insights && d.done() && !off && !lab_fat;
    let note = (off && d.day_off().is_none() && sl.kind == ClassKind::Lab).then_some("No lab");
    let muted = (state == TimelineNodeState::Done && !show_posted) || off || note.is_some();
    let text_c = if muted {
        sc.on_surface_variant
    } else {
        sc.on_surface
    };
    let tone = if lab_fat {
        sc.warning
    } else if sl.kind == ClassKind::Lab {
        sc.lab
    } else {
        sc.accent
    };
    let min_h = 82.0_f32;

    let mut time_col = col()
        .w(TIME_W)
        .pt(NODE_TOP)
        .gap(1.0)
        .child(
            text(fmt_time(sl.start, s.use_24h))
                .sp(ty::LABEL_LARGE_EMPH)
                .color(text_c)
                .truncate(),
        )
        .child(
            text(fmt_time(sl.end, s.use_24h))
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .truncate(),
        );
    let countdown: Option<(String, bool)> =
        if show_posted || (state == TimelineNodeState::Done && d.is_today) {
            None
        } else if live && d.is_today {
            Some((
                format!("{} left", compact_nospace(sl.end - d.minute_now)),
                true,
            ))
        } else if state == TimelineNodeState::Next && d.is_today {
            Some((
                format!("in {}", compact_nospace(sl.start - d.minute_now)),
                true,
            ))
        } else if state == TimelineNodeState::Later && d.is_today && !off {
            Some((
                format!("in {}", compact_nospace(sl.start - d.minute_now)),
                false,
            ))
        } else if !d.is_today {
            Some((compact_nospace(sl.end - sl.start), false))
        } else {
            None
        };
    if let Some((t, accent)) = countdown {
        time_col = time_col.child(
            text(t)
                .sp(if accent {
                    ty::LABEL_MEDIUM_SEMI
                } else {
                    ty::LABEL_SMALL
                })
                .color(if accent {
                    sc.primary
                } else {
                    sc.on_surface_variant
                })
                .mt(3.0)
                .truncate(),
        );
    }

    let rail_c = if state == TimelineNodeState::Done {
        sc.accent.base
    } else {
        sc.outline_variant
    };
    let rail_col = col()
        .w(RAIL_W)
        .items_center()
        .child(el().w(2.0).h(NODE_TOP).fill(if index == 0 {
            Color::TRANSPARENT
        } else {
            rail_c
        }))
        .child(timeline_node(
            state,
            NODE,
            sc.accent.base,
            on_accent(sc),
            sc.surface,
            sc.outline_variant,
        ))
        .child(
            el().w(2.0)
                .grow(1.0)
                .min_h(0.0)
                .fill(if index + 1 == total {
                    Color::TRANSPARENT
                } else {
                    rail_c
                }),
        );

    let last_class = d.is_last_class(c);
    let clash = d.is_clash(index);
    let att = (!lab_fat && !off)
        .then(|| course_for_slot(s, &sl.code, sl.kind))
        .flatten();

    let mut tag_els: Vec<El> = Vec::new();
    if let Some(a) = att {
        tag_els.push(attendance_pill(a, s.settings.effective_skip_advice(), sc));
    }
    if show_posted {
        tag_els.push(match c.posted {
            Some(ClassStatus::Present) => status_chip("Present", sc.success, false, sc.card),
            Some(ClassStatus::OnDuty) => status_chip("On duty", sc.accent, false, sc.card),
            Some(ClassStatus::Absent) => status_chip("Absent", sc.danger, false, sc.card),
            Some(ClassStatus::Other) => status_chip("Marked", sc.accent, false, sc.card),
            None => text("Not posted")
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant),
        });
    }
    if lab_fat {
        tag_els.push(icon_status_chip(
            "Lab FAT",
            Some(Icon::FlaskConical),
            sc.warning,
            false,
            sc.card,
        ));
    }
    if last_class {
        tag_els.push(status_chip("Last class", sc.accent, false, sc.card));
    }
    if clash {
        tag_els.push(icon_status_chip(
            "Clash",
            Some(Icon::TriangleAlert),
            sc.danger,
            false,
            sc.card,
        ));
    }
    if let Some(n) = note {
        tag_els.push(status_chip(n, sc.warning, false, sc.card));
    }

    let mut body = col()
        .grow(1.0)
        .shrink()
        .gap(2.0)
        .child(
            text(sl.name.clone())
                .sp(ty::TITLE_SMALL_EMPH)
                .color(text_c)
                .wrap()
                .max_lines(2),
        )
        .child(
            text(sl.code.clone())
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .truncate(),
        );
    if !tag_els.is_empty() {
        let mut tags_row = row().gap(8.0).center_y().mt(8.0);
        for t in tag_els {
            tags_row = tags_row.child(t);
        }
        body = body.child(tags_row);
    }

    let has_room = !sl.room.trim().is_empty() || !sl.block.trim().is_empty();
    let (room_bg, room_ink) = if live {
        (tone.base, sc.surface)
    } else if muted {
        (sc.surface_container_high, sc.on_surface_variant)
    } else {
        (tone.subtle, tone.on_subtle)
    };

    let bg = if live {
        sc.accent.subtle
    } else {
        sc.surface_container_low
    };
    let day = d.day.day;
    let mut card = row()
        .key(format!("class-card-{index}"))
        .role("button")
        .label(sl.name.clone())
        .focusable(true)
        .grow(1.0)
        .shrink()
        .min_h(min_h)
        .mb(if last_in_group { 0.0 } else { 2.0 })
        .px(14.0)
        .py(12.0)
        .gap(10.0)
        .center_y()
        .corners(corners)
        .fill(bg)
        .clip_rounded(corners[0].min(corners[2]))
        .press_scale(0.98)
        .motion(springs::default_spatial())
        .on_press(move |s: &mut AppState| s.class_sheet = Some((day, index)));
    if live {
        let frac =
            ((d.minute_now - sl.start) as f32 / (sl.end - sl.start).max(1) as f32).clamp(0.0, 1.0);
        let mut progress_bg = row().absolute(0.0, 0.0).w_full().h_full().min_h(min_h);
        if frac > 0.0 {
            progress_bg = progress_bg.child(
                el().key(format!("class-live-fill-{index}"))
                    .h_full()
                    .min_h(min_h)
                    .grow(frac * 1000.0)
                    .shrink()
                    .fill(sc.accent.base.alpha(0.16))
                    .corners([corners[0], 0.0, 0.0, corners[3]])
                    .motion(springs::slow_spatial()),
            );
        }
        if frac < 1.0 {
            progress_bg = progress_bg.child(
                el().h_full()
                    .min_h(min_h)
                    .grow((1.0 - frac) * 1000.0)
                    .shrink(),
            );
        }
        card = card.child(progress_bg);
    }
    card = card.child(body);
    if has_room {
        card = card.child(room_tile(
            &sl.room,
            &sl.block,
            room_bg,
            room_ink,
            58.0,
            room_ink.alpha(0.85),
        ));
    }

    row()
        .key(format!("tt-row-{day}-{index}"))
        .w_full()
        .child(time_col)
        .child(rail_col)
        .child(el().w(RAIL_GAP))
        .child(card)
}

/// Finds a `(epoch_day, class_index)` in `s.days` for any weekly-grid slot so every block opens.
fn find_slot_target(s: &AppState, preferred_date: i32, sl: &ClassSlot) -> Option<(i32, usize)> {
    if let Some(td) = s.day(preferred_date)
        && let Some(i) = td.classes.iter().position(|c| c.slot == *sl)
    {
        return Some((preferred_date, i));
    }
    for td in &s.days {
        if let Some(i) = td.classes.iter().position(|c| c.slot == *sl) {
            return Some((td.day, i));
        }
    }
    for td in &s.days {
        if let Some(i) = td.classes.iter().position(|c| {
            c.slot.code == sl.code && c.slot.kind == sl.kind && c.slot.start == sl.start
        }) {
            return Some((td.day, i));
        }
    }
    for td in &s.days {
        if let Some(i) = td
            .classes
            .iter()
            .position(|c| c.slot.code == sl.code && c.slot.kind == sl.kind)
        {
            return Some((td.day, i));
        }
    }
    None
}

/// `WeeklyGrid.kt`: Mon–Sat columns of class blocks on a horizontally-scrollable hour grid,
/// showing the coming week on Sundays, shifted working days, header notes, Lab FAT blocks,
/// gutter now-pill, and every block openable.
fn weekly_grid(s: &AppState, sc: Scheme) -> El {
    let Some(tt) = &s.timetable else { return el() };
    let today_wd = weekday(s.today); // 0=Mon..6=Sun
    // On Sundays the grid shows the coming week, since the current one is over.
    let week_slice: Option<&[TimetableDay]> = if s.days.len() >= 14 {
        Some(if today_wd == 6 {
            &s.days[7..14]
        } else {
            &s.days[0..7]
        })
    } else if s.days.len() >= 7 {
        Some(&s.days[0..7])
    } else {
        None
    };
    let monday = week_slice
        .and_then(|w| w.first().map(|d| d.day))
        .unwrap_or_else(|| monday_of(s.today));

    let insights = s.settings.calculated_insights;
    let mut days: Vec<i32> = tt.slots.iter().map(|sl| sl.day).collect();
    if insights && let Some(w) = week_slice {
        for (i, td) in w.iter().enumerate() {
            if td.classes.iter().any(|c| c.slot.day != i as i32) {
                days.push(i as i32);
            }
        }
    }
    days.sort_unstable();
    days.dedup();
    if days.is_empty() {
        return el();
    }

    let start = tt.slots.iter().map(|sl| sl.start).min().unwrap_or(480) / 60 * 60;
    let end = (tt.slots.iter().map(|sl| sl.end).max().unwrap_or(1080) + 59) / 60 * 60;
    let hour = 78.0_f32;
    let gutter = 32.0_f32;
    let n_days = days.len().max(1) as f32;
    let day_w = ((sc.content_w - gutter) / n_days).max(108.0);
    let grid_w = day_w * n_days;
    let grid_h = hour * ((end - start).max(60) as f32 / 60.0);
    let y = |m: i32| hour * ((m - start) as f32 / 60.0);
    let today_col = if today_wd == 6 {
        None
    } else {
        days.iter().position(|&d| d == today_wd as i32)
    };

    let notes: Vec<Option<String>> = days
        .iter()
        .map(|&d| {
            if !insights {
                return None;
            }
            let td = week_slice.and_then(|w| w.get(d as usize))?;
            match td.mark {
                Some(CalendarMark::Holiday) => Some("Holiday".into()),
                Some(CalendarMark::NoClasses) => Some("No class".into()),
                Some(CalendarMark::Exam) => td.title.clone(),
                _ => None,
            }
        })
        .collect();
    let has_notes = notes.iter().any(Option::is_some);
    let header_h = if has_notes { 74.0 } else { 60.0 };

    let mut header = row().w(grid_w).h(header_h).py(4.0);
    for (ci, &d) in days.iter().enumerate() {
        let date = week_slice
            .and_then(|w| w.get(d as usize).map(|td| td.day))
            .unwrap_or(monday + d);
        let is_today = Some(ci) == today_col;
        let (_, _, dn) = civil(date);
        let mut hcol = col()
            .w(day_w)
            .center()
            .gap(2.0)
            .child(
                text(&WEEKDAYS[d.clamp(0, 6) as usize][..3])
                    .sp(ty::LABEL_MEDIUM)
                    .color(if is_today {
                        sc.primary
                    } else {
                        sc.on_surface_variant
                    }),
            )
            .child(
                el().size(30.0, 30.0)
                    .radius(15.0)
                    .fill(if is_today {
                        sc.primary
                    } else {
                        Color::TRANSPARENT
                    })
                    .center()
                    .child(
                        text(format!("{dn}"))
                            .sp(ty::nums(ty::TITLE_SMALL_EMPH))
                            .color(if is_today {
                                sc.on_primary
                            } else {
                                sc.on_surface
                            }),
                    ),
            );
        if has_notes {
            let note_text = notes[ci].clone().unwrap_or_default();
            hcol = hcol.child(
                text(note_text)
                    .sp(ty::LABEL_SMALL)
                    .color(sc.success.on_subtle)
                    .truncate(),
            );
        }
        header = header.child(hcol);
    }

    let mut sh = Shape::new();
    if let Some(ci) = today_col {
        sh = sh.rounded_rect(
            [ci as f32 * day_w, 0.0, day_w, grid_h],
            12.0,
            sc.surface_container_high,
        );
    }
    let mut m = start;
    while m <= end {
        sh = sh.rect([0.0, y(m), grid_w, 1.0], sc.outline_variant.alpha(0.55));
        m += 60;
    }
    if today_col.is_some() && (start..=end).contains(&s.now_min) {
        sh = sh.rect(
            [0.0, y(s.now_min) - 0.5, grid_w, 1.0],
            sc.outline_variant.alpha(0.9),
        );
    }

    let mut grid = el().key("weekly-grid").w(grid_w).h(grid_h + 12.0).child(
        canvas(sh.view_box(grid_w, grid_h + 12.0))
            .w(grid_w)
            .h(grid_h + 12.0)
            .absolute(0.0, 0.0),
    );

    for (ci, &d) in days.iter().enumerate() {
        let day_td = week_slice.and_then(|w| w.get(d as usize));
        let date = day_td.map(|td| td.day).unwrap_or(monday + d);
        let shifted: Option<Vec<(&ClassSlot, bool)>> = if insights {
            day_td.and_then(|td| {
                td.classes.iter().any(|c| c.slot.day != d).then(|| {
                    td.classes
                        .iter()
                        .map(|c| (&c.slot, c.state == ClassDay::LabFat))
                        .collect()
                })
            })
        } else {
            None
        };
        let col_blocks: Vec<(&ClassSlot, bool)> = match shifted {
            Some(v) => v,
            None => tt
                .slots
                .iter()
                .filter(|sl| sl.day == d)
                .map(|sl| {
                    let fat = insights
                        && day_td.is_some_and(|td| {
                            td.classes
                                .iter()
                                .any(|c| c.slot == *sl && c.state == ClassDay::LabFat)
                        });
                    (sl, fat)
                })
                .collect(),
        };

        for (sl, lab_fat) in col_blocks {
            let live = Some(ci) == today_col && sl.start <= s.now_min && sl.end > s.now_min;
            let is_lab = sl.kind == ClassKind::Lab;
            let tone = if lab_fat {
                sc.warning
            } else if is_lab {
                sc.lab
            } else {
                sc.accent
            };
            let fill = if live { tone.base } else { tone.subtle };
            let ink = if live { sc.surface } else { sc.on_surface };
            let accent = if live { sc.surface } else { tone.on_subtle };
            let muted = if live {
                sc.surface.alpha(0.9)
            } else {
                sc.on_surface_variant
            };
            let bh = (y(sl.end) - y(sl.start) - 3.0).max(30.0);
            let name_lines = ((bh - 56.0) / 12.0).floor().max(0.0) as usize;
            let range = format!(
                "{}–{}",
                fmt_short_time(sl.start, s.use_24h),
                fmt_short_time(sl.end, s.use_24h)
            );
            let mut code_ty = ty::nums(ty::LABEL_MEDIUM_SEMI);
            code_ty.size = 12.0;
            code_ty.weight = 700.0;
            code_ty.line_height = 14.5;
            let mut room_ty = ty::nums(ty::LABEL_MEDIUM_SEMI);
            room_ty.size = 11.5;
            room_ty.weight = 700.0;
            room_ty.line_height = 14.0;
            let mut small_ty = ty::LABEL_SMALL;
            small_ty.size = 10.0;
            small_ty.line_height = 12.0;
            let small_nums_ty = ty::nums(small_ty);

            let mut time_line = row().gap(2.0).center_y();
            if lab_fat {
                time_line = time_line.child(text("LAB FAT ").sp(small_nums_ty).color(accent));
            } else if is_lab {
                time_line = time_line.child(lucide(
                    Icon::FlaskConical,
                    10.0,
                    if live { sc.surface } else { tone.base },
                ));
            }
            time_line = time_line.child(text(range).sp(small_nums_ty).color(muted).truncate());

            let mut block = col()
                .key(format!("grid-{d}-{}", sl.start))
                .role("button")
                .label(format!(
                    "{}, {}, room {}",
                    sl.name,
                    fmt_time(sl.start, s.use_24h),
                    sl.room
                ))
                .absolute(ci as f32 * day_w + 2.0, y(sl.start) + 1.5)
                .w(day_w - 4.0)
                .h(bh)
                .pl(9.0)
                .pt(5.0)
                .pr(4.0)
                .pb(4.0)
                .radius(14.0)
                .fill(fill)
                .clip_rounded(14.0)
                .press_scale(0.96)
                .child(text(sl.code.clone()).sp(code_ty).color(ink).truncate())
                .child(text(sl.room.clone()).sp(room_ty).color(accent).truncate())
                .child(time_line);
            if name_lines > 0 {
                block = block.child(
                    text(sl.name.clone())
                        .sp(small_ty)
                        .color(muted)
                        .wrap()
                        .max_lines(name_lines.min(3))
                        .mt(2.0),
                );
            }
            if let Some((target_day, target_idx)) = find_slot_target(s, date, sl) {
                block = block.focusable(true).on_press(move |s: &mut AppState| {
                    s.class_sheet = Some((target_day, target_idx))
                });
            }
            grid = grid.child(block);
        }
    }

    if let Some(ci) = today_col.filter(|_| (start..=end).contains(&s.now_min)) {
        let ny = y(s.now_min);
        grid = grid
            .child(
                el().absolute(ci as f32 * day_w, ny - 4.0)
                    .size(8.0, 8.0)
                    .radius(4.0)
                    .fill(sc.primary),
            )
            .child(
                el().absolute(ci as f32 * day_w + 4.0, ny - 1.0)
                    .w(day_w - 4.0)
                    .h(2.0)
                    .radius(1.0)
                    .fill(sc.primary),
            );
    }

    let mut hours = el().w(gutter).h(grid_h + 12.0);
    let mut m = start;
    while m <= end {
        let h_lbl = if s.use_24h {
            format!("{:02}", (m / 60).rem_euclid(24))
        } else {
            let h12 = match (m / 60) % 12 {
                0 => 12,
                n => n,
            };
            format!("{h12}")
        };
        hours = hours.child(
            text(h_lbl)
                .sp(ty::nums(ty::LABEL_SMALL))
                .color(sc.on_surface_variant)
                .align(Align::End)
                .w(gutter - 8.0)
                .absolute(0.0, y(m) - 7.0),
        );
        m += 60;
    }
    if today_col.is_some() && (start..=end).contains(&s.now_min) {
        let ny = y(s.now_min);
        hours = hours.child(
            el().absolute(1.0, (ny - 8.0).max(0.0))
                .px(3.0)
                .py(1.0)
                .radius(999.0)
                .fill(sc.primary)
                .child(
                    text(fmt_short_time(s.now_min, s.use_24h))
                        .sp(rune::TextStyle {
                            size: 9.5,
                            line_height: 11.0,
                            ..ty::NAV_LABEL_ACTIVE
                        })
                        .color(sc.on_primary),
                ),
        );
    }

    let scrollable_cols = el()
        .key("weekly-scroll-x")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .scroll_x()
        .child(
            col()
                .w(grid_w)
                .child(header)
                .child(el().w(grid_w).h(1.0).fill(sc.outline_variant.alpha(0.5)))
                .child(grid.mt(10.0)),
        );

    let left_col = col()
        .w(gutter)
        .child(el().h(header_h + 1.0))
        .child(hours.mt(10.0));

    row()
        .key("weekly-card")
        .w_full()
        .corners([24.0, 24.0, 12.0, 12.0])
        .clip_rounded(24.0)
        .fill(sc.surface_container_low)
        .child(left_col)
        .child(scrollable_cols)
}

/// `ClassSheet.kt`.
pub fn class_sheet(s: &AppState, c: &DayClass, sc: Scheme) -> El {
    let sl = &c.slot;
    let lab_fat = s.settings.calculated_insights && c.state == ClassDay::LabFat;
    let is_lab = sl.kind == ClassKind::Lab;
    let tone = if lab_fat {
        sc.warning
    } else if is_lab {
        sc.lab
    } else {
        sc.accent
    };
    let kind_lbl = if lab_fat {
        "Lab FAT"
    } else if is_lab {
        "Lab"
    } else {
        "Theory"
    };
    let eyebrow = if sl.code.trim().is_empty() {
        kind_lbl.to_string()
    } else {
        format!("{kind_lbl} · {}", sl.code)
    };
    let room_label = if sl.room.trim().is_empty() {
        "–".to_string()
    } else {
        sl.room.clone()
    };
    // `RoomTile` (`ClassSheet.kt:61, 76`): 80dp rounded-square card with room & block inside.
    let mut sheet_room = col()
        .size(80.0, 80.0)
        .px(6.0)
        .radius(22.0)
        .fill(tone.subtle)
        .center()
        .gap(2.0)
        .child(
            text(room_label)
                .sp(ty::TITLE_LARGE_EMPH)
                .color(tone.on_subtle)
                .truncate(),
        );
    if !sl.block.trim().is_empty() {
        sheet_room = sheet_room.child(
            text(sl.block.clone())
                .sp(ty::LABEL_MEDIUM)
                .color(tone.on_subtle.alpha(0.78))
                .truncate(),
        );
    }

    let head = row()
        .w_full()
        .gap(14.0)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(4.0)
                .child(text(eyebrow).sp(ty::LABEL_LARGE).color(tone.on_subtle))
                .child(
                    text(sl.name.clone())
                        .sp(ty::HEADLINE_SMALL_EMPH)
                        .color(sc.on_surface)
                        .wrap()
                        .max_lines(3),
                ),
        )
        .child(sheet_room);

    let tile = |label: &str, value: String, icon: Icon, corners: [f32; 4], wide: bool| {
        let mut t = col()
            .px(14.0)
            .py(12.0)
            .gap(4.0)
            .corners(corners)
            .fill(sc.surface_container_high);
        if wide {
            t = t.w_full();
        }
        t.child(
            row()
                .gap(6.0)
                .center_y()
                .child(lucide(icon, 14.0, sc.on_surface_variant))
                .child(
                    text(label.to_string())
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant),
                ),
        )
        .child(
            text(value)
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface)
                .wrap(),
        )
    };

    let day_name = WEEKDAYS
        .get(sl.day.clamp(0, 6) as usize)
        .copied()
        .unwrap_or("Monday");
    let where_val = [
        (!sl.room.trim().is_empty()).then(|| format!("Room {}", sl.room)),
        (!sl.block.trim().is_empty()).then(|| sl.block.clone()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let has_faculty = !sl.faculty.trim().is_empty();
    let credits = sl.credits.filter(|&cr| cr > 0.0).map(|cr| {
        let n = if (cr.fract()).abs() < 1e-6 {
            format!("{}", cr as i64)
        } else {
            format!("{cr}")
        };
        format!("{n} {}", if n == "1" { "credit" } else { "credits" })
    });

    let mut facts = col()
        .w_full()
        .gap(4.0)
        .child(tile(
            "When",
            format!(
                "{day_name}, {} – {} · {}",
                fmt_time(sl.start, s.use_24h),
                fmt_time(sl.end, s.use_24h),
                compact_minutes(sl.end - sl.start)
            ),
            Icon::Clock,
            [20.0, 20.0, 6.0, 6.0],
            true,
        ))
        .child(tile(
            "Where",
            if where_val.is_empty() {
                "—".into()
            } else {
                where_val
            },
            Icon::MapPin,
            [6.0; 4],
            true,
        ));
    if has_faculty {
        facts = facts.child(tile(
            "Faculty",
            sl.faculty.clone(),
            Icon::User,
            [6.0; 4],
            true,
        ));
    }
    let code_val = format!("{} · Slot {}", sl.code, sl.slot);
    if let Some(cr_str) = credits {
        facts = facts.child(
            row()
                .w_full()
                .gap(4.0)
                .child(
                    tile(
                        "Code and slot",
                        code_val,
                        Icon::Hash,
                        [6.0, 6.0, 6.0, 20.0],
                        false,
                    )
                    .grow(3.0)
                    .shrink(),
                )
                .child(
                    tile("Credits", cr_str, Icon::Award, [6.0, 6.0, 20.0, 6.0], false)
                        .grow(2.0)
                        .shrink(),
                ),
        );
    } else {
        facts = facts.child(tile(
            "Code and slot",
            code_val,
            Icon::Hash,
            [6.0, 6.0, 20.0, 20.0],
            true,
        ));
    }

    let mut root = col()
        .key("class-sheet")
        .w_full()
        .gap(16.0)
        .child(head)
        .child(facts);

    if s.settings.calculated_insights {
        let note_box = |msg: &str| {
            el().key("timetable.sheet.note")
                .w_full()
                .padding(16.0)
                .radius(18.0)
                .fill(sc.surface_container_high)
                .child(
                    text(msg.to_string())
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .wrap(),
                )
        };
        if lab_fat {
            root = root.child(note_box(
                "Lab FAT: this session doesn't count towards attendance.",
            ));
        } else if let Some(a) = course_for_slot(s, &sl.code, sl.kind) {
            let t = pill_tone(a, sc);
            let key = a.key.clone();
            let show_skip = s.settings.effective_skip_advice();
            root = root.child(
                row()
                    .key("class-sheet-attendance")
                    .role("button")
                    .label("Open in attendance")
                    .focusable(true)
                    .w_full()
                    .padding(16.0)
                    .gap(16.0)
                    .center_y()
                    .radius(24.0)
                    .fill(t.subtle)
                    .press_scale(0.98)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        s.class_sheet = None;
                        let tabs = s.nav_tab_ids();
                        if tabs.iter().any(|t| t == "attendance") {
                            s.stack.clear();
                            s.select_tab_id("attendance", Some(tx));
                        } else {
                            s.push(crate::state::SubScreen::Attendance);
                        }
                        s.open_course_sheet(key.clone());
                    })
                    .child(
                        el().size(60.0, 60.0)
                            .center()
                            .child(
                                ring(
                                    60.0,
                                    5.0,
                                    (a.percent / 100.0) as f32,
                                    sc.surface_container_highest,
                                    t.base,
                                )
                                .absolute(0.0, 0.0),
                            )
                            .child(
                                text(format!("{}", round_pct(a.percent)))
                                    .sp(ty::LABEL_LARGE_EMPH)
                                    .color(t.on_subtle),
                            ),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .gap(2.0)
                            .child(
                                text(if show_skip {
                                    a.advice.clone()
                                } else {
                                    "Attendance".into()
                                })
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(t.on_subtle),
                            )
                            .child(
                                text(format!("{} of {} attended", a.attended, a.total))
                                    .sp(ty::BODY_MEDIUM)
                                    .color(t.on_subtle.alpha(0.85)),
                            ),
                    )
                    .child(lucide(Icon::ChevronRight, 18.0, t.on_subtle.alpha(0.7))),
            );
        } else {
            root = root.child(note_box(
                "No attendance for this course yet. It shows here once VTOP counts a class.",
            ));
        }
    }
    root
}

/// The selected class for the sheet.
pub fn sheet_class(s: &AppState) -> Option<&DayClass> {
    let (day, i) = s.class_sheet?;
    s.day(day)?.classes.get(i)
}
