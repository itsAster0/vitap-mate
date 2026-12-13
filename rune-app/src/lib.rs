//! `vmate-rune`: Pixel-parity Rune GPU-rendered UI for VIT-AP Mate wired directly to `vmate-core`.
//!
//! Matches the Compose Material 3 Expressive design system (`Colors.kt`, `ColorTables.kt`, `Type.kt`,
//! `ExpressivePack.kt`, `Shell.kt`, `Page.kt`, `TabBar.kt`) with embedded `Google Sans Flex`,
//! Lucide SVG vector icons, Material scalloped Cookie/Sunny/Burst badges, and exact M3 spring physics.

#![forbid(unsafe_code)]

use crate::design::SpFont;
mod design;
mod host;
mod icons;
mod pages;
mod screens;
mod state;
pub mod xlsx;

use rune::{
    Anim, App, AppSpec, BackGestureEvent, Chrome, Color, Cx, Edge, El, Haptic, ImpactStrength, Key,
    KeyEvent, Phase, ScrollPos, ScrollSource, ScrollSpec, Transition, Tx, col, el, row, text,
};
use vmate_domain::policy::settings_rows::ThemeMode;
use vmate_domain::policy::settings_rows::rows::SettingsPage;

use crate::design::{
    AppPaletteId, ButtonKind, Scheme, button, eee_comma_d_mmm, empty_state, empty_state_compact,
    group_item_row, list_group, modal_dialog, springs, status_chip, toast_banner,
    top_title_alpha_easing, ty,
};
use crate::icons::{Icon, lucide, nav_icon_filled};
use crate::state::{
    ActiveDialog, AppState, AttendanceFilter, AuthPhase, NavDir, RootTab, SemesterTarget,
    SubScreen, TimetableMode, ToastKind,
};
use vmate_domain::now::NowTab;

