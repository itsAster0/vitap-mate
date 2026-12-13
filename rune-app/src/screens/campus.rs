//! Campus screens with full Kotlin Compose UI & behaviour parity:
//! - `features/outing/` (`OutingScreen`, `RulesPanel`, editable `GeneralSheet`/`WeekendSheet`,
//!   `RequestCard` with Cancel & Pass actions, and `PassScreen`)
//! - `features/biometric/` (`DateChips`, bounded `DayPicker`, `DayView` with in/out pairing & duration)
//! - `features/docs/` (`MessScreen`/`MessMenuView` with Mon–Sun week strip, Now/Next live highlight,
//!   sheet switcher & timings editor; `DocsScreen` with search, filter, sort, grid & inline preview)
//! - `features/community/` (`CommunityScreen` with top hero, category chips, 1-col & 2-col cards,
//!   inline detail sheet, upvoting, refresh, apply CTA & student note)

use crate::design::{
    AppPaletteId, ButtonKind, Choice, MONTHS, Scheme, SpFont, Tone, WEEKDAYS, button, civil,
    compact_minutes, connected_choice, d_mmm, d_mmmm, dashed_hline, eee_d_mmm, eeee, empty_state,
    empty_view, format_minutes, group_item_row, loading_indicator, monday_of, problem_banner,
    problem_view, progress_bar, rgb, row_corners, section_header, section_header_el,
    section_header_lg, segmented_corners, short_time, skeleton_box, skeleton_list, springs,
    status_chip, text_scale, tone_badge, ty, updated_footer_live, weekday,
};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};
use crate::state::{ActiveDialog, AppState, NavDir, SubScreen, ToastKind};
use rune::{
    Align, Color, Edge, El, Haptic, LineCap, Shape, Transition, canvas, col, el, row, text,
    text_input,
};
use vmate_domain::community::{CommunityApply, CommunityPage, CommunityProject};
use vmate_domain::foundations::docs::{Doc, DocKind};
use vmate_domain::pages::mess_menu::{Meal, MessItem, MessPhase, MessSource, MessToday};
use vtop_analytics::biometric::{BiometricDay, Punch, PunchKind};
use vtop_analytics::outing::{
    GeneralOuting, GeneralOutingRules, OutingFact, OutingKind, OutingMoment, OutingRequest,
    OutingStanding, WeekendOuting, check_general_outing, check_weekend_outing,
    general_outing_times, general_return_last_day,
};

/// 2020-01-01 as Unix epoch day (matches `FIRST_DAY` in `BiometricScreen.kt`).
const BIO_FIRST_DAY: i32 = 18_262;
const COMMUNITY_DISCORD_URL: &str = "https://discord.gg/rK95QpGSDw";

// ---------------------------------------------------------------------------------------------
// Shared helpers

fn inline_callout(icon: Icon, tone: Tone, message: impl Into<String>) -> El {
    row()
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(10.0)
        .center_y()
        .radius(18.0)
        .fill(tone.subtle)
        .child(lucide(icon, 18.0, tone.base))
        .child(
            text(message.into())
                .sp(ty::BODY_MEDIUM)
                .color(tone.on_subtle)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
}

fn field_label(sc: Scheme, label: &str, hint: Option<&str>) -> El {
    let mut r = row().w_full().px(2.0).justify_between().center_y().child(
        text(label.to_string())
            .sp(ty::LABEL_LARGE_EMPH)
            .color(sc.on_surface),
    );
    if let Some(h) = hint
        && !h.trim().is_empty()
    {
        r = r.child(
            text(h.to_string())
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant),
        );
    }
    r
}

fn field_error(sc: Scheme, msg: Option<&str>) -> El {
    let Some(m) = msg.filter(|s| !s.trim().is_empty()) else {
        return el();
    };
    row()
        .w_full()
        .px(4.0)
        .pt(2.0)
        .gap(6.0)
        .center_y()
        .child(lucide(Icon::TriangleAlert, 14.0, sc.danger.base))
        .child(
            text(m.to_string())
                .sp(ty::BODY_SMALL)
                .color(sc.danger.base)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
}

fn choice_pill(
    sc: Scheme,
    key: impl Into<String>,
    label: impl Into<String>,
    caption: Option<String>,
    selected: bool,
) -> El {
    let label_s: String = label.into();
    let fg = if selected {
        sc.on_primary
    } else {
        sc.on_surface
    };
    let cap_fg = if selected {
        sc.on_primary.alpha(0.78)
    } else {
        sc.on_surface_variant
    };
    let mut body = col().center().gap(1.0);
    if let Some(cap) = caption {
        body = body.child(text(cap).sp(ty::LABEL_SMALL).color(cap_fg));
    }
    body = body.child(
        text(label_s.clone())
            .sp(if selected {
                ty::LABEL_LARGE_EMPH
            } else {
                ty::LABEL_LARGE
            })
            .color(fg)
            .wrap()
            .align(Align::Center),
    );
    el().key(key.into())
        .role("tab")
        .label(label_s)
        .checked(selected)
        .focusable(true)
        .min_h(44.0)
        .px(14.0)
        .py(8.0)
        .center()
        .radius(if selected { 22.0 } else { 14.0 })
        .fill(if selected {
            sc.primary
        } else {
            sc.surface_container_high
        })
        .press_scale(0.95)
        .motion(springs::fast_spatial())
        .child(body)
}

fn refresh_icon_btn(
    sc: Scheme,
    key: impl Into<String>,
    busy: bool,
    on_press: impl Fn(&mut AppState, &mut rune::Tx) + 'static,
) -> El {
    el().key(key.into())
        .role("button")
        .label("Refresh")
        .focusable(true)
        .disabled(busy)
        .size(36.0, 36.0)
        .radius(18.0)
        .fill(sc.surface_container_high)
        .center()
        .opacity(if busy { 0.55 } else { 1.0 })
        .press_scale(0.92)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| on_press(s, tx))
        .child(lucide(Icon::RefreshCw, 16.0, sc.on_surface_variant))
}

fn format_ago_ms(at_ms: i64, now_ms: i64) -> String {
    let diff_s = ((now_ms - at_ms) / 1000).max(0);
    if diff_s < 60 {
        "just now".into()
    } else if diff_s < 3600 {
        format!("{}m ago", diff_s / 60)
    } else if diff_s < 86_400 {
        format!("{}h ago", diff_s / 3600)
    } else {
        format!("{}d ago", diff_s / 86_400)
    }
}

fn format_bytes(bytes: i64) -> String {
    let b = bytes.max(0);
    if b < 1024 {
        format!("{b} B")
    } else if b < 1024 * 1024 {
        format!("{} KB", (b + 512) / 1024)
    } else {
        let tenths = (b * 10) / (1024 * 1024);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    }
}

fn tidy_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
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

fn short_clock(mins: i32, use_24h: bool) -> String {
    if use_24h {
        let h24 = (mins / 60).rem_euclid(24);
        let m = mins.rem_euclid(60);
        format!("{h24:02}:{m:02}")
    } else {
        short_time(mins)
    }
}

/// Howard Hinnant's `days_from_civil`: exact proleptic Gregorian Unix epoch day (normalizes month overflow).
fn epoch_day_from_civil(year: i64, month: i64, day: i64) -> i32 {
    let zero_based = month - 1;
    let norm_year = year + zero_based.div_euclid(12);
    let norm_month = zero_based.rem_euclid(12) + 1;
    let y = norm_year - i64::from(norm_month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (norm_month + if norm_month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) as i32
}

fn svg_icon(paths: &[&str], size: f32, color: Color) -> El {
    let mut shape = Shape::new();
    for d in paths {
        shape = shape.stroke_svg(d, 2.0, LineCap::Round, color);
    }
    canvas(shape.view_box(24.0, 24.0)).size(size, size)
}

fn arrow_up_icon(size: f32, color: Color) -> El {
    svg_icon(&["m5 12 7-7 7 7", "M12 19V5"], size, color)
}

fn arrow_up_right_icon(size: f32, color: Color) -> El {
    svg_icon(&["M7 7h10v10", "M7 17 17 7"], size, color)
}

fn code_xml_icon(size: f32, color: Color) -> El {
    svg_icon(
        &["m18 16 4-4-4-4", "m6 8-4 4 4 4", "m14.5 4-5 16"],
        size,
        color,
    )
}

// ---------------------------------------------------------------------------------------------
// 1. Outing (`features/outing/`)

pub fn outing(s: &AppState, sc: Scheme) -> El {
    if s.top() == Some(SubScreen::OutingPass) {
        return outing_pass_screen(s, sc);
    }

    let tabs = connected_choice(
        sc,
        "outing.tab",
        sc.content_w,
        vec![
            Choice::new("general", "General", Some(Icon::MapPin)),
            Choice::new("vacation", "Vacation", Some(Icon::Luggage)),
            Choice::new("weekend", "Weekend", Some(Icon::CalendarDays)),
        ],
        s.outing_tab,
        false,
        |s: &mut AppState, i| {
            s.outing_tab = i;
            s.outing_form = false;
            s.outing_error = None;
        },
    )
    // The 40dp buttons sit in 48dp touch targets.
    .my(4.0);

    let kind = match s.outing_tab {
        2 => OutingKind::Weekend,
        1 => OutingKind::Vacation,
        _ => OutingKind::General,
    };

    let has_data = match kind {
        OutingKind::General => s.general_outing.is_some(),
        OutingKind::Vacation => s.vacation_outing.is_some(),
        OutingKind::Weekend => s.weekend_outing.is_some(),
    };
    let is_loading = s.page_loading.contains("outing") || s.syncing;
    let err_msg = s.page_error.get("outing").cloned();

    let mut root = col()
        .key("outing-screen")
        .w_full()
        .gap(14.0)
        .claims_drag_axis(true)
        .on_drag(|s: &mut AppState, d, tx| {
            if !s.outing_form
                && d.phase == rune::Phase::Up
                && !d.cancelled()
                && d.dx.abs() > 48.0
                && d.dx.abs() > d.dy.abs() * 1.4
            {
                let cur = s.outing_tab.min(2);
                let next = if d.dx < 0.0 {
                    (cur + 1).min(2)
                } else {
                    cur.saturating_sub(1)
                };
                if next != cur {
                    s.outing_tab = next;
                    s.outing_error = None;
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                }
            }
        })
        .child(tabs);

    if !has_data && is_loading {
        return root.child(skeleton_list(sc, 3));
    }
    if !has_data && let Some(err) = err_msg {
        return root.child(problem_view(
            sc,
            "outing.error",
            "Couldn't load outings",
            err,
            |s: &mut AppState| s.refresh_current_page(),
        ));
    }
    if let Some(err) = err_msg {
        root = root.child(problem_banner(sc, err, |s: &mut AppState| {
            s.refresh_current_page();
        }));
    }

    let (open, notice, facts, requests, updated_at): (
        bool,
        String,
        &[OutingFact],
        &[OutingRequest],
        i64,
    ) = match kind {
        OutingKind::Weekend => match &s.weekend_outing {
            Some(w) => (
                w.open,
                w.notice.clone(),
                &w.facts,
                &w.requests,
                w.updated_at,
            ),
            None => (false, String::new(), &[], &[], 0),
        },
        OutingKind::Vacation => match &s.vacation_outing {
            Some(g) => (
                g.open,
                g.notice.clone(),
                &g.facts,
                &g.requests,
                g.updated_at,
            ),
            None => (false, String::new(), &[], &[], 0),
        },
        OutingKind::General => match &s.general_outing {
            Some(g) => (
                g.open,
                g.notice.clone(),
                &g.facts,
                &g.requests,
                g.updated_at,
            ),
            None => (false, String::new(), &[], &[], 0),
        },
    };

    let mut tab_body = col()
        .key(format!("outing.tab.body.{kind:?}"))
        .w_full()
        // `OutingList`: items 8dp apart, the header padded 16dp above and 10dp below.
        .gap(8.0)
        .transition(Transition::opacity())
        .motion(springs::default_effects());

    if s.is_demo() {
        tab_body = tab_body.child(
            inline_callout(
                Icon::Info,
                sc.neutral,
                "Outing requests are paused right now",
            )
            .key("outing.paused"),
        );
    }

    tab_body = tab_body.child(rules_panel(s, kind, open, &notice, facts, sc));

    if s.outing_form && open {
        tab_body = tab_body.child(request_form(s, kind, sc));
    }

    tab_body = tab_body.child(section_header_lg(
        sc,
        "Your requests",
        Some(format!("{}", requests.len())),
    ));

    if requests.is_empty() {
        tab_body = tab_body.child(
            col()
                .key("outing.empty")
                .w_full()
                .py(28.0)
                .gap(8.0)
                .center()
                .child(lucide(Icon::DoorOpen, 30.0, sc.on_surface_variant))
                .child(
                    text("No requests yet")
                        .sp(ty::TITLE_SMALL)
                        .color(sc.on_surface_variant),
                ),
        );
    } else {
        let mut list = col().w_full().gap(8.0);
        for r in requests {
            let is_cancelling = r
                .cancel_id
                .as_deref()
                .is_some_and(|cid| s.outing_cancelling.contains(cid));
            list = list.child(request_card(
                r,
                s.settings.calculated_insights,
                is_cancelling,
                s.outing_pass_busy.as_deref(),
                sc,
            ));
        }
        tab_body = tab_body.child(list);
    }

    let updated_ms = if updated_at > 0 {
        Some(updated_at * 1000)
    } else {
        s.page_updated_ms.get("outing").copied()
    };
    root.child(tab_body).child(updated_footer_live(
        sc,
        updated_ms,
        s.now_ms,
        s.page_loading.contains("outing"),
    ))
}

fn outing_pass_screen(s: &AppState, sc: Scheme) -> El {
    let pass_id = s.outing_pass_id.clone().unwrap_or_default();
    let matched = s
        .general_outing
        .iter()
        .flat_map(|g| g.requests.iter())
        .chain(s.vacation_outing.iter().flat_map(|g| g.requests.iter()))
        .chain(s.weekend_outing.iter().flat_map(|w| w.requests.iter()))
        .find(|r| r.pass_id.as_deref() == Some(pass_id.as_str()));

    let mut card = col()
        .key("outing.pass.card")
        .w_full()
        .padding(20.0)
        .gap(14.0)
        .radius(28.0)
        .fill(sc.card)
        .border(1.0, sc.success.base.alpha(0.45));

    if let Some(req) = matched {
        card = card.child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    48.0,
                    sc.success.subtle,
                    lucide(Icon::Check, 22.0, sc.success.base),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text("Approved outing pass")
                                .sp(ty::LABEL_MEDIUM_SEMI)
                                .color(sc.success.base),
                        )
                        .child(
                            text(req.place.clone())
                                .sp(ty::HEADLINE_SMALL_EMPH)
                                .color(sc.on_surface)
                                .wrap(),
                        ),
                ),
        );
        if !req.purpose.trim().is_empty() {
            card = card.child(
                text(req.purpose.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
            );
        }
        if !req.when.is_empty() {
            let mut times = col().w_full().gap(6.0);
            for w in &req.when {
                let mut line = row().w_full().justify_between().center_y().gap(8.0);
                if let Some(lb) = &w.label {
                    line = line.child(
                        text(lb.clone())
                            .sp(ty::LABEL_LARGE)
                            .color(sc.on_surface_variant),
                    );
                }
                line = line.child(
                    text(w.text.clone())
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(sc.on_surface),
                );
                times = times.child(line);
            }
            card = card.child(
                col()
                    .w_full()
                    .padding(14.0)
                    .radius(18.0)
                    .fill(sc.surface_container_high)
                    .child(times),
            );
        }
        let pid_copy = pass_id.clone();
        let pid_dl = pass_id.clone();
        let is_pass_busy = s.outing_pass_busy.as_deref() == Some(pass_id.as_str());
        let kind = req.kind;
        card = card
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        text(format!("Pass ID: {pass_id}"))
                            .sp(ty::BODY_SMALL)
                            .color(sc.on_surface_variant),
                    )
                    .child(
                        button(
                            sc,
                            "outing.pass.copy",
                            "Copy ID",
                            Some(Icon::Copy),
                            ButtonKind::Tonal,
                        )
                        .h(34.0)
                        .px(12.0)
                        .on_press(move |s: &mut AppState| {
                            s.copy_text(&pid_copy, "Pass ID copied");
                        }),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .child(
                        row()
                            .key("outing.pass.open")
                            .role("button")
                            .label("Open PDF")
                            .focusable(!is_pass_busy)
                            .grow(1.0)
                            .h(48.0)
                            .px(16.0)
                            .gap(8.0)
                            .center()
                            .radius(24.0)
                            .fill(sc.accent.base)
                            .press_scale(0.97)
                            .disabled(is_pass_busy)
                            .opacity(if is_pass_busy { 0.8 } else { 1.0 })
                            .on_press(move |s: &mut AppState| {
                                if s.outing_pass_busy.as_deref() == Some(pid_dl.as_str()) {
                                    return;
                                }
                                if s.is_demo() {
                                    s.show_toast(
                                        "Demo mode",
                                        Some("PDF download isn't available in demo".into()),
                                        ToastKind::Neutral,
                                    );
                                } else {
                                    s.download_outing_pass(kind, pid_dl.clone());
                                }
                            })
                            .child(if is_pass_busy {
                                loading_indicator(20.0, sc.on_primary)
                            } else {
                                lucide(Icon::FileText, 18.0, sc.on_primary)
                            })
                            .child(
                                text(if is_pass_busy {
                                    "Opening…"
                                } else {
                                    "Open PDF"
                                })
                                .sp(ty::LABEL_LARGE_EMPH)
                                .color(sc.on_primary),
                            ),
                    )
                    .child(
                        button(sc, "outing.pass.back", "Done", None, ButtonKind::Outlined)
                            .on_press(|s: &mut AppState| s.pop()),
                    ),
            );
    } else {
        card = card
            .child(
                text(if pass_id.is_empty() {
                    "No pass selected".into()
                } else {
                    format!("Outing pass #{pass_id}")
                })
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.on_surface),
            )
            .child(
                button(sc, "outing.pass.back", "Back", None, ButtonKind::Tonal)
                    .on_press(|s: &mut AppState| s.pop()),
            );
    }

    col()
        .key("outing-pass-screen")
        .w_full()
        .gap(14.0)
        .child(card)
}

/// `RulesPanel.kt`.
fn rules_panel(
    s: &AppState,
    kind: OutingKind,
    open: bool,
    notice: &str,
    facts: &[OutingFact],
    sc: Scheme,
) -> El {
    let mut panel = col()
        .key("outing.rules")
        .w_full()
        .padding(16.0)
        .radius(28.0)
        .fill(if open {
            sc.accent.subtle
        } else {
            sc.surface_container_high
        })
        .clip_rounded(28.0);
    if open {
        panel = panel.child(
            expressive_badge(BadgeShape::Cookie9, 150.0, sc.accent.base.alpha(0.18), el())
                .absolute((sc.content_w - 110.0).max(200.0), -50.0),
        );
    } else {
        let mut info = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
            text("Applications are closed")
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface),
        );
        if !notice.trim().is_empty() {
            info = info.child(
                text(notice.to_string())
                    .sp(ty::BODY_SMALL)
                    .color(sc.on_surface_variant)
                    .wrap(),
            );
        }
        panel = panel.child(
            row()
                .key("outing.closed.notice")
                .w_full()
                .gap(12.0)
                .center_y()
                .pb(12.0)
                .child(expressive_badge(
                    BadgeShape::Cookie7,
                    44.0,
                    sc.secondary_container,
                    lucide(Icon::CalendarX, 20.0, sc.on_secondary_container),
                ))
                .child(info),
        );
    }
    if !facts.is_empty() {
        let mut grid = col().w_full().gap(2.0).radius(16.0).clip_rounded(16.0);
        for pair in facts.chunks(2) {
            let mut r = row().w_full().gap(2.0);
            for f in pair {
                r = r.child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .padding(10.0)
                        .radius(4.0)
                        .fill(sc.card)
                        .child(
                            text(f.label.clone())
                                .sp(ty::LABEL_SMALL)
                                .color(sc.on_surface_variant),
                        )
                        .child(
                            text(f.value.clone())
                                .sp(ty::TITLE_SMALL)
                                .color(sc.on_surface)
                                .wrap(),
                        ),
                );
            }
            if pair.len() == 1 {
                r = r.child(el().grow(1.0).shrink());
            }
            grid = grid.child(r);
        }
        panel = panel.child(grid).child(el().h(16.0));
    }
    let label = if !open {
        "Applications closed"
    } else if s.outing_form {
        "Close form"
    } else {
        "New request"
    };
    let icon = if !open {
        Some(Icon::Ban)
    } else if s.outing_form {
        Some(Icon::X)
    } else {
        Some(Icon::Plus)
    };
    let mut b = button(
        sc,
        "outing.apply",
        label,
        icon,
        if open && !s.outing_form {
            ButtonKind::Filled
        } else {
            ButtonKind::Tonal
        },
    )
    .w_full()
    .h(44.0)
    .radius(22.0)
    .disabled(!open);
    if open {
        b = b.on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            let opening = !s.outing_form;
            s.outing_form = opening;
            s.outing_error = None;
            if opening {
                init_outing_form_defaults(s, kind);
            }
        });
    }
    panel.child(b)
}

