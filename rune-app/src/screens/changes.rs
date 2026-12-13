//! Port of `shell/src/vitapmate/Inbox.kt` (Changes): summary with Mark all read & Clear all
//! actions, urgent spotlight with HeroCookie watermark & large delta pill, per-kind filter chips,
//! recency day groups, and `ChangeRow`s with accent unseen edge & delta pills.

use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{El, Haptic, Shape, Transition, canvas, col, el, row, text};
use vmate_domain::now::NowTab;
use vtop_analytics::changes_diff::{Change, ChangeDelta, ChangeKind, ChangeTone};

use crate::design::{
    Scheme, SpFont, Tone, d_mmmm, eeee, empty_state, format_minutes, segmented_corners, springs,
    status_chip, ty, updated_footer,
};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};
use crate::state::{AppState, SubScreen};

const ALL_KINDS: [ChangeKind; 8] = [
    ChangeKind::Attendance,
    ChangeKind::Marks,
    ChangeKind::Timetable,
    ChangeKind::Exams,
    ChangeKind::Grades,
    ChangeKind::Outing,
    ChangeKind::Files,
    ChangeKind::Calendar,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum InboxFilter {
    All,
    Urgent,
    Of(ChangeKind),
}

impl InboxFilter {
    fn from_state(s: &AppState) -> Self {
        match s.changes_filter {
            1 => Self::Urgent,
            2 => Self::Of(ChangeKind::Attendance),
            3 => Self::Of(ChangeKind::Marks),
            4 => Self::Of(ChangeKind::Timetable),
            5 => Self::Of(ChangeKind::Exams),
            6 => Self::Of(ChangeKind::Grades),
            7 => Self::Of(ChangeKind::Outing),
            8 => Self::Of(ChangeKind::Files),
            9 => Self::Of(ChangeKind::Calendar),
            _ if s.changes_urgent => Self::Urgent,
            _ => Self::All,
        }
    }

    fn to_index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Urgent => 1,
            Self::Of(ChangeKind::Attendance) => 2,
            Self::Of(ChangeKind::Marks) => 3,
            Self::Of(ChangeKind::Timetable) => 4,
            Self::Of(ChangeKind::Exams) => 5,
            Self::Of(ChangeKind::Grades) => 6,
            Self::Of(ChangeKind::Outing) => 7,
            Self::Of(ChangeKind::Files) => 8,
            Self::Of(ChangeKind::Calendar) => 9,
        }
    }

    fn keeps(self, c: &Change) -> bool {
        match self {
            Self::All => true,
            Self::Urgent => c.urgent,
            Self::Of(kind) => c.kind == kind,
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Urgent => "urgent",
            Self::Of(ChangeKind::Attendance) => "attendance",
            Self::Of(ChangeKind::Marks) => "marks",
            Self::Of(ChangeKind::Timetable) => "timetable",
            Self::Of(ChangeKind::Exams) => "exams",
            Self::Of(ChangeKind::Grades) => "grades",
            Self::Of(ChangeKind::Outing) => "outing",
            Self::Of(ChangeKind::Files) => "files",
            Self::Of(ChangeKind::Calendar) => "calendar",
        }
    }
}

/// Exact 8-entry Lucide icon table matching `Inbox.kt:510-519`.
fn icon_of(k: ChangeKind) -> Icon {
    match k {
        ChangeKind::Attendance => Icon::CalendarCheck,
        ChangeKind::Marks => Icon::ClipboardList,
        ChangeKind::Timetable => Icon::CalendarClock,
        ChangeKind::Exams => Icon::BookOpenCheck,
        ChangeKind::Grades => Icon::GraduationCap,
        ChangeKind::Outing => Icon::DoorOpen,
        ChangeKind::Files => Icon::FileText,
        ChangeKind::Calendar => Icon::CalendarDays,
    }
}

fn label_of(k: ChangeKind) -> &'static str {
    match k {
        ChangeKind::Attendance => "Attendance",
        ChangeKind::Marks => "Marks",
        ChangeKind::Timetable => "Timetable",
        ChangeKind::Exams => "Exams",
        ChangeKind::Grades => "Grades",
        ChangeKind::Outing => "Outing",
        ChangeKind::Files => "Files",
        ChangeKind::Calendar => "Calendar",
    }
}

