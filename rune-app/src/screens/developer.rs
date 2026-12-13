//! Developer & observability screens with full Kotlin Compose parity:
//! - `InspectorScreen.kt` + `InspectorParts.kt` (`inspector_view`)
//! - `FlowScreen.kt` (`flow_view`)
//! - `SyncHistoryScreen.kt` + `RunHero.kt` + `RunCard.kt` + `RunDetails.kt` (`sync_history_view`)
//! - `ActivitySheet.kt` (`activity_view`)
//! - `DeveloperScreen.kt` Server switcher (`server_view`)

use std::collections::HashSet;

use rune::tok::Family;
use rune::{Align, Color, El, Haptic, Shape, canvas, col, el, row, text, text_input};
use vmate_domain::policy::inspector_runs::{
    FlowDetail, FlowFilter, FlowList, FlowState, FlowSummary, FlowTick, LineSource, LogLevel,
    LogLine, LogOrigin, PageHit, Run, RunKind, RunStep, RunTrigger, StepState,
};
use vmate_domain::policy::route_plan::Route;
use vmate_domain::policy::settings_rows::SettingChange;
use vmate_domain::policy::source_plan::DataSource;
use vmate_domain::policy::sync_health::SyncHealth;

use crate::design::{
    ButtonKind, Scheme, SpFont, Tone, button, eee_d_mmm, eeee, empty_state, format_minutes,
    row_corners, section_card, segmented_corners, springs, stat_tile, status_chip, ty,
};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};
use crate::state::{AppState, SubScreen, ToastKind};

/// Pause threshold between two shown lines in a flow before inserting a gap marker (`FlowScreen.kt`).
const GAP_MS: i64 = 1_000;
const RUNNING_BAND: &str = "Running";
const NOW_GROUP: &str = "Now";

// ---------------------------------------------------------------------------------------------
// Time, formatting & domain helpers

fn ist_day(ms: i64) -> i32 {
    (ms + 330 * 60_000).div_euclid(86_400_000) as i32
}

fn ist_minute(ms: i64) -> i32 {
    ((ms + 330 * 60_000).rem_euclid(86_400_000) / 60_000) as i32
}

fn clock_hms(ms: i64) -> String {
    let secs = ((ms + 330 * 60_000).rem_euclid(86_400_000) / 1_000) as i32;
    let h = secs / 3_600;
    let m = (secs % 3_600) / 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

fn clock_hm(ms: i64, use_24h: bool) -> String {
    let mins = ist_minute(ms);
    if use_24h {
        format!(
            "{:02}:{:02}",
            (mins / 60).rem_euclid(24),
            mins.rem_euclid(60)
        )
    } else {
        format_minutes(mins)
    }
}

fn duration_text(ms: i64) -> String {
    let ms = ms.max(0);
    if ms < 1_000 {
        format!("{ms} ms")
    } else if ms < 10_000 {
        let tenths = (ms + 50) / 100;
        format!("{}.{} s", tenths / 10, tenths % 10)
    } else if ms < 60_000 {
        let secs = (ms + 500) / 1_000;
        format!("{secs} s")
    } else {
        let total_s = (ms + 500) / 1_000;
        let m = total_s / 60;
        let s = total_s % 60;
        if s == 0 {
            format!("{m}m")
        } else {
            format!("{m}m {s}s")
        }
    }
}

/// Line offset inside a flow: `"0"`, `"+142ms"`, `"+4.26s"`, `"+12.4s"` (`InspectorParts.kt`).
fn offset_text(ms: i64) -> String {
    if ms <= 0 {
        "0".into()
    } else if ms < 1_000 {
        format!("+{ms}ms")
    } else if ms < 10_000 {
        let hundredths = (ms + 5) / 10;
        format!("+{}.{:02}s", hundredths / 100, hundredths % 100)
    } else {
        let tenths = (ms + 50) / 100;
        format!("+{}.{}s", tenths / 10, tenths % 10)
    }
}

/// Live elapsed clock: `"0:42"`, `"12:05"` (`RunCard.kt`).
fn clock_mm_ss(ms: i64) -> String {
    let s = (ms / 1_000).max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

fn when_text(t: i64, now: i64, use_24h: bool) -> String {
    let diff = (now - t).max(0);
    if diff < 60_000 {
        "now".into()
    } else if diff < 3_600_000 {
        format!("{} min", diff / 60_000)
    } else {
        clock_hm(t, use_24h)
    }
}

fn at_text(t: i64, now: i64, use_24h: bool) -> String {
    let day = ist_day(t);
    let today = ist_day(now);
    let prefix = match day - today {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        -1 => "Yesterday".to_string(),
        _ => eee_d_mmm(day),
    };
    format!("{prefix} {}", clock_hm(t, use_24h))
}

fn level_name(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Trace => "TRACE",
        LogLevel::Debug => "DEBUG",
        LogLevel::Info => "INFO",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERROR",
    }
}

fn line_text(l: &LogLine) -> String {
    let mut out = format!(
        "{} {} {} {}",
        clock_hms(l.t),
        level_name(l.level),
        l.src,
        l.msg
    );
    if !l.fields.is_empty() {
        let mut entries: Vec<(&String, &String)> = l.fields.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (k, v) in entries {
            out.push(' ');
            out.push_str(k);
            out.push('=');
            out.push_str(v);
        }
    }
    out
}

fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

fn level_from_idx(idx: usize) -> LogLevel {
    match idx {
        1 => LogLevel::Info,
        2 => LogLevel::Warn,
        3 => LogLevel::Error,
        _ => LogLevel::Trace,
    }
}

fn filter_from_idx(idx: usize) -> FlowFilter {
    match idx {
        1 => FlowFilter::Failed,
        2 => FlowFilter::Slow,
        3 => FlowFilter::Running,
        _ => FlowFilter::Any,
    }
}

fn source_from_idx(idx: usize) -> LineSource {
    match idx {
        1 => LineSource::Kotlin,
        2 => LineSource::Rust,
        _ => LineSource::Both,
    }
}

fn flow_tone(state: FlowState, sc: Scheme) -> Tone {
    match state {
        FlowState::Running => sc.accent,
        FlowState::Done => sc.success,
        FlowState::Failed => sc.danger,
        FlowState::Cancelled | FlowState::CutOff => sc.neutral,
    }
}

fn flow_head(state: FlowState) -> &'static str {
    match state {
        FlowState::Running => "Running",
        FlowState::Done => "Done",
        FlowState::Failed => "Failed",
        FlowState::Cancelled => "Cancelled",
        FlowState::CutOff => "Cut off",
    }
}

fn route_icon(route: Option<Route>, source: Option<DataSource>) -> Icon {
    if source == Some(DataSource::Vitian) {
        Icon::ShieldCheck
    } else if route == Some(Route::Proxy) {
        Icon::Leaf
    } else {
        Icon::Zap
    }
}

fn trigger_text(trigger: RunTrigger) -> &'static str {
    match trigger {
        RunTrigger::Opened => "Opened",
        RunTrigger::Pulled => "Pulled",
        RunTrigger::Retried => "Retried",
        RunTrigger::Automatic => "Auto",
        RunTrigger::Returned => "Resumed",
        RunTrigger::AfterOtp => "After OTP",
        RunTrigger::SignedIn => "Signed in",
        RunTrigger::Tapped => "Tapped",
    }
}

fn band_of_flow(f: &FlowSummary, now: i64) -> String {
    if f.state == FlowState::Running {
        return RUNNING_BAND.into();
    }
    let start = f.start_t.min(now);
    let day = ist_day(start);
    let today = ist_day(now);
    match today - day {
        0 => {
            if now - start < 15 * 60_000 {
                "Last 15 minutes".into()
            } else {
                "Earlier today".into()
            }
        }
        1 => "Yesterday".into(),
        2..=6 => eeee(day).into(),
        _ => eee_d_mmm(day),
    }
}

fn group_of_run(run: &Run, now: i64) -> String {
    if run.running || run.waiting {
        return NOW_GROUP.into();
    }
    let end = run.end_t.unwrap_or(run.start_t).min(now);
    let day = ist_day(end);
    let today = ist_day(now);
    match today - day {
        0 => {
            if now - end < 15 * 60_000 {
                "Just now".into()
            } else {
                "Earlier today".into()
            }
        }
        1 => "Yesterday".into(),
        2..=6 => eeee(day).into(),
        _ => eee_d_mmm(day),
    }
}

fn real_steps(run: &Run) -> Vec<&RunStep> {
    run.steps
        .iter()
        .filter(|step| {
            !(step.state == StepState::Done
                && step.pages.is_empty()
                && step.end_t == Some(step.start_t))
        })
        .collect()
}

fn step_ms(step: &RunStep, now: i64) -> i64 {
    (step.end_t.unwrap_or(now) - step.start_t).max(0)
}

fn run_span(run: &Run, now: i64) -> (i64, i64) {
    let min_step = run
        .steps
        .iter()
        .map(|s| s.start_t)
        .min()
        .unwrap_or(run.start_t);
    let from = run.start_t.min(min_step);
    let max_step = run
        .steps
        .iter()
        .map(|s| s.end_t.unwrap_or(now))
        .max()
        .unwrap_or(from);
    let to = run.end_t.unwrap_or(now).max(max_step);
    (from, (to - from).max(0))
}

fn step_color(state: StepState, sc: Scheme) -> Color {
    match state {
        StepState::Done => sc.success.base,
        StepState::Running => sc.accent.base,
        StepState::Failed => sc.danger.base,
        StepState::WaitingOtp | StepState::Skipped | StepState::Cached => sc.outline_variant,
    }
}

fn level_color(level: LogLevel, is_route: bool, sc: Scheme) -> Color {
    if level == LogLevel::Error {
        sc.danger.base
    } else if level == LogLevel::Warn {
        sc.warning.base
    } else if is_route {
        sc.accent.base
    } else if level == LogLevel::Info {
        sc.on_surface_variant
    } else if level == LogLevel::Debug {
        sc.on_surface_variant.alpha(0.72)
    } else {
        sc.outline_variant
    }
}

fn rect_pts(x: f32, y: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn page_display_name(key: &str) -> &str {
    match key {
        "timetable" => "Timetable",
        "attendance" => "Attendance",
        "exams" => "Exams",
        "marks" => "Marks",
        "grades" => "Grades",
        "calendar" => "Calendar",
        "course_page" => "Course page",
        "outing" => "Outing",
        "biometric" => "Biometric",
        "profile" => "Profile",
        "community" => "Community",
        other => other,
    }
}

// ---------------------------------------------------------------------------------------------
// Shared UI widgets (`InspectorParts.kt`, `RunHero.kt`, `RunCard.kt`, `RunDetails.kt`)

fn live_dot(color: Color) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(color)
}

fn flow_glyph(state: FlowState, size: f32, sc: Scheme) -> El {
    let tone = flow_tone(state, sc);
    let cookie = matches!(state, FlowState::Done | FlowState::Failed);
    let icon = match state {
        FlowState::Running => Icon::RefreshCw,
        FlowState::Failed => Icon::X,
        FlowState::Cancelled => Icon::Ban,
        FlowState::CutOff => Icon::Unplug,
        FlowState::Done => Icon::Check,
    };
    let fg = if cookie || state == FlowState::Running {
        tone.base
    } else {
        tone.on_subtle
    };
    if cookie {
        expressive_badge(
            BadgeShape::Cookie9,
            size,
            tone.subtle,
            lucide(icon, size * 0.46, fg),
        )
    } else {
        el().size(size, size)
            .radius(size * 0.5)
            .fill(tone.subtle)
            .center()
            .child(lucide(icon, size * 0.46, fg))
    }
}

