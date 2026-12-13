//! Port of `shell/src/vitapmate/MoreScreen.kt` (`WrappedCard`, balanced feature tiles, Tools,
//! Community preview card, `AboutFooter`), the pushed-screen router, Calendar (`features/calendar/`),
//! and My details / Profile (`features/profile/`).

use crate::design::SpFont;
use rune::{
    Align, Color, Edge, El, Haptic, LineCap, Shape, Transition, Tx, canvas, col, el, row, text,
};
use vmate_domain::community::{CommunityPage, CommunityProject};
use vtop_analytics::calendar::{CalendarDay, CalendarEvent, CalendarEventPart};
use vtop_analytics::profile::{Contact, ContactKind, Field, FieldGroup, Parent};
use vtop_analytics::records::CalendarMark;

use crate::design::{
    Choice, MONTHS, Scheme, Tone, WEEKDAYS, civil, connected_choice, d_mmm, eee_d_mmm, empty_state,
    group_item_row, list_group, problem_banner, problem_view, regno_pill, section_card,
    section_header, segmented_corners, semester_dropdown, skeleton_box, skeleton_list, springs,
    status_chip, tone_badge, ty, updated_footer, weekday,
};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};
use crate::state::{AppState, NavDir, SubScreen, ToastAction, ToastKind};

fn svg_icon(paths: &[&str], size: f32, color: Color) -> El {
    let mut shape = Shape::new();
    for d in paths {
        shape = shape.stroke_svg(d, 2.0, LineCap::Round, color);
    }
    canvas(shape.view_box(24.0, 24.0)).size(size, size)
}

const HOUSE_SVG: &[&str] = &[
    "M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8",
    "M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
];

const USER_X_SVG: &[&str] = &[
    "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2",
    "M5 7a4 4 0 1 0 8 0a4 4 0 1 0 -8 0Z",
    "m17 8 5 5",
    "m22 8-5 5",
];

const INBOX_SVG: &[&str] = &[
    "M22 12h-6l-2 3h-4l-2-3H2",
    "M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z",
];

#[derive(Clone, Copy)]
enum TileTarget {
    Sub(SubScreen),
}

#[derive(Clone, Copy)]
struct TileItem {
    label: &'static str,
    id: &'static str,
    icon: Icon,
    target: TileTarget,
}

/// Exact `chunkBalanced` from `MoreScreen.kt:51-57`.
fn chunk_balanced<T>(items: &[T]) -> Vec<&[T]> {
    let n = items.len();
    if n == 0 {
        Vec::new()
    } else if n <= 3 {
        vec![items]
    } else if n == 4 {
        vec![&items[..2], &items[2..]]
    } else if n % 3 == 1 {
        let mut out: Vec<&[T]> = items[..n - 4].chunks(3).collect();
        out.extend(items[n - 4..].chunks(2));
        out
    } else {
        items.chunks(3).collect()
    }
}

pub fn more_hub(s: &AppState, sc: Scheme) -> El {
    let mut root = col().key("more-hub").w_full().gap(16.0);
    if let Some(w) = &s.wrapped {
        let seen = s.wrapped_seen_sems.contains(&s.full_semester_label())
            || s.wrapped_seen_sems.contains(&w.semester_id)
            || s.wrapped_seen_sems.contains(&w.semester_name);
        root = root.child(wrapped_card(w, seen, sc));
    }

    let tabs = s.nav_tab_ids();
    let in_tabs = |id: &str| tabs.iter().any(|t| t == id);

    // `featureGroups` less pinned tabs (`MoreScreen.kt:105-119`), `chunkBalanced`.
    let academics: Vec<TileItem> = [
        TileItem {
            label: "Timetable",
            id: "timetable",
            icon: Icon::CalendarDays,
            target: TileTarget::Sub(SubScreen::Timetable),
        },
        TileItem {
            label: "Attendance",
            id: "attendance",
            icon: Icon::UserCheck,
            target: TileTarget::Sub(SubScreen::Attendance),
        },
        TileItem {
            label: "Course page",
            id: "coursepage",
            icon: Icon::BookOpenText,
            target: TileTarget::Sub(SubScreen::CoursePage),
        },
        TileItem {
            label: "Exams",
            id: "exams",
            icon: Icon::CalendarClock,
            target: TileTarget::Sub(SubScreen::Exams),
        },
        TileItem {
            label: "Marks",
            id: "marks",
            icon: Icon::ChartColumn,
            target: TileTarget::Sub(SubScreen::Marks),
        },
        TileItem {
            label: "Grades",
            id: "grades",
            icon: Icon::GraduationCap,
            target: TileTarget::Sub(SubScreen::Grades),
        },
        TileItem {
            label: "Calendar",
            id: "calendar",
            icon: Icon::CalendarDays,
            target: TileTarget::Sub(SubScreen::Calendar),
        },
    ]
    .into_iter()
    .filter(|item| !in_tabs(item.id))
    .collect();
    if !academics.is_empty() {
        let rows = chunk_balanced(&academics);
        root = root.child(tile_section(
            sc,
            "more-academics",
            "Academics",
            BadgeShape::Cookie7,
            &rows,
        ));
    }

    let campus: Vec<TileItem> = [
        TileItem {
            label: "Outing",
            id: "outing",
            icon: Icon::DoorOpen,
            target: TileTarget::Sub(SubScreen::Outing),
        },
        TileItem {
            label: "Biometric",
            id: "biometric",
            icon: Icon::FingerprintPattern,
            target: TileTarget::Sub(SubScreen::Biometric),
        },
        TileItem {
            label: "Mess",
            id: "mess",
            icon: Icon::Utensils,
            target: TileTarget::Sub(SubScreen::Mess),
        },
    ]
    .into_iter()
    .filter(|item| !in_tabs(item.id))
    .collect();
    if !campus.is_empty() {
        let rows = chunk_balanced(&campus);
        root = root.child(tile_section(
            sc,
            "more-campus",
            "Campus",
            BadgeShape::Sunny,
            &rows,
        ));
    }

    // Tools: Docs, My details, and VTOP (`MoreScreen.kt:59-69, 113-119, 148-163`).
    let chevron = || lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant);
    let mut tool_rows = Vec::new();
    if !in_tabs("docs") {
        tool_rows.push(
            group_item_row(
                sc,
                "more.docs",
                "Docs",
                Some("Saved files, passes and PDFs".into()),
                Icon::Files,
                None,
                Some(chevron()),
            )
            .focusable(true)
            .on_press(|s: &mut AppState| s.push(SubScreen::Docs)),
        );
    }
    if !in_tabs("profile") {
        tool_rows.push(
            group_item_row(
                sc,
                "more.profile",
                "My details",
                Some("Student profile and mentor".into()),
                Icon::CircleUser,
                None,
                Some(chevron()),
            )
            .focusable(true)
            .on_press(|s: &mut AppState| s.push(SubScreen::Profile)),
        );
    }
    if !s.is_demo() && !in_tabs("vtop") {
        tool_rows.push(
            group_item_row(
                sc,
                "more.vtop",
                "VTOP",
                Some("Open the VTOP website".into()),
                Icon::Globe,
                None,
                Some(chevron()),
            )
            .focusable(true)
            .on_press(|s: &mut AppState| s.push(SubScreen::VtopWeb)),
        );
    }
    if !tool_rows.is_empty() {
        root = root.child(list_group(sc, "more-tools", Some("Tools"), tool_rows));
    }

    let server_configured = !s.dev_server_current.trim().is_empty();

    // Community preview card only when server is configured and `show_on_more` is active (`CommunityMoreCard.kt`).
    if !in_tabs("community")
        && server_configured
        && let Some(comm) = &s.community
        && comm.show_on_more
        && (!comm.more.is_empty() || comm.apply.is_some())
    {
        root = root.child(community_more_card(s, comm, sc));
    }

    // App extras (Connected apps & Feedback) for real accounts when server is configured (`MoreScreen.kt:170-196`).
    if !s.is_demo() && server_configured {
        let feedback_unread = s
            .feedback_inbox
            .as_ref()
            .map(|i| i.unread_count)
            .unwrap_or(0)
            .max(s.feedback_unread);
        let feedback_sub = if feedback_unread > 0 {
            "You have a new reply".to_string()
        } else {
            "Report a bug or suggest an idea".to_string()
        };
        let feedback_trailing = if feedback_unread > 0 {
            row()
                .gap(8.0)
                .center_y()
                .child(status_chip(
                    format!("{feedback_unread} new"),
                    sc.accent,
                    false,
                    sc.card,
                ))
                .child(chevron())
        } else {
            chevron()
        };
        root = root.child(list_group(
            sc,
            "more-extras",
            None,
            vec![
                group_item_row(
                    sc,
                    "more.connected_apps",
                    "Connected apps",
                    Some("Browser extension and AI apps".into()),
                    Icon::Unplug,
                    None,
                    Some(chevron()),
                )
                .focusable(true)
                .on_press(|s: &mut AppState| s.push(SubScreen::ConnectedApps)),
                group_item_row(
                    sc,
                    "more.feedback",
                    "Feedback",
                    Some(feedback_sub),
                    Icon::MessageSquare,
                    None,
                    Some(feedback_trailing),
                )
                .focusable(true)
                .on_press(|s: &mut AppState| s.push(SubScreen::Feedback)),
            ],
        ));
    }

    // `AboutFooter` -> pushes `SubScreen::Updates` (`MoreScreen.kt:197-255`).
    root.child(
        col()
            .key("more-about")
            .role("button")
            .label("About, what's new & credits")
            .focusable(true)
            .w_full()
            .py(12.0)
            .px(16.0)
            .center()
            .gap(4.0)
            .radius(16.0)
            .press_scale(0.97)
            .on_press(|s: &mut AppState| s.push(SubScreen::Updates))
            .child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(
                        el().size(22.0, 22.0)
                            .radius(8.0)
                            .fill(sc.accent.subtle)
                            .center()
                            .child(lucide(Icon::Sparkles, 13.0, sc.accent.base)),
                    )
                    .child(
                        text("Vitap Mate · v26.12.26-rune")
                            .sp(ty::LABEL_LARGE)
                            .color(sc.on_surface_variant),
                    ),
            )
            .child(
                row()
                    .center_y()
                    .gap(2.0)
                    .child(
                        text("About, what's new & credits")
                            .sp(ty::BODY_SMALL)
                            .color(sc.on_surface_variant.alpha(0.78)),
                    )
                    .child(lucide(
                        Icon::ChevronRight,
                        14.0,
                        sc.on_surface_variant.alpha(0.78),
                    )),
            ),
    )
}