const GOOGLE_SANS_FLEX: &[u8] = include_bytes!("../../app/res/font/google_sans_flex.ttf");

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    s.sync_color_scheme();
    let dark = match s.settings.theme_mode {
        ThemeMode::System => cx.env().system_dark,
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    };
    // Match `MainActivity.kt` DPI policy: every phone lays out as a 412dp wide one (clamped within
    // ±15% of its native density), scaled by Settings → Appearance → Display size (0 = System).
    let (vw, vh) = cx.window_size();
    let prev_zoom = s.applied_zoom.get();
    let raw_w = if vw > 1.0 { vw * prev_zoom } else { 390.0 };
    let raw_h = if vh > 1.0 { vh * prev_zoom } else { 844.0 };
    let target_zoom = if s.settings.display_size == 0 || vw <= 1.0 || vh <= 1.0 {
        1.0
    } else {
        let smallest = raw_w.min(raw_h);
        let fitted = if smallest >= 600.0 {
            1.0
        } else {
            (smallest / 412.0).clamp(0.85, 1.15)
        };
        fitted * (s.settings.display_size as f32 / 100.0)
    };
    cx.zoom(target_zoom);
    s.applied_zoom.set(target_zoom);
    design::set_text_scale(cx.system_text_scale());

    let [raw_top, raw_right, raw_bottom, raw_left] = cx.safe_area();
    let safe_top = raw_top / target_zoom;
    let safe_right = raw_right / target_zoom;
    let safe_bottom = raw_bottom / target_zoom;
    let safe_left = raw_left / target_zoom;
    let win_w = raw_w / target_zoom;
    let win_h = raw_h / target_zoom;
    design::set_win_h(win_h);
    let content_w = (win_w - safe_left - safe_right - 32.0).max(260.0);
    let sc = Scheme::resolve(
        s.palette,
        dark,
        s.pure_black,
        cx.env().scale,
        content_w,
        s.settings.haptics,
    );
    let bottom_inset = safe_bottom.max(cx.keyboard_inset() / target_zoom);

    let top = s.top();
    let vtop_active = matches!(s.auth, AuthPhase::SignedIn { .. })
        && (top == Some(SubScreen::VtopWeb) || (top.is_none() && s.active_tab_id == "vtop"));
    let phys_scale = cx.env().scale.max(1.0);
    let vtop_top_px = ((raw_top + 64.0 * target_zoom) * phys_scale).round() as i32;
    let vtop_bottom_px = if top == Some(SubScreen::VtopWeb) {
        (raw_bottom * phys_scale).round() as i32
    } else {
        ((raw_bottom + 82.0 * target_zoom) * phys_scale).round() as i32
    };
    s.sync_vtop_webview(vtop_active, vtop_top_px, vtop_bottom_px, dark);

    if s.auth == AuthPhase::SignedOut {
        let mut root = el()
            .key("app-root")
            .w_full()
            .h_full()
            .pl(safe_left)
            .pr(safe_right)
            .fill(sc.background)
            .child(screens::login::view(s, sc, safe_top, bottom_inset));
        if s.otp_prompt.is_some() {
            root = root.child(bottom_sheet(
                "sheet-otp",
                s,
                sc,
                (safe_top, bottom_inset),
                screens::login::otp_sheet(s, sc),
                |s| s.cancel_otp(),
            ));
        }
        return attach_back_gesture(root, s.can_go_back());
    }

    if s.auth == AuthPhase::PickingSemester {
        let mut root = el()
            .key("app-root")
            .w_full()
            .h_full()
            .pl(safe_left)
            .pr(safe_right)
            .fill(sc.background)
            .child(screens::login::choose_semester_view(
                s,
                sc,
                safe_top,
                bottom_inset,
            ));
        if s.otp_prompt.is_some() {
            root = root.child(bottom_sheet(
                "sheet-otp",
                s,
                sc,
                (safe_top, bottom_inset),
                screens::login::otp_sheet(s, sc),
                |s| s.cancel_otp(),
            ));
        }
        return attach_back_gesture(root, s.can_go_back());
    }

    if s.auth == AuthPhase::Onboarding {
        return attach_back_gesture(
            el().key("app-root")
                .w_full()
                .h_full()
                .pl(safe_left)
                .pr(safe_right)
                .fill(sc.background)
                .child(screens::login::onboarding_view(
                    s,
                    sc,
                    safe_top,
                    bottom_inset,
                )),
            false,
        );
    }

    if s.auth == AuthPhase::InviteGate {
        return attach_back_gesture(
            el().key("app-root")
                .w_full()
                .h_full()
                .pl(safe_left)
                .pr(safe_right)
                .fill(sc.background)
                .child(screens::login::invite_gate_view(
                    s,
                    sc,
                    safe_top,
                    bottom_inset,
                )),
            false,
        );
    }

    // Wrapped is a full-screen story deck.
    if top == Some(SubScreen::Wrapped) {
        return attach_back_gesture(
            col()
                .key("app-root")
                .w_full()
                .h_full()
                .pt(safe_top)
                .pl(safe_left)
                .pr(safe_right)
                .fill(sc.background)
                .child(screens::wrapped::view(s, sc)),
            true,
        );
    }

    // In-app VTOP browser (`VtopScreen.kt`): exact 64dp `VtopToolbar` over native Android `WebView`.
    if top == Some(SubScreen::VtopWeb) {
        let mut root =
            vtop_fullscreen_view(s, sc, safe_top, safe_left, safe_right, bottom_inset, dark);
        if s.vtop_search_open {
            root = root.child(bottom_sheet(
                "sheet-vtop-search",
                s,
                sc,
                (safe_top, bottom_inset),
                vtop_search_sheet(s, sc),
                |st| st.vtop_search_open = false,
            ));
        } else if s.otp_prompt.is_some() {
            root = root.child(bottom_sheet(
                "sheet-otp-vtop",
                s,
                sc,
                (safe_top, bottom_inset),
                screens::login::otp_sheet(s, sc),
                |s| s.cancel_otp(),
            ));
        }
        return attach_back_gesture(root, true);
    }

    let page_w = (win_w - safe_left - safe_right).max(260.0);
    let tabs = s.visible_nav_tabs();
    let tab_count = tabs.len().max(1);
    let active_idx = tabs
        .iter()
        .position(|t| t.id == s.active_tab_id)
        .unwrap_or(0);
    let scrubbing = s.nav_scrub_pos.is_some();
    let last_tab = (tab_count - 1) as f32;
    let display_pos = s
        .nav_scrub_pos
        .unwrap_or(active_idx as f32)
        .clamp(0.0, last_tab);

    // Keep the scroll-to-hide tracker synced with the active tab and current bar height limit.
    let bar_h = 62.0_f32;
    let bar_y = (win_h - bar_h - (bottom_inset + 16.0)).max(0.0);
    let nav_scroll_limit = (win_h - bar_y).max(bar_h + 16.0);
    if let Ok(mut tr) = s.nav_bar_scroll_tracker.lock() {
        tr.limit = nav_scroll_limit;
        if tr.active_tab != s.active_tab_id {
            tr.active_tab = s.active_tab_id.clone();
        }
    }

    // `Shell.kt`: keep all visible root tabs mounted side-by-side in a continuous horizontal pager
    // so nav-bar scrubbing slides pages 1:1 with the finger, tap/release glides on `TabSlideSpec`,
    // and each tab retains its vertical scroll position.
    let root_scroll_pb = bottom_inset + 114.0;
    let root_top_h = safe_top + 64.0;
    let mut tab_pages = Vec::with_capacity(tabs.len());
    for tab in &tabs {
        let is_active = tab.id == s.active_tab_id && top.is_none();
        let tab_body = if let Some(err) = &s.boot_error {
            empty_state(
                sc,
                "boot-error",
                Icon::TriangleAlert,
                "Couldn't start",
                err.as_str(),
            )
        } else {
            root_tab_body(&tab.id, s, sc)
        };
        let tracker = s.nav_bar_scroll_tracker.clone();
        let nav_live_off = s.nav_bar_live_offset.clone();
        let top_live_off = s.root_top_bar_live_offset.clone();
        let pull_off = s.pull_indicator_offset.clone();
        let pull_op = s.pull_indicator_opacity.clone();
        let pull_sc = s.pull_indicator_scale.clone();
        let pull_prog = s.pull_indicator_progress.clone();
        let handle_scroll = s.handle.clone();
        let haptics_on = s.settings.haptics;
        let tab_id_scroll = tab.id.clone();
        let tab_can_refresh = tab.id != "more" && tab.id != "mess";
        let tab_scroll = col()
            .key(format!("screen-root-{}", tab.id))
            .w_full()
            .h_full()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .on_scroll_offset(move |at: ScrollPos| {
                let raw_y = at.offset[1];
                let max_y = at.max[1].max(0.0);
                // Clamp to in-bounds range so bottom rubber-band rebound never pops hidden bars back out.
                let y = raw_y.clamp(0.0, max_y);
                let mut trigger_haptic = false;
                let mut trigger_refresh = false;
                let mut snap_gen: Option<u64> = None;
                if let Ok(mut tr) = tracker.lock() {
                    if tr.active_tab != tab_id_scroll {
                        tr.last_y.insert(tab_id_scroll.clone(), y);
                        return;
                    }
                    // Pull-to-refresh via Rune's native top rubber-band overscroll (`PageScaffold.kt`: 80dp).
                    if tab_can_refresh && raw_y < -0.5 {
                        let pull = (-raw_y).min(112.0);
                        let frac = (pull / 80.0).clamp(0.0, 1.0);
                        pull_off.set([0.0, -40.0 + pull * 0.85]);
                        pull_op.set(frac);
                        pull_sc.set(0.6 + 0.4 * frac);
                        pull_prog.set(frac);
                        if at.source == ScrollSource::Direct {
                            if pull >= 80.0 && !tr.pull_armed {
                                tr.pull_armed = true;
                                trigger_haptic = haptics_on;
                            } else if pull < 80.0 && tr.pull_armed {
                                // Dragging back above the 80dp threshold disarms refresh.
                                tr.pull_armed = false;
                            }
                        } else if at.source == ScrollSource::EdgeReturn && tr.pull_armed {
                            tr.pull_armed = false;
                            trigger_refresh = true;
                        }
                    } else {
                        if tr.pull_armed && at.source == ScrollSource::EdgeReturn {
                            tr.pull_armed = false;
                            trigger_refresh = true;
                        } else if at.source != ScrollSource::Direct {
                            tr.pull_armed = false;
                        }
                        pull_off.set([0.0, -48.0]);
                        pull_op.set(0.0);
                        pull_sc.set(0.6);
                        pull_prog.set(0.0);
                    }

                    let Some(prev) = tr.last_y.insert(tab_id_scroll.clone(), y) else {
                        return;
                    };
                    if max_y < 24.0 || y <= 1.0 {
                        if tr.offset != 0.0 {
                            tr.offset = 0.0;
                            nav_live_off.set([0.0, 0.0]);
                        }
                        if tr.top_bar_offset != 0.0 {
                            tr.top_bar_offset = 0.0;
                            top_live_off.set([0.0, 0.0]);
                        }
                        tr.scroll_gen = tr.scroll_gen.wrapping_add(1);
                    } else if at.source != ScrollSource::EdgeReturn {
                        let dy = y - prev;
                        if dy.abs() > 0.05 {
                            tr.scroll_gen = tr.scroll_gen.wrapping_add(1);
                            // Root `TopAppBar`: `enterAlwaysScrollBehavior(snapAnimationSpec = null)` (0..64dp, 1:1, no snap).
                            let next_top = (tr.top_bar_offset + dy).clamp(0.0, 64.0);
                            if (next_top - tr.top_bar_offset).abs() > 0.05 {
                                tr.top_bar_offset = next_top;
                                top_live_off.set([0.0, -next_top]);
                            }
                            // Floating `NavBar`: 1:1 tracking (`0..limit`) + halfway snap on scroll end.
                            if tr.limit > 0.0 {
                                let next = (tr.offset + dy).clamp(0.0, tr.limit);
                                if (next - tr.offset).abs() > 0.05 {
                                    tr.offset = next;
                                    nav_live_off.set([0.0, next]);
                                }
                                if next > 0.5 && next < tr.limit - 0.5 {
                                    snap_gen = Some(tr.scroll_gen);
                                }
                            }
                        }
                    }
                }
                if trigger_haptic && let Some(h) = handle_scroll.get() {
                    h.update(|_, tx| tx.haptic(Haptic::Impact(ImpactStrength::Medium)));
                }
                if trigger_refresh && let Some(h) = handle_scroll.get() {
                    h.update(|st, _| st.pull_refresh_now());
                }
                if let Some(seq) = snap_gen {
                    schedule_nav_bar_snap(tracker.clone(), nav_live_off.clone(), seq);
                }
            });
        let paused_banner = paused_scope_banner_for(s, sc, &tab.id);
        let mut inner = col()
            .w_full()
            // Community's `CenteredRow` pads 14dp; the other tabs use the 16dp page margin.
            .px(if tab.id == "community" { 14.0 } else { 16.0 })
            .min_h(win_h)
            // Kotlin's timetable week strip sits flush under the top bar; other tabs pad 8dp.
            .pt(root_top_h + if tab.id == "timetable" { 0.0 } else { 8.0 })
            .pb(root_scroll_pb)
            .gap(12.0);
        if let Some(pb) = paused_banner {
            inner = inner.child(pb);
        } else if let Some(sv) = &s.shell_view
            && let Some(notice) = sv
                .client_config
                .notices
                .iter()
                .find(|n| !s.dismissed_notice_ids.contains(&n.id))
        {
            let nid = notice.id.clone();
            let rev = notice.revision;
            let action_url = notice.action_url.clone();
            let action_lbl = notice.action_label.clone();
            let mut banner_row = row()
                .key(format!("client-notice-{}", notice.id))
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .radius(18.0)
                .fill(sc.warning.subtle)
                .border(1.0, sc.warning.base.alpha(0.35))
                .child(lucide(Icon::TriangleAlert, 18.0, sc.warning.on_subtle))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(notice.title.clone())
                                .sp(ty::LABEL_LARGE_EMPH)
                                .color(sc.warning.on_subtle)
                                .truncate(),
                        )
                        .child(
                            text(notice.short_message.clone())
                                .sp(ty::BODY_SMALL)
                                .color(sc.warning.on_subtle.alpha(0.85))
                                .wrap(),
                        ),
                );
            if let (Some(lbl), Some(url)) = (action_lbl, action_url) {
                banner_row = banner_row.child(
                    button(sc, "client-notice.action", lbl, None, ButtonKind::Tonal)
                        .on_press(move |st: &mut AppState| st.open_url(&url)),
                );
            }
            if notice.dismissible {
                banner_row = banner_row.child(
                    el().key("client-notice.dismiss")
                        .role("button")
                        .label("Dismiss notice")
                        .size(28.0, 28.0)
                        .radius(14.0)
                        .center()
                        .focusable(true)
                        .on_press(move |st: &mut AppState| {
                            st.dismiss_notice_now(nid.clone(), rev);
                        })
                        .child(lucide(Icon::X, 15.0, sc.warning.on_subtle)),
                );
            }
            inner = inner.child(banner_row);
        }
        let tab_scroll = tab_scroll.child(inner.child(tab_body.grow(1.0)));

        let mut bar_el = root_top_bar_for(s, sc, &tab.id, is_active)
            .absolute(0.0, safe_top)
            .w_full()
            .fill(sc.background);
        if is_active {
            bar_el = bar_el.live_offset(&s.root_top_bar_live_offset);
        }
        let mut page = el()
            .key(format!("tab-page-{}", tab.id))
            .w(page_w)
            .h_full()
            .min_h(0.0)
            .clip_rounded(0.0)
            .child(tab_scroll)
            .child(bar_el)
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h(safe_top)
                    .fill(sc.background),
            );
        if !is_active {
            page = page.inert();
        }
        tab_pages.push(page);
    }

    let pager_track = row()
        .key("tab-pager-track")
        .w(page_w * tab_count as f32)
        .h_full()
        .offset(-(display_pos * page_w), 0.0)
        .offset_motion(if scrubbing {
            Anim::INSTANT
        } else {
            springs::tab_slide().into()
        })
        .children(tab_pages);

    // Under a pushed sub-screen, the underlying surface recedes `-25%` horizontally and scales
    // to `0.95` (`Shell.kt:236-242`), following predictive-back interactively when swiping back.
    let stack_len = s.stack.len();
    let is_sub = top.is_some();
    let pred_back = if is_sub && !s.has_open_sheet() && s.back_progress > 0.001 {
        s.back_progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let pager_recede = if !is_sub {
        0.0
    } else if stack_len == 1 {
        1.0 - pred_back
    } else {
        1.0
    };
    let recede_spring = if is_sub {
        springs::push_spatial()
    } else {
        springs::pop_spatial()
    };
    let mut pager_host = el()
        .key("tab-pager-host")
        .w_full()
        .h_full()
        .clip_rounded(0.0)
        .offset(-page_w * 0.25 * pager_recede, 0.0)
        .offset_motion(if stack_len == 1 && pred_back > 0.001 {
            Anim::INSTANT
        } else {
            recede_spring.into()
        })
        .scale(if stack_len == 1 && pred_back > 0.001 {
            0.94 + 0.06 * pred_back
        } else {
            1.0 - 0.05 * pager_recede
        })
        .scale_motion(if stack_len == 1 && pred_back > 0.001 {
            Anim::INSTANT
        } else {
            recede_spring.into()
        })
        .opacity(if stack_len == 1 && pred_back > 0.001 {
            0.45 + 0.55 * pred_back
        } else {
            1.0
        })
        .child(pager_track);
    if is_sub {
        pager_host = pager_host.inert();
    }

    let mut stage = el()
        .key("content-stage")
        .w_full()
        .h_full()
        .clip_rounded(0.0)
        .child(pager_host);

    // Mount the underlying stack screen when depth >= 2 so nested pushes & predictive-back reveal
    // `stack[len - 2]` receding `-25%` / `scale 0.95` instead of jumping to the root pager.
    if stack_len >= 2 {
        let under = s.stack[stack_len - 2];
        let under_depth = stack_len - 1;
        let under_recede = 1.0 - pred_back;
        let under_overlay =
            render_sub_screen_overlay(under, under_depth, s, sc, safe_top, bottom_inset, false)
                .offset(-page_w * 0.25 * under_recede, 0.0)
                .offset_motion(if pred_back > 0.001 {
                    Anim::INSTANT
                } else {
                    recede_spring.into()
                })
                .scale(if pred_back > 0.001 {
                    0.94 + 0.06 * pred_back
                } else {
                    1.0 - 0.05 * under_recede
                })
                .scale_motion(if pred_back > 0.001 {
                    Anim::INSTANT
                } else {
                    recede_spring.into()
                })
                .opacity(if pred_back > 0.001 {
                    0.45 + 0.55 * pred_back
                } else {
                    1.0
                })
                .inert();
        stage = stage.child(under_overlay);
    }

    if let Some(sub) = top {
        let mut sub_overlay =
            render_sub_screen_overlay(sub, stack_len, s, sc, safe_top, bottom_inset, true);
        if pred_back > 0.001 {
            // Exact `Shell.kt:297-306` predictive back exit: `scaleOut(0.88) + slide(+width/6) + fadeOut`.
            sub_overlay = sub_overlay
                .offset(page_w * (pred_back / 6.0), 0.0)
                .offset_motion(Anim::INSTANT)
                .scale(1.0 - 0.12 * pred_back)
                .scale_motion(Anim::INSTANT)
                .opacity((1.0 - pred_back).clamp(0.0, 1.0));
        }
        stage = stage.child(sub_overlay);
    }

    // Top-centered pull-to-refresh indicator (`PageScaffold.kt:102-116`):
    // ONLY stays visible during a user-initiated pull-to-refresh (`s.pull_refreshing`),
    // never hovering over screens during boot or background sync (`s.syncing`).
    let active_refreshing = s.is_active_page_loading() || (s.pull_refreshing && s.syncing);
    let can_show_pull = match top {
        None => s.active_tab_id != "more" && s.active_tab_id != "mess",
        Some(
            SubScreen::Timetable
            | SubScreen::Attendance
            | SubScreen::Exams
            | SubScreen::Marks
            | SubScreen::Grades
            | SubScreen::Calendar
            | SubScreen::CoursePage
            | SubScreen::CourseView
            | SubScreen::Outing
            | SubScreen::Biometric
            | SubScreen::Profile
            | SubScreen::Community,
        ) => true,
        _ => false,
    };
    let show_sync_pill = s.pull_refreshing && active_refreshing && can_show_pull;
    let pull_pill = if show_sync_pill {
        crate::design::contained_loading_indicator(
            48.0,
            sc.surface_container_high,
            sc.accent.base,
            sc.dark,
        )
        .key("pull-refresh-indicator")
        .absolute((page_w - 48.0) * 0.5, safe_top + 68.0)
        .inert()
    } else {
        crate::design::pull_loading_indicator(
            48.0,
            sc.surface_container_high,
            sc.accent.base,
            sc.dark,
            &s.pull_indicator_progress,
        )
        .key("pull-refresh-indicator")
        .absolute((page_w - 48.0) * 0.5, safe_top + 68.0)
        .live_offset(&s.pull_indicator_offset)
        .live_opacity(&s.pull_indicator_opacity)
        .live_scale(&s.pull_indicator_scale)
        .inert()
    };
    stage = stage.child(pull_pill);

    let mut shell = el()
        .key("app-root")
        .w_full()
        .h_full()
        .pl(safe_left)
        .pr(safe_right)
        .fill(sc.background)
        .child(stage);

    if top.is_none() {
        shell = shell.child(floating_nav_bar(
            s,
            sc,
            win_w,
            win_h,
            safe_left,
            safe_right,
            bottom_inset,
        ));
    }

    if let Some(key) = &s.course_sheet_key {
        if let Some(course) = s
            .attendance
            .as_ref()
            .and_then(|a| a.courses.iter().find(|c| &c.key == key))
        {
            shell = shell.child(bottom_sheet(
                "sheet-course",
                s,
                sc,
                (safe_top, bottom_inset),
                screens::attendance::course_sheet(s, course, sc),
                |s| s.close_sheets(),
            ));
        }
    } else if let Some(c) = screens::timetable::sheet_class(s) {
        shell = shell.child(bottom_sheet(
            "sheet-class",
            s,
            sc,
            (safe_top, bottom_inset),
            screens::timetable::class_sheet(s, c, sc),
            |s| s.close_sheets(),
        ));
    } else if s.skip_sheet_open {
        shell = shell.child(bottom_sheet(
            "sheet-skip",
            s,
            sc,
            (safe_top, bottom_inset),
            screens::attendance::skip_day_sheet(s, sc),
            |s| s.close_sheets(),
        ));
    } else if s.activity_sheet_open {
        shell = shell.child(bottom_sheet(
            "sheet-activity",
            s,
            sc,
            (safe_top, bottom_inset),
            activity_sheet(s, sc),
            |s| s.close_sheets(),
        ));
    } else if s.community_selected_id.is_some() {
        if let Some(sheet_body) = screens::campus::community_project_sheet(s, sc) {
            shell = shell.child(bottom_sheet(
                "sheet-community",
                s,
                sc,
                (safe_top, bottom_inset),
                sheet_body,
                |s| s.close_sheets(),
            ));
        }
    } else if s.otp_autofill_sheet_open {
        shell = shell.child(bottom_sheet(
            "sheet-otp-autofill",
            s,
            sc,
            (safe_top, bottom_inset),
            screens::settings::otp_autofill_sheet(s, sc),
            |s| s.close_sheets(),
        ));
    } else if s.sign_ins_sheet {
        shell = shell.child(bottom_sheet(
            "sheet-sign-ins",
            s,
            sc,
            (safe_top, bottom_inset),
            screens::account::sign_ins_sheet_view(s, sc),
            |s| s.close_sheets(),
        ));
    } else if s.course_section_sheet_open {
        if let Some(sheet_body) = screens::coursepage::section_sheet(s, sc) {
            shell = shell.child(bottom_sheet(
                "sheet-course-sections",
                s,
                sc,
                (safe_top, bottom_inset),
                sheet_body,
                |s| s.close_sheets(),
            ));
        }
    } else if s.avatar_sheet_open {
        shell = shell.child(bottom_sheet(
            "sheet-avatar",
            s,
            sc,
            (safe_top, bottom_inset),
            avatar_sheet(s, sc),
            |s| s.close_sheets(),
        ));
    } else if let Some(target) = s.semester_sheet_target {
        shell = shell.child(bottom_sheet(
            "sheet-semester",
            s,
            sc,
            (safe_top, bottom_inset),
            semester_sheet(s, target, sc),
            |s| s.close_sheets(),
        ));
    } else if s.otp_prompt.is_some() && s.otp_view == state::OtpView::Sheet {
        shell = shell.child(bottom_sheet(
            "sheet-otp-inapp",
            s,
            sc,
            (safe_top, bottom_inset),
            screens::login::otp_sheet(s, sc),
            |s| {
                s.otp_view = state::OtpView::Compact;
            },
        ));
    }

    // `OtpSheet`'s dock: the docked `OtpPill` or the small `OtpCompactPill`, above the nav bar.
    let otp_pill_shown = s.otp_prompt.is_some() && s.otp_view != state::OtpView::Sheet;
    if let Some(otp) = &s.otp_prompt
        && otp_pill_shown
    {
        let life = vmate_core::otp_lifetime_secs() as i64;
        let elapsed = ((s.now_ms - otp.issued_at_ms).max(0)) / 1000;
        let rem = (life - elapsed).max(0);
        let frac = (rem as f32 / life.max(1) as f32).clamp(0.0, 1.0);
        let clock = format!("{}:{:02}", rem / 60, rem % 60);
        let expired = rem == 0 && !otp.resending;
        let pill_bottom = if top.is_none() {
            bottom_inset.max(12.0) + 84.0
        } else {
            bottom_inset.max(16.0) + 16.0
        };
        let reopen = |st: &mut AppState| {
            st.close_sheets();
            st.otp_view = state::OtpView::Sheet;
        };
        let pill = if s.otp_view == state::OtpView::Compact {
            row()
                .key("otp.reopen")
                .role("button")
                .label("Enter the VTOP code")
                .focusable(true)
                .px(16.0)
                .py(12.0)
                .gap(8.0)
                .center_y()
                .radius(999.0)
                .fill(sc.surface_container_high)
                .shadow(
                    3.0,
                    12.0,
                    Color::BLACK.alpha(if sc.dark { 0.4 } else { 0.18 }),
                )
                .press_scale(0.96)
                .on_press(reopen)
                .child(lucide(Icon::ShieldCheck, 18.0, sc.primary))
                .child(
                    text(if rem > 0 {
                        format!("OTP · {clock}")
                    } else if otp.resending {
                        "OTP · Resending…".into()
                    } else {
                        "OTP expired · Resend".into()
                    })
                    .sp(ty::nums(ty::LABEL_LARGE_EMPH))
                    .color(sc.primary),
                )
        } else {
            let badge = if expired { sc.danger } else { sc.accent };
            let (title, subtitle) = if rem > 0 {
                (format!("VTOP code sent · {clock}"), "Tap Enter when ready")
            } else if otp.resending {
                ("Sending new code…".to_string(), "Check your inbox shortly")
            } else {
                ("Code expired".to_string(), "Tap to request a new code")
            };
            let busy = otp.busy;
            let mut top_row = row().w_full().center_y();
            let mut dock = col()
                .key("otp.pill")
                .role("button")
                .label(title.clone())
                .focusable(true)
                .w(win_w - safe_left - safe_right - 32.0)
                .max_w(560.0)
                .pl(8.0)
                .pr(if busy { 8.0 } else { 4.0 })
                .pt(6.0)
                .pb(4.0)
                .radius(999.0)
                .fill(sc.surface_container_high)
                .shadow(
                    4.0,
                    16.0,
                    Color::BLACK.alpha(if sc.dark { 0.4 } else { 0.16 }),
                )
                .on_press(reopen);
            top_row = top_row
                .child(icons::expressive_badge(
                    icons::BadgeShape::Cookie9,
                    36.0,
                    badge.subtle,
                    lucide(Icon::MailCheck, 18.0, badge.on_subtle),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .px(10.0)
                        .child(
                            text(title)
                                .sp(ty::nums(ty::LABEL_LARGE_EMPH))
                                .color(sc.on_surface)
                                .truncate(),
                        )
                        .child(
                            text(subtitle)
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .truncate(),
                        ),
                )
                .child(
                    design::button_sm(
                        sc,
                        "otp.pill.enter",
                        if expired { "Resend" } else { "Enter" },
                        None,
                        ButtonKind::Filled,
                    )
                    .on_press(reopen),
                );
            if !busy {
                top_row = top_row.child(
                    el().key("otp.pill.dismiss")
                        .role("button")
                        .label("Collapse to small pill")
                        .size(36.0, 36.0)
                        .radius(18.0)
                        .center()
                        .focusable(true)
                        .on_press(|st: &mut AppState| st.otp_view = state::OtpView::Compact)
                        .child(lucide(Icon::X, 16.0, sc.on_surface_variant)),
                );
            }
            dock = dock.child(top_row);
            if rem > 0 {
                dock = dock.child(el().w_full().px(12.0).pt(4.0).child(
                    crate::design::progress_bar(
                        "otp.pill.bar",
                        frac,
                        2.5,
                        sc.accent.base,
                        sc.surface_container_highest,
                    ),
                ));
            }
            dock
        };
        shell = shell.child(
            row()
                .key("otp-dock")
                .pin(Some(safe_left), None, Some(safe_right), Some(pill_bottom))
                .justify_center()
                .transition(Transition::opacity().combined(Transition::scale(0.9)))
                .motion(springs::fast_spatial())
                .child(pill),
        );
    }

    // Consent overlays driven by `ShellView.consent` (`CookieConsentDialog`, `RegnoSheet`, `HandoverSheet`).
    if let Some(sv) = &s.shell_view {
        match &sv.consent {
            vmate_domain::policy::consent::ConsentAsk::None => {}
            vmate_domain::policy::consent::ConsentAsk::Cookie {
                id,
                flow,
                payload,
                action,
                server,
                ..
            } => {
                let cid = *id;
                let cflow = flow.clone();
                let cflow2 = flow.clone();
                let remember = s.consent_remember_cookie;
                let what = match payload {
                    vmate_domain::policy::consent::CookiePayload::Cookie => {
                        "your current VTOP session cookie"
                    }
                    vmate_domain::policy::consent::CookiePayload::CookieAndPassword => {
                        "your VTOP session cookie and saved password"
                    }
                };
                shell = shell.child(modal_dialog(
                    sc,
                    "dialog-consent-cookie",
                    Some(Icon::Cookie),
                    sc.accent,
                    "Share VTOP session?",
                    col()
                        .w_full()
                        .gap(10.0)
                        .child(
                            text(format!(
                                "To {action}, Vitap Mate needs to send {what} to {server}."
                            ))
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface_variant)
                            .wrap(),
                        )
                        .child(
                            row()
                                .key("consent.cookie.remember")
                                .role("checkbox")
                                .label("Don't ask again for this")
                                .checked(remember)
                                .focusable(true)
                                .w_full()
                                .py(4.0)
                                .gap(10.0)
                                .center_y()
                                .on_press(|st: &mut AppState| {
                                    st.consent_remember_cookie = !st.consent_remember_cookie;
                                })
                                .child(
                                    el().size(20.0, 20.0)
                                        .radius(6.0)
                                        .fill(if remember {
                                            sc.primary
                                        } else {
                                            Color::TRANSPARENT
                                        })
                                        .border(
                                            1.5,
                                            if remember {
                                                sc.primary
                                            } else {
                                                sc.outline_variant
                                            },
                                        )
                                        .center()
                                        .child(if remember {
                                            lucide(Icon::Check, 13.0, sc.on_primary)
                                        } else {
                                            el()
                                        }),
                                )
                                .child(
                                    text("Remember my choice")
                                        .sp(ty::BODY_MEDIUM)
                                        .color(sc.on_surface),
                                ),
                        ),
                    row()
                        .w_full()
                        .justify_end()
                        .gap(8.0)
                        .child(
                            button(
                                sc,
                                "consent.cookie.deny",
                                "Don't send",
                                None,
                                ButtonKind::Tonal,
                            )
                            .on_press(move |st: &mut AppState| {
                                st.answer_consent(
                                    cid,
                                    cflow.clone(),
                                    vmate_domain::policy::consent::ConsentAnswer::Cookie {
                                        answer: vmate_domain::policy::consent::CookieAnswer::Deny,
                                    },
                                );
                            }),
                        )
                        .child(
                            button(
                                sc,
                                "consent.cookie.allow",
                                "Allow",
                                None,
                                ButtonKind::Filled,
                            )
                            .on_press(move |st: &mut AppState| {
                                let rem = st.consent_remember_cookie;
                                st.answer_consent(
                                    cid,
                                    cflow2.clone(),
                                    vmate_domain::policy::consent::ConsentAnswer::Cookie {
                                        answer:
                                            vmate_domain::policy::consent::CookieAnswer::Allow {
                                                remember: rem,
                                            },
                                    },
                                );
                            }),
                        ),
                ));
            }
            vmate_domain::policy::consent::ConsentAsk::Regno { id, flow } => {
                let cid = *id;
                let cflow = flow.clone();
                let cflow2 = flow.clone();
                shell = shell.child(modal_dialog(
                    sc,
                    "dialog-consent-regno",
                    Some(Icon::ShieldCheck),
                    sc.accent,
                    "Share your registration number?",
                    text("Vitap Mate's server uses your VIT-AP registration number to link features like OTP forwarding, connected apps, and feedback. You can turn this off anytime in Account settings.")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .wrap(),
                    row()
                        .w_full()
                        .justify_end()
                        .gap(8.0)
                        .child(
                            button(sc, "consent.regno.no", "Not now", None, ButtonKind::Tonal)
                                .on_press(move |st: &mut AppState| {
                                    st.answer_consent(
                                        cid,
                                        cflow.clone(),
                                        vmate_domain::policy::consent::ConsentAnswer::Regno {
                                            answer: vmate_domain::policy::consent::RegnoAnswer::NotNow,
                                        },
                                    );
                                }),
                        )
                        .child(
                            button(sc, "consent.regno.yes", "Share", None, ButtonKind::Filled)
                                .on_press(move |st: &mut AppState| {
                                    st.answer_consent(
                                        cid,
                                        cflow2.clone(),
                                        vmate_domain::policy::consent::ConsentAnswer::Regno {
                                            answer: vmate_domain::policy::consent::RegnoAnswer::Share,
                                        },
                                    );
                                }),
                        ),
                ));
            }
            vmate_domain::policy::consent::ConsentAsk::Handover { id, flow, ask, .. } => {
                let cid = *id;
                let cflow = flow.clone();
                let cflow2 = flow.clone();
                let asker = ask
                    .asker
                    .as_ref()
                    .map(|a| a.key_label.as_str())
                    .unwrap_or("A connected app");
                shell = shell.child(modal_dialog(
                    sc,
                    "dialog-consent-handover",
                    Some(Icon::KeyRound),
                    sc.accent,
                    "Approve session handover?",
                    text(format!(
                        "{asker} is asking for your live VTOP session via {}. Only approve if you just triggered this.",
                        ask.server
                    ))
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
                    row()
                        .w_full()
                        .justify_end()
                        .gap(8.0)
                        .child(
                            button(sc, "consent.handover.deny", "Deny", None, ButtonKind::Tonal)
                                .on_press(move |st: &mut AppState| {
                                    st.answer_consent(
                                        cid,
                                        cflow.clone(),
                                        vmate_domain::policy::consent::ConsentAnswer::Handover {
                                            answer: vmate_domain::policy::consent::HandoverAnswer::Deny,
                                        },
                                    );
                                }),
                        )
                        .child(
                            button(sc, "consent.handover.allow", "Approve", None, ButtonKind::Filled)
                                .on_press(move |st: &mut AppState| {
                                    st.answer_consent(
                                        cid,
                                        cflow2.clone(),
                                        vmate_domain::policy::consent::ConsentAnswer::Handover {
                                            answer: vmate_domain::policy::consent::HandoverAnswer::Approve,
                                        },
                                    );
                                }),
                        ),
                ));
            }
        }
    }

    if let Some(dlg) = &s.active_dialog {
        shell = shell.child(render_dialog(s, dlg, sc));
    } else if !s.has_open_sheet()
        && !s.is_demo()
        && top != Some(SubScreen::VitianBackup)
        && let Some(vb) = &s.vitian
        && vb.available
        && vb.enabled
        && let vmate_domain::vitian::VitianStatus::Expired { linked_at } = vb.status
        && s.vitian_expired_dismissed_at != Some(linked_at)
    {
        shell = shell.child(modal_dialog(
            sc,
            "dialog-vitian-expired",
            Some(Icon::ShieldX),
            sc.warning,
            "VITian backup expired",
            text("Your VITian backup session ended, so refreshes will ask for VTOP OTP again. Renew it now with a quick email code?")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    button(sc, "vitian.expired.later", "Later", None, ButtonKind::Tonal)
                        .on_press(move |st: &mut AppState| {
                            st.vitian_expired_dismissed_at = Some(linked_at);
                        }),
                )
                .child(
                    button(sc, "vitian.expired.renew", "Renew", None, ButtonKind::Filled)
                        .on_press(move |st: &mut AppState| {
                            st.vitian_expired_dismissed_at = Some(linked_at);
                            st.push(SubScreen::VitianBackup);
                        }),
                ),
        ));
    }

    // Update available pill (`UpdatePill.kt`) when `ShellView.client_config.update` has an update.
    if top.is_none()
        && !otp_pill_shown
        && s.toast.is_none()
        && let Some(sv) = &s.shell_view
        && let Some(upd) = &sv.client_config.update
        && upd.update_available
    {
        let upd_url = upd.update_url.clone();
        let ver = upd.latest_version.as_deref().unwrap_or("available");
        let note = upd
            .note
            .clone()
            .unwrap_or_else(|| "A newer version of Vitap Mate is ready.".into());
        let pill_bottom = bottom_inset.max(12.0) + 84.0;
        let pill_y = (win_h - pill_bottom - 52.0).max(safe_top + 64.0);
        shell = shell.child(
            row()
                .key("update-available-pill")
                .absolute(safe_left + 16.0, pill_y)
                .w((win_w - safe_left - safe_right - 32.0).max(200.0))
                .px(14.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .radius(20.0)
                .fill(sc.accent.subtle)
                .border(1.0, sc.accent.base.alpha(0.35))
                .child(lucide(Icon::CloudDownload, 18.0, sc.accent.base))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(format!("Update {ver}"))
                                .sp(ty::LABEL_LARGE_EMPH)
                                .color(sc.accent.on_subtle),
                        )
                        .child(
                            text(note)
                                .sp(ty::BODY_SMALL)
                                .color(sc.accent.on_subtle.alpha(0.85))
                                .truncate(),
                        ),
                )
                .child(
                    button(sc, "update.open", "Update", None, ButtonKind::Filled).on_press(
                        move |st: &mut AppState| {
                            if !upd_url.is_empty() {
                                st.open_url(&upd_url);
                            }
                        },
                    ),
                ),
        );
    }

    if let Some(toast) = &s.toast {
        let tone = match toast.kind {
            ToastKind::Neutral => sc.neutral,
            ToastKind::Success => sc.success,
            ToastKind::Warning => sc.warning,
            ToastKind::Danger => sc.danger,
        };
        let mut toast_bottom = if top.is_none() {
            bottom_inset.max(12.0) + 84.0
        } else {
            bottom_inset.max(16.0) + 12.0
        };
        if otp_pill_shown {
            toast_bottom += 76.0;
        }
        let approx_h = if toast.subtitle.is_some() { 68.0 } else { 52.0 };
        let toast_y = (win_h - toast_bottom - approx_h).max(safe_top + 56.0);
        let action_lbl = toast.action.as_ref().map(|(l, _)| l.as_str());
        shell = shell.child(
            el().key("toast-host")
                .absolute(safe_left + 16.0, toast_y)
                .w((win_w - safe_left - safe_right - 32.0).max(200.0))
                .transition(Transition::move_edge(Edge::Bottom))
                .motion(springs::default_effects())
                .child(toast_banner(
                    sc,
                    toast.title.clone(),
                    toast.subtitle.as_deref(),
                    tone,
                    action_lbl,
                    s.toast_drag_x,
                )),
        );
    }

    // Changes overflow menu popup (`Inbox.kt:150-164`)
    if s.changes_menu_open && top == Some(SubScreen::Changes) {
        let unread = s.changes_fresh.len().max(s.changes_unseen as usize);
        let mut menu_card = col()
            .key("changes.menu.popup")
            .w(210.0)
            .padding(6.0)
            .gap(4.0)
            .radius(18.0)
            .fill(sc.surface_container_high)
            .border(1.0, sc.outline_variant.alpha(0.55))
            .shadow(
                6.0,
                18.0,
                Color::BLACK.alpha(if sc.dark { 0.45 } else { 0.16 }),
            )
            .on_press(|_: &mut AppState| {});
        if unread > 0 {
            menu_card = menu_card.child(
                row()
                    .key("changes.menu.mark_read")
                    .role("button")
                    .label("Mark all read")
                    .focusable(true)
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .gap(10.0)
                    .center_y()
                    .radius(12.0)
                    .press_scale(0.97)
                    .on_press(|st: &mut AppState| {
                        st.changes_menu_open = false;
                        st.mark_all_changes_read_now();
                        st.show_toast("All changes marked read", None, ToastKind::Neutral);
                    })
                    .child(lucide(Icon::Check, 16.0, sc.on_surface))
                    .child(
                        text("Mark all read")
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface),
                    ),
            );
        }
        menu_card = menu_card.child(
            row()
                .key("changes.menu.clear")
                .role("button")
                .label("Clear all changes")
                .focusable(true)
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .radius(12.0)
                .press_scale(0.97)
                .on_press(|st: &mut AppState| {
                    st.changes_menu_open = false;
                    st.active_dialog = Some(ActiveDialog::ConfirmClearChanges {
                        count: st.changes.len(),
                    });
                })
                .child(lucide(Icon::Trash2, 16.0, sc.danger.base))
                .child(text("Clear all").sp(ty::BODY_MEDIUM).color(sc.danger.base)),
        );
        shell = shell.child(
            el().key("changes.menu.backdrop")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .on_press(|st: &mut AppState| st.changes_menu_open = false)
                .child(
                    row()
                        .w_full()
                        .pt(safe_top + 60.0)
                        .pr(16.0)
                        .justify_end()
                        .child(menu_card),
                ),
        );
    }

    attach_back_gesture(shell, s.can_go_back())
}