fn flow_pill(sc: Scheme, label: impl Into<String>, tone: Option<Tone>, icon: Option<Icon>) -> El {
    let l: String = label.into();
    let bg = tone
        .map(|t| t.subtle)
        .unwrap_or(sc.surface_container_highest);
    let fg = tone.map(|t| t.on_subtle).unwrap_or(sc.on_surface_variant);
    let ic_fg = tone.map(|t| t.base).unwrap_or(fg);
    let mut r = row()
        .px(8.0)
        .py(3.0)
        .gap(4.0)
        .radius(999.0)
        .fill(bg)
        .center_y();
    if let Some(ic) = icon {
        r = r.child(lucide(ic, 12.0, ic_fg));
    }
    r.child(text(l).sp(ty::LABEL_MEDIUM).color(fg).truncate())
}

fn pick_chip(
    sc: Scheme,
    key: impl Into<String>,
    label: impl Into<String>,
    count: Option<u32>,
    selected: bool,
    danger: bool,
) -> El {
    let lbl: String = label.into();
    let shown = match count {
        Some(n) => format!("{lbl}  {n}"),
        None => lbl.clone(),
    };
    let bg = if selected {
        if danger {
            sc.danger.subtle
        } else {
            sc.secondary_container
        }
    } else {
        Color::TRANSPARENT
    };
    let fg = if danger {
        if selected {
            sc.danger.on_subtle
        } else {
            sc.danger.base
        }
    } else if selected {
        sc.on_secondary_container
    } else {
        sc.on_surface_variant
    };
    let mut c = row()
        .key(key.into())
        .role("tab")
        .label(shown.clone())
        .checked(selected)
        .focusable(true)
        .h(34.0)
        .px(12.0)
        .gap(5.0)
        .center()
        .radius(10.0)
        .fill(bg)
        .press_scale(0.95)
        .motion(springs::fast_spatial());
    if !selected {
        c = c.border(1.0, sc.outline_variant);
    }
    if selected {
        c = c.child(lucide(Icon::Check, 14.0, fg));
    }
    c.child(text(shown).sp(ty::LABEL_LARGE).color(fg))
}

fn chip_divider(sc: Scheme) -> El {
    el().w(1.0)
        .h(22.0)
        .mx(2.0)
        .fill(sc.outline_variant.alpha(0.75))
}

fn compact_action_pill(
    sc: Scheme,
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Icon,
    tone: Option<Tone>,
) -> El {
    let l: String = label.into();
    let (bg, fg, ic_fg) = match tone {
        Some(t) => (t.subtle, t.on_subtle, t.base),
        None => (
            sc.secondary_container,
            sc.on_secondary_container,
            sc.on_secondary_container,
        ),
    };
    row()
        .key(key.into())
        .role("button")
        .label(l.clone())
        .focusable(true)
        .h(32.0)
        .px(11.0)
        .gap(5.0)
        .center()
        .radius(16.0)
        .fill(bg)
        .press_scale(0.95)
        .child(lucide(icon, 14.0, ic_fg))
        .child(text(l).sp(ty::LABEL_MEDIUM_SEMI).color(fg))
}

fn duration_bar(f: &FlowSummary, sc: Scheme) -> El {
    let track_w = 58.0_f32;
    let bar_h = 4.0_f32;
    if f.state == FlowState::Running {
        return row()
            .w(track_w)
            .h(bar_h)
            .radius(2.0)
            .fill(sc.surface_container_highest)
            .child(
                el().w(track_w * 0.45)
                    .h(bar_h)
                    .radius(2.0)
                    .fill(sc.accent.base),
            );
    }
    let Some(ms) = f.ms else {
        return el();
    };
    let color = if f.state == FlowState::Failed {
        sc.danger.base
    } else if f.slow {
        sc.warning.base
    } else {
        sc.on_surface_variant.alpha(0.65)
    };
    let frac = (((ms.max(0) as f64) + 1.0).log10() / 30_000.0_f64.log10()) as f32;
    let fill_w = (track_w * frac.clamp(0.08, 1.0)).max(4.0);
    row()
        .w(track_w)
        .h(bar_h)
        .radius(2.0)
        .fill(sc.surface_container_highest)
        .child(el().w(fill_w).h(bar_h).radius(2.0).fill(color))
}

// ---------------------------------------------------------------------------------------------
// 1. Inspector (`InspectorScreen.kt`)

pub fn inspector_view(s: &AppState, sc: Scheme) -> El {
    let min_level = level_from_idx(s.inspector_level);
    let active_filter = filter_from_idx(s.inspector_filter);
    let query = s.inspector_search.text.trim().to_string();
    let list: Option<FlowList> = s
        .log_view
        .as_ref()
        .map(|lv| lv.flows(min_level, query.clone(), active_filter, s.boot_ms));

    let mut root = col().key("inspector-screen").w_full().gap(12.0);

    // Top live summary bar + manual Refresh & Copy logs buttons
    let (total, failed, running, slow, slow_ms) = list
        .as_ref()
        .map(|l| (l.total, l.failed, l.running, l.slow, l.slow_ms))
        .unwrap_or((0, 0, 0, 0, 2_000));

    let mut live_left = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(7.0)
        .center_y()
        .child(live_dot(if running > 0 {
            sc.accent.base
        } else {
            sc.success.base
        }))
        .child(
            text(format!("Live · {total} flows"))
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .truncate(),
        );
    if failed > 0 {
        live_left = live_left.child(
            text(format!("· {failed} failed"))
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(sc.danger.base),
        );
    }

    let refresh_btn =
        compact_action_pill(sc, "inspector.refresh", "Refresh", Icon::RefreshCw, None).on_press(
            |s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                if let Some(lv) = &s.log_view {
                    let changed = lv.poll();
                    s.show_toast(
                        if changed {
                            "Logs refreshed"
                        } else {
                            "Logs up to date"
                        },
                        None,
                        ToastKind::Neutral,
                    );
                }
            },
        );

    let copy_btn = compact_action_pill(
        sc,
        "inspector.copy_logs",
        "Copy logs",
        Icon::Copy,
        Some(sc.accent),
    )
    .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
        if s.settings.haptics {
            tx.haptic(Haptic::Selection);
        }
        let Some(lv) = s.log_view.clone() else {
            s.show_toast("No logs available", None, ToastKind::Neutral);
            return;
        };
        lv.poll();
        let min = level_from_idx(s.inspector_level);
        let filter = filter_from_idx(s.inspector_filter);
        let q = s.inspector_search.text.trim().to_string();
        let fl = lv.flows(min, q, filter, s.boot_ms);
        if fl.flows.is_empty() {
            s.show_toast("No matching logs to copy", None, ToastKind::Neutral);
            return;
        }
        let mut out = Vec::new();
        for f in fl.flows.iter().take(25) {
            out.push(format!(
                "=== {} [{}] {} ({} lines) ===",
                f.name,
                short_id(&f.id),
                flow_head(f.state),
                f.lines
            ));
            if let Some(det) = lv.flow(
                f.id.clone(),
                min,
                String::new(),
                LineSource::Both,
                s.boot_ms,
            ) {
                for l in det.lines.iter().take(40) {
                    out.push(line_text(l));
                }
            }
        }
        let payload = out.join("\n");
        let n_flows = fl.flows.len().min(25);
        s.copy_text(&payload, &format!("Copied {n_flows} flow(s)"));
    });

    root = root.child(
        row()
            .key("inspector.top_bar")
            .w_full()
            .px(2.0)
            .gap(8.0)
            .center_y()
            .child(live_left)
            .child(refresh_btn)
            .child(copy_btn),
    );

    // 4-tile summary stats bar (Total / Live / Errors / Slow)
    root = root.child(
        row()
            .key("inspector.stats")
            .w_full()
            .gap(3.0)
            .child(stat_tile(
                sc,
                "Flows",
                total.to_string(),
                sc.card,
                row_corners(0, 4, 20.0, 4.0),
            ))
            .child(stat_tile(
                sc,
                "Live",
                running.to_string(),
                if running > 0 {
                    sc.accent.subtle
                } else {
                    sc.card
                },
                row_corners(1, 4, 20.0, 4.0),
            ))
            .child(stat_tile(
                sc,
                "Errors",
                failed.to_string(),
                if failed > 0 {
                    sc.danger.subtle
                } else {
                    sc.card
                },
                row_corners(2, 4, 20.0, 4.0),
            ))
            .child(stat_tile(
                sc,
                "Slow",
                slow.to_string(),
                if slow > 0 { sc.warning.subtle } else { sc.card },
                row_corners(3, 4, 20.0, 4.0),
            )),
    );

    // Pill search bar (`PillSearch` parity)
    let mut search_bar = row()
        .key("inspector.search.box")
        .w_full()
        .h(46.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .radius(23.0)
        .fill(sc.surface_container_high)
        .child(lucide(Icon::Search, 18.0, sc.on_surface_variant))
        .child(
            text_input(&s.inspector_search, ty::BODY_LARGE)
                .key("inspector.search")
                .label("Search flows, lines, fields")
                .single_line()
                .grow(1.0)
                .shrink()
                .h(24.0)
                .placeholder(
                    "Search flows, lines, fields",
                    sc.on_surface_variant.alpha(0.6),
                )
                .color(sc.on_surface)
                .caret(sc.primary, sc.accent.subtle)
                .on_edit(|s: &mut AppState| &mut s.inspector_search),
        );
    if !s.inspector_search.text.is_empty() {
        search_bar = search_bar.child(
            el().key("inspector.search.clear")
                .role("button")
                .label("Clear search")
                .size(28.0, 28.0)
                .radius(14.0)
                .center()
                .focusable(true)
                .on_press(|s: &mut AppState| s.inspector_search.replace_text(""))
                .child(lucide(Icon::X, 15.0, sc.on_surface_variant)),
        );
    }
    root = root.child(search_bar);

    // Level & Outcome filter chips (`ChipRow`)
    let mut chips = row().key("inspector.chips").gap(8.0).center_y();
    let levels = [
        (0usize, "All", "trace"),
        (1usize, "Info", "info"),
        (2usize, "Warn", "warn"),
        (3usize, "Error", "error"),
    ];
    for (idx, lbl, tag) in levels {
        let on = s.inspector_level == idx;
        chips = chips.child(
            pick_chip(
                sc,
                format!("inspector.level.{tag}"),
                lbl,
                None,
                on,
                idx == 3,
            )
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.inspector_level = idx;
            }),
        );
    }

    chips = chips.child(chip_divider(sc));

    let slow_label = format!("Slow ≥ {}", duration_text(slow_ms));
    let outcomes: [(usize, String, &'static str, Option<u32>, bool); 4] = [
        (0, "All".into(), "any", None, false),
        (1, "Errors".into(), "failed", Some(failed), failed > 0),
        (2, slow_label, "slow", Some(slow), false),
        (3, "Live".into(), "running", Some(running), false),
    ];
    for (idx, lbl, tag, cnt, danger) in outcomes {
        let on = s.inspector_filter == idx;
        chips = chips.child(
            pick_chip(sc, format!("inspector.filter.{tag}"), lbl, cnt, on, danger).on_press(
                move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    if idx != 0 && s.inspector_filter == idx {
                        s.inspector_filter = 0;
                    } else {
                        s.inspector_filter = idx;
                    }
                },
            ),
        );
    }

    root = root.child(
        el().w_full()
            .scroll_x()
            .scroll_x_wheel(true)
            .child(chips.pr(8.0)),
    );

    let Some(shown) = list else {
        return root.child(empty_state(
            sc,
            "inspector.no_logview",
            Icon::Terminal,
            "Inspector unavailable",
            "Log capture hasn't started yet.",
        ));
    };

    if shown.flows.is_empty() {
        if shown.total == 0 {
            return root.child(
                empty_state(
                    sc,
                    "inspector.empty",
                    Icon::SquareActivity,
                    "No flows yet",
                    "Flows appear here as the app works.",
                )
                .child(
                    button(
                        sc,
                        "inspector.empty.refresh",
                        "Check logs",
                        Some(Icon::RefreshCw),
                        ButtonKind::Tonal,
                    )
                    .mt(8.0)
                    .on_press(|s: &mut AppState| {
                        if let Some(lv) = &s.log_view {
                            lv.poll();
                        }
                    }),
                ),
            );
        }
        return root.child(
            empty_state(
                sc,
                "inspector.nomatch",
                Icon::Search,
                "No flows match",
                "Try another word, a lower level or another outcome.",
            )
            .child(
                button(
                    sc,
                    "inspector.reset_filters",
                    "Reset filters",
                    Some(Icon::RotateCcw),
                    ButtonKind::Tonal,
                )
                .mt(8.0)
                .on_press(|s: &mut AppState| {
                    s.inspector_search.replace_text("");
                    s.inspector_level = 0;
                    s.inspector_filter = 0;
                }),
            ),
        );
    }

    // Group flows by time band (preserving newest-first order)
    let now = s.now_ms;
    let mut bands: Vec<(String, Vec<&FlowSummary>)> = Vec::new();
    for f in &shown.flows {
        let band = band_of_flow(f, now);
        if let Some((_, members)) = bands.iter_mut().find(|(b, _)| *b == band) {
            members.push(f);
        } else {
            bands.push((band, vec![f]));
        }
    }

    let mut list_col = col().key("inspector.flows").w_full().gap(2.0);
    for (gi, (band, members)) in bands.into_iter().enumerate() {
        let band_failed = members
            .iter()
            .filter(|f| f.state == FlowState::Failed)
            .count();
        let mut hdr = row()
            .key(format!("inspector.band.{band}"))
            .w_full()
            .px(6.0)
            .pt(if gi == 0 { 4.0 } else { 14.0 })
            .pb(6.0)
            .gap(8.0)
            .center_y();
        if band == RUNNING_BAND {
            hdr = hdr.child(live_dot(sc.accent.base));
        }
        hdr = hdr
            .child(text(band).sp(ty::TITLE_SMALL_EMPH).color(sc.on_surface))
            .child(
                text(format!("{}", members.len()))
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.on_surface_variant),
            );
        if band_failed > 0 {
            hdr = hdr.child(
                text(format!("· {band_failed} failed"))
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.danger.base),
            );
        }
        list_col = list_col.child(hdr);

        let n = members.len();
        for (i, f) in members.into_iter().enumerate() {
            list_col = list_col.child(flow_card(f, now, segmented_corners(i, n, 24.0, 4.0), sc));
        }
    }

    root.child(list_col)
}