/// `CommunityMoreCard.kt`: featured student project + quick icon strip + "See all".
fn community_more_card(s: &AppState, comm: &CommunityPage, sc: Scheme) -> El {
    let header = row()
        .w_full()
        .pl(16.0)
        .pr(4.0)
        .justify_between()
        .center_y()
        .child(
            text("Community projects")
                .sp(ty::TITLE_SMALL)
                .color(sc.primary)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(
            el().key("more.community.see_all")
                .role("button")
                .label("See all")
                .focusable(true)
                .px(12.0)
                .py(6.0)
                .radius(14.0)
                .press_scale(0.95)
                .on_press(|s: &mut AppState| s.push(SubScreen::Community))
                .child(text("See all").sp(ty::LABEL_LARGE_EMPH).color(sc.primary)),
        );

    let project_badge = |p: &CommunityProject, size: f32, shape: BadgeShape| {
        let tint_color = p.tint.map(Color::srgb);
        let fill = tint_color.unwrap_or(sc.accent.subtle);
        // Compute perceived luminance so light tints (e.g. `#F4F8FA`) never render invisible white text.
        let ink = match p.tint {
            Some(rgb) => {
                let r = ((rgb >> 16) & 0xFF) as f32;
                let g = ((rgb >> 8) & 0xFF) as f32;
                let b = (rgb & 0xFF) as f32;
                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                if luma > 175.0 {
                    sc.on_surface
                } else {
                    Color::srgb(0xFFFFFF)
                }
            }
            None => sc.accent.on_subtle,
        };
        let label = if p.initial.is_empty() {
            p.name.chars().take(1).collect::<String>().to_uppercase()
        } else {
            p.initial.clone()
        };
        let mut badge = expressive_badge(
            shape,
            size,
            fill,
            text(label).sp(ty::TITLE_LARGE_EMPH).color(ink),
        );
        if let Some(ref ic) = p.icon
            && let Some(img) = s.community_icons.get(ic)
            && img.size().is_some()
        {
            let px = img.pixels();
            let rad = size * 0.28;
            badge = el()
                .size(size, size)
                .radius(rad)
                .clip_rounded(rad)
                .fill(fill)
                .center()
                .child(badge)
                .child(
                    el().absolute(0.0, 0.0)
                        .size(size, size)
                        .pixels_fit(px, rune::SurfaceFit::Fill),
                );
        }
        badge
    };

    let card = if let Some(first) = comm.more.first() {
        let first_id = first.id.clone();
        let open_fill = first
            .tint
            .map(|hex| Color::srgb(hex).alpha(if sc.dark { 0.30 } else { 0.16 }))
            .unwrap_or(sc.secondary_container);
        let open_fg = first
            .tint
            .map(|hex| {
                if sc.dark {
                    sc.on_surface
                } else {
                    Color::srgb(hex)
                }
            })
            .unwrap_or(sc.on_secondary_container);
        let mut inner = col()
            .key("more.community.card")
            .role("button")
            .label("Community projects")
            .focusable(true)
            .w_full()
            .padding(14.0)
            .gap(12.0)
            .radius(28.0)
            .fill(sc.card)
            .press_scale(0.98)
            .on_press(|s: &mut AppState| s.push(SubScreen::Community))
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(project_badge(first, 76.0, BadgeShape::Cookie9))
                    .child({
                        let mut info = col().grow(1.0).shrink().min_w(0.0).gap(3.0).child(
                            text(first.name.clone())
                                .sp(ty::TITLE_MEDIUM_EMPH)
                                .color(sc.on_surface)
                                .truncate(),
                        );
                        if !first.description.trim().is_empty() {
                            info = info.child(
                                text(first.description.clone())
                                    .sp(ty::BODY_SMALL)
                                    .color(sc.on_surface_variant)
                                    .wrap()
                                    .max_lines(2),
                            );
                        }
                        info
                    })
                    .child(
                        el().key(format!("more.community.open.{}", first.id))
                            .role("button")
                            .label(format!("Open {}", first.name))
                            .focusable(true)
                            .h(44.0)
                            .px(16.0)
                            .radius(22.0)
                            .fill(open_fill)
                            .center()
                            .press_scale(0.94)
                            .on_press(move |s: &mut AppState| {
                                s.community_selected_id = Some(first_id.clone());
                            })
                            .child(text("Open").sp(ty::LABEL_LARGE_EMPH).color(open_fg)),
                    ),
            );

        let rest: Vec<&CommunityProject> = comm.more.iter().skip(1).take(4).collect();
        if !rest.is_empty() {
            let mut strip = row().w_full().gap(10.0).center_y();
            for p in rest {
                let pid = p.id.clone();
                let fill = p.tint.map(Color::srgb).unwrap_or(sc.surface_container_high);
                let ink = match p.tint {
                    Some(rgb) => {
                        let r = ((rgb >> 16) & 0xFF) as f32;
                        let g = ((rgb >> 8) & 0xFF) as f32;
                        let b = (rgb & 0xFF) as f32;
                        if 0.299 * r + 0.587 * g + 0.114 * b > 175.0 {
                            sc.on_surface
                        } else {
                            Color::srgb(0xFFFFFF)
                        }
                    }
                    None => sc.on_surface,
                };
                let ch = if p.initial.is_empty() {
                    p.name.chars().take(1).collect::<String>().to_uppercase()
                } else {
                    p.initial.clone()
                };
                let mut icon_box = el()
                    .size(58.0, 58.0)
                    .radius(18.0)
                    .clip_rounded(18.0)
                    .fill(fill)
                    .center()
                    .child(text(ch).sp(ty::TITLE_MEDIUM_EMPH).color(ink));
                if let Some(ref ic) = p.icon
                    && let Some(img) = s.community_icons.get(ic)
                    && img.size().is_some()
                {
                    let px = img.pixels();
                    icon_box = icon_box.child(
                        el().absolute(0.0, 0.0)
                            .size(58.0, 58.0)
                            .pixels_fit(px, rune::SurfaceFit::Fill),
                    );
                }
                strip = strip.child(
                    icon_box
                        .key(format!("more.community.icon.{}", p.id))
                        .role("button")
                        .label(format!("Open {}", p.name))
                        .focusable(true)
                        .press_scale(0.94)
                        .on_press(move |s: &mut AppState| {
                            s.community_selected_id = Some(pid.clone());
                        }),
                );
            }
            inner = inner.child(strip);
        }
        inner
    } else {
        row()
            .key("more.community.card")
            .role("button")
            .label("Community projects")
            .focusable(true)
            .w_full()
            .px(16.0)
            .py(14.0)
            .gap(14.0)
            .center_y()
            .radius(28.0)
            .fill(sc.card)
            .press_scale(0.98)
            .on_press(|s: &mut AppState| s.push(SubScreen::Community))
            .child(expressive_badge(
                BadgeShape::Cookie9,
                52.0,
                sc.primary_container,
                lucide(Icon::Plus, 22.0, sc.on_primary_container),
            ))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text("Be the first")
                            .sp(ty::TITLE_MEDIUM_EMPH)
                            .color(sc.on_surface),
                    )
                    .child(
                        text("Made by VIT-AP students")
                            .sp(ty::BODY_SMALL)
                            .color(sc.on_surface_variant),
                    ),
            )
            .child(lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant))
    };

    col()
        .key("more.community")
        .w_full()
        .gap(6.0)
        .child(header)
        .child(card)
}