fn init_outing_form_defaults(s: &mut AppState, kind: OutingKind) {
    match kind {
        OutingKind::General | OutingKind::Vacation => {
            let opt = if kind == OutingKind::Vacation {
                s.vacation_outing.as_ref()
            } else {
                s.general_outing.as_ref()
            };
            if let Some(form) = opt {
                let times = general_outing_times(form.rules.clone(), s.now_ms);
                if s.outing_leave_day < form.first_day || s.outing_leave_day > form.last_day {
                    s.outing_leave_day = times.leaving.day;
                    s.outing_leave_min = times.leaving.minute;
                    s.outing_return_day = times.returning.day;
                    s.outing_return_min = times.returning.minute;
                }
            }
        }
        OutingKind::Weekend => {
            if let Some(w) = &s.weekend_outing {
                if !w.dates.contains(&s.outing_leave_day)
                    && let Some(&first) = w.dates.first()
                {
                    s.outing_leave_day = first;
                }
                if s.outing_weekend_slot >= w.slots.len() {
                    s.outing_weekend_slot = 0;
                }
                if s.outing_weekend_place >= w.places.len() {
                    s.outing_weekend_place = 0;
                }
                if s.outing_contact.text.trim().is_empty()
                    && let Some(saved) = s.settings.outing_contact.clone()
                {
                    s.outing_contact.replace_text(&saved);
                }
            }
        }
    }
}

/// Real editable General / Vacation / Weekend apply form (`GeneralSheet.kt` / `WeekendSheet.kt`).
fn request_form(s: &AppState, kind: OutingKind, sc: Scheme) -> El {
    let title = match kind {
        OutingKind::General => "General outing",
        OutingKind::Vacation => "Vacation request",
        OutingKind::Weekend => "Weekend outing",
    };
    let hostel = match kind {
        OutingKind::General => s.general_outing.as_ref().and_then(|g| g.hostel.clone()),
        OutingKind::Vacation => s.vacation_outing.as_ref().and_then(|g| g.hostel.clone()),
        OutingKind::Weekend => s.weekend_outing.as_ref().and_then(|w| w.hostel.clone()),
    };

    let mut header = col()
        .w_full()
        .gap(2.0)
        .child(text(title).sp(ty::TITLE_MEDIUM_EMPH).color(sc.on_surface));
    if let Some(h) = hostel {
        header = header.child(text(h).sp(ty::BODY_SMALL).color(sc.on_surface_variant));
    }

    let form_busy = s.outing_busy && s.outing_cancelling.is_empty();
    let mut form = col()
        .key(format!("outing.form.{kind:?}"))
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .radius(24.0)
        .fill(sc.card)
        .transition(Transition::opacity())
        .motion(springs::default_spatial())
        .child(header);

    if form_busy {
        form = form.child(inline_callout(
            Icon::Hourglass,
            sc.accent,
            "Sending your request to VTOP…",
        ));
    }

    if let Some(err) = &s.outing_error {
        form = form.child(
            inline_callout(Icon::TriangleAlert, sc.danger, err.clone()).key("outing.failure"),
        );
    }

    match kind {
        OutingKind::Weekend => {
            if let Some(w) = &s.weekend_outing {
                form = append_weekend_form(form, s, w, form_busy, sc);
            }
        }
        OutingKind::General | OutingKind::Vacation => {
            let opt = if kind == OutingKind::Vacation {
                s.vacation_outing.as_ref()
            } else {
                s.general_outing.as_ref()
            };
            if let Some(g) = opt {
                form = append_general_form(form, s, kind, g, form_busy, sc);
            }
        }
    }

    if s.is_demo() {
        form = form.child(inline_callout(
            Icon::Info,
            sc.neutral,
            "Outing requests are paused right now",
        ));
    }

    form
}

fn hour_bounds(hours: &[u8]) -> (i32, i32) {
    if let (Some(&lo), Some(&hi)) = (hours.iter().min(), hours.iter().max()) {
        (i32::from(lo) * 60, i32::from(hi) * 60)
    } else {
        (0, 23 * 60 + 30)
    }
}

fn append_general_form(
    mut form: El,
    s: &AppState,
    kind: OutingKind,
    g: &GeneralOuting,
    busy: bool,
    sc: Scheme,
) -> El {
    let leaving = OutingMoment {
        day: s.outing_leave_day,
        minute: s.outing_leave_min,
    };
    let returning = OutingMoment {
        day: s.outing_return_day,
        minute: s.outing_return_min,
    };
    let check = check_general_outing(
        g.rules.clone(),
        s.outing_place.text.clone(),
        s.outing_purpose.text.clone(),
        leaving,
        returning,
        s.now_ms,
    );
    let show_text_errs = s.outing_error.is_some();
    let place_err = check
        .place
        .as_deref()
        .filter(|_| show_text_errs || !s.outing_place.text.is_empty());
    let purpose_err = check
        .purpose
        .as_deref()
        .filter(|_| show_text_errs || !s.outing_purpose.text.is_empty());

    // Place of visit
    let place_max = g.rules.place_max_length;
    let place_len = s.outing_place.text.chars().count();
    let place_box = row()
        .w_full()
        .h(48.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .radius(14.0)
        .fill(sc.surface_container_high)
        .border(if place_err.is_some() { 1.8 } else { 0.0 }, sc.error)
        .child(lucide(Icon::MapPin, 18.0, sc.on_surface_variant))
        .child(
            text_input(&s.outing_place, ty::BODY_LARGE)
                .key("outing.place")
                .label("Place of visit")
                .single_line()
                .disabled(busy)
                .grow(1.0)
                .shrink()
                .h(24.0)
                .placeholder("Place of visit", sc.on_surface_variant.alpha(0.58))
                .color(sc.on_surface)
                .caret(sc.primary, sc.accent.subtle)
                .on_edit(|s: &mut AppState| &mut s.outing_place),
        );
    let place_counter = if place_max > 0 {
        Some(format!("{place_len}/{place_max}"))
    } else {
        None
    };
    form = form.child(
        col()
            .w_full()
            .gap(4.0)
            .child(field_label(sc, "Place of visit", place_counter.as_deref()))
            .child(place_box)
            .child(field_error(sc, place_err)),
    );

    // Purpose
    let purpose_max = g.rules.purpose_max_length;
    let purpose_len = s.outing_purpose.text.chars().count();
    let purpose_box = row()
        .w_full()
        .h(48.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .radius(14.0)
        .fill(sc.surface_container_high)
        .border(if purpose_err.is_some() { 1.8 } else { 0.0 }, sc.error)
        .child(lucide(Icon::FileText, 18.0, sc.on_surface_variant))
        .child(
            text_input(&s.outing_purpose, ty::BODY_LARGE)
                .key("outing.purpose")
                .label("Purpose")
                .single_line()
                .disabled(busy)
                .grow(1.0)
                .shrink()
                .h(24.0)
                .placeholder("Purpose", sc.on_surface_variant.alpha(0.58))
                .color(sc.on_surface)
                .caret(sc.primary, sc.accent.subtle)
                .on_edit(|s: &mut AppState| &mut s.outing_purpose),
        );
    let purpose_counter = if purpose_max > 0 {
        Some(format!("{purpose_len}/{purpose_max}"))
    } else {
        None
    };
    form = form.child(
        col()
            .w_full()
            .gap(4.0)
            .child(field_label(sc, "Purpose", purpose_counter.as_deref()))
            .child(purpose_box)
            .child(field_error(sc, purpose_err)),
    );

    // Leaving date & time steppers
    let (out_lo, out_hi) = hour_bounds(&g.rules.out_hours);
    let (in_lo, in_hi) = hour_bounds(&g.rules.in_hours);
    let first_day = g.first_day;
    let last_day = g.last_day;
    let rules_leave = g.rules.clone();
    let rules_leave_p = g.rules.clone();
    let leave_err = check.leaving.is_some();

    let leave_row = moment_steppers(
        sc,
        "outing.leaving",
        leaving,
        s.use_24h,
        leave_err,
        busy,
        (
            move |s: &mut AppState| {
                let next = (s.outing_leave_day - 1).clamp(first_day, last_day);
                let gap = (s.outing_return_day - s.outing_leave_day).max(0);
                s.outing_leave_day = next;
                let max_ret = general_return_last_day(rules_leave.clone(), next);
                s.outing_return_day = (next + gap).clamp(next, max_ret);
            },
            move |s: &mut AppState| {
                let next = (s.outing_leave_day + 1).clamp(first_day, last_day);
                let gap = (s.outing_return_day - s.outing_leave_day).max(0);
                s.outing_leave_day = next;
                let max_ret = general_return_last_day(rules_leave_p.clone(), next);
                s.outing_return_day = (next + gap).clamp(next, max_ret);
            },
        ),
        (
            move |s: &mut AppState| {
                s.outing_leave_min = (s.outing_leave_min - 30).clamp(out_lo, out_hi);
            },
            move |s: &mut AppState| {
                s.outing_leave_min = (s.outing_leave_min + 30).clamp(out_lo, out_hi);
            },
        ),
    );

    form = form.child(
        col()
            .w_full()
            .gap(6.0)
            .child(field_label(sc, "Leaving", g.out_window.as_deref()))
            .child(leave_row)
            .child(field_error(sc, check.leaving.as_deref())),
    );

    // Away duration pill between Leaving & Back by (gated on calculatedInsights)
    if s.settings.calculated_insights
        && let Some(away) = &check.away
    {
        let dash_w = ((sc.content_w - 190.0) * 0.5).max(24.0);
        form = form.child(
            row()
                .key("outing.away")
                .w_full()
                .py(2.0)
                .gap(8.0)
                .center()
                .child(dashed_hline(dash_w, sc.outline_variant))
                .child(
                    el().px(12.0)
                        .py(4.0)
                        .radius(999.0)
                        .fill(sc.accent.subtle)
                        .child(
                            text(away.clone())
                                .sp(ty::LABEL_MEDIUM_SEMI)
                                .color(sc.accent.on_subtle),
                        ),
                )
                .child(dashed_hline(dash_w, sc.outline_variant)),
        );
    }

    // Back by date & time steppers
    let rules_ret = g.rules.clone();
    let rules_ret_p = g.rules.clone();
    let ret_err = check.returning.is_some();
    let return_row = moment_steppers(
        sc,
        "outing.returning",
        returning,
        s.use_24h,
        ret_err,
        busy,
        (
            move |s: &mut AppState| {
                let max_ret = general_return_last_day(rules_ret.clone(), s.outing_leave_day);
                s.outing_return_day = (s.outing_return_day - 1).clamp(s.outing_leave_day, max_ret);
            },
            move |s: &mut AppState| {
                let max_ret = general_return_last_day(rules_ret_p.clone(), s.outing_leave_day);
                s.outing_return_day = (s.outing_return_day + 1).clamp(s.outing_leave_day, max_ret);
            },
        ),
        (
            move |s: &mut AppState| {
                s.outing_return_min = (s.outing_return_min - 30).clamp(in_lo, in_hi);
            },
            move |s: &mut AppState| {
                s.outing_return_min = (s.outing_return_min + 30).clamp(in_lo, in_hi);
            },
        ),
    );

    form = form.child(
        col()
            .w_full()
            .gap(6.0)
            .child(field_label(sc, "Back by", g.in_window.as_deref()))
            .child(return_row)
            .child(field_error(sc, check.returning.as_deref())),
    );

    // Review / Confirm button
    let rules_submit: GeneralOutingRules = g.rules.clone();
    let hostel_submit = g.hostel.clone();
    let review_btn = button(
        sc,
        "outing.review",
        if busy { "Sending…" } else { "Review request" },
        None,
        ButtonKind::Filled,
    )
    .w_full()
    .disabled(busy)
    .opacity(if busy { 0.6 } else { 1.0 })
    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
        if s.outing_busy && s.outing_cancelling.is_empty() {
            return;
        }
        let lv = OutingMoment {
            day: s.outing_leave_day,
            minute: s.outing_leave_min,
        };
        let rt = OutingMoment {
            day: s.outing_return_day,
            minute: s.outing_return_min,
        };
        let chk = check_general_outing(
            rules_submit.clone(),
            s.outing_place.text.clone(),
            s.outing_purpose.text.clone(),
            lv,
            rt,
            s.now_ms,
        );
        if chk.place.is_some()
            || chk.purpose.is_some()
            || chk.leaving.is_some()
            || chk.returning.is_some()
        {
            s.outing_error = Some("Check the fields marked in red.".into());
            return;
        }
        s.outing_error = None;
        if sc.haptics {
            tx.haptic(Haptic::Selection);
        }
        let place_t = tidy_whitespace(&s.outing_place.text);
        let purpose_t = tidy_whitespace(&s.outing_purpose.text);
        let mut lines = vec![
            format!("Place: {place_t}"),
            format!("Purpose: {purpose_t}"),
            format!(
                "Leaving: {}, {}",
                eee_d_mmm(lv.day),
                format_clock(lv.minute, s.use_24h)
            ),
            format!(
                "Back by: {}, {}",
                eee_d_mmm(rt.day),
                format_clock(rt.minute, s.use_24h)
            ),
        ];
        if let Some(h) = &hostel_submit {
            lines.push(format!("Room: {h}"));
        }
        s.active_dialog = Some(ActiveDialog::ConfirmOutingSubmit {
            kind,
            summary: lines.join("\n"),
        });
    });

    form.child(review_btn)
}

#[allow(clippy::too_many_arguments)]
fn moment_steppers(
    sc: Scheme,
    prefix: &str,
    moment: OutingMoment,
    use_24h: bool,
    error: bool,
    busy: bool,
    date_steps: (
        impl Fn(&mut AppState) + 'static,
        impl Fn(&mut AppState) + 'static,
    ),
    time_steps: (
        impl Fn(&mut AppState) + 'static,
        impl Fn(&mut AppState) + 'static,
    ),
) -> El {
    let (on_date_dec, on_date_inc) = date_steps;
    let (on_time_dec, on_time_inc) = time_steps;
    let step_btn = |key: String, icon: Icon, label: &'static str| {
        el().key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .disabled(busy)
            .size(32.0, 32.0)
            .radius(16.0)
            .fill(sc.card)
            .center()
            .press_scale(0.92)
            .child(lucide(icon, 14.0, sc.on_surface))
    };

    let border_w = if error { 1.8 } else { 0.0 };
    let date_box = row()
        .key(format!("{prefix}.date"))
        .grow(1.25)
        .shrink()
        .min_w(0.0)
        .h(48.0)
        .px(6.0)
        .gap(4.0)
        .center_y()
        .corners([14.0, 6.0, 6.0, 14.0])
        .fill(sc.surface_container_high)
        .border(border_w, sc.error)
        .child(
            step_btn(format!("{prefix}.date.dec"), Icon::Minus, "Previous day")
                .on_press(move |s: &mut AppState| on_date_dec(s)),
        )
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .center()
                .gap(4.0)
                .child(lucide(Icon::Calendar, 14.0, sc.on_surface_variant))
                .child(
                    text(eee_d_mmm(moment.day))
                        .sp(ty::LABEL_LARGE)
                        .color(sc.on_surface)
                        .truncate(),
                ),
        )
        .child(
            step_btn(format!("{prefix}.date.inc"), Icon::Plus, "Next day")
                .on_press(move |s: &mut AppState| on_date_inc(s)),
        );

    let time_box = row()
        .key(format!("{prefix}.time"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(48.0)
        .px(6.0)
        .gap(4.0)
        .center_y()
        .corners([6.0, 14.0, 14.0, 6.0])
        .fill(sc.surface_container_high)
        .border(border_w, sc.error)
        .child(
            step_btn(
                format!("{prefix}.time.dec"),
                Icon::Minus,
                "30 minutes earlier",
            )
            .on_press(move |s: &mut AppState| on_time_dec(s)),
        )
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .center()
                .gap(4.0)
                .child(lucide(Icon::Clock, 14.0, sc.on_surface_variant))
                .child(
                    text(format_clock(moment.minute, use_24h))
                        .sp(ty::nums(ty::LABEL_LARGE))
                        .color(sc.on_surface)
                        .truncate(),
                ),
        )
        .child(
            step_btn(format!("{prefix}.time.inc"), Icon::Plus, "30 minutes later")
                .on_press(move |s: &mut AppState| on_time_inc(s)),
        );

    row().w_full().gap(4.0).child(date_box).child(time_box)
}

fn append_weekend_form(
    mut form: El,
    s: &AppState,
    w: &WeekendOuting,
    busy: bool,
    sc: Scheme,
) -> El {
    let selected_day = if w.dates.contains(&s.outing_leave_day) {
        Some(s.outing_leave_day)
    } else {
        w.dates.first().copied()
    };
    let check = check_weekend_outing(
        w.rules.clone(),
        s.outing_purpose.text.clone(),
        selected_day,
        s.outing_contact.text.clone(),
        s.now_ms,
    );
    let show_errs = s.outing_error.is_some();

    // Day pills
    let mut day_row = row().gap(8.0);
    for &d in &w.dates {
        let on = selected_day == Some(d);
        let cap = WEEKDAYS[weekday(d)][..3].to_uppercase();
        day_row = day_row.child(
            choice_pill(sc, format!("outing.day.{d}"), d_mmm(d), Some(cap), on).on_press(
                move |s: &mut AppState, tx: &mut rune::Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.outing_leave_day = d;
                },
            ),
        );
    }
    form = form.child(
        col()
            .w_full()
            .gap(6.0)
            .child(field_label(sc, "Day", Some(&w.days_label)))
            .child(
                el().w_full()
                    .scroll_x()
                    .scroll_x_wheel(true)
                    .child(day_row.pr(8.0)),
            )
            .child(field_error(sc, check.day.as_deref().filter(|_| show_errs))),
    );

    // Time slot pills (2 per row)
    let active_slot = s.outing_weekend_slot.min(w.slots.len().saturating_sub(1));
    let mut slots_col = col().w_full().gap(8.0);
    for (row_idx, chunk) in w.slots.chunks(2).enumerate() {
        let mut r = row().w_full().gap(8.0);
        for (off, slot) in chunk.iter().enumerate() {
            let idx = row_idx * 2 + off;
            let on = idx == active_slot;
            r = r.child(
                choice_pill(
                    sc,
                    format!("outing.slot.{idx}"),
                    slot.label.clone(),
                    None,
                    on,
                )
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.outing_weekend_slot = idx;
                }),
            );
        }
        if chunk.len() == 1 {
            r = r.child(el().grow(1.0).shrink());
        }
        slots_col = slots_col.child(r);
    }
    form = form.child(
        col()
            .w_full()
            .gap(6.0)
            .child(field_label(sc, "Time slot", None))
            .child(slots_col),
    );

    // Place pills
    let active_place = s.outing_weekend_place.min(w.places.len().saturating_sub(1));
    let mut places_row = row().gap(8.0);
    for (idx, p) in w.places.iter().enumerate() {
        let on = idx == active_place;
        places_row = places_row.child(
            choice_pill(sc, format!("outing.place.{idx}"), p.label.clone(), None, on).on_press(
                move |s: &mut AppState, tx: &mut rune::Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.outing_weekend_place = idx;
                },
            ),
        );
    }
    form = form.child(
        col()
            .w_full()
            .gap(6.0)
            .child(field_label(sc, "Place", None))
            .child(
                el().w_full()
                    .scroll_x()
                    .scroll_x_wheel(true)
                    .child(places_row.pr(8.0)),
            ),
    );

    // Purpose input
    let purpose_max = w.rules.purpose_max_length;
    let purpose_len = s.outing_purpose.text.chars().count();
    let purpose_err = check
        .purpose
        .as_deref()
        .filter(|_| show_errs || !s.outing_purpose.text.is_empty());
    let purpose_box = row()
        .w_full()
        .h(48.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .radius(14.0)
        .fill(sc.surface_container_high)
        .border(if purpose_err.is_some() { 1.8 } else { 0.0 }, sc.error)
        .child(lucide(Icon::FileText, 18.0, sc.on_surface_variant))
        .child(
            text_input(&s.outing_purpose, ty::BODY_LARGE)
                .key("outing.purpose")
                .label("Purpose")
                .single_line()
                .disabled(busy)
                .grow(1.0)
                .shrink()
                .h(24.0)
                .placeholder("Purpose", sc.on_surface_variant.alpha(0.58))
                .color(sc.on_surface)
                .caret(sc.primary, sc.accent.subtle)
                .on_edit(|s: &mut AppState| &mut s.outing_purpose),
        );
    let p_counter = if purpose_max > 0 {
        Some(format!("{purpose_len}/{purpose_max}"))
    } else {
        None
    };
    form = form.child(
        col()
            .w_full()
            .gap(4.0)
            .child(field_label(sc, "Purpose", p_counter.as_deref()))
            .child(purpose_box)
            .child(field_error(sc, purpose_err)),
    );

    // Contact input
    let contact_err = check
        .contact
        .as_deref()
        .filter(|_| show_errs || !s.outing_contact.text.is_empty());
    let contact_box = row()
        .w_full()
        .h(48.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .radius(14.0)
        .fill(sc.surface_container_high)
        .border(if contact_err.is_some() { 1.8 } else { 0.0 }, sc.error)
        .child(lucide(Icon::Phone, 18.0, sc.on_surface_variant))
        .child(
            text_input(&s.outing_contact, ty::BODY_LARGE)
                .key("outing.contact")
                .label("Your contact number")
                .single_line()
                .disabled(busy)
                .grow(1.0)
                .shrink()
                .h(24.0)
                .placeholder("10-digit mobile number", sc.on_surface_variant.alpha(0.58))
                .color(sc.on_surface)
                .caret(sc.primary, sc.accent.subtle)
                .on_edit(|s: &mut AppState| &mut s.outing_contact),
        );
    let mut contact_col = col()
        .w_full()
        .gap(4.0)
        .child(field_label(sc, "Your contact number", None))
        .child(contact_box)
        .child(field_error(sc, contact_err));
    if let Some(pc) = &w.parent_contact {
        contact_col = contact_col.child(
            text(format!("Parent contact on file: {pc}"))
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant)
                .pl(2.0),
        );
    }
    form = form.child(contact_col);

    // Review button
    let w_rules = w.rules.clone();
    let w_dates = w.dates.clone();
    let w_slots = w.slots.clone();
    let w_places = w.places.clone();
    let review_btn = button(
        sc,
        "outing.review",
        if busy { "Sending…" } else { "Review request" },
        None,
        ButtonKind::Filled,
    )
    .w_full()
    .disabled(busy)
    .opacity(if busy { 0.6 } else { 1.0 })
    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
        if s.outing_busy && s.outing_cancelling.is_empty() {
            return;
        }
        let chosen_day = if w_dates.contains(&s.outing_leave_day) {
            Some(s.outing_leave_day)
        } else {
            w_dates.first().copied()
        };
        if let Some(d) = chosen_day {
            s.outing_leave_day = d;
        }
        let chk = check_weekend_outing(
            w_rules.clone(),
            s.outing_purpose.text.clone(),
            chosen_day,
            s.outing_contact.text.clone(),
            s.now_ms,
        );
        if chk.day.is_some() || chk.purpose.is_some() || chk.contact.is_some() {
            s.outing_error = Some("Check the fields marked in red.".into());
            return;
        }
        let slot_lbl = w_slots
            .get(s.outing_weekend_slot)
            .or_else(|| w_slots.first())
            .map(|c| c.label.clone());
        let place_lbl = w_places
            .get(s.outing_weekend_place)
            .or_else(|| w_places.first())
            .map(|c| c.label.clone());
        let (Some(d), Some(sl), Some(pl)) = (chosen_day, slot_lbl, place_lbl) else {
            s.outing_error = Some("Pick a day, time slot and place.".into());
            return;
        };
        s.outing_error = None;
        if sc.haptics {
            tx.haptic(Haptic::Selection);
        }
        let purpose_t = tidy_whitespace(&s.outing_purpose.text);
        let contact_t = s.outing_contact.text.trim().to_string();
        let summary = format!(
            "Day: {} {}\nSlot: {sl}\nPlace: {pl}\nPurpose: {purpose_t}\nContact: {contact_t}",
            eeee(d),
            d_mmm(d),
        );
        s.active_dialog = Some(ActiveDialog::ConfirmOutingSubmit {
            kind: OutingKind::Weekend,
            summary,
        });
    });

    form.child(review_btn)
}