fn flow_card(f: &FlowSummary, now: i64, corners: [f32; 4], sc: Scheme) -> El {
    let running = f.state == FlowState::Running;
    let flow_id = f.id.clone();

    let mut center = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(f.name.clone())
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface)
                .truncate(),
        )
        .child(
            text(format!(
                "{} · {} · {} lines",
                clock_hms(f.start_t),
                short_id(&f.id),
                f.lines
            ))
            .sp(ty::BODY_SMALL)
            .color(sc.on_surface_variant)
            .truncate(),
        );

    let outcome = (f.state == FlowState::Failed)
        .then(|| f.outcome.as_deref())
        .flatten();
    let quiet = match f.state {
        FlowState::Cancelled => Some("cancelled"),
        FlowState::CutOff => Some("cut off"),
        _ => None,
    };

    if f.route.is_some() || f.fallback.is_some() || outcome.is_some() || quiet.is_some() {
        let mut pills = row().flex_wrap().mt(4.0).gap(5.0).center_y();
        if let Some(route) = &f.route {
            let tone = (f.source == Some(DataSource::Vitian)).then_some(sc.accent);
            pills = pills.child(flow_pill(
                sc,
                route.clone(),
                tone,
                Some(route_icon(f.route_kind, f.source)),
            ));
        }
        if f.fallback.is_some() {
            pills = pills.child(flow_pill(
                sc,
                "Fallback",
                Some(sc.warning),
                Some(Icon::TriangleAlert),
            ));
        }
        if let Some(out) = outcome {
            pills = pills.child(flow_pill(sc, out, Some(sc.danger), None));
        }
        if let Some(q) = quiet {
            pills = pills.child(flow_pill(sc, q, None, None));
        }
        center = center.child(pills);
    }

    if let Some(warn) = &f.last_warning {
        center = center.child(
            text(warn.clone())
                .sp(ty::BODY_SMALL)
                .color(if f.state == FlowState::Failed {
                    sc.danger.base
                } else {
                    sc.warning.base
                })
                .mt(3.0)
                .truncate(),
        );
    }

    let dur_str = match f.ms {
        Some(ms) => Some(duration_text(ms)),
        None if running => Some(duration_text((now - f.start_t).max(0))),
        None => None,
    };
    let mut right = col().items_end().gap(6.0);
    if let Some(d) = dur_str {
        right = right.child(text(d).sp(ty::LABEL_LARGE_EMPH).color(
            if f.state == FlowState::Failed {
                sc.danger.base
            } else if f.slow {
                sc.warning.base
            } else {
                sc.on_surface
            },
        ));
    }
    right = right.child(duration_bar(f, sc));

    row()
        .key(format!("inspector.flow.{}", f.id))
        .role("button")
        .label(format!("{} {}", f.name, flow_head(f.state)))
        .focusable(true)
        .w_full()
        .px(12.0)
        .py(11.0)
        .gap(12.0)
        .center_y()
        .corners(corners)
        .fill(if running { sc.accent.subtle } else { sc.card })
        .press_scale(0.985)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            if let Some(lv) = &s.log_view {
                lv.poll();
            }
            s.inspector_flow_id = Some(flow_id.clone());
            s.inspector_flow_search.replace_text("");
            s.push(SubScreen::InspectorFlow);
        })
        .child(flow_glyph(f.state, 38.0, sc))
        .child(center)
        .child(right)
}

// ---------------------------------------------------------------------------------------------
// 2. Flow detail (`FlowScreen.kt`)