/// `WrappedCard.kt`: full 168dp story card until opened, then compact 60dp "seen" pill.
fn wrapped_card(w: &vtop_analytics::wrapped::WrappedReport, seen: bool, sc: Scheme) -> El {
    if seen {
        return row()
            .key("more-wrapped-card")
            .role("button")
            .label(format!("{} wrapped", w.semester_name))
            .focusable(true)
            .w_full()
            .h(60.0)
            .pl(10.0)
            .pr(18.0)
            .gap(12.0)
            .center_y()
            .radius(30.0)
            .clip_rounded(30.0)
            .fill(sc.accent.subtle)
            .press_scale(0.98)
            .motion(springs::default_spatial())
            .on_press(|s: &mut AppState| s.push(SubScreen::Wrapped))
            .child(
                expressive_badge(BadgeShape::Cookie9, 110.0, sc.accent.base.alpha(0.12), el())
                    .absolute(sc.content_w - 86.0, -24.0),
            )
            .child(expressive_badge(
                BadgeShape::Cookie9,
                40.0,
                sc.accent.base,
                el(),
            ))
            .child(
                text(format!("{} wrapped", w.semester_name))
                    .sp(ty::TITLE_MEDIUM_EMPH)
                    .color(sc.on_surface)
                    .truncate()
                    .grow(1.0)
                    .shrink(),
            )
            .child(lucide(Icon::ChevronRight, 18.0, sc.accent.on_subtle));
    }

    let dates = format!("{} – {}", d_mmm(w.first_day), d_mmm(w.last_day));
    let width = sc.content_w;
    el().key("more-wrapped-card")
        .role("button")
        .label(format!("Your {}, wrapped", w.semester_name))
        .focusable(true)
        .w_full()
        .min_h(168.0)
        .radius(28.0)
        .clip_rounded(28.0)
        .fill(sc.accent.subtle)
        .press_scale(0.98)
        .motion(springs::default_spatial())
        .on_press(|s: &mut AppState| s.push(SubScreen::Wrapped))
        .child(
            expressive_badge(BadgeShape::Cookie9, 170.0, sc.accent.base, el())
                .absolute(width - 170.0 + 38.0, 38.0),
        )
        .child(
            expressive_badge(BadgeShape::Sunny, 70.0, sc.success.base, el())
                .absolute(width - 70.0 - 90.0, 16.0),
        )
        .child(
            el().size(84.0, 32.0)
                .radius(16.0)
                .fill(sc.warning.base)
                .rotate(-16.0_f32.to_radians())
                .absolute(width - 84.0 - 30.0, 122.0),
        )
        .child(
            col()
                .pl(20.0)
                .pt(22.0)
                .pb(18.0)
                .w(190.0_f32.min(width * 0.54))
                .min_h(168.0)
                .gap(8.0)
                .justify_between()
                .child(
                    text(format!("Your {}, wrapped", w.semester_name))
                        .sp(ty::HEADLINE_SMALL_EMPH)
                        .color(sc.on_surface)
                        .wrap(),
                )
                .child(
                    text(format!("{dates} · tap to see"))
                        .sp(ty::LABEL_LARGE)
                        .color(sc.accent.on_subtle)
                        .pt(12.0)
                        .wrap(),
                ),
        )
}

fn tile_section(
    sc: Scheme,
    key: &'static str,
    title: &'static str,
    badge: BadgeShape,
    rows: &[&[TileItem]],
) -> El {
    let mut grid = col().w_full().gap(2.0).radius(28.0).clip_rounded(28.0);
    for (r_idx, chunk) in rows.iter().enumerate() {
        let mut r = row().key(format!("{key}-r-{r_idx}")).w_full().gap(2.0);
        for item in *chunk {
            let target = item.target;
            let pin_id = item.id;
            let pin_label = item.label;
            r = r.child(
                col()
                    .key(format!("more.tile.{}", item.id))
                    .role("button")
                    .label(item.label)
                    .focusable(true)
                    .grow(1.0)
                    .shrink()
                    .pt(18.0)
                    .pb(14.0)
                    .px(4.0)
                    .center()
                    .gap(10.0)
                    .radius(4.0)
                    .fill(sc.card)
                    .press_scale(0.97)
                    .motion(springs::default_spatial())
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| match target {
                        TileTarget::Sub(sub) => s.push(sub),
                    })
                    .on_long_press(move |s: &mut AppState, _p, tx: &mut Tx| {
                        let before = s.settings.nav_tabs.clone();
                        let next = vmate_domain::pages::nav_tabs::nav_tabs_add(
                            before.clone(),
                            pin_id.to_string(),
                        );
                        if next == before {
                            if s.settings.haptics {
                                tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Error));
                            }
                            s.show_toast(
                                "The bar is full",
                                Some("Remove a tab in Settings → Tabs in the bar first".into()),
                                ToastKind::Warning,
                            );
                        } else {
                            if s.settings.haptics {
                                tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Success));
                            }
                            s.set_setting(
                                vmate_domain::policy::settings_rows::SettingChange::NavTabs {
                                    ids: next,
                                },
                            );
                            s.show_toast_with_action(
                                format!("Pinned {pin_label}"),
                                Some("Long-press the bottom bar to reorder tabs".into()),
                                ToastKind::Success,
                                Some(("Undo".into(), ToastAction::UndoPinTabs(before))),
                            );
                        }
                    })
                    .child(expressive_badge(
                        badge,
                        54.0,
                        sc.secondary_container,
                        lucide(item.icon, 24.0, sc.on_secondary_container),
                    ))
                    .child(
                        text(item.label)
                            .sp(ty::LABEL_LARGE)
                            .color(sc.on_surface)
                            .align(Align::Center)
                            .truncate(),
                    ),
            );
        }
        grid = grid.child(r);
    }
    col()
        .key(key)
        .w_full()
        .gap(8.0)
        .child(text(title).sp(ty::TITLE_SMALL).color(sc.primary).ml(16.0))
        .child(grid)
}

pub fn sub_screen(screen: SubScreen, s: &AppState, sc: Scheme) -> El {
    match screen {
        SubScreen::Timetable => crate::screens::timetable::view(s, sc),
        SubScreen::Attendance => crate::screens::attendance::view(s, sc),
        SubScreen::Exams => crate::screens::exams::view(s, sc),
        SubScreen::Marks => crate::screens::marks::view(s, sc),
        SubScreen::Grades => crate::screens::grades::view(s, sc),
        SubScreen::Calendar => calendar_view(s, sc),
        SubScreen::CoursePage => crate::screens::coursepage::view(s, sc),
        SubScreen::CourseView => crate::screens::coursepage::course_view(s, sc),
        SubScreen::Outing => crate::screens::campus::outing(s, sc),
        SubScreen::OutingPass => crate::screens::campus::outing(s, sc),
        SubScreen::Biometric => crate::screens::campus::biometric(s, sc),
        SubScreen::Mess => crate::screens::campus::mess(s, sc),
        SubScreen::Docs | SubScreen::DocDetail => crate::screens::campus::docs(s, sc),
        SubScreen::Changes => crate::screens::changes::view(s, sc),
        SubScreen::Profile => profile_view(s, sc),
        SubScreen::Community => crate::screens::campus::community(s, sc),
        SubScreen::Settings(page) => crate::screens::settings::view(s, page, sc),
        SubScreen::Tabs => crate::screens::settings::tabs_view(s, sc),
        SubScreen::ThemeStudio => crate::screens::settings::theme_studio_view(s, sc),
        SubScreen::AttendanceGuide => crate::screens::settings::attendance_guide_view(s, sc),
        SubScreen::Account => crate::screens::account::account_view(s, sc),
        SubScreen::ConnectedApps => crate::screens::account::connected_apps_view(s, sc),
        SubScreen::Connection => crate::screens::account::connection_view(s, sc),
        SubScreen::Feedback => crate::screens::account::feedback_view(s, sc),
        SubScreen::VitianBackup => crate::screens::account::vitian_backup_view(s, sc),
        SubScreen::VtopWeb => crate::screens::account::vtop_view(s, sc),
        SubScreen::Updates => crate::screens::account::updates_view(s, sc),
        SubScreen::Inspector => crate::screens::developer::inspector_view(s, sc),
        SubScreen::InspectorFlow => crate::screens::developer::flow_view(s, sc),
        SubScreen::SyncHistory => crate::screens::developer::sync_history_view(s, sc),
        SubScreen::Activity => crate::screens::developer::activity_view(s, sc),
        SubScreen::Server => crate::screens::developer::server_view(s, sc),
        SubScreen::Wrapped => crate::screens::wrapped::view(s, sc),
    }
}

// ---------------------------------------------------------------------------------------------
// Calendar (`features/calendar/`: CalendarScreen, Outlook, MonthCard, MonthGrid, DayLine, Legend, MonthEvents)

fn month_name_of(ym: &str) -> (&'static str, &str) {
    let mut parts = ym.split('-');
    let year = parts.next().unwrap_or("");
    let m: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let name = MONTHS.get(m.saturating_sub(1)).copied().unwrap_or("Month");
    (name, year)
}

fn mark_tone(mark: CalendarMark, sc: Scheme) -> Option<Tone> {
    match mark {
        CalendarMark::Exam => Some(sc.danger),
        CalendarMark::LabFat => Some(sc.warning),
        CalendarMark::Holiday => Some(sc.success),
        CalendarMark::Special => Some(sc.accent),
        CalendarMark::NoClasses => Some(sc.neutral),
        CalendarMark::Classes => None,
    }
}

fn mark_label(mark: CalendarMark) -> &'static str {
    match mark {
        CalendarMark::Exam => "Exam",
        CalendarMark::LabFat => "Lab FAT",
        CalendarMark::Holiday => "Holiday",
        CalendarMark::Special => "Event",
        CalendarMark::NoClasses => "No classes",
        CalendarMark::Classes => "Classes",
    }
}

fn is_hollow(mark: CalendarMark) -> bool {
    mark == CalendarMark::NoClasses
}

fn band_mark(day: &CalendarDay) -> Option<CalendarMark> {
    day.mark.filter(|m| *m != CalendarMark::Classes)
}

fn away_label(day: i32, today: i32) -> String {
    match day - today {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        -1 => "1 day ago".to_string(),
        d if d > 0 => format!("In {d} days"),
        d => format!("{} days ago", -d),
    }
}

fn eee_d(day: i32) -> String {
    let (_, _, d) = civil(day);
    format!("{} {d}", &WEEKDAYS[weekday(day)][..3])
}