/// Renders a per-page kill-switch banner when `ShellView.client_config.paused_scopes` matches.
fn paused_scope_banner_for(s: &AppState, sc: Scheme, page_id: &str) -> Option<El> {
    let sv = s.shell_view.as_ref()?;
    let scope_match = match page_id {
        "timetable" => "vtop_timetable",
        "attendance" => "vtop_attendance",
        "exams" | "mess_or_exams" => "vtop_exams",
        "marks" => "vtop_marks",
        "grades" => "vtop_grades",
        "coursepage" => "vtop_course_page",
        "outing" => "vtop_outing",
        "biometric" => "vtop_biometric",
        _ => "",
    };
    let paused =
        sv.client_config.paused_scopes.iter().find(|p| {
            p.scope == "vtop_all" || (!scope_match.is_empty() && p.scope == scope_match)
        })?;
    Some(
        row()
            .key(format!("paused-scope-{}", paused.scope))
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(10.0)
            .center_y()
            .radius(18.0)
            .fill(sc.warning.subtle)
            .border(1.0, sc.warning.base.alpha(0.35))
            .child(lucide(Icon::TriangleAlert, 18.0, sc.warning.on_subtle))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(paused.title.clone())
                            .sp(ty::LABEL_LARGE_EMPH)
                            .color(sc.warning.on_subtle)
                            .truncate(),
                    )
                    .child(
                        text(paused.message.clone())
                            .sp(ty::BODY_SMALL)
                            .color(sc.warning.on_subtle.alpha(0.88))
                            .wrap(),
                    ),
            ),
    )
}

/// Mounts `El::on_back_gesture` only when the app has something to unwind (sheet, pushed screen,
/// or non-Timetable tab) so Android plays its native predictive back-to-home animation on root.
fn attach_back_gesture(root: El, can_go_back: bool) -> El {
    if !can_go_back {
        return root;
    }
    root.on_back_gesture(|s: &mut AppState, ev, tx| match ev {
        BackGestureEvent::Started { .. } => {
            s.back_progress = 0.0;
            s.can_go_back()
        }
        BackGestureEvent::Progressed { progress, .. } => {
            s.back_progress = progress.clamp(0.0, 1.0);
            s.can_go_back()
        }
        BackGestureEvent::Cancelled => {
            s.back_progress = 0.0;
            true
        }
        BackGestureEvent::Committed => {
            s.back_progress = 0.0;
            let handled = s.go_back();
            if handled && s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            handled
        }
    })
}

fn root_tab_body(tab_id: &str, s: &AppState, sc: Scheme) -> El {
    match tab_id {
        "timetable" => screens::timetable::view(s, sc),
        "attendance" => screens::attendance::view(s, sc),
        "mess_or_exams" => match s.now_tab {
            NowTab::Exams => screens::exams::view(s, sc),
            NowTab::Meal { .. } | NowTab::Menu => screens::campus::mess(s, sc),
        },
        "exams" => screens::exams::view(s, sc),
        "mess" => screens::campus::mess(s, sc),
        "marks" => screens::marks::view(s, sc),
        "grades" => screens::grades::view(s, sc),
        "calendar" => screens::more::sub_screen(SubScreen::Calendar, s, sc),
        "coursepage" => screens::coursepage::view(s, sc),
        "outing" => screens::campus::outing(s, sc),
        "biometric" => screens::campus::biometric(s, sc),
        "docs" => screens::campus::docs(s, sc),
        "profile" => screens::more::sub_screen(SubScreen::Profile, s, sc),
        "vtop" => screens::account::vtop(s, sc),
        "community" => screens::campus::community(s, sc),
        "inbox" => screens::changes::view(s, sc),
        "settings" => screens::settings::view(s, SettingsPage::Main, sc),
        _ => screens::more::more_hub(s, sc),
    }
}

/// Debounced halfway snap for `NavBarScrollState` (`NavBar.kt:61-70`): after 140ms of scroll
/// settle, springs a partially-hidden nav bar to `0` (`<= 50%`) or `limit` (`> 50%`) using
/// `spring(dampingRatio = 0.9, stiffness = 1400)` without triggering view rebuilds.
fn schedule_nav_bar_snap(
    tracker: std::sync::Arc<std::sync::Mutex<crate::state::NavBarScrollTracker>>,
    live_off: rune::Live<[f32; 2]>,
    seq: u64,
) {
    if cfg!(test) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(140));
        let (mut y, target) = {
            let Ok(tr) = tracker.lock() else {
                return;
            };
            if tr.scroll_gen != seq
                || tr.limit <= 0.0
                || tr.offset <= 0.5
                || tr.offset >= tr.limit - 0.5
            {
                return;
            }
            let dst = if tr.offset > tr.limit * 0.5 {
                tr.limit
            } else {
                0.0
            };
            (tr.offset, dst)
        };
        let mut v = 0.0_f32;
        let k = 1400.0_f32;
        let c = 2.0 * 0.9 * k.sqrt();
        let dt = 1.0_f32 / 120.0;
        for _ in 0..40 {
            {
                let Ok(mut tr) = tracker.lock() else {
                    return;
                };
                if tr.scroll_gen != seq {
                    return;
                }
                let a = -k * (y - target) - c * v;
                v += a * dt;
                y += v * dt;
                if (y - target).abs() < 0.35 && v.abs() < 4.0 {
                    tr.offset = target;
                    live_off.set([0.0, target]);
                    return;
                }
                tr.offset = y;
                live_off.set([0.0, y]);
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        if let Ok(mut tr) = tracker.lock()
            && tr.scroll_gen == seq
        {
            tr.offset = target;
            live_off.set([0.0, target]);
        }
    });
}