/// `RequestCard.kt`: flight-ticket horizontal OUT — [away] — BACK + status/Pass/Cancel footer.
fn request_card(
    r: &OutingRequest,
    insights: bool,
    cancelling: bool,
    pass_busy: Option<&str>,
    sc: Scheme,
) -> El {
    let (tone, icon) = match r.standing {
        OutingStanding::Approved => (sc.success, Icon::Check),
        OutingStanding::Rejected => (sc.danger, Icon::X),
        OutingStanding::Pending => (sc.warning, Icon::Hourglass),
        OutingStanding::Other => (sc.neutral, Icon::CircleDot),
    };

    let away_leg = r.when.iter().find(|w| {
        w.label
            .as_deref()
            .is_some_and(|l| l.eq_ignore_ascii_case("away"))
    });
    let shown_away = away_leg.filter(|_| insights);
    let away_tone = if r.standing == OutingStanding::Approved {
        sc.success
    } else {
        sc.neutral
    };
    let non_away: Vec<_> = r
        .when
        .iter()
        .filter(|w| {
            !w.label
                .as_deref()
                .is_some_and(|l| l.eq_ignore_ascii_case("away"))
        })
        .collect();

    let mut legs_col = col().w_full().px(16.0).gap(8.0);
    if !non_away.is_empty() {
        for (pair_idx, pair) in non_away.chunks(2).enumerate() {
            let mut r_row = row().w_full().gap(8.0).center_y();
            for (side, line) in pair.iter().enumerate() {
                if let Some(lb) = &line.label {
                    // Kotlin breaks the leg at ", " into two `labelLarge` lines of one weight.
                    let mut c = col().grow(1.0).shrink().min_w(0.0).child(
                        text(lb.to_uppercase())
                            .sp(ty::LABEL_SMALL)
                            .color(sc.on_surface_variant),
                    );
                    for part in line.text.split(", ") {
                        c = c.child(
                            text(part.to_string())
                                .sp(ty::nums(ty::LABEL_LARGE))
                                .color(sc.on_surface),
                        );
                    }
                    if side == 1 {
                        c = c.items_end();
                    }
                    r_row = r_row.child(c);
                } else {
                    r_row = r_row.child(
                        row()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(8.0)
                            .center_y()
                            .child(lucide(Icon::Clock, 14.0, sc.on_surface_variant))
                            .child(
                                text(line.text.clone())
                                    .sp(ty::LABEL_LARGE)
                                    .color(sc.on_surface)
                                    .wrap(),
                            ),
                    );
                }

                if side == 0
                    && pair_idx == 0
                    && let Some(away) = shown_away
                {
                    let away_txt = if away.text.to_ascii_lowercase().contains("away") {
                        away.text.clone()
                    } else {
                        format!("{} away", away.text)
                    };
                    let mut mid = row().gap(8.0).center_y();
                    if pair.len() == 2 {
                        mid = mid.child(
                            el().w(12.0)
                                .h(2.0)
                                .radius(1.0)
                                .fill(away_tone.base.alpha(0.6)),
                        );
                    }
                    mid = mid.child(tone_badge(away_txt, away_tone));
                    if pair.len() == 2 {
                        mid = mid.child(
                            el().w(12.0)
                                .h(2.0)
                                .radius(1.0)
                                .fill(away_tone.base.alpha(0.6)),
                        );
                    }
                    r_row = r_row.child(mid);
                }
            }
            legs_col = legs_col.child(r_row);
        }
    }

    // `FlowRow` with 4dp gaps: status chip, highlight chip, then the pending status line.
    let mut status_col = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .flex_wrap()
        .gap(4.0)
        .center_y()
        .child(status_chip(r.status_label.clone(), tone, false, sc.card));
    if let Some(h) = &r.highlight {
        status_col = status_col.child(status_chip(h.clone(), sc.accent, false, sc.card));
    }
    if r.standing == OutingStanding::Pending && !r.status.trim().is_empty() {
        status_col = status_col.child(
            text(r.status.clone())
                .sp(ty::LABEL_MEDIUM)
                .color(tone.on_subtle)
                .wrap(),
        );
    }

    let mut actions = row().gap(8.0).center_y();
    if let Some(pass_id) = &r.pass_id {
        let is_pass_busy = pass_busy == Some(pass_id.as_str());
        let pid = pass_id.clone();
        let kind = r.kind;
        actions = actions.child(
            row()
                .key(format!("outing.pass.{}", r.key))
                .role("button")
                .label("Pass")
                .focusable(!is_pass_busy)
                // `Button(Outline, Sm)` fixed at 76dp wide, inside M3's 48dp touch target.
                .w(76.0)
                .min_h(40.0)
                .my(4.0)
                .py(8.0)
                .center()
                .radius(20.0)
                .border(1.0, sc.outline_variant)
                .press_fill(sc.on_surface_variant.alpha(0.10))
                .disabled(is_pass_busy)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.outing_pass_busy.as_deref() == Some(pid.as_str()) {
                        return;
                    }
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.download_outing_pass(kind, pid.clone());
                })
                .child(if is_pass_busy {
                    loading_indicator(20.0, sc.accent.base)
                } else {
                    text("Pass")
                        .sp(ty::LABEL_LARGE)
                        .color(sc.on_surface_variant)
                }),
        );
    }
    if let Some(cancel_id) = &r.cancel_id {
        if cancelling {
            actions = actions.child(
                row()
                    .key(format!("outing.cancelling.{}", r.key))
                    .h(36.0)
                    .px(12.0)
                    .gap(6.0)
                    .center()
                    .radius(18.0)
                    .fill(sc.secondary_container)
                    .opacity(0.65)
                    .transition(Transition::opacity())
                    .motion(springs::fast_effects())
                    .child(loading_indicator(20.0, sc.on_secondary_container))
                    .child(
                        text("Cancelling…")
                            .sp(ty::LABEL_MEDIUM_SEMI)
                            .color(sc.on_secondary_container),
                    ),
            );
        } else {
            let cid = cancel_id.clone();
            let kind = r.kind;
            let summary = if r.purpose.trim().is_empty() {
                r.place.clone()
            } else {
                format!("{} · {}", r.place, r.purpose)
            };
            actions = actions.child(
                row()
                    .key(format!("outing.cancel.{}", r.key))
                    .role("button")
                    .label("Cancel request")
                    .focusable(true)
                    .h(40.0)
                    .my(4.0)
                    .px(16.0)
                    .gap(6.0)
                    .center()
                    .radius(20.0)
                    .fill(sc.secondary_container)
                    .press_fill(sc.secondary_container.mix(sc.on_secondary_container, 0.10))
                    .transition(Transition::opacity())
                    .motion(springs::fast_effects())
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if s.outing_cancelling.contains(&cid) {
                            return;
                        }
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.active_dialog = Some(ActiveDialog::ConfirmOutingCancel {
                            kind,
                            cancel_id: cid.clone(),
                            summary: summary.clone(),
                        });
                    })
                    .child(lucide(Icon::Trash2, 16.0, sc.danger.base))
                    .child(
                        text("Cancel")
                            .sp(ty::LABEL_LARGE)
                            .color(sc.on_secondary_container),
                    ),
            );
        }
    }

    let footer = row()
        .w_full()
        .pl(16.0)
        .pt(12.0)
        .pr(12.0)
        .pb(12.0)
        .gap(8.0)
        .justify_between()
        .center_y()
        .child(status_col)
        .child(actions);

    let mut head_text = col().grow(1.0).shrink().min_w(0.0).child(
        text(r.place.clone())
            .sp(ty::TITLE_MEDIUM)
            .color(sc.on_surface)
            .max_lines(2),
    );
    if !r.purpose.trim().is_empty() {
        head_text = head_text.child(
            text(r.purpose.clone())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .truncate(),
        );
    }

    let mut card = col()
        .key(format!("outing.request.{}", r.key))
        .w_full()
        // `MaterialTheme.shapes.extraLarge` resolves to 24dp.
        .radius(24.0)
        .fill(sc.card);
    if r.highlight.is_some() {
        card = card.border(1.0, sc.accent.base);
    }
    card.child(
        row()
            .w_full()
            .pl(16.0)
            .pt(14.0)
            .pr(16.0)
            .pb(12.0)
            .gap(12.0)
            .center_y()
            .child(expressive_badge(
                BadgeShape::Cookie9,
                40.0,
                tone.subtle,
                lucide(icon, 18.0, tone.base),
            ))
            .child(head_text),
    )
    .child(legs_col)
    .child(footer)
}

// ---------------------------------------------------------------------------------------------
// 2. Biometric (`features/biometric/`)

pub fn biometric(s: &AppState, sc: Scheme) -> El {
    let today = s.today;
    let max_day = today + 1;
    let is_loading = s.page_loading.contains("biometric") || s.syncing;
    let err_msg = s.page_error.get("biometric").cloned();

    // `DateChips`: a scrolling strip of the last 7 days, then the bounded month picker.
    let mut chips = row().gap(8.0);
    let picked_other = s.bio_day > today || today - s.bio_day >= 7;
    for back in 0..7 {
        let day = today - back;
        let label = match back {
            0 => "Today".to_string(),
            1 => "Yesterday".to_string(),
            _ => format!("{} {}", &WEEKDAYS[weekday(day)][..3], civil(day).2),
        };
        let on = s.bio_day == day;
        chips = chips.child(
            date_chip(
                sc,
                format!("biometric.day.{back}"),
                label,
                on,
                on.then_some(Icon::Check),
            )
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.bio_picker = false;
                s.load_biometric(day);
            }),
        );
    }
    let (y, _, _) = civil(s.bio_day);
    chips = chips.child(
        date_chip(
            sc,
            "biometric.pick".into(),
            if picked_other {
                format!("{} {y}", d_mmm(s.bio_day))
            } else {
                "Pick date".into()
            },
            picked_other,
            Some(Icon::CalendarDays),
        )
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            if !s.bio_picker {
                let (py, pm, _) = civil(s.bio_day.clamp(BIO_FIRST_DAY, s.today + 1));
                s.bio_picker_year = py;
                s.bio_picker_month = pm;
            }
            s.bio_picker = !s.bio_picker;
        }),
    );

    // `DateChips`: a LazyRow 8dp in from the screen edges with 16dp content padding, each chip
    // centred in its 48dp touch target, 4dp above and below.
    let chips_strip = el()
        .key("biometric.days")
        .mx(-8.0)
        .mt(-4.0)
        .scroll_x()
        .scroll_x_wheel(true)
        .child(chips.h(48.0).center_y().px(16.0).my(4.0));

    let bio_day = s.bio_day;
    let bio_for_day = s.biometric.as_ref().filter(|b| b.day == bio_day);
    let insights = s.settings.calculated_insights;
    let use_24h = s.use_24h;

    let mut root = col()
        .key("biometric-screen")
        .w_full()
        .gap(14.0)
        .child(chips_strip);

    if s.bio_picker {
        root = root.child(day_picker(s, max_day, sc));
    }

    if bio_for_day.is_none() && is_loading {
        return root.child(biometric_loading_skeleton(sc));
    }
    if bio_for_day.is_none()
        && let Some(err) = err_msg
    {
        return root.child(problem_view(
            sc,
            "biometric.error",
            "Couldn't load punches",
            err,
            |s: &mut AppState| s.refetch_biometric_now(),
        ));
    }

    if let Some(err) = err_msg {
        root = root.child(problem_banner(sc, err, |s: &mut AppState| {
            s.refetch_biometric_now();
        }));
    }
    if is_loading && bio_for_day.is_some() {
        root = root.child(
            row()
                .key("biometric.refreshing")
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .radius(16.0)
                .fill(sc.neutral.subtle)
                .child(loading_indicator(18.0, sc.accent.base))
                .child(
                    text("Refreshing punches…")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.neutral.on_subtle),
                ),
        );
    }

    let updated_ms = bio_for_day
        .filter(|b| b.updated_at > 0)
        .map(|b| b.updated_at * 1000)
        .or_else(|| s.page_updated_ms.get("biometric").copied());

    let Some(d) = bio_for_day.filter(|d| !d.punches.is_empty()) else {
        // `DayView`'s list: the EmptyView is a plain item 8dp under the chips, the footer after it.
        return root
            .child(
                empty_view(
                    sc,
                    "biometric.empty",
                    Icon::ScanFace,
                    "No punches",
                    &eee_d_mmm(bio_day),
                )
                .mt(-6.0)
                .mb(-14.0),
            )
            .child(updated_footer_live(
                sc,
                updated_ms,
                s.now_ms,
                s.page_loading.contains("biometric"),
            ));
    };

    let is_today = bio_day == today;
    let look = |k: PunchKind| -> (Tone, &'static str, Icon) {
        match k {
            PunchKind::Entry => (sc.success, "ENTRY", Icon::LogIn),
            PunchKind::Exit => (sc.warning, "EXIT", Icon::LogOut),
            PunchKind::Other => (sc.accent, "PUNCH", Icon::ScanFace),
        }
    };
    let at = |p: &Punch| {
        p.minute
            .map(|m| format_clock(m, use_24h))
            .unwrap_or_else(|| p.time.clone())
    };

    // 1. Status card ABOVE the date header (`DayView.kt:54`)
    if insights {
        let latest = &d.punches[0];
        let (tone, _, icon) = look(latest.kind);
        let (title, detail) = if is_today {
            match latest.kind {
                PunchKind::Entry => (
                    format!("Inside {}", latest.place),
                    format!("since {}", at(latest)),
                ),
                PunchKind::Exit => (
                    format!("Out of {}", latest.place),
                    format!("since {}", at(latest)),
                ),
                PunchKind::Other => (format!("Last seen at {}", latest.place), at(latest)),
            }
        } else {
            (
                "Last punch".to_string(),
                format!(
                    "{} at {}, {}",
                    if latest.kind == PunchKind::Exit {
                        "Exit"
                    } else {
                        "Entry"
                    },
                    latest.place,
                    at(latest)
                ),
            )
        };

        let (pairs, total_inside_min) = pair_biometric_punches(d, is_today, s.now_min);

        let count_tile = |label: &str, val: String| {
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .px(12.0)
                .py(8.0)
                .radius(12.0)
                .fill(sc.card)
                .child(
                    text(label.to_string())
                        .sp(ty::LABEL_MEDIUM)
                        .color(sc.on_surface_variant),
                )
                .child(
                    text(val)
                        .sp(ty::nums(ty::TITLE_LARGE_EMPH))
                        .color(sc.on_surface)
                        .truncate(),
                )
        };

        let mut counts_row = row()
            .w_full()
            .gap(8.0)
            .mt(12.0)
            .child(count_tile("In", format!("{}", d.entries)))
            .child(count_tile("Out", format!("{}", d.exits)));
        if total_inside_min > 0 {
            counts_row = counts_row.child(count_tile("Inside", compact_minutes(total_inside_min)));
        }

        let mut status_card = col()
            .key("biometric.status")
            .w_full()
            .padding(16.0)
            .radius(26.0)
            .fill(tone.subtle)
            .child(
                row()
                    .gap(12.0)
                    .center_y()
                    .child(expressive_badge(
                        BadgeShape::Cookie9,
                        48.0,
                        tone.base,
                        lucide(icon, 22.0, tone.subtle),
                    ))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .child(text(title).sp(ty::TITLE_SMALL_EMPH).color(tone.on_subtle))
                            .child(text(detail).sp(ty::BODY_MEDIUM).color(tone.on_subtle)),
                    ),
            )
            .child(counts_row);

        if !pairs.is_empty() {
            let mut sessions = col().w_full().gap(6.0).mt(10.0);
            for (in_m, out_m, place, ongoing) in &pairs {
                let dur = (*out_m - *in_m).max(0);
                let span = if *ongoing {
                    format!("{} → now", format_clock(*in_m, use_24h))
                } else {
                    format!(
                        "{} → {}",
                        format_clock(*in_m, use_24h),
                        format_clock(*out_m, use_24h)
                    )
                };
                sessions = sessions.child(
                    row()
                        .w_full()
                        .px(12.0)
                        .py(8.0)
                        .gap(8.0)
                        .radius(12.0)
                        .fill(sc.card.alpha(0.85))
                        .justify_between()
                        .center_y()
                        .child(
                            row()
                                .gap(6.0)
                                .center_y()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .child(lucide(Icon::Clock, 13.0, tone.base))
                                .child(
                                    text(if place.is_empty() {
                                        span
                                    } else {
                                        format!("{place} · {span}")
                                    })
                                    .sp(ty::LABEL_MEDIUM)
                                    .color(sc.on_surface)
                                    .truncate(),
                                ),
                        )
                        .child(tone_badge(compact_minutes(dur), tone)),
                );
            }
            status_card = status_card.child(sessions);
        }

        root = root.child(status_card);
    }

    // 2. Date header (shown only when punches exist, directly above punches list; `DayView.kt:55-62`)
    let count_text = if insights {
        format!("{} in · {} out", d.entries, d.exits)
    } else {
        format!(
            "{} {}",
            d.punches.len(),
            if d.punches.len() == 1 {
                "punch"
            } else {
                "punches"
            }
        )
    };
    let header_trailing = row()
        .gap(8.0)
        .center_y()
        .child(
            text(count_text)
                .sp(ty::LABEL_LARGE)
                .color(sc.on_surface_variant),
        )
        .child(refresh_icon_btn(
            sc,
            "biometric.refresh",
            is_loading,
            move |s: &mut AppState, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.refetch_biometric_now();
            },
        ));
    root = root.child(section_header_el(
        sc,
        format!("{}, {}", eeee(bio_day), d_mmmm(bio_day)),
        Some(header_trailing),
    ));

    let n = d.punches.len();
    let mut list = col()
        .key("biometric.punches")
        .w_full()
        .px(14.0)
        .py(8.0)
        .radius(24.0)
        .fill(sc.card);
    for (i, p) in d.punches.iter().enumerate() {
        let (t, label, ic) = if insights {
            look(p.kind)
        } else {
            (sc.accent, "PUNCH", Icon::ScanFace)
        };
        let line = sc.outline_variant;
        let badge = if !insights {
            el().size(40.0, 40.0)
                .radius(20.0)
                .fill(t.subtle)
                .center()
                .child(lucide(ic, 18.0, t.base))
        } else {
            match p.kind {
                PunchKind::Exit => expressive_badge(
                    BadgeShape::Cookie9,
                    40.0,
                    t.subtle,
                    lucide(ic, 18.0, t.base),
                ),
                PunchKind::Entry => el()
                    .size(40.0, 40.0)
                    .radius(20.0)
                    .fill(t.subtle)
                    .center()
                    .child(lucide(ic, 18.0, t.base)),
                PunchKind::Other => el()
                    .size(40.0, 40.0)
                    .radius(12.0)
                    .fill(t.subtle)
                    .center()
                    .child(lucide(ic, 18.0, t.base)),
            }
        };

        let mut venue_col = col().grow(1.0).shrink().min_w(0.0).py(10.0).gap(4.0);
        if insights {
            venue_col = venue_col.child(row().child(tone_badge(label, t)));
        }
        venue_col = venue_col.child(
            text(p.venue.clone())
                .sp(if insights {
                    ty::BODY_SMALL
                } else {
                    ty::BODY_MEDIUM
                })
                .color(if insights {
                    sc.on_surface_variant
                } else {
                    sc.on_surface
                })
                .wrap(),
        );

        list = list.child(
            row()
                .key(format!("biometric.punch.{i}"))
                .w_full()
                .min_h(64.0)
                .gap(12.0)
                .center_y()
                .child(
                    el().w(40.0)
                        .min_h(64.0)
                        .center()
                        .child(
                            col()
                                .absolute(19.0, 0.0)
                                .w(2.0)
                                .h(64.0)
                                .child(el().w(2.0).h(32.0).fill(if i == 0 {
                                    Color::TRANSPARENT
                                } else {
                                    line
                                }))
                                .child(el().w(2.0).h(32.0).fill(if i + 1 == n {
                                    Color::TRANSPARENT
                                } else {
                                    line
                                })),
                        )
                        .child(badge),
                )
                .child(venue_col)
                .child(
                    text(at(p))
                        .sp(ty::nums(ty::TITLE_MEDIUM_EMPH))
                        .color(sc.on_surface),
                ),
        );
    }

    root.child(list).child(updated_footer_live(
        sc,
        updated_ms,
        s.now_ms,
        s.page_loading.contains("biometric"),
    ))
}