pub fn flow_view(s: &AppState, sc: Scheme) -> El {
    let Some(flow_id) = s.inspector_flow_id.clone() else {
        return empty_state(
            sc,
            "flow.none",
            Icon::Terminal,
            "No flow selected",
            "Pick a flow from the inspector to view its structured log lines.",
        )
        .child(
            button(
                sc,
                "flow.open_inspector",
                "Open inspector",
                Some(Icon::SquareActivity),
                ButtonKind::Tonal,
            )
            .mt(8.0)
            .on_press(|s: &mut AppState| s.push(SubScreen::Inspector)),
        );
    };

    let min_level = level_from_idx(s.inspector_level);
    let source = source_from_idx(s.inspector_source);
    let detail: Option<FlowDetail> = s
        .log_view
        .as_ref()
        .and_then(|lv| lv.flow(flow_id.clone(), min_level, String::new(), source, s.boot_ms));

    let Some(detail) = detail else {
        return empty_state(
            sc,
            "flow.missing",
            Icon::Terminal,
            "Flow not in buffer",
            "This flow rotated out of the recent log buffer.",
        )
        .child(
            button(
                sc,
                "flow.back_inspector",
                "Back to inspector",
                Some(Icon::ArrowLeft),
                ButtonKind::Tonal,
            )
            .mt(8.0)
            .on_press(|s: &mut AppState| s.pop()),
        );
    };

    let sum = &detail.summary;
    let now = s.now_ms;
    let running = sum.state == FlowState::Running;
    let q_lower = s.inspector_flow_search.text.trim().to_lowercase();
    let filtered_lines: Vec<&LogLine> = if q_lower.is_empty() {
        detail.lines.iter().collect()
    } else {
        detail
            .lines
            .iter()
            .filter(|l| {
                l.msg.to_lowercase().contains(&q_lower)
                    || l.src.to_lowercase().contains(&q_lower)
                    || level_name(l.level).to_lowercase().contains(&q_lower)
                    || l.flow
                        .as_deref()
                        .is_some_and(|f| f.to_lowercase().contains(&q_lower))
                    || l.fields.iter().any(|(k, v)| {
                        k.to_lowercase().contains(&q_lower) || v.to_lowercase().contains(&q_lower)
                    })
            })
            .collect()
    };

    let last_tick = detail.ticks.iter().map(|t| t.offset_ms).max().unwrap_or(0);
    let total_ms = sum
        .ms
        .unwrap_or_else(|| {
            if running {
                (now - sum.start_t).max(0)
            } else {
                last_tick
            }
        })
        .max(last_tick)
        .max(1);

    let mut root = col()
        .key(format!("flow-screen-{flow_id}"))
        .w_full()
        .gap(12.0);

    // Header meta row: flow name + short id + started clock + Refresh & Copy flow buttons
    let copy_id = flow_id.clone();
    let copy_lines_payload: String = filtered_lines
        .iter()
        .map(|l| line_text(l))
        .collect::<Vec<_>>()
        .join("\n");
    let copy_count = filtered_lines.len();

    root = root.child(
        row()
            .w_full()
            .px(2.0)
            .gap(8.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(sum.name.clone())
                            .sp(ty::TITLE_MEDIUM_EMPH)
                            .color(sc.on_surface)
                            .truncate(),
                    )
                    .child(
                        text(format!(
                            "{} · started {}",
                            short_id(&flow_id),
                            clock_hms(sum.start_t)
                        ))
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .truncate(),
                    ),
            )
            .child(
                compact_action_pill(sc, "flow.refresh", "Refresh", Icon::RefreshCw, None).on_press(
                    |s: &mut AppState, tx: &mut rune::Tx| {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        if let Some(lv) = &s.log_view {
                            lv.poll();
                        }
                    },
                ),
            )
            .child(
                compact_action_pill(sc, "flow.copy", "Copy flow", Icon::Copy, Some(sc.accent))
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        if copy_lines_payload.is_empty() {
                            s.show_toast("No lines to copy", None, ToastKind::Neutral);
                        } else {
                            s.copy_text(
                                &copy_lines_payload,
                                &format!("Copied {copy_count} lines of {}", short_id(&copy_id)),
                            );
                        }
                    }),
            ),
    );

    // SummaryCard (`FlowScreen.kt` parity)
    let head_title = if sum.state == FlowState::Failed {
        match &sum.outcome {
            Some(out) => format!("{} · {out}", flow_head(sum.state)),
            None => flow_head(sum.state).into(),
        }
    } else {
        flow_head(sum.state).into()
    };
    let mut pills = row().flex_wrap().gap(6.0).center_y();
    if let Some(route) = &sum.route {
        let tone = (sum.source == Some(DataSource::Vitian)).then_some(sc.accent);
        pills = pills.child(flow_pill(
            sc,
            route.clone(),
            tone,
            Some(route_icon(sum.route_kind, sum.source)),
        ));
    } else {
        pills = pills.child(flow_pill(sc, "No VTOP call", None, None));
    }
    if let Some(fb) = &sum.fallback {
        pills = pills.child(flow_pill(
            sc,
            fb.clone(),
            Some(sc.warning),
            Some(Icon::TriangleAlert),
        ));
    }
    pills = pills.child(flow_pill(sc, format!("{} lines", sum.lines), None, None));
    if running {
        pills = pills.child(status_chip("Live", sc.accent, false, sc.card));
    }

    let summary_card =
        section_card(sc, "flow.summary")
            .gap(10.0)
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(flow_glyph(sum.state, 40.0, sc))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(head_title)
                                    .sp(ty::TITLE_MEDIUM_EMPH)
                                    .color(if sum.state == FlowState::Failed {
                                        sc.danger.base
                                    } else {
                                        sc.on_surface
                                    })
                                    .truncate(),
                            )
                            .child(
                                text(sum.last_warning.clone().unwrap_or_else(|| {
                                    format!("{} lines · no warnings", sum.lines)
                                }))
                                .sp(ty::BODY_SMALL)
                                .color(if sum.last_warning.is_some() {
                                    sc.warning.base
                                } else {
                                    sc.on_surface_variant
                                })
                                .wrap()
                                .max_lines(2),
                            ),
                    )
                    .child(
                        text(duration_text(total_ms))
                            .sp(ty::HEADLINE_SMALL_EMPH)
                            .color(sc.on_surface),
                    ),
            )
            .child(pills)
            .child(flow_timeline_bar(&detail.ticks, total_ms, sc))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text("0").sp(ty::LABEL_SMALL).color(sc.on_surface_variant))
                    .child(
                        text(duration_text(total_ms))
                            .sp(ty::LABEL_SMALL)
                            .color(sc.on_surface_variant),
                    ),
            );
    root = root.child(summary_card);

    // Live search bar (`FlowScreen.kt:81` PillSearch parity)
    let mut flow_search_bar = row()
        .key("inspector.flow.search.box")
        .w_full()
        .h(42.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .radius(21.0)
        .fill(sc.surface_container_high)
        .child(lucide(Icon::Search, 16.0, sc.on_surface_variant))
        .child(
            text_input(&s.inspector_flow_search, ty::BODY_MEDIUM)
                .key("inspector.flow.search")
                .label("Search this flow")
                .single_line()
                .grow(1.0)
                .shrink()
                .h(22.0)
                .placeholder("Search this flow", sc.on_surface_variant.alpha(0.6))
                .color(sc.on_surface)
                .caret(sc.primary, sc.accent.subtle)
                .on_edit(|s: &mut AppState| &mut s.inspector_flow_search),
        );
    if !s.inspector_flow_search.text.is_empty() {
        flow_search_bar = flow_search_bar.child(
            el().key("inspector.flow.search.clear")
                .role("button")
                .label("Clear flow search")
                .size(26.0, 26.0)
                .radius(13.0)
                .center()
                .focusable(true)
                .on_press(|s: &mut AppState| s.inspector_flow_search.replace_text(""))
                .child(lucide(Icon::X, 14.0, sc.on_surface_variant)),
        );
    }
    root = root.child(flow_search_bar);

    // Source (`All`/`App`/`Core` -> `Both`/`Kotlin`/`Rust`) + Level filter chips
    let mut chips = row().key("flow.chips").gap(8.0).center_y();
    let sources = [
        (0usize, "All", "both"),
        (1usize, "App", "kotlin"),
        (2usize, "Core", "rust"),
    ];
    for (idx, lbl, tag) in sources {
        let on = s.inspector_source == idx;
        chips = chips.child(
            pick_chip(sc, format!("flow.source.{tag}"), lbl, None, on, false).on_press(
                move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.inspector_source = idx;
                },
            ),
        );
    }
    chips = chips.child(chip_divider(sc));
    let levels = [
        (0usize, "All", "trace"),
        (1usize, "Info", "info"),
        (2usize, "Warn", "warn"),
        (3usize, "Error", "error"),
    ];
    for (idx, lbl, tag) in levels {
        let on = s.inspector_level == idx;
        chips = chips.child(
            pick_chip(sc, format!("flow.level.{tag}"), lbl, None, on, idx == 3).on_press(
                move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.inspector_level = idx;
                },
            ),
        );
    }
    root = root.child(
        el().w_full()
            .scroll_x()
            .scroll_x_wheel(true)
            .child(chips.pr(8.0)),
    );

    if filtered_lines.is_empty() {
        return root.child(
            empty_state(
                sc,
                "flow.empty_lines",
                Icon::Search,
                "No lines match",
                if q_lower.is_empty() {
                    "Try All levels or All sources."
                } else {
                    "Try clearing your search, or switch to All levels and sources."
                },
            )
            .child(
                button(
                    sc,
                    "flow.reset_filters",
                    "Show all lines",
                    Some(Icon::RotateCcw),
                    ButtonKind::Tonal,
                )
                .mt(8.0)
                .on_press(|s: &mut AppState| {
                    s.inspector_source = 0;
                    s.inspector_level = 0;
                    s.inspector_flow_search.replace_text("");
                }),
            ),
        );
    }

    // Structured timeline rows (`LineRow` + `GapRow`)
    let mut lines_col = col().key("flow.lines").w_full().gap(4.0);
    for (i, line) in filtered_lines.iter().enumerate() {
        if i > 0 {
            let gap = line.t - filtered_lines[i - 1].t;
            if gap >= GAP_MS {
                lines_col = lines_col.child(gap_row(i, gap, sc));
            }
        }
        lines_col = lines_col.child(log_line_row(i, line, line.t - sum.start_t, sc));
    }

    if running {
        lines_col = lines_col.child(
            row()
                .w_full()
                .pl(58.0)
                .pt(8.0)
                .gap(8.0)
                .center_y()
                .child(live_dot(sc.accent.base))
                .child(
                    text("Live · new lines appear as they arrive")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant),
                ),
        );
    }

    root.child(lines_col)
}

fn flow_timeline_bar(ticks: &[FlowTick], total: i64, sc: Scheme) -> El {
    let w = (sc.content_w - 32.0).max(200.0);
    let h = 18.0_f32;
    let mid = h * 0.5;
    let mut sh = Shape::new().fill(
        rect_pts(0.0, mid - 2.0, w, 4.0),
        sc.surface_container_highest,
    );
    let tick_w = 3.0_f32;
    let denom = total.max(1) as f32;
    for tick in ticks {
        let big = tick.level >= LogLevel::Warn;
        let th = if big { 16.0 } else { 11.0 };
        let tw = if big { tick_w * 1.35 } else { tick_w };
        let frac = (tick.offset_ms as f32 / denom).clamp(0.0, 1.0);
        let x = ((w - tw) * frac).clamp(0.0, (w - tw).max(0.0));
        let col = level_color(tick.level, tick.route, sc);
        sh = sh.fill(rect_pts(x, mid - th * 0.5, tw, th), col);
    }
    el().w_full()
        .h(h)
        .radius(4.0)
        .clip_rounded(4.0)
        .child(canvas(sh.view_box(w, h)).w_full().h(h))
}

fn gap_row(idx: usize, gap_ms: i64, sc: Scheme) -> El {
    row()
        .key(format!("flow.gap.{idx}"))
        .w_full()
        .py(4.0)
        .gap(8.0)
        .center_y()
        .child(el().w(52.0))
        .child(
            el().w(10.0).center().child(
                el().w(2.0)
                    .h(14.0)
                    .radius(1.0)
                    .fill(sc.outline_variant.alpha(0.6)),
            ),
        )
        .child(lucide(Icon::Hourglass, 12.0, sc.on_surface_variant))
        .child(
            text(format!("{} later", duration_text(gap_ms)))
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant),
        )
}

fn log_line_row(idx: usize, line: &LogLine, offset_ms: i64, sc: Scheme) -> El {
    let dot_col = level_color(line.level, line.route, sc);
    let card_fill = if line.level == LogLevel::Error {
        sc.danger.subtle
    } else if line.level == LogLevel::Warn {
        sc.warning.subtle
    } else if line.route {
        sc.accent.subtle
    } else {
        sc.card
    };

    let (origin_char, origin_tone) = match line.origin {
        LogOrigin::Kotlin => ("A", sc.accent),
        LogOrigin::Rust => ("C", sc.lab),
    };
    let origin_badge = el()
        .size(18.0, 18.0)
        .radius(5.0)
        .fill(origin_tone.subtle)
        .center()
        .child(
            text(origin_char)
                .sp(ty::NAV_LABEL_ACTIVE)
                .color(origin_tone.on_subtle),
        );

    let level_badge: Option<El> = if line.level == LogLevel::Error {
        Some(flow_pill(sc, "ERROR", Some(sc.danger), None))
    } else if line.level == LogLevel::Warn {
        Some(flow_pill(sc, "WARN", Some(sc.warning), None))
    } else if line.route {
        Some(flow_pill(sc, "ROUTE", Some(sc.accent), Some(Icon::Zap)))
    } else if line.level == LogLevel::Info {
        None
    } else {
        Some(flow_pill(
            sc,
            level_name(line.level),
            Some(sc.neutral),
            None,
        ))
    };

    let mut header = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(origin_badge)
        .child(
            text(line.src.clone())
                .sp(ty::LABEL_MEDIUM.family(Family::SystemMono))
                .color(sc.on_surface_variant)
                .truncate()
                .grow(1.0)
                .shrink(),
        );
    if let Some(badge) = level_badge {
        header = header.child(badge);
    }

    let quiet = line.level <= LogLevel::Debug;
    let mut card = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .px(10.0)
        .py(8.0)
        .gap(4.0)
        .radius(14.0)
        .fill(card_fill)
        .child(header)
        .child(
            text(line.msg.clone())
                .sp(if quiet {
                    ty::BODY_SMALL.family(Family::SystemMono)
                } else {
                    ty::BODY_MEDIUM.family(Family::SystemMono)
                })
                .color(if quiet {
                    sc.on_surface_variant
                } else {
                    sc.on_surface
                })
                .wrap(),
        );

    if !line.fields.is_empty() {
        let mut entries: Vec<(&String, &String)> = line.fields.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        let mut fields_row = row().flex_wrap().mt(2.0).gap(4.0);
        for (k, v) in entries {
            fields_row = fields_row.child(
                row()
                    .px(6.0)
                    .py(2.0)
                    .gap(4.0)
                    .radius(6.0)
                    .fill(sc.surface_container_highest)
                    .child(
                        text(k.clone())
                            .sp(ty::LABEL_SMALL.family(Family::SystemMono))
                            .color(sc.on_surface_variant),
                    )
                    .child(
                        text(v.clone())
                            .sp(ty::LABEL_SMALL.family(Family::SystemMono))
                            .color(sc.on_surface)
                            .truncate(),
                    ),
            );
        }
        card = card.child(fields_row);
    }

    let copy_line = line_text(line);
    let copy_preview = format!("{}: {}", line.src, line.msg);
    let card_btn = card
        .key(format!("flow.line.{idx}"))
        .role("button")
        .label(copy_preview)
        .focusable(true)
        .press_scale(0.99)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.copy_text(&copy_line, "Log line copied");
        });

    row()
        .w_full()
        .gap(6.0)
        .items_stretch()
        .child(
            el().w(52.0).pt(10.0).child(
                text(offset_text(offset_ms))
                    .sp(ty::LABEL_SMALL.family(Family::SystemMono))
                    .color(if offset_ms <= 0 {
                        sc.on_surface_variant.alpha(0.55)
                    } else {
                        sc.on_surface_variant
                    })
                    .align(Align::End)
                    .w_full(),
            ),
        )
        .child(
            col()
                .w(12.0)
                .items_center()
                .pt(12.0)
                .gap(2.0)
                .child(el().size(9.0, 9.0).radius(4.5).fill(dot_col))
                .child(
                    el().w(2.0)
                        .grow(1.0)
                        .min_h(8.0)
                        .radius(1.0)
                        .fill(sc.outline_variant.alpha(0.55)),
                ),
        )
        .child(card_btn)
}