fn calendar_view(s: &AppState, sc: Scheme) -> El {
    let mut root = col().key("calendar-screen").w_full().gap(14.0);
    if s.settings.semester_picker {
        root = root.child(semester_dropdown(
            s,
            crate::state::SemesterTarget::Calendar,
            sc,
        ));
    }

    if s.calendar.is_none() {
        if s.page_loading.contains("calendar") || s.syncing {
            return root
                .child(skeleton_box(sc, 0.0, 96.0, 26.0))
                .child(skeleton_box(sc, 0.0, 340.0, 24.0))
                .child(skeleton_list(sc, 3));
        }
        if let Some(err) = s.page_error.get("calendar") {
            return root.child(problem_view(
                sc,
                "cal-error",
                "Couldn't load calendar",
                err.clone(),
                |s| s.refresh_current_page(),
            ));
        }
        return root.child(empty_state(
            sc,
            "cal-empty",
            Icon::CalendarX,
            "No calendar yet",
            "VTOP hasn't published this semester's calendar. Pull down to check again.",
        ));
    }

    if let Some(err) = s.page_error.get("calendar") {
        root = root.child(problem_banner(sc, err.clone(), |s| {
            s.refresh_current_page()
        }));
    }

    let Some(cal) = s.calendar.as_ref().filter(|c| !c.months.is_empty()) else {
        return root.child(empty_state(
            sc,
            "cal-empty",
            Icon::CalendarX,
            "No calendar yet",
            "VTOP hasn't published this semester's calendar. Pull down to check again.",
        ));
    };

    let today = s.today;

    // 1. Outlook summary card (`Outlook.kt`, gated by `calculated_insights`)
    if s.settings.calculated_insights {
        let left_tile = col()
            .key("cal.days_left")
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .px(16.0)
            .py(16.0)
            .gap(6.0)
            .radius(4.0)
            .fill(sc.accent.subtle)
            .child(if cal.days_left == 0 {
                text("No class days left")
                    .sp(ty::TITLE_LARGE_EMPH)
                    .color(sc.on_surface)
                    .wrap()
            } else {
                col()
                    .gap(6.0)
                    .child(
                        text(format!("{}", cal.days_left))
                            .sp(ty::nums(ty::DISPLAY_LARGE_EMPH))
                            .color(sc.on_surface),
                    )
                    .child(
                        text(if cal.days_left == 1 {
                            "class day left"
                        } else {
                            "class days left"
                        })
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.accent.on_subtle.alpha(0.8)),
                    )
            });

        let mut outlook = row()
            .key("calendar.outlook")
            .w_full()
            .gap(3.0)
            .radius(28.0)
            .clip_rounded(28.0)
            .child(left_tile);

        if let Some(h) = &cal.next_holiday {
            let mut hol = col()
                .key("cal.next_holiday")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .px(16.0)
                .py(16.0)
                .gap(4.0)
                .radius(4.0)
                .fill(sc.success.subtle)
                .child(
                    text("Next holiday")
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.success.on_subtle.alpha(0.8)),
                )
                .child(
                    text(eee_d_mmm(h.day))
                        .sp(ty::nums(ty::TITLE_LARGE_EMPH))
                        .color(sc.on_surface)
                        .truncate(),
                );
            if h.named && !h.title.trim().is_empty() {
                hol = hol.child(
                    text(h.title.clone())
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.success.on_subtle)
                        .truncate(),
                );
            }
            outlook = outlook.child(hol);
        }

        root = root.child(outlook);
    }

    // 2. MonthCard: header with Prev/Next, 7-column MonthGrid, the selected day's DayLine, Legend
    let m_idx = s.cal_month.min(cal.months.len() - 1);
    let month = &cal.months[m_idx];
    let (m_name, m_year) = month_name_of(&month.month);
    let can_prev = m_idx > 0;
    let can_next = m_idx + 1 < cal.months.len();

    let nav_btn = |key: &'static str, icon: Icon, enabled: bool| {
        el().key(key)
            .role("button")
            .label(if icon == Icon::ChevronLeft {
                "Previous month"
            } else {
                "Next month"
            })
            .focusable(enabled)
            .size(40.0, 40.0)
            .radius(20.0)
            // `IconAction(Tonal)`: secondary container; M3's disabled look when there's no month.
            .fill(if enabled {
                sc.secondary_container
            } else {
                sc.on_surface.alpha(0.1)
            })
            .center()
            .press_scale(0.92)
            .child(lucide(
                icon,
                20.0,
                if enabled {
                    sc.on_secondary_container
                } else {
                    sc.on_surface.alpha(0.38)
                },
            ))
    };
    let prev_btn = if can_prev {
        nav_btn("cal.prev", Icon::ChevronLeft, true).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.cal_dir = NavDir::Back;
                s.cal_selected_day = None;
                s.cal_month = m_idx.saturating_sub(1);
            },
        )
    } else {
        nav_btn("cal.prev", Icon::ChevronLeft, false)
    };
    let next_btn = if can_next {
        nav_btn("cal.next", Icon::ChevronRight, true).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.cal_dir = NavDir::Forward;
                s.cal_selected_day = None;
                s.cal_month = m_idx + 1;
            },
        )
    } else {
        nav_btn("cal.next", Icon::ChevronRight, false)
    };

    let header_actions = row().gap(3.0).center_y().child(prev_btn).child(next_btn);

    let month_tr = match s.cal_dir {
        NavDir::Forward => Transition::push(Edge::Trailing),
        NavDir::Back => Transition::push(Edge::Leading),
    };

    // 7-column WeekdayHeader + animated MonthGrid (`MonthGrid.kt`)
    let mut dow = row().w_full();
    for d in ["S", "M", "T", "W", "T", "F", "S"] {
        dow = dow.child(
            el().grow(1.0).shrink().center().child(
                text(d)
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.on_surface_variant),
            ),
        );
    }

    let month_count = cal.months.len();
    let mut weeks_col = col()
        .key(format!("calendar.month.{}", month.month))
        .w_full()
        .transition(month_tr)
        .motion(springs::default_spatial())
        .claims_drag_axis(true)
        .on_drag(move |s: &mut AppState, d, tx| {
            if d.phase == rune::Phase::Up
                && !d.cancelled()
                && d.dx.abs() > 48.0
                && d.dx.abs() > d.dy.abs() * 1.4
            {
                if d.dx < 0.0 && s.cal_month + 1 < month_count {
                    s.cal_dir = NavDir::Forward;
                    s.cal_month += 1;
                    s.cal_selected_day = None;
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                } else if d.dx > 0.0 && s.cal_month > 0 {
                    s.cal_dir = NavDir::Back;
                    s.cal_month -= 1;
                    s.cal_selected_day = None;
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                }
            }
        });

    let lead = month
        .days
        .first()
        .map(|d| (weekday(d.day) + 1) % 7)
        .unwrap_or(0);
    let total_cells = (lead + month.days.len()).div_ceil(7) * 7;
    for week in 0..(total_cells / 7) {
        let mut wrow = row().w_full().h(46.0).center_y();
        for col_i in 0..7 {
            let slot = week * 7 + col_i;
            if slot < lead || slot - lead >= month.days.len() {
                wrow = wrow.child(el().grow(1.0).shrink().h(46.0));
                continue;
            }
            let day_idx = slot - lead;
            let cd = &month.days[day_idx];
            let (_, _, dn) = civil(cd.day);
            let is_today = cd.day == today;
            let is_selected = s.cal_selected_day == Some(cd.day);
            let past = cd.day < today;
            let past_alpha = if past { 0.55 } else { 1.0 };
            let mark = band_mark(cd);
            let tone = mark.and_then(|m| mark_tone(m, sc));
            let hollow = mark.is_some_and(is_hollow);
            let filled = tone.is_some() && !hollow;
            let off = matches!(
                cd.mark,
                Some(CalendarMark::Holiday | CalendarMark::NoClasses)
            );

            let same_run = |other_idx: Option<usize>| -> bool {
                mark.is_some()
                    && other_idx
                        .and_then(|j| month.days.get(j))
                        .is_some_and(|o| band_mark(o) == mark)
            };
            let conn_left = col_i > 0 && same_run(day_idx.checked_sub(1));
            let conn_right = col_i < 6 && same_run(Some(day_idx + 1));

            let l_r = if conn_left { 0.0 } else { 20.0 };
            let r_r = if conn_right { 0.0 } else { 20.0 };

            let base_ink = if is_today {
                sc.on_primary
            } else if let Some(t) = tone
                && filled
            {
                t.on_subtle
            } else if off || past {
                sc.on_surface_variant
            } else {
                sc.on_surface
            };
            let ink = if tone.is_some() && past && !is_today {
                base_ink.alpha(past_alpha)
            } else {
                base_ink
            };

            let mut day_box = if is_today {
                expressive_badge(
                    BadgeShape::Cookie9,
                    36.0,
                    sc.primary,
                    text(format!("{dn}"))
                        .sp(ty::nums(ty::LABEL_LARGE_EMPH))
                        .color(sc.on_primary),
                )
            } else {
                el().size(36.0, 36.0).center().child(
                    text(format!("{dn}"))
                        .sp(ty::nums(ty::BODY_MEDIUM))
                        .color(ink),
                )
            };
            if is_selected {
                day_box = day_box.radius(12.0).border(2.0, sc.accent.base);
            }

            let tap_day = cd.day;
            let a11y = if cd.title.trim().is_empty() {
                eee_d_mmm(cd.day)
            } else {
                format!("{}, {}", eee_d_mmm(cd.day), cd.title)
            };

            let mut band_el = el()
                .key(format!("calendar.day.{}", cd.date))
                .role("button")
                .label(a11y)
                .checked(is_selected)
                .focusable(true)
                .grow(1.0)
                .shrink()
                .h(40.0)
                .corners([l_r, r_r, r_r, l_r])
                .center()
                .press_scale(0.92)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.cal_selected_day = if s.cal_selected_day == Some(tap_day) {
                        None
                    } else {
                        Some(tap_day)
                    };
                })
                .child(day_box);

            if let Some(t) = tone {
                if filled {
                    band_el = band_el.fill(t.subtle.alpha(past_alpha));
                } else {
                    band_el = band_el.border_sides(
                        [
                            1.5,
                            if conn_right { 0.0 } else { 1.5 },
                            1.5,
                            if conn_left { 0.0 } else { 1.5 },
                        ],
                        t.base.alpha(past_alpha),
                    );
                }
            }

            wrow = wrow.child(band_el);
        }
        weeks_col = weeks_col.child(wrow);
    }

    let grid = col()
        .w_full()
        .mt(12.0)
        .child(dow)
        .child(el().w_full().clip_rounded(0.0).child(weeks_col));

    // Inline expandable DayLine card (`DayLine.kt`) for the selected day in this month.
    let selected_day_line = s
        .cal_selected_day
        .and_then(|sel| month.days.iter().find(|d| d.day == sel))
        .map(|day| calendar_day_line(day, today, sc));

    // Legend (`Legend.kt`: Holiday, Exam, Lab FAT, No classes, Event)
    let legend_chip = |mark: CalendarMark| {
        let tone = mark_tone(mark, sc).unwrap_or(sc.neutral);
        let hollow = is_hollow(mark);
        let mut r = row()
            .px(10.0)
            .py(4.0)
            .gap(5.0)
            .radius(999.0)
            .fill(if hollow {
                Color::TRANSPARENT
            } else {
                tone.subtle
            })
            .center_y()
            .child(if hollow {
                el().size(7.0, 7.0).radius(3.5).border(1.5, tone.base)
            } else {
                el().size(7.0, 7.0).radius(3.5).fill(tone.base)
            })
            .child(
                text(mark_label(mark))
                    .sp(ty::LABEL_MEDIUM)
                    .color(tone.on_subtle),
            );
        if hollow {
            r = r.border(1.0, tone.base);
        }
        r
    };
    // `FlowRow`, centred, 12dp between chips and 4dp between lines (as 6dp / 2dp margins).
    let mut legend = row().w_full().flex_wrap().center().mt(12.0);
    for mark in [
        CalendarMark::Holiday,
        CalendarMark::Exam,
        CalendarMark::LabFat,
        CalendarMark::NoClasses,
        CalendarMark::Special,
    ] {
        legend = legend.child(legend_chip(mark).mx(6.0).my(2.0));
    }

    let year_style = rune::tok::TextStyle {
        weight: 400.0,
        ..ty::nums(ty::HEADLINE_SMALL_EMPH)
    };
    let title_el = row()
        .key(format!("calendar.title.{}", month.month))
        .gap(6.0)
        .center_y()
        .transition(month_tr)
        .motion(springs::fast_spatial())
        .child(
            text(m_name)
                .sp(ty::HEADLINE_SMALL_EMPH)
                .color(sc.on_surface),
        )
        .child(
            text(m_year.to_string())
                .sp(year_style)
                .color(sc.on_surface_variant),
        );
    // `MonthCard`: 8dp padding (12dp at the bottom), the title row 4dp further in.
    let mut month_card = section_card(sc, "cal-month-grid")
        .padding(8.0)
        .pb(12.0)
        .motion(springs::default_spatial())
        .child(
            row()
                .w_full()
                .pl(4.0)
                .justify_between()
                .center_y()
                .child(
                    el().grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .clip_rounded(0.0)
                        .child(title_el),
                )
                .child(header_actions),
        )
        .child(grid);
    if let Some(day_line) = selected_day_line {
        month_card = month_card.child(day_line.mt(8.0));
    }
    month_card = month_card.child(legend);

    // Kotlin's list has no item spacing: `Outlook` pads 8dp below itself, then the card.
    root = root.child(month_card.mt(-6.0));

    // 3. Visible month's events (`MonthEvents.kt`: month name only, no count)
    // `SectionHeader`: 16dp above, 10dp below, type.lg (20sp, 1.75 line height) bold.
    root = root.child(
        row()
            .w_full()
            .px(2.0)
            .mt(16.0 - 14.0)
            .mb(10.0 - 14.0)
            .child(
                text(m_name)
                    .sp(ty::SECTION_LG)
                    .color(sc.on_surface)
                    .truncate(),
            ),
    );

    if month.events.is_empty() {
        root = root.child(
            el().key("calendar.events.empty")
                .w_full()
                .py(20.0)
                .center()
                .child(
                    text("Regular classes all month.")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .align(Align::Center),
                ),
        );
    } else {
        let first_of_month = month.days.first().map(|d| d.day).unwrap_or(i32::MIN);
        let next_idx = month.events.iter().position(|ev| ev.last >= today);
        let mut events_col = col()
            .key(format!("cal-m-{}", month.month))
            .w_full()
            .gap(3.0)
            .radius(26.0)
            .clip_rounded(26.0);
        let count = month.events.len();
        for (i, ev) in month.events.iter().enumerate() {
            events_col = events_col.child(calendar_event_row(
                ev,
                ev.first < first_of_month,
                ev.last < today,
                (next_idx == Some(i)).then_some(today),
                segmented_corners(i, count, 26.0, 4.0),
                sc,
            ));
        }
        root = root.child(events_col);
    }

    let updated = s
        .page_updated_ms
        .get("calendar")
        .copied()
        .or_else(|| (cal.updated_at > 0).then_some(cal.updated_at * 1000));
    root.child(updated_footer(sc, updated, s.now_ms))
}

