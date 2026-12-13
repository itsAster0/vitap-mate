//! Pixel-parity port of `features/attendance/` (`AttendanceScreen.kt`, `KindFilter.kt`,
//! `CourseCard.kt`, `Standing.kt`, `Outlook.kt`, `CourseDetail.kt`, `Insights.kt`,
//! `ClassCalendar.kt`, `ClassHistory.kt`, `Calculator.kt`, and `SkipDaySheet.kt`).

use std::collections::{BTreeMap, HashMap};

use crate::design::SpFont;
use rune::{Color, El, Phase, Shape, Transition, canvas, col, el, row, text};
use vmate_domain::policy::settings_rows::rows::SettingsPage;
use vtop_analytics::records::{
    AttendanceCourse, AttendanceDetail, AttendancePlan, AttendanceProjection, AttendedClass,
    ClassDay, ClassKind, ClassStatus, PlanDay, THRESHOLD, attendance_goal_split,
    project_attendance,
};

use crate::design::{
    ButtonKind, Choice, MONTHS, Scheme, Tone, WEEKDAYS, attendance_line, button, civil,
    connected_choice, d_mmm, divider, eee_d_mmm, empty_state, format_minutes, kind_chip,
    loading_indicator, mmmm_yyyy, problem_banner, problem_view, row_corners, section_card,
    segmented_corners, skeleton_list, springs, standing_badge, ty, updated_footer_live, weekday,
};
use crate::icons::{BadgeShape, Icon, lucide};
use crate::state::{AppState, AttendanceFilter, SubScreen};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Standing {
    NoClasses,
    Debarred,
    Below,
    Edge,
    Safe,
}

impl Standing {
    fn of(c: &AttendanceCourse, insights: bool) -> Self {
        if insights {
            if c.debarred {
                Self::Debarred
            } else if c.total == 0 {
                Self::NoClasses
            } else if !c.safe {
                Self::Below
            } else if c.can_skip == 0 {
                Self::Edge
            } else {
                Self::Safe
            }
        } else if c.debarred {
            Self::Debarred
        } else if c.total == 0 {
            Self::NoClasses
        } else {
            Self::Safe
        }
    }

    fn label(self) -> String {
        match self {
            Self::NoClasses => "No classes yet".into(),
            Self::Debarred => "Debarred".into(),
            Self::Below => format!("Below {THRESHOLD}%"),
            Self::Edge => "On the line".into(),
            Self::Safe => "Safe".into(),
        }
    }

    fn badge_shape(self) -> BadgeShape {
        match self {
            Self::NoClasses => BadgeShape::Circle,
            Self::Debarred | Self::Below => BadgeShape::Burst,
            Self::Edge => BadgeShape::Sunny,
            Self::Safe => BadgeShape::Cookie9,
        }
    }

    fn tone(self, insights: bool, sc: Scheme) -> Tone {
        if !insights {
            return match self {
                Self::Debarred => sc.danger,
                Self::NoClasses => sc.neutral,
                _ => sc.accent,
            };
        }
        match self {
            Self::NoClasses => sc.neutral,
            Self::Debarred | Self::Below => sc.danger,
            Self::Edge => sc.warning,
            Self::Safe => sc.success,
        }
    }
}

fn round_pct(percent: f64) -> i32 {
    percent.round() as i32
}

fn course_percent_label(c: &AttendanceCourse, insights: bool) -> String {
    if insights {
        if c.total == 0 {
            "–".into()
        } else {
            format!("{}%", round_pct(c.percent))
        }
    } else {
        c.reported_percent
            .map(|p| format!("{}%", round_pct(p)))
            .unwrap_or_else(|| "–".into())
    }
}

fn course_advice(c: &AttendanceCourse, show_skip: bool) -> Option<String> {
    if c.total == 0 || c.advice.trim().is_empty() {
        None
    } else if !c.safe || show_skip {
        Some(c.advice.clone())
    } else {
        None
    }
}