// ---------------------------------------------------------------------------------------------
// Shared Run Hero & Run Card (`RunHero.kt`, `RunCard.kt`, `RunDetails.kt`)

fn run_outcome_badge(run: &Run, sc: Scheme) -> (&'static str, Tone, Icon, bool) {
    if run.running {
        ("Running", sc.accent, Icon::RefreshCw, false)
    } else if run.failed {
        ("Failed", sc.danger, Icon::X, true)
    } else if run.waiting {
        ("Waiting OTP", sc.warning, Icon::Mail, true)
    } else if !run.steps.is_empty() && run.steps.iter().all(|s| s.state == StepState::Skipped) {
        ("Skipped", sc.neutral, Icon::Minus, false)
    } else if !run.steps.is_empty() && run.steps.iter().all(|s| s.state == StepState::Cached) {
        ("Cached", sc.neutral, Icon::History, false)
    } else if run.quiet {
        ("Quiet", sc.neutral, Icon::Check, false)
    } else {
        ("Done", sc.success, Icon::Check, true)
    }
}

fn run_summary_text(run: &Run, now: i64, sc: Scheme) -> (String, Color) {
    let muted = sc.on_surface_variant;
    let Some(last) = run.steps.last() else {
        return ("No steps recorded".into(), muted);
    };
    let routine = run
        .steps
        .iter()
        .all(|s| matches!(s.state, StepState::Cached | StepState::Skipped));
    if run.failed {
        (
            last.reason
                .clone()
                .unwrap_or_else(|| "Didn't finish".into()),
            sc.danger.base,
        )
    } else if run.waiting {
        (
            last.reason
                .clone()
                .unwrap_or_else(|| "Waiting for the OTP".into()),
            sc.warning.base,
        )
    } else if run.steps.iter().all(|s| s.state == StepState::Skipped) {
        let msg = match &last.reason {
            Some(r) => format!("Skipped · {r}"),
            None => "Skipped".into(),
        };
        (msg, muted)
    } else if routine && !run.running {
        ("Loaded from phone".into(), muted)
    } else if last.state == StepState::Done && last.label.ends_with("notified") {
        (last.label.clone(), sc.success.base)
    } else if run.quiet {
        (last.label.clone(), muted)
    } else {
        let steps = real_steps(run);
        let n = steps.len();
        let (_, dur) = run_span(run, now);
        (
            format!(
                "{n} step{} · {}",
                if n == 1 { "" } else { "s" },
                duration_text(dur)
            ),
            muted,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunOpenSet {
    SyncHistory,
    Activity,
}

fn toggle_run_open(s: &mut AppState, set: RunOpenSet, id: &str) {
    let target = match set {
        RunOpenSet::SyncHistory => &mut s.sync_history_open,
        RunOpenSet::Activity => &mut s.activity_open,
    };
    if !target.remove(id) {
        target.insert(id.to_string());
    }
}

pub(crate) fn live_run_hero(
    run: &Run,
    now: i64,
    use_24h: bool,
    has_otp: bool,
    open_set: RunOpenSet,
    is_open: bool,
    sc: Scheme,
) -> El {
    let waiting = run.waiting;
    let steps = real_steps(run);
    let sub = if waiting {
        steps
            .last()
            .and_then(|s| s.reason.clone())
            .unwrap_or_else(|| "Check your mail for the code".into())
    } else {
        let current = run
            .steps
            .iter()
            .rev()
            .find(|s| s.state == StepState::Running);
        let done = steps
            .iter()
            .filter(|s| matches!(s.state, StepState::Done | StepState::Cached))
            .count();
        let mut parts: Vec<String> = Vec::new();
        if let Some(cur) = current {
            parts.push(cur.reason.clone().unwrap_or_else(|| cur.label.clone()));
        }
        if steps.len() > 1 {
            parts.push(format!("{done} of {} done", steps.len()));
        }
        parts.join(" · ")
    };

    let bg = if waiting {
        sc.warning.subtle
    } else {
        sc.accent.subtle
    };
    let fg = if waiting {
        sc.warning.on_subtle
    } else {
        sc.accent.on_subtle
    };
    let badge_bg = if waiting {
        sc.warning.base
    } else {
        sc.accent.base
    };
    let toggle_id = run.id.clone();

    let watermark = expressive_badge(BadgeShape::Cookie9, 180.0, badge_bg.alpha(0.11), el())
        .absolute(sc.content_w - 130.0, -64.0)
        .inert();

    // Proportional step track (`HeroTrack`)
    let (_, total) = run_span(run, now);
    let total_f = total.max(1) as f32;
    let mut track = row().w_full().h(8.0).gap(3.0);
    for st in &steps {
        let w = (step_ms(st, now) as f32).max(total_f * 0.12).max(1.0);
        track = track.child(
            el().grow(w)
                .shrink()
                .h(8.0)
                .radius(4.0)
                .fill(step_color(st.state, sc)),
        );
    }
    if waiting {
        track = track.child(
            el().grow(total_f * 0.25)
                .shrink()
                .h(8.0)
                .radius(4.0)
                .fill(fg.alpha(0.16)),
        );
    }

    let mut header = col()
        .role("button")
        .label(format!(
            "{} {}",
            run.title,
            if waiting {
                "Waiting for OTP"
            } else {
                "Running"
            }
        ))
        .focusable(true)
        .w_full()
        .gap(10.0)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            toggle_run_open(s, open_set, &toggle_id);
        })
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    44.0,
                    badge_bg.alpha(0.20),
                    lucide(
                        if waiting { Icon::Mail } else { Icon::RefreshCw },
                        20.0,
                        badge_bg,
                    ),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(if waiting {
                                "Waiting for the OTP"
                            } else {
                                "Running now"
                            })
                            .sp(ty::LABEL_MEDIUM_SEMI)
                            .color(fg.alpha(0.85)),
                        )
                        .child(
                            text(run.title.clone())
                                .sp(ty::TITLE_LARGE_EMPH)
                                .color(sc.on_surface)
                                .truncate(),
                        ),
                )
                .child(
                    col()
                        .items_end()
                        .gap(4.0)
                        .child(
                            text(clock_mm_ss((now - run.start_t).max(0)))
                                .sp(ty::nums(ty::TITLE_SMALL_EMPH))
                                .color(fg),
                        )
                        .child(lucide(
                            if is_open {
                                Icon::ChevronUp
                            } else {
                                Icon::ChevronDown
                            },
                            15.0,
                            fg.alpha(0.75),
                        )),
                ),
        );

    if !sub.is_empty() {
        header = header.child(
            text(sub)
                .sp(ty::BODY_SMALL)
                .color(fg.alpha(0.88))
                .wrap()
                .max_lines(2),
        );
    }
    if !steps.is_empty() {
        header = header.child(track);
    }
    if waiting && has_otp {
        header = header.child(row().mt(2.0).child(status_chip(
            "OTP prompt active",
            sc.warning,
            true,
            sc.card,
        )));
    }

    let mut card = col()
        .key(format!("run.hero.{}", run.id))
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(26.0)
        .clip_rounded(26.0)
        .fill(bg)
        .motion(springs::default_spatial())
        .child(watermark)
        .child(header);

    if is_open {
        card = card.child(run_details_panel(
            run,
            now,
            use_24h,
            sc.surface.alpha(0.65),
            sc,
        ));
    }
    card
}

struct FoldedHits {
    name: String,
    status: String,
    ok: bool,
    ms: Vec<i64>,
}

fn fold_hits(pages: &[PageHit]) -> Vec<FoldedHits> {
    let mut rows: Vec<FoldedHits> = Vec::new();
    for hit in pages {
        if let Some(last) = rows.last_mut()
            && last.name == hit.name
            && last.ok
            && hit.ok
        {
            if let Some(m) = hit.ms {
                last.ms.push(m);
            }
            continue;
        }
        rows.push(FoldedHits {
            name: hit.name.clone(),
            status: hit.status.clone(),
            ok: hit.ok,
            ms: hit.ms.into_iter().collect(),
        });
    }
    rows
}