fn calendar_day_line(day: &CalendarDay, today: i32, sc: Scheme) -> El {
    let tone = day.mark.and_then(|m| mark_tone(m, sc));
    let hollow = day.mark.is_some_and(is_hollow);
    let away = away_label(day.day, today);
    let desc = if day.label.trim().is_empty() {
        "Not on the calendar".to_string()
    } else {
        day.label.clone()
    };
    let chip_tone = Tone {
        subtle: sc.card,
        ..tone.unwrap_or(sc.neutral)
    };
    let mut line = row()
        .key(format!("calendar.selected.{}", day.date))
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(10.0)
        .center_y()
        .radius(16.0)
        .fill(tone.map(|t| t.subtle).unwrap_or(sc.surface_container_high))
        .transition(Transition::opacity())
        .motion(springs::default_spatial());
    if let Some(t) = tone {
        line = line.child(if hollow {
            el().size(8.0, 8.0).radius(4.0).border(1.5, t.base)
        } else {
            el().size(8.0, 8.0).radius(4.0).fill(t.base)
        });
    }
    line.child(
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(eee_d_mmm(day.day))
                    .sp(ty::nums(ty::LABEL_LARGE))
                    .color(sc.on_surface),
            )
            .child(
                text(desc)
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
            ),
    )
    .child(status_chip(away, chip_tone, false, sc.card).key("calendar.selected.away"))
}

fn calendar_event_row(
    ev: &CalendarEvent,
    starts_before: bool,
    past: bool,
    next_today: Option<i32>,
    corners: [f32; 4],
    sc: Scheme,
) -> El {
    let tone = mark_tone(ev.mark, sc).unwrap_or(sc.neutral);
    let days = ev.last - ev.first + 1;
    let is_range = ev.first != ev.last;
    let mixed = ev.parts.len() > 1;
    let same_month = ev.first_date.get(..7) == ev.last_date.get(..7);

    let subtitle = if is_range {
        let start_s = if same_month {
            eee_d(ev.first)
        } else {
            eee_d_mmm(ev.first)
        };
        let end_s = eee_d_mmm(ev.last);
        if mixed {
            format!("{start_s} – {end_s}")
        } else {
            format!("{start_s} – {end_s} · {days} days")
        }
    } else {
        String::new()
    };

    let (_, m1, d1) = civil(ev.first);
    let top_lbl = if starts_before {
        &MONTHS[m1 - 1][..3]
    } else {
        &WEEKDAYS[weekday(ev.first)][..3]
    };
    let date_tile = col()
        .size(48.0, 52.0)
        .radius(16.0)
        .fill(tone.subtle)
        .center()
        .child(text(top_lbl).sp(ty::LABEL_SMALL).color(tone.on_subtle))
        .child(
            text(format!("{d1}"))
                .sp(ty::TITLE_LARGE_EMPH)
                .color(tone.on_subtle),
        );

    let mut text_col = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(ev.title.clone())
            .sp(ty::TITLE_SMALL)
            .color(sc.on_surface)
            .wrap()
            .max_lines(2),
    );
    if !subtitle.is_empty() {
        text_col = text_col.child(
            text(subtitle)
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant),
        );
    }
    if let Some(t) = next_today {
        let in_days = ev.first - t;
        let next_txt = if in_days < 0 {
            "Now".to_string()
        } else if in_days == 0 {
            "Next · today".to_string()
        } else if in_days == 1 {
            "Next · in 1 day".to_string()
        } else {
            format!("Next · in {in_days} days")
        };
        text_col = text_col.child(
            row()
                .mt(4.0)
                .child(status_chip(next_txt, tone, true, sc.card)),
        );
    }

    let mut card = col()
        .key(format!("calendar.event.{}", ev.first_date))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .corners(corners)
        .fill(sc.card)
        .child(
            row()
                .w_full()
                .gap(14.0)
                .center_y()
                .child(date_tile)
                .child(text_col)
                .child(tone_badge(mark_label(ev.mark), tone)),
        );

    if mixed {
        let mut parts_col = col().w_full().pl(62.0).gap(4.0);
        for part in &ev.parts {
            parts_col = parts_col.child(calendar_part_line(part, sc));
        }
        card = card.child(parts_col);
    }

    if past { card.opacity(0.5) } else { card }
}

fn calendar_part_line(part: &CalendarEventPart, sc: Scheme) -> El {
    let tone = mark_tone(part.mark, sc).unwrap_or(sc.neutral);
    let hollow = is_hollow(part.mark);
    let days = if part.first == part.last {
        eee_d(part.first)
    } else {
        format!("{} – {}", eee_d(part.first), eee_d(part.last))
    };
    row()
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .radius(10.0)
        .fill(sc.surface_container_high)
        .child(if hollow {
            el().size(6.0, 6.0).radius(3.0).border(1.5, tone.base)
        } else {
            el().size(6.0, 6.0).radius(3.0).fill(tone.base)
        })
        .child(
            text(days)
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(sc.on_surface_variant)
                .w(96.0)
                .truncate(),
        )
        .child(
            text(part.title.clone())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface)
                .wrap()
                .max_lines(2)
                .grow(1.0)
                .shrink(),
        )
}