fn verbatim_debar(c: &AttendanceCourse) -> Option<String> {
    let trimmed = c.raw_debar_status.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn icon_status_chip(
    label: impl Into<String>,
    icon: Icon,
    tone: Tone,
    solid: bool,
    card_bg: Color,
) -> El {
    let fg = if solid { card_bg } else { tone.on_subtle };
    let bg = if solid { tone.base } else { tone.subtle };
    row()
        .px(10.0)
        .py(4.0)
        .radius(999.0)
        .fill(bg)
        .center_y()
        .gap(5.0)
        .child(lucide(icon, 13.0, fg))
        .child(text(label.into()).sp(ty::LABEL_MEDIUM_SEMI).color(fg))
}

fn status_look(status: Option<ClassStatus>, sc: Scheme) -> (&'static str, Tone, Icon) {
    match status {
        Some(ClassStatus::Present) => ("Present", sc.success, Icon::Check),
        Some(ClassStatus::OnDuty) => ("On duty", sc.accent, Icon::BadgeCheck),
        Some(ClassStatus::Absent) => ("Absent", sc.danger, Icon::X),
        Some(ClassStatus::Other) => ("Marked", sc.neutral, Icon::CircleDot),
        None => ("Not posted", sc.neutral, Icon::Clock),
    }
}

fn status_rank(status: Option<ClassStatus>) -> u8 {
    match status {
        Some(ClassStatus::Absent) => 4,
        Some(ClassStatus::OnDuty) => 3,
        Some(ClassStatus::Present) => 2,
        Some(ClassStatus::Other) => 1,
        None => 0,
    }
}

fn fmt_time(mins: i32, use_24h: bool) -> String {
    if use_24h {
        let h24 = (mins / 60).rem_euclid(24);
        let m = mins.rem_euclid(60);
        format!("{h24:02}:{m:02}")
    } else {
        format_minutes(mins)
    }
}

/// 14dp `AttendanceLine` (`ExpressivePack.kt` `DefaultProgressTrack`) with optional 75% threshold
/// tick and optional `from` baseline dot marker (used in `Hero` and `Calculator`).
#[allow(clippy::too_many_arguments)]
fn thick_attendance_line(
    key: impl Into<String>,
    percent: f64,
    from: Option<f64>,
    bar_color: Color,
    track_color: Color,
    halo_color: Color,
    sc: Scheme,
    show_threshold: bool,
) -> El {
    let k: String = key.into();
    let p = (percent as f32).clamp(0.0, 100.0);
    let rest = (100.0 - p).max(0.0);

    let mut track = row().w_full().h(14.0).radius(7.0).fill(track_color);
    if p > 0.0 {
        track = track.child(
            el().key("bar")
                .h(14.0)
                .grow(p)
                .shrink()
                .radius(7.0)
                .fill(bar_color)
                .motion(springs::slow_spatial()),
        );
    }
    if rest > 0.0 {
        track = track.child(el().h(14.0).grow(rest).shrink());
    }

    let mut wrapper = el().key(k).w_full().h(22.0).center_y().child(track);
    if show_threshold {
        let tick = row()
            .w_full()
            .h(22.0)
            .absolute(0.0, 0.0)
            .center_y()
            .child(el().grow(THRESHOLD as f32).shrink().h(1.0))
            .child(
                el().w(7.0)
                    .h(20.0)
                    .radius(3.5)
                    .fill(halo_color)
                    .center()
                    .child(el().w(3.0).h(18.0).radius(1.5).fill(sc.on_surface)),
            )
            .child(el().grow((100 - THRESHOLD) as f32).shrink().h(1.0));
        wrapper = wrapper.child(tick);
    }
    if let Some(orig) = from {
        let m = (orig as f32).clamp(0.0, 100.0);
        let after = (100.0 - m).max(0.0);
        let mut marker_row = row().w_full().h(22.0).absolute(0.0, 0.0).center_y();
        if m > 0.0 {
            marker_row = marker_row.child(el().grow(m).shrink().h(1.0));
        }
        marker_row = marker_row.child(
            el().key("from-marker")
                .size(12.0, 12.0)
                .radius(6.0)
                .fill(halo_color)
                .center()
                .child(el().size(8.0, 8.0).radius(4.0).fill(sc.on_surface)),
        );
        if after > 0.0 {
            marker_row = marker_row.child(el().grow(after).shrink().h(1.0));
        }
        wrapper = wrapper.child(marker_row);
    }
    wrapper
}

/// Compact pill matching `InsightsHint.kt` (`CircleShape`, `surfaceContainerHigh`).
fn insights_hint_pill(sc: Scheme) -> El {
    row().w_full().center().child(
        row()
            .key("att-insights-hint")
            .role("button")
            .label("Numbers & insights")
            .focusable(true)
            .max_w(sc.content_w)
            .pl(12.0)
            .pr(8.0)
            .py(8.0)
            .gap(6.0)
            .center_y()
            .radius(999.0)
            .fill(sc.surface_container_high)
            .press_scale(0.97)
            .on_press(|s: &mut AppState| s.push(SubScreen::Settings(SettingsPage::Insights)))
            .child(lucide(Icon::Sparkles, 16.0, sc.primary))
            .child(
                text("Turn on Insights in Settings for tips & calculators")
                    .sp(ty::LABEL_LARGE)
                    .color(sc.on_surface_variant)
                    .shrink()
                    .wrap(),
            )
            .child(lucide(Icon::ChevronRight, 16.0, sc.on_surface_variant)),
    )
}

pub fn view(s: &AppState, sc: Scheme) -> El {
    let mut root = col().key("attendance-screen").w_full().gap(12.0);
    let loading = s.page_loading.contains("attendance");
    let err = s.page_error.get("attendance");

    if loading && s.attendance.is_none() {
        return root.child(skeleton_list(sc, 4));
    }
    if let Some(msg) = err
        && s.attendance.is_none()
    {
        return root.child(problem_view(
            sc,
            "att-error",
            "Couldn't load attendance",
            msg.clone(),
            |s| s.refresh_current_page(),
        ));
    }

    let Some(att) = &s.attendance else {
        return root.child(
            empty_state(
                sc,
                "att-empty",
                Icon::ClipboardList,
                "No attendance yet",
                "Your courses will show up here once VTOP posts attendance.",
            )
            .child(
                button(
                    sc,
                    "att-empty.refresh",
                    "Refresh",
                    Some(Icon::RefreshCw),
                    ButtonKind::Tonal,
                )
                .mt(8.0)
                .on_press(|s: &mut AppState| s.refresh_current_page()),
            ),
        );
    };

    if let Some(msg) = err {
        root = root.child(problem_banner(sc, msg.clone(), |s| {
            s.refresh_current_page()
        }));
    }

    if att.courses.is_empty() {
        return root
            .child(
                empty_state(
                    sc,
                    "att-empty",
                    Icon::ClipboardList,
                    "No attendance yet",
                    "Your courses will show up here once VTOP posts attendance.",
                )
                .child(
                    button(
                        sc,
                        "att-empty.refresh",
                        "Refresh",
                        Some(Icon::RefreshCw),
                        ButtonKind::Tonal,
                    )
                    .mt(8.0)
                    .on_press(|s: &mut AppState| s.refresh_current_page()),
                ),
            )
            .child(updated_footer_live(
                sc,
                s.page_updated_ms.get("attendance").copied(),
                s.now_ms,
                s.page_loading.contains("attendance"),
            ));
    }

    let insights = s.settings.calculated_insights;
    let show_skip = s.settings.effective_skip_advice();
    let total_cnt = att.courses.len();
    let lab_cnt = att
        .courses
        .iter()
        .filter(|c| c.kind == ClassKind::Lab)
        .count();
    let theory_cnt = total_cnt.saturating_sub(lab_cnt);
    let has_both = lab_cnt > 0 && theory_cnt > 0;
    let show_skip_btn = insights && s.outlook.values().any(|p| !p.days.is_empty());

    let skip_day_btn = el()
        .key("att-skip-days")
        .role("button")
        .label("Skip days")
        .size(44.0, 44.0)
        .radius(22.0)
        .fill(sc.secondary_container)
        .center()
        .focusable(true)
        .press_scale(0.94)
        .on_press(|s: &mut AppState| {
            s.plan_days.clear();
            s.plan_skip = true;
            s.skip_sheet_open = true;
        })
        .child(lucide(Icon::CalendarMinus, 20.0, sc.on_secondary_container));

    // 1. Top controls: KindFilter (when both theory & lab exist) + Skip days (when insights on)
    if has_both || show_skip_btn {
        let mut controls = row().key("att-top-controls").w_full().gap(8.0).center_y();
        if has_both {
            let trailing_w = if show_skip_btn { 52.0 } else { 0.0 };
            controls = controls.child(kind_filter_bar(
                s.attendance_filter,
                total_cnt,
                theory_cnt,
                lab_cnt,
                (sc.content_w - trailing_w).max(180.0),
                sc,
            ));
        } else {
            controls = controls.child(el().grow(1.0).shrink());
        }
        if show_skip_btn {
            controls = controls.child(skip_day_btn);
        }
        root = root.child(controls);
    }

    // 2. Filtered course cards with horizontal swipe between All / Theory / Lab
    let active_filter = if has_both {
        s.attendance_filter
    } else {
        AttendanceFilter::All
    };
    let courses: Vec<&AttendanceCourse> = att
        .courses
        .iter()
        .filter(|c| match active_filter {
            AttendanceFilter::All => true,
            AttendanceFilter::Theory => c.kind != ClassKind::Lab,
            AttendanceFilter::Lab => c.kind == ClassKind::Lab,
        })
        .collect();

    let mut cards = col().key("att-course-list").w_full().gap(12.0);
    for c in courses {
        cards = cards.child(course_card(
            c,
            if insights {
                s.outlook.get(&c.key)
            } else {
                None
            },
            insights,
            show_skip,
            sc,
        ));
    }
    if has_both {
        let cur_idx = AttendanceFilter::ALL
            .iter()
            .position(|&f| f == active_filter)
            .unwrap_or(0);
        cards = cards
            .claims_drag_axis(true)
            .on_drag(move |st: &mut AppState, drag, tx| {
                if drag.phase != Phase::Up {
                    return;
                }
                if drag.dx.abs() > 52.0 && drag.dx.abs() > drag.dy.abs() * 1.25 {
                    let next = if drag.dx < 0.0 {
                        (cur_idx + 1).min(AttendanceFilter::ALL.len() - 1)
                    } else {
                        cur_idx.saturating_sub(1)
                    };
                    if next != cur_idx {
                        st.attendance_filter = AttendanceFilter::ALL[next];
                        if st.settings.haptics {
                            tx.haptic(rune::Haptic::Selection);
                        }
                    }
                }
            });
    }
    root = root.child(cards);

    if !insights {
        root = root.child(insights_hint_pill(sc));
    }

    root.child(updated_footer_live(
        sc,
        s.page_updated_ms.get("attendance").copied(),
        s.now_ms,
        s.page_loading.contains("attendance"),
    ))
}

fn kind_filter_bar(
    selected: AttendanceFilter,
    all_n: usize,
    theory_n: usize,
    lab_n: usize,
    width: f32,
    sc: Scheme,
) -> El {
    let counts = [all_n, theory_n, lab_n];
    let options = AttendanceFilter::ALL
        .iter()
        .enumerate()
        .map(|(i, k)| {
            Choice::new(
                k.label().to_lowercase(),
                format!("{} {}", k.label(), counts[i]),
                Some(k.icon()),
            )
        })
        .collect();
    let idx = AttendanceFilter::ALL
        .iter()
        .position(|k| *k == selected)
        .unwrap_or(0);
    connected_choice(
        sc,
        "attendance.filter",
        width,
        options,
        idx,
        true,
        |s: &mut AppState, i| {
            s.attendance_filter = AttendanceFilter::ALL[i];
        },
    )
}

fn course_card(
    c: &AttendanceCourse,
    plan: Option<&AttendancePlan>,
    insights: bool,
    show_skip: bool,
    sc: Scheme,
) -> El {
    let standing = Standing::of(c, insights);
    let shape = standing.badge_shape();
    let tone = standing.tone(insights, sc);
    let solid = standing == Standing::Debarred;
    let pct_label = course_percent_label(c, insights);
    let bar_percent = if insights {
        c.percent
    } else {
        c.reported_percent.unwrap_or(0.0)
    };
    let name = if c.name.trim().is_empty() {
        c.code.clone()
    } else {
        c.name.clone()
    };
    let attended = if insights {
        c.sessions_attended
    } else {
        c.attended
    };
    let held = if insights { c.sessions_held } else { c.total };
    let unposted = if insights {
        plan.map(|p| p.unposted).unwrap_or(c.sessions_unposted)
    } else {
        0
    };
    let semester_over = plan.is_some_and(|p| p.semester_over);
    let advice = if insights && !semester_over {
        course_advice(c, show_skip)
    } else {
        None
    };
    let debar_line = if insights {
        c.debar_line.clone()
    } else {
        verbatim_debar(c)
    };
    let key_clone = c.key.clone();

    // Header: 62x62 scalloped StandingBadge + 2-line title + KindChip + code
    let top_row = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(standing_badge(shape, pct_label, tone, solid, sc.card))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(4.0)
                .child(
                    text(name.clone())
                        .sp(ty::TITLE_MEDIUM_SEMI)
                        .color(sc.on_surface)
                        .wrap()
                        .max_lines(2),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(kind_chip(c.kind == ClassKind::Lab, false, sc))
                        .child(
                            text(c.code.clone())
                                .sp(ty::LABEL_MEDIUM)
                                .color(sc.on_surface_variant),
                        ),
                ),
        );

    // Progress line with optional 75% threshold tick (insights only)
    let bar = attendance_line(
        format!("line-{}", c.key),
        bar_percent,
        tone.base,
        sc,
        insights,
    )
    .mt(12.0)
    .mb(8.0);

    // Bottom row: count (+ unposted) + Debarred/Advice pill
    let count_row = if c.total == 0 {
        row().grow(1.0).shrink().center_y().child(
            text(if unposted > 0 {
                format!("{unposted} not posted")
            } else {
                "No classes yet".into()
            })
            .sp(ty::BODY_MEDIUM)
            .color(sc.on_surface_variant),
        )
    } else {
        let mut rest = String::new();
        if insights && c.kind == ClassKind::Lab {
            rest.push_str(" sessions");
        }
        if unposted > 0 {
            rest.push_str(&format!(" · {unposted} not posted"));
        }
        let mut r = row()
            .grow(1.0)
            .shrink()
            .center_y()
            .child(
                text(format!("{attended}"))
                    .sp(ty::nums(ty::BODY_MEDIUM_BOLD))
                    .color(sc.on_surface),
            )
            .child(
                text(format!("/{held}"))
                    .sp(ty::nums(ty::BODY_MEDIUM))
                    .color(sc.on_surface_variant),
            );
        if !rest.is_empty() {
            r = r.child(
                text(rest)
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .truncate(),
            );
        }
        r
    };

    let show_debarred_pill = c.debarred
        && (insights
            || !debar_line
                .as_deref()
                .is_some_and(|d| d.eq_ignore_ascii_case("Debarred")));
    let mut bottom_row = row().w_full().center_y().gap(8.0).child(count_row);
    if show_debarred_pill {
        bottom_row = bottom_row.child(
            row()
                .px(12.0)
                .py(6.0)
                .radius(999.0)
                .fill(tone.base)
                .center_y()
                .gap(5.0)
                .child(lucide(Icon::Ban, 14.0, sc.card))
                .child(text("Debarred").sp(ty::LABEL_LARGE_EMPH).color(sc.card)),
        );
    } else if let Some(adv) = advice {
        let pill_tone = if standing == Standing::Edge {
            sc.neutral
        } else {
            tone
        };
        bottom_row = bottom_row.child(
            row()
                .px(12.0)
                .py(6.0)
                .radius(999.0)
                .fill(pill_tone.subtle)
                .center_y()
                .child(
                    text(adv)
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(pill_tone.on_subtle),
                ),
        );
    }

    let mut card_el = section_card(sc, format!("att-{}", c.key))
        .corners([28.0; 4])
        .role("button")
        .label(name)
        .focusable(true)
        .press_scale(0.98)
        .motion(springs::default_spatial())
        .on_press(move |s: &mut AppState| s.open_course_sheet(key_clone.clone()))
        .child(top_row)
        .child(bar)
        .child(bottom_row);

    // Debar line comes before OutlookLine (matching CourseCard.kt:119-129)
    if let Some(debar) = debar_line {
        card_el = card_el.child(
            row()
                .w_full()
                .mt(12.0)
                .px(12.0)
                .py(9.0)
                .gap(8.0)
                .center_y()
                .radius(14.0)
                .fill(tone.subtle)
                .child(lucide(
                    if c.debarred { Icon::Ban } else { Icon::Info },
                    16.0,
                    tone.base,
                ))
                .child(
                    text(debar)
                        .sp(ty::LABEL_LARGE)
                        .color(tone.on_subtle)
                        .wrap()
                        .max_lines(2)
                        .grow(1.0)
                        .shrink(),
                ),
        );
    }

    if insights && let Some(p) = plan {
        card_el = card_el.child(outlook_line(c, p, show_skip, tone, sc).mt(12.0));
    }

    card_el
}