/// Full-screen `VtopScreen.kt` + `VtopToolbar.kt`: pinned 64dp toolbar (`ArrowLeft`, `"VTOP"` +
/// lock `"vtop.vitap.ac.in"`, Home, Reload, More menu with `Reload from scratch` + Dark/Compact/
/// Desktop switches) over the native Android `RuneVtopWebView` overlay.
fn vtop_fullscreen_view(
    s: &AppState,
    sc: Scheme,
    safe_top: f32,
    safe_left: f32,
    safe_right: f32,
    bottom_inset: f32,
    system_dark: bool,
) -> El {
    use vmate_domain::policy::settings_rows::{SettingChange, rows::SwitchKey};

    let ready = s.vtop_url.is_some() && !s.vtop_loading;
    let vtop_dark = s.vtop_dark_override.unwrap_or(system_dark);
    let compact = s.settings.vtop_compact;
    let desktop = s.settings.vtop_desktop;
    let bar_title = s
        .vtop_page_title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "VTOP".into());

    let toolbar = row()
        .key("vtop.toolbar")
        .w_full()
        .h(64.0)
        .pl(4.0)
        .pr(4.0)
        .gap(2.0)
        .center_y()
        .fill(sc.background)
        .child(
            el().key("nav.back")
                .role("button")
                .label("Close")
                .size(48.0, 48.0)
                .radius(24.0)
                .center()
                .focusable(true)
                .press_scale(0.92)
                .on_press(|st: &mut AppState| st.pop())
                .child(lucide(Icon::ArrowLeft, 24.0, sc.on_surface)),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(bar_title)
                        .sp(ty::TITLE_MEDIUM)
                        .color(sc.on_surface)
                        .truncate(),
                )
                .child(
                    row()
                        .center_y()
                        .gap(4.0)
                        .child(lucide(Icon::Lock, 12.0, sc.on_surface_variant))
                        .child(
                            text("vtop.vitap.ac.in")
                                .sp(ty::LABEL_SMALL)
                                .color(sc.on_surface_variant)
                                .truncate(),
                        ),
                ),
        )
        .child(
            el().key("vtop.search.open")
                .role("button")
                .label("Search VTOP pages")
                .size(44.0, 44.0)
                .radius(22.0)
                .center()
                .focusable(true)
                .disabled(!ready)
                .press_scale(0.92)
                .on_press(|st: &mut AppState, tx: &mut Tx| {
                    if st.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    st.open_vtop_search();
                })
                .child(lucide(
                    Icon::Search,
                    20.0,
                    if ready {
                        sc.on_surface_variant
                    } else {
                        sc.on_surface_variant.alpha(0.38)
                    },
                )),
        )
        .child(
            el().key("vtop.home")
                .role("button")
                .label("VTOP Home")
                .size(44.0, 44.0)
                .radius(22.0)
                .center()
                .focusable(true)
                .disabled(!ready)
                .press_scale(0.92)
                .on_press(|st: &mut AppState, tx: &mut Tx| {
                    if st.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    st.vtop_page_title = None;
                    rune::vtop_command("home", "", "");
                })
                .child(lucide(
                    Icon::House,
                    20.0,
                    if ready {
                        sc.on_surface_variant
                    } else {
                        sc.on_surface_variant.alpha(0.38)
                    },
                )),
        )
        .child(
            el().key("vtop.menu")
                .role("button")
                .label("More")
                .size(44.0, 44.0)
                .radius(22.0)
                .center()
                .focusable(true)
                .press_scale(0.92)
                .on_press(|st: &mut AppState, tx: &mut Tx| {
                    if st.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    st.vtop_menu_open = !st.vtop_menu_open;
                })
                .child(lucide(Icon::EllipsisVertical, 20.0, sc.on_surface_variant)),
        );

    let body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(20.0)
        .pt(24.0)
        .pb(bottom_inset.max(20.0))
        .center()
        .child(screens::account::vtop_view(s, sc));

    let mut root = el()
        .key("app-root")
        .w_full()
        .h_full()
        .pl(safe_left)
        .pr(safe_right)
        .fill(sc.background)
        .child(
            col()
                .w_full()
                .h_full()
                .pt(safe_top)
                .child(toolbar)
                .child(body),
        );

    if s.vtop_menu_open {
        let toggle_row = |key: &'static str, label: &'static str, on: bool| {
            let (track, thumb) = if on {
                (sc.primary, sc.on_primary)
            } else {
                (sc.surface_container_highest, sc.on_surface_variant)
            };
            let d = if on { 20.0 } else { 14.0 };
            let x = if on { 44.0 - 4.0 - d } else { 6.0 };
            row()
                .key(key)
                .role("button")
                .label(label)
                .focusable(true)
                .w_full()
                .px(14.0)
                .py(11.0)
                .justify_between()
                .center_y()
                .radius(12.0)
                .press_scale(0.98)
                .child(text(label).sp(ty::BODY_LARGE).color(sc.on_surface))
                .child(
                    el().w(44.0).h(26.0).radius(13.0).fill(track).child(
                        el().absolute(x, (26.0 - d) / 2.0)
                            .size(d, d)
                            .radius(d / 2.0)
                            .fill(thumb)
                            .motion(springs::fast_spatial()),
                    ),
                )
        };

        let menu_card = col()
            .key("vtop.menu.popup")
            .w(260.0)
            .padding(8.0)
            .gap(4.0)
            .radius(20.0)
            .fill(sc.surface_container_high)
            .border(1.0, sc.outline_variant.alpha(0.6))
            .on_press(|_: &mut AppState| {})
            .child(
                row()
                    .key("vtop.reload_page")
                    .role("button")
                    .label("Reload page")
                    .focusable(true)
                    .w_full()
                    .px(14.0)
                    .py(11.0)
                    .gap(10.0)
                    .center_y()
                    .radius(12.0)
                    .press_scale(0.98)
                    .on_press(|st: &mut AppState| {
                        st.vtop_menu_open = false;
                        rune::vtop_command("reload", "", "");
                    })
                    .child(lucide(Icon::RefreshCw, 18.0, sc.on_surface_variant))
                    .child(text("Reload page").sp(ty::BODY_MEDIUM).color(sc.on_surface)),
            )
            .child(
                row()
                    .key("vtop.clear_saved")
                    .role("button")
                    .label("Reload VTOP from scratch")
                    .focusable(true)
                    .w_full()
                    .px(14.0)
                    .py(11.0)
                    .gap(10.0)
                    .center_y()
                    .radius(12.0)
                    .press_scale(0.98)
                    .on_press(|st: &mut AppState| {
                        st.vtop_menu_open = false;
                        rune::vtop_command("clear_cache", "", "");
                        st.show_toast(
                            "Reloading VTOP",
                            Some("Site files will reload fresh.".into()),
                            ToastKind::Neutral,
                        );
                    })
                    .child(lucide(Icon::Trash2, 18.0, sc.on_surface_variant))
                    .child(
                        text("Reload VTOP from scratch")
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface),
                    ),
            )
            .child(
                row()
                    .key("vtop.open_external")
                    .role("button")
                    .label("Open in external browser")
                    .focusable(true)
                    .w_full()
                    .px(14.0)
                    .py(11.0)
                    .gap(10.0)
                    .center_y()
                    .radius(12.0)
                    .press_scale(0.98)
                    .on_press(|st: &mut AppState| {
                        st.vtop_menu_open = false;
                        st.open_url("https://vtop.vitap.ac.in/vtop/open/page");
                    })
                    .child(lucide(Icon::ExternalLink, 18.0, sc.on_surface_variant))
                    .child(
                        text("Open in browser")
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface),
                    ),
            )
            .child(
                el().w_full()
                    .h(1.0)
                    .my(4.0)
                    .fill(sc.outline_variant.alpha(0.5)),
            )
            .child(
                toggle_row("vtop.menu.dark", "Dark pages", vtop_dark).on_press(
                    move |st: &mut AppState, tx: &mut Tx| {
                        if st.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        let next = !st.vtop_dark_override.unwrap_or(system_dark);
                        st.vtop_dark_override = Some(next);
                        st.vtop_apply_prefs(system_dark);
                    },
                ),
            )
            .child(
                toggle_row("vtop.menu.compact", "Compact view", compact).on_press(
                    move |st: &mut AppState, tx: &mut Tx| {
                        if st.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        let next = !st.settings.vtop_compact;
                        st.set_setting(SettingChange::Switch {
                            key: SwitchKey::VtopCompact,
                            value: next,
                        });
                        st.vtop_apply_prefs(system_dark);
                    },
                ),
            )
            .child(
                toggle_row("vtop.menu.desktop", "Desktop mode", desktop).on_press(
                    move |st: &mut AppState, tx: &mut Tx| {
                        if st.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        let next = !st.settings.vtop_desktop;
                        st.set_setting(SettingChange::Switch {
                            key: SwitchKey::VtopDesktop,
                            value: next,
                        });
                        st.vtop_apply_prefs(system_dark);
                    },
                ),
            );

        root = root.child(
            el().key("vtop.menu.backdrop")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(Color::srgba_u8(0, 0, 0, 72))
                .on_press(|st: &mut AppState| st.vtop_menu_open = false)
                .child(
                    row()
                        .w_full()
                        .pt(safe_top + 60.0)
                        .pr(12.0)
                        .justify_end()
                        .child(menu_card),
                ),
        );
    }

    root
}

/// Exact `VtopSearch.kt`: searchable bottom sheet over VTOP's sidebar pages + `Core::vtop_recent`.
fn vtop_search_sheet(s: &AppState, sc: Scheme) -> El {
    let q = s.vtop_search_query.text.trim().to_ascii_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();

    let mut search_bar = row()
        .key("vtop.search.field")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(10.0)
        .radius(999.0)
        .fill(sc.surface_container_high)
        .center_y()
        .child(lucide(Icon::Search, 18.0, sc.on_surface_variant))
        .child(
            rune::text_input(&s.vtop_search_query, ty::BODY_LARGE)
                .key("vtop.search.input")
                .grow(1.0)
                .min_w(0.0)
                .color(sc.on_surface)
                .placeholder("Search VTOP pages", sc.on_surface_variant.alpha(0.6))
                .on_edit(|st: &mut AppState| &mut st.vtop_search_query),
        );
    if !s.vtop_search_query.text.is_empty() {
        search_bar = search_bar.child(
            el().key("vtop.search.clear")
                .role("button")
                .label("Clear search")
                .size(28.0, 28.0)
                .radius(14.0)
                .center()
                .focusable(true)
                .on_press(|st: &mut AppState| st.vtop_search_query.replace_text(""))
                .child(lucide(Icon::X, 16.0, sc.on_surface_variant)),
        );
    }

    let page_row =
        |p: &vmate_domain::dev::VtopRecentPage, show_section: bool, recent_icon: bool| {
            let page_owned = p.clone();
            let sub = if show_section && !p.section.is_empty() {
                Some(p.section.clone())
            } else {
                None
            };
            group_item_row(
                sc,
                &format!("vtop.search.page.{}", p.url),
                &p.title,
                sub,
                if recent_icon {
                    Icon::History
                } else {
                    Icon::Globe
                },
                None,
                Some(lucide(Icon::ChevronRight, 16.0, sc.on_surface_variant)),
            )
            .focusable(true)
            .on_press(move |st: &mut AppState, tx: &mut Tx| {
                if st.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                st.select_vtop_page(page_owned.clone());
            })
        };

    let mut content = col()
        .key("vtop.search.list")
        .w_full()
        .gap(14.0)
        .child(search_bar);

    if !words.is_empty() {
        let mut matches: Vec<&vmate_domain::dev::VtopRecentPage> = s
            .vtop_sidebar_pages
            .iter()
            .filter(|p| {
                let hay = format!("{} {}", p.title, p.section).to_ascii_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .collect();
        matches.sort_by_key(|p| {
            if p.title.to_ascii_lowercase().contains(words[0]) {
                0
            } else {
                1
            }
        });
        if matches.is_empty() {
            content = content.child(
                text(format!(
                    "No VTOP page matches \"{}\".",
                    s.vtop_search_query.text.trim()
                ))
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            );
        } else {
            let title = format!("{} pages", matches.len());
            let rows: Vec<El> = matches.iter().map(|p| page_row(p, true, false)).collect();
            content = content.child(list_group(sc, "vtop.search.matches", Some(&title), rows));
        }
    } else {
        if !s.vtop_recent_pages.is_empty() {
            let rows: Vec<El> = s
                .vtop_recent_pages
                .iter()
                .map(|p| page_row(p, true, true))
                .collect();
            content = content.child(list_group(sc, "vtop.search.recent", Some("Recent"), rows));
        }
        if s.vtop_sidebar_pages.is_empty() {
            content = content.child(
                text("VTOP pages appear once VTOP has finished loading.")
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
            );
        } else {
            let mut order: Vec<String> = Vec::new();
            let mut by_section: std::collections::HashMap<
                String,
                Vec<&vmate_domain::dev::VtopRecentPage>,
            > = std::collections::HashMap::new();
            for p in &s.vtop_sidebar_pages {
                let sec = if p.section.is_empty() {
                    "Other".to_string()
                } else {
                    p.section.clone()
                };
                if !by_section.contains_key(&sec) {
                    order.push(sec.clone());
                }
                by_section.entry(sec).or_default().push(p);
            }
            for sec in order {
                if let Some(list) = by_section.get(&sec) {
                    let rows: Vec<El> = list.iter().map(|p| page_row(p, false, false)).collect();
                    content = content.child(list_group(
                        sc,
                        &format!("vtop.search.sec.{sec}"),
                        Some(&sec),
                        rows,
                    ));
                }
            }
        }
    }

    content
}

fn season_icon_for(s: &AppState) -> Icon {
    let label = s.full_semester_label().to_ascii_lowercase();
    if label.contains("winter") {
        Icon::Snowflake
    } else if label.contains("fall") || label.contains("autumn") {
        Icon::Leaf
    } else {
        Icon::Sun
    }
}

/// Renders a pushed sub-screen with M3 `MediumFlexibleTopAppBar` (`112dp → 64dp`, 48dp collapse
/// range): the 26sp expanded title slides smoothly under the pinned 64dp bar and fades out
/// (`1 - f`) while the 20sp compact title fades in along `CubicBezier(0.8, 0.0, 0.8, 0.15)`.
fn render_sub_screen_overlay(
    sub: SubScreen,
    depth: usize,
    s: &AppState,
    sc: Scheme,
    safe_top: f32,
    bottom_inset: f32,
    is_top: bool,
) -> El {
    let screen_key = format!("screen-{depth}-{sub:?}");
    let (transition, screen_spring) = match s.nav_dir {
        NavDir::Forward => (Transition::push(Edge::Trailing), springs::push_spatial()),
        NavDir::Back => (Transition::push(Edge::Leading), springs::pop_spatial()),
    };

    let mut sub_scroll = col()
        .key(screen_key.clone())
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .px(match sub {
                    // `ActivityScreen`'s list sits 8dp in.
                    SubScreen::Activity => 8.0,
                    _ => 16.0,
                })
                .pt(safe_top + 112.0 + 4.0)
                .pb(bottom_inset + 24.0)
                .min_h(design::win_h())
                .child({
                    design::set_empty_drop(bottom_inset + 24.0);
                    let body = screens::more::sub_screen(sub, s, sc).grow(1.0);
                    design::set_empty_drop(0.0);
                    body
                }),
        );

    if is_top {
        let tracker = s.nav_bar_scroll_tracker.clone();
        let exp_off = s.sub_bar_expanded_offset.clone();
        let exp_op = s.sub_bar_expanded_opacity.clone();
        let col_op = s.sub_bar_collapsed_opacity.clone();
        let pull_off = s.pull_indicator_offset.clone();
        let pull_op = s.pull_indicator_opacity.clone();
        let pull_sc = s.pull_indicator_scale.clone();
        let pull_prog = s.pull_indicator_progress.clone();
        let handle_scroll = s.handle.clone();
        let haptics_on = s.settings.haptics;
        let sub_can_refresh = matches!(
            sub,
            SubScreen::Timetable
                | SubScreen::Attendance
                | SubScreen::Exams
                | SubScreen::Marks
                | SubScreen::Grades
                | SubScreen::Calendar
                | SubScreen::CoursePage
                | SubScreen::CourseView
                | SubScreen::Outing
                | SubScreen::Biometric
                | SubScreen::Profile
                | SubScreen::Community
        );
        sub_scroll = sub_scroll.on_scroll_offset(move |at: ScrollPos| {
            let raw_y = at.offset[1];
            let y = raw_y.max(0.0);
            let collapse = y.clamp(0.0, 48.0);
            let f = collapse / 48.0;
            exp_off.set([0.0, -collapse]);
            exp_op.set(1.0 - f);
            col_op.set(top_title_alpha_easing(f));

            let mut trigger_haptic = false;
            let mut trigger_refresh = false;
            if let Ok(mut tr) = tracker.lock() {
                tr.sub_scroll_y = y;
                tr.sub_scroll_by_depth.insert(depth, y);
                if sub_can_refresh && raw_y < -0.5 {
                    let pull = (-raw_y).min(112.0);
                    let pfrac = (pull / 80.0).clamp(0.0, 1.0);
                    pull_off.set([0.0, -40.0 + pull * 0.85]);
                    pull_op.set(pfrac);
                    pull_sc.set(0.6 + 0.4 * pfrac);
                    pull_prog.set(pfrac);
                    if at.source == ScrollSource::Direct {
                        if pull >= 80.0 && !tr.pull_armed {
                            tr.pull_armed = true;
                            trigger_haptic = haptics_on;
                        } else if pull < 80.0 && tr.pull_armed {
                            tr.pull_armed = false;
                        }
                    } else if at.source == ScrollSource::EdgeReturn && tr.pull_armed {
                        tr.pull_armed = false;
                        trigger_refresh = true;
                    }
                } else {
                    if tr.pull_armed && at.source == ScrollSource::EdgeReturn {
                        tr.pull_armed = false;
                        trigger_refresh = true;
                    } else if at.source != ScrollSource::Direct {
                        tr.pull_armed = false;
                    }
                    pull_off.set([0.0, -48.0]);
                    pull_op.set(0.0);
                    pull_sc.set(0.6);
                    pull_prog.set(0.0);
                }
            }
            if trigger_haptic && let Some(h) = handle_scroll.get() {
                h.update(|_, tx| tx.haptic(Haptic::Impact(ImpactStrength::Medium)));
            }
            if trigger_refresh && let Some(h) = handle_scroll.get() {
                h.update(|st, _| st.pull_refresh_now());
            }
        });
    }

    let title_str = if sub == SubScreen::CourseView {
        s.course_view
            .as_ref()
            .map(|cv| cv.course.title.clone())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| sub.title().to_string())
    } else {
        sub.title().to_string()
    };
    let expanded_row_content = row()
        .key(format!("{screen_key}-expanded-title"))
        .role("button")
        .label(format!("{title_str}, show activity"))
        .w_full()
        .h(48.0)
        .px(16.0)
        .pb(12.0)
        .gap(10.0)
        .center_y()
        .fill(sc.background)
        .on_press(|st: &mut AppState, tx: &mut Tx| {
            if st.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            st.open_activity_sheet();
        })
        .child(
            text(title_str.clone())
                .sp(ty::PAGE_TITLE)
                .color(sc.on_surface)
                .truncate(),
        );
    let saved_y = s
        .nav_bar_scroll_tracker
        .lock()
        .ok()
        .and_then(|tr| tr.sub_scroll_by_depth.get(&depth).copied())
        .unwrap_or(0.0);
    let saved_collapse = saved_y.clamp(0.0, 48.0);
    let saved_frac = saved_collapse / 48.0;

    let expanded_row = if is_top {
        expanded_row_content
            .absolute(0.0, safe_top + 64.0)
            .live_offset(&s.sub_bar_expanded_offset)
            .live_opacity(&s.sub_bar_expanded_opacity)
    } else {
        expanded_row_content
            .absolute(0.0, safe_top + 64.0)
            .offset(0.0, -saved_collapse)
            .opacity(1.0 - saved_frac)
    };

    let top_bar = sub_top_bar_for(s, sc, safe_top, sub, is_top, saved_frac)
        .absolute(0.0, 0.0)
        .w_full()
        .fill(sc.background);

    el().key(format!("{screen_key}-overlay"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(sc.background)
        .clip_rounded(0.0)
        .transition(transition)
        .motion(screen_spring)
        .child(sub_scroll)
        .child(expanded_row)
        .child(top_bar)
}

/// `TabBar.kt` + M3 `TopAppBar` (64dp height, `enterAlwaysScrollBehavior` below status bar):
/// clickable date / live running activity on left, timetable toggle on Timetable,
/// older-semester chip with season icon, Changes bell, and round 32dp username-initial avatar.
fn root_top_bar_for(s: &AppState, sc: Scheme, tab_id: &str, is_active: bool) -> El {
    let key_for = |base: &str| {
        if is_active {
            base.to_string()
        } else {
            format!("{tab_id}.{base}")
        }
    };
    let mut lead = row()
        .key(key_for("bar.activity"))
        .role("button")
        .label("Show activity")
        .focusable(true)
        .px(8.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .radius(14.0)
        .press_scale(0.96)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.open_activity_sheet();
        });
    if let Some(status) = s.bar_activity_label() {
        lead = lead
            .child(crate::design::loading_indicator(20.0, sc.accent.base))
            .child(
                text(status)
                    .sp(ty::TITLE_MEDIUM)
                    .color(sc.on_surface_variant)
                    .truncate(),
            );
    } else {
        let offline = !s.is_demo()
            && (s.page_error.values().any(|e| {
                let low = e.to_ascii_lowercase();
                low.contains("offline")
                    || low.contains("no internet")
                    || low.contains("network")
                    || low.contains("timed out")
                    || low.contains("connect")
            }));
        lead = lead.child(
            text(eee_comma_d_mmm(s.today))
                .sp(ty::TITLE_MEDIUM)
                .color(sc.on_surface),
        );
        if offline {
            lead = lead.child(el().key(key_for("bar.offline")).child(lucide(
                Icon::CloudOff,
                16.0,
                sc.on_surface_variant,
            )));
        }
    }
    let icon_btn = |key: String, label: &'static str, icon: Icon, tint: Color| {
        el().key(key)
            .role("button")
            .label(label)
            .size(48.0, 48.0)
            .radius(24.0)
            .center()
            .focusable(true)
            .press_scale(0.92)
            .child(lucide(icon, 21.0, tint))
    };
    let unseen = s.changes_unseen;
    let bell_tint = if unseen > 0 {
        sc.on_surface
    } else {
        sc.on_surface_variant
    };
    let mut bell = icon_btn(key_for("header.changes"), "Changes", Icon::Bell, bell_tint)
        .on_press(|s: &mut AppState| s.push(SubScreen::Changes));
    if unseen > 0 {
        let count_lbl = if unseen > 9 {
            "9+".to_string()
        } else {
            unseen.to_string()
        };
        bell = bell.child(
            el().absolute(26.0, 8.0)
                .min_w(17.0)
                .h(17.0)
                .px(4.0)
                .radius(8.5)
                .fill(sc.error)
                .center()
                .child(
                    text(count_lbl)
                        .sp(ty::nums(ty::LABEL_SMALL))
                        .color(sc.on_error),
                ),
        );
    }
    let mut avatar_face = el()
        .size(32.0, 32.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(sc.primary_container)
        .center()
        .child(
            text(s.avatar_initial())
                .sp(ty::TITLE_SMALL)
                .color(sc.on_primary_container),
        );
    if let Some(img) = s.active_avatar_image() {
        avatar_face = avatar_face.child(
            el().absolute(0.0, 0.0)
                .size(32.0, 32.0)
                .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
        );
    }
    let mut avatar_circle = el().size(32.0, 32.0).child(avatar_face);
    let vitian_expired = s.vitian.as_ref().is_some_and(|v| {
        v.available
            && v.enabled
            && matches!(v.status, vmate_domain::vitian::VitianStatus::Expired { .. })
    });
    if s.otp_prompt.is_some() || !s.page_error.is_empty() || vitian_expired || s.feedback_unread > 0
    {
        let dot_color = if s.otp_prompt.is_some() || s.feedback_unread > 0 {
            sc.accent.base
        } else {
            sc.warning.base
        };
        avatar_circle = avatar_circle.child(
            el().absolute(22.0, 0.0)
                .size(10.0, 10.0)
                .radius(5.0)
                .fill(dot_color)
                .border(2.0, sc.background),
        );
    }
    let avatar_btn = el()
        .key(key_for("header.account"))
        .role("button")
        .label("Settings")
        .size(48.0, 48.0)
        .radius(24.0)
        .center()
        .focusable(true)
        .press_scale(0.92)
        .on_press(|s: &mut AppState| s.push(SubScreen::Settings(SettingsPage::Main)))
        .child(avatar_circle);
    let mut actions = row().center_y();
    if s.is_older_semester() {
        actions = actions.child(
            row()
                .key(key_for("header-older-sem"))
                .role("button")
                .label("Switch semester")
                .focusable(true)
                .pl(8.0)
                .pr(12.0)
                .py(6.0)
                .gap(6.0)
                .center_y()
                .radius(999.0)
                .fill(sc.warning.subtle)
                .press_scale(0.95)
                .on_press(|s: &mut AppState| s.semester_sheet_target = Some(SemesterTarget::Global))
                .child(lucide(season_icon_for(s), 18.0, sc.warning.on_subtle))
                .child(
                    text(s.short_semester_label())
                        .sp(ty::LABEL_LARGE)
                        .color(sc.warning.on_subtle),
                ),
        );
    }
    if tab_id == "timetable" {
        let week = s.tt_mode == TimetableMode::Week;
        actions = actions.child(
            icon_btn(
                "timetable.toggle".into(),
                if week {
                    "Show agenda"
                } else {
                    "Show weekly timetable"
                },
                if week { Icon::ListTodo } else { Icon::Columns3 },
                sc.on_surface_variant,
            )
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.toggle_timetable_mode();
            }),
        );
    }
    if tab_id == "inbox" && !s.changes.is_empty() {
        actions = actions.child(
            icon_btn(
                key_for("changes.overflow"),
                "More options",
                Icon::EllipsisVertical,
                sc.on_surface_variant,
            )
            .on_press(|s: &mut AppState| s.changes_menu_open = !s.changes_menu_open),
        );
    }
    let show_bell = tab_id != "inbox" && !s.nav_tab_ids().iter().any(|t| t == "inbox");
    if show_bell {
        actions = actions.child(bell);
    }
    if tab_id != "settings" {
        actions = actions.child(avatar_btn);
    }
    row()
        .key(format!("root-top-bar-{tab_id}"))
        .w_full()
        .h(64.0)
        .pl(12.0)
        .pr(4.0)
        .justify_between()
        .center_y()
        .child(lead)
        .child(actions)
}