/// `BiometricScreen.kt` loading state: 72dp grey block + 3 skeleton cards (`SkeletonList`).
fn biometric_loading_skeleton(sc: Scheme) -> El {
    let mut stack = col()
        .key("biometric.loading")
        .w_full()
        .gap(12.0)
        .child(skeleton_box(sc, 0.0, 72.0, 16.0));
    for i in 0..3 {
        stack = stack.child(
            row()
                .key(format!("biometric.skeleton.{i}"))
                .w_full()
                .padding(16.0)
                .gap(12.0)
                .center_y()
                .radius(26.0)
                .fill(sc.card)
                .child(skeleton_box(sc, 44.0, 44.0, 12.0))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(8.0)
                        .child(skeleton_box(sc, 180.0, 14.0, 7.0))
                        .child(skeleton_box(sc, 110.0, 11.0, 5.5)),
                ),
        );
    }
    stack
}

/// Pairs chronological Entry→Exit punches and sums total inside minutes.
fn pair_biometric_punches(
    d: &BiometricDay,
    is_today: bool,
    now_min: i32,
) -> (Vec<(i32, i32, String, bool)>, i32) {
    let mut pairs = Vec::new();
    let mut open_in: Option<(i32, String)> = None;
    let mut total_min = 0_i32;

    for p in d.punches.iter().rev() {
        let Some(m) = p.minute else {
            continue;
        };
        match p.kind {
            PunchKind::Entry => {
                if open_in.is_none() {
                    open_in = Some((m, p.place.clone()));
                }
            }
            PunchKind::Exit => {
                if let Some((in_m, place)) = open_in.take()
                    && m >= in_m
                {
                    total_min += m - in_m;
                    pairs.push((in_m, m, place, false));
                }
            }
            PunchKind::Other => {}
        }
    }
    if is_today
        && let Some((in_m, place)) = open_in
        && now_min >= in_m
    {
        total_min += now_min - in_m;
        pairs.push((in_m, now_min, place, true));
    }
    (pairs, total_min)
}

fn date_chip(sc: Scheme, key: String, label: String, on: bool, icon: Option<Icon>) -> El {
    let fg = if on {
        sc.on_secondary_container
    } else {
        sc.on_surface
    };
    // M3 `FilterChip`: 32dp tall, 16dp sides (8dp before a leading icon), 18dp icon, 8dp gap.
    let mut c = row()
        .key(key)
        .role("tab")
        .label(label.clone())
        .checked(on)
        .focusable(true)
        .h(32.0)
        .pl(if icon.is_some() { 8.0 } else { 16.0 })
        .pr(16.0)
        .gap(8.0)
        .center()
        .radius(10.0)
        .fill(if on {
            sc.secondary_container
        } else {
            Color::TRANSPARENT
        })
        .press_scale(0.95)
        .motion(springs::fast_spatial());
    if !on {
        c = c.border(1.0, sc.outline_variant);
    }
    if let Some(i) = icon {
        c = c.child(lucide(i, 18.0, fg));
    }
    c.child(text(label).sp(ty::LABEL_LARGE).color(fg))
}

/// `DayPicker.kt` inline: bounded to `2020-01-01..=(today + 1)`, with pure month/year browsing
/// via `s.bio_picker_year` & `s.bio_picker_month` (never mutates `s.bio_day` until a day is tapped).
fn day_picker(s: &AppState, max_day: i32, sc: Scheme) -> El {
    let (min_y, min_m, _) = civil(BIO_FIRST_DAY);
    let (max_y, max_m, _) = civil(max_day);
    let (y, m) = {
        let mut yy = s.bio_picker_year.clamp(min_y, max_y);
        let mut mm = s.bio_picker_month.clamp(1, 12);
        if (yy, mm) < (min_y, min_m) {
            yy = min_y;
            mm = min_m;
        } else if (yy, mm) > (max_y, max_m) {
            yy = max_y;
            mm = max_m;
        }
        (yy, mm)
    };
    let first = epoch_day_from_civil(y, m as i64, 1);
    let next_first = epoch_day_from_civil(y, m as i64 + 1, 1);
    let days_in = next_first - first;
    let lead = weekday(first);

    let mut grid = col().w_full().gap(4.0);
    let mut head = row().w_full();
    for w in ["M", "T", "W", "T", "F", "S", "S"] {
        head = head.child(
            el().grow(1.0)
                .center()
                .child(text(w).sp(ty::LABEL_SMALL).color(sc.on_surface_variant)),
        );
    }
    grid = grid.child(head);
    let cells = lead as i32 + days_in;
    for wk in 0..((cells + 6) / 7) {
        let mut r = row().w_full();
        for c in 0..7 {
            let idx = wk * 7 + c - lead as i32;
            if idx < 0 || idx >= days_in {
                r = r.child(el().grow(1.0).h(40.0));
                continue;
            }
            let day = first + idx;
            let on = day == s.bio_day;
            let enabled = (BIO_FIRST_DAY..=max_day).contains(&day);
            let mut cell = el()
                .key(format!("biometric.picker.{day}"))
                .grow(1.0)
                .h(40.0)
                .center()
                .child(
                    el().size(36.0, 36.0)
                        .radius(18.0)
                        .fill(if on { sc.primary } else { Color::TRANSPARENT })
                        .border(if day == s.today && !on { 1.0 } else { 0.0 }, sc.primary)
                        .center()
                        .child(
                            text(format!("{}", idx + 1))
                                .sp(ty::LABEL_LARGE)
                                .color(if on {
                                    sc.on_primary
                                } else if enabled {
                                    sc.on_surface
                                } else {
                                    sc.on_surface_variant.alpha(0.35)
                                }),
                        ),
                );
            if enabled {
                cell = cell
                    .role("button")
                    .label(eee_d_mmm(day))
                    .focusable(true)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.bio_picker = false;
                        s.load_biometric(day);
                    });
            }
            r = r.child(cell);
        }
        grid = grid.child(r);
    }

    let (prev_y, prev_m) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
    let (next_y, next_m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let can_prev = (prev_y, prev_m) >= (min_y, min_m);
    let can_next = (next_y, next_m) <= (max_y, max_m);

    let y_prev = (y - 1).max(min_y);
    let y_prev_m = if y_prev == min_y { m.max(min_m) } else { m };
    let can_prev_year = y > min_y;

    let y_next = (y + 1).min(max_y);
    let y_next_m = if y_next == max_y { m.min(max_m) } else { m };
    let can_next_year = y < max_y;

    col()
        .key("biometric.picker")
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(24.0)
        .fill(sc.surface_container)
        .transition(Transition::opacity())
        .motion(springs::default_spatial())
        .child(
            row()
                .w_full()
                .center_y()
                .gap(4.0)
                .child(
                    el().key("biometric.picker.prev")
                        .role("button")
                        .label("Previous month")
                        .size(34.0, 34.0)
                        .radius(17.0)
                        .center()
                        .focusable(can_prev)
                        .disabled(!can_prev)
                        .opacity(if can_prev { 1.0 } else { 0.35 })
                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                            if can_prev {
                                if sc.haptics {
                                    tx.haptic(Haptic::Selection);
                                }
                                s.bio_picker_year = prev_y;
                                s.bio_picker_month = prev_m;
                            }
                        })
                        .child(lucide(Icon::ChevronLeft, 19.0, sc.on_surface)),
                )
                .child(
                    row()
                        .grow(1.0)
                        .center()
                        .gap(6.0)
                        .child(
                            text(format!("{} {y}", MONTHS[m - 1]))
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(sc.on_surface),
                        )
                        .child(
                            el().key("biometric.picker.year_prev")
                                .role("button")
                                .label("Previous year")
                                .px(6.0)
                                .py(3.0)
                                .radius(8.0)
                                .fill(sc.surface_container_high)
                                .focusable(can_prev_year)
                                .disabled(!can_prev_year)
                                .opacity(if can_prev_year { 1.0 } else { 0.35 })
                                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                                    if can_prev_year {
                                        if sc.haptics {
                                            tx.haptic(Haptic::Selection);
                                        }
                                        s.bio_picker_year = y_prev;
                                        s.bio_picker_month = y_prev_m;
                                    }
                                })
                                .child(
                                    text("-1y").sp(ty::LABEL_SMALL).color(sc.on_surface_variant),
                                ),
                        )
                        .child(
                            el().key("biometric.picker.year_next")
                                .role("button")
                                .label("Next year")
                                .px(6.0)
                                .py(3.0)
                                .radius(8.0)
                                .fill(sc.surface_container_high)
                                .focusable(can_next_year)
                                .disabled(!can_next_year)
                                .opacity(if can_next_year { 1.0 } else { 0.35 })
                                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                                    if can_next_year {
                                        if sc.haptics {
                                            tx.haptic(Haptic::Selection);
                                        }
                                        s.bio_picker_year = y_next;
                                        s.bio_picker_month = y_next_m;
                                    }
                                })
                                .child(
                                    text("+1y").sp(ty::LABEL_SMALL).color(sc.on_surface_variant),
                                ),
                        ),
                )
                .child(
                    el().key("biometric.picker.next")
                        .role("button")
                        .label("Next month")
                        .size(34.0, 34.0)
                        .radius(17.0)
                        .center()
                        .focusable(can_next)
                        .disabled(!can_next)
                        .opacity(if can_next { 1.0 } else { 0.35 })
                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                            if can_next {
                                if sc.haptics {
                                    tx.haptic(Haptic::Selection);
                                }
                                s.bio_picker_year = next_y;
                                s.bio_picker_month = next_m;
                            }
                        })
                        .child(lucide(Icon::ChevronRight, 19.0, sc.on_surface)),
                ),
        )
        .child(grid)
}

// ---------------------------------------------------------------------------------------------
// 3. Mess (`features/docs/MessScreen.kt` & `MessMenuView.kt`)

#[derive(Clone, Copy, PartialEq, Eq)]
enum MealStatus {
    Normal,
    Past,
    Now,
    Next,
}

fn meal_icon(meal: Meal) -> Icon {
    match meal {
        Meal::Breakfast => Icon::Coffee,
        Meal::Lunch => Icon::Soup,
        Meal::Snacks => Icon::Cookie,
        Meal::Dinner => Icon::Moon,
    }
}

fn meal_index(meal: Meal) -> usize {
    match meal {
        Meal::Breakfast => 0,
        Meal::Lunch => 1,
        Meal::Snacks => 2,
        Meal::Dinner => 3,
    }
}

fn focus_meal(now_min: i32, timings: &[(i32, i32); 4]) -> Option<Meal> {
    Meal::ALL
        .into_iter()
        .find(|m| now_min < timings[meal_index(*m)].1)
}

fn meal_status(meal: Meal, on_today: bool, now_min: i32, timings: &[(i32, i32); 4]) -> MealStatus {
    if !on_today {
        return MealStatus::Normal;
    }
    let Some(focus) = focus_meal(now_min, timings) else {
        return MealStatus::Past;
    };
    let idx = meal_index(meal);
    let f_idx = meal_index(focus);
    if idx == f_idx {
        if now_min >= timings[idx].0 {
            MealStatus::Now
        } else {
            MealStatus::Next
        }
    } else if idx < f_idx {
        MealStatus::Past
    } else {
        MealStatus::Normal
    }
}

fn live_meal_headline(now_min: i32, timings: &[(i32, i32); 4]) -> String {
    let Some(meal) = focus_meal(now_min, timings) else {
        return "Done for today".into();
    };
    let (start, end) = timings[meal_index(meal)];
    if now_min >= start {
        format!(
            "{} now · ends in {}",
            meal.label(),
            compact_minutes((end - now_min).max(0))
        )
    } else {
        format!(
            "{} in {}",
            meal.label(),
            compact_minutes((start - now_min).max(0))
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn mess_week_strip(
    s: &AppState,
    first: i32,
    last: i32,
    sel_day: i32,
    base_monday: i32,
    eff_offset: i32,
    sc: Scheme,
) -> El {
    let mon = base_monday + eff_offset * 7;
    let can_prev = mon > first;
    let can_next = mon + 6 < last;

    let step_btn =
        |key: &'static str, icon: Icon, label: &'static str, enabled: bool, delta_weeks: i32| {
            let mut b = el()
                .key(key)
                .role("button")
                .label(label)
                .w(32.0)
                .h(48.0)
                .radius(16.0)
                .center()
                .focusable(enabled)
                .disabled(!enabled)
                .opacity(if enabled { 1.0 } else { 0.25 })
                .child(lucide(icon, 20.0, sc.on_surface_variant));
            if enabled {
                b = b
                    .press_scale(0.92)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        let target = (sel_day + 7 * delta_weeks).clamp(first, last);
                        s.mess_day_dir = if target >= sel_day {
                            NavDir::Forward
                        } else {
                            NavDir::Back
                        };
                        s.mess_week_offset = (monday_of(target) - base_monday) / 7;
                        s.mess_day = weekday(target);
                    });
            }
            b
        };

    let mut strip = row()
        .key("docs.mess.week")
        .w_full()
        .gap(2.0)
        .center_y()
        .child(step_btn(
            "docs.mess.prev_week",
            Icon::ChevronLeft,
            "Previous week",
            can_prev,
            -1,
        ));

    for wd in 0..7usize {
        let day_epoch = mon + wd as i32;
        let outside = day_epoch < first || day_epoch > last;
        let (_, _, dom) = civil(day_epoch);
        let is_selected = day_epoch == sel_day;
        let is_today = day_epoch == s.today;
        let wd_short = WEEKDAYS[wd][..3].to_uppercase();
        let mut cell = col()
            .key(format!("docs.mess.day.{wd}"))
            .role("tab")
            .label(format!("{}, {}", eeee(day_epoch), d_mmmm(day_epoch)))
            .checked(is_selected)
            .focusable(!outside)
            .disabled(outside)
            .grow(1.0)
            .shrink()
            .h(54.0)
            .center()
            .gap(2.0)
            .radius(if is_selected { 27.0 } else { 12.0 })
            .fill(if is_selected {
                sc.primary
            } else {
                Color::TRANSPARENT
            })
            .opacity(if outside { 0.25 } else { 1.0 })
            .motion(springs::fast_spatial())
            .child(text(wd_short).sp(ty::LABEL_SMALL).color(if is_selected {
                sc.on_primary.alpha(0.72)
            } else {
                sc.on_surface_variant
            }))
            .child(
                text(format!("{dom}"))
                    .sp(ty::nums(ty::TITLE_MEDIUM_EMPH))
                    .color(if is_selected {
                        sc.on_primary
                    } else if is_today {
                        sc.primary
                    } else {
                        sc.on_surface
                    }),
            );
        if is_today && !is_selected {
            cell = cell.border(1.5, sc.primary.alpha(0.5));
        }
        if !outside {
            cell = cell
                .press_scale(0.94)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    if day_epoch != sel_day {
                        s.mess_day_dir = if day_epoch > sel_day {
                            NavDir::Forward
                        } else {
                            NavDir::Back
                        };
                        s.mess_day = wd;
                        s.mess_week_offset = eff_offset;
                    }
                });
        }
        strip = strip.child(cell);
    }

    strip.child(step_btn(
        "docs.mess.next_week",
        Icon::ChevronRight,
        "Next week",
        can_next,
        1,
    ))
}

/// Exact M3 `tertiaryContainer` / `onTertiaryContainer` pair from `ColorTables.kt`.
fn mess_tertiary_colors(palette: AppPaletteId, dark: bool) -> (Color, Color) {
    match (palette, dark) {
        (AppPaletteId::Graphite, false) => (rgb(0x747474), rgb(0xFFFFFF)),
        (AppPaletteId::Graphite, true) => (rgb(0x919191), rgb(0x000000)),
        (AppPaletteId::Indigo, false) => (rgb(0xFFD8EA), rgb(0x603C50)),
        (AppPaletteId::Indigo, true) => (rgb(0x603C50), rgb(0xFFD8EA)),
        (AppPaletteId::Ocean, false) => (rgb(0xEEDCFF), rgb(0x4F4061)),
        (AppPaletteId::Ocean, true) => (rgb(0x4F4061), rgb(0xEEDCFF)),
        (AppPaletteId::Violet, false) => (rgb(0xFFD9E1), rgb(0x643B46)),
        (AppPaletteId::Violet, true) => (rgb(0x643B46), rgb(0xFFD9E1)),
    }
}

fn mess_timings_summary(s: &AppState) -> String {
    s.mess_timings
        .iter()
        .map(|(st, _)| short_clock(*st, s.use_24h))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Kotlin's subtle ghost button `"Mess timings {summary}"` opening `ActiveDialog::MessTimingsEditor`.
fn mess_timings_ghost_btn(s: &AppState, sc: Scheme) -> El {
    let summary = mess_timings_summary(s);
    let label = format!("Mess timings {summary}");
    row().w_full().center().pt(4.0).child(
        row()
            .key("mess.timings")
            .role("button")
            .label(label.clone())
            .focusable(true)
            .h(40.0)
            .px(16.0)
            .gap(8.0)
            .center()
            .radius(20.0)
            .press_scale(0.95)
            .on_press(|s: &mut AppState| {
                s.active_dialog = Some(ActiveDialog::MessTimingsEditor);
            })
            .child(lucide(Icon::Clock, 16.0, sc.primary))
            .child(text(label).sp(ty::nums(ty::BODY_MEDIUM)).color(sc.primary)),
    )
}

fn pick_mess_menu_file(tx: &mut rune::Tx) {
    let opts = rune::FileDialogOptions {
        title: "Pick mess menu".into(),
        filters: vec![(
            "Spreadsheets".into(),
            vec!["xlsx".into(), "xls".into(), "csv".into()],
        )],
        ..Default::default()
    };
    tx.pick_file(opts, |s: &mut AppState, res, _| {
        s.import_picked_file(res, true);
    });
}

fn pick_import_doc_file(tx: &mut rune::Tx) {
    let opts = rune::FileDialogOptions {
        title: "Import document".into(),
        ..Default::default()
    };
    tx.pick_file(opts, |s: &mut AppState, res, _| {
        s.import_picked_file(res, false);
    });
}

fn mess_phase_card(s: &AppState, phase: MessPhase, sc: Scheme) -> Option<El> {
    match phase {
        MessPhase::Ready => None,
        MessPhase::Ended {
            menu_month,
            remind: true,
        } => {
            let (tertiary_bg, on_tertiary) = mess_tertiary_colors(s.palette, sc.dark);
            let curr = MONTHS
                .get(menu_month.saturating_sub(1) as usize)
                .copied()
                .unwrap_or("previous");
            let next = MONTHS[(menu_month.rem_euclid(12)) as usize];
            Some(
                col()
                    .key("mess.ended")
                    .w_full()
                    .padding(16.0)
                    .gap(8.0)
                    .radius(24.0)
                    .fill(tertiary_bg)
                    .child(
                        row()
                            .w_full()
                            .gap(12.0)
                            .center_y()
                            .child(lucide(Icon::CalendarClock, 22.0, on_tertiary))
                            .child(
                                text(format!("{next}'s menu isn't here yet"))
                                    .sp(ty::TITLE_MEDIUM_EMPH)
                                    .color(on_tertiary)
                                    .wrap()
                                    .grow(1.0)
                                    .shrink(),
                            ),
                    )
                    .child(
                        text(format!(
                            "Your {curr} menu ended. Add the new one when your hostel shares it."
                        ))
                        .sp(ty::BODY_MEDIUM)
                        .color(on_tertiary)
                        .wrap(),
                    )
                    .child(
                        row()
                            .w_full()
                            .pt(6.0)
                            .gap(8.0)
                            .justify_end()
                            .center_y()
                            .child(
                                row()
                                    .key("mess.snooze")
                                    .role("button")
                                    .label("Later")
                                    .focusable(true)
                                    .h(40.0)
                                    .px(16.0)
                                    .center()
                                    .radius(20.0)
                                    .press_scale(0.95)
                                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                                        if sc.haptics {
                                            tx.haptic(Haptic::Selection);
                                        }
                                        s.snooze_mess();
                                    })
                                    .child(
                                        text("Later").sp(ty::LABEL_LARGE_EMPH).color(on_tertiary),
                                    ),
                            )
                            .child(
                                button(
                                    sc,
                                    "mess.ended.add",
                                    "Add menu",
                                    Some(Icon::FilePlus),
                                    ButtonKind::Filled,
                                )
                                .on_press(
                                    |_: &mut AppState, tx: &mut rune::Tx| pick_mess_menu_file(tx),
                                ),
                            ),
                    ),
            )
        }
        MessPhase::Ended { remind: false, .. } => None,
        MessPhase::EndsSoon { last_day, .. } => Some(
            row()
                .key("mess.phase")
                .w_full()
                .pl(16.0)
                .pr(8.0)
                .py(8.0)
                .gap(10.0)
                .min_h(44.0)
                .center_y()
                .radius(24.0)
                .fill(sc.surface_container_high)
                .child(lucide(Icon::CalendarClock, 18.0, sc.on_surface_variant))
                .child(
                    text(format!("This menu ends on {}", d_mmm(last_day)))
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    button(sc, "mess.phase.add", "Add menu", None, ButtonKind::Ghost)
                        .h(36.0)
                        .px(12.0)
                        .on_press(|_: &mut AppState, tx: &mut rune::Tx| pick_mess_menu_file(tx)),
                ),
        ),
        MessPhase::NotStarted { starts_day } => Some(
            row()
                .key("mess.phase")
                .w_full()
                .px(16.0)
                .py(10.0)
                .gap(10.0)
                .min_h(44.0)
                .center_y()
                .radius(24.0)
                .fill(sc.surface_container_high)
                .child(lucide(Icon::CalendarClock, 18.0, sc.on_surface_variant))
                .child(
                    text(format!("This menu starts on {}", d_mmm(starts_day)))
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        ),
    }
}