/// `Outlook.kt`'s `OutlookLine`: upcoming, to spare (or needed), and the best it can reach.
fn outlook_line(
    c: &AttendanceCourse,
    p: &AttendancePlan,
    show_skip: bool,
    tone: Tone,
    sc: Scheme,
) -> El {
    let left = p.upcoming + p.unposted;
    let until = p
        .until
        .as_ref()
        .map(|u| format!("left till {u}"))
        .unwrap_or_else(|| "left".into());
    let best = format!("{}%", p.best_percent.floor() as i32);
    let mut r = row()
        .key(format!("attendance.course.{}.outlook", c.key))
        .w_full()
        .gap(2.0);
    if left == 0 {
        let sentence = match &p.until {
            None => "No classes left this semester".to_string(),
            Some(u) => format!("No classes before {u}"),
        };
        return r.child(
            el().w_full()
                .py(10.0)
                .radius(16.0)
                .fill(sc.surface_container)
                .center()
                .child(
                    text(sentence)
                        .sp(ty::LABEL_LARGE)
                        .color(sc.on_surface_variant),
                ),
        );
    }
    let spare: Option<(Option<String>, String)> = if !show_skip {
        None
    } else {
        match p.must_attend {
            None => Some((None, format!("short of {THRESHOLD}%"))),
            Some(m) if !c.safe => Some((Some(format!("{m}")), "needed".into())),
            Some(_) => Some((Some(format!("{}", p.can_miss)), "to spare".into())),
        }
    };
    let n = if spare.is_some() { 3 } else { 2 };
    let cell = |grow: f32, i: usize, fill: Color| {
        col()
            .grow(grow)
            .shrink()
            .px(6.0)
            .py(8.0)
            .center()
            .corners(row_corners(i, n, 16.0, 6.0))
            .fill(fill)
    };
    let value = |t: String, c: Color| {
        text(t)
            .sp(ty::nums(ty::TITLE_SMALL_BOLD))
            .color(c)
            .truncate()
    };
    let key = |t: String| {
        text(t)
            .sp(ty::LABEL_SMALL)
            .color(sc.on_surface_variant)
            .truncate()
    };
    r = r.child(
        cell(1.35, 0, sc.surface_container)
            .child(value(format!("{}", p.upcoming), sc.on_surface))
            .child(key(until)),
    );
    if let Some((num, what)) = spare {
        r = r.child(match num {
            None => cell(1.0, 1, tone.subtle)
                .child(text(what).sp(ty::LABEL_LARGE_EMPH).color(tone.on_subtle)),
            Some(v) => cell(1.0, 1, sc.surface_container)
                .child(value(v, sc.on_surface))
                .child(key(what)),
        });
    }
    r.child(
        cell(1.0, n - 1, sc.surface_container)
            .child(value(best, sc.on_surface))
            .child(key("max".into())),
    )
}

/// Outlined/tinted chip for day marking.
fn day_mark_chip(
    sc: Scheme,
    key: String,
    label: String,
    tone: Option<Tone>,
    icon: Option<Icon>,
) -> El {
    let mut c = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .checked(tone.is_some())
        .focusable(true)
        .h(36.0)
        .px(11.0)
        .gap(5.0)
        .center()
        .radius(12.0)
        .press_scale(0.95);
    c = match tone {
        Some(t) => c.fill(t.subtle).border(1.2, t.base),
        None => c.border(1.0, sc.outline_variant),
    };
    let fg = tone.map(|t| t.on_subtle).unwrap_or(sc.on_surface_variant);
    if let Some(i) = icon {
        c = c.child(lucide(i, 15.0, tone.map(|t| t.base).unwrap_or(fg)));
    }
    c.child(
        text(label)
            .sp(if tone.is_some() {
                ty::LABEL_LARGE_EMPH
            } else {
                ty::LABEL_LARGE
            })
            .color(fg),
    )
}

/// `SkipDaySheet.kt`: mark days across both weeks (and beyond) to skip or attend and see
/// projected attendance impact per course.
pub fn skip_day_sheet(s: &AppState, sc: Scheme) -> El {
    let mut days: Vec<i32> = s
        .outlook
        .values()
        .flat_map(|p| p.days.iter().map(|d| d.day))
        .collect();
    for td in &s.days {
        if td.day > s.today && td.classes.iter().any(|c| c.state != ClassDay::Off) {
            days.push(td.day);
        }
    }
    days.sort_unstable();
    days.dedup();

    let has_marks = !s.plan_days.is_empty();
    let mut clear_btn = button(
        sc,
        "attendance.skip_day.clear",
        "Clear",
        None,
        ButtonKind::Ghost,
    );
    if has_marks {
        clear_btn = clear_btn.on_press(|s: &mut AppState| s.plan_days.clear());
    } else {
        clear_btn = clear_btn.opacity(0.4);
    }

    let mut root = col()
        .key("attendance.skip_day")
        .w_full()
        .gap(14.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text("Plan days")
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(sc.on_surface)
                        .grow(1.0),
                )
                .child(clear_btn),
        )
        .child(
            text("Tap days you plan to skip or attend to see how each course is affected.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
        );

    if days.is_empty() {
        return root.child(
            text("No classes left before the next exam.")
                .sp(ty::BODY_LARGE)
                .color(sc.on_surface_variant),
        );
    }

    let skip_header = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(connected_choice(
            sc,
            "attendance.skip_day.mark",
            (sc.content_w - 56.0).max(180.0),
            vec![
                Choice::new("skip", "Skip", Some(Icon::X)),
                Choice::new("attend", "Attend", Some(Icon::Check)),
            ],
            if s.plan_skip { 0 } else { 1 },
            false,
            |s: &mut AppState, i| s.plan_skip = i == 0,
        ))
        .child(
            el().key("attendance.skip_day.cal_toggle")
                .role("button")
                .label(if s.skip_calendar_mode {
                    "List view"
                } else {
                    "Calendar view"
                })
                .focusable(true)
                .size(40.0, 40.0)
                .radius(20.0)
                .fill(if s.skip_calendar_mode {
                    sc.primary_container
                } else {
                    sc.surface_container_high
                })
                .center()
                .press_scale(0.92)
                .on_press(|st: &mut AppState| st.skip_calendar_mode = !st.skip_calendar_mode)
                .child(lucide(
                    if s.skip_calendar_mode {
                        Icon::List
                    } else {
                        Icon::Calendar
                    },
                    18.0,
                    if s.skip_calendar_mode {
                        sc.on_primary_container
                    } else {
                        sc.on_surface_variant
                    },
                )),
        );
    root = root.child(skip_header);

    if s.skip_calendar_mode {
        let day_marks: BTreeMap<i32, (i8, i32)> = days
            .iter()
            .map(|&d| {
                let st = match s.plan_days.get(&d) {
                    Some(true) => -1,
                    Some(false) => 1,
                    None => 0,
                };
                (d, (st, 1))
            })
            .collect();
        root = root.child(plan_calendar_grid(
            "skip",
            &day_marks,
            s.skip_cal_month_offset,
            sc,
            |st, delta| st.skip_cal_month_offset = (st.skip_cal_month_offset + delta).clamp(0, 12),
            |st, d| {
                let mark = st.plan_skip;
                match st.plan_days.get(&d) {
                    Some(&m) if m == mark => {
                        st.plan_days.remove(&d);
                    }
                    _ => {
                        st.plan_days.insert(d, mark);
                    }
                }
            },
        ));
    } else {
        let first_day = days[0];
        let week1: Vec<i32> = days
            .iter()
            .copied()
            .filter(|&d| d < first_day + 7)
            .collect();
        let week2: Vec<i32> = days
            .iter()
            .copied()
            .filter(|&d| d >= first_day + 7 && d < first_day + 14)
            .collect();
        let later: Vec<i32> = days
            .iter()
            .copied()
            .filter(|&d| d >= first_day + 14)
            .collect();

        let render_chip = |d: i32| {
            let st = s.plan_days.get(&d).copied();
            let tone = st.map(|skip| if skip { sc.danger } else { sc.success });
            let icon = st.map(|skip| if skip { Icon::X } else { Icon::Check });
            day_mark_chip(
                sc,
                format!("attendance.skip_day.{d}"),
                eee_d_mmm(d),
                tone,
                icon,
            )
            .on_press(move |s: &mut AppState| {
                let mark = s.plan_skip;
                match s.plan_days.get(&d) {
                    Some(&m) if m == mark => {
                        s.plan_days.remove(&d);
                    }
                    _ => {
                        s.plan_days.insert(d, mark);
                    }
                }
            })
        };

        let render_chunked_section = |title: &str, list: &[i32]| -> El {
            let mut sec = col().w_full().gap(8.0).child(
                text(title.to_string())
                    .sp(ty::TITLE_SMALL)
                    .color(sc.on_surface),
            );
            for chunk in list.chunks(3) {
                let mut r = row().gap(8.0);
                for &d in chunk {
                    r = r.child(render_chip(d));
                }
                sec = sec.child(r);
            }
            sec
        };

        if !week1.is_empty() {
            root = root.child(render_chunked_section("Next 7 days", &week1));
        }
        if !week2.is_empty() {
            root = root.child(render_chunked_section("Following week", &week2));
        }
        if !later.is_empty() {
            let mut hrow = row().gap(8.0);
            for &d in &later {
                hrow = hrow.child(render_chip(d));
            }
            root = root.child(
                col()
                    .w_full()
                    .gap(8.0)
                    .child(
                        text(format!("Later ({} days)", later.len()))
                            .sp(ty::TITLE_SMALL)
                            .color(sc.on_surface),
                    )
                    .child(el().w_full().scroll_x().child(hrow)),
            );
        }
    }

    if s.plan_days.is_empty() {
        return root.child(
            text("Tap a day above.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant),
        );
    }

    let Some(att) = &s.attendance else {
        return root;
    };

    // Count classes per course on each marked day using outlook first, falling back to `s.days`.
    let mut hit: Vec<(&AttendanceCourse, i32, i32, i32, AttendanceProjection)> = att
        .courses
        .iter()
        .filter_map(|c| {
            let plan = s.outlook.get(&c.key);
            let mut skip = 0i32;
            let mut attend = 0i32;
            for (&day, &is_skip) in &s.plan_days {
                let classes_on_day = plan
                    .and_then(|p| p.days.iter().find(|pd| pd.day == day).map(|pd| pd.classes))
                    .unwrap_or_else(|| {
                        s.day(day)
                            .map(|td| {
                                td.classes
                                    .iter()
                                    .filter(|dc| {
                                        dc.state != ClassDay::Off
                                            && dc.slot.code == c.code
                                            && dc.slot.kind == c.kind
                                    })
                                    .count() as i32
                            })
                            .unwrap_or(0)
                    });
                if classes_on_day > 0 {
                    if is_skip {
                        skip += classes_on_day;
                    } else {
                        attend += classes_on_day;
                    }
                }
            }
            let unposted = plan.map(|p| p.unposted).unwrap_or(c.sessions_unposted);
            (skip + attend > 0).then(|| {
                (
                    c,
                    attend,
                    skip,
                    unposted,
                    project_attendance(c.clone(), attend, skip, 0),
                )
            })
        })
        .collect();
    hit.sort_by(|a, b| a.4.percent.total_cmp(&b.4.percent));

    let skipped_days = s.plan_days.values().filter(|&&v| v).count();
    let attended_days = s.plan_days.values().filter(|&&v| !v).count();
    let at_risk = hit.iter().filter(|(_, _, _, _, pr)| !pr.safe).count();
    let summary_tone = if at_risk > 0 { sc.danger } else { sc.success };
    let mut plan_summary_parts = Vec::new();
    if skipped_days > 0 {
        plan_summary_parts.push(format!(
            "Skipping {skipped_days} {}",
            if skipped_days == 1 { "day" } else { "days" }
        ));
    }
    if attended_days > 0 {
        plan_summary_parts.push(format!(
            "Attending {attended_days} {}",
            if attended_days == 1 { "day" } else { "days" }
        ));
    }
    let impact_text = if hit.is_empty() {
        "No scheduled classes on the selected days.".to_string()
    } else if at_risk > 0 {
        format!(
            "{at_risk} of {} affected {} below {THRESHOLD}%",
            hit.len(),
            if hit.len() == 1 {
                "course falls"
            } else {
                "courses fall"
            }
        )
    } else {
        format!(
            "All {} affected {} stay at or above {THRESHOLD}%",
            hit.len(),
            if hit.len() == 1 { "course" } else { "courses" }
        )
    };
    root = root.child(
        row()
            .key("attendance.skip_day.summary")
            .w_full()
            .px(14.0)
            .py(11.0)
            .gap(10.0)
            .center_y()
            .radius(16.0)
            .fill(summary_tone.subtle)
            .child(lucide(
                if at_risk > 0 {
                    Icon::TriangleAlert
                } else {
                    Icon::CircleCheck
                },
                18.0,
                summary_tone.base,
            ))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(1.0)
                    .child(
                        text(plan_summary_parts.join(" · "))
                            .sp(ty::LABEL_LARGE_EMPH)
                            .color(summary_tone.on_subtle),
                    )
                    .child(
                        text(impact_text)
                            .sp(ty::BODY_SMALL)
                            .color(summary_tone.on_subtle.alpha(0.9))
                            .wrap(),
                    ),
            ),
    );

    let behind = hit.iter().filter(|(_, _, _, u, _)| *u > 0).count();
    if behind > 0 {
        root = root.child(
            row()
                .key("attendance.skip_day.unposted")
                .w_full()
                .padding(12.0)
                .gap(8.0)
                .radius(14.0)
                .fill(sc.warning.subtle)
                .child(lucide(Icon::Info, 16.0, sc.warning.base))
                .child(
                    text(format!(
                        "{} classes VTOP hasn't posted yet. They aren't counted here, so these numbers can change once they're posted.",
                        if behind == 1 {
                            "1 course has".into()
                        } else {
                            format!("{behind} courses have")
                        }
                    ))
                    .sp(ty::BODY_SMALL)
                    .color(sc.warning.on_subtle)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
                ),
        );
    }

    let others = att.courses.len().saturating_sub(hit.len());
    let mut list = col().w_full().gap(12.0);
    for (c, attend, skip, unposted, pr) in &hit {
        let tone = if pr.safe { sc.success } else { sc.danger };
        let unit = |n: i32| {
            if c.kind == ClassKind::Lab {
                if n == 1 { " lab" } else { " labs" }
            } else if n == 1 {
                " class"
            } else {
                " classes"
            }
        };
        let mut parts = vec![if c.kind == ClassKind::Lab {
            "Lab".to_string()
        } else {
            "Theory".to_string()
        }];
        if *attend > 0 {
            parts.push(format!("attend {attend}{}", unit(*attend)));
        }
        if *skip > 0 {
            parts.push(format!("miss {skip}{}", unit(*skip)));
        }
        if *unposted > 0 {
            parts.push(format!("{unposted} not posted"));
        }
        list = list.child(
            row()
                .key(format!("attendance.skip_day.course.{}", c.key))
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .child(
                            text(if c.name.trim().is_empty() {
                                c.code.clone()
                            } else {
                                c.name.clone()
                            })
                            .sp(ty::TITLE_SMALL)
                            .color(sc.on_surface)
                            .truncate(),
                        )
                        .child(
                            text(parts.join(" · "))
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant),
                        ),
                )
                .child(
                    text(format!("{}% → ", pr.base_label))
                        .sp(ty::LABEL_LARGE)
                        .color(sc.on_surface_variant),
                )
                .child(
                    el().px(8.0).py(2.0).radius(8.0).fill(tone.subtle).child(
                        text(format!("{}%", pr.label))
                            .sp(ty::LABEL_LARGE_EMPH)
                            .color(tone.on_subtle),
                    ),
                ),
        );
    }
    root = root.child(list);

    if others > 0 {
        root = root.child(
            text(format!(
                "{others} other {} no class on those days",
                if others == 1 {
                    "course has"
                } else {
                    "courses have"
                }
            ))
            .sp(ty::BODY_SMALL)
            .color(sc.on_surface_variant),
        );
    }
    root
}