/// Expanded per-step & per-page details inside a `RunCard` (`RunDetails.kt` parity).
fn run_details_panel(run: &Run, now: i64, use_24h: bool, bg: Color, sc: Scheme) -> El {
    let (from, total) = run_span(run, now);
    let flow_id = run.id.clone();

    let kind_icon = match run.kind {
        RunKind::Background => Icon::RefreshCw,
        RunKind::User => Icon::User,
    };
    let mut meta_chips = row().flex_wrap().gap(6.0).center_y().child(flow_pill(
        sc,
        trigger_text(run.trigger),
        None,
        Some(kind_icon),
    ));
    if let Some(route) = &run.route {
        let rtone = (run.source == Some(DataSource::Vitian)).then_some(sc.accent);
        meta_chips = meta_chips.child(flow_pill(
            sc,
            route.clone(),
            rtone,
            Some(route_icon(run.route_kind, run.source)),
        ));
    }
    meta_chips = meta_chips.child(flow_pill(
        sc,
        clock_hm(run.start_t, use_24h),
        None,
        Some(Icon::Clock),
    ));
    if !run.running && !run.waiting && total > 0 {
        meta_chips = meta_chips.child(flow_pill(
            sc,
            duration_text(total),
            None,
            Some(Icon::Hourglass),
        ));
    }

    let mut box_el = col()
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(16.0)
        .fill(bg)
        .child(meta_chips);

    if let Some(fb) = &run.fallback {
        box_el = box_el.child(
            row()
                .w_full()
                .px(10.0)
                .py(7.0)
                .gap(8.0)
                .center_y()
                .radius(12.0)
                .fill(sc.warning.subtle)
                .child(lucide(Icon::TriangleAlert, 14.0, sc.warning.base))
                .child(
                    text(fb.clone())
                        .sp(ty::LABEL_MEDIUM)
                        .color(sc.warning.on_subtle)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        );
    }

    let max_hit = run
        .steps
        .iter()
        .flat_map(|s| s.pages.iter().filter_map(|p| p.ms))
        .max()
        .unwrap_or(300)
        .max(300);
    let axis = total.max(1) as f32;

    for st in &run.steps {
        let st_col = step_color(st.state, sc);
        let label = if st.count > 1 {
            format!("{} ×{}", st.label, st.count)
        } else {
            st.label.clone()
        };
        let dur_lbl = if st.state == StepState::WaitingOtp && st.end_t.is_none() {
            "…".into()
        } else {
            duration_text(step_ms(st, now))
        };
        let start_frac = ((st.start_t - from) as f32 / axis).clamp(0.0, 0.96);
        let len_frac = (step_ms(st, now) as f32 / axis).clamp(0.04, 1.0 - start_frac);
        let tail_frac = (1.0 - start_frac - len_frac).max(0.0);

        let mut step_bar = row()
            .w_full()
            .h(5.0)
            .radius(2.5)
            .fill(sc.surface_container_highest);
        if start_frac > 0.005 {
            step_bar = step_bar.child(el().grow(start_frac * 100.0).shrink().h(5.0));
        }
        step_bar = step_bar.child(
            el().grow((len_frac * 100.0).max(4.0))
                .shrink()
                .h(5.0)
                .radius(2.5)
                .fill(if st.state == StepState::WaitingOtp {
                    st_col.alpha(0.55)
                } else {
                    st_col
                }),
        );
        if tail_frac > 0.005 {
            step_bar = step_bar.child(el().grow(tail_frac * 100.0).shrink().h(5.0));
        }

        let mut st_el = col()
            .w_full()
            .gap(4.0)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(el().size(7.0, 7.0).radius(3.5).fill(st_col))
                    .child(
                        text(label)
                            .sp(ty::LABEL_MEDIUM_SEMI)
                            .color(sc.on_surface)
                            .truncate()
                            .grow(1.0)
                            .shrink(),
                    )
                    .child(
                        text(dur_lbl)
                            .sp(ty::nums(ty::LABEL_SMALL))
                            .color(sc.on_surface_variant),
                    ),
            )
            .child(el().w_full().pl(15.0).child(step_bar));

        let why = match st.state {
            StepState::Cached => Some("Shown from saved data on your phone".to_string()),
            StepState::WaitingOtp => Some(
                st.reason
                    .clone()
                    .unwrap_or_else(|| "Waiting for the OTP".into()),
            ),
            _ => st.reason.clone(),
        };
        if let Some(reason) = why {
            st_el = st_el.child(
                text(reason)
                    .sp(ty::LABEL_SMALL)
                    .color(if st.state == StepState::Failed {
                        sc.danger.base
                    } else {
                        sc.on_surface_variant
                    })
                    .pl(15.0)
                    .wrap(),
            );
        }

        for hit in fold_hits(&st.pages) {
            let n = hit.ms.len();
            let avg = (n > 0).then(|| hit.ms.iter().sum::<i64>() / n as i64);
            let hit_lbl = if !hit.ok {
                format!("{} {}", hit.status, hit.name)
            } else if n > 1 {
                format!("{} ×{n}", hit.name)
            } else {
                hit.name
            };
            let share = ((avg.unwrap_or(0) as f32) / (max_hit as f32)).clamp(0.08, 1.0);
            let fill = if hit.ok {
                sc.on_surface_variant.alpha(0.7)
            } else {
                sc.danger.base
            };
            let avg_txt = avg
                .map(|m| {
                    if n > 1 {
                        format!("avg {}", duration_text(m))
                    } else {
                        duration_text(m)
                    }
                })
                .unwrap_or_default();
            st_el = st_el.child(
                row()
                    .w_full()
                    .pl(15.0)
                    .gap(8.0)
                    .center_y()
                    .child(
                        text(hit_lbl)
                            .sp(ty::LABEL_SMALL)
                            .color(if hit.ok {
                                sc.on_surface_variant
                            } else {
                                sc.danger.base
                            })
                            .truncate()
                            .grow(1.0)
                            .shrink(),
                    )
                    .child(
                        row()
                            .w(48.0)
                            .h(4.0)
                            .radius(2.0)
                            .fill(sc.surface_container_highest)
                            .child(
                                el().w((48.0 * share).max(4.0))
                                    .h(4.0)
                                    .radius(2.0)
                                    .fill(fill),
                            ),
                    )
                    .child(
                        text(avg_txt)
                            .sp(ty::nums(ty::LABEL_SMALL))
                            .color(sc.on_surface_variant),
                    ),
            );
        }

        box_el = box_el.child(st_el);
    }

    let total_pages: usize = run.steps.iter().map(|s| s.pages.len()).sum();
    box_el.child(
        row()
            .w_full()
            .pt(4.0)
            .justify_between()
            .center_y()
            .child(
                text(format!(
                    "{total_pages} page{} · {}",
                    if total_pages == 1 { "" } else { "s" },
                    duration_text(total)
                ))
                .sp(ty::nums(ty::LABEL_SMALL))
                .color(sc.on_surface_variant),
            )
            .child(
                compact_action_pill(
                    sc,
                    format!("run.details.{}", run.id),
                    "Details",
                    Icon::SquareActivity,
                    Some(sc.accent),
                )
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    if let Some(lv) = &s.log_view {
                        lv.poll();
                    }
                    s.inspector_flow_id = Some(flow_id.clone());
                    s.inspector_flow_search.replace_text("");
                    s.push(SubScreen::InspectorFlow);
                }),
            ),
    )
}

#[allow(clippy::too_many_arguments)]
fn run_card(
    run: &Run,
    now: i64,
    use_24h: bool,
    container: Color,
    corners: [f32; 4],
    open_set: RunOpenSet,
    is_open: bool,
    sc: Scheme,
) -> El {
    let (badge_lbl, tone, icon, cookie) = run_outcome_badge(run, sc);
    let (summary, summary_col) = run_summary_text(run, now, sc);
    let (_, total) = run_span(run, now);
    let toggle_id = run.id.clone();

    let glyph = if cookie {
        expressive_badge(
            BadgeShape::Cookie9,
            38.0,
            tone.subtle,
            lucide(icon, 18.0, tone.base),
        )
    } else {
        el().size(38.0, 38.0)
            .radius(19.0)
            .fill(tone.subtle)
            .center()
            .child(lucide(icon, 18.0, tone.on_subtle))
    };

    // Mini proportional track (`MiniTrack`)
    let r_steps = real_steps(run);
    let show_mini = !r_steps.is_empty()
        && !r_steps
            .iter()
            .all(|s| matches!(s.state, StepState::Cached | StepState::Skipped));
    let mut sub_row = row().w_full().gap(8.0).center_y();
    if show_mini {
        let total_f = total.max(1) as f32;
        let mut mini = row().w(54.0).h(6.0).gap(2.0);
        for st in &r_steps {
            let w = (step_ms(st, now) as f32).max(total_f * 0.12).max(1.0);
            mini = mini.child(
                el().grow(w)
                    .shrink()
                    .h(6.0)
                    .radius(3.0)
                    .fill(step_color(st.state, sc)),
            );
        }
        sub_row = sub_row.child(mini);
    }
    sub_row = sub_row.child(
        text(summary)
            .sp(ty::BODY_SMALL)
            .color(summary_col)
            .truncate()
            .grow(1.0)
            .shrink(),
    );
    if run.route.is_some() || run.fallback.is_some() {
        let rt_color = if run.source == Some(DataSource::Vitian) {
            sc.accent.base
        } else {
            sc.on_surface_variant
        };
        let mut rt_glyph = el().size(18.0, 18.0).center().child(lucide(
            route_icon(run.route_kind, run.source),
            13.0,
            rt_color,
        ));
        if run.fallback.is_some() {
            rt_glyph = rt_glyph.child(
                el().absolute(11.0, 0.0)
                    .size(7.0, 7.0)
                    .radius(3.5)
                    .fill(sc.warning.base),
            );
        }
        sub_row = sub_row.child(rt_glyph);
    }

    let header = row()
        .role("button")
        .label(format!(
            "{} {badge_lbl}, {}",
            run.title,
            if is_open {
                "collapse"
            } else {
                "expand details"
            }
        ))
        .focusable(true)
        .w_full()
        .gap(12.0)
        .center_y()
        .opacity(if run.quiet && !is_open { 0.72 } else { 1.0 })
        .press_scale(0.99)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            toggle_run_open(s, open_set, &toggle_id);
        })
        .child(glyph)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(run.title.clone())
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(sc.on_surface)
                                .truncate()
                                .grow(1.0)
                                .shrink(),
                        )
                        .child(
                            text(when_text(run.start_t, now, use_24h))
                                .sp(ty::nums(ty::LABEL_SMALL))
                                .color(sc.on_surface_variant),
                        ),
                )
                .child(sub_row),
        )
        .child(lucide(
            if is_open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            },
            16.0,
            sc.on_surface_variant,
        ));

    let mut card = col()
        .key(format!("run.card.{}", run.id))
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(10.0)
        .corners(corners)
        .fill(if run.running {
            sc.accent.subtle
        } else {
            container
        })
        .motion(springs::default_spatial())
        .child(header);

    if is_open {
        card = card.child(run_details_panel(
            run,
            now,
            use_24h,
            sc.surface_container_low,
            sc,
        ));
    }

    card
}

/// Collapsible row folding quiet runs (`ActivitySheet.kt::QuietFold`).
fn quiet_fold_row(
    key: String,
    runs: &[&Run],
    open: bool,
    open_set: RunOpenSet,
    container: Color,
    corners: [f32; 4],
    sc: Scheme,
) -> El {
    let mut titles: Vec<&str> = Vec::new();
    for r in runs {
        if !titles.contains(&r.title.as_str()) {
            titles.push(r.title.as_str());
        }
    }
    let count = runs.len();
    let lead = format!("{count} quiet runs");
    let toggle = key.clone();
    row()
        .key("activity.fold")
        .role("button")
        .label(if open { "Fold" } else { "Unfold" })
        .focusable(true)
        .w_full()
        .pl(12.0)
        .pr(14.0)
        .py(10.0)
        .gap(12.0)
        .center_y()
        .corners(corners)
        .fill(container)
        .on_press(move |s: &mut AppState| toggle_run_open(s, open_set, &toggle))
        .child(
            col()
                .w(38.0)
                .items_center()
                .gap(2.0)
                .child(el().size(7.0, 7.0).radius(3.5).border(1.5, sc.outline))
                .child(el().size(7.0, 7.0).radius(3.5).border(1.5, sc.outline)),
        )
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(lead)
                        .sp(ty::nums(ty::BODY_MEDIUM_500))
                        .color(sc.on_surface.alpha(0.8)),
                )
                .child(
                    text(format!(" · {}", titles.join(", ")))
                        .sp(ty::nums(ty::BODY_MEDIUM))
                        .color(sc.on_surface_variant)
                        .truncate()
                        .shrink(),
                ),
        )
        .child(
            lucide(Icon::ChevronDown, 16.0, sc.on_surface_variant)
                .rotate(if open { std::f32::consts::PI } else { 0.0 })
                .rotate_motion(springs::fast_spatial()),
        )
}

enum GroupEntry<'a> {
    Card(&'a Run),
    Fold {
        id: String,
        runs: Vec<&'a Run>,
        open: bool,
    },
}