fn pack_item_pills(items: &[MessItem], on_live: bool, sc: Scheme) -> El {
    let max_w = (sc.content_w - 36.0).max(200.0);
    let mut rows_col = col().w_full().gap(6.0);
    let mut current_row = row().w_full().gap(6.0);
    let mut row_w = 0.0_f32;
    let mut in_row = 0usize;

    for item in items {
        let est_w =
            (item.name.chars().count() as f32 * 7.6) + 24.0 + if item.non_veg { 13.0 } else { 0.0 };
        if in_row > 0 && row_w + est_w + 6.0 > max_w {
            rows_col = rows_col.child(current_row);
            current_row = row().w_full().gap(6.0);
            row_w = 0.0;
            in_row = 0;
        }
        let mut pill = row()
            .px(10.0)
            .py(6.0)
            .gap(6.0)
            .center_y()
            .radius(12.0)
            .fill(if on_live {
                sc.card.alpha(0.75)
            } else {
                sc.surface_container_high
            });
        if item.non_veg {
            pill = pill.child(el().size(7.0, 7.0).radius(3.5).fill(sc.danger.base));
        }
        pill = pill.child(
            text(item.name.clone())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface)
                .truncate(),
        );
        current_row = current_row.child(pill);
        row_w += est_w + 6.0;
        in_row += 1;
    }
    if in_row > 0 {
        rows_col = rows_col.child(current_row);
    }
    rows_col
}

#[allow(clippy::too_many_arguments)]
fn mess_meal_card(
    meal: Meal,
    items: &[MessItem],
    window: (i32, i32),
    status: MealStatus,
    now_min: i32,
    use_24h: bool,
    corners: [f32; 4],
    sc: Scheme,
) -> El {
    let live = matches!(status, MealStatus::Now | MealStatus::Next);
    let container = if live { sc.accent.subtle } else { sc.card };
    let secondary = if live {
        sc.accent.on_subtle
    } else {
        sc.on_surface.alpha(0.72)
    };
    let (start, end) = window;

    let mut head = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            el().size(40.0, 40.0)
                .radius(20.0)
                .fill(if live {
                    sc.card
                } else {
                    sc.surface_container_high
                })
                .center()
                .child(lucide(
                    meal_icon(meal),
                    20.0,
                    if live {
                        sc.accent.base
                    } else {
                        sc.on_surface_variant
                    },
                )),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(meal.label())
                        .sp(if live {
                            ty::HEADLINE_SMALL_EMPH
                        } else {
                            ty::TITLE_MEDIUM_EMPH
                        })
                        .color(sc.on_surface),
                )
                .child(
                    el().role("button")
                        .label("Edit mess timings")
                        .focusable(true)
                        .on_press(|s: &mut AppState| {
                            s.active_dialog = Some(ActiveDialog::MessTimingsEditor);
                        })
                        .child(
                            text(format!(
                                "{} – {}",
                                format_clock(start, use_24h),
                                format_clock(end, use_24h)
                            ))
                            .sp(ty::nums(ty::BODY_SMALL))
                            .color(secondary),
                        ),
                ),
        );

    match status {
        MealStatus::Now => {
            head = head.child(status_chip("Now", sc.accent, true, sc.card));
        }
        MealStatus::Next => {
            head = head.child(status_chip(
                "Next",
                Tone {
                    base: sc.accent.base,
                    subtle: sc.card.alpha(0.75),
                    on_subtle: sc.accent.on_subtle,
                },
                false,
                sc.card,
            ));
        }
        _ => {}
    }

    let mut card = col()
        .key(format!("mess.meal.{meal:?}"))
        .w_full()
        .px(18.0)
        .py(16.0)
        .gap(10.0)
        .corners(corners)
        .fill(container)
        .opacity(if status == MealStatus::Past {
            0.55
        } else {
            1.0
        })
        .child(head);

    if status == MealStatus::Now && end > start {
        let frac = (now_min - start) as f32 / (end - start) as f32;
        card = card
            .child(progress_bar(
                format!("mess.prog.{meal:?}"),
                frac,
                6.0,
                sc.accent.base,
                sc.card.alpha(0.65),
            ))
            .child(
                text(format!(
                    "Ends in {}",
                    compact_minutes((end - now_min).max(0))
                ))
                .sp(ty::nums(ty::BODY_SMALL))
                .color(secondary),
            );
    }

    if items.is_empty() {
        card = card.child(text("Nothing listed").sp(ty::BODY_MEDIUM).color(secondary));
    } else {
        card = card.child(pack_item_pills(items, live, sc));
    }

    card
}

pub fn mess(s: &AppState, sc: Scheme) -> El {
    match &s.mess {
        Some(MessToday::Set {
            doc,
            source: MessSource::Table { menu, sheet },
            phase,
        }) => {
            let (today_y, today_m, _) = civil(s.today);
            let year = menu.year.map(i64::from).unwrap_or(today_y);
            let month = menu.month.map(i64::from).unwrap_or(today_m as i64);
            let first = epoch_day_from_civil(year, month, 1);
            let last = epoch_day_from_civil(year, month + 1, 1) - 1;
            let anchor = if (first..=last).contains(&s.today) {
                s.today
            } else {
                first
            };
            let base_monday = monday_of(anchor);
            let min_offset = (monday_of(first) - base_monday) / 7;
            let max_offset = (monday_of(last) - base_monday) / 7;
            let eff_offset = s.mess_week_offset.clamp(min_offset, max_offset);
            let mon = base_monday + eff_offset * 7;
            let sel_day = (mon + s.mess_day.min(6) as i32).clamp(first, last);
            let (_, _, sel_dom) = civil(sel_day);
            let on_today = sel_day == s.today;

            let mut root = col()
                .key("mess-screen")
                .w_full()
                .gap(12.0)
                .claims_drag_axis(true)
                .on_drag(move |s: &mut AppState, d, tx| {
                    if d.phase == rune::Phase::Up
                        && !d.cancelled()
                        && d.dx.abs() > 48.0
                        && d.dx.abs() > d.dy.abs() * 1.4
                    {
                        let cur_day = s.mess_day.min(6);
                        let cur_week = s.mess_week_offset.clamp(min_offset, max_offset);
                        let mut changed = false;
                        if d.dx < 0.0 {
                            if cur_day < 6 {
                                s.mess_day = cur_day + 1;
                                s.mess_day_dir = NavDir::Forward;
                                changed = true;
                            } else if cur_week < max_offset {
                                s.mess_week_offset = cur_week + 1;
                                s.mess_day = 0;
                                s.mess_day_dir = NavDir::Forward;
                                changed = true;
                            }
                        } else if cur_day > 0 {
                            s.mess_day = cur_day - 1;
                            s.mess_day_dir = NavDir::Back;
                            changed = true;
                        } else if cur_week > min_offset {
                            s.mess_week_offset = cur_week - 1;
                            s.mess_day = 6;
                            s.mess_day_dir = NavDir::Back;
                            changed = true;
                        }
                        if changed && s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                    }
                });

            if let Some(phase_el) = mess_phase_card(s, *phase, sc) {
                root = root.child(phase_el);
            }

            // Sheet switcher when multiple sheets exist (persists via `SettingChange::MessSheet`)
            let active_idx = s
                .settings
                .mess_sheet
                .as_deref()
                .and_then(|name| menu.sheets.iter().position(|sh| sh.name == name))
                .unwrap_or_else(|| {
                    if s.mess_sheet_index < menu.sheets.len() {
                        s.mess_sheet_index
                    } else {
                        (*sheet as usize).min(menu.sheets.len().saturating_sub(1))
                    }
                });
            // Sheet switcher + always-available Replace menu / Open in Docs actions (`MessScreen.kt`)
            let mut sheet_row = row().key("mess.sheets").gap(8.0);
            if menu.sheets.len() > 1 {
                for (i, sh) in menu.sheets.iter().enumerate() {
                    let on = i == active_idx;
                    let sheet_name = sh.name.clone();
                    sheet_row = sheet_row.child(
                        choice_pill(sc, format!("mess.sheet.{i}"), sh.name.clone(), None, on)
                            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                                if sc.haptics {
                                    tx.haptic(Haptic::Selection);
                                }
                                s.set_mess_sheet(i, Some(sheet_name.clone()));
                            }),
                    );
                }
            } else if let Some(sh) = menu.sheets.get(active_idx) {
                sheet_row = sheet_row.child(
                    el().key("mess.sheet.0")
                        .px(12.0)
                        .h(34.0)
                        .radius(17.0)
                        .fill(sc.secondary_container)
                        .center()
                        .child(
                            text(sh.name.clone())
                                .sp(ty::LABEL_LARGE)
                                .color(sc.on_secondary_container),
                        ),
                );
            }
            sheet_row = sheet_row
                .child(
                    choice_pill(sc, "mess.replace", "Replace menu", None, false)
                        .on_press(|_: &mut AppState, tx: &mut rune::Tx| pick_mess_menu_file(tx)),
                )
                .child(
                    choice_pill(sc, "mess.open_docs", "Open in Docs", None, false).on_press(
                        |s: &mut AppState| {
                            if let Some(doc) = s.docs.iter().find(|d| d.as_mess_menu).cloned() {
                                s.open_doc_detail(doc.id);
                            } else {
                                s.push(SubScreen::Docs);
                            }
                        },
                    ),
                );
            let _ = &doc;
            root = root.child(
                el().w_full()
                    .scroll_x()
                    .scroll_x_wheel(true)
                    .child(sheet_row.pr(8.0)),
            );

            // Multi-week Mon–Sun strip spanning the menu's month
            root = root.child(mess_week_strip(
                s,
                first,
                last,
                sel_day,
                base_monday,
                eff_offset,
                sc,
            ));

            // Directional day-change transition for day header + meal list
            let head_title = if on_today {
                live_meal_headline(s.now_min, &s.mess_timings)
            } else {
                eeee(sel_day).to_string()
            };
            let head_sub = if on_today {
                format!("Today · {}, {}", eeee(sel_day), d_mmmm(sel_day))
            } else {
                d_mmmm(sel_day)
            };
            let day_tr = match s.mess_day_dir {
                NavDir::Forward => Transition::push(Edge::Trailing),
                NavDir::Back => Transition::push(Edge::Leading),
            };
            let mut day_body = col()
                .key(format!("mess.day.{sel_day}"))
                .w_full()
                .gap(12.0)
                .transition(day_tr)
                .motion(springs::default_spatial())
                .child(
                    col()
                        .w_full()
                        .pl(2.0)
                        .pt(4.0)
                        .gap(2.0)
                        .child(
                            text(head_title)
                                .sp(ty::HEADLINE_MEDIUM_EMPH)
                                .color(sc.on_surface),
                        )
                        .child(
                            text(head_sub)
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface_variant),
                        ),
                );

            if let Some(sh) = menu.sheets.get(active_idx) {
                if !sh.has_day(sel_dom as i32) {
                    day_body = day_body.child(empty_state(
                        sc,
                        "mess.no_day",
                        Icon::Utensils,
                        "No menu for this day",
                        "This spreadsheet doesn't list dishes for the selected date.",
                    ));
                } else {
                    let mut stack = col().w_full().gap(3.0);
                    for (idx, meal) in Meal::ALL.iter().enumerate() {
                        let items = sh.items_for(sel_dom as i32, *meal);
                        let st = meal_status(*meal, on_today, s.now_min, &s.mess_timings);
                        let corners = segmented_corners(idx, 4, 24.0, 8.0);
                        stack = stack.child(mess_meal_card(
                            *meal,
                            &items,
                            s.mess_timings[idx],
                            st,
                            s.now_min,
                            s.use_24h,
                            corners,
                            sc,
                        ));
                    }
                    day_body = day_body.child(stack);
                }
            }
            root = root.child(day_body);

            // Collapsible instructions accordion (`MessMenuView.kt:161-185`)
            if let Some(sh) = menu.sheets.get(active_idx)
                && !sh.instructions.is_empty()
            {
                let open = s.mess_instructions_open;
                let mut rules = col().w_full().gap(4.0).child(
                    row()
                        .key("docs.mess.rules")
                        .role("button")
                        .label(format!("Mess instructions ({})", sh.instructions.len()))
                        .checked(open)
                        .focusable(true)
                        .w_full()
                        .padding(16.0)
                        .gap(12.0)
                        .center_y()
                        .radius(24.0)
                        .fill(sc.card)
                        .press_scale(0.98)
                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                            if sc.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            s.mess_instructions_open = !s.mess_instructions_open;
                        })
                        .child(lucide(Icon::ClipboardList, 18.0, sc.on_surface_variant))
                        .child(
                            text(format!("Mess instructions ({})", sh.instructions.len()))
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface)
                                .grow(1.0)
                                .shrink(),
                        )
                        .child(lucide(
                            if open {
                                Icon::ChevronUp
                            } else {
                                Icon::ChevronDown
                            },
                            18.0,
                            sc.on_surface_variant,
                        )),
                );
                if open {
                    let mut body = col()
                        .key("docs.mess.rules.body")
                        .w_full()
                        .px(16.0)
                        .py(12.0)
                        .gap(8.0)
                        .radius(20.0)
                        .fill(sc.surface_container_low)
                        .transition(Transition::opacity())
                        .motion(springs::default_spatial());
                    for (i, line) in sh.instructions.iter().enumerate() {
                        body = body.child(
                            text(format!("{}. {line}", i + 1))
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        );
                    }
                    rules = rules.child(body);
                }
                root = root.child(rules);
            }

            root.child(mess_timings_ghost_btn(s, sc))
        }
        Some(MessToday::Set { doc, .. }) | Some(MessToday::Unread { doc }) => {
            let doc_id = doc.id.clone();
            col()
                .key("mess-screen")
                .w_full()
                .gap(12.0)
                .child(inline_callout(
                    Icon::FileSpreadsheet,
                    sc.neutral,
                    "Showing your menu as a file. Ask your hostel group, or whoever shared it, for the Excel file to see today's meals here.",
                ))
                .child(
                    group_item_row(
                        sc,
                        "mess.doc.open",
                        doc.name.clone(),
                        Some(format!("{} · {}", doc.file, format_bytes(doc.size))),
                        Icon::Utensils,
                        Some(sc.accent),
                        Some(lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant)),
                    )
                    .radius(24.0)
                    .focusable(true)
                    .on_press(move |s: &mut AppState| {
                        s.open_doc_detail(doc_id.clone());
                    }),
                )
                .child(mess_timings_ghost_btn(s, sc))
        }
        _ => {
            let (tertiary_bg, on_tertiary) = mess_tertiary_colors(s.palette, sc.dark);
            let step_defs = [
                (
                    "mess.step.1",
                    Icon::FileSpreadsheet,
                    "Find the menu file",
                    "From your hostel group, email or anywhere it's shared",
                ),
                (
                    "mess.step.2",
                    Icon::Share2,
                    "Share it to Vitap Mate",
                    "From that app's Share button, or tap Add mess menu",
                ),
                (
                    "mess.step.3",
                    Icon::Check,
                    "Pick your mess",
                    "Regular or Special, change it any time",
                ),
            ];
            let mut steps = col().key("mess-steps").w_full().gap(2.0);
            for (idx, (key, icon, title, body)) in step_defs.into_iter().enumerate() {
                steps = steps.child(
                    row()
                        .key(key)
                        .w_full()
                        .padding(14.0)
                        .gap(12.0)
                        .center_y()
                        .corners(segmented_corners(idx, 3, 24.0, 6.0))
                        .fill(sc.surface_container)
                        .child(
                            el().size(40.0, 40.0)
                                .radius(20.0)
                                .fill(sc.secondary_container)
                                .center()
                                .child(lucide(icon, 20.0, sc.on_secondary_container)),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(title).sp(ty::BODY_LARGE).color(sc.on_surface).wrap())
                                .child(
                                    text(body)
                                        .sp(ty::BODY_MEDIUM)
                                        .color(sc.on_surface_variant)
                                        .wrap(),
                                ),
                        ),
                );
            }

            col()
                .key("mess-empty")
                .w_full()
                .px(8.0)
                .pt(20.0)
                .items_center()
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    112.0,
                    tertiary_bg,
                    lucide(Icon::Utensils, 44.0, on_tertiary),
                ))
                .child(
                    text("Your hostel mess menu")
                        .sp(ty::HEADLINE_SMALL_EMPH)
                        .color(sc.on_surface)
                        .align(Align::Center)
                        .mt(24.0),
                )
                .child(
                    text(
                        "See today's breakfast, lunch, snacks and dinner, and what's on right now.",
                    )
                    .sp(ty::BODY_LARGE)
                    .color(sc.on_surface_variant)
                    .wrap()
                    .align(Align::Center)
                    .mt(8.0),
                )
                .child(
                    button(
                        sc,
                        "mess.add",
                        "Add mess menu",
                        Some(Icon::FilePlus),
                        ButtonKind::Filled,
                    )
                    .h(44.0)
                    .px(20.0)
                    .radius(22.0)
                    .mt(16.0)
                    .on_press(|_: &mut AppState, tx: &mut rune::Tx| pick_mess_menu_file(tx)),
                )
                .child(steps.mt(24.0))
                .child(mess_timings_ghost_btn(s, sc).mt(8.0))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 4. Docs (`features/docs/DocsScreen.kt` & `DocCard.kt`)

fn doc_visual(doc: &Doc, sc: Scheme) -> (Tone, Icon, &'static str, BadgeShape) {
    if doc.as_mess_menu {
        return (sc.warning, Icon::Utensils, "Menu", BadgeShape::Cookie9);
    }
    match doc.kind {
        DocKind::Pdf => (sc.danger, Icon::FileText, "PDF", BadgeShape::Circle),
        DocKind::Image => (sc.accent, Icon::Camera, "Image", BadgeShape::Cookie7),
        DocKind::Spreadsheet => (
            sc.success,
            Icon::FileSpreadsheet,
            "Sheet",
            BadgeShape::Circle,
        ),
        DocKind::Text => (sc.lab, Icon::FileText, "Text", BadgeShape::Circle),
        DocKind::File => (sc.neutral, Icon::Files, "File", BadgeShape::Circle),
    }
}

fn doc_matches_filter(d: &Doc, filter: usize) -> bool {
    match filter {
        1 => d.kind == DocKind::Pdf,
        2 => d.kind == DocKind::Image,
        3 => d.kind == DocKind::Spreadsheet,
        4 => d.kind == DocKind::Text,
        5 => d.kind == DocKind::File,
        _ => true,
    }
}

fn read_doc_text_preview(doc: &Doc) -> Option<(String, bool)> {
    let raw = doc.uri.as_deref().unwrap_or(doc.file.as_str()).trim();
    if raw.is_empty() {
        return None;
    }
    let path_str = raw.strip_prefix("file://").unwrap_or(raw);
    let path = std::path::Path::new(path_str);
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 512 * 1024 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(s) => s,
        Err(_) => return None,
    };
    if doc.kind != DocKind::Text && text.bytes().any(|b| b == 0) {
        return None;
    }
    let mut lines = Vec::new();
    let mut chars = 0usize;
    let mut truncated = false;
    for line in text.lines() {
        if lines.len() >= 80 || chars >= 4096 {
            truncated = true;
            break;
        }
        let take: String = line.chars().take(4096usize.saturating_sub(chars)).collect();
        chars += take.chars().count() + 1;
        lines.push(take);
    }
    let snippet = lines.join("\n");
    if snippet.trim().is_empty() {
        None
    } else {
        Some((snippet, truncated))
    }
}

const DOC_SORT_LABELS: [&str; 6] = [
    "Recently opened",
    "Recently added",
    "Name A–Z",
    "Name Z–A",
    "Largest first",
    "Type",
];