// ---------------------------------------------------------------------------------------------
// Profile & Mentor (`features/profile/`: ProfileScreen, ProfileTab, MentorTab, Rows)

fn contact_link(c: &Contact) -> (Icon, String) {
    let digits: String = c.value.chars().filter(|ch| ch.is_ascii_digit()).collect();
    match c.kind {
        ContactKind::Email => (Icon::Mail, format!("mailto:{}", c.value)),
        ContactKind::WhatsApp => {
            let wa = if digits.len() == 10 {
                format!("91{digits}")
            } else {
                digits
            };
            (Icon::MessageCircle, format!("https://wa.me/{wa}"))
        }
        ContactKind::Phone => (Icon::Phone, format!("tel:{digits}")),
    }
}

fn contact_row(key: String, c: &Contact, tone: Tone, corners: [f32; 4], sc: Scheme) -> El {
    let (icon, url) = contact_link(c);
    let val_copy = c.value.clone();
    let lbl_copy = format!("{} copied", c.label);
    let url_open = url;

    row()
        .key(key.clone())
        .w_full()
        // `InfoRow`: min 64dp, 16/4dp sides, 12dp vertical, 14dp gaps, 42dp icon, 44dp copy.
        .min_h(64.0)
        .pl(16.0)
        .pr(4.0)
        .py(12.0)
        .gap(14.0)
        .center_y()
        .corners(corners)
        .fill(sc.card)
        .child(
            row()
                .role("button")
                .label(format!("{}: {}", c.label, c.value))
                .focusable(true)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(14.0)
                .center_y()
                .press_scale(0.98)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.open_url(&url_open);
                })
                .child(
                    el().size(42.0, 42.0)
                        .radius(21.0)
                        .fill(tone.subtle)
                        .center()
                        .child(lucide(icon, 20.0, tone.base)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(c.value.clone())
                                .sp(ty::BODY_LARGE)
                                .color(sc.on_surface)
                                .truncate(),
                        )
                        .child(
                            text(c.label.clone())
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .truncate(),
                        ),
                ),
        )
        .child(
            el().key(format!("{key}.copy"))
                .role("button")
                .label(format!("Copy {}", c.label))
                .focusable(true)
                .size(44.0, 44.0)
                .radius(22.0)
                .center()
                .press_scale(0.90)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.copy_text(&val_copy, &lbl_copy);
                })
                .child(lucide(Icon::Copy, 18.0, sc.on_surface_variant)),
        )
}

fn mask_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 4 {
        value.to_string()
    } else {
        let mut out = "•".repeat(chars.len() - 4);
        for ch in &chars[chars.len() - 4..] {
            out.push(*ch);
        }
        out
    }
}

fn profile_field_row(
    key: String,
    f: &Field,
    revealed_secrets: &std::collections::HashSet<String>,
    sc: Scheme,
) -> El {
    let revealed = !f.secret || revealed_secrets.contains(&key);
    let shown = if revealed {
        f.value.clone()
    } else {
        mask_secret(&f.raw)
    };
    let raw_copy = f.raw.clone();
    let msg_copy = format!("{} copied", f.label);
    let stacked = shown.chars().count() > 22;

    let value_el = row()
        .gap(6.0)
        .center_y()
        .child(text(shown).sp(ty::BODY_MEDIUM).color(sc.on_surface).wrap())
        .child(if f.secret {
            lucide(
                if revealed { Icon::EyeOff } else { Icon::Eye },
                14.0,
                sc.on_surface_variant,
            )
        } else {
            el()
        });

    let base = if stacked {
        col()
            .key(key.clone())
            .role("button")
            .label(if f.secret {
                if revealed {
                    format!("Hide {}", f.label)
                } else {
                    format!("Show {}", f.label)
                }
            } else {
                format!("Copy {}", f.label)
            })
            .focusable(true)
            .w_full()
            .py(6.0)
            .gap(2.0)
            .press_scale(0.99)
            .child(
                text(f.label.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant),
            )
            .child(value_el)
    } else {
        row()
            .key(key.clone())
            .role("button")
            .label(if f.secret {
                if revealed {
                    format!("Hide {}", f.label)
                } else {
                    format!("Show {}", f.label)
                }
            } else {
                format!("Copy {}", f.label)
            })
            .focusable(true)
            .w_full()
            .py(6.0)
            .gap(12.0)
            .justify_between()
            .center_y()
            .press_scale(0.99)
            .child(
                text(f.label.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .grow(1.0)
                    .shrink(),
            )
            .child(value_el)
    };

    if f.secret {
        let secret_key = key;
        let raw_long = raw_copy;
        let msg_long = msg_copy;
        base.on_press(move |s: &mut AppState, tx: &mut Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            if !s.profile_revealed_secrets.remove(&secret_key) {
                s.profile_revealed_secrets.insert(secret_key.clone());
            }
        })
        .on_long_press(move |s: &mut AppState, _p, tx: &mut Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.copy_text(&raw_long, &msg_long);
        })
    } else {
        let raw_long = raw_copy.clone();
        let msg_long = msg_copy.clone();
        base.on_press(move |s: &mut AppState, tx: &mut Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.copy_text(&raw_copy, &msg_copy);
        })
        .on_long_press(move |s: &mut AppState, _p, tx: &mut Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.copy_text(&raw_long, &msg_long);
        })
    }
}

fn field_groups_el(
    prefix: &str,
    groups: &[FieldGroup],
    revealed_secrets: &std::collections::HashSet<String>,
    sc: Scheme,
) -> El {
    let mut c = col().w_full().gap(2.0);
    for (gi, g) in groups.iter().enumerate() {
        if !g.title.trim().is_empty() {
            c = c.child(
                text(g.title.clone())
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.accent.base)
                    .pt(if gi == 0 { 0.0 } else { 10.0 })
                    .pb(2.0),
            );
        }
        for (fi, f) in g.fields.iter().enumerate() {
            c = c.child(profile_field_row(
                format!("{prefix}.{gi}.{fi}"),
                f,
                revealed_secrets,
                sc,
            ));
        }
    }
    c
}

#[allow(clippy::too_many_arguments)]
fn profile_expandable(
    key: String,
    label: String,
    count: Option<i32>,
    header: bool,
    accent: Color,
    open: bool,
    corners: [f32; 4],
    on_toggle: impl Fn(&mut AppState) + 'static,
    body: El,
    sc: Scheme,
) -> El {
    let header_corners = if open {
        [corners[0], corners[1], 4.0, 4.0]
    } else {
        corners
    };
    let body_corners = [4.0, 4.0, corners[2], corners[3]];
    let mut head = row()
        .key(key.clone())
        .role("button")
        .label(label.clone())
        .checked(open)
        .focusable(true)
        .w_full()
        .min_h(if header { 56.0 } else { 48.0 })
        .px(16.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .corners(header_corners)
        .fill(sc.card)
        .press_scale(0.99)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            on_toggle(s);
        })
        .child(
            text(label)
                .sp(if header {
                    ty::TITLE_MEDIUM
                } else {
                    ty::LABEL_LARGE
                })
                .color(if header { sc.on_surface } else { accent })
                .grow(1.0)
                .shrink(),
        );
    if let Some(c) = count
        && !open
    {
        head = head.child(
            el().min_w(26.0)
                .px(8.0)
                .py(2.0)
                .radius(999.0)
                .fill(sc.surface_container_high)
                .center()
                .child(
                    text(format!("{c}"))
                        .sp(ty::nums(ty::LABEL_MEDIUM_SEMI))
                        .color(sc.on_surface),
                ),
        );
    }
    head = head.child(
        el().size(18.0, 18.0)
            .center()
            .rotate(if open { std::f32::consts::PI } else { 0.0 })
            .rotate_motion(springs::default_spatial())
            .child(lucide(
                Icon::ChevronDown,
                18.0,
                if header {
                    sc.on_surface_variant
                } else {
                    accent
                },
            )),
    );

    let mut wrap = col()
        .w_full()
        .gap(2.0)
        .motion(springs::default_spatial())
        .child(head);
    if open {
        wrap = wrap.child(
            col()
                .key(format!("{key}.body"))
                .w_full()
                .px(16.0)
                .py(12.0)
                .corners(body_corners)
                .fill(sc.card)
                .transition(Transition::opacity())
                .motion(springs::default_spatial())
                .child(body),
        );
    }
    wrap
}