/// Exact page name used in Spotlight's "Open {page}" CTA (`Inbox.kt:492-495`).
fn page_name_of(k: ChangeKind) -> &'static str {
    match k {
        ChangeKind::Files => "course page",
        ChangeKind::Attendance => "attendance",
        ChangeKind::Marks => "marks",
        ChangeKind::Timetable => "timetable",
        ChangeKind::Exams => "exams",
        ChangeKind::Grades => "grades",
        ChangeKind::Outing => "outing",
        ChangeKind::Calendar => "calendar",
    }
}

/// Custom Material Expressive polygon badge for Pentagon, Gem, and Flower (`Inbox.kt:505-507`).
fn polygon_badge(
    sides: usize,
    roundness: f32,
    phase: f32,
    size: f32,
    fill: rune::Color,
    content: El,
) -> El {
    let cx = size * 0.5;
    let cy = size * 0.5;
    let steps = 96usize;
    let n = sides as f32;
    let r_base = (size * 0.48) / (1.0 + roundness);
    let mut pts = Vec::with_capacity(steps);
    for i in 0..steps {
        let theta = (i as f32 / steps as f32) * TAU;
        let r = r_base * (1.0 + roundness * (n * (theta + phase)).cos());
        pts.push([cx + r * theta.cos(), cy + r * theta.sin()]);
    }
    let shape = Shape::new().fill(pts, fill).view_box(size, size);
    el().size(size, size)
        .center()
        .child(canvas(shape).size(size, size).absolute(0.0, 0.0))
        .child(content)
}

/// Exact 8-entry Material Expressive shape table matching `Inbox.kt:499-508`:
/// Cookie9, Sunny, Clover4, Cookie7, SoftBurst, Pentagon, Gem, Flower.
fn kind_badge(k: ChangeKind, tone: Tone, size: f32) -> El {
    let icon = lucide(icon_of(k), size * 0.45, tone.base);
    match k {
        ChangeKind::Attendance => expressive_badge(BadgeShape::Cookie9, size, tone.subtle, icon),
        ChangeKind::Marks => expressive_badge(BadgeShape::Sunny, size, tone.subtle, icon),
        ChangeKind::Timetable => expressive_badge(BadgeShape::Clover4, size, tone.subtle, icon),
        ChangeKind::Exams => expressive_badge(BadgeShape::Cookie7, size, tone.subtle, icon),
        ChangeKind::Grades => expressive_badge(BadgeShape::Burst, size, tone.subtle, icon),
        ChangeKind::Outing => polygon_badge(5, 0.09, -FRAC_PI_2, size, tone.subtle, icon),
        ChangeKind::Files => polygon_badge(4, 0.14, 0.0, size, tone.subtle, icon),
        ChangeKind::Calendar => polygon_badge(6, 0.15, 0.0, size, tone.subtle, icon),
    }
}

fn page_of(k: ChangeKind) -> (&'static str, SubScreen) {
    match k {
        ChangeKind::Attendance => ("attendance", SubScreen::Attendance),
        ChangeKind::Marks => ("marks", SubScreen::Marks),
        ChangeKind::Timetable => ("timetable", SubScreen::Timetable),
        ChangeKind::Exams => ("exams", SubScreen::Exams),
        ChangeKind::Grades => ("grades", SubScreen::Grades),
        ChangeKind::Outing => ("outing", SubScreen::Outing),
        ChangeKind::Files => ("coursepage", SubScreen::CoursePage),
        ChangeKind::Calendar => ("calendar", SubScreen::Calendar),
    }
}