/// `CourseDetail.kt` in its sheet: Overview (hero, loading/error, insights, calendar,
/// class history) and Calculator (horizon toggle, day marking, steppers, Try it).
pub fn course_sheet(s: &AppState, c: &AttendanceCourse, sc: Scheme) -> El {
    let insights = s.settings.calculated_insights;
    let show_skip = s.settings.effective_skip_advice();
    let title = if c.name.trim().is_empty() {
        c.code.clone()
    } else {
        c.name.clone()
    };
    let key_for_refresh = c.key.clone();
    let busy = s.att_details_loading;

    let mut refresh_btn = el()
        .key("course-sheet-refresh")
        .role("button")
        .label("Refresh")
        .size(36.0, 36.0)
        .radius(18.0)
        .center()
        .child(if busy {
            loading_indicator(22.0, sc.accent.base)
        } else {
            lucide(Icon::RefreshCw, 19.0, sc.on_surface_variant)
        });
    if !busy {
        refresh_btn =
            refresh_btn
                .focusable(true)
                .press_scale(0.92)
                .on_press(move |st: &mut AppState| {
                    st.fetch_attendance_detail_now(key_for_refresh.clone());
                });
    }

    let mut root = col().key("attendance.detail").w_full().gap(12.0).child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                text(title)
                    .sp(ty::TITLE_MEDIUM_EMPH)
                    .color(sc.on_surface)
                    .wrap()
                    .max_lines(2)
                    .grow(1.0)
                    .shrink(),
            )
            .child(refresh_btn),
    );

    if insights {
        root = root.child(connected_choice(
            sc,
            "attendance.detail.tab",
            (sc.content_w - 4.0).max(220.0),
            vec![
                Choice::new("overview", "Overview", Some(Icon::List)),
                Choice::new("calculator", "Calculator", Some(Icon::Calculator)),
            ],
            s.course_tab.min(1),
            false,
            |s: &mut AppState, i| s.course_tab = i,
        ));
    }

    let detail = s.attendance_details.get(&c.key);
    let mut tab_body = if !insights || s.course_tab == 0 {
        let mut overview = col()
            .key(format!("att-sheet-overview-{}", c.key))
            .w_full()
            .gap(12.0)
            .transition(Transition::opacity())
            .motion(springs::fast_spatial());
        let semester_over = detail.is_some_and(|d| d.plans.iter().any(|p| p.semester_over))
            || s.outlook.get(&c.key).is_some_and(|p| p.semester_over);
        overview = overview.child(hero(c, insights, show_skip, semester_over, sc));

        if !insights {
            overview = overview.child(insights_hint_pill(sc));
        }

        if busy && detail.is_some() {
            overview = overview.child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(8.0)
                    .center_y()
                    .radius(14.0)
                    .fill(sc.surface_container_low)
                    .child(loading_indicator(16.0, sc.accent.base))
                    .child(
                        text("Refreshing class history…")
                            .sp(ty::BODY_SMALL)
                            .color(sc.on_surface_variant),
                    ),
            );
        }

        if let Some(err) = &s.att_details_error {
            let key_retry = c.key.clone();
            if detail.is_some() {
                overview = overview.child(problem_banner(sc, err.clone(), move |st| {
                    st.fetch_attendance_detail_now(key_retry.clone());
                }));
            } else {
                overview = overview.child(
                    section_card(sc, "attendance.detail.error")
                        .gap(10.0)
                        .child(
                            row()
                                .gap(10.0)
                                .center_y()
                                .child(lucide(Icon::TriangleAlert, 20.0, sc.warning.base))
                                .child(
                                    text("Couldn't load class history")
                                        .sp(ty::TITLE_SMALL_EMPH)
                                        .color(sc.on_surface),
                                ),
                        )
                        .child(
                            text(err.clone())
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        )
                        .child(
                            row().justify_end().child(
                                button(
                                    sc,
                                    "attendance.detail.retry",
                                    "Try again",
                                    Some(Icon::RefreshCw),
                                    ButtonKind::Tonal,
                                )
                                .on_press(
                                    move |st: &mut AppState| {
                                        st.fetch_attendance_detail_now(key_retry.clone());
                                    },
                                ),
                            ),
                        ),
                );
            }
        }

        if let Some(d) = detail {
            if insights && d.classes.iter().any(|cl| cl.status.is_some()) {
                overview = overview.child(insights_card(d, sc));
            }
            if !d.classes.is_empty() {
                overview = overview.child(class_calendar(s, d, insights, sc));
            }
            overview = overview.child(class_history(d, insights, s.use_24h, sc));
            let det_updated = (d.updated_at > 0)
                .then_some(d.updated_at * 1000)
                .or_else(|| s.page_updated_ms.get("attendance").copied());
            overview = overview.child(updated_footer_live(sc, det_updated, s.now_ms, busy));
        } else if busy {
            overview = overview.child(skeleton_list(sc, 2));
        }
        overview
    } else {
        col()
            .key(format!("att-sheet-calc-{}", c.key))
            .w_full()
            .gap(12.0)
            .transition(Transition::opacity())
            .motion(springs::fast_spatial())
            .child(calculator(s, c, sc))
    };

    if insights {
        let cur_tab = s.course_tab.min(1);
        tab_body = tab_body
            .claims_drag_axis(true)
            .on_drag(move |st: &mut AppState, drag, tx| {
                if drag.phase != Phase::Up {
                    return;
                }
                if drag.dx.abs() > 56.0 && drag.dx.abs() > drag.dy.abs() * 1.3 {
                    let next = if drag.dx < 0.0 { 1 } else { 0 };
                    if next != cur_tab {
                        st.course_tab = next;
                        if st.settings.haptics {
                            tx.haptic(rune::Haptic::Selection);
                        }
                    }
                }
            });
    }

    root.child(tab_body)
}