fn parent_card(
    p: &Parent,
    idx: usize,
    more_open: bool,
    revealed_secrets: &std::collections::HashSet<String>,
    sc: Scheme,
) -> El {
    let mut rows: Vec<El> = Vec::new();
    let subtitle = [Some(p.relation.as_str()), p.occupation.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");

    let head = row()
        .key(format!("profile.parent.{idx}.head"))
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(14.0)
        .center_y()
        .fill(sc.card)
        .child(expressive_badge(
            BadgeShape::Clover4,
            48.0,
            sc.warning.subtle,
            text(p.initials.clone())
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.warning.on_subtle),
        ))
        .child({
            let mut info = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
                text(p.name.clone().unwrap_or_else(|| p.relation.clone()))
                    .sp(ty::TITLE_MEDIUM_EMPH)
                    .color(sc.on_surface)
                    .wrap(),
            );
            if !subtitle.is_empty() {
                info = info.child(
                    text(subtitle)
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .wrap(),
                );
            }
            info
        });
    rows.push(head);

    let total_rows = 1 + p.contacts.len() + usize::from(!p.more.is_empty());
    let mut seg = col()
        .key(format!("profile.parent.{idx}"))
        .w_full()
        .gap(2.0)
        .radius(24.0)
        .clip_rounded(24.0);

    let mut row_i = 0;
    for r in rows {
        seg = seg.child(r.corners(segmented_corners(row_i, total_rows, 24.0, 4.0)));
        row_i += 1;
    }
    for (ci, c) in p.contacts.iter().enumerate() {
        seg = seg.child(contact_row(
            format!("profile.parent.{idx}.c.{ci}"),
            c,
            sc.accent,
            segmented_corners(row_i, total_rows, 24.0, 4.0),
            sc,
        ));
        row_i += 1;
    }
    if !p.more.is_empty() {
        let mut more_fields = col().w_full().gap(2.0);
        for (fi, f) in p.more.iter().enumerate() {
            more_fields = more_fields.child(profile_field_row(
                format!("profile.parent.{idx}.f.{fi}"),
                f,
                revealed_secrets,
                sc,
            ));
        }
        let sec_key = format!("profile.parent.{idx}.more");
        let sec_key_toggle = sec_key.clone();
        seg = seg.child(profile_expandable(
            sec_key,
            "More".into(),
            None,
            false,
            sc.accent.base,
            more_open,
            segmented_corners(row_i, total_rows, 24.0, 4.0),
            move |s| {
                if !s.profile_open_sections.remove(&sec_key_toggle) {
                    s.profile_open_sections.insert(sec_key_toggle.clone());
                }
            },
            more_fields,
            sc,
        ));
    }
    seg
}