/// `AppTopBar.kt` pinned `64dp` compact row of `MediumFlexibleTopAppBar`:
/// `24dp` Back arrow (`48dp` target), inline `20sp` collapsed title fading in on scroll via
/// `TopTitleAlphaEasing`, older-semester chip, and `32dp` avatar with status dot.
fn sub_top_bar_for(
    s: &AppState,
    sc: Scheme,
    safe_top: f32,
    sub: SubScreen,
    is_top: bool,
    saved_collapse_frac: f32,
) -> El {
    let back_btn = el()
        .key(if is_top {
            "nav.back".to_string()
        } else {
            format!("nav.back.under.{sub:?}")
        })
        .role("button")
        .label("Back")
        .size(48.0, 48.0)
        .radius(24.0)
        .center()
        .focusable(true)
        .press_scale(0.92)
        .on_press(|s: &mut AppState| s.pop())
        .child(lucide(Icon::ArrowLeft, 24.0, sc.on_surface));

    let title_str: String = if sub == SubScreen::CourseView {
        s.course_view
            .as_ref()
            .map(|cv| cv.course.title.clone())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| sub.title().to_string())
    } else {
        sub.title().to_string()
    };
    let vtop_sub = matches!(
        sub,
        SubScreen::Timetable
            | SubScreen::Attendance
            | SubScreen::Exams
            | SubScreen::Marks
            | SubScreen::Grades
            | SubScreen::Calendar
            | SubScreen::CoursePage
            | SubScreen::CourseView
            | SubScreen::Outing
            | SubScreen::Biometric
            | SubScreen::Profile
    );
    let activity_label = if vtop_sub {
        s.bar_activity_title()
    } else {
        None
    };
    let mut collapsed_title_el = row()
        .key(format!("sub-collapsed-title-{sub:?}"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .px(4.0)
        .gap(10.0)
        .center_y()
        .on_press(|st: &mut AppState, tx: &mut Tx| {
            if st.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            st.open_activity_sheet();
        });
    if let Some(lbl) = activity_label {
        collapsed_title_el = collapsed_title_el
            .child(crate::design::loading_indicator(22.0, sc.accent.base))
            .child(
                text(lbl)
                    .sp(ty::TITLE_LARGE)
                    .color(sc.on_surface_variant)
                    .truncate(),
            );
    } else {
        collapsed_title_el = collapsed_title_el.child(
            text(title_str.clone())
                .sp(ty::TITLE_LARGE)
                .color(sc.on_surface)
                .truncate(),
        );
    }
    let collapsed_title = if is_top {
        collapsed_title_el.live_opacity(&s.sub_bar_collapsed_opacity)
    } else {
        collapsed_title_el.opacity(top_title_alpha_easing(saved_collapse_frac))
    };

    let mut trailing = row().center_y();
    if sub == SubScreen::Timetable {
        let week_on = s.tt_mode == TimetableMode::Week;
        trailing = trailing.child(
            el().key("sub-timetable.toggle")
                .role("button")
                .label(if week_on {
                    "Show daily timetable"
                } else {
                    "Show weekly timetable"
                })
                .size(48.0, 48.0)
                .radius(24.0)
                .center()
                .focusable(true)
                .press_scale(0.92)
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.toggle_timetable_mode();
                })
                .child(lucide(
                    if week_on {
                        Icon::ListTodo
                    } else {
                        Icon::Columns3
                    },
                    22.0,
                    sc.on_surface_variant,
                )),
        );
    }
    if sub == SubScreen::Changes && !s.changes.is_empty() {
        trailing = trailing.child(
            el().key("changes.overflow")
                .role("button")
                .label("Changes options")
                .size(48.0, 48.0)
                .radius(24.0)
                .center()
                .focusable(true)
                .press_scale(0.92)
                .on_press(|s: &mut AppState| s.changes_menu_open = !s.changes_menu_open)
                .child(lucide(Icon::EllipsisVertical, 20.0, sc.on_surface_variant)),
        );
    }
    let is_feature_sub = matches!(
        sub,
        SubScreen::Timetable
            | SubScreen::Attendance
            | SubScreen::Exams
            | SubScreen::Marks
            | SubScreen::Grades
            | SubScreen::Calendar
            | SubScreen::CoursePage
            | SubScreen::CourseView
            | SubScreen::Outing
            | SubScreen::OutingPass
            | SubScreen::Biometric
            | SubScreen::Mess
            | SubScreen::Docs
            | SubScreen::DocDetail
            | SubScreen::Profile
            | SubScreen::Community
    );
    if s.is_older_semester() && is_feature_sub {
        trailing = trailing.child(
            row()
                .role("button")
                .label("Switch semester")
                .focusable(true)
                .pl(8.0)
                .pr(12.0)
                .py(6.0)
                .gap(6.0)
                .center_y()
                .radius(999.0)
                .fill(sc.warning.subtle)
                .press_scale(0.95)
                .on_press(|s: &mut AppState| s.semester_sheet_target = Some(SemesterTarget::Global))
                .child(lucide(season_icon_for(s), 18.0, sc.warning.on_subtle))
                .child(
                    text(s.short_semester_label())
                        .sp(ty::LABEL_LARGE)
                        .color(sc.warning.on_subtle),
                ),
        );
    }
    if is_feature_sub {
        let mut sub_face = el()
            .size(32.0, 32.0)
            .radius(16.0)
            .clip_rounded(16.0)
            .fill(sc.primary_container)
            .center()
            .child(
                text(s.avatar_initial())
                    .sp(ty::TITLE_SMALL)
                    .color(sc.on_primary_container),
            );
        if let Some(img) = s.active_avatar_image() {
            sub_face = sub_face.child(
                el().absolute(0.0, 0.0)
                    .size(32.0, 32.0)
                    .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
            );
        }
        let mut avatar_circle = el().size(32.0, 32.0).child(sub_face);
        let vitian_expired = s.vitian.as_ref().is_some_and(|v| {
            v.available
                && v.enabled
                && matches!(v.status, vmate_domain::vitian::VitianStatus::Expired { .. })
        });
        if s.otp_prompt.is_some()
            || !s.page_error.is_empty()
            || vitian_expired
            || s.feedback_unread > 0
        {
            let dot_color = if s.otp_prompt.is_some() || s.feedback_unread > 0 {
                sc.accent.base
            } else {
                sc.warning.base
            };
            avatar_circle = avatar_circle.child(
                el().absolute(22.0, 0.0)
                    .size(10.0, 10.0)
                    .radius(5.0)
                    .fill(dot_color)
                    .border(2.0, sc.background),
            );
        }
        trailing = trailing.child(
            el().key(if is_top {
                "sub-avatar".to_string()
            } else {
                format!("sub-avatar-under-{sub:?}")
            })
            .role("button")
            .label("Settings")
            .size(48.0, 48.0)
            .radius(24.0)
            .center()
            .focusable(true)
            .press_scale(0.92)
            .on_press(|s: &mut AppState| s.push(SubScreen::Settings(SettingsPage::Main)))
            .child(avatar_circle),
        );
    }
    let bar = row()
        .w_full()
        .h(64.0)
        .pl(4.0)
        .pr(4.0)
        .gap(4.0)
        .center_y()
        .child(back_btn)
        .child(collapsed_title)
        .child(trailing);
    el().key(if is_top {
        "sub-top-bar".to_string()
    } else {
        format!("sub-top-bar-under-{sub:?}")
    })
    .w_full()
    .pt(safe_top)
    .child(bar)
}

/// Exact `ExpressiveNavBarRenderer` + `NavBar.kt`:
/// Floating pill (`62dp` tall, `12dp` side margin, `5dp` pad), width `(tabs * 94).clamp(216, 388)`,
/// continuous drag/scrub with grab anchor, velocity-projected release, lifted glass pill with
/// velocity stretch + translucent dimmed fill + bright glass rim + top 75% sheen, long-press to
/// edit tabs (`SubScreen::Tabs`), scroll-to-hide via GPU-live offset, and `SharedNavItem` 21dp
/// outlined↔filled crossfading icons scaling `1.0 → 1.07`.
fn floating_nav_bar(
    s: &AppState,
    sc: Scheme,
    win_w: f32,
    win_h: f32,
    safe_left: f32,
    safe_right: f32,
    bottom_inset: f32,
) -> El {
    let tabs = s.visible_nav_tabs();
    let count = tabs.len().max(1);
    let last = (count - 1) as f32;
    let active_idx = tabs
        .iter()
        .position(|t| t.id == s.active_tab_id)
        .unwrap_or(0);
    let scrubbing = s.nav_scrub_pos.is_some();
    let display_pos = s
        .nav_scrub_pos
        .unwrap_or(active_idx as f32)
        .clamp(0.0, last);

    let bar_h = 62.0_f32;
    let pad = 5.0_f32;
    let avail_w = (win_w - safe_left - safe_right).max(240.0);
    let max_w = (count as f32 * 94.0).clamp(216.0, 388.0);
    let bar_w = (avail_w - 24.0).min(max_w).max(216.0);
    let bar_x = safe_left + (avail_w - bar_w) * 0.5;
    let bar_y = (win_h - bar_h - (bottom_inset + 16.0)).max(0.0);
    let track_w = bar_w - pad * 2.0;
    let slot_w = track_w / count as f32;
    let track_h = bar_h - pad * 2.0;

    // Exact `ExpressiveNavBarRenderer` pill geometry (`ExpressivePack.kt:660–736`).
    let lift = if scrubbing { 1.0_f32 } else { 0.0_f32 };
    let frac = ((display_pos - display_pos.round()).abs() * 2.0).clamp(0.0, 1.0);
    let speed_stretch = (s.nav_scrub_velocity.abs() * 2.8).clamp(0.0, 1.0);
    let stretch = (frac * 0.15).max(speed_stretch * 0.18) + lift * 0.06;
    let pill_w = (slot_w * (1.0 + stretch)).min(track_w);
    let extra_h = pad * 1.1 * lift;
    let pill_h = track_h + extra_h;
    let center_x = pad + (display_pos + 0.5) * slot_w;
    let min_left = pad - pad * 0.5 * lift;
    let max_left = (bar_w - min_left - pill_w).max(min_left);
    let pill_left = (center_x - pill_w * 0.5).clamp(min_left, max_left);
    let pill_top = (bar_h - pill_h) * 0.5;
    let active_motion = lift.max(frac * 0.7);

    let bar_bg = sc
        .surface_container_high
        .alpha(if sc.dark { 0.96 } else { 0.97 });
    let bar_rim = sc.outline_variant.alpha(if sc.dark { 0.55 } else { 0.65 });
    let rest_pill_fill = if sc.dark {
        sc.on_surface.alpha(0.13)
    } else {
        sc.primary_container.alpha(0.72)
    };
    let rest_pill_rim = if sc.dark {
        sc.on_surface.alpha(0.10)
    } else {
        sc.primary.alpha(0.16)
    };
    let glass_rim = if sc.dark {
        sc.on_surface.alpha(0.42)
    } else {
        sc.primary.alpha(0.52)
    };
    let pill_fill = rest_pill_fill.alpha(rest_pill_fill.a * (1.0 - lift * 0.35));
    let pill_rim = rest_pill_rim.mix(glass_rim, active_motion);
    let pill_rim_w = 1.0 + active_motion * 0.35;
    let sheen_alpha = (lift * 0.12 + frac * 0.06).clamp(0.0, 0.16);

    let active_tint = if sc.dark {
        sc.on_surface
    } else {
        sc.on_primary_container
    };
    let inactive_tint = sc.on_surface_variant;

    let mut sliding_pill = el()
        .key("nav-sliding-pill")
        .absolute(pill_left, pill_top)
        .w(pill_w)
        .h(pill_h)
        .radius(pill_h * 0.5)
        .fill(pill_fill)
        .border(pill_rim_w, pill_rim);
    if sheen_alpha > 0.004 {
        sliding_pill = sliding_pill.linear_gradient(
            std::f32::consts::PI,
            [
                (0.0, sc.on_surface.alpha(sheen_alpha)),
                (0.75, Color::TRANSPARENT),
                (1.0, Color::TRANSPARENT),
            ],
        );
    }
    sliding_pill = if scrubbing {
        sliding_pill
            .frame_motion(Anim::INSTANT)
            .motion(springs::nav_lift())
    } else {
        sliding_pill.motion(springs::tab_slide()).width_leads()
    };

    let drag_ids: Vec<String> = tabs.iter().map(|t| t.id.clone()).collect();
    let item_anim: Anim = if scrubbing {
        Anim::INSTANT
    } else {
        springs::tab_slide().into()
    };
    let mut items = row().w_full().h_full().padding(pad).center_y();
    for (idx, tab) in tabs.into_iter().enumerate() {
        let dist = (display_pos - idx as f32).abs();
        let p = (1.0 - dist).clamp(0.0, 1.0);
        let active = idx == active_idx;
        let tint = inactive_tint.mix(active_tint, p);
        let icon_scale = 1.0 + 0.07 * p;
        let tab_id = tab.id.clone();

        let icon_stack = el()
            .key(format!("tab-icon-{}", tab.id))
            .size(21.0, 21.0)
            .center()
            .scale(icon_scale)
            .scale_motion(item_anim)
            .child(
                el().key(format!("tab-icon-out-{}", tab.id))
                    .absolute(0.0, 0.0)
                    .size(21.0, 21.0)
                    .center()
                    .opacity(1.0 - p)
                    .opacity_motion(item_anim)
                    .child(lucide(tab.icon, 21.0, inactive_tint)),
            )
            .child(
                el().key(format!("tab-icon-fill-{}", tab.id))
                    .absolute(0.0, 0.0)
                    .size(21.0, 21.0)
                    .center()
                    .opacity(p)
                    .opacity_motion(item_anim)
                    .child(nav_icon_filled(&tab.id, tab.icon, 21.0, active_tint)),
            );

        items = items.child(
            col()
                .key(format!("tab-{}", tab.id))
                .role("tab")
                .label(tab.label.clone())
                .checked(active)
                .focusable(true)
                .grow(1.0)
                .shrink()
                .h_full()
                .center()
                .gap(2.0)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.select_tab_id(&tab_id, Some(tx));
                })
                .child(icon_stack)
                .child(
                    text(tab.label)
                        .sp(if dist < 0.5 {
                            ty::NAV_LABEL_ACTIVE
                        } else {
                            ty::NAV_LABEL
                        })
                        .color(tint)
                        .truncate(),
                ),
        );
    }

    let bar = el()
        .key("floating-nav-bar")
        .w(bar_w)
        .h(bar_h)
        .radius(31.0)
        .fill(bar_bg)
        .border(1.0, bar_rim)
        // M3 `shadowElevation = 10dp`: a key shadow well below the bar (sampled against Kotlin).
        .shadow(
            9.0,
            24.0,
            Color::BLACK.alpha(if sc.dark { 0.5 } else { 0.28 }),
        )
        .live_offset(&s.nav_bar_live_offset)
        .claims_drag_axis(true)
        .on_long_press(|s: &mut AppState, _p, tx: &mut Tx| {
            s.cancel_nav_scrub();
            if s.settings.haptics {
                tx.haptic(Haptic::Impact(ImpactStrength::Medium));
            }
            s.push(SubScreen::Tabs);
        })
        .on_drag(move |s: &mut AppState, d, tx| {
            // Exact `NavBar.kt` scrub gesture: 5.2dp touch slop, vertical-cancel latch, smooth grab
            // anchor, continuous fractional position, per-slot crossing haptics, and `vx_slots * 0.14`
            // velocity projection on release.
            if drag_ids.is_empty() || slot_w <= 0.0 {
                return;
            }
            let x_to_pos = |x: f32| ((x - pad - slot_w * 0.5) / slot_w).clamp(0.0, last);
            let cur_idx = drag_ids
                .iter()
                .position(|id| id == &s.active_tab_id)
                .unwrap_or(0);
            let slop = 5.2_f32;
            match d.phase {
                Phase::Down => {
                    let start_pos = s.nav_scrub_pos.unwrap_or(cur_idx as f32).clamp(0.0, last);
                    s.nav_scrub_anchor = (start_pos - x_to_pos(d.start_x)).clamp(-0.45, 0.45);
                    s.nav_scrub_last_slot = start_pos.round() as usize;
                    s.nav_scrub_velocity = 0.0;
                    s.nav_scrub_cancelled_vert = false;
                }
                Phase::Move => {
                    if s.nav_scrub_cancelled_vert {
                        return;
                    }
                    if s.nav_scrub_pos.is_none() {
                        if d.dy.abs() > slop && d.dy.abs() > d.dx.abs() {
                            s.nav_scrub_cancelled_vert = true;
                            return;
                        }
                        if d.dx.abs() <= slop || d.dx.abs() < d.dy.abs() {
                            return;
                        }
                        let next_pos = (x_to_pos(d.x) + s.nav_scrub_anchor).clamp(0.0, last);
                        s.nav_scrub_pos = Some(next_pos);
                        s.nav_scrub_velocity = 0.0;
                        let slot = next_pos.round() as usize;
                        if slot != s.nav_scrub_last_slot {
                            s.nav_scrub_last_slot = slot;
                            if s.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                        }
                        s.reset_nav_bar_scroll();
                    } else if let Some(prev_pos) = s.nav_scrub_pos {
                        let next_pos = (x_to_pos(d.x) + s.nav_scrub_anchor).clamp(0.0, last);
                        s.nav_scrub_velocity = next_pos - prev_pos;
                        s.nav_scrub_pos = Some(next_pos);
                        let slot = next_pos.round() as usize;
                        if slot != s.nav_scrub_last_slot {
                            s.nav_scrub_last_slot = slot;
                            if s.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                        }
                    }
                }
                Phase::Up => {
                    let vert_cancelled = s.nav_scrub_cancelled_vert;
                    s.nav_scrub_cancelled_vert = false;
                    if let Some(cur_pos) = s.nav_scrub_pos.take() {
                        s.nav_scrub_velocity = 0.0;
                        let target = if d.cancelled() {
                            cur_idx
                        } else {
                            let vx_slots = d.velocity()[0] / slot_w;
                            let projected =
                                (cur_pos + vx_slots * 0.14).round().clamp(0.0, last) as usize;
                            if projected != s.nav_scrub_last_slot && s.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            projected
                        };
                        if let Some(target_id) = drag_ids.get(target) {
                            if target_id != &s.active_tab_id {
                                s.select_tab_id(target_id, None);
                            }
                        }
                    } else if !d.cancelled()
                        && !vert_cancelled
                        && d.dx.abs() < slop
                        && d.dy.abs() < slop
                    {
                        let down_idx =
                            ((d.start_x - pad) / slot_w).floor().clamp(0.0, last) as usize;
                        if let Some(target_id) = drag_ids.get(down_idx) {
                            if target_id != &s.active_tab_id {
                                s.select_tab_id(target_id, Some(tx));
                            }
                        }
                    }
                }
            }
        })
        .child(sliding_pill)
        .child(items);

    // Floating dock anchored to bottom; glides down on push and rises on pop (`Shell.kt:344`).
    el().key("nav-dock")
        .absolute(bar_x, bar_y)
        .w(bar_w)
        .h(bar_h)
        .transition(Transition::move_edge(Edge::Bottom))
        .motion(springs::nav_bar())
        .child(bar)
}