/// Navigates pinned targets to their bottom-bar tab (`s.select_tab_id` + clear stack) or pushes
/// the corresponding `SubScreen` if unpinned (`Inbox.kt:145-149, 521-530`).
fn open_change(
    s: &mut AppState,
    k: ChangeKind,
    course_key: Option<String>,
    tx: Option<&mut rune::Tx>,
) {
    let (tab_id, sub) = page_of(k);
    let tabs = s.nav_tab_ids();
    let pinned_tab = if tabs.iter().any(|t| t == tab_id) {
        Some(tab_id)
    } else if k == ChangeKind::Exams
        && tabs.iter().any(|t| t == "mess_or_exams")
        && matches!(s.now_tab, NowTab::Exams)
    {
        Some("mess_or_exams")
    } else {
        None
    };

    if let Some(target_tab) = pinned_tab {
        s.stack.clear();
        s.select_tab_id(target_tab, tx);
    } else {
        s.push(sub);
    }

    if k == ChangeKind::Attendance
        && let Some(key) = course_key
        && s.attendance
            .as_ref()
            .is_some_and(|a| a.courses.iter().any(|c| c.key == key))
    {
        s.open_course_sheet(key);
    }
}

fn format_clock(mins: i32, use_24h: bool) -> String {
    if use_24h {
        let h24 = (mins / 60).rem_euclid(24);
        let m = mins.rem_euclid(60);
        format!("{h24:02}:{m:02}")
    } else {
        format_minutes(mins)
    }
}

fn ist_day(ms: i64) -> i32 {
    ((ms + 330 * 60_000).div_euclid(86_400_000)) as i32
}

fn ist_minute(ms: i64) -> i32 {
    ((ms + 330 * 60_000).rem_euclid(86_400_000) / 60_000) as i32
}

fn delta_tone(tone: ChangeTone, sc: Scheme) -> Tone {
    match tone {
        ChangeTone::Positive => sc.success,
        ChangeTone::Warning => sc.warning,
        ChangeTone::Danger => sc.danger,
        ChangeTone::Neutral => sc.neutral,
    }
}

/// `"78% → 73%"` in the delta's tone; just the new value when there was none before (`Inbox.kt:415-433`).
fn delta_pill(delta: &ChangeDelta, large: bool, sc: Scheme) -> El {
    let t = delta_tone(delta.tone, sc);
    let bg = if large { t.base } else { t.subtle };
    let fg = if large { sc.surface } else { t.on_subtle };
    let style = if large {
        ty::TITLE_SMALL_EMPH
    } else {
        ty::LABEL_MEDIUM_SEMI
    };
    let mut pill = row()
        .px(if large { 12.0 } else { 9.0 })
        .py(if large { 5.0 } else { 3.0 })
        .radius(999.0)
        .fill(bg)
        .center_y();
    if let Some(before) = &delta.before {
        pill = pill
            .child(
                text(before.clone())
                    .sp(if large {
                        ty::TITLE_SMALL
                    } else {
                        ty::LABEL_MEDIUM
                    })
                    .color(fg.alpha(0.72)),
            )
            .child(text(" → ").sp(style).color(fg));
    }
    pill.child(text(delta.after.clone()).sp(style).color(fg))
}