/// `ClassCalendar.kt`: month grid opening on latest month, bounded prev/next nav,
/// worst-status ranking + multi-class pips, tally with absent count, and legend row.
fn class_calendar(s: &AppState, d: &AttendanceDetail, show_tally: bool, sc: Scheme) -> El {
    let mut by_day: HashMap<i32, Vec<Option<ClassStatus>>> = HashMap::new();
    let mut month_set: Vec<(i64, usize)> = Vec::new();
    for cl in &d.classes {
        by_day.entry(cl.day).or_default().push(cl.status);
        let (y, m, _) = civil(cl.day);
        if !month_set.contains(&(y, m)) {
            month_set.push((y, m));
        }
    }
    for statuses in by_day.values_mut() {
        statuses.sort_by_key(|st| std::cmp::Reverse(status_rank(*st)));
    }
    month_set.sort_unstable();
    if month_set.is_empty() {
        return el();
    }

    // Default to the latest month that has classes (`ClassCalendar.kt:39`).
    let active_idx = s
        .course_cal_month
        .and_then(|ym| month_set.iter().position(|&m| m == ym))
        .unwrap_or(month_set.len() - 1);
    let (year, month) = month_set[active_idx];
    let can_prev = active_idx > 0;
    let can_next = active_idx + 1 < month_set.len();

    // Compute epoch day of the 1st of `(year, month)`.
    let sample_day = d
        .classes
        .iter()
        .find(|cl| {
            let (cy, cm, _) = civil(cl.day);
            cy == year && cm == month
        })
        .map(|cl| cl.day)
        .unwrap_or(s.today);
    let (_, _, dom) = civil(sample_day);
    let first_day = sample_day - (dom as i32 - 1);
    let lead = weekday(first_day); // 0=Mon..6=Sun
    let days_in = (1..=31)
        .take_while(|k| civil(first_day + k - 1).1 == month)
        .count() as i32;

    let mut month_classes = 0usize;
    let mut month_absent = 0usize;
    for (&day, statuses) in &by_day {
        let (ly, lm, _) = civil(day);
        if ly == year && lm == month {
            month_classes += statuses.len();
            month_absent += statuses
                .iter()
                .filter(|&&st| st == Some(ClassStatus::Absent))
                .count();
        }
    }

    let nav_btn =
        |key: &'static str, icon: Icon, enabled: bool, target: (i64, usize), corners: [f32; 4]| {
            let mut b = el()
                .key(key)
                .role("button")
                .label(if icon == Icon::ChevronLeft {
                    "Previous month"
                } else {
                    "Next month"
                })
                .size(44.0, 40.0)
                .corners(corners)
                .fill(sc.surface_container_highest)
                .center()
                .child(lucide(icon, 18.0, sc.on_surface));
            if enabled {
                b = b
                    .focusable(true)
                    .press_scale(0.92)
                    .on_press(move |s: &mut AppState| s.course_cal_month = Some(target));
            } else {
                b = b.opacity(0.35);
            }
            b
        };

    let mut grid = col().w_full().gap(4.0);
    let mut dow = row().w_full();
    for (ci, w) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
        let alpha = if ci >= 5 { 0.45 } else { 1.0 };
        dow = dow.child(
            el().grow(1.0).shrink().h(24.0).center().child(
                text(*w)
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.on_surface_variant.alpha(alpha)),
            ),
        );
    }
    grid = grid.child(dow);

    let total_cells = ((lead as i32 + days_in + 6) / 7) * 7;
    for wk in 0..(total_cells / 7) {
        let mut r = row().w_full().gap(4.0);
        for c_idx in 0..7 {
            let slot = wk * 7 + c_idx;
            let idx = slot - lead as i32;
            if idx < 0 || idx >= days_in {
                r = r.child(el().grow(1.0).shrink().h(42.0));
                continue;
            }
            let day = first_day + idx;
            let is_today = day == s.today;
            let statuses = by_day.get(&day);
            let tone = statuses
                .and_then(|v| v.first())
                .map(|&st| status_look(st, sc).1);
            let multi = statuses.filter(|v| v.len() > 1);
            let weekend = c_idx >= 5;
            let fg = match tone {
                Some(t) => t.on_subtle,
                None if is_today => sc.primary,
                None => sc
                    .on_surface_variant
                    .alpha(if weekend { 0.45 } else { 0.75 }),
            };
            let mut cell = col()
                .grow(1.0)
                .shrink()
                .h(42.0)
                .radius(21.0)
                .center()
                .gap(2.0);
            if let Some(t) = tone {
                cell = cell.fill(t.subtle);
            }
            if is_today {
                cell = cell.border(2.0, sc.primary);
            }
            cell = cell.child(
                text(format!("{}", idx + 1))
                    .sp(if tone.is_some() || is_today {
                        ty::LABEL_LARGE_EMPH
                    } else {
                        ty::LABEL_LARGE
                    })
                    .color(fg),
            );
            if let Some(list) = multi {
                let mut pips = row().gap(3.0).center();
                for &st in list.iter().take(4) {
                    let (_, pt, _) = status_look(st, sc);
                    pips = pips.child(el().size(6.0, 3.0).radius(1.5).fill(pt.base));
                }
                cell = cell.child(pips);
            }
            r = r.child(cell);
        }
        grid = grid.child(r);
    }

    let m_name = MONTHS
        .get(month.saturating_sub(1))
        .copied()
        .unwrap_or("Month");
    let mut header_left = col().gap(2.0).child(
        text(format!("{m_name} {year}"))
            .sp(ty::TITLE_MEDIUM_EMPH)
            .color(sc.on_surface),
    );
    if show_tally {
        let mut tally = row()
            .gap(4.0)
            .center_y()
            .child(
                text(format!("{month_classes}"))
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.on_surface_variant),
            )
            .child(
                text(if month_classes == 1 {
                    "class"
                } else {
                    "classes"
                })
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant),
            );
        if month_absent > 0 {
            tally = tally
                .child(text("·").sp(ty::BODY_SMALL).color(sc.on_surface_variant))
                .child(
                    text(format!("{month_absent} absent"))
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.danger.base),
                );
        }
        header_left = header_left.child(tally);
    }

    let prev_target = if can_prev {
        month_set[active_idx - 1]
    } else {
        (year, month)
    };
    let next_target = if can_next {
        month_set[active_idx + 1]
    } else {
        (year, month)
    };

    let mut legend = row().w_full().gap(10.0).center_y().pt(4.0);
    for st in [
        Some(ClassStatus::Present),
        Some(ClassStatus::OnDuty),
        Some(ClassStatus::Absent),
        None,
    ] {
        let (lbl, t, _) = status_look(st, sc);
        legend = legend.child(
            row()
                .gap(5.0)
                .center_y()
                .child(el().size(9.0, 9.0).radius(4.5).fill(t.base))
                .child(text(lbl).sp(ty::LABEL_SMALL).color(sc.on_surface_variant)),
        );
    }

    section_card(sc, "attendance.detail.calendar")
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(header_left)
                .child(
                    row()
                        .gap(2.0)
                        .child(nav_btn(
                            "att.cal.prev",
                            Icon::ChevronLeft,
                            can_prev,
                            prev_target,
                            [20.0, 8.0, 8.0, 20.0],
                        ))
                        .child(nav_btn(
                            "att.cal.next",
                            Icon::ChevronRight,
                            can_next,
                            next_target,
                            [8.0, 20.0, 20.0, 8.0],
                        )),
                ),
        )
        .child(grid)
        .child(legend)
}

fn hero(
    c: &AttendanceCourse,
    insights: bool,
    show_skip: bool,
    semester_over: bool,
    sc: Scheme,
) -> El {
    let standing = Standing::of(c, insights);
    let tone = standing.tone(insights, sc);
    let ink = tone.on_subtle;
    let pct_str = course_percent_label(c, insights);
    let has_pct = if insights {
        c.total > 0
    } else {
        c.reported_percent.is_some()
    };
    let bar_pct = if insights {
        c.percent
    } else {
        c.reported_percent.unwrap_or(0.0)
    };

    let stats: Vec<(String, &'static str)> = if insights {
        let held = c.sessions_held;
        vec![
            (format!("{}", c.sessions_attended), "Attended"),
            (format!("{}", (held - c.sessions_attended).max(0)), "Missed"),
            (
                format!("{held}"),
                if c.kind == ClassKind::Lab {
                    "Sessions"
                } else {
                    "Classes"
                },
            ),
        ]
    } else {
        vec![
            (format!("{}", c.attended), "Attended"),
            (format!("{}", c.total), "Total"),
        ]
    };
    let stat_count = stats.len();
    let mut stat_row = row().key("attendance.detail.stats").w_full().gap(2.0);
    for (i, (v, l)) in stats.into_iter().enumerate() {
        stat_row = stat_row.child(
            col()
                .grow(1.0)
                .shrink()
                .px(12.0)
                .py(10.0)
                .corners(row_corners(i, stat_count, 22.0, 8.0))
                .fill(sc.card)
                .child(text(v).sp(ty::HEADLINE_MEDIUM_EMPH).color(sc.on_surface))
                .child(text(l).sp(ty::LABEL_MEDIUM).color(sc.on_surface_variant)),
        );
    }

    let mut right = col()
        .grow(1.0)
        .shrink()
        .pl(12.0)
        .pb(8.0)
        .items_end()
        .gap(2.0);
    if insights {
        let line = c.debar_line.clone().or_else(|| {
            if semester_over {
                None
            } else {
                course_advice(c, show_skip)
            }
        });
        if let Some(l) = line {
            right = right.child(text(l).sp(ty::TITLE_SMALL_EMPH).color(ink).wrap());
        }
        right = right.child(
            text(standing.label())
                .sp(ty::LABEL_MEDIUM)
                .color(ink.alpha(0.8)),
        );
    } else if let Some(debar) = verbatim_debar(c) {
        right = right.child(text(debar).sp(ty::TITLE_SMALL_EMPH).color(ink).wrap());
    }

    let sub_parts: Vec<&str> = [c.code.as_str(), c.faculty.as_str()]
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let mut top = col()
        .w_full()
        .px(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    text(sub_parts.join(" · "))
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(ink.alpha(0.85))
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                )
                .child(kind_chip(c.kind == ClassKind::Lab, false, sc).fill(sc.card)),
        )
        .child(
            row()
                .w_full()
                .mt(6.0)
                .items_end()
                .child(
                    text(pct_str.trim_end_matches('%').to_string())
                        .sp(ty::HERO_PERCENT)
                        .color(ink),
                )
                .child(
                    text(if has_pct { "%" } else { "" })
                        .sp(ty::HERO_PERCENT_SIGN)
                        .color(ink)
                        .pb(10.0),
                )
                .child(right),
        )
        .child(
            thick_attendance_line(
                "detail-line",
                bar_pct,
                None,
                tone.base,
                ink.alpha(0.14),
                tone.subtle,
                sc,
                insights,
            )
            .mt(18.0),
        );

    if insights {
        top = top.child(
            row()
                .w_full()
                .pt(2.0)
                .pb(14.0)
                .child(el().grow(THRESHOLD as f32).shrink())
                .child(
                    text(format!("{THRESHOLD}%"))
                        .sp(ty::LABEL_SMALL)
                        .color(ink.alpha(0.75)),
                )
                .child(el().grow((100 - THRESHOLD) as f32).shrink()),
        );
    } else {
        top = top.child(el().h(14.0));
    }

    col()
        .key("attendance.detail.hero")
        .w_full()
        .px(6.0)
        .pt(18.0)
        .pb(12.0)
        .radius(28.0)
        .fill(tone.subtle)
        .child(top)
        .child(stat_row)
}