#[allow(clippy::too_many_arguments)]
/// `runItems` (`ActivitySheet.kt`): `runs` grouped by when they ended, each group one segmented
/// stack on `container`; with `fold`, 2+ quiet runs in a row fold into one row that opens in place.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grouped_run_list(
    runs: &[&Run],
    now: i64,
    use_24h: bool,
    open_set: RunOpenSet,
    open_ids: &HashSet<String>,
    fold: bool,
    container: Color,
    sc: Scheme,
    key_prefix: &str,
) -> El {
    let mut groups: Vec<(String, Vec<&Run>)> = Vec::new();
    for &r in runs {
        let g = group_of_run(r, now);
        if let Some((_, members)) = groups.iter_mut().find(|(k, _)| *k == g) {
            members.push(r);
        } else {
            groups.push((g, vec![r]));
        }
    }

    let mut stack = col().key(format!("{key_prefix}.runs")).w_full().gap(2.0);
    for (gi, (group, members)) in groups.into_iter().enumerate() {
        let failed = members.iter().filter(|r| r.failed && !r.running).count();
        let mut hdr = row()
            .key(format!("{key_prefix}.group.{group}"))
            .w_full()
            .px(6.0)
            .pt(if gi == 0 { 4.0 } else { 14.0 })
            .pb(6.0)
            .gap(8.0)
            .center_y()
            .child(
                text(group.clone())
                    .sp(ty::TITLE_SMALL_EMPH)
                    .color(sc.on_surface),
            );
        if group != NOW_GROUP {
            hdr = hdr.child(
                text(format!("{}", members.len()))
                    .sp(ty::nums(ty::LABEL_MEDIUM))
                    .color(sc.on_surface_variant),
            );
            if failed > 0 {
                hdr = hdr.child(
                    text(format!("· {failed} failed"))
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.danger.base),
                );
            }
        }
        stack = stack.child(hdr);

        let entries: Vec<GroupEntry<'_>> = if fold {
            let mut streaks: Vec<Vec<&Run>> = Vec::new();
            for r in members {
                if r.quiet
                    && let Some(last) = streaks.last_mut()
                    && last.first().is_some_and(|x| x.quiet)
                {
                    last.push(r);
                } else {
                    streaks.push(vec![r]);
                }
            }
            let mut out = Vec::new();
            for streak in streaks {
                if streak.len() < 2 {
                    out.extend(streak.into_iter().map(GroupEntry::Card));
                    continue;
                }
                let fold_id = format!("fold.{}", streak[0].id);
                let open = open_ids.contains(&fold_id);
                out.push(GroupEntry::Fold {
                    id: fold_id,
                    runs: streak.clone(),
                    open,
                });
                if open {
                    out.extend(streak.into_iter().map(GroupEntry::Card));
                }
            }
            out
        } else {
            members.into_iter().map(GroupEntry::Card).collect()
        };

        let n = entries.len();
        for (i, entry) in entries.into_iter().enumerate() {
            let corners = segmented_corners(i, n, 24.0, 4.0);
            match entry {
                GroupEntry::Card(r) => {
                    let is_open = open_ids.contains(&r.id);
                    stack = stack.child(run_card(
                        r, now, use_24h, container, corners, open_set, is_open, sc,
                    ));
                }
                GroupEntry::Fold { id, runs, open } => {
                    stack = stack.child(quiet_fold_row(
                        id, &runs, open, open_set, container, corners, sc,
                    ));
                }
            }
        }
    }
    stack
}

// ---------------------------------------------------------------------------------------------
// 3. Sync history (`SyncHistoryScreen.kt` + `RunHero.kt`)

pub fn sync_history_view(s: &AppState, sc: Scheme) -> El {
    let health = s
        .core
        .as_ref()
        .map(|c| c.sync_health())
        .unwrap_or_else(|| s.settings.sync_health.clone());
    let runs: Vec<Run> = s
        .log_view
        .as_ref()
        .map(|lv| lv.runs(s.boot_ms, s.otp_prompt.is_some(), s.sync_history_older))
        .unwrap_or_default();

    let bg_enabled = s.settings.background_sync && s.settings.otp_source.is_some();
    let last_finished = runs.iter().find(|r| !r.running);
    let last_text = last_finished
        .map(|r| at_text(r.start_t, s.now_ms, s.use_24h))
        .unwrap_or_else(|| "None yet".into());
    let schedule_text = if bg_enabled {
        let h = s.settings.sync_hours;
        if h == 1 {
            "Every hour".into()
        } else {
            format!("Every {h} hours")
        }
    } else {
        "Manual only".into()
    };

    // SyncHealth RunHero card
    let (hero_bg, hero_tone, hero_icon, hero_badge, hero_title, hero_sub, is_paused) = match &health
    {
        SyncHealth::Paused { reason } => (
            sc.warning.subtle,
            sc.warning,
            Icon::TriangleAlert,
            "Paused",
            "Background sync paused",
            reason.text(),
            true,
        ),
        SyncHealth::Active { otp_misses } => {
            if bg_enabled {
                let sub = if *otp_misses > 0 {
                    format!(
                        "Active · {otp_misses} missed OTP code so far (pauses after 2 in a row)"
                    )
                } else {
                    format!(
                        "Healthy · checks VTOP automatically {}",
                        if s.settings.sync_hours == 1 {
                            "every hour".to_string()
                        } else {
                            format!("every {} hours", s.settings.sync_hours)
                        }
                    )
                };
                (
                    sc.success.subtle,
                    sc.success,
                    Icon::CircleCheck,
                    "Healthy",
                    "Background sync healthy",
                    sub,
                    false,
                )
            } else {
                let sub = if s.settings.otp_source.is_none() {
                    "Sync health is clear. Set up OTP auto-fill in Settings to run periodic checks."
                        .into()
                } else {
                    "Sync health is clear. Turn on Check for changes in Settings for automatic runs."
                        .into()
                };
                (
                    sc.card,
                    sc.accent,
                    Icon::History,
                    "Ready",
                    "Background sync ready",
                    sub,
                    false,
                )
            }
        }
    };

    let watermark = expressive_badge(BadgeShape::Cookie9, 180.0, hero_tone.base.alpha(0.10), el())
        .absolute(sc.content_w - 130.0, -64.0)
        .inert();

    let mut hero_actions = row().flex_wrap().gap(8.0).center_y();
    if is_paused {
        hero_actions = hero_actions.child(
            button(
                sc,
                "sync_history.resume",
                "Resume sync",
                Some(Icon::RefreshCw),
                ButtonKind::Filled,
            )
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                if let Some(core) = &s.core {
                    core.set_sync_health("rune-sync-resume".into(), SyncHealth::OK);
                }
                s.set_setting(SettingChange::SyncHealth {
                    value: SyncHealth::OK,
                });
                s.show_toast("Background sync resumed", None, ToastKind::Success);
            }),
        );
    }
    hero_actions = hero_actions.child(
        button(
            sc,
            "sync_history.sync_now",
            if s.syncing { "Syncing…" } else { "Sync now" },
            Some(Icon::RefreshCw),
            if is_paused {
                ButtonKind::Tonal
            } else {
                ButtonKind::Filled
            },
        )
        .disabled(s.syncing)
        .opacity(if s.syncing { 0.65 } else { 1.0 })
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.refresh_current_page();
        }),
    );

    let hero = col()
        .key("sync_history.hero")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .radius(26.0)
        .clip_rounded(26.0)
        .fill(hero_bg)
        .child(watermark)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    48.0,
                    hero_tone.base.alpha(0.18),
                    lucide(hero_icon, 22.0, hero_tone.base),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .gap(8.0)
                                .center_y()
                                .child(
                                    text(hero_title)
                                        .sp(ty::TITLE_MEDIUM_EMPH)
                                        .color(sc.on_surface)
                                        .truncate()
                                        .grow(1.0)
                                        .shrink(),
                                )
                                .child(status_chip(hero_badge, hero_tone, false, sc.card)),
                        )
                        .child(
                            text(hero_sub)
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        ),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(4.0)
                .child(stat_tile(
                    sc,
                    "Last check",
                    last_text,
                    sc.card
                        .alpha(if is_paused || bg_enabled { 0.80 } else { 1.0 }),
                    row_corners(0, 2, 16.0, 4.0),
                ))
                .child(stat_tile(
                    sc,
                    "Schedule",
                    schedule_text,
                    sc.card
                        .alpha(if is_paused || bg_enabled { 0.80 } else { 1.0 }),
                    row_corners(1, 2, 16.0, 4.0),
                )),
        )
        .child(hero_actions);

    let mut root = col()
        .key("sync-history-screen")
        .w_full()
        .gap(12.0)
        .child(hero);

    // Controls: "Include older sessions" toggle chip + manual log poll
    root = root.child(
        row()
            .key("sync_history.controls")
            .w_full()
            .justify_between()
            .center_y()
            .gap(8.0)
            .child(
                pick_chip(
                    sc,
                    "sync_history.older",
                    "Include older sessions",
                    Some(runs.len() as u32),
                    s.sync_history_older,
                    false,
                )
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.sync_history_older = !s.sync_history_older;
                    if let Some(lv) = &s.log_view {
                        lv.poll();
                    }
                }),
            )
            .child(
                compact_action_pill(sc, "sync_history.refresh", "Refresh", Icon::RefreshCw, None)
                    .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        if let Some(lv) = &s.log_view {
                            lv.poll();
                        }
                    }),
            ),
    );

    if runs.is_empty() {
        return root.child(
            empty_state(
                sc,
                "sync_history.empty",
                Icon::History,
                "No checks yet",
                "Background checks and VTOP sync runs appear here with step-by-step timing.",
            )
            .child(
                button(
                    sc,
                    "sync_history.empty.sync",
                    "Sync now",
                    Some(Icon::RefreshCw),
                    ButtonKind::Tonal,
                )
                .mt(8.0)
                .on_press(|s: &mut AppState| s.refresh_current_page()),
            ),
        );
    }

    let live_id = runs
        .iter()
        .find(|r| r.running || r.waiting)
        .map(|r| r.id.clone());
    if let Some(live) = runs.iter().find(|r| Some(&r.id) == live_id.as_ref()) {
        let is_open = s.sync_history_open.contains(&live.id);
        root = root.child(live_run_hero(
            live,
            s.now_ms,
            s.use_24h,
            s.otp_prompt.is_some(),
            RunOpenSet::SyncHistory,
            is_open,
            sc,
        ));
    }

    let rest: Vec<&Run> = runs
        .iter()
        .filter(|r| Some(&r.id) != live_id.as_ref())
        .collect();

    // Filter chips: All / Problems / Changes (`s.sync_history_filter`)
    let count_all = rest.len() as u32;
    let count_problems = rest.iter().filter(|r| r.failed || r.waiting).count() as u32;
    let count_changes = rest
        .iter()
        .filter(|r| !r.quiet && !r.failed && !r.waiting)
        .count() as u32;
    let filters: [(usize, &'static str, &'static str, u32, bool); 3] = [
        (0, "All", "all", count_all, false),
        (
            1,
            "Problems",
            "problems",
            count_problems,
            count_problems > 0,
        ),
        (2, "Changes", "changes", count_changes, false),
    ];
    let mut filter_row = row().key("sync_history.filters").gap(8.0).center_y();
    for (idx, lbl, tag, cnt, danger) in filters {
        let selected = s.sync_history_filter == idx;
        filter_row = filter_row.child(
            pick_chip(
                sc,
                format!("sync_history.filter.{tag}"),
                lbl,
                Some(cnt),
                selected,
                danger,
            )
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.sync_history_filter = idx;
            }),
        );
    }
    root = root.child(
        el().w_full()
            .scroll_x()
            .scroll_x_wheel(true)
            .child(filter_row.pr(8.0)),
    );

    let filtered: Vec<&Run> = rest
        .into_iter()
        .filter(|r| match s.sync_history_filter {
            1 => r.failed || r.waiting,
            2 => !r.quiet && !r.failed && !r.waiting,
            _ => true,
        })
        .collect();

    if filtered.is_empty() {
        return root.child(
            empty_state(
                sc,
                "sync_history.filtered_empty",
                Icon::History,
                "No matching runs",
                "Try switching back to All to see every check.",
            )
            .child(
                button(
                    sc,
                    "sync_history.filter.reset",
                    "Show all",
                    Some(Icon::RotateCcw),
                    ButtonKind::Tonal,
                )
                .mt(8.0)
                .on_press(|s: &mut AppState| s.sync_history_filter = 0),
            ),
        );
    }

    root.child(grouped_run_list(
        &filtered,
        s.now_ms,
        s.use_24h,
        RunOpenSet::SyncHistory,
        &s.sync_history_open,
        true,
        sc.card,
        sc,
        "sync_history",
    ))
}