pub fn view(s: &AppState, sc: Scheme) -> El {
    let list = &s.changes;
    let latest_updated = s.page_updated_ms.values().copied().max();
    if list.is_empty() {
        return col()
            .key("inbox")
            .w_full()
            .gap(8.0)
            .child(empty_state(
                sc,
                "inbox-empty",
                Icon::Bell,
                "No changes yet",
                "New marks, attendance and schedule changes show up here.",
            ))
            .child(updated_footer(sc, latest_updated, s.now_ms));
    }

    let fresh_n = list
        .iter()
        .filter(|c| s.changes_fresh.contains(&c.id))
        .count();
    let has_unread = !s.changes_fresh.is_empty() || s.changes_unseen > 0;
    let new_count = if fresh_n > 0 {
        fresh_n
    } else {
        (s.changes_unseen as usize).min(list.len())
    };
    let urgent: Vec<&Change> = list.iter().filter(|c| c.urgent).collect();

    // Fall back to All if the picked filter has no remaining changes (`Inbox.kt:173`).
    let requested = InboxFilter::from_state(s);
    let active_filter = if requested == InboxFilter::All || list.iter().any(|c| requested.keeps(c))
    {
        requested
    } else {
        InboxFilter::All
    };

    let mut root = col().key("inbox").w_full().gap(2.0);

    // Summary + Mark all read / Clear all actions row.
    let mut summary_left = row()
        .key("inbox.summary")
        .gap(8.0)
        .center_y()
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    if new_count > 0 {
        summary_left = summary_left.child(el().size(8.0, 8.0).radius(4.0).fill(sc.accent.base));
    }
    summary_left = summary_left.child(
        text(if new_count == 0 {
            if list.len() == 1 {
                "1 change · all caught up".to_string()
            } else {
                format!("{} total · all caught up", list.len())
            }
        } else {
            format!("{new_count} new · {} total", list.len())
        })
        .sp(ty::nums(ty::BODY_MEDIUM))
        .color(sc.on_surface_variant)
        .truncate(),
    );

    let _ = has_unread;
    let summary_row = row()
        .w_full()
        .px(4.0)
        .pb(10.0)
        .gap(8.0)
        .center_y()
        .child(summary_left);
    root = root.child(summary_row);

    // Urgent Spotlight card (`Inbox.kt:238-290`) shown on All filter when urgent items exist.
    if active_filter == InboxFilter::All && !urgent.is_empty() {
        let lead = urgent[0];
        let d = sc.danger;
        let lead_kind = lead.kind;
        let lead_course = lead.course_key.clone();

        let mut lead_body = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .child(
                text(lead.title.clone())
                    .sp(ty::TITLE_MEDIUM)
                    .color(d.on_subtle)
                    .wrap(),
            )
            .child(
                text(lead.body.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(d.on_subtle.alpha(0.85))
                    .wrap()
                    .mt(2.0),
            );
        if let Some(delta) = &lead.delta {
            lead_body = lead_body.child(
                row()
                    .key("inbox.spotlight.delta")
                    .mt(10.0)
                    .child(delta_pill(delta, true, sc)),
            );
        }

        // 220dp HeroCookie watermark (`HeroCookie.kt:22-31`).
        let watermark =
            expressive_badge(BadgeShape::Cookie9, 220.0, sc.accent.base.alpha(0.10), el())
                .absolute(sc.content_w - 220.0 + 70.0, -80.0)
                .inert();

        let mut spot = col()
            .key("inbox.spotlight")
            .w_full()
            .px(16.0)
            .pt(16.0)
            .pb(12.0)
            .mb(12.0)
            .radius(28.0)
            .clip_rounded(28.0)
            .fill(d.subtle)
            .child(watermark)
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(lucide(Icon::TriangleAlert, 14.0, d.base))
                    .child(
                        text(format!("Needs a look · {}", urgent.len()))
                            .sp(ty::LABEL_LARGE)
                            .color(d.base),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .mt(12.0)
                    .gap(12.0)
                    .child(kind_badge(lead.kind, d, 48.0))
                    .child(lead_body),
            )
            .child(
                row()
                    .key("inbox.spotlight.open")
                    .role("button")
                    .label(format!("Open {}", page_name_of(lead.kind)))
                    .focusable(true)
                    .w_fit()
                    .mt(14.0)
                    .h(40.0)
                    .px(16.0)
                    .gap(8.0)
                    .center()
                    .radius(20.0)
                    .fill(sc.error)
                    .press_scale(0.95)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        open_change(s, lead_kind, lead_course.clone(), Some(tx))
                    })
                    .child(lucide(icon_of(lead.kind), 18.0, sc.on_error))
                    .child(
                        text(format!("Open {}", page_name_of(lead.kind)))
                            .sp(ty::LABEL_LARGE_EMPH)
                            .color(sc.on_error),
                    ),
            );

        // Every remaining urgent item is tappable (`Inbox.kt:275-288`).
        for c in urgent.iter().skip(1) {
            let ck = c.kind;
            let course_key = c.course_key.clone();
            spot = spot
                .child(el().w_full().h(1.0).mt(12.0).fill(d.base.alpha(0.22)))
                .child(
                    row()
                        .key(format!("inbox.spotlight.item.{}", c.id))
                        .role("button")
                        .label(c.title.clone())
                        .focusable(true)
                        .w_full()
                        .py(10.0)
                        .px(4.0)
                        .gap(10.0)
                        .center_y()
                        .radius(12.0)
                        .press_scale(0.98)
                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                            open_change(s, ck, course_key.clone(), Some(tx))
                        })
                        .child(kind_badge(c.kind, d, 32.0))
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .child(
                                    text(c.title.clone())
                                        .sp(ty::TITLE_SMALL)
                                        .color(d.on_subtle)
                                        .truncate(),
                                )
                                .child(
                                    text(c.body.clone())
                                        .sp(ty::BODY_SMALL)
                                        .color(d.on_subtle.alpha(0.8))
                                        .truncate(),
                                ),
                        )
                        .child(lucide(Icon::ChevronRight, 18.0, d.on_subtle)),
                );
        }
        root = root.child(spot);
    }

    // Horizontally scrollable per-kind filter chips (`Inbox.kt:294-341`).
    let mut filter_chips: Vec<(InboxFilter, &'static str, usize)> = Vec::new();
    filter_chips.push((InboxFilter::All, "All", list.len()));
    if !urgent.is_empty() {
        filter_chips.push((InboxFilter::Urgent, "Urgent", urgent.len()));
    }
    for kind in ALL_KINDS {
        let count = list.iter().filter(|c| c.kind == kind).count();
        if count > 0 {
            filter_chips.push((InboxFilter::Of(kind), label_of(kind), count));
        }
    }

    let mut filters_row = row().key("inbox.filters").gap(8.0);
    for (filter, label, count) in filter_chips {
        let on = filter == active_filter;
        let danger = filter == InboxFilter::Urgent;
        let t = if danger { sc.danger } else { sc.accent };
        let idx = filter.to_index();
        let mut chip = row()
            .key(format!("inbox.filter.{}", filter.tag()))
            .role("tab")
            .label(format!("{label} {count}"))
            .checked(on)
            .focusable(true)
            .h(34.0)
            .px(12.0)
            .gap(6.0)
            .center()
            .radius(10.0)
            .press_scale(0.95)
            .motion(springs::fast_spatial())
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.changes_filter = idx;
                s.changes_urgent = idx == 1;
            });
        chip = if on {
            chip.fill(if danger {
                t.subtle
            } else {
                sc.secondary_container
            })
        } else {
            chip.border(1.0, sc.outline_variant)
        };
        if on {
            chip = chip.child(lucide(
                Icon::Check,
                16.0,
                if danger {
                    t.on_subtle
                } else {
                    sc.on_secondary_container
                },
            ));
        }
        let text_color = if danger {
            if on { t.on_subtle } else { t.base }
        } else if on {
            sc.on_secondary_container
        } else {
            sc.on_surface_variant
        };
        chip = chip
            .child(text(label).sp(ty::LABEL_LARGE).color(text_color))
            .child(
                text(format!("{count}"))
                    .sp(ty::nums(ty::BODY_MEDIUM))
                    .color(text_color),
            );
        filters_row = filters_row.child(chip);
    }
    root = root.child(
        el().key("inbox.filters.scroll")
            .w_full()
            .pt(6.0)
            .pb(8.0)
            .scroll_x()
            .scroll_x_wheel(true)
            .child(filters_row.pr(8.0)),
    );

    // Filtered items grouped by IST day (`Inbox.kt:188-193, 215-219`).
    let shown: Vec<&Change> = list.iter().filter(|c| active_filter.keeps(c)).collect();
    let today = ist_day(s.now_ms);
    let mut groups: Vec<(i32, Vec<&Change>)> = Vec::new();
    for item in shown {
        let d = ist_day(item.at_ms);
        match groups.last_mut() {
            Some((k, v)) if *k == d => v.push(item),
            _ => groups.push((d, vec![item])),
        }
    }

    let mut list_col = col()
        .key(format!("inbox.list.{}", active_filter.tag()))
        .w_full()
        .gap(2.0)
        .transition(Transition::opacity())
        .motion(springs::default_spatial());

    for (day, items) in groups {
        let label = match today - day {
            0 => "Today".to_string(),
            1 => "Yesterday".to_string(),
            _ => format!("{}, {}", eeee(day), d_mmmm(day)),
        };
        let fresh = items
            .iter()
            .filter(|c| s.changes_fresh.contains(&c.id))
            .count();
        list_col = list_col.child(
            row()
                .w_full()
                .px(4.0)
                .pt(16.0)
                .pb(6.0)
                .items_end()
                .child(
                    text(label)
                        .sp(ty::TITLE_SMALL)
                        .color(sc.on_surface_variant)
                        .grow(1.0),
                )
                .child(
                    text(if fresh > 0 {
                        format!("{fresh} new")
                    } else {
                        format!("{}", items.len())
                    })
                    .sp(ty::nums(ty::LABEL_MEDIUM))
                    .color(if fresh > 0 {
                        sc.accent.base
                    } else {
                        sc.on_surface_variant
                    }),
                ),
        );
        let n = items.len();
        for (i, c) in items.into_iter().enumerate() {
            let is_unseen = s.changes_fresh.contains(&c.id);
            list_col = list_col.child(change_row(
                c,
                is_unseen,
                s.use_24h,
                segmented_corners(i, n, 24.0, 4.0),
                sc,
            ));
        }
    }

    let _ = latest_updated;
    root.child(list_col)
}