pub fn docs(s: &AppState, sc: Scheme) -> El {
    if s.top() == Some(SubScreen::DocDetail) {
        return doc_detail_screen(s, sc);
    }

    if s.docs.is_empty() {
        return empty_state(
            sc,
            "docs-empty",
            Icon::Files,
            "Your documents",
            "Downloaded course files, outing passes, PDFs and your mess menu live here.",
        )
        .child(
            col()
                .w_full()
                .items_center()
                .gap(4.0)
                .mt(16.0)
                .child(
                    button(
                        sc,
                        "docs.import",
                        "Import a document",
                        Some(Icon::FilePlus),
                        ButtonKind::Filled,
                    )
                    .h(44.0)
                    .px(20.0)
                    .radius(22.0)
                    .on_press(|_: &mut AppState, tx: &mut rune::Tx| {
                        pick_import_doc_file(tx);
                    }),
                )
                .child(
                    row()
                        .key("docs.import_menu")
                        .role("button")
                        .label("or add your mess menu")
                        .focusable(true)
                        .h(40.0)
                        .px(16.0)
                        .center()
                        .radius(20.0)
                        .press_scale(0.95)
                        .on_press(|s: &mut AppState| s.push(SubScreen::Mess))
                        .child(
                            text("or add your mess menu")
                                .sp(ty::LABEL_LARGE)
                                .color(sc.primary),
                        ),
                ),
        );
    }

    let mut root = col().key("docs-screen").w_full().gap(12.0);

    // Search bar (`s.docs_query`, pure `.on_edit` lens)
    let mut search_bar = row()
        .key("docs.search.box")
        .w_full()
        .h(46.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .radius(23.0)
        .fill(sc.surface_container_high)
        .child(lucide(Icon::Search, 18.0, sc.on_surface_variant))
        .child(
            text_input(&s.docs_query, ty::BODY_LARGE)
                .key("docs.search")
                .label("Search documents")
                .single_line()
                .grow(1.0)
                .shrink()
                .h(24.0)
                .placeholder("Search documents", sc.on_surface_variant.alpha(0.6))
                .color(sc.on_surface)
                .caret(sc.primary, sc.accent.subtle)
                .on_edit(|s: &mut AppState| &mut s.docs_query),
        );
    if !s.docs_query.text.is_empty() {
        search_bar = search_bar.child(
            el().key("docs.search.clear")
                .role("button")
                .label("Clear search")
                .size(28.0, 28.0)
                .radius(14.0)
                .center()
                .focusable(true)
                .on_press(|s: &mut AppState| s.docs_query.replace_text(""))
                .child(lucide(Icon::X, 15.0, sc.on_surface_variant)),
        );
    }
    root = root.child(search_bar);

    // Real `DocKind` filter chips: All / PDFs / Images / Sheets / Text / Other
    let filters = [
        (0usize, "All"),
        (1usize, "PDFs"),
        (2usize, "Images"),
        (3usize, "Sheets"),
        (4usize, "Text"),
        (5usize, "Other"),
    ];
    let mut filter_row = row().key("docs.kinds").gap(8.0);
    for (idx, lbl) in filters {
        let on = s.docs_filter == idx;
        filter_row = filter_row.child(
            date_chip(
                sc,
                format!("docs.filter.{idx}"),
                lbl.into(),
                on,
                on.then_some(Icon::Check),
            )
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.docs_filter = if idx != 0 && s.docs_filter == idx {
                    0
                } else {
                    idx
                };
            }),
        );
    }
    root = root.child(
        el().w_full()
            .scroll_x()
            .scroll_x_wheel(true)
            .child(filter_row.pr(8.0)),
    );

    // Filter + sort documents
    let needle = s.docs_query.text.trim().to_ascii_lowercase();
    let mut shown: Vec<&Doc> = s
        .docs
        .iter()
        .filter(|d| {
            doc_matches_filter(d, s.docs_filter)
                && (needle.is_empty()
                    || d.name.to_ascii_lowercase().contains(&needle)
                    || d.file.to_ascii_lowercase().contains(&needle)
                    || d.source.to_ascii_lowercase().contains(&needle))
        })
        .collect();
    let sort_idx = s.docs_sort.min(5);
    shown.sort_by(|a, b| {
        let primary = match sort_idx {
            0 => match (a.last_opened_at, b.last_opened_at) {
                (Some(ta), Some(tb)) => tb.cmp(&ta),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            },
            1 => b.added_at.cmp(&a.added_at),
            2 => a
                .name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase()),
            3 => b
                .name
                .to_ascii_lowercase()
                .cmp(&a.name.to_ascii_lowercase()),
            4 => b.size.cmp(&a.size),
            _ => a.kind.cmp(&b.kind),
        };
        primary
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
            .then_with(|| a.id.cmp(&b.id))
    });

    // Multi-select bar or single clean count + sort row (`DocsScreen.kt` / `DocsBars.kt`)
    let picked_ids: Vec<String> = s
        .docs
        .iter()
        .filter(|d| s.docs_selected.contains(&d.id))
        .map(|d| d.id.clone())
        .collect();
    let selecting = !picked_ids.is_empty();

    if selecting {
        let all_shown = !shown.is_empty() && shown.iter().all(|d| s.docs_selected.contains(&d.id));
        let shown_ids: Vec<String> = shown.iter().map(|d| d.id.clone()).collect();
        let del_ids = picked_ids.clone();
        let single_doc = if picked_ids.len() == 1 {
            s.docs
                .iter()
                .find(|d| d.id == picked_ids[0])
                .map(|d| (d.id.clone(), d.name.clone()))
        } else {
            None
        };
        let sel_bar = row()
            .key("docs.selection")
            .w_full()
            .px(8.0)
            .py(6.0)
            .gap(6.0)
            .center_y()
            .radius(999.0)
            .fill(sc.secondary_container)
            .transition(Transition::opacity())
            .motion(springs::fast_spatial())
            .child(
                el().key("docs.selection.clear")
                    .role("button")
                    .label("Clear selection")
                    .focusable(true)
                    .size(34.0, 34.0)
                    .radius(17.0)
                    .center()
                    .press_scale(0.92)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.docs_selected.clear();
                    })
                    .child(lucide(Icon::X, 18.0, sc.on_secondary_container)),
            )
            .child(
                text(format!("{} selected", picked_ids.len()))
                    .sp(ty::TITLE_SMALL_EMPH)
                    .color(sc.on_secondary_container)
                    .grow(1.0)
                    .shrink()
                    .truncate(),
            )
            .child(
                row()
                    .key("docs.selection.all")
                    .role("button")
                    .label(if all_shown { "Clear" } else { "Select all" })
                    .focusable(true)
                    .h(32.0)
                    .px(10.0)
                    .center()
                    .radius(16.0)
                    .fill(sc.card.alpha(0.6))
                    .press_scale(0.95)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        if all_shown {
                            s.docs_selected.clear();
                        } else {
                            for id in &shown_ids {
                                s.docs_selected.insert(id.clone());
                            }
                        }
                    })
                    .child(
                        text(if all_shown { "Clear" } else { "Select all" })
                            .sp(ty::LABEL_MEDIUM_SEMI)
                            .color(sc.on_secondary_container),
                    ),
            )
            .child(
                el().key("docs.selection.delete")
                    .role("button")
                    .label("Delete selected")
                    .focusable(true)
                    .size(34.0, 34.0)
                    .radius(17.0)
                    .fill(sc.danger.subtle)
                    .center()
                    .press_scale(0.92)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        if let Some((doc_id, name)) = &single_doc {
                            s.active_dialog = Some(ActiveDialog::ConfirmDocDelete {
                                doc_id: doc_id.clone(),
                                name: name.clone(),
                            });
                        } else {
                            let count = del_ids.len();
                            if count > 0 {
                                s.active_dialog =
                                    Some(ActiveDialog::ConfirmDocsDeleteMulti { count });
                            }
                        }
                    })
                    .child(lucide(Icon::Trash2, 17.0, sc.danger.base)),
            );
        root = root.child(sel_bar);
    } else {
        let searching = !needle.is_empty() || s.docs_filter != 0;
        let count_text = if searching {
            format!("{} of {} documents", shown.len(), s.docs.len())
        } else if s.docs.len() == 1 {
            "1 document".into()
        } else {
            format!("{} documents", s.docs.len())
        };
        let sort_label = DOC_SORT_LABELS[sort_idx];
        let sort_caption = if sort_idx <= 1 {
            format!("{sort_label} first")
        } else {
            sort_label.to_string()
        };

        root = root.child(
            row()
                .w_full()
                .px(2.0)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(1.0)
                        .child(
                            text(count_text)
                                .sp(ty::LABEL_LARGE)
                                .color(sc.on_surface_variant),
                        )
                        .child(
                            text(sort_caption)
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant),
                        ),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(
                            row()
                                .key("docs.import.header")
                                .role("button")
                                .label("Import document")
                                .focusable(true)
                                .px(12.0)
                                .py(6.0)
                                .gap(6.0)
                                .center_y()
                                .radius(999.0)
                                .fill(sc.accent.subtle)
                                .press_scale(0.95)
                                .on_press(|_: &mut AppState, tx: &mut rune::Tx| {
                                    pick_import_doc_file(tx);
                                })
                                .child(lucide(Icon::FilePlus, 14.0, sc.accent.base))
                                .child(
                                    text("Import")
                                        .sp(ty::LABEL_MEDIUM_SEMI)
                                        .color(sc.accent.on_subtle),
                                ),
                        )
                        .child(
                            row()
                                .key("docs.sort")
                                .role("button")
                                .label(format!("Sort by {sort_label}"))
                                .focusable(true)
                                .px(12.0)
                                .py(6.0)
                                .gap(6.0)
                                .center_y()
                                .radius(999.0)
                                .fill(sc.surface_container_high)
                                .press_scale(0.95)
                                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                                    if sc.haptics {
                                        tx.haptic(Haptic::Selection);
                                    }
                                    s.set_docs_sort_now((s.docs_sort + 1) % DOC_SORT_LABELS.len());
                                })
                                .child(lucide(Icon::List, 14.0, sc.on_surface_variant))
                                .child(
                                    text(sort_label)
                                        .sp(ty::LABEL_MEDIUM_SEMI)
                                        .color(sc.on_surface),
                                ),
                        ),
                ),
        );
    }

    if shown.is_empty() {
        return root.child(
            empty_state(
                sc,
                "docs.no_results",
                Icon::Search,
                "No documents found",
                "Try a different search term or reset the category filter.",
            )
            .child(
                button(
                    sc,
                    "docs.clear_search",
                    "Clear filters",
                    None,
                    ButtonKind::Tonal,
                )
                .mt(6.0)
                .on_press(|s: &mut AppState| {
                    s.docs_query.replace_text("");
                    s.docs_filter = 0;
                }),
            ),
        );
    }

    // "Continue viewing" recent hero card (`DocCard.kt:122-149`) when browsing unfiltered
    if !selecting
        && needle.is_empty()
        && s.docs_filter == 0
        && let Some(recent) = s
            .docs
            .iter()
            .filter(|d| d.last_opened_at.is_some())
            .max_by_key(|d| d.last_opened_at.unwrap_or(0))
    {
        let (tone, icon, kind_lbl, badge_shape) = doc_visual(recent, sc);
        let open_id = recent.id.clone();
        let open_id_btn = recent.id.clone();
        let share_id = recent.id.clone();
        let mut sub_parts = vec![kind_lbl.to_string(), format_bytes(recent.size)];
        if recent.kind == DocKind::Pdf && recent.page > 0 {
            sub_parts.push(format!("Page {}", recent.page + 1));
        } else if !recent.source.trim().is_empty() {
            sub_parts.push(recent.source.clone());
        }
        let recent_card = col()
            .key("docs.recent")
            .role("button")
            .label(format!("Continue viewing {}", recent.name))
            .focusable(true)
            .w_full()
            .padding(14.0)
            .gap(12.0)
            .radius(24.0)
            .fill(tone.subtle)
            .press_scale(0.985)
            .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                st.open_doc_detail(open_id.clone());
            })
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(expressive_badge(
                        badge_shape,
                        48.0,
                        sc.card.alpha(0.85),
                        lucide(icon, 22.0, tone.base),
                    ))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Continue viewing")
                                    .sp(ty::LABEL_SMALL)
                                    .color(tone.base),
                            )
                            .child(
                                text(recent.name.clone())
                                    .sp(ty::TITLE_SMALL_EMPH)
                                    .color(tone.on_subtle)
                                    .truncate(),
                            )
                            .child(
                                text(sub_parts.join(" · "))
                                    .sp(ty::BODY_SMALL)
                                    .color(tone.on_subtle.alpha(0.80))
                                    .truncate(),
                            ),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        button(
                            sc,
                            "docs.recent.open",
                            "Open",
                            Some(Icon::ExternalLink),
                            ButtonKind::Filled,
                        )
                        .h(36.0)
                        .px(14.0)
                        .grow(1.0)
                        .on_press(move |st: &mut AppState| {
                            st.open_doc_detail(open_id_btn.clone());
                        }),
                    )
                    .child(
                        button(
                            sc,
                            "docs.recent.share",
                            "Share",
                            Some(Icon::Share2),
                            ButtonKind::Tonal,
                        )
                        .h(36.0)
                        .px(14.0)
                        .on_press(move |st: &mut AppState| {
                            st.share_doc(&share_id);
                        }),
                    ),
            );
        root = root.child(recent_card);
    }

    // 2-column card grid matching `DocCard.kt`
    let mut grid = col().w_full().gap(10.0);
    for pair in shown.chunks(2) {
        let mut r = row().w_full().gap(10.0);
        for d in pair {
            r = r.child(doc_grid_card(
                d,
                s.docs_selected.contains(&d.id),
                selecting,
                s.now_ms,
                sc,
            ));
        }
        if pair.len() == 1 {
            r = r.child(el().grow(1.0).shrink());
        }
        grid = grid.child(r);
    }
    root.child(grid)
}

fn doc_grid_card(d: &Doc, is_selected: bool, selecting: bool, now_ms: i64, sc: Scheme) -> El {
    let (tone, icon, kind_lbl, badge_shape) = doc_visual(d, sc);
    let opened_str = d
        .last_opened_at
        .filter(|&t| t > 0)
        .map(|t| format!("opened {}", format_ago_ms(t, now_ms)))
        .unwrap_or_else(|| "never opened".into());
    let id_open = d.id.clone();
    let id_long = d.id.clone();
    let id_check = d.id.clone();

    let trailing_badge = if is_selected {
        el().key(format!("docs.select.{}", d.id))
            .role("button")
            .label("Deselect document")
            .focusable(true)
            .size(28.0, 28.0)
            .radius(14.0)
            .fill(sc.primary)
            .center()
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.docs_selected.remove(&id_check);
            })
            .child(lucide(Icon::Check, 16.0, sc.on_primary))
    } else if selecting {
        el().key(format!("docs.select.{}", d.id))
            .role("button")
            .label("Select document")
            .focusable(true)
            .size(28.0, 28.0)
            .radius(14.0)
            .fill(sc.card.alpha(0.75))
            .border(1.5, sc.outline_variant)
            .center()
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.docs_selected.insert(id_check.clone());
            })
    } else {
        el().key(format!("docs.select.{}", d.id))
            .role("button")
            .label(format!("Select {}", d.name))
            .focusable(true)
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.docs_selected.insert(id_check.clone());
            })
            .child(tone_badge(
                kind_lbl,
                Tone {
                    base: tone.base,
                    subtle: sc.card.alpha(0.75),
                    on_subtle: tone.on_subtle,
                },
            ))
    };

    col()
        .key(format!("docs.{}", d.id))
        .role("button")
        .label(d.name.clone())
        .checked(is_selected)
        .focusable(true)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .radius(22.0)
        .clip_rounded(22.0)
        .fill(sc.card)
        .border(if is_selected { 2.5 } else { 0.0 }, sc.primary)
        .press_scale(0.95)
        .motion(springs::fast_spatial())
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            if !s.docs_selected.is_empty() {
                if !s.docs_selected.remove(&id_open) {
                    s.docs_selected.insert(id_open.clone());
                }
            } else {
                s.open_doc_detail(id_open.clone());
            }
        })
        .on_long_press(move |s: &mut AppState, _p, tx: &mut rune::Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            if !s.docs_selected.remove(&id_long) {
                s.docs_selected.insert(id_long.clone());
            }
        })
        .child(
            row()
                .w_full()
                .h(64.0)
                .px(12.0)
                .justify_between()
                .center_y()
                .fill(tone.subtle)
                .child(expressive_badge(
                    badge_shape,
                    40.0,
                    sc.card.alpha(0.75),
                    lucide(icon, 20.0, tone.base),
                ))
                .child(trailing_badge),
        )
        .child(
            col()
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(4.0)
                .child(
                    text(d.name.clone())
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(sc.on_surface)
                        .wrap(),
                )
                .child(
                    text(opened_str)
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .truncate(),
                ),
        )
}