/// `Insights.kt`: 18dp connected present/OD/absent bar, colored counts, divider, and streak note.
fn insights_card(d: &AttendanceDetail, sc: Scheme) -> El {
    let parts: Vec<(i32, Color)> = [
        (d.present, sc.success.base),
        (d.on_duty, sc.accent.base),
        (d.absent, sc.danger.base),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .collect();
    let total = parts.iter().map(|(n, _)| *n).sum::<i32>().max(1) as f32;
    let mut bar = row().w_full().h(18.0).gap(3.0);
    for (i, &(n, color)) in parts.iter().enumerate() {
        bar = bar.child(
            el().h(18.0)
                .grow(n as f32 / total * 1000.0)
                .shrink()
                .corners(row_corners(i, parts.len(), 9.0, 4.0))
                .fill(color),
        );
    }

    let count_item = |n: i32, lbl: &str, tone: Tone| {
        row()
            .gap(4.0)
            .center_y()
            .child(
                text(format!("{n}"))
                    .sp(ty::LABEL_LARGE_EMPH)
                    .color(tone.on_subtle),
            )
            .child(
                text(lbl.to_string())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant),
            )
    };

    let last_part = match d.last_missed {
        Some(day) => format!("last missed {}", d_mmm(day)),
        None => "never missed".into(),
    };
    let streak_row = if d.streak >= 3 {
        row()
            .gap(4.0)
            .center_y()
            .child(lucide(Icon::Flame, 16.0, sc.success.base))
            .child(
                text(format!("{} in a row", d.streak))
                    .sp(ty::LABEL_LARGE_EMPH)
                    .color(sc.on_surface)
                    .ml(4.0),
            )
            .child(
                text(format!("· {last_part}"))
                    .sp(ty::BODY_SMALL)
                    .color(sc.on_surface_variant),
            )
    } else {
        let cap = match d.last_missed {
            Some(day) => format!("Last missed {}", d_mmm(day)),
            None => "Never missed".into(),
        };
        row()
            .gap(8.0)
            .center_y()
            .child(lucide(Icon::Flame, 16.0, sc.success.base))
            .child(text(cap).sp(ty::BODY_SMALL).color(sc.on_surface_variant))
    };

    section_card(sc, "attendance.detail.insights")
        .gap(12.0)
        .child(bar)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(count_item(d.present, "present", sc.success))
                        .child(text("·").sp(ty::BODY_MEDIUM).color(sc.on_surface_variant))
                        .child(count_item(d.on_duty, "on duty", sc.accent)),
                )
                .child(count_item(d.absent, "absent", sc.danger)),
        )
        .child(divider(sc))
        .child(streak_row)
}

/// `ClassHistory.kt`: all months, date tile tinted only for Absent/OD, full time range,
/// icon status chips, and "None posted yet" empty card.
fn class_history(d: &AttendanceDetail, show_counts: bool, use_24h: bool, sc: Scheme) -> El {
    if d.classes.is_empty() {
        return section_card(sc, "attendance.detail.history")
            .gap(6.0)
            .child(
                text("Classes")
                    .sp(ty::TITLE_MEDIUM_EMPH)
                    .color(sc.on_surface),
            )
            .child(
                text("None posted yet")
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant),
            );
    }

    let mut root = col().key("attendance.detail.history").w_full().gap(8.0);
    let mut months: Vec<(String, Vec<&AttendedClass>)> = Vec::new();
    for c in &d.classes {
        let m = mmmm_yyyy(c.day);
        match months.last_mut() {
            Some((k, v)) if *k == m => v.push(c),
            _ => months.push((m, vec![c])),
        }
    }
    for (m, classes) in &months {
        let present = classes
            .iter()
            .filter(|c| matches!(c.status, Some(ClassStatus::Present | ClassStatus::OnDuty)))
            .count();
        let posted = classes
            .iter()
            .filter(|c| c.status.is_some() && c.status != Some(ClassStatus::Other))
            .count();
        let mut month_hdr = row()
            .w_full()
            .px(8.0)
            .pt(4.0)
            .pb(4.0)
            .justify_between()
            .center_y()
            .child(
                text(m.clone())
                    .sp(ty::TITLE_MEDIUM_EMPH)
                    .color(sc.on_surface),
            );
        if show_counts {
            month_hdr = month_hdr.child(
                text(format!("{present}/{posted}"))
                    .sp(ty::nums(ty::LABEL_LARGE_EMPH))
                    .color(sc.on_surface_variant),
            );
        }
        root = root.child(month_hdr);
        let n = classes.len();
        let mut group = col().w_full().gap(2.0);
        for (i, c) in classes.iter().enumerate() {
            let (label, t, icon) = status_look(c.status, sc);
            let tint = matches!(c.status, Some(ClassStatus::Absent | ClassStatus::OnDuty));
            let tile_bg = if tint { t.subtle } else { sc.surface_container };
            let tile_fg = if tint { t.on_subtle } else { sc.on_surface };
            let (_, _, dn) = civil(c.day);
            let time_str = c.start.map(|st| match c.end {
                Some(en) => format!("{}–{}", fmt_time(st, use_24h), fmt_time(en, use_24h)),
                None => fmt_time(st, use_24h),
            });
            let line = [
                (!c.slot.trim().is_empty()).then(|| c.slot.clone()),
                time_str,
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            let mut info = col().grow(1.0).shrink().gap(1.0).child(
                text(line)
                    .sp(ty::nums(ty::LABEL_LARGE_EMPH))
                    .color(sc.on_surface)
                    .truncate(),
            );
            if !c.remark.trim().is_empty() {
                info = info.child(
                    text(c.remark.clone())
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .truncate(),
                );
            }
            group = group.child(
                row()
                    .key(format!("hist-{}-{i}", c.day))
                    .w_full()
                    .pl(10.0)
                    .pr(12.0)
                    .py(10.0)
                    .gap(10.0)
                    .center_y()
                    .corners(segmented_corners(i, n, 22.0, 6.0))
                    .fill(sc.card)
                    .child(
                        col()
                            .size(44.0, 44.0)
                            .radius(14.0)
                            .fill(tile_bg)
                            .center()
                            .child(
                                text(format!("{dn}"))
                                    .sp(ty::nums(ty::TITLE_SMALL_EMPH))
                                    .color(tile_fg),
                            )
                            .child(
                                text(&WEEKDAYS[c.weekday.clamp(0, 6) as usize][..3])
                                    .sp(ty::LABEL_SMALL)
                                    .color(tile_fg.alpha(0.8)),
                            ),
                    )
                    .child(info)
                    .child(icon_status_chip(label, icon, t, false, sc.card)),
            );
        }
        root = root.child(group);
    }
    root
}

/// `LeftStrip` (`Calculator.kt:251-275`): visual bar of remaining classes (`must` filled vs `can_miss` outlined).
fn left_strip(left: i32, must: i32, tone: Tone, width: f32) -> El {
    let w = width.max(160.0);
    let h = 20.0_f32;
    let gap = 3.0_f32;
    let count = left.max(1);
    let cell = (w - gap * (count - 1) as f32) / count as f32;
    let mut sh = Shape::new();
    if cell >= 6.0 {
        for i in 0..count {
            let x = i as f32 * (cell + gap);
            if i < must {
                sh = sh.rounded_rect([x, 0.0, cell, h], 6.0, tone.base);
            } else {
                sh = sh
                    .rounded_rect([x, 0.0, cell, h], 6.0, tone.base.alpha(0.55))
                    .rounded_rect(
                        [x + 1.5, 1.5, (cell - 3.0).max(1.0), h - 3.0],
                        4.5,
                        tone.subtle,
                    );
            }
        }
    } else {
        sh = sh
            .rounded_rect([0.0, 0.0, w, h], 6.0, tone.base.alpha(0.55))
            .rounded_rect([1.5, 1.5, (w - 3.0).max(1.0), h - 3.0], 4.5, tone.subtle);
        let split = (w * (must.clamp(0, count) as f32 / count as f32)).min(w);
        if split > 1.0 {
            sh = sh.rounded_rect([0.0, 0.0, split, h], 6.0, tone.base);
        }
    }
    canvas(sh.view_box(w, h))
        .key("attendance.detail.calc.strip")
        .w_full()
        .h(h)
}