fn profile_view(s: &AppState, sc: Scheme) -> El {
    let mut root = col()
        .key("profile-screen")
        .w_full()
        .gap(14.0)
        .claims_drag_axis(true)
        .on_drag(|s: &mut AppState, d, tx| {
            if d.phase == rune::Phase::Up
                && !d.cancelled()
                && d.dx.abs() > 48.0
                && d.dx.abs() > d.dy.abs() * 1.4
            {
                let next = if d.dx < 0.0 { 1 } else { 0 };
                if next != s.profile_tab {
                    s.profile_tab = next;
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                }
            }
        });

    if s.profile.is_none() {
        if s.page_loading.contains("profile") || s.syncing {
            return root.child(skeleton_list(sc, 4));
        }
        if let Some(err) = s.page_error.get("profile") {
            return root.child(problem_view(
                sc,
                "prof-error",
                "Couldn't load profile",
                err.clone(),
                |s| s.refresh_current_page(),
            ));
        }
        return root.child(empty_state(
            sc,
            "prof-empty",
            Icon::CircleUser,
            "No profile yet",
            "Your student profile and mentor details show up here.",
        ));
    }

    if let Some(err) = s.page_error.get("profile") {
        root = root.child(problem_banner(sc, err.clone(), |s| {
            s.refresh_current_page()
        }));
    }

    let Some(pr) = s
        .profile
        .as_ref()
        .filter(|p| !p.name.trim().is_empty() || !p.registration_number.trim().is_empty())
    else {
        return root.child(empty_state(
            sc,
            "prof-empty",
            Icon::CircleUser,
            "No profile yet",
            "Your student profile and mentor details show up here.",
        ));
    };

    let updated = s
        .page_updated_ms
        .get("profile")
        .copied()
        .or_else(|| (pr.updated_at > 0).then_some(pr.updated_at * 1000));

    let msg_count = pr
        .mentor
        .as_ref()
        .map(|m| m.messages.len() as i32)
        .filter(|&n| n > 0);
    let tabs = connected_choice(
        sc,
        "profile.tab",
        sc.content_w,
        vec![
            Choice::new("profile", "Profile", Some(Icon::CircleUser)),
            Choice {
                key: "mentor".into(),
                label: "Mentor".into(),
                icon: Some(Icon::Users),
                badge: msg_count,
            },
        ],
        s.profile_tab,
        false,
        |s: &mut AppState, i| s.profile_tab = i,
    );
    // The 40dp buttons sit in 48dp touch targets; Kotlin's pager starts 20dp under the tabs.
    root = root.child(tabs.mt(4.0).mb(2.0));

    // Mentor Tab (`MentorTab.kt`)
    if s.profile_tab == 1 {
        let messages = pr
            .mentor
            .as_ref()
            .map(|m| m.messages.as_slice())
            .unwrap_or(&[]);
        if !messages.is_empty() {
            root = root.child(section_header(
                sc,
                format!("Messages · {}", messages.len()),
                None,
            ));
            for (i, msg) in messages.iter().enumerate() {
                let body_copy = msg.body.clone();
                let mut bubble = col()
                    .key(format!("profile.message.{i}"))
                    .role("button")
                    .label("Copy mentor message")
                    .focusable(true)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .px(16.0)
                    .py(14.0)
                    .gap(8.0)
                    .corners([26.0, 26.0, 26.0, 8.0])
                    .fill(sc.card)
                    .press_scale(0.98)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.copy_text(&body_copy, "Message copied");
                    })
                    .child(
                        text(msg.body.clone())
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface)
                            .wrap(),
                    );
                if !msg.meta.is_empty() {
                    let mut meta_col = col().gap(2.0);
                    for line in &msg.meta {
                        meta_col = meta_col.child(
                            text(line.clone())
                                .sp(ty::LABEL_MEDIUM)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        );
                    }
                    bubble = bubble.child(meta_col);
                }
                root = root.child(row().w_full().pr(20.0).child(bubble));
            }
        }

        if let Some(m) = &pr.mentor
            && let Some(name) = &m.name
        {
            if !messages.is_empty() {
                root = root.child(section_header(sc, "Mentor", None));
            }
            let total_rows = 1 + m.contacts.len() + usize::from(!m.more.is_empty());
            let mut mentor_card = col()
                .key("profile.mentor.card")
                .w_full()
                .gap(2.0)
                .radius(26.0)
                .clip_rounded(26.0);

            let mut head_info = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
                text(name.clone())
                    .sp(ty::TITLE_LARGE_EMPH)
                    .color(sc.on_surface)
                    .wrap(),
            );
            for line in &m.lines {
                if !line.trim().is_empty() {
                    head_info = head_info.child(
                        text(line.clone())
                            .sp(ty::BODY_SMALL)
                            .color(sc.lab.on_subtle)
                            .wrap(),
                    );
                }
            }

            let mut top_seg = col()
                .key("prof-mentor-hero")
                .w_full()
                .padding(18.0)
                .gap(12.0)
                .corners(segmented_corners(0, total_rows, 26.0, 4.0))
                .fill(sc.lab.subtle)
                .child(
                    row()
                        .w_full()
                        .gap(16.0)
                        .center_y()
                        .child(expressive_badge(
                            BadgeShape::Sunny,
                            76.0,
                            sc.lab.base,
                            text(m.initials.clone())
                                .sp(ty::TITLE_LARGE_EMPH)
                                .color(sc.background),
                        ))
                        .child(head_info),
                );

            if let Some(cabin) = &m.cabin {
                let cabin_copy = cabin.clone();
                top_seg = top_seg.child(
                    row().child(
                        row()
                            .key("mentor-cabin")
                            .role("button")
                            .label(format!("Copy Cabin {cabin}"))
                            .focusable(true)
                            .h(34.0)
                            .px(13.0)
                            .gap(7.0)
                            .center_y()
                            .radius(999.0)
                            .fill(sc.lab.base)
                            .press_scale(0.95)
                            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                                if sc.haptics {
                                    tx.haptic(Haptic::Selection);
                                }
                                s.copy_text(&cabin_copy, "Cabin copied");
                            })
                            .child(lucide(Icon::MapPin, 15.0, sc.background))
                            .child(
                                text(format!("Cabin {cabin}"))
                                    .sp(ty::LABEL_LARGE_EMPH)
                                    .color(sc.background),
                            )
                            .child(lucide(Icon::Copy, 12.0, sc.background)),
                    ),
                );
            }
            mentor_card = mentor_card.child(top_seg);

            let mut row_i = 1;
            for (ci, c) in m.contacts.iter().enumerate() {
                mentor_card = mentor_card.child(contact_row(
                    format!("mentor-c-{ci}"),
                    c,
                    sc.lab,
                    segmented_corners(row_i, total_rows, 26.0, 4.0),
                    sc,
                ));
                row_i += 1;
            }
            if !m.more.is_empty() {
                let mut more_fields = col().w_full().gap(2.0);
                for (fi, f) in m.more.iter().enumerate() {
                    more_fields = more_fields.child(profile_field_row(
                        format!("profile.mentor.f.{fi}"),
                        f,
                        &s.profile_revealed_secrets,
                        sc,
                    ));
                }
                mentor_card = mentor_card.child(profile_expandable(
                    "profile.mentor.more".into(),
                    "More".into(),
                    None,
                    false,
                    sc.lab.base,
                    s.profile_mentor_more_open,
                    segmented_corners(row_i, total_rows, 26.0, 4.0),
                    |s| s.profile_mentor_more_open = !s.profile_mentor_more_open,
                    more_fields,
                    sc,
                ));
            }
            root = root.child(mentor_card);
        } else {
            root = root.child(
                col()
                    .key("mentor-empty")
                    .w_full()
                    .px(16.0)
                    .py(26.0)
                    .gap(10.0)
                    .center()
                    .radius(26.0)
                    .fill(sc.card)
                    .child(expressive_badge(
                        BadgeShape::Cookie7,
                        56.0,
                        sc.surface_container_high,
                        svg_icon(USER_X_SVG, 24.0, sc.on_surface_variant),
                    ))
                    .child(
                        text("No mentor assigned")
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface_variant)
                            .align(Align::Center),
                    ),
            );
        }

        if messages.is_empty() && pr.mentor.is_some() {
            root = root.child(
                row()
                    .key("profile.mentor.no_messages")
                    .w_full()
                    .px(16.0)
                    .py(14.0)
                    .gap(14.0)
                    .center_y()
                    .radius(24.0)
                    .fill(sc.card)
                    .child(
                        el().size(42.0, 42.0)
                            .radius(21.0)
                            .fill(sc.surface_container_high)
                            .center()
                            .child(svg_icon(INBOX_SVG, 20.0, sc.on_surface_variant)),
                    )
                    .child(
                        text("No messages from your mentor")
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface_variant)
                            .wrap()
                            .grow(1.0)
                            .shrink(),
                    ),
            );
        }

        return root.child(updated_footer(sc, updated, s.now_ms));
    }

    // Profile Tab (`ProfileTab.kt`): 104dp avatar (active photo when decoded, else initials) + AvatarMenu
    let avatar_face = if let Some(img) = s.active_avatar_image() {
        el().size(104.0, 104.0)
            .radius(52.0)
            .clip_rounded(52.0)
            .fill(sc.primary_container)
            .center()
            .child(
                text(pr.initials.clone())
                    .sp(ty::DISPLAY_SMALL)
                    .color(sc.on_primary_container),
            )
            .child(
                el().key("profile.avatar.photo")
                    .absolute(0.0, 0.0)
                    .size(104.0, 104.0)
                    .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
            )
    } else {
        // `Avatar`: the initials sit on `ThemeBadge(Avatar)`, a circle; the Cookie9 `shape`
        // only clips a photo.
        el().size(104.0, 104.0)
            .radius(52.0)
            .fill(sc.primary_container)
            .center()
            .child(
                text(pr.initials.clone())
                    .sp(ty::DISPLAY_SMALL_EMPH)
                    .color(sc.on_primary_container),
            )
    };
    let avatar = el()
        .key("profile.avatar")
        .role("button")
        .label("Profile photo")
        .focusable(true)
        .size(104.0, 104.0)
        .press_scale(0.96)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.toast = None;
            s.avatar_sheet_open = true;
        })
        .child(avatar_face)
        .child(
            el().absolute(74.0, 72.0)
                .size(32.0, 32.0)
                .radius(16.0)
                .fill(sc.accent.base)
                .border(3.0, sc.accent.subtle)
                .center()
                .child(lucide(Icon::Camera, 15.0, sc.background)),
        );

    let mut top_row = row().w_full().justify_between().items_start().child(avatar);
    if !pr.registration_number.trim().is_empty() {
        top_row = top_row.child(regno_pill(
            sc,
            pr.registration_number.clone(),
            "profile.regno",
        ));
    }

    let hero_total = if pr.hostel.is_some() { 2 } else { 1 };
    let hero_corners = segmented_corners(0, hero_total, 24.0, 4.0);
    let mut hero_card = col()
        .key("prof-hero")
        .w_full()
        .px(20.0)
        .pt(20.0)
        .pb(22.0)
        .gap(10.0)
        .corners(hero_corners)
        .clip_corners(hero_corners)
        .fill(sc.accent.subtle)
        .child(
            expressive_badge(BadgeShape::Cookie9, 170.0, sc.accent.base.alpha(0.14), el())
                .absolute(sc.content_w - 125.0, -24.0),
        )
        .child(top_row)
        .child(
            text(pr.name.clone())
                .sp(ty::HEADLINE_LARGE_EMPH)
                .color(sc.on_surface)
                // Kotlin pads the name 18dp above and 12dp below; its two-line headline box also
                // runs ~3dp taller at each end than Rune's.
                .pt(11.0)
                .pb(5.0)
                .wrap(),
        );
    if !pr.program.trim().is_empty() || !pr.school.trim().is_empty() {
        let mut sub_col = col().gap(2.0);
        if !pr.program.trim().is_empty() {
            sub_col = sub_col.child(
                text(pr.program.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface)
                    .wrap(),
            );
        }
        if !pr.school.trim().is_empty() {
            sub_col = sub_col.child(
                text(pr.school.clone())
                    .sp(ty::BODY_SMALL)
                    .color(sc.accent.on_subtle)
                    .wrap(),
            );
        }
        hero_card = hero_card.child(sub_col);
    }

    let mut hero_group = col()
        .key("profile.hero_group")
        .w_full()
        .gap(2.0)
        .radius(24.0)
        .clip_rounded(24.0)
        .child(hero_card);

    if let Some(h) = &pr.hostel {
        let room_copy = h.title.clone();
        let mut info = col().grow(1.0).shrink().min_w(0.0).child(
            text(h.title.clone())
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.on_surface)
                .wrap(),
        );
        if let Some(line) = &h.line
            && !line.trim().is_empty()
        {
            info = info.child(
                text(line.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
            );
        }
        hero_group = hero_group.child(
            row()
                .key("prof-hostel")
                .role("button")
                .label(h.title.clone())
                .focusable(true)
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(14.0)
                .center_y()
                .corners(segmented_corners(1, hero_total, 24.0, 4.0))
                .fill(sc.card)
                .press_scale(0.98)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.copy_text(&room_copy, "Hostel room copied");
                })
                .child(
                    el().size(42.0, 42.0)
                        .radius(21.0)
                        .fill(sc.lab.subtle)
                        .center()
                        .child(lucide(Icon::BedDouble, 20.0, sc.lab.base)),
                )
                .child(info),
        );
    }

    root = root.child(hero_group);

    // Contacts
    if !pr.contacts.is_empty() {
        let n = pr.contacts.len();
        let mut c_col = col()
            .key("prof-contacts")
            .w_full()
            .gap(2.0)
            .radius(24.0)
            .clip_rounded(24.0);
        for (i, c) in pr.contacts.iter().enumerate() {
            c_col = c_col.child(contact_row(
                format!("prof-contact-{i}"),
                c,
                sc.accent,
                segmented_corners(i, n, 24.0, 4.0),
                sc,
            ));
        }
        root = root.child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    text("Contact")
                        .sp(ty::TITLE_SMALL)
                        .color(sc.primary)
                        .ml(16.0),
                )
                .child(c_col),
        );
    }

    // Addresses
    if !pr.addresses.is_empty() {
        let n = pr.addresses.len();
        let mut a_col = col()
            .key("prof-addresses")
            .w_full()
            .gap(2.0)
            .radius(24.0)
            .clip_rounded(24.0);
        for (i, a) in pr.addresses.iter().enumerate() {
            let addr_copy = a.text.clone();
            let addr_icon = if i == 0 {
                lucide(Icon::MapPin, 20.0, sc.accent.base)
            } else {
                svg_icon(HOUSE_SVG, 20.0, sc.accent.base)
            };
            a_col = a_col.child(
                row()
                    .key(format!("prof-addr-{i}"))
                    .role("button")
                    .label(format!("Copy {} address", a.title))
                    .focusable(true)
                    .w_full()
                    .min_h(64.0)
                    .pl(16.0)
                    .pr(10.0)
                    .py(12.0)
                    .gap(14.0)
                    .center_y()
                    .corners(segmented_corners(i, n, 24.0, 4.0))
                    .fill(sc.card)
                    .press_scale(0.98)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.copy_text(&addr_copy, "Address copied");
                    })
                    .child(
                        el().size(40.0, 40.0)
                            .radius(20.0)
                            .fill(sc.accent.subtle)
                            .center()
                            .child(addr_icon),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(a.title.clone())
                                    .sp(ty::LABEL_MEDIUM)
                                    .color(sc.on_surface_variant),
                            )
                            .child(
                                text(a.text.clone())
                                    .sp(ty::BODY_MEDIUM)
                                    .color(sc.on_surface)
                                    .wrap(),
                            ),
                    )
                    .child(lucide(Icon::Copy, 18.0, sc.on_surface_variant)),
            );
        }
        root = root.child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    text("Addresses")
                        .sp(ty::TITLE_SMALL)
                        .color(sc.primary)
                        .ml(16.0),
                )
                .child(a_col),
        );
    }

    // Parents (`ProfileTab.kt:65-72`)
    if !pr.parents.is_empty() {
        let mut p_col = col().key("prof-parents").w_full().gap(10.0).child(
            text("Parents")
                .sp(ty::TITLE_SMALL)
                .color(sc.primary)
                .ml(16.0),
        );
        for (i, parent) in pr.parents.iter().enumerate() {
            let p_open = s
                .profile_open_sections
                .contains(&format!("profile.parent.{i}.more"));
            p_col = p_col.child(parent_card(
                parent,
                i,
                p_open,
                &s.profile_revealed_secrets,
                sc,
            ));
        }
        root = root.child(p_col);
    }

    // More details (`ProfileTab.kt:73-82`): collapsible accordions
    if !pr.details.is_empty() {
        let n = pr.details.len();
        let mut d_col = col()
            .key("prof-details")
            .w_full()
            .gap(2.0)
            .radius(24.0)
            .clip_rounded(24.0);
        for (i, sec) in pr.details.iter().enumerate() {
            let sec_key = format!("profile.details.{i}");
            let sec_open = s.profile_open_sections.contains(&sec_key);
            let sec_toggle = sec_key.clone();
            let body = field_groups_el(&sec_key, &sec.groups, &s.profile_revealed_secrets, sc);
            d_col = d_col.child(profile_expandable(
                sec_key,
                sec.title.clone(),
                Some(sec.count),
                true,
                sc.accent.base,
                sec_open,
                segmented_corners(i, n, 24.0, 4.0),
                move |s| {
                    if !s.profile_open_sections.remove(&sec_toggle) {
                        s.profile_open_sections.insert(sec_toggle.clone());
                    }
                },
                body,
                sc,
            ));
        }
        root = root.child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    text("More details")
                        .sp(ty::TITLE_SMALL)
                        .color(sc.primary)
                        .ml(16.0),
                )
                .child(d_col),
        );
    }

    root.child(updated_footer(sc, updated, s.now_ms))
}