/// Full-screen `DocDetail` view (`DocViewer.kt`) shown when `SubScreen::DocDetail` is on top.
fn doc_detail_screen(s: &AppState, sc: Scheme) -> El {
    let doc = s
        .docs_open_id
        .as_deref()
        .and_then(|id| s.docs.iter().find(|d| d.id == id));

    let Some(doc) = doc else {
        return empty_state(
            sc,
            "docs.viewer.missing",
            Icon::FileText,
            "Document not found",
            "This document may have been moved or removed.",
        )
        .child(
            button(sc, "docs.detail.back", "Back", None, ButtonKind::Tonal)
                .mt(8.0)
                .on_press(|s: &mut AppState| {
                    s.docs_open_id = None;
                    s.pop();
                }),
        );
    };

    let (tone, icon, kind_lbl, badge_shape) = doc_visual(doc, sc);
    let path_str = doc.uri.clone().unwrap_or_else(|| doc.file.clone());
    let open_target = path_str.clone();
    let copy_target = path_str.clone();
    let rename_id = doc.id.clone();
    let rename_name = doc.name.clone();
    let is_mess = doc.as_mess_menu;
    let can_mess = is_mess
        || matches!(
            doc.kind,
            DocKind::Spreadsheet | DocKind::Pdf | DocKind::Image
        );
    let mess_id = doc.id.clone();
    let del_id = doc.id.clone();
    let del_name = doc.name.clone();

    let added_str = if doc.added_at > 0 {
        format_ago_ms(doc.added_at, s.now_ms)
    } else {
        "Saved on device".into()
    };
    let opened_str = doc
        .last_opened_at
        .filter(|&t| t > 0)
        .map(|t| format_ago_ms(t, s.now_ms))
        .unwrap_or_else(|| "Never opened".into());

    let meta_row = |label: &str, val: String| {
        row()
            .w_full()
            .justify_between()
            .center_y()
            .gap(12.0)
            .child(
                text(label.to_string())
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.on_surface_variant),
            )
            .child(text(val).sp(ty::BODY_SMALL).color(sc.on_surface).truncate())
    };

    let mut header_badges = row().gap(6.0).center_y().child(tone_badge(kind_lbl, tone));
    if is_mess {
        header_badges = header_badges.child(status_chip("Mess menu", sc.warning, false, sc.card));
    }

    let hero = col()
        .key("docs.detail.hero")
        .w_full()
        .radius(26.0)
        .clip_rounded(26.0)
        .fill(sc.card)
        .child(
            row()
                .w_full()
                .px(18.0)
                .py(18.0)
                .gap(14.0)
                .center_y()
                .fill(tone.subtle)
                .child(expressive_badge(
                    badge_shape,
                    54.0,
                    sc.card.alpha(0.82),
                    lucide(icon, 26.0, tone.base),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            text(doc.name.clone())
                                .sp(ty::TITLE_MEDIUM_EMPH)
                                .color(sc.on_surface)
                                .wrap(),
                        )
                        .child(
                            text(format!("{kind_lbl} · {}", format_bytes(doc.size)))
                                .sp(ty::LABEL_MEDIUM)
                                .color(tone.on_subtle),
                        )
                        .child(header_badges),
                ),
        );

    let mut root = col().key("docs.viewer").w_full().gap(12.0).child(hero);

    // In-app PDF / Image / Text / Spreadsheet viewers (`DocViewer.kt` & `PdfViewAndroid.kt` parity)
    if doc.kind == DocKind::Pdf {
        let pixels = s
            .doc_viewer_image
            .as_ref()
            .filter(|(id, _)| id == &doc.id)
            .map(|(_, img)| img.pixels());
        let zoomed = s.doc_viewer_zoom;
        let page = s.doc_pdf_page;
        let count = s.doc_pdf_count;
        let pdf_doc_id_prev = doc.id.clone();
        let pdf_doc_id_next = doc.id.clone();
        let page_label = if count > 0 {
            format!("Page {} of {count}", page + 1)
        } else if s.doc_pdf_loading {
            "Rendering page…".into()
        } else {
            "PDF document".into()
        };
        let mut pdf_card = col()
            .key("docs.viewer.pdf")
            .w_full()
            .padding(12.0)
            .gap(10.0)
            .radius(24.0)
            .fill(sc.card)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .px(4.0)
                    .child(
                        col()
                            .gap(1.0)
                            .child(
                                text("PDF preview")
                                    .sp(ty::TITLE_SMALL_EMPH)
                                    .color(sc.on_surface),
                            )
                            .child(
                                text(page_label)
                                    .sp(ty::LABEL_SMALL)
                                    .color(sc.on_surface_variant),
                            ),
                    )
                    .child(
                        button(
                            sc,
                            "docs.viewer.pdf.zoom",
                            if zoomed { "Fit" } else { "Zoom 2×" },
                            Some(if zoomed {
                                Icon::RotateCcw
                            } else {
                                Icon::Search
                            }),
                            ButtonKind::Tonal,
                        )
                        .h(34.0)
                        .on_press(|s: &mut AppState| {
                            s.doc_viewer_zoom = !s.doc_viewer_zoom;
                            s.save_active_doc_view();
                        }),
                    ),
            );
        if let Some(px) = pixels {
            let view_h = if zoomed { 620.0 } else { 440.0 };
            let page_el = el()
                .key("docs.viewer.pdf.surface")
                .w(if zoomed {
                    (sc.content_w - 24.0).max(300.0) * 1.65
                } else {
                    (sc.content_w - 24.0).max(260.0)
                })
                .h(view_h)
                .radius(14.0)
                .clip_rounded(14.0)
                .fill(Color::WHITE)
                .border(1.0, sc.outline_variant.alpha(0.35))
                .pixels_fit(&px, rune::SurfaceFit::Fit);
            pdf_card = pdf_card.child(if zoomed {
                el().w_full().scroll_x().child(page_el)
            } else {
                page_el.w_full()
            });
        } else if s.doc_pdf_loading {
            pdf_card = pdf_card.child(
                el().w_full()
                    .h(220.0)
                    .radius(14.0)
                    .fill(sc.surface_container_low)
                    .center()
                    .child(
                        text("Rendering PDF page…")
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface_variant),
                    ),
            );
        } else if let Some(err) = &s.doc_pdf_error {
            pdf_card = pdf_card.child(
                text(err.clone())
                    .sp(ty::BODY_SMALL)
                    .color(sc.on_surface_variant)
                    .wrap()
                    .px(4.0),
            );
        }
        if count > 1 {
            let can_prev = page > 0 && !s.doc_pdf_loading;
            let can_next = page + 1 < count && !s.doc_pdf_loading;
            pdf_card = pdf_card.child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .gap(8.0)
                    .child(
                        button(
                            sc,
                            "docs.viewer.pdf.prev",
                            "Previous",
                            Some(Icon::ChevronLeft),
                            ButtonKind::Tonal,
                        )
                        .h(38.0)
                        .disabled(!can_prev)
                        .on_press(move |s: &mut AppState| {
                            if s.doc_pdf_page > 0 {
                                s.load_doc_pdf_page(pdf_doc_id_prev.clone(), s.doc_pdf_page - 1);
                            }
                        }),
                    )
                    .child(
                        text(format!("{} / {count}", page + 1))
                            .sp(ty::LABEL_MEDIUM)
                            .color(sc.on_surface_variant),
                    )
                    .child(
                        button(
                            sc,
                            "docs.viewer.pdf.next",
                            "Next",
                            Some(Icon::ChevronRight),
                            ButtonKind::Tonal,
                        )
                        .h(38.0)
                        .disabled(!can_next)
                        .on_press(move |s: &mut AppState| {
                            if s.doc_pdf_page + 1 < s.doc_pdf_count {
                                s.load_doc_pdf_page(pdf_doc_id_next.clone(), s.doc_pdf_page + 1);
                            }
                        }),
                    ),
            );
        }
        root = root.child(pdf_card);
    } else if doc.kind == DocKind::Image {
        let pixels = s
            .doc_viewer_image
            .as_ref()
            .filter(|(id, _)| id == &doc.id)
            .map(|(_, img)| img.pixels());
        let zoomed = s.doc_viewer_zoom;
        let mut img_card = col()
            .key("docs.viewer.image")
            .w_full()
            .padding(12.0)
            .gap(10.0)
            .radius(24.0)
            .fill(sc.card)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .px(4.0)
                    .child(
                        text("Image preview")
                            .sp(ty::TITLE_SMALL_EMPH)
                            .color(sc.on_surface),
                    )
                    .child(
                        button(
                            sc,
                            "docs.viewer.image.zoom",
                            if zoomed { "Fit" } else { "Zoom 2×" },
                            Some(if zoomed {
                                Icon::RotateCcw
                            } else {
                                Icon::Search
                            }),
                            ButtonKind::Tonal,
                        )
                        .h(34.0)
                        .on_press(|s: &mut AppState| {
                            s.doc_viewer_zoom = !s.doc_viewer_zoom;
                            s.save_active_doc_view();
                        }),
                    ),
            );
        if let Some(px) = pixels {
            let view_h = if zoomed { 520.0 } else { 280.0 };
            let img_el = el()
                .key("docs.viewer.image.surface")
                .w(if zoomed {
                    (sc.content_w - 24.0).max(300.0) * 1.65
                } else {
                    (sc.content_w - 24.0).max(260.0)
                })
                .h(view_h)
                .radius(16.0)
                .clip_rounded(16.0)
                .fill(sc.surface_container_low)
                .pixels_fit(&px, rune::SurfaceFit::Fit);
            img_card = img_card.child(if zoomed {
                el().w_full().scroll_x().child(img_el)
            } else {
                img_el.w_full()
            });
        } else {
            img_card = img_card.child(
                text("Image file is not available locally.")
                    .sp(ty::BODY_SMALL)
                    .color(sc.on_surface_variant)
                    .px(4.0),
            );
        }
        root = root.child(img_card);
    } else if let Some((preview_text, truncated)) = read_doc_text_preview(doc) {
        let needle = s.doc_viewer_query.text.trim().to_lowercase();
        let filtered_lines: Vec<&str> = if needle.is_empty() {
            preview_text.lines().take(100).collect()
        } else {
            preview_text
                .lines()
                .filter(|line| line.to_lowercase().contains(&needle))
                .take(100)
                .collect()
        };
        let search_bar = row()
            .key("docs.viewer.search")
            .w_full()
            .h(42.0)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .radius(21.0)
            .fill(sc.surface_container_high)
            .child(lucide(Icon::Search, 16.0, sc.on_surface_variant))
            .child(
                text_input(&s.doc_viewer_query, ty::BODY_MEDIUM)
                    .sp(ty::BODY_MEDIUM)
                    .key("docs.viewer.search.input")
                    .label("Search document")
                    .single_line()
                    .grow(1.0)
                    .shrink()
                    .h(22.0)
                    .placeholder("Search document", sc.on_surface_variant.alpha(0.6))
                    .color(sc.on_surface)
                    .caret(sc.primary, sc.accent.subtle)
                    .on_edit(|s: &mut AppState| &mut s.doc_viewer_query),
            )
            .child(if !s.doc_viewer_query.text.is_empty() {
                el().key("docs.viewer.search.clear")
                    .role("button")
                    .label("Clear search")
                    .focusable(true)
                    .size(28.0, 28.0)
                    .center()
                    .on_press(|s: &mut AppState| s.doc_viewer_query.replace_text(""))
                    .child(lucide(Icon::X, 15.0, sc.on_surface_variant))
            } else {
                el()
            });
        let display_body = if filtered_lines.is_empty() {
            "No matches found.".to_string()
        } else {
            filtered_lines.join("\n")
        };
        let mut preview_card = col()
            .key("docs.viewer.text")
            .w_full()
            .padding(16.0)
            .gap(8.0)
            .radius(24.0)
            .fill(sc.card)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        text("Preview")
                            .sp(ty::TITLE_SMALL_EMPH)
                            .color(sc.on_surface),
                    )
                    .child(
                        text(if !needle.is_empty() {
                            format!("{} matching lines", filtered_lines.len())
                        } else if truncated {
                            "First 80 lines".into()
                        } else {
                            "UTF-8 text".into()
                        })
                        .sp(ty::LABEL_SMALL)
                        .color(sc.on_surface_variant),
                    ),
            )
            .child(search_bar)
            .child(
                col()
                    .w_full()
                    .padding(12.0)
                    .radius(14.0)
                    .fill(sc.surface_container_low)
                    .child(
                        text(display_body)
                            .sp(ty::BODY_SMALL)
                            .color(if filtered_lines.is_empty() {
                                sc.on_surface_variant
                            } else {
                                sc.on_surface
                            })
                            .wrap(),
                    ),
            );
        if truncated && needle.is_empty() {
            preview_card = preview_card.child(
                text("Preview truncated — open externally to read the full file.")
                    .sp(ty::LABEL_SMALL)
                    .color(sc.on_surface_variant),
            );
        }
        root = root.child(preview_card);
    } else if doc.kind == DocKind::Spreadsheet {
        let doc_path = s.data_dir.join("docs").join(&doc.file);
        if let Ok(bytes) = std::fs::read(&doc_path)
            && let Ok(tables) = crate::xlsx::read_spreadsheet_bytes(&bytes, &doc.name)
            && !tables.is_empty()
        {
            let picked = s.doc_viewer_sheet.min(tables.len() - 1);
            let active_sheet = &tables[picked];
            let needle = s.doc_viewer_query.text.trim().to_lowercase();
            let matching_rows: Vec<&Vec<String>> = active_sheet
                .rows
                .iter()
                .filter(|r| {
                    r.iter().any(|c| !c.trim().is_empty())
                        && (needle.is_empty()
                            || r.iter().any(|c| c.to_lowercase().contains(&needle)))
                })
                .collect();

            let search_bar = row()
                .key("docs.viewer.sheet.search")
                .w_full()
                .h(42.0)
                .px(12.0)
                .gap(8.0)
                .center_y()
                .radius(21.0)
                .fill(sc.surface_container_high)
                .child(lucide(Icon::Search, 16.0, sc.on_surface_variant))
                .child(
                    text_input(&s.doc_viewer_query, ty::BODY_MEDIUM)
                        .sp(ty::BODY_MEDIUM)
                        .key("docs.viewer.sheet.search.input")
                        .label("Search document")
                        .single_line()
                        .grow(1.0)
                        .shrink()
                        .h(22.0)
                        .placeholder("Search document", sc.on_surface_variant.alpha(0.6))
                        .color(sc.on_surface)
                        .caret(sc.primary, sc.accent.subtle)
                        .on_edit(|s: &mut AppState| &mut s.doc_viewer_query),
                )
                .child(if !s.doc_viewer_query.text.is_empty() {
                    el().key("docs.viewer.sheet.search.clear")
                        .role("button")
                        .label("Clear search")
                        .focusable(true)
                        .size(28.0, 28.0)
                        .center()
                        .on_press(|s: &mut AppState| s.doc_viewer_query.replace_text(""))
                        .child(lucide(Icon::X, 15.0, sc.on_surface_variant))
                } else {
                    el()
                });

            let mut sheet_card = col()
                .key("docs.detail.spreadsheet")
                .w_full()
                .padding(16.0)
                .gap(10.0)
                .radius(24.0)
                .fill(sc.card)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(
                            text(format!("Sheet: {}", active_sheet.name))
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(sc.on_surface),
                        )
                        .child(
                            text(format!(
                                "{} sheet{} · {} rows",
                                tables.len(),
                                if tables.len() == 1 { "" } else { "s" },
                                matching_rows.len()
                            ))
                            .sp(ty::LABEL_SMALL)
                            .color(sc.on_surface_variant),
                        ),
                )
                .child(search_bar);

            if tables.len() > 1 {
                let mut pills = row().key("docs.viewer.sheets").gap(8.0);
                for (i, t) in tables.iter().enumerate() {
                    pills = pills.child(
                        choice_pill(
                            sc,
                            format!("docs.viewer.sheet.{i}"),
                            t.name.clone(),
                            None,
                            i == picked,
                        )
                        .on_press(
                            move |s: &mut AppState, tx: &mut rune::Tx| {
                                if sc.haptics {
                                    tx.haptic(Haptic::Selection);
                                }
                                s.doc_viewer_sheet = i;
                            },
                        ),
                    );
                }
                sheet_card = sheet_card.child(el().w_full().scroll_x().child(pills));
            }

            if matching_rows.is_empty() {
                sheet_card = sheet_card.child(
                    text("No matching rows.")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant),
                );
            } else {
                let mut rows_col = col().gap(4.0);
                for (ri, r) in matching_rows.iter().take(250).enumerate() {
                    let mut r_el = row().gap(6.0);
                    for cell in r.iter() {
                        let lbl = if cell.trim().is_empty() {
                            "—"
                        } else {
                            cell.trim()
                        };
                        let matched =
                            !needle.is_empty() && lbl.to_ascii_lowercase().contains(&needle);
                        let is_hdr = ri == 0 && needle.is_empty();
                        r_el = r_el.child(
                            el().w(132.0)
                                .px(8.0)
                                .py(6.0)
                                .radius(8.0)
                                .fill(if is_hdr || matched {
                                    sc.accent.subtle
                                } else {
                                    sc.surface_container_high
                                })
                                .child(
                                    text(lbl.to_string())
                                        .sp(if is_hdr || matched {
                                            ty::LABEL_SMALL
                                        } else {
                                            ty::BODY_SMALL
                                        })
                                        .color(if is_hdr || matched {
                                            sc.accent.on_subtle
                                        } else {
                                            sc.on_surface
                                        })
                                        .truncate(),
                                ),
                        );
                    }
                    rows_col = rows_col.child(r_el);
                }
                sheet_card = sheet_card.child(el().w_full().scroll_x().child(rows_col));
            }
            root = root.child(sheet_card);
        }
    }

    // Metadata card
    let meta_card = col()
        .key("docs.detail.meta")
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(24.0)
        .fill(sc.card)
        .child(
            text("Details")
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface),
        )
        .child(meta_row("Name", doc.name.clone()))
        .child(meta_row("File", doc.file.clone()))
        .child(meta_row("Type", kind_lbl.to_string()))
        .child(meta_row("Size", format_bytes(doc.size)))
        .child(meta_row("Source", doc.source.clone()))
        .child(meta_row("Added", added_str))
        .child(meta_row("Last opened", opened_str))
        .child(meta_row("Path", path_str));
    root = root.child(meta_card);

    // Actions card
    let open_doc_id = doc.id.clone();
    let share_doc_id = doc.id.clone();
    let _ = open_target;
    let primary_row = row()
        .w_full()
        .gap(8.0)
        .child(
            button(
                sc,
                "docs.detail.open",
                "Open",
                Some(Icon::ExternalLink),
                ButtonKind::Filled,
            )
            .grow(1.0)
            .on_press(move |s: &mut AppState| {
                s.open_doc_externally(&open_doc_id);
            }),
        )
        .child(
            button(
                sc,
                "docs.detail.share",
                "Share",
                Some(Icon::Share2),
                ButtonKind::Tonal,
            )
            .on_press(move |s: &mut AppState| {
                s.share_doc(&share_doc_id);
            }),
        )
        .child(
            button(
                sc,
                "docs.detail.copy",
                "Copy",
                Some(Icon::Copy),
                ButtonKind::Tonal,
            )
            .on_press(move |s: &mut AppState| {
                s.copy_text(&copy_target, "Document path copied");
            }),
        );

    let mut secondary_row = row()
        .w_full()
        .gap(8.0)
        .child(
            button(
                sc,
                "docs.detail.rename",
                "Rename",
                Some(Icon::Pencil),
                ButtonKind::Tonal,
            )
            .grow(1.0)
            .on_press(move |s: &mut AppState| {
                s.doc_rename_input.replace_text(&rename_name);
                s.active_dialog = Some(ActiveDialog::RenameDoc {
                    doc_id: rename_id.clone(),
                    title: rename_name.clone(),
                });
            }),
        )
        .child(
            row()
                .key("docs.detail.delete")
                .role("button")
                .label("Delete document")
                .focusable(true)
                .h(40.0)
                .px(16.0)
                .gap(8.0)
                .center()
                .radius(20.0)
                .fill(sc.danger.subtle)
                .press_scale(0.95)
                .on_press(move |s: &mut AppState| {
                    s.active_dialog = Some(ActiveDialog::ConfirmDocDelete {
                        doc_id: del_id.clone(),
                        name: del_name.clone(),
                    });
                })
                .child(lucide(Icon::Trash2, 16.0, sc.danger.base))
                .child(
                    text("Delete")
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(sc.danger.base),
                ),
        );

    if can_mess {
        secondary_row = col().w_full().gap(8.0).child(secondary_row).child(
            button(
                sc,
                "docs.detail.mess_menu",
                if is_mess {
                    "Stop using as mess menu"
                } else {
                    "Use as mess menu"
                },
                Some(Icon::Utensils),
                if is_mess {
                    ButtonKind::Outlined
                } else {
                    ButtonKind::Tonal
                },
            )
            .w_full()
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.toggle_doc_mess_menu_now(mess_id.clone(), !is_mess);
            }),
        );
    }

    root.child(
        col()
            .key("docs.detail.actions")
            .w_full()
            .padding(16.0)
            .gap(8.0)
            .radius(24.0)
            .fill(sc.card)
            .child(primary_row)
            .child(secondary_row),
    )
}

// ---------------------------------------------------------------------------------------------
// 5. Community (`features/community/`)

fn format_upvote_count(count: u32) -> String {
    if count < 1_000 {
        count.to_string()
    } else if count < 10_000 {
        let tenths = count / 100;
        let whole = tenths / 10;
        let rem = tenths % 10;
        if rem == 0 {
            format!("{whole}k")
        } else {
            format!("{whole}.{rem}k")
        }
    } else {
        format!("{}k", count / 1_000)
    }
}

fn project_badge_shape(variant: i32) -> BadgeShape {
    match variant.rem_euclid(4) {
        0 => BadgeShape::Cookie9,
        1 => BadgeShape::Sunny,
        2 => BadgeShape::Cookie7,
        _ => BadgeShape::Clover4,
    }
}

/// Derives (container, on_container, accent, on_accent) for a project's optional `0xRRGGBB` tint.
fn project_colors(tint: Option<u32>, sc: Scheme) -> (Color, Color, Color, Color) {
    let Some(hex) = tint else {
        return (
            sc.primary_container,
            sc.on_primary_container,
            sc.primary,
            sc.on_primary,
        );
    };
    let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
    let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
    let b = (hex & 0xFF) as f32 / 255.0;
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let accent = rgb(hex);
    let on_accent = if luma > 0.56 {
        rgb(0x111214)
    } else {
        rgb(0xFFFFFF)
    };
    let container = accent.alpha(if sc.dark { 0.28 } else { 0.16 });
    let on_container = if sc.dark { sc.on_surface } else { accent };
    (container, on_container, accent, on_accent)
}

fn community_kind_icon(kind_label: &str) -> Icon {
    match kind_label {
        "App" => Icon::Sparkles,
        "Website" => Icon::Globe,
        "Tool" => Icon::Wrench,
        _ => Icon::Shapes,
    }
}

fn upvote_pill(
    proj: &CommunityProject,
    upvoted: bool,
    busy: bool,
    on_hero: bool,
    hero_fg: Color,
    sc: Scheme,
) -> El {
    let id = proj.id.clone();
    let count = proj.upvotes;
    let count_str = format_upvote_count(count);
    let (_, _, proj_accent, proj_on_accent) = project_colors(proj.tint, sc);
    let (bg, fg, border_c) = if on_hero {
        if upvoted {
            (hero_fg, sc.background, Color::TRANSPARENT)
        } else {
            (hero_fg.alpha(0.18), hero_fg, hero_fg.alpha(0.35))
        }
    } else if upvoted {
        let active_bg = if proj.tint.is_some() {
            proj_accent
        } else {
            sc.primary
        };
        let active_fg = if proj.tint.is_some() {
            proj_on_accent
        } else {
            sc.on_primary
        };
        (active_bg, active_fg, Color::TRANSPARENT)
    } else {
        (
            sc.surface_container_high,
            sc.on_surface_variant,
            sc.outline_variant.alpha(0.45),
        )
    };

    let mut pill = row()
        .key(format!(
            "{}.{}",
            if on_hero {
                "community.top.upvote"
            } else {
                "community.upvote"
            },
            proj.id
        ))
        .role("button")
        .label(if upvoted {
            format!("Remove upvote from {}, {count_str}", proj.name)
        } else {
            format!("Upvote {}, {count_str}", proj.name)
        })
        .checked(upvoted)
        .focusable(true)
        .disabled(busy)
        .h(38.0)
        .px(12.0)
        .gap(5.0)
        .center()
        .radius(19.0)
        .fill(bg)
        .opacity(if busy { 0.55 } else { 1.0 })
        .press_scale(0.93)
        .motion(springs::fast_spatial())
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.community_upvote_busy.contains(&id) {
                return;
            }
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.toggle_community_upvote_now(id.clone());
        })
        .child(arrow_up_icon(15.0, fg))
        .child(text(count_str).sp(ty::nums(ty::LABEL_LARGE_EMPH)).color(fg));
    if !upvoted {
        pill = pill.border(1.0, border_c);
    }
    pill
}

/// Compact floating pill overlaid in the top-right corner of 2-column picture cards (`ProjectVotes.kt:265`).
fn overlay_upvote_pill(proj: &CommunityProject, upvoted: bool, busy: bool, sc: Scheme) -> El {
    let id = proj.id.clone();
    let count = proj.upvotes;
    let count_str = format_upvote_count(count);
    let (_, _, proj_accent, proj_on_accent) = project_colors(proj.tint, sc);
    let (bg, fg) = if upvoted {
        if proj.tint.is_some() {
            (proj_accent, proj_on_accent)
        } else {
            (sc.primary, sc.on_primary)
        }
    } else {
        (sc.surface_container_high.alpha(0.92), sc.on_surface)
    };

    let mut pill = row()
        .key(format!("community.upvote.{}", proj.id))
        .role("button")
        .label(if upvoted {
            format!("Remove upvote from {}, {count_str}", proj.name)
        } else {
            format!("Upvote {}, {count_str}", proj.name)
        })
        .checked(upvoted)
        .focusable(true)
        .disabled(busy)
        .h(30.0)
        .px(9.0)
        .gap(3.0)
        .center()
        .radius(15.0)
        .fill(bg)
        .opacity(if busy { 0.55 } else { 1.0 })
        .press_scale(0.92)
        .motion(springs::fast_spatial())
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.community_upvote_busy.contains(&id) {
                return;
            }
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.toggle_community_upvote_now(id.clone());
        })
        .child(arrow_up_icon(14.0, fg))
        .child(
            text(count_str)
                .sp(ty::nums(ty::LABEL_MEDIUM_SEMI))
                .color(fg),
        );
    if !upvoted {
        pill = pill.border(1.0, sc.outline_variant.alpha(0.55));
    }
    pill
}

/// Community directory screen (`CommunityScreen.kt`).
pub fn community(s: &AppState, sc: Scheme) -> El {
    let err_msg = s.page_error.get("community").cloned();
    if s.community_loading && s.community.is_none() {
        return col()
            .key("community.loading")
            .w_full()
            .gap(12.0)
            .child(skeleton_box(sc, 0.0, 180.0, 26.0))
            .child(skeleton_list(sc, 3));
    }
    let Some(page) = &s.community else {
        if let Some(err) = err_msg {
            return problem_view(
                sc,
                "community.error",
                "Couldn't load community",
                err,
                |s: &mut AppState| s.fetch_community_now(),
            );
        }
        return empty_state(
            sc,
            "community.empty",
            Icon::Shapes,
            "Community projects",
            "Student-built VIT-AP apps, websites and tools will appear here once loaded.",
        )
        .child(
            button(
                sc,
                "community.refresh",
                "Load community",
                Some(Icon::RefreshCw),
                ButtonKind::Tonal,
            )
            .mt(8.0)
            .on_press(|s: &mut AppState| s.fetch_community_now()),
        );
    };

    // `CommunityScreen.kt` as a tab: the shell's bar, then the list (10dp top and between items).
    let mut root = col().key("community-screen").w_full().pt(2.0).gap(10.0);

    if let Some(err) = err_msg {
        root = root.child(problem_banner(sc, err, |s: &mut AppState| {
            s.fetch_community_now();
        }));
    }

    // Empty page (with optional Discord invite hero)
    if page.top.is_none() && page.sections.is_empty() {
        if page.apply.is_some() {
            root = root.child(community_invite_hero(sc));
        } else {
            root = root.child(empty_state(
                sc,
                "community.empty",
                Icon::Shapes,
                "Nothing here yet",
                "Projects made by students will show up here.",
            ));
        }
        return root;
    }

    // Top featured project hero card (`TopProject.kt`); details open in modal `community_project_sheet`
    if let Some(top) = &page.top {
        root = root.child(community_top_hero(
            s,
            top,
            s.community_upvotes.contains(&top.id),
            s.community_upvote_busy.contains(&top.id),
            sc,
        ));
    }

    // Sectioned 1-col wide & 2-col picture project cards (`CommunityScreen.kt`)
    let large_text = text_scale() > 1.3;

    for (sec_idx, section) in page.sections.iter().enumerate() {
        let filtered_rows: Vec<Vec<&CommunityProject>> = section
            .rows
            .iter()
            .map(|r| r.projects.iter().collect::<Vec<_>>())
            .filter(|projs| !projs.is_empty())
            .collect();
        if let Some(heading) = section.title.as_deref().filter(|t| !t.trim().is_empty()) {
            root = root.child(section_header(sc, heading.to_string(), None));
        }
        let mut sec_col = col()
            .key(format!("community.section.{sec_idx}"))
            .w_full()
            .gap(10.0);
        for projs in filtered_rows {
            if projs.len() == 2 && !large_text {
                let left = projs[0];
                let right = projs[1];
                sec_col = sec_col.child(
                    row()
                        .w_full()
                        .gap(10.0)
                        .child(community_picture_card(
                            s,
                            left,
                            s.community_upvotes.contains(&left.id),
                            s.community_upvote_busy.contains(&left.id),
                            sc,
                        ))
                        .child(community_picture_card(
                            s,
                            right,
                            s.community_upvotes.contains(&right.id),
                            s.community_upvote_busy.contains(&right.id),
                            sc,
                        )),
                );
            } else {
                for p in projs {
                    sec_col = sec_col.child(community_wide_card(
                        s,
                        p,
                        s.community_upvotes.contains(&p.id),
                        s.community_upvote_busy.contains(&p.id),
                        sc,
                    ));
                }
            }
        }
        root = root.child(sec_col);
    }

    // Apply CTA (`AddProjectBox`)
    if let Some(apply) = &page.apply {
        root = root.child(community_apply_box(apply, sc));
    }

    // Student note footer (`StudentNote`)
    root.child(
        row()
            .w_full()
            .px(8.0)
            .py(4.0)
            .gap(8.0)
            .child(lucide(Icon::Info, 16.0, sc.on_surface_variant))
            .child(
                text("Made by students, not by Vitap Mate. Never enter your VTOP password on other sites.")
                    .sp(ty::BODY_SMALL)
                    .color(sc.on_surface_variant)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
            ),
    )
}