/// `ActivitySheet.kt`: opened when tapping the top-left date (`bar.activity`).
fn activity_sheet(s: &AppState, sc: Scheme) -> El {
    let header = row()
        .w_full()
        .pl(20.0)
        .pr(8.0)
        .center_y()
        .child(
            text("Activity")
                .sp(ty::TITLE_MEDIUM)
                .color(sc.on_surface)
                .grow(1.0),
        )
        .child(
            button(sc, "activity.all", "See all", None, ButtonKind::Ghost).on_press(
                |st: &mut AppState| {
                    st.close_sheets();
                    st.push(SubScreen::Activity);
                },
            ),
        );
    let running = s.syncing;
    let refresh_sub = if !s.is_demo() {
        s.sync_status
            .clone()
            .unwrap_or_else(|| "Update all your VTOP pages now".into())
    } else if running {
        s.sync_status
            .clone()
            .unwrap_or_else(|| "Updating your VTOP pages…".into())
    } else {
        "Update all your VTOP pages now".into()
    };
    // `GroupItem(highlight, on = running)` outside a group: no side padding, 8dp vertical,
    // the icon a primary rounded square while it runs.
    let mut text_col = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text("Refresh all").sp(ty::BODY_LARGE).color(sc.on_surface))
        .child(
            text(refresh_sub)
                .sp(ty::BODY_MEDIUM)
                .color(sc.accent.on_subtle)
                .max_lines(2),
        );
    if running {
        text_col = text_col.child(
            el().w_full()
                .pt(8.0)
                .child(crate::design::wavy_progress_bar(
                    "activity.refresh_all.wave",
                    None,
                    sc.accent.base.alpha(0.24),
                    sc.accent.base,
                )),
        );
    }
    let mut refresh_row = row()
        .key("activity.refresh_all")
        .role("button")
        .label("Refresh all")
        .focusable(true)
        .w_full()
        .min_h(72.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .radius(28.0)
        .fill(sc.accent.subtle)
        .press_fill(sc.accent.subtle.mix(sc.on_surface, 0.10))
        .on_press(|st: &mut AppState, tx: &mut Tx| {
            if st.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            st.refresh_all_now();
        })
        .child(
            el().size(40.0, 40.0)
                .radius(if running { 14.0 } else { 20.0 })
                .motion(springs::default_spatial())
                .fill(if running { sc.primary } else { sc.accent.base })
                .center()
                .child(lucide(
                    Icon::CloudDownload,
                    20.0,
                    if running {
                        sc.on_primary
                    } else if sc.dark {
                        sc.on_primary
                    } else {
                        Color::WHITE
                    },
                )),
        )
        .child(text_col);
    if running {
        refresh_row = refresh_row.child(crate::design::loading_indicator(30.0, sc.accent.base));
    }
    let mut list = col()
        .w_full()
        .px(8.0)
        .pb(16.0)
        .gap(3.0)
        .child(el().w_full().pb(6.0).child(refresh_row));

    let runs = s
        .log_view
        .as_ref()
        .map(|lv| lv.runs(s.boot_ms, s.otp_prompt.is_some(), false))
        .unwrap_or_default();
    let live = runs.iter().find(|r| r.running || r.waiting);
    if let Some(run) = live {
        list = list.child(
            el().w_full()
                .pb(8.0)
                .child(screens::developer::live_run_hero(
                    run,
                    s.now_ms,
                    s.use_24h,
                    s.otp_prompt.is_some(),
                    screens::developer::RunOpenSet::Activity,
                    s.activity_open.contains(&run.id),
                    sc,
                )),
        );
    }
    let live_id = live.map(|r| r.id.clone());
    let rest: Vec<_> = runs
        .iter()
        .filter(|r| Some(&r.id) != live_id.as_ref())
        .collect();
    // `runItems(limit = 5)`: every running run, then the 5 newest finished.
    let mut shown: Vec<_> = rest.iter().copied().filter(|r| r.running).collect();
    shown.extend(rest.iter().copied().filter(|r| !r.running).take(5));
    if shown.is_empty() {
        if live_id.is_none() {
            list = list.child(el().w_full().py(32.0).child(empty_state_compact(
                sc,
                "activity.empty",
                Icon::SquareActivity,
                "Nothing yet",
                "",
            )));
        }
    } else {
        list = list.child(screens::developer::grouped_run_list(
            &shown,
            s.now_ms,
            s.use_24h,
            screens::developer::RunOpenSet::Activity,
            &s.activity_open,
            false,
            sc.surface_container_high,
            sc,
            "activity-sheet",
        ));
    }
    col().w_full().child(header).child(list)
}

fn avatar_sheet(s: &AppState, sc: Scheme) -> El {
    let has_vtop_photo = s
        .profile
        .as_ref()
        .is_some_and(|p| !p.photo.trim().is_empty());
    let has_photo = s.settings.avatar_path.is_some() || s.active_avatar_image().is_some();

    let mut rows = vec![
        group_item_row(
            sc,
            "avatar.pick",
            "Choose from photos",
            Some("Pick an image from your device".into()),
            Icon::Camera,
            None,
            Some(lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant)),
        )
        .focusable(true)
        .press_scale(0.98)
        .on_press(|st: &mut AppState, tx: &mut Tx| {
            if st.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            let opts = rune::FileDialogOptions {
                title: "Choose profile photo".into(),
                filters: vec![(
                    "Images".into(),
                    vec!["png".into(), "jpg".into(), "jpeg".into(), "webp".into()],
                )],
                ..Default::default()
            };
            tx.pick_file(opts, |app: &mut AppState, res, _| {
                app.import_avatar_file(res);
            });
        }),
    ];
    if has_vtop_photo {
        rows.push(
            group_item_row(
                sc,
                "avatar.vtop",
                "Use VTOP photo",
                Some("Sync your student ID photo from VTOP".into()),
                Icon::User,
                None,
                Some(lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant)),
            )
            .focusable(true)
            .press_scale(0.98)
            .on_press(|st: &mut AppState, tx: &mut Tx| {
                if st.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                st.use_vtop_avatar_photo();
            }),
        );
    }
    if has_photo {
        rows.push(
            group_item_row(
                sc,
                "avatar.remove",
                "Remove photo",
                Some("Show your initials instead".into()),
                Icon::Trash2,
                Some(sc.danger),
                None,
            )
            .focusable(true)
            .press_scale(0.98)
            .on_press(|st: &mut AppState, tx: &mut Tx| {
                if st.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                st.remove_custom_avatar();
            }),
        );
    }

    col()
        .key("avatar-sheet")
        .w_full()
        .gap(14.0)
        .child(
            text("Profile photo")
                .sp(ty::TITLE_LARGE_EMPH)
                .color(sc.on_surface),
        )
        .child(list_group(sc, "avatar.options", None, rows))
}

fn bottom_sheet(
    key: &'static str,
    s: &AppState,
    sc: Scheme,
    insets: (f32, f32),
    content: El,
    dismiss: fn(&mut AppState),
) -> El {
    let (safe_top, bottom_inset) = insets;
    let scrim = Color::BLACK.alpha(if sc.dark { 0.54 } else { 0.28 });
    let live_off = s.sheet_live_offset.clone();
    let live_off_body = s.sheet_live_offset.clone();
    let live_off_scroll = s.sheet_live_offset.clone();
    let at_top_scroll = s.sheet_at_top_flag.clone();
    let at_top_drag = s.sheet_at_top_flag.clone();
    let overscroll_armed = s.sheet_overscroll_armed.clone();
    let handle_scroll = s.handle.clone();
    // `AppSheet`: M3's drag handle (22dp above and below), or the slim one (8dp / 4dp).
    let slim = matches!(
        key,
        "sheet-community"
            | "sheet-otp"
            | "sheet-otp-inapp"
            | "sheet-otp-vtop"
            | "sheet-course"
            | "sheet-skip"
    );
    // Sheets drawn the Kotlin way lay out their own sides; the rest keep the old inset.
    let (pad_x, body_gap) = if key == "sheet-activity" {
        (0.0, 0.0)
    } else {
        (18.0, 12.0)
    };
    let handle = el()
        .key("sheet-handle")
        .w_full()
        .pt(if slim { 8.0 } else { 22.0 })
        .pb(if slim { 4.0 } else { 22.0 })
        .center()
        .on_drag(move |st: &mut AppState, d, _tx| match d.phase {
            Phase::Down | Phase::Move => {
                live_off.set([0.0, d.dy.max(0.0)]);
            }
            Phase::Up => {
                let dy = d.dy.max(0.0);
                let drop = !d.cancelled() && (dy > 84.0 || d.velocity()[1] > 420.0);
                live_off.set([0.0, 0.0]);
                if drop {
                    dismiss(st);
                }
            }
        })
        .child(el().w(32.0).h(4.0).radius(2.0).fill(if slim {
            sc.on_surface_variant.alpha(0.40)
        } else {
            sc.on_surface_variant
        }));
    let sheet_fill = if key == "sheet-course" || key == "sheet-skip" {
        sc.surface
    } else {
        sc.surface_container_low
    };

    // `ModalBottomSheet`: hugs its content, stops below the status bar, glides up from bottom,
    // and supports zero-rebuild GPU drag-to-dismiss on handle, body drag, AND Android touch overscroll.
    let body = col()
        .key(format!("{key}-scroll"))
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |at: ScrollPos| {
            let raw_y = at.offset[1];
            at_top_scroll.store(raw_y <= 0.5, std::sync::atomic::Ordering::Relaxed);
            if raw_y < -0.5 {
                let pull = (-raw_y).min(180.0);
                live_off_scroll.set([0.0, pull]);
                if at.source == ScrollSource::Direct {
                    overscroll_armed.store(pull >= 84.0, std::sync::atomic::Ordering::Relaxed);
                } else if at.source == ScrollSource::EdgeReturn
                    && overscroll_armed.swap(false, std::sync::atomic::Ordering::Relaxed)
                {
                    live_off_scroll.set([0.0, 0.0]);
                    if let Some(h) = handle_scroll.get() {
                        h.update(move |st, _| dismiss(st));
                    }
                }
            } else {
                if at.source == ScrollSource::EdgeReturn
                    && overscroll_armed.swap(false, std::sync::atomic::Ordering::Relaxed)
                {
                    live_off_scroll.set([0.0, 0.0]);
                    if let Some(h) = handle_scroll.get() {
                        h.update(move |st, _| dismiss(st));
                    }
                } else if at.source != ScrollSource::Direct {
                    overscroll_armed.store(false, std::sync::atomic::Ordering::Relaxed);
                    live_off_scroll.set([0.0, 0.0]);
                }
            }
        })
        .on_drag(move |st: &mut AppState, d, _tx| {
            if !at_top_drag.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            match d.phase {
                Phase::Down | Phase::Move => {
                    if d.dy > 0.0 && d.dy > d.dx.abs() * 1.1 {
                        live_off_body.set([0.0, d.dy]);
                    }
                }
                Phase::Up => {
                    let dy = d.dy.max(0.0);
                    let drop = !d.cancelled()
                        && dy > d.dx.abs() * 1.1
                        && (dy > 96.0 || d.velocity()[1] > 480.0);
                    live_off_body.set([0.0, 0.0]);
                    if drop {
                        dismiss(st);
                    }
                }
            }
        })
        .child(
            col()
                .w_full()
                .px(pad_x)
                .pb(if pad_x == 0.0 {
                    bottom_inset
                } else {
                    bottom_inset.max(20.0)
                })
                .gap(body_gap)
                .child(content),
        );
    let back_y = s.back_progress * 44.0;
    let panel = col()
        .key(key)
        .role("dialog")
        .w_full()
        .shrink()
        .min_h(0.0)
        .corners([28.0, 28.0, 0.0, 0.0])
        .clip_rounded(28.0)
        .fill(sheet_fill)
        .border_sides([sc.hair, 0.0, 0.0, 0.0], sc.outline_variant.alpha(0.4))
        .offset(0.0, back_y)
        .offset_motion(if s.back_progress > 0.001 {
            Anim::INSTANT
        } else {
            springs::default_effects().into()
        })
        .live_offset(&s.sheet_live_offset)
        .motion(springs::default_effects())
        .transition(Transition::move_edge(Edge::Bottom))
        .child(handle)
        .child(body);

    col()
        .key("sheet-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(scrim)
        .transition(Transition::opacity())
        .child(
            el().key("sheet-scrim-tap")
                .w_full()
                .grow(1.0)
                .min_h(safe_top + 48.0)
                .on_press(dismiss),
        )
        .child(panel)
}