/// `Calculator.kt`: what-if steppers, day-by-day marking, horizon toggle, LeftStrip,
/// goal picker (75-90%), and "Try it" quick preset.
fn calculator(s: &AppState, c: &AttendanceCourse, sc: Scheme) -> El {
    let detail_plans: Vec<&AttendancePlan> = s
        .attendance_details
        .get(&c.key)
        .map(|d| d.plans.iter().collect())
        .unwrap_or_default();
    let outlook_plan = s.outlook.get(&c.key);

    // Horizon 0 = Semester end (`until.is_none()`), Horizon 1 = Till next exam (`until.is_some()`).
    let sem_end_plan: Option<&AttendancePlan> = detail_plans
        .iter()
        .copied()
        .find(|p| p.until.is_none())
        .or_else(|| detail_plans.last().copied())
        .or(outlook_plan);
    let exam_plan: Option<&AttendancePlan> = detail_plans
        .iter()
        .copied()
        .find(|p| p.until.is_some())
        .or_else(|| outlook_plan.filter(|p| p.until.is_some()));

    let days: &[PlanDay] = sem_end_plan
        .or(exam_plan)
        .map(|p| p.days.as_slice())
        .unwrap_or(&[]);
    let going_classes: i32 = days
        .iter()
        .filter(|d| s.att_calc_marked_days.get(&d.day) == Some(&1))
        .map(|d| d.classes)
        .sum();
    let picked_classes: i32 = days
        .iter()
        .filter(|d| s.att_calc_marked_days.get(&d.day) == Some(&-1))
        .map(|d| d.classes)
        .sum();
    let absences = (c.sessions_held - c.sessions_attended).max(0);
    let od = s.sim_od.clamp(0, absences);
    let attending = s.sim_attend + going_classes;
    let missing = s.sim_skip + picked_classes;
    let changed = attending > 0 || missing > 0 || od > 0;

    let pr = project_attendance(c.clone(), attending, missing, od);
    let tone = if pr.safe { sc.success } else { sc.danger };
    let unit = if c.kind == ClassKind::Lab {
        "sessions"
    } else {
        "classes"
    };
    let card_fill = if changed { tone.subtle } else { sc.card };
    let ink = if changed {
        tone.on_subtle
    } else {
        sc.on_surface
    };

    let stepper_row = |key: &'static str,
                       label: &str,
                       val: i32,
                       max_val: Option<i32>,
                       t: Tone,
                       sub: fn(&mut AppState),
                       add: fn(&mut AppState)| {
        let can_sub = val > 0;
        let can_add = max_val.is_none_or(|m| val < m);
        let mut minus_btn = el()
            .key(format!("{key}-sub"))
            .role("button")
            .label(format!("Fewer {label}"))
            .size(52.0, 44.0)
            .corners([22.0, 6.0, 6.0, 22.0])
            .fill(sc.surface_container_high)
            .center()
            .child(lucide(Icon::Minus, 18.0, sc.on_surface));
        if can_sub {
            minus_btn = minus_btn.focusable(true).press_scale(0.92).on_press(sub);
        } else {
            minus_btn = minus_btn.opacity(0.35);
        }

        let mut plus_btn = el()
            .key(format!("{key}-add"))
            .role("button")
            .label(format!("More {label}"))
            .size(52.0, 44.0)
            .corners([6.0, 22.0, 22.0, 6.0])
            .fill(t.subtle)
            .center()
            .child(lucide(Icon::Plus, 18.0, t.on_subtle));
        if can_add {
            plus_btn = plus_btn.focusable(true).press_scale(0.92).on_press(add);
        } else {
            plus_btn = plus_btn.opacity(0.35);
        }

        row()
            .key(key)
            .w_full()
            .py(8.0)
            .center_y()
            .child(
                text(label.to_string())
                    .sp(ty::BODY_LARGE)
                    .color(sc.on_surface)
                    .grow(1.0),
            )
            .child(
                row()
                    .gap(2.0)
                    .center_y()
                    .child(minus_btn)
                    .child(
                        el().w(38.0).center().child(
                            text(format!("{val}"))
                                .sp(ty::TITLE_MEDIUM_EMPH)
                                .color(if val > 0 { t.base } else { sc.on_surface }),
                        ),
                    )
                    .child(plus_btn),
            )
    };

    let mut reset_btn = button(
        sc,
        "attendance.calc.reset",
        "Reset",
        None,
        ButtonKind::Ghost,
    );
    if changed {
        reset_btn = reset_btn.on_press(|st: &mut AppState| {
            st.sim_attend = 0;
            st.sim_skip = 0;
            st.sim_od = 0;
            st.att_calc_marked_days.clear();
            st.att_try_it = false;
        });
    } else {
        reset_btn = reset_btn.opacity(0.38);
    }

    let basis = if c.sessions_unposted > 0 {
        format!(
            "Using {} of {} {unit} · {} not posted",
            c.sessions_attended, c.sessions_held, c.sessions_unposted
        )
    } else {
        format!(
            "Using {} of {} {unit}",
            c.sessions_attended, c.sessions_held
        )
    };

    let pct_unit = row()
        .items_end()
        .child(
            text(pr.label.clone())
                .sp(rune::TextStyle {
                    size: 64.0,
                    line_height: 68.0,
                    ..ty::DISPLAY_LARGE_EMPH
                })
                .color(ink),
        )
        .child(
            text("%")
                .sp(rune::TextStyle {
                    size: 30.0,
                    line_height: 36.0,
                    ..ty::HEADLINE_SMALL_EMPH
                })
                .color(ink)
                .pb(6.0),
        );

    let mut result_row = row().w_full().mt(4.0).gap(8.0).items_end().child(pct_unit);
    if let Some(dl) = &pr.delta_label {
        result_row = result_row.child(
            el().mb(10.0)
                .px(10.0)
                .py(3.0)
                .radius(999.0)
                .fill(tone.base)
                .child(text(dl.clone()).sp(ty::LABEL_LARGE_EMPH).color(tone.subtle)),
        );
    }
    result_row = result_row.child(el().grow(1.0).shrink());
    if changed {
        result_row = result_row.child(
            text(format!("{} of {}", pr.attended, pr.total))
                .sp(ty::TITLE_SMALL_EMPH)
                .color(ink)
                .pb(8.0),
        );
    }

    let mut controls_card = col()
        .w_full()
        .px(14.0)
        .py(8.0)
        .radius(22.0)
        .fill(sc.card)
        .child(stepper_row(
            "calc-attend",
            "Attend",
            s.sim_attend,
            None,
            sc.success,
            |st| {
                st.sim_attend = (st.sim_attend - 1).max(0);
                st.att_try_it = false;
            },
            |st| {
                st.sim_attend += 1;
                st.att_try_it = false;
            },
        ))
        .child(divider(sc))
        .child(stepper_row(
            "calc-skip",
            "Skip",
            s.sim_skip,
            None,
            sc.danger,
            |st| {
                st.sim_skip = (st.sim_skip - 1).max(0);
                st.att_try_it = false;
            },
            |st| {
                st.sim_skip += 1;
                st.att_try_it = false;
            },
        ));

    if absences > 0 {
        let cap = absences;
        let can_sub_od = od > 0;
        let can_add_od = od < cap;
        let mut minus_od = el()
            .key("calc-od-sub")
            .role("button")
            .label("Fewer OD pending")
            .size(44.0, 38.0)
            .corners([19.0, 6.0, 6.0, 19.0])
            .fill(sc.surface_container_high)
            .center()
            .child(lucide(Icon::Minus, 16.0, sc.on_surface));
        if can_sub_od {
            minus_od = minus_od
                .focusable(true)
                .press_scale(0.92)
                .on_press(|st: &mut AppState| {
                    st.sim_od = (st.sim_od - 1).max(0);
                    st.att_try_it = false;
                });
        } else {
            minus_od = minus_od.opacity(0.35);
        }
        let mut plus_od = el()
            .key("calc-od-add")
            .role("button")
            .label("More OD pending")
            .size(44.0, 38.0)
            .corners([6.0, 19.0, 19.0, 6.0])
            .fill(sc.accent.subtle)
            .center()
            .child(lucide(Icon::Plus, 16.0, sc.accent.on_subtle));
        if can_add_od {
            plus_od =
                plus_od
                    .focusable(true)
                    .press_scale(0.92)
                    .on_press(move |st: &mut AppState| {
                        st.sim_od = (st.sim_od + 1).min(cap);
                        st.att_try_it = false;
                    });
        } else {
            plus_od = plus_od.opacity(0.35);
        }
        controls_card = controls_card.child(divider(sc)).child(
            row()
                .key("calc-od")
                .w_full()
                .py(8.0)
                .center_y()
                .child(
                    text("OD pending")
                        .sp(ty::BODY_LARGE)
                        .color(sc.on_surface)
                        .grow(1.0),
                )
                .child(
                    row()
                        .gap(2.0)
                        .center_y()
                        .child(minus_od)
                        .child(
                            el().w(38.0).center().child(
                                text(format!("{od}"))
                                    .sp(ty::TITLE_MEDIUM_EMPH)
                                    .color(if od > 0 {
                                        sc.accent.base
                                    } else {
                                        sc.on_surface
                                    }),
                            ),
                        )
                        .child(plus_od),
                ),
        );
    }

    if !days.is_empty() {
        controls_card = controls_card.child(divider(sc)).child(mark_days_section(
            s,
            days,
            &s.att_calc_marked_days,
            going_classes,
            picked_classes,
            sc,
        ));
    }

    let what_if = col()
        .key("attendance.calc")
        .w_full()
        .padding(6.0)
        .radius(28.0)
        .fill(card_fill)
        .gap(10.0)
        .child(
            col()
                .w_full()
                .px(12.0)
                .pt(8.0)
                .pb(6.0)
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            text("What if")
                                .sp(ty::TITLE_MEDIUM_EMPH)
                                .color(ink)
                                .grow(1.0),
                        )
                        .child(reset_btn),
                )
                .child(text(basis).sp(ty::LABEL_LARGE).color(ink.alpha(0.85)))
                .child(result_row)
                .child(
                    thick_attendance_line(
                        "calc-line",
                        pr.percent,
                        changed.then_some(c.percent),
                        tone.base,
                        ink.alpha(0.14),
                        card_fill,
                        sc,
                        true,
                    )
                    .mt(10.0),
                ),
        )
        .child(controls_card);

    let mut stack = col().w_full().gap(12.0).child(what_if);

    // Goal & Horizon card (only shown when at least one plan exists)
    let has_both_horizons = sem_end_plan.is_some()
        && exam_plan.is_some()
        && sem_end_plan.map(|p| p.until_day) != exam_plan.map(|p| p.until_day);
    let active_plan = if has_both_horizons && s.att_calc_horizon == 1 {
        exam_plan
    } else {
        sem_end_plan.or(exam_plan)
    };

    if let Some(p) = active_plan {
        let mut goals = vec![THRESHOLD, 80, 85, 90];
        goals.sort_unstable();
        goals.dedup();
        let left = p.upcoming + p.unposted;
        let split = attendance_goal_split(s.goal, p.attended, p.held, left);
        let plan_tone = match split.must_attend {
            None => sc.danger,
            Some(_) if split.can_miss == 0 => sc.warning,
            Some(_) => sc.success,
        };

        let mut goal_card = section_card(sc, "attendance.goal")
            .gap(12.0)
            .child(
                text(format!("To finish at {}%", s.goal))
                    .sp(ty::TITLE_MEDIUM_EMPH)
                    .color(sc.on_surface),
            )
            .child(connected_choice(
                sc,
                "attendance.goal.pick",
                (sc.content_w - 36.0).max(200.0),
                goals
                    .iter()
                    .map(|g| Choice::new(format!("{g}"), format!("{g}%"), None))
                    .collect(),
                goals.iter().position(|g| *g == s.goal).unwrap_or(0),
                false,
                |st: &mut AppState, i| {
                    let mut opts = [THRESHOLD, 80, 85, 90];
                    opts.sort_unstable();
                    if let Some(&g) = opts.get(i) {
                        st.goal = g;
                        st.att_try_it = false;
                    }
                },
            ));

        if has_both_horizons && let Some(ep) = exam_plan {
            let exam_lbl = ep
                .until
                .as_deref()
                .map(|u| format!("Till {u}"))
                .unwrap_or_else(|| "Till next exam".into());
            goal_card = goal_card.child(connected_choice(
                sc,
                "attendance.detail.calc.until",
                (sc.content_w - 36.0).max(200.0),
                vec![
                    Choice::new("end", "Semester end", None),
                    Choice::new("exam", exam_lbl, None),
                ],
                s.att_calc_horizon.min(1),
                false,
                |st: &mut AppState, i| {
                    st.att_calc_horizon = i;
                    st.att_try_it = false;
                },
            ));
        }

        if left > 0 {
            goal_card = goal_card.child(left_strip(
                left,
                split.must_attend.unwrap_or(left),
                plan_tone,
                (sc.content_w - 40.0).max(180.0),
            ));
        }

        let (must_val, must_lbl, must_color) = match split.must_attend {
            Some(m) => (format!("{m}"), "must attend".to_string(), sc.on_surface),
            None => (
                "–".to_string(),
                format!("can't reach {}%", s.goal),
                sc.danger.base,
            ),
        };
        goal_card = goal_card.child(
            row()
                .w_full()
                .gap(2.0)
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .px(14.0)
                        .py(12.0)
                        .gap(2.0)
                        .corners(row_corners(0, 2, 22.0, 8.0))
                        .fill(sc.surface_container)
                        .child(text(must_val).sp(ty::HEADLINE_LARGE_EMPH).color(must_color))
                        .child(
                            text(must_lbl)
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface_variant),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .px(14.0)
                        .py(12.0)
                        .gap(2.0)
                        .corners(row_corners(1, 2, 22.0, 8.0))
                        .fill(plan_tone.subtle)
                        .child(
                            text(format!("{}", split.can_miss))
                                .sp(ty::HEADLINE_LARGE_EMPH)
                                .color(plan_tone.on_subtle),
                        )
                        .child(
                            text("can miss")
                                .sp(ty::BODY_MEDIUM)
                                .color(plan_tone.on_subtle),
                        ),
                ),
        );

        let mut summary_parts = vec![format!(
            "{left} {} left",
            match (c.kind == ClassKind::Lab, left == 1) {
                (true, true) => "session",
                (true, false) => "sessions",
                (false, true) => "class",
                (false, false) => "classes",
            }
        )];
        if p.unposted > 0 {
            summary_parts.push(format!("{} not posted", p.unposted));
        }
        summary_parts.push(format!("best {}%", p.best_percent.floor() as i32));
        let mut foot = row().w_full().gap(8.0).center_y().child(
            text(summary_parts.join(" · "))
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .wrap()
                .grow(1.0)
                .shrink(),
        );
        if let Some(must) = split.must_attend
            && left > 0
        {
            let miss = split.can_miss;
            let try_label = if s.att_try_it && s.sim_attend == must && s.sim_skip == miss {
                "Reset try"
            } else {
                "Try it"
            };
            foot = foot.child(
                button(
                    sc,
                    "attendance.detail.calc.try",
                    try_label,
                    None,
                    ButtonKind::Tonal,
                )
                .h(34.0)
                .px(14.0)
                .on_press(move |st: &mut AppState| {
                    if st.att_try_it && st.sim_attend == must && st.sim_skip == miss {
                        st.sim_attend = 0;
                        st.sim_skip = 0;
                        st.sim_od = 0;
                        st.att_calc_marked_days.clear();
                        st.att_try_it = false;
                    } else {
                        st.sim_attend = must;
                        st.sim_skip = miss;
                        st.sim_od = 0;
                        st.att_calc_marked_days.clear();
                        st.att_try_it = true;
                    }
                }),
            );
        }
        goal_card = goal_card.child(foot);
        stack = stack.child(goal_card);
    }

    stack
}