fn find_community_project<'a>(page: &'a CommunityPage, id: &str) -> Option<&'a CommunityProject> {
    page.top
        .iter()
        .chain(
            page.sections
                .iter()
                .flat_map(|s| s.rows.iter())
                .flat_map(|r| r.projects.iter()),
        )
        .chain(page.more.iter())
        .find(|p| p.id == id)
}

fn community_ready_icon<'a>(s: &'a AppState, proj: &CommunityProject) -> Option<&'a rune::Image> {
    let ic = proj.icon.as_deref()?;
    let img = s.community_icons.get(ic)?;
    img.size().map(|_| img)
}

fn community_top_hero(
    s: &AppState,
    proj: &CommunityProject,
    upvoted: bool,
    busy: bool,
    sc: Scheme,
) -> El {
    let (_, _, accent, on_accent) = project_colors(proj.tint, sc);
    let shape = project_badge_shape(proj.variant);
    let open_id = proj.id.clone();
    let open_name = proj.name.clone();
    let url = proj.url.clone();
    let sel_id = proj.id.clone();

    let mut content = col()
        .w_full()
        .padding(20.0)
        .gap(10.0)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    el().px(9.0)
                        .py(3.0)
                        .radius(999.0)
                        .fill(on_accent.alpha(0.18))
                        .child(
                            text(proj.kind_label.clone())
                                .sp(ty::LABEL_MEDIUM_SEMI)
                                .color(on_accent),
                        ),
                )
                .child(
                    text(if proj.maker.is_empty() {
                        proj.host.clone()
                    } else {
                        format!("by {}", proj.maker)
                    })
                    .sp(ty::LABEL_MEDIUM)
                    .color(on_accent.alpha(0.84))
                    .truncate(),
                ),
        )
        .child(
            text(proj.name.clone())
                .sp(ty::HEADLINE_LARGE_EMPH)
                .color(on_accent)
                .w((sc.content_w * 0.62).max(160.0))
                .wrap(),
        );
    if !proj.description.trim().is_empty() {
        content = content.child(
            text(proj.description.clone())
                .sp(ty::BODY_MEDIUM)
                .color(on_accent.alpha(0.88))
                .w((sc.content_w * 0.66).max(180.0))
                .wrap(),
        );
    }
    content = content.child(
        row()
            .pt(6.0)
            .gap(10.0)
            .center_y()
            .child(
                row()
                    .key(format!("community.top.open.{}", proj.id))
                    .role("button")
                    .label(format!("Open {}", proj.name))
                    .focusable(true)
                    .h(42.0)
                    .px(18.0)
                    .gap(8.0)
                    .center()
                    .radius(21.0)
                    .fill(on_accent)
                    .press_scale(0.95)
                    .on_press(move |s: &mut AppState| {
                        s.open_community_link(open_id.clone(), open_name.clone(), url.clone());
                    })
                    .child(arrow_up_right_icon(16.0, accent))
                    .child(
                        text(proj.open_label.clone())
                            .sp(ty::LABEL_LARGE_EMPH)
                            .color(accent),
                    ),
            )
            .child(upvote_pill(proj, upvoted, busy, true, on_accent, sc)),
    );

    el().key(format!("community.top.{}", proj.id))
        .role("button")
        .label(format!("{} featured project", proj.name))
        .focusable(true)
        .w_full()
        .min_h(192.0)
        .radius(30.0)
        .clip_rounded(30.0)
        .fill(accent)
        .press_scale(0.99)
        .on_press(move |s: &mut AppState| {
            s.community_selected_id = Some(sel_id.clone());
        })
        .child(
            expressive_badge(BadgeShape::Burst, 190.0, on_accent.alpha(0.12), el())
                .absolute((sc.content_w - 130.0).max(180.0), -20.0),
        )
        .child({
            let mut hero_badge = el()
                .size(112.0, 112.0)
                .radius(28.0)
                .clip_rounded(28.0)
                .center()
                .child(expressive_badge(
                    shape,
                    112.0,
                    on_accent.alpha(0.22),
                    text(proj.initial.clone())
                        .sp(ty::DISPLAY_MEDIUM_EMPH)
                        .color(on_accent),
                ));
            if let Some(img) = community_ready_icon(s, proj) {
                hero_badge = hero_badge.child(
                    el().absolute(0.0, 0.0)
                        .size(112.0, 112.0)
                        .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
                );
            }
            hero_badge.absolute((sc.content_w - 92.0).max(200.0), 22.0)
        })
        .child(content)
}

/// `CardOpenButton`: a tonal `Button` (min 48dp tall) in the project's container colours.
fn card_open_button(proj: &CommunityProject, label: String, bg: Color, fg: Color) -> El {
    row()
        .key(format!("community.open.{}", proj.id))
        .role("button")
        .label(format!("Open {}", proj.name))
        .focusable(true)
        .min_h(48.0)
        .px(20.0)
        .py(10.0)
        .gap(8.0)
        .center()
        .radius(24.0)
        .fill(bg)
        .press_fill(fg.alpha(0.1))
        .child(arrow_up_right_icon(18.0, fg))
        .child(text(label).sp(ty::LABEL_LARGE).color(fg).truncate())
}

fn community_picture_card(
    s: &AppState,
    proj: &CommunityProject,
    upvoted: bool,
    busy: bool,
    sc: Scheme,
) -> El {
    let (container, on_container, accent, _) = project_colors(proj.tint, sc);
    let shape = project_badge_shape(proj.variant);
    let open_id = proj.id.clone();
    let open_name = proj.name.clone();
    let url = proj.url.clone();
    let sel_id = proj.id.clone();
    let (open_bg, open_fg) = if proj.tint.is_some() {
        (container, on_container)
    } else {
        (sc.secondary_container, sc.on_secondary_container)
    };

    let details_area = col()
        .role("button")
        .label(format!("{} details", proj.name))
        .focusable(true)
        .w_full()
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.community_selected_id = Some(sel_id.clone());
        })
        .child({
            // `ProjectPicture`: 120dp, the badge at 76% of the shorter side.
            let mut art = el()
                .w_full()
                .h(120.0)
                .fill(container)
                .center()
                .child(expressive_badge(
                    shape,
                    120.0 * 0.76,
                    accent.alpha(0.24),
                    text(proj.initial.clone())
                        .sp(ty::HEADLINE_LARGE_XBOLD)
                        .color(on_container),
                ));
            if let Some(img) = community_ready_icon(s, proj) {
                art = art.child(
                    el().absolute(0.0, 0.0)
                        .w_full()
                        .h(120.0)
                        .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
                );
            }
            art
        })
        .child(
            col()
                .w_full()
                .px(12.0)
                .pt(12.0)
                .pb(10.0)
                .gap(4.0)
                .child(
                    text(proj.name.clone())
                        .sp(ty::CARD_TITLE_BOLD)
                        .color(sc.on_surface)
                        .truncate(),
                )
                .child(
                    // minLines = 2, maxLines = 2.
                    text(proj.description.clone())
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .wrap()
                        .max_lines(2)
                        .min_h(12.0 * 1.35 * 2.0),
                ),
        );

    let open_btn = card_open_button(proj, "Open".into(), open_bg, open_fg)
        .w_full()
        .on_press(move |s: &mut AppState| {
            s.open_community_link(open_id.clone(), open_name.clone(), url.clone());
        });

    el().key(format!("community.{}", proj.id))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .radius(26.0)
        .clip_rounded(26.0)
        .fill(sc.card)
        .child(
            col()
                .w_full()
                .child(details_area)
                .child(el().w_full().px(12.0).pb(12.0).child(open_btn)),
        )
        .child(
            row()
                .w_full()
                .absolute(0.0, 8.0)
                .px(8.0)
                .justify_end()
                .child(overlay_upvote_pill(proj, upvoted, busy, sc)),
        )
}

fn community_wide_card(
    s: &AppState,
    proj: &CommunityProject,
    upvoted: bool,
    busy: bool,
    sc: Scheme,
) -> El {
    let (container, on_container, accent, _) = project_colors(proj.tint, sc);
    let shape = project_badge_shape(proj.variant);
    let open_id = proj.id.clone();
    let open_name = proj.name.clone();
    let url = proj.url.clone();
    let sel_id = proj.id.clone();
    let (open_bg, open_fg) = if proj.tint.is_some() {
        (container, on_container)
    } else {
        (sc.secondary_container, sc.on_secondary_container)
    };

    let mut text_col = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .padding(12.0)
        .gap(6.0)
        .child(
            text(proj.name.clone())
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface)
                .truncate(),
        )
        .child(
            text(if proj.maker.is_empty() {
                proj.kind_label.clone()
            } else {
                format!("{} · {}", proj.kind_label, proj.maker)
            })
            .sp(ty::LABEL_SMALL)
            .color(sc.on_surface_variant)
            .truncate(),
        );
    if !proj.description.trim().is_empty() {
        text_col = text_col.child(
            text(proj.description.clone())
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .wrap(),
        );
    }
    text_col = text_col.child(
        row()
            .w_full()
            .pt(4.0)
            .gap(8.0)
            .center_y()
            .child(
                card_open_button(proj, proj.open_label.clone(), open_bg, open_fg)
                    .grow(1.0)
                    .shrink()
                    .on_press(move |s: &mut AppState| {
                        s.open_community_link(open_id.clone(), open_name.clone(), url.clone());
                    }),
            )
            .child(upvote_pill(proj, upvoted, busy, false, on_container, sc)),
    );

    row()
        .key(format!("community.{}", proj.id))
        .role("button")
        .label(format!("{} details", proj.name))
        .focusable(true)
        .w_full()
        .radius(26.0)
        .clip_rounded(26.0)
        .fill(sc.card)
        .press_scale(0.99)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.community_selected_id = Some(sel_id.clone());
        })
        .child({
            let mut art =
                el().w(108.0)
                    .min_h(132.0)
                    .fill(container)
                    .center()
                    .child(expressive_badge(
                        shape,
                        66.0,
                        accent.alpha(0.22),
                        text(proj.initial.clone())
                            .sp(ty::HEADLINE_SMALL_EMPH)
                            .color(on_container),
                    ));
            if let Some(img) = community_ready_icon(s, proj) {
                art = art.child(
                    el().absolute(0.0, 0.0)
                        .w(108.0)
                        .h_full()
                        .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
                );
            }
            art
        })
        .child(text_col)
}

fn community_apply_box(apply: &CommunityApply, sc: Scheme) -> El {
    let mut text_col = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(apply.title.clone())
            .sp(ty::TITLE_SMALL_EMPH)
            .color(sc.on_secondary_container)
            .wrap(),
    );
    if !apply.body.trim().is_empty() {
        text_col = text_col.child(
            text(apply.body.clone())
                .sp(ty::BODY_SMALL)
                .color(sc.on_secondary_container.alpha(0.85))
                .wrap(),
        );
    }

    row()
        .key("community.apply")
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(12.0)
        .center_y()
        .radius(24.0)
        .fill(sc.secondary_container)
        .child(
            el().size(44.0, 44.0)
                .radius(22.0)
                .fill(sc.primary_container)
                .center()
                .child(lucide(Icon::MessageSquare, 20.0, sc.on_primary_container)),
        )
        .child(text_col)
        .child(
            button(
                sc,
                "community.apply.button",
                "Add",
                Some(Icon::Plus),
                ButtonKind::Filled,
            )
            .h(40.0)
            .px(16.0)
            .on_press(|s: &mut AppState| s.open_url(COMMUNITY_DISCORD_URL)),
        )
}

fn community_invite_hero(sc: Scheme) -> El {
    let kind_tile = |label: &str, icon: Icon, idx: usize| {
        col()
            .grow(1.0)
            .shrink()
            .py(16.0)
            .px(8.0)
            .gap(10.0)
            .center()
            .corners(row_corners(idx, 3, 24.0, 6.0))
            .fill(sc.card)
            .child(expressive_badge(
                project_badge_shape(idx as i32),
                60.0,
                sc.secondary_container,
                lucide(icon, 24.0, sc.on_secondary_container),
            ))
            .child(
                text(label.to_string())
                    .sp(ty::LABEL_LARGE_EMPH)
                    .color(sc.on_surface),
            )
    };

    col()
        .w_full()
        .gap(14.0)
        .child(
            col()
                .key("community.top.invite")
                .w_full()
                .padding(22.0)
                .gap(12.0)
                .radius(28.0)
                .fill(sc.primary)
                .child(
                    text("Be the first")
                        .sp(ty::DISPLAY_SMALL)
                        .color(sc.on_primary),
                )
                .child(
                    text("Built a VIT-AP app, website, or tool? Share it with everyone on campus.")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_primary.alpha(0.86))
                        .wrap(),
                )
                .child(
                    row()
                        .key("community.top.invite.button")
                        .role("button")
                        .label("Add your project")
                        .focusable(true)
                        .h(44.0)
                        .px(18.0)
                        .gap(8.0)
                        .center()
                        .radius(22.0)
                        .fill(sc.on_primary)
                        .press_scale(0.95)
                        .on_press(|s: &mut AppState| s.open_url(COMMUNITY_DISCORD_URL))
                        .child(lucide(Icon::Plus, 18.0, sc.primary))
                        .child(
                            text("Add your project")
                                .sp(ty::LABEL_LARGE_EMPH)
                                .color(sc.primary),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .px(6.0)
                .pt(4.0)
                .gap(4.0)
                .child(
                    text("Nothing here yet")
                        .sp(ty::HEADLINE_SMALL_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text("Projects made by students will show up here.")
                        .sp(ty::BODY_LARGE)
                        .color(sc.on_surface_variant)
                        .wrap(),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(2.0)
                .child(kind_tile("Apps", Icon::Sparkles, 0))
                .child(kind_tile("Websites", Icon::Globe, 1))
                .child(kind_tile("Tools", Icon::Wrench, 2)),
        )
}

/// Modal project details bottom sheet (`ProjectSheet.kt`), mounted in `lib.rs` inside `sheet-community`.
pub fn community_project_sheet(s: &AppState, sc: Scheme) -> Option<El> {
    let sel_id = s.community_selected_id.as_deref()?;
    let page = s.community.as_ref()?;
    let proj = find_community_project(page, sel_id)?;

    let (container, on_container, accent, _) = project_colors(proj.tint, sc);
    let shape = project_badge_shape(proj.variant);
    let upvoted = s.community_upvotes.contains(&proj.id);
    let busy = s.community_upvote_busy.contains(&proj.id);
    let count_str = format_upvote_count(proj.upvotes);

    let open_id = proj.id.clone();
    let open_name = proj.name.clone();
    let url = proj.url.clone();
    let up_id = proj.id.clone();
    let maker_text = if proj.maker.trim().is_empty() {
        "Made by a student".to_string()
    } else {
        format!("Made by {}", proj.maker)
    };

    // `SheetProjectHeader`: watermark shape + 116dp project badge + kind badge & maker
    let header = el()
        .w_full()
        .min_h(126.0)
        .clip_rounded(20.0)
        .child(
            expressive_badge(BadgeShape::Burst, 168.0, sc.surface_container_high, el())
                .absolute(-22.0, -18.0),
        )
        .child(
            row()
                .w_full()
                .py(4.0)
                .gap(16.0)
                .center_y()
                .child({
                    let mut sheet_art = el()
                        .size(116.0, 116.0)
                        .radius(28.0)
                        .clip_rounded(28.0)
                        .center()
                        .child(expressive_badge(
                            shape,
                            116.0,
                            container,
                            expressive_badge(
                                shape,
                                84.0,
                                accent.alpha(0.2),
                                text(proj.initial.clone())
                                    .sp(ty::DISPLAY_MEDIUM_EMPH)
                                    .color(on_container),
                            ),
                        ));
                    if let Some(img) = community_ready_icon(s, proj) {
                        sheet_art = sheet_art.child(
                            el().absolute(0.0, 0.0)
                                .size(116.0, 116.0)
                                .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
                        );
                    }
                    sheet_art
                })
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(6.0)
                        .child(
                            row()
                                .gap(6.0)
                                .center_y()
                                .child(lucide(
                                    community_kind_icon(&proj.kind_label),
                                    17.0,
                                    sc.primary,
                                ))
                                .child(
                                    text(proj.kind_label.clone())
                                        .sp(ty::TITLE_SMALL_EMPH)
                                        .color(sc.primary),
                                ),
                        )
                        .child(
                            text(maker_text)
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        ),
                ),
        );

    let open_btn = row()
        .key("community.sheet.open")
        .role("button")
        .label(format!("Open {}", proj.name))
        .focusable(true)
        .h(46.0)
        .px(18.0)
        .gap(8.0)
        .center()
        .radius(23.0)
        .fill(sc.primary)
        .press_scale(0.96)
        .on_press(move |s: &mut AppState| {
            s.open_community_link(open_id.clone(), open_name.clone(), url.clone());
        })
        .child(arrow_up_right_icon(18.0, sc.on_primary))
        .child(
            text(proj.open_label.clone())
                .sp(ty::LABEL_LARGE_EMPH)
                .color(sc.on_primary)
                .truncate(),
        );

    let (up_bg, up_fg) = if upvoted {
        (sc.primary, sc.on_primary)
    } else {
        (sc.secondary_container, sc.on_secondary_container)
    };
    let up_label = if upvoted {
        format!("Upvoted · {count_str}")
    } else {
        format!("Upvote · {count_str}")
    };
    let upvote_btn = row()
        .key("community.sheet.upvote")
        .role("button")
        .label(up_label.clone())
        .checked(upvoted)
        .focusable(true)
        .disabled(busy)
        .h(46.0)
        .px(16.0)
        .gap(6.0)
        .center()
        .radius(23.0)
        .fill(up_bg)
        .opacity(if busy { 0.55 } else { 1.0 })
        .press_scale(0.95)
        .motion(springs::fast_spatial())
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.community_upvote_busy.contains(&up_id) {
                return;
            }
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.toggle_community_upvote_now(up_id.clone());
        })
        .child(arrow_up_icon(16.0, up_fg))
        .child(
            text(up_label)
                .sp(ty::nums(ty::LABEL_LARGE_EMPH))
                .color(up_fg),
        );

    let actions = if let Some(src) = proj.source_url.clone() {
        let source_btn = row()
            .key("community.sheet.source")
            .role("button")
            .label("Source")
            .focusable(true)
            .grow(1.0)
            .shrink()
            .h(46.0)
            .px(16.0)
            .gap(8.0)
            .center()
            .radius(23.0)
            .fill(sc.secondary_container)
            .press_scale(0.95)
            .on_press(move |s: &mut AppState| {
                s.open_url(&src);
            })
            .child(code_xml_icon(18.0, sc.on_secondary_container))
            .child(
                text("Source")
                    .sp(ty::LABEL_LARGE_EMPH)
                    .color(sc.on_secondary_container),
            );
        col().w_full().gap(10.0).child(open_btn.w_full()).child(
            row()
                .w_full()
                .gap(10.0)
                .child(upvote_btn.grow(1.0).shrink())
                .child(source_btn),
        )
    } else {
        row()
            .w_full()
            .gap(10.0)
            .child(open_btn.grow(1.0).shrink())
            .child(upvote_btn)
    };

    let mut sheet = col()
        .key("community.sheet")
        .w_full()
        .gap(12.0)
        .child(header)
        .child(
            text(proj.name.clone())
                .sp(ty::HEADLINE_SMALL_EMPH)
                .color(sc.on_surface)
                .wrap(),
        );
    if !proj.description.trim().is_empty() {
        sheet = sheet.child(
            text(proj.description.clone())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
        );
    }
    sheet = sheet
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(lucide(Icon::ExternalLink, 16.0, sc.on_surface_variant))
                .child(
                    text(format!("Opens {}", proj.host))
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .truncate(),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(lucide(Icon::Info, 16.0, sc.on_surface_variant))
                .child(
                    text("Made by students, not by Vitap Mate. Never enter your VTOP password on other sites.")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        )
        .child(actions.pt(4.0));

    Some(sheet)
}