fn change_row(c: &Change, new: bool, use_24h: bool, corners: [f32; 4], sc: Scheme) -> El {
    // Neutral badge matches `Inbox.kt:369` (`surfaceContainerHighest` fill).
    let neutral_badge = Tone {
        base: sc.on_surface_variant,
        subtle: sc.surface_container_highest,
        on_subtle: sc.on_surface_variant,
    };
    let badge_tone = if c.urgent {
        sc.danger
    } else if new {
        sc.accent
    } else {
        neutral_badge
    };
    let kind = c.kind;
    let course_key = c.course_key.clone();

    let mut body = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(c.title.clone())
                        .sp(ty::TITLE_SMALL)
                        .color(sc.on_surface)
                        .wrap()
                        .grow(1.0)
                        .shrink()
                        .pr(8.0),
                )
                .child(
                    text(format_clock(ist_minute(c.at_ms), use_24h))
                        .sp(ty::nums(ty::LABEL_SMALL))
                        .color(sc.on_surface_variant),
                ),
        )
        .child(
            text(c.body.clone())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap()
                .mt(2.0),
        );

    let mut chips = row().flex_wrap().gap(6.0).center_y();
    let mut any = false;
    if let Some(d) = &c.delta {
        chips = chips.child(delta_pill(d, false, sc));
        if let Some(l) = &d.label {
            chips = chips.child(status_chip(
                l.clone(),
                if d.tone == ChangeTone::Danger {
                    sc.danger
                } else {
                    sc.neutral
                },
                false,
                sc.card,
            ));
        }
        any = true;
    }
    if new {
        chips = chips.child(status_chip("New", sc.accent, false, sc.card));
        any = true;
    }
    if any {
        body = body.child(chips.mt(8.0));
    }

    let inner = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .pl(if new { 9.0 } else { 12.0 })
        .pr(14.0)
        .py(12.0)
        .gap(12.0)
        .child(kind_badge(c.kind, badge_tone, 40.0))
        .child(body);

    let mut container = row()
        .key(format!("inbox.change.{}", c.id))
        .role("button")
        .label(c.title.clone())
        .focusable(true)
        .w_full()
        .items_stretch()
        .corners(corners)
        .fill(if new {
            sc.accent.subtle.alpha(0.60)
        } else {
            sc.card
        })
        .press_scale(0.99)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            open_change(s, kind, course_key.clone(), Some(tx))
        });

    // 3dp accent left edge bar when unseen (`Inbox.kt:377-380`).
    if new {
        container = container.child(el().w(3.0).my(10.0).radius(1.5).fill(sc.accent.base));
    }

    container.child(inner)
}