fn semester_sheet(s: &AppState, target: SemesterTarget, sc: Scheme) -> El {
    let title = match target {
        SemesterTarget::Global => "Choose semester",
        SemesterTarget::Exams => "Exams semester",
        SemesterTarget::Marks => "Marks semester",
        SemesterTarget::Grades => "Grades semester",
        SemesterTarget::Calendar => "Calendar semester",
    };
    let active_id = s.active_semester_id(target);
    let mut root = col()
        .w_full()
        .gap(10.0)
        .child(text(title).sp(ty::TITLE_LARGE_EMPH).color(sc.on_surface));
    if let Some(sems) = &s.semesters {
        let rows: Vec<El> = sems
            .items
            .iter()
            .map(|sem| {
                let active = active_id.as_deref() == Some(sem.id.as_str());
                let id = sem.id.clone();
                group_item_row(
                    sc,
                    format!("pick-sem-{}", sem.id),
                    sem.name.clone(),
                    None,
                    Icon::Calendar,
                    if active { Some(sc.accent) } else { None },
                    if active {
                        Some(status_chip("Active", sc.accent, false, sc.card))
                    } else {
                        None
                    },
                )
                .focusable(true)
                .on_press(move |s: &mut AppState| s.select_semester(id.clone()))
            })
            .collect();
        root = root.child(list_group(sc, "pick-sem-list", None, rows));
    }
    root
}

/// Renders the active global modal dialog (`ActiveDialog`) using `design::modal_dialog`.
fn render_dialog(s: &AppState, dlg: &ActiveDialog, sc: Scheme) -> El {
    let cancel_btn = button(sc, "dialog.cancel", "Cancel", None, ButtonKind::Tonal)
        .on_press(|s: &mut AppState| s.close_dialog());
    match dlg {
        ActiveDialog::ConfirmSignOut => modal_dialog(
            sc,
            "dialog-signout",
            Some(Icon::LogOut),
            sc.danger,
            "Sign out?",
            text("Your saved VTOP session and cached pages on this device will be removed.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Sign out", Some(Icon::LogOut), ButtonKind::Filled)
                        .on_press(|s: &mut AppState| {
                            s.close_dialog();
                            s.sign_out();
                        }),
                ),
        ),
        ActiveDialog::ConfirmSwitch {
            title,
            body,
            accept,
            danger,
            wait_s,
            opened_at_ms,
            key,
            next_value,
        } => {
            let k = *key;
            let v = *next_value;
            let rem_ms = (*opened_at_ms + i64::from(*wait_s) * 1000) - s.now_ms;
            let rem_s = if *wait_s > 0 && rem_ms > 0 {
                ((rem_ms + 999) / 1000).max(1)
            } else {
                0
            };
            let locked = rem_s > 0;
            let btn_label = if locked {
                format!("{accept} ({rem_s}s)")
            } else {
                accept.clone()
            };
            modal_dialog(
                sc,
                "dialog-confirm-switch",
                Some(Icon::TriangleAlert),
                if *danger { sc.danger } else { sc.warning },
                title.clone(),
                text(body.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", btn_label, None, ButtonKind::Filled)
                            .disabled(locked)
                            .opacity(if locked { 0.45 } else { 1.0 })
                            .on_press(move |s: &mut AppState| {
                                if locked {
                                    return;
                                }
                                s.close_dialog();
                                s.set_setting(
                                    vmate_domain::policy::settings_rows::SettingChange::Switch {
                                        key: k,
                                        value: v,
                                    },
                                );
                            }),
                    ),
            )
        }
        ActiveDialog::ConfirmSettingAction {
            title,
            body,
            accept,
            danger,
            wait_s,
            opened_at_ms,
            action,
        } => {
            let act = *action;
            let rem_ms = (*opened_at_ms + i64::from(*wait_s) * 1000) - s.now_ms;
            let rem_s = if *wait_s > 0 && rem_ms > 0 {
                ((rem_ms + 999) / 1000).max(1)
            } else {
                0
            };
            let locked = rem_s > 0;
            let btn_label = if locked {
                format!("{accept} ({rem_s}s)")
            } else {
                accept.clone()
            };
            modal_dialog(
                sc,
                "dialog-confirm-action",
                Some(Icon::TriangleAlert),
                if *danger { sc.danger } else { sc.accent },
                title.clone(),
                text(body.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", btn_label, None, ButtonKind::Filled)
                            .disabled(locked)
                            .opacity(if locked { 0.45 } else { 1.0 })
                            .on_press(move |s: &mut AppState| {
                                if locked {
                                    return;
                                }
                                s.close_dialog();
                                s.run_setting_action(act);
                            }),
                    ),
            )
        }
        ActiveDialog::EditNumber {
            key,
            title,
            note,
            value,
            min,
            max,
        } => {
            let k = *key;
            let val = *value;
            let lo = *min;
            let hi = *max;
            modal_dialog(
                sc,
                "dialog-edit-number",
                Some(Icon::Settings),
                sc.accent,
                title.clone(),
                col()
                    .w_full()
                    .gap(12.0)
                    .child(
                        text(note.clone())
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface_variant)
                            .wrap(),
                    )
                    .child(
                        row()
                            .w_full()
                            .center()
                            .gap(10.0)
                            .child(
                                button(sc, "dialog.num.dec", "-", None, ButtonKind::Tonal)
                                    .on_press(move |s: &mut AppState| {
                                        if let Some(ActiveDialog::EditNumber { value, .. }) =
                                            s.active_dialog.as_mut()
                                        {
                                            *value = (*value - 1).max(lo);
                                            s.number_edit_input.replace_text(&value.to_string());
                                        }
                                    }),
                            )
                            .child(
                                el().w(104.0)
                                    .px(12.0)
                                    .py(8.0)
                                    .radius(14.0)
                                    .fill(sc.surface_container_high)
                                    .border(1.0, sc.outline_variant)
                                    .center()
                                    .child(
                                        rune::text_input(&s.number_edit_input, ty::TITLE_MEDIUM_EMPH)
                                            .key("dialog.num.input")
                                            .w_full()
                                            .color(sc.on_surface)
                                            .placeholder(
                                                format!("{lo}–{hi}"),
                                                sc.on_surface_variant.alpha(0.5),
                                            )
                                            .on_edit(|st: &mut AppState| &mut st.number_edit_input),
                                    ),
                            )
                            .child(
                                button(sc, "dialog.num.inc", "+", None, ButtonKind::Tonal)
                                    .on_press(move |s: &mut AppState| {
                                        if let Some(ActiveDialog::EditNumber { value, .. }) =
                                            s.active_dialog.as_mut()
                                        {
                                            *value = (*value + 1).min(hi);
                                            s.number_edit_input.replace_text(&value.to_string());
                                        }
                                    }),
                            ),
                    )
                    .child(
                        text(format!("Range: {lo} – {hi}"))
                            .sp(ty::BODY_SMALL)
                            .color(sc.on_surface_variant),
                    ),
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        button(sc, "dialog.num.reset", "Reset", None, ButtonKind::Ghost)
                            .on_press(move |s: &mut AppState| {
                                s.close_dialog();
                                s.set_setting(
                                    vmate_domain::policy::settings_rows::SettingChange::Tunable {
                                        key: k,
                                        value: None,
                                    },
                                );
                                s.show_toast("Reset to default", None, ToastKind::Neutral);
                            }),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .child(cancel_btn)
                            .child(
                                button(sc, "dialog.confirm", "Save", Some(Icon::Check), ButtonKind::Filled)
                                    .on_press(move |s: &mut AppState| {
                                        let chosen = s
                                            .number_edit_input
                                            .text
                                            .trim()
                                            .parse::<i32>()
                                            .map(|v| v.clamp(lo, hi))
                                            .unwrap_or(val);
                                        s.close_dialog();
                                        s.apply_number_setting(k, chosen);
                                    }),
                            ),
                    ),
            )
        }
        ActiveDialog::AttendanceGuide => modal_dialog(
            sc,
            "dialog-att-guide",
            Some(Icon::Info),
            sc.accent,
            "How attendance works",
            col()
                .w_full()
                .gap(8.0)
                .child(
                    text("VIT-AP requires at least 75% attendance per course. On-duty (OD) counts toward attended classes.")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .wrap(),
                )
                .child(
                    text("Safe skip and must-attend counts combine your attendance record, timetable slots, and the academic calendar. Always verify on VTOP before skipping.")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .wrap(),
                ),
            row()
                .w_full()
                .justify_end()
                .child(
                    button(sc, "dialog.ok", "Got it", None, ButtonKind::Filled)
                        .on_press(|s: &mut AppState| s.close_dialog()),
                ),
        ),
        ActiveDialog::About => modal_dialog(
            sc,
            "dialog-about",
            Some(Icon::Sparkles),
            sc.accent,
            "Vitap Mate",
            text("Unofficial VIT-AP companion · v26.12.26-rune (Rune native engine). Pure Rust core shared with Android & desktop.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .child(
                    button(sc, "dialog.ok", "Close", None, ButtonKind::Filled)
                        .on_press(|s: &mut AppState| s.close_dialog()),
                ),
        ),
        ActiveDialog::ConfirmOutingCancel {
            kind,
            cancel_id,
            summary,
        } => {
            let k = *kind;
            let cid = cancel_id.clone();
            modal_dialog(
                sc,
                "dialog-outing-cancel",
                Some(Icon::Trash2),
                sc.danger,
                "Cancel outing request?",
                text(summary.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", "Cancel request", None, ButtonKind::Filled)
                            .on_press(move |s: &mut AppState| {
                                s.close_dialog();
                                s.cancel_outing_now(k, cid.clone());
                            }),
                    ),
            )
        }
        ActiveDialog::ConfirmOutingSubmit { kind, summary } => {
            let k = *kind;
            modal_dialog(
                sc,
                "dialog-outing-submit",
                Some(Icon::DoorOpen),
                sc.accent,
                "Submit outing request?",
                text(summary.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", "Submit to VTOP", None, ButtonKind::Filled)
                            .on_press(move |s: &mut AppState| {
                                s.close_dialog();
                                s.submit_outing_now(k);
                            }),
                    ),
            )
        }
        ActiveDialog::ConfirmDocDelete { doc_id, name } => {
            let did = doc_id.clone();
            modal_dialog(
                sc,
                "dialog-doc-delete",
                Some(Icon::Trash2),
                sc.danger,
                "Remove document?",
                text(format!("Remove \"{name}\" from your saved Docs?"))
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", "Remove", None, ButtonKind::Filled)
                            .on_press(move |s: &mut AppState| {
                                s.close_dialog();
                                s.delete_doc_now(did.clone());
                            }),
                    ),
            )
        }
        ActiveDialog::RenameDoc { doc_id, title } => {
            let did = doc_id.clone();
            modal_dialog(
                sc,
                "dialog-doc-rename",
                Some(Icon::Pencil),
                sc.accent,
                format!("Rename \"{title}\""),
                rune::text_input(&s.doc_rename_input, ty::BODY_LARGE)
                    .sp(ty::BODY_LARGE)
                    .key("dialog.rename.input")
                    .single_line()
                    .placeholder("Document name", sc.on_surface_variant.alpha(0.6))
                    .w_full()
                    .px(14.0)
                    .py(12.0)
                    .radius(14.0)
                    .fill(sc.surface_container_high)
                    .color(sc.on_surface)
                    .on_edit(|s: &mut AppState| &mut s.doc_rename_input),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", "Save", Some(Icon::Check), ButtonKind::Filled)
                            .on_press(move |s: &mut AppState| {
                                let name = s.doc_rename_input.text.clone();
                                s.close_dialog();
                                s.rename_doc_now(did.clone(), name);
                            }),
                    ),
            )
        }
        ActiveDialog::ConfirmDocsDeleteMulti { count } => modal_dialog(
            sc,
            "dialog-docs-delete-multi",
            Some(Icon::Trash2),
            sc.danger,
            format!("Delete {count} documents?"),
            text("These saved documents will be permanently removed from this device.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Delete all", None, ButtonKind::Filled)
                        .on_press(|s: &mut AppState| {
                            s.close_dialog();
                            s.delete_selected_docs_now();
                        }),
                ),
        ),
        ActiveDialog::ConfirmSignOutEverywhere => modal_dialog(
            sc,
            "dialog-sign-out-everywhere",
            Some(Icon::LogOut),
            sc.danger,
            "Sign out everywhere?",
            text("This signs out this phone and revokes your server sessions and linked devices.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Sign out all", None, ButtonKind::Filled)
                        .on_press(|s: &mut AppState| {
                            s.close_dialog();
                            s.sign_out_everywhere_now();
                        }),
                ),
        ),
        ActiveDialog::ConfirmClearChanges { count } => {
            let urgent = s.changes.iter().filter(|c| c.urgent).count();
            let fresh = s.changes_fresh.len();
            let mut chips = row().w_full().gap(6.0).child(status_chip(
                format!("{count} total"),
                sc.neutral,
                false,
                sc.card,
            ));
            if fresh > 0 {
                chips = chips.child(status_chip(
                    format!("{fresh} new"),
                    sc.accent,
                    false,
                    sc.card,
                ));
            }
            if urgent > 0 {
                chips = chips.child(status_chip(
                    format!("{urgent} urgent"),
                    sc.danger,
                    false,
                    sc.card,
                ));
            }
            modal_dialog(
                sc,
                "dialog-clear-changes",
                Some(Icon::Trash2),
                sc.danger,
                format!("Clear all {count} changes?"),
                col()
                    .w_full()
                    .gap(10.0)
                    .child(chips)
                    .child(
                        text("This removes the change history shown in your inbox on this device.")
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface_variant)
                            .wrap(),
                    ),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", "Clear all", None, ButtonKind::Filled)
                            .on_press(|s: &mut AppState| {
                                s.close_dialog();
                                s.clear_changes_now();
                            }),
                    ),
            )
        }
        ActiveDialog::ConfirmCommunityOpen { id, name, url } => {
            let cid = id.clone();
            let target = url.clone();
            let host = url
                .split("://")
                .nth(1)
                .unwrap_or(&url)
                .split('/')
                .next()
                .unwrap_or(&url)
                .to_string();
            modal_dialog(
                sc,
                "dialog-community-open",
                Some(Icon::Globe),
                sc.warning,
                format!("Open {name}?"),
                text(format!(
                    "You're leaving Vitap Mate to open {host}. It's built by a student, not VIT-AP or Vitap Mate. Never enter your VTOP password there."
                ))
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", "Open", Some(Icon::Globe), ButtonKind::Filled)
                            .on_press(move |s: &mut AppState| {
                                s.close_dialog();
                                s.confirm_community_open(cid.clone(), target.clone());
                            }),
                    ),
            )
        }
        ActiveDialog::ConfirmDeleteServerAccount => modal_dialog(
            sc,
            "dialog-delete-server-account",
            Some(Icon::Trash2),
            sc.danger,
            "Delete server data?",
            text("Removes your server profile, sign-in history, and connected app keys. Your local cache on this device stays.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Delete", None, ButtonKind::Filled)
                        .on_press(|s: &mut AppState| {
                            s.close_dialog();
                            s.delete_server_account_now();
                        }),
                ),
        ),
        ActiveDialog::ConfirmDeleteServerDevice => modal_dialog(
            sc,
            "dialog-delete-server-device",
            Some(Icon::Trash2),
            sc.danger,
            "Remove this device?",
            text("Unregisters this install from the server and clears its push registration.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Remove", None, ButtonKind::Filled)
                        .on_press(|s: &mut AppState| {
                            s.close_dialog();
                            s.delete_server_device_now();
                        }),
                ),
        ),
        ActiveDialog::ConfirmDisconnectVitian => modal_dialog(
            sc,
            "dialog-disconnect-vitian",
            Some(Icon::Unplug),
            sc.danger,
            "Disconnect VITian backup?",
            text("Vitap Mate will stop using VITian as a fallback when VTOP is unreachable.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Disconnect", None, ButtonKind::Filled)
                        .on_press(|s: &mut AppState| {
                            s.close_dialog();
                            s.vitian_disconnect_now();
                        }),
                ),
        ),
        ActiveDialog::ConfirmServerStorage { enable, has_vault } => {
            let (title, body, accept, tone) = if *enable {
                (
                    "Keep connected apps signed in offline?",
                    "Saves an encrypted copy of your VTOP sign-in for up to a week so connected apps still work when your phone is off or offline. Turn this off anytime to delete it.".to_string(),
                    "Turn on",
                    sc.accent,
                )
            } else {
                (
                    "Turn off offline access?",
                    format!(
                        "Deletes your saved VTOP sign-in{}. Connected apps will only work when your phone can approve them.",
                        if *has_vault { " and password" } else { "" }
                    ),
                    "Turn off",
                    sc.danger,
                )
            };
            let next_on = *enable;
            modal_dialog(
                sc,
                "dialog-server-storage",
                Some(Icon::Server),
                tone,
                title,
                text(body)
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", accept, None, ButtonKind::Filled).on_press(
                            move |s: &mut AppState| {
                                s.close_dialog();
                                s.set_server_storage_now(next_on);
                            },
                        ),
                    ),
            )
        }
        ActiveDialog::ConfirmClearServerSession => modal_dialog(
            sc,
            "dialog-clear-server-session",
            Some(Icon::KeyRound),
            sc.danger,
            "Clear saved sign-in?",
            text("Connected apps will sign in fresh the next time they connect.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Clear", None, ButtonKind::Filled).on_press(
                        |s: &mut AppState| {
                            s.close_dialog();
                            s.clear_server_session_now();
                        },
                    ),
                ),
        ),
        ActiveDialog::ConfirmSaveServerPassword => modal_dialog(
            sc,
            "dialog-save-server-password",
            Some(Icon::Lock),
            sc.accent,
            "Save password for offline sign-in?",
            text("Saves an encrypted copy of your VTOP password so connected apps can sign in even when your phone is off, using OTPs from your OTP address. You can remove it anytime.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Save", None, ButtonKind::Filled).on_press(
                        |s: &mut AppState| {
                            s.close_dialog();
                            s.save_server_password_now();
                        },
                    ),
                ),
        ),
        ActiveDialog::ConfirmForgetServerPassword { has_gmail } => modal_dialog(
            sc,
            "dialog-forget-server-password",
            Some(Icon::Lock),
            sc.danger,
            "Remove saved password?",
            text(format!(
                "Deletes your encrypted VTOP password{} from Vitap Mate. Connected apps will only work while your phone can approve them or your current sign-in lasts.",
                if *has_gmail { " and Gmail access" } else { "" }
            ))
            .sp(ty::BODY_MEDIUM)
            .color(sc.on_surface_variant)
            .wrap(),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Remove", None, ButtonKind::Filled).on_press(
                        |s: &mut AppState| {
                            s.close_dialog();
                            s.forget_server_password_now();
                        },
                    ),
                ),
        ),
        ActiveDialog::RenameKey { id, label } => {
            let kid = id.clone();
            modal_dialog(
                sc,
                "dialog-rename-key",
                Some(Icon::KeyRound),
                sc.accent,
                format!("Rename \"{label}\""),
                row()
                    .w_full()
                    .h(46.0)
                    .px(14.0)
                    .center_y()
                    .radius(14.0)
                    .fill(sc.surface_container_high)
                    .child(
                        rune::text_input(&s.key_rename_input, ty::BODY_LARGE)
                            .key("dialog.key_rename.input")
                            .single_line()
                            .grow(1.0)
                            .placeholder("Key name", sc.on_surface_variant.alpha(0.6))
                            .color(sc.on_surface)
                            .on_edit(|st: &mut AppState| &mut st.key_rename_input),
                    ),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", "Rename", Some(Icon::Check), ButtonKind::Filled)
                            .on_press(move |st: &mut AppState| {
                                let name = st.key_rename_input.text.clone();
                                st.close_dialog();
                                st.rename_key_now(kid.clone(), name);
                            }),
                    ),
            )
        }
        ActiveDialog::DevSetAccount => modal_dialog(
            sc,
            "dialog-dev-set-account",
            Some(Icon::CircleUser),
            sc.accent,
            "Switch VTOP account",
            col()
                .w_full()
                .gap(8.0)
                .child(
                    row()
                        .w_full()
                        .h(44.0)
                        .px(12.0)
                        .center_y()
                        .radius(14.0)
                        .fill(sc.surface_container_high)
                        .child(
                            rune::text_input(&s.dev_cred_user, ty::BODY_LARGE)
                                .key("dev.cred.user")
                                .single_line()
                                .grow(1.0)
                                .placeholder("VTOP username", sc.on_surface_variant.alpha(0.6))
                                .color(sc.on_surface)
                                .on_edit(|st: &mut AppState| &mut st.dev_cred_user),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .h(44.0)
                        .px(12.0)
                        .center_y()
                        .radius(14.0)
                        .fill(sc.surface_container_high)
                        .child(
                            rune::text_input(&s.dev_cred_pass, ty::BODY_LARGE)
                                .key("dev.cred.pass")
                                .single_line()
                                .autofill(rune::Autofill::CurrentPassword)
                                .grow(1.0)
                                .placeholder("VTOP password", sc.on_surface_variant.alpha(0.6))
                                .color(sc.on_surface)
                                .on_edit(|st: &mut AppState| &mut st.dev_cred_pass),
                        ),
                ),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Sign in", None, ButtonKind::Filled).on_press(
                        |st: &mut AppState| {
                            let u = st.dev_cred_user.text.clone();
                            let p = st.dev_cred_pass.text.clone();
                            st.close_dialog();
                            st.login_user.replace_text(&u);
                            st.login_pass.replace_text(&p);
                            st.submit_login();
                        },
                    ),
                ),
        ),
        ActiveDialog::DevCommunityDraft => modal_dialog(
            sc,
            "dialog-dev-community-draft",
            Some(Icon::Globe),
            sc.accent,
            "Preview community",
            col()
                .w_full()
                .gap(8.0)
                .child(
                    text("Open the live Community directory or paste a draft preview code.")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .wrap(),
                )
                .child(
                    row()
                        .w_full()
                        .h(44.0)
                        .px(12.0)
                        .center_y()
                        .radius(14.0)
                        .fill(sc.surface_container_high)
                        .child(
                            rune::text_input(&s.dev_draft_code, ty::BODY_LARGE)
                                .key("dev.draft.code")
                                .single_line()
                                .grow(1.0)
                                .placeholder("Optional draft code", sc.on_surface_variant.alpha(0.6))
                                .color(sc.on_surface)
                                .on_edit(|st: &mut AppState| &mut st.dev_draft_code),
                        ),
                ),
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(
                    button(sc, "dialog.confirm", "Open", None, ButtonKind::Filled).on_press(
                        |st: &mut AppState| {
                            let code = st.dev_draft_code.text.clone();
                            st.close_dialog();
                            st.open_community_draft(code);
                        },
                    ),
                ),
        ),
        ActiveDialog::ConfirmRevokeKey { id, label } => {
            let kid = id.clone();
            modal_dialog(
                sc,
                "dialog-revoke-key",
                Some(Icon::Unplug),
                sc.danger,
                format!("Disconnect \"{label}\"?"),
                text("This app will immediately lose access and must be paired again to reconnect.")
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(cancel_btn)
                    .child(
                        button(sc, "dialog.confirm", "Disconnect", None, ButtonKind::Filled)
                            .on_press(move |s: &mut AppState| {
                                s.close_dialog();
                                s.revoke_key_now(kid.clone());
                            }),
                    ),
            )
        }
        ActiveDialog::MessTimingsEditor => {
            let names = ["Breakfast", "Lunch", "Snacks", "Dinner"];
            let fmt_m = |m: i32| {
                let h24 = (m.rem_euclid(1440)) / 60;
                let mm = m.rem_euclid(60);
                let h12 = match h24 % 12 {
                    0 => 12,
                    v => v,
                };
                let ap = if h24 < 12 { "AM" } else { "PM" };
                format!("{h12}:{mm:02} {ap}")
            };
            let mut rows = col().w_full().gap(10.0);
            for (idx, name) in names.iter().enumerate() {
                let (st, en) = s.mess_timings[idx];
                rows = rows.child(
                    col()
                        .w_full()
                        .gap(4.0)
                        .child(text(*name).sp(ty::LABEL_LARGE_EMPH).color(sc.on_surface))
                        .child(
                            row()
                                .w_full()
                                .justify_between()
                                .center_y()
                                .gap(6.0)
                                .child(
                                    row()
                                        .center_y()
                                        .gap(4.0)
                                        .child(
                                            button(sc, format!("mess.t.{idx}.sdec"), "-", None, ButtonKind::Tonal)
                                                .on_press(move |st_app: &mut AppState| {
                                                    let (a, b) = st_app.mess_timings[idx];
                                                    let na = (a - 15).max(300);
                                                    if b > na {
                                                        st_app.mess_timings[idx] = (na, b);
                                                        st_app.save_mess_timings();
                                                    }
                                                }),
                                        )
                                        .child(
                                            text(fmt_m(st))
                                                .sp(ty::LABEL_MEDIUM_SEMI)
                                                .color(sc.on_surface),
                                        )
                                        .child(
                                            button(sc, format!("mess.t.{idx}.sinc"), "+", None, ButtonKind::Tonal)
                                                .on_press(move |st_app: &mut AppState| {
                                                    let (a, b) = st_app.mess_timings[idx];
                                                    let na = (a + 15).min(b - 15);
                                                    if na > a {
                                                        st_app.mess_timings[idx] = (na, b);
                                                        st_app.save_mess_timings();
                                                    }
                                                }),
                                        ),
                                )
                                .child(text("–").sp(ty::BODY_SMALL).color(sc.on_surface_variant))
                                .child(
                                    row()
                                        .center_y()
                                        .gap(4.0)
                                        .child(
                                            button(sc, format!("mess.t.{idx}.edec"), "-", None, ButtonKind::Tonal)
                                                .on_press(move |st_app: &mut AppState| {
                                                    let (a, b) = st_app.mess_timings[idx];
                                                    let nb = (b - 15).max(a + 15);
                                                    if nb < b {
                                                        st_app.mess_timings[idx] = (a, nb);
                                                        st_app.save_mess_timings();
                                                    }
                                                }),
                                        )
                                        .child(
                                            text(fmt_m(en))
                                                .sp(ty::LABEL_MEDIUM_SEMI)
                                                .color(sc.on_surface),
                                        )
                                        .child(
                                            button(sc, format!("mess.t.{idx}.einc"), "+", None, ButtonKind::Tonal)
                                                .on_press(move |st_app: &mut AppState| {
                                                    let (a, b) = st_app.mess_timings[idx];
                                                    let nb = (b + 15).min(1425);
                                                    if nb > b {
                                                        st_app.mess_timings[idx] = (a, nb);
                                                        st_app.save_mess_timings();
                                                    }
                                                }),
                                        ),
                                ),
                        ),
                );
            }
            modal_dialog(
                sc,
                "dialog-mess-timings",
                Some(Icon::Clock),
                sc.accent,
                "Mess timings",
                rows,
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        button(sc, "mess.t.reset", "Reset", None, ButtonKind::Ghost)
                            .on_press(|s: &mut AppState| s.reset_mess_timings()),
                    )
                    .child(
                        button(sc, "dialog.ok", "Done", None, ButtonKind::Filled)
                            .on_press(|s: &mut AppState| {
                                s.save_mess_timings();
                                s.close_dialog();
                            }),
                    ),
            )
        }
    }
}