// ---------------------------------------------------------------------------------------------
// 4. Activity (`ActivitySheet.kt`)

/// `ActivityScreen` (`ActivitySheet.kt`): the live run pinned on top, filter chips, the runs
/// grouped by when they ended (quiet streaks folded), and "Show older".
pub fn activity_view(s: &AppState, sc: Scheme) -> El {
    let runs: Vec<Run> = s
        .log_view
        .as_ref()
        .map(|lv| lv.runs(s.boot_ms, s.otp_prompt.is_some(), s.activity_older))
        .unwrap_or_default();
    let live_id = runs
        .iter()
        .find(|r| r.running || r.waiting)
        .map(|r| r.id.clone());
    let mut root = col().key("activity-screen").w_full().gap(3.0);
    if let Some(live) = runs.iter().find(|r| Some(&r.id) == live_id.as_ref()) {
        root = root.child(el().w_full().pt(4.0).pb(6.0).child(live_run_hero(
            live,
            s.now_ms,
            s.use_24h,
            s.otp_prompt.is_some(),
            RunOpenSet::Activity,
            s.activity_open.contains(&live.id),
            sc,
        )));
    }
    let rest: Vec<&Run> = runs
        .iter()
        .filter(|r| Some(&r.id) != live_id.as_ref())
        .collect();
    let test = |f: usize, r: &Run| match f {
        1 => r.failed || r.waiting,
        2 => r.kind == RunKind::User,
        3 => r.kind == RunKind::Background,
        _ => true,
    };
    if !rest.is_empty() {
        let mut filter_row = row()
            .key("activity.filters")
            .gap(8.0)
            .center_y()
            .px(4.0)
            .py(2.0);
        for (idx, lbl, tag) in [
            (0, "All", "all"),
            (1, "Needs a look", "look"),
            (2, "Yours", "yours"),
            (3, "Background", "background"),
        ] {
            let n = rest.iter().filter(|r| test(idx, r)).count() as u32;
            filter_row = filter_row.child(
                pick_chip(
                    sc,
                    format!("activity.filter.{tag}"),
                    lbl,
                    Some(n),
                    s.activity_filter == idx,
                    false,
                )
                .on_press(move |s: &mut AppState| s.activity_filter = idx),
            );
        }
        root = root.child(el().w_full().scroll_x().child(filter_row));
    }
    let shown: Vec<&Run> = rest
        .iter()
        .copied()
        .filter(|r| test(s.activity_filter, r))
        .collect();
    if shown.is_empty() {
        let empty = if s.activity_filter != 0 {
            Some("Nothing here")
        } else if live_id.is_none() {
            Some("Nothing yet")
        } else {
            None
        };
        if let Some(t) = empty {
            root = root.child(el().w_full().py(32.0).child(empty_state(
                sc,
                "activity.empty",
                Icon::SquareActivity,
                t,
                "",
            )));
        }
    } else {
        root = root.child(grouped_run_list(
            &shown,
            s.now_ms,
            s.use_24h,
            RunOpenSet::Activity,
            &s.activity_open,
            true,
            sc.card,
            sc,
            "activity",
        ));
    }
    if !s.activity_older {
        root = root.child(
            el().w_full().py(13.0).center().child(
                button(sc, "activity.older", "Show older", None, ButtonKind::Tonal)
                    .on_press(|s: &mut AppState| s.activity_older = true),
            ),
        );
    }
    root
}

// ---------------------------------------------------------------------------------------------
// 5. Server switcher (`DeveloperScreen.kt`)

pub fn server_view(s: &AppState, sc: Scheme) -> El {
    let default_srv = vmate_core::default_server();
    let prod_preset = if default_srv.is_empty() {
        "https://vmate.aster0.dev".to_string()
    } else {
        default_srv.clone()
    };
    let current = s.dev_server_current.trim().to_string();
    let is_custom = !current.is_empty() && current != default_srv;
    let draft = s.dev_server_input.text.trim();
    let draft_valid =
        draft.is_empty() || draft.starts_with("http://") || draft.starts_with("https://");

    let (badge_lbl, badge_tone) = if current.is_empty() {
        ("Local only", sc.neutral)
    } else if is_custom {
        ("Custom", sc.warning)
    } else {
        ("Default", sc.success)
    };

    let mut root = col().key("server-screen").w_full().gap(14.0);

    // Active server status hero card
    let mut active_card = section_card(sc, "server.active")
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    46.0,
                    badge_tone.subtle,
                    lucide(Icon::Server, 21.0, badge_tone.base),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .gap(8.0)
                                .center_y()
                                .child(
                                    text("Active server")
                                        .sp(ty::TITLE_MEDIUM_EMPH)
                                        .color(sc.on_surface),
                                )
                                .child(status_chip(badge_lbl, badge_tone, false, sc.card)),
                        )
                        .child(
                            text(if current.is_empty() {
                                "Not set (local only)".to_string()
                            } else {
                                current.clone()
                            })
                            .sp(ty::BODY_MEDIUM.family(Family::SystemMono))
                            .color(sc.on_surface_variant)
                            .wrap(),
                        ),
                ),
        )
        .child(
            text(
                "Every server call goes here: Convex, e.g. http://127.0.0.1:3210 with adb reverse. A forwarding address made on another server stops working here.",
            )
            .sp(ty::BODY_SMALL)
            .color(sc.on_surface_variant)
            .wrap(),
        );

    let default_display = if default_srv.is_empty() {
        "None compiled (local-only build)".to_string()
    } else {
        default_srv.clone()
    };
    active_card = active_card.child(
        row()
            .w_full()
            .px(12.0)
            .py(9.0)
            .gap(8.0)
            .center_y()
            .radius(14.0)
            .fill(sc.surface_container_low)
            .child(lucide(Icon::Info, 15.0, sc.on_surface_variant))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        text("Default production server")
                            .sp(ty::LABEL_MEDIUM)
                            .color(sc.on_surface_variant),
                    )
                    .child(
                        text(default_display)
                            .sp(ty::BODY_SMALL.family(Family::SystemMono))
                            .color(sc.on_surface)
                            .truncate(),
                    ),
            ),
    );

    if !current.is_empty() {
        let to_copy = current.clone();
        active_card = active_card.child(
            row().w_full().justify_end().child(
                compact_action_pill(
                    sc,
                    "server.copy_current",
                    "Copy active URL",
                    Icon::Copy,
                    None,
                )
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.copy_text(&to_copy, "Server URL copied");
                }),
            ),
        );
    }

    root = root.child(active_card);

    // Editable custom server URL card + quick-fill preset chips + Save / Reset actions
    let mut url_box = row()
        .key("server.url.box")
        .w_full()
        .h(48.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .radius(16.0)
        .fill(sc.surface_container_high)
        .border(
            1.0,
            if draft_valid {
                sc.outline_variant.alpha(0.6)
            } else {
                sc.danger.base
            },
        )
        .child(lucide(Icon::Globe, 18.0, sc.on_surface_variant))
        .child(
            text_input(
                &s.dev_server_input,
                ty::BODY_MEDIUM.family(Family::SystemMono),
            )
            .key("server.url.input")
            .label("Server URL")
            .single_line()
            .grow(1.0)
            .shrink()
            .h(24.0)
            .placeholder("http://127.0.0.1:3210", sc.on_surface_variant.alpha(0.6))
            .color(sc.on_surface)
            .caret(sc.primary, sc.accent.subtle)
            .on_edit(|s: &mut AppState| &mut s.dev_server_input),
        );
    if !s.dev_server_input.text.is_empty() {
        url_box = url_box.child(
            el().key("server.url.clear")
                .role("button")
                .label("Clear URL")
                .size(28.0, 28.0)
                .radius(14.0)
                .center()
                .focusable(true)
                .on_press(|s: &mut AppState| s.dev_server_input.replace_text(""))
                .child(lucide(Icon::X, 15.0, sc.on_surface_variant)),
        );
    }

    let prod_selected = draft == prod_preset;
    let local_selected = draft == "http://127.0.0.1:3210";
    let emu_selected = draft == "http://10.0.2.2:3210";
    let prod_fill = prod_preset.clone();

    let presets = row()
        .key("server.presets")
        .flex_wrap()
        .gap(8.0)
        .child(
            pick_chip(
                sc,
                "server.preset.prod",
                "Production",
                None,
                prod_selected,
                false,
            )
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.dev_server_input.replace_text(&prod_fill);
            }),
        )
        .child(
            pick_chip(
                sc,
                "server.preset.localhost",
                "Localhost 3210",
                None,
                local_selected,
                false,
            )
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.dev_server_input.replace_text("http://127.0.0.1:3210");
            }),
        )
        .child(
            pick_chip(
                sc,
                "server.preset.emulator",
                "Emulator 10.0.2.2",
                None,
                emu_selected,
                false,
            )
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.dev_server_input.replace_text("http://10.0.2.2:3210");
            }),
        );

    let mut form_card = section_card(sc, "server.form")
        .gap(12.0)
        .child(
            text("Server URL")
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface),
        )
        .child(url_box);

    if !draft_valid {
        form_card = form_card.child(
            row()
                .gap(6.0)
                .center_y()
                .child(lucide(Icon::TriangleAlert, 14.0, sc.danger.base))
                .child(
                    text("URL must start with http:// or https://")
                        .sp(ty::BODY_SMALL)
                        .color(sc.danger.base),
                ),
        );
    }

    form_card = form_card
        .child(
            col()
                .gap(6.0)
                .child(
                    text("Quick presets")
                        .sp(ty::LABEL_MEDIUM)
                        .color(sc.on_surface_variant),
                )
                .child(presets),
        )
        .child(
            row()
                .w_full()
                .pt(4.0)
                .gap(8.0)
                .child(
                    button(
                        sc,
                        "server.save",
                        "Save server",
                        Some(Icon::Check),
                        ButtonKind::Filled,
                    )
                    .grow(1.0)
                    .shrink()
                    .disabled(!draft_valid)
                    .opacity(if draft_valid { 1.0 } else { 0.5 })
                    .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.save_dev_server_now();
                    }),
                )
                .child(
                    button(
                        sc,
                        "server.reset",
                        "Reset to default",
                        Some(Icon::RotateCcw),
                        ButtonKind::Outlined,
                    )
                    .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.reset_dev_server_now();
                    }),
                ),
        );

    root.child(form_card)
}