/// Day-by-day marking inside Calculator: tap once to attend (+1), again to miss (-1), third to clear.
fn mark_days_section(
    s: &AppState,
    days: &[PlanDay],
    marked: &BTreeMap<i32, i8>,
    going_classes: i32,
    picked_classes: i32,
    sc: Scheme,
) -> El {
    let mut heading_parts = Vec::new();
    if going_classes > 0 {
        heading_parts.push(format!("attending {going_classes}"));
    }
    if picked_classes > 0 {
        heading_parts.push(format!("missing {picked_classes}"));
    }
    let title = if heading_parts.is_empty() {
        "Days you'll attend or miss".to_string()
    } else {
        let joined = heading_parts.join(", ");
        let mut chars = joined.chars();
        match chars.next() {
            Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
            None => joined,
        }
    };

    let mut chips = row().gap(6.0);
    for d in days {
        let day = d.day;
        let state = marked.get(&day).copied().unwrap_or(0);
        let (tone, icon) = match state {
            1 => (Some(sc.success), Some(Icon::Check)),
            -1 => (Some(sc.danger), Some(Icon::X)),
            _ => (None, None),
        };
        let mut lbl = eee_d_mmm(day);
        if d.classes > 1 {
            lbl.push_str(&format!(" ×{}", d.classes));
        }
        chips = chips.child(
            day_mark_chip(
                sc,
                format!("attendance.detail.calc.day.{day}"),
                lbl,
                tone,
                icon,
            )
            .on_press(move |st: &mut AppState| {
                st.att_try_it = false;
                match st.att_calc_marked_days.get(&day).copied() {
                    Some(1) => {
                        st.att_calc_marked_days.insert(day, -1);
                    }
                    Some(-1) => {
                        st.att_calc_marked_days.remove(&day);
                    }
                    _ => {
                        st.att_calc_marked_days.insert(day, 1);
                    }
                }
            }),
        );
    }

    let mut header = row().w_full().center_y().gap(8.0).child(
        col()
            .grow(1.0)
            .shrink()
            .gap(1.0)
            .child(text(title).sp(ty::TITLE_SMALL).color(sc.on_surface))
            .child(
                text("Tap once to attend, again to miss")
                    .sp(ty::BODY_SMALL)
                    .color(sc.on_surface_variant),
            ),
    );
    header = header.child(
        el().key("attendance.calc.cal_toggle")
            .role("button")
            .label(if s.calc_calendar_mode {
                "Chip view"
            } else {
                "Calendar view"
            })
            .focusable(true)
            .size(34.0, 34.0)
            .radius(17.0)
            .fill(if s.calc_calendar_mode {
                sc.primary_container
            } else {
                sc.surface_container_high
            })
            .center()
            .press_scale(0.92)
            .on_press(|st: &mut AppState| st.calc_calendar_mode = !st.calc_calendar_mode)
            .child(lucide(
                if s.calc_calendar_mode {
                    Icon::List
                } else {
                    Icon::Calendar
                },
                16.0,
                if s.calc_calendar_mode {
                    sc.on_primary_container
                } else {
                    sc.on_surface_variant
                },
            )),
    );
    if !marked.is_empty() {
        header = header.child(
            button(
                sc,
                "attendance.detail.calc.days.clear",
                "Clear",
                None,
                ButtonKind::Ghost,
            )
            .h(32.0)
            .px(10.0)
            .on_press(|st: &mut AppState| st.att_calc_marked_days.clear()),
        );
    }

    let body = if s.calc_calendar_mode {
        let day_marks: BTreeMap<i32, (i8, i32)> = days
            .iter()
            .map(|d| (d.day, (marked.get(&d.day).copied().unwrap_or(0), d.classes)))
            .collect();
        plan_calendar_grid(
            "calc",
            &day_marks,
            s.plan_cal_month_offset,
            sc,
            |st, delta| st.plan_cal_month_offset = (st.plan_cal_month_offset + delta).clamp(0, 12),
            |st, day| {
                st.att_try_it = false;
                match st.att_calc_marked_days.get(&day).copied() {
                    Some(1) => {
                        st.att_calc_marked_days.insert(day, -1);
                    }
                    Some(-1) => {
                        st.att_calc_marked_days.remove(&day);
                    }
                    _ => {
                        st.att_calc_marked_days.insert(day, 1);
                    }
                }
            },
        )
    } else {
        el().w_full().scroll_x().child(chips)
    };

    col()
        .key("attendance.detail.calc.days")
        .w_full()
        .pt(10.0)
        .pb(4.0)
        .gap(8.0)
        .child(header)
        .child(body)
}

/// Interactive month calendar grid (`PlanCalendar.kt`) for picking any remaining semester class day.
fn plan_calendar_grid(
    tag: &'static str,
    day_marks: &BTreeMap<i32, (i8, i32)>,
    month_offset: i32,
    sc: Scheme,
    on_shift_month: fn(&mut AppState, i32),
    on_toggle_day: fn(&mut AppState, i32),
) -> El {
    let mut months: Vec<(i64, usize)> = Vec::new();
    for &d in day_marks.keys() {
        let (y, m, _) = civil(d);
        if months.last() != Some(&(y, m)) {
            months.push((y, m));
        }
    }
    if months.is_empty() {
        return el();
    }
    let idx = (month_offset as usize).min(months.len().saturating_sub(1));
    let (year, month) = months[idx];

    let mut month_days: Vec<(i32, i64)> = Vec::new();
    for &d in day_marks.keys() {
        let (y, m, dom) = civil(d);
        if y == year && m == month {
            month_days.push((d, dom));
        }
    }
    let Some(&(first_avail, first_dom)) = month_days.first() else {
        return el();
    };
    let first_of_month = first_avail - (first_dom as i32 - 1);
    let mut total_days = 28i32;
    for candidate in 29..=31 {
        let (cy, cm, _) = civil(first_of_month + candidate - 1);
        if cy == year && cm == month {
            total_days = candidate;
        }
    }
    let lead = weekday(first_of_month) as usize; // Mon=0..Sun=6
    let cells = (lead + total_days as usize).div_ceil(7) * 7;

    let header = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(
            el().key(format!("plan_cal.{tag}.prev"))
                .role("button")
                .label("Previous month")
                .focusable(idx > 0)
                .disabled(idx == 0)
                .opacity(if idx > 0 { 1.0 } else { 0.35 })
                .size(32.0, 32.0)
                .radius(16.0)
                .center()
                .on_press(move |st: &mut AppState| on_shift_month(st, -1))
                .child(lucide(Icon::ChevronLeft, 16.0, sc.on_surface)),
        )
        .child(
            text(format!("{} {year}", MONTHS[month - 1]))
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface),
        )
        .child(
            el().key(format!("plan_cal.{tag}.next"))
                .role("button")
                .label("Next month")
                .focusable(idx + 1 < months.len())
                .disabled(idx + 1 >= months.len())
                .opacity(if idx + 1 < months.len() { 1.0 } else { 0.35 })
                .size(32.0, 32.0)
                .radius(16.0)
                .center()
                .on_press(move |st: &mut AppState| on_shift_month(st, 1))
                .child(lucide(Icon::ChevronRight, 16.0, sc.on_surface)),
        );

    let mut wk = row().w_full();
    for wd in ["M", "T", "W", "T", "F", "S", "S"] {
        wk = wk.child(
            el().grow(1.0).shrink().h(20.0).center().child(
                text(wd)
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.on_surface_variant),
            ),
        );
    }

    let mut grid = col()
        .key(format!("plan_cal.{tag}.grid.{year}.{month}"))
        .w_full()
        .padding(10.0)
        .gap(6.0)
        .radius(18.0)
        .fill(sc.surface_container_low)
        .child(header)
        .child(wk);

    for week in 0..(cells / 7) {
        let mut r = row().w_full().gap(4.0);
        for col_i in 0..7 {
            let slot = week * 7 + col_i;
            if slot < lead || slot - lead >= total_days as usize {
                r = r.child(el().grow(1.0).shrink().h(38.0));
                continue;
            }
            let dom = (slot - lead) as i32 + 1;
            let day = first_of_month + dom - 1;
            if let Some(&(state, count)) = day_marks.get(&day) {
                let (bg, fg) = match state {
                    1 => (
                        sc.success.base,
                        if sc.dark { sc.on_primary } else { Color::WHITE },
                    ),
                    -1 => (
                        sc.danger.base,
                        if sc.dark { sc.on_primary } else { Color::WHITE },
                    ),
                    _ => (sc.surface_container_high, sc.on_surface),
                };
                let mut cell = col()
                    .key(format!("plan_cal.{tag}.day.{day}"))
                    .role("button")
                    .label(eee_d_mmm(day))
                    .focusable(true)
                    .grow(1.0)
                    .shrink()
                    .h(38.0)
                    .radius(12.0)
                    .fill(bg)
                    .center()
                    .press_scale(0.92)
                    .on_press(move |st: &mut AppState| on_toggle_day(st, day))
                    .child(
                        text(format!("{dom}"))
                            .sp(ty::nums(ty::LABEL_MEDIUM_SEMI))
                            .color(fg),
                    );
                if count > 1 {
                    cell = cell.child(
                        text(format!("×{count}"))
                            .sp(ty::LABEL_SMALL)
                            .color(fg.alpha(0.85)),
                    );
                }
                r = r.child(cell);
            } else {
                r = r.child(
                    el().grow(1.0).shrink().h(38.0).center().child(
                        text(format!("{dom}"))
                            .sp(ty::nums(ty::LABEL_MEDIUM))
                            .color(sc.on_surface_variant.alpha(0.32)),
                    ),
                );
            }
        }
        grid = grid.child(r);
    }
    grid
}