fn at(s: &mut AppState, tab: RootTab, screen: Option<SubScreen>) {
    s.close_sheets();
    s.tab = tab;
    s.active_tab_id = match tab {
        RootTab::Timetable => "timetable",
        RootTab::Attendance => "attendance",
        RootTab::Exams => "exams",
        RootTab::More => "more",
    }
    .into();
    s.stack.clear();
    if let Some(sc) = screen {
        s.push(sc);
    }
}

fn handle_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let is_back = ev.key == Key::Escape
        || ev.key == Key::BrowserBack
        || (ev.key == Key::Left && (ev.mods.cmd || ev.mods.alt))
        || (ev.mods.cmd && matches!(&ev.key, Key::Text(c) if c == "["));
    if is_back {
        let handled = s.go_back();
        if handled && s.settings.haptics {
            tx.haptic(Haptic::Selection);
        }
        return handled;
    }
    false
}

pub fn build_app() -> App<AppState> {
    let handle_slot = std::sync::Arc::new(std::sync::OnceLock::new());
    let init_slot = handle_slot.clone();
    let app = App::new_with(
        AppSpec::<AppState> {
            fonts: &[GOOGLE_SANS_FLEX],
            families: ("Google Sans Flex", "SF Mono"),
            on_key: Some(handle_key),
            poll: Some(|s, _, _| {
                s.reconcile_watches();
                false
            }),
            scenes: &[
                ("timetable", |s| at(s, RootTab::Timetable, None)),
                ("timetable-grid", |s| {
                    at(s, RootTab::Timetable, None);
                    s.tt_mode = TimetableMode::Week;
                }),
                ("timetable-tomorrow", |s| {
                    at(s, RootTab::Timetable, None);
                    s.selected_day = s.today + 1;
                }),
                ("class-sheet", |s| {
                    at(s, RootTab::Timetable, None);
                    s.class_sheet = Some((s.today, 1));
                }),
                ("attendance", |s| at(s, RootTab::Attendance, None)),
                ("attendance-sheet", |s| {
                    at(s, RootTab::Attendance, None);
                    if let Some(first) = s.attendance.as_ref().and_then(|a| a.courses.first()) {
                        s.open_course_sheet(first.key.clone());
                    }
                }),
                ("attendance-calc", |s| {
                    at(s, RootTab::Attendance, None);
                    if let Some(first) = s.attendance.as_ref().and_then(|a| a.courses.first()) {
                        s.open_course_sheet(first.key.clone());
                        s.course_tab = 1;
                        s.sim_attend = 2;
                        s.sim_skip = 1;
                    }
                }),
                ("skip-day", |s| {
                    at(s, RootTab::Attendance, None);
                    s.skip_sheet_open = true;
                    let days: Vec<i32> = s
                        .days
                        .iter()
                        .filter(|d| d.day > s.today && !d.classes.is_empty())
                        .map(|d| d.day)
                        .take(2)
                        .collect();
                    for d in days {
                        s.plan_days.insert(d, true);
                    }
                }),
                ("exams", |s| at(s, RootTab::Exams, None)),
                ("more", |s| at(s, RootTab::More, None)),
                ("marks", |s| {
                    at(s, RootTab::More, Some(SubScreen::Marks));
                    if let Some(c) = s.marks.as_ref().and_then(|m| m.courses.first()) {
                        s.marks_open.insert(c.key.clone());
                    }
                }),
                ("grades", |s| {
                    at(s, RootTab::More, Some(SubScreen::Grades));
                    s.grade_open = s.grade_details.keys().next().cloned();
                }),
                ("grades-planner", |s| {
                    at(s, RootTab::More, Some(SubScreen::Grades));
                    s.grades_view = 2;
                }),
                ("grades-history", |s| {
                    at(s, RootTab::More, Some(SubScreen::Grades));
                    s.grades_view = 1;
                }),
                ("calendar", |s| {
                    at(s, RootTab::More, Some(SubScreen::Calendar))
                }),
                ("coursepage", |s| {
                    at(s, RootTab::More, Some(SubScreen::CoursePage))
                }),
                ("course", |s| {
                    at(s, RootTab::More, Some(SubScreen::CoursePage));
                    if let Some(id) = s
                        .course_page
                        .as_ref()
                        .and_then(|c| c.groups.first())
                        .and_then(|g| g.parts.first())
                        .map(|p| p.id.clone())
                    {
                        s.open_course_view(id);
                    }
                }),
                ("outing", |s| at(s, RootTab::More, Some(SubScreen::Outing))),
                ("outing-form", |s| {
                    at(s, RootTab::More, Some(SubScreen::Outing));
                    s.outing_form = true;
                }),
                ("biometric", |s| {
                    at(s, RootTab::More, Some(SubScreen::Biometric));
                    // The demo bundle has punches on Wed 18 Nov.
                    s.load_biometric(20_775);
                }),
                ("mess", |s| at(s, RootTab::More, Some(SubScreen::Mess))),
                ("docs", |s| at(s, RootTab::More, Some(SubScreen::Docs))),
                ("changes", |s| {
                    at(s, RootTab::Timetable, Some(SubScreen::Changes));
                    s.changes = crate::state::sample_changes(s.now_ms);
                    s.changes_unseen = 2;
                    s.changes_fresh = ["s1".to_string(), "s2".to_string()].into_iter().collect();
                }),
                ("profile", |s| {
                    at(s, RootTab::More, Some(SubScreen::Profile))
                }),
                ("account", |s| {
                    at(s, RootTab::More, Some(SubScreen::Account))
                }),
                ("connected-apps", |s| {
                    at(s, RootTab::More, Some(SubScreen::ConnectedApps))
                }),
                ("connection", |s| {
                    at(s, RootTab::More, Some(SubScreen::Connection))
                }),
                ("feedback", |s| {
                    at(s, RootTab::More, Some(SubScreen::Feedback))
                }),
                ("vitian-backup", |s| {
                    at(s, RootTab::More, Some(SubScreen::VitianBackup))
                }),
                ("updates", |s| {
                    at(s, RootTab::More, Some(SubScreen::Updates))
                }),
                ("inspector", |s| {
                    at(s, RootTab::More, Some(SubScreen::Inspector))
                }),
                ("sync-history", |s| {
                    at(s, RootTab::More, Some(SubScreen::SyncHistory))
                }),
                ("activity", |s| {
                    at(s, RootTab::More, Some(SubScreen::Activity))
                }),
                ("server", |s| at(s, RootTab::More, Some(SubScreen::Server))),
                ("community", |s| {
                    at(s, RootTab::More, Some(SubScreen::Community))
                }),
                ("settings", |s| {
                    at(
                        s,
                        RootTab::More,
                        Some(SubScreen::Settings(SettingsPage::Main)),
                    )
                }),
                ("settings-appearance", |s| {
                    at(
                        s,
                        RootTab::More,
                        Some(SubScreen::Settings(SettingsPage::Appearance)),
                    )
                }),
                ("wrapped", |s| {
                    at(s, RootTab::More, Some(SubScreen::Wrapped))
                }),
                ("wrapped-2", |s| {
                    at(s, RootTab::More, Some(SubScreen::Wrapped));
                    s.wrapped_slide = 1;
                }),
                ("light", |s| {
                    s.settings.theme_mode = ThemeMode::Light;
                    s.palette = AppPaletteId::Graphite;
                    at(s, RootTab::Timetable, None);
                }),
                ("light-attendance", |s| {
                    s.settings.theme_mode = ThemeMode::Light;
                    at(s, RootTab::Attendance, None);
                }),
                ("indigo", |s| {
                    s.palette = AppPaletteId::Indigo;
                    at(s, RootTab::Timetable, None);
                }),
                ("lab-filter", |s| {
                    at(s, RootTab::Attendance, None);
                    s.attendance_filter = AttendanceFilter::Lab;
                }),
                ("login", |s| {
                    s.sign_out();
                }),
                ("loading-test", |s| {
                    at(s, RootTab::Timetable, None);
                    s.syncing = true;
                    s.pull_refreshing = true;
                    s.page_loading.insert("timetable");
                    s.page_loading.insert("attendance");
                    s.sync_status = Some("Syncing VTOP…".into());
                    s.open_activity_sheet();
                }),
            ],
            ..AppSpec::new("VIT-AP Mate (Rune)", (412.0, 860.0), AppState::boot, view)
        },
        move || AppState::boot_with_handle(init_slot),
    )
    // Keep a standard macOS titlebar above the content area so native traffic lights and the
    // titlebar drag band never overlap the top-left Back button or header controls.
    .chrome(Chrome {
        full_size_content: false,
        ..Chrome::DEFAULT
    });
    let _ = handle_slot.set(app.handle());
    app
}

pub fn start() {
    build_app().run();
}

rune::android_main!(start);

#[cfg(test)]
mod tests;
