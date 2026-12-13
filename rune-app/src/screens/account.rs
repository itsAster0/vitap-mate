//! Full Kotlin Compose parity for all 7 account & platform screens:
//! 1. `account_view` (`AccountScreen.kt` + `AccountServer.kt`)
//! 2. `connected_apps_view` (`ConnectedAppsScreen.kt` + `ConnectedAppsSheets.kt`)
//! 3. `connection_view` (`ConnectionScreen.kt`)
//! 4. `feedback_view` (`FeedbackScreen.kt` + `FeedbackSheets.kt`)
//! 5. `vitian_backup_view` (`VitianBackupScreen.kt`)
//! 6. `updates_view` (`UpdatesScreen.kt`)
//! 7. `vtop_view` (`VtopScreen.kt` quick-launcher)

use rune::{Align, Autofill, Color, El, EnterKeyHint, Haptic, col, el, row, text, text_input};
use vmate_domain::feedback::{
    FeedbackCategory, FeedbackDiagnostics, FeedbackMessage, FeedbackSender, FeedbackStatus,
    FeedbackThread,
};
use vmate_domain::guides::{GuideRelease, GuideSection};
use vmate_domain::policy::consent::CookieKind;
use vmate_domain::policy::handover_board::KeyKind;
use vmate_domain::policy::route_plan::{Route, RouteStatus, SkippedRoute};
use vmate_domain::policy::settings_rows::SettingChange;
use vmate_domain::server::{
    AccessKey, ConnectedApps, KeyOwner, KeyPhone, LinkedPhone, ServerDevice, ServerLink,
    ServerPush, ServerSession, ServerSignIn, ServerStorage, SessionSource, SignInOutcome,
    VaultOptions,
};
use vmate_domain::vitian::VitianStatus;

use crate::design::{
    ButtonKind, Choice, Scheme, SpFont, Tone, button, connected_choice, divider, empty_state,
    format_minutes, group_item_row, group_item_row_ex, list_group, pips, problem_banner,
    row_corners, section_card, segmented_corners, skeleton_list, springs, status_chip, tone_badge,
    ty,
};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};
use crate::state::{ActiveDialog, AppState, SemesterTarget, SubScreen, ToastKind};

const EXTENSION_URL: &str = "https://github.com/itsAster0/vitap-mate/releases/tag/extension-latest";
const WEBSITE_URL: &str = "https://aster0.dev/vitapmate";
const GITHUB_URL: &str = "https://github.com/itsAster0/vitap-mate";
const INSTAGRAM_URL: &str = "https://www.instagram.com/itsaster0/";
const VTOP_OPEN_URL: &str = "https://vtop.vitap.ac.in/vtop/open/page";
const APP_VERSION_LINE: &str = "26.12.26-rune";
const VITIAN_COVERED_AREAS: [&str; 6] = [
    "Semesters",
    "Attendance & class history",
    "Timetable",
    "Marks",
    "Exams",
    "Mentor",
];

// ---------------------------------------------------------------------------------------------
// Shared visual & formatting helpers

/// M3 Expressive 52×32 switch with spring thumb matching `AppSwitch` / `ItemSwitch`.
fn switch(sc: Scheme, on: bool, enabled: bool) -> El {
    let (track, thumb, border) = if on {
        (sc.primary, sc.on_primary, sc.primary)
    } else {
        (
            sc.surface_container_highest,
            sc.on_surface_variant,
            sc.on_surface_variant,
        )
    };
    let d = if on { 24.0 } else { 16.0 };
    let x = if on { 52.0 - 4.0 - d } else { 8.0 };
    el().w(52.0)
        .h(32.0)
        .radius(16.0)
        .fill(if enabled { track } else { track.alpha(0.4) })
        .border(2.0, if enabled { border } else { border.alpha(0.4) })
        .child(
            el().absolute(x, (32.0 - d) / 2.0)
                .size(d, d)
                .radius(d / 2.0)
                .fill(thumb)
                .center()
                .motion(springs::fast_spatial())
                .child(if on {
                    lucide(Icon::Check, 14.0, sc.primary)
                } else {
                    el()
                }),
        )
}

fn dot(size: f32, color: Color) -> El {
    el().size(size, size).radius(size * 0.5).fill(color)
}

/// Tinted callout card matching `Callout.kt` (16dp corners, 12dp padding, 18dp icon).
fn callout_card(
    key: &str,
    icon: Icon,
    tone: Tone,
    title: Option<&str>,
    body: impl Into<String>,
) -> El {
    let mut text_col = col().grow(1.0).shrink().min_w(0.0).gap(2.0);
    if let Some(t) = title {
        text_col = text_col.child(
            text(t.to_string())
                .sp(ty::TITLE_SMALL_EMPH)
                .color(tone.on_subtle)
                .wrap(),
        );
    }
    text_col = text_col.child(
        text(body.into())
            .sp(ty::BODY_SMALL)
            .color(tone.on_subtle)
            .wrap(),
    );
    row()
        .key(key.to_string())
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .radius(18.0)
        .fill(tone.subtle)
        .child(el().pt(1.0).child(lucide(icon, 18.0, tone.base)))
        .child(text_col)
}

/// `ListGroup` extended with optional `title_end`, `below_title`, and `footer` (`ListGroup.kt`).
fn list_group_ex(
    sc: Scheme,
    key: &str,
    title: Option<&str>,
    title_end: Option<String>,
    below_title: Option<El>,
    footer: Option<&str>,
    rows: Vec<El>,
) -> El {
    let mut root = col().key(key.to_string()).w_full().gap(8.0);
    if title.is_some() || title_end.is_some() {
        let mut header = row()
            .w_full()
            .px(16.0)
            .justify_between()
            .center_y()
            .gap(8.0);
        if let Some(t) = title {
            header = header.child(text(t.to_string()).sp(ty::TITLE_SMALL).color(sc.primary));
        }
        if let Some(end) = title_end {
            header = header.child(text(end).sp(ty::LABEL_MEDIUM).color(sc.on_surface_variant));
        }
        root = root.child(header);
    }
    if let Some(below) = below_title {
        root = root.child(el().w_full().px(16.0).child(below));
    }
    let count = rows.len();
    if count > 0 {
        let mut stack = col().w_full().gap(2.0).radius(24.0).clip_rounded(24.0);
        for (idx, item) in rows.into_iter().enumerate() {
            let c = segmented_corners(idx, count, 24.0, 4.0);
            stack = stack.child(item.corners(c));
        }
        root = root.child(stack);
    }
    if let Some(f) = footer {
        root = root.child(
            text(f.to_string())
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .wrap()
                .px(16.0),
        );
    }
    root
}

/// Hero container with `accent.subtle` background and top-right Cookie9 watermark (`heroCookie()`).
fn hero_container(sc: Scheme, key: &str, bg: Color, watermark: Color) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .padding(18.0)
        .radius(28.0)
        .clip_rounded(28.0)
        .fill(bg)
        .child(
            expressive_badge(BadgeShape::Cookie9, 156.0, watermark, el())
                .absolute(sc.content_w - 110.0, -24.0),
        )
}

/// Full-width danger pill button (`Sign out` / destructive primary CTA).
fn danger_pill_button(sc: Scheme, key: &str, label: &str, icon: Icon, enabled: bool) -> El {
    let mut b = row()
        .key(key.to_string())
        .role("button")
        .label(label.to_string())
        .focusable(enabled)
        .disabled(!enabled)
        .w_full()
        .h(54.0)
        .radius(27.0)
        .fill(sc.danger.base)
        .center()
        .gap(8.0)
        .press_scale(0.97)
        .child(lucide(icon, 18.0, sc.background))
        .child(
            text(label.to_string())
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.background),
        );
    if !enabled {
        b = b.opacity(0.5);
    }
    b
}

/// Compact danger action button (e.g. Disconnect on a connected app card).
fn danger_tonal_button(
    sc: Scheme,
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<Icon>,
    enabled: bool,
) -> El {
    let l: String = label.into();
    let mut b = row()
        .key(key.into())
        .role("button")
        .label(l.clone())
        .focusable(enabled)
        .disabled(!enabled)
        .h(38.0)
        .px(14.0)
        .gap(6.0)
        .center()
        .radius(19.0)
        .fill(sc.danger.subtle)
        .press_scale(0.95);
    if let Some(ic) = icon {
        b = b.child(lucide(ic, 16.0, sc.danger.on_subtle));
    }
    b = b.child(text(l).sp(ty::LABEL_LARGE_EMPH).color(sc.danger.on_subtle));
    if !enabled {
        b = b.opacity(0.5);
    }
    b
}

/// Relative time formatter for unix timestamps (seconds or milliseconds).
fn format_ago(ts: i64, now_ms: i64) -> String {
    if ts <= 0 {
        return "just now".into();
    }
    let ts_ms = if ts > 10_000_000_000 {
        ts
    } else {
        ts.saturating_mul(1000)
    };
    let diff_s = ((now_ms - ts_ms) / 1000).max(0);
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

/// Formats a unix-seconds timestamp as India local clock time (`HH:MM` or `h:MM AM/PM`).
fn format_clock_unix_secs(ts_secs: i64, use_24h: bool) -> String {
    let india_min = ((ts_secs + 19_800) / 60).rem_euclid(1_440) as i32;
    if use_24h {
        format!("{:02}:{:02}", india_min / 60, india_min % 60)
    } else {
        format_minutes(india_min)
    }
}

fn format_cooldown(secs: i64) -> String {
    let s = secs.max(0);
    let m = s / 60;
    let rem = s % 60;
    if m > 0 {
        format!("{m}m {rem:02}s")
    } else {
        format!("{rem}s")
    }
}

fn storage_summary(storage: &ServerStorage, now_ms: i64) -> (&'static str, String) {
    match storage {
        ServerStorage::Off => (
            "Off",
            "Server does not keep your VTOP session or credentials".into(),
        ),
        ServerStorage::SessionOnly { session } => {
            let detail = match session {
                ServerSession::None => "No VTOP session saved on server".into(),
                ServerSession::Saved { at, by } => {
                    let src = match by {
                        SessionSource::Phone => "this phone",
                        SessionSource::Server => "server",
                    };
                    format!("Session saved {} by {src}", format_ago(*at, now_ms))
                }
            };
            ("Session only", detail)
        }
        ServerStorage::OfflineSignIn {
            session,
            vault,
            options,
        } => {
            let sess_part = match session {
                ServerSession::None => "no live session".into(),
                ServerSession::Saved { at, .. } => {
                    format!("session saved {}", format_ago(*at, now_ms))
                }
            };
            let mode = if options.always_use_vault {
                "always vault"
            } else {
                "phone first"
            };
            let gmail = if vault.gmail { " · Gmail OTP" } else { "" };
            (
                "Offline sign-in",
                format!(
                    "Vault saved {} ({mode}{gmail}) · {sess_part}",
                    format_ago(vault.at, now_ms)
                ),
            )
        }
    }
}

// =============================================================================================
// 1. Account screen (`AccountScreen.kt` + `AccountServer.kt`)

pub fn account_view(s: &AppState, sc: Scheme) -> El {
    let demo = s.is_demo();
    let busy = s.account_busy;
    let chevron = || lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant);

    let regno = s
        .server_account
        .as_ref()
        .map(|a| a.registration_number.clone())
        .filter(|r| !r.is_empty())
        .or_else(|| {
            s.profile
                .as_ref()
                .map(|p| p.registration_number.clone())
                .filter(|r| !r.is_empty())
        })
        .unwrap_or_else(|| {
            if demo {
                "DEMO2026".into()
            } else {
                "—".into()
            }
        });
    let rejected = s
        .server_account
        .as_ref()
        .is_some_and(|a| a.credentials_rejected_at.is_some());

    // Hero card (`AccountHeader`)
    let mut hero_chips = row().gap(6.0).center_y().mt(6.0);
    if demo {
        hero_chips = hero_chips.child(status_chip("Demo mode", sc.neutral, false, sc.card));
    } else if rejected {
        hero_chips = hero_chips.child(status_chip("Needs attention", sc.warning, false, sc.card));
    } else {
        hero_chips = hero_chips.child(status_chip("Signed in", sc.success, false, sc.card));
    }
    if let Some(acc) = &s.server_account {
        match &acc.link {
            ServerLink::Linked { .. } => {
                hero_chips = hero_chips.child(status_chip("Linked", sc.success, false, sc.card));
            }
            ServerLink::Unlinked => {
                hero_chips =
                    hero_chips.child(status_chip("Not linked", sc.neutral, false, sc.card));
            }
        }
    }

    let hero = hero_container(
        sc,
        "account.hero",
        sc.accent.subtle,
        sc.accent.base.alpha(0.14),
    )
    .gap(14.0)
    .child(
        row()
            .w_full()
            .gap(16.0)
            .center_y()
            .child(expressive_badge(
                BadgeShape::Cookie9,
                76.0,
                sc.primary_container,
                lucide(Icon::KeyRound, 30.0, sc.on_primary_container),
            ))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(regno.clone())
                            .sp(ty::TITLE_LARGE_EMPH)
                            .color(sc.on_surface)
                            .truncate(),
                    )
                    .child(
                        text(if demo {
                            "Bundled sample student account"
                        } else {
                            "Used to sign in to VTOP on this phone"
                        })
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.accent.on_subtle)
                        .wrap(),
                    )
                    .child(hero_chips),
            ),
    )
    .child(
        row().w_full().justify_end().child(
            button(
                sc,
                "account.refresh",
                if s.account_loading {
                    "Refreshing…"
                } else {
                    "Refresh"
                },
                Some(Icon::RefreshCw),
                ButtonKind::Tonal,
            )
            .disabled(s.account_loading || busy)
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.load_account_info();
            }),
        ),
    );

    let mut root = col().key("account-screen").w_full().gap(16.0).child(hero);

    if demo {
        root = root.child(callout_card(
            "account.demo_notice",
            Icon::Info,
            sc.accent,
            Some("Demo mode"),
            "You're exploring Vitap Mate with sample data. Server account sync, sign-in history, and linked devices are disabled until you sign in with a real VTOP account.",
        ));
    } else {
        let can_save = !s.account_saving
            && !s.account_edit_user.text.trim().is_empty()
            && !s.account_edit_pass.text.is_empty();
        let mut cred_card = section_card(sc, "account.credentials")
            .gap(12.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        text("VTOP credentials")
                            .sp(ty::TITLE_SMALL_EMPH)
                            .color(sc.on_surface),
                    )
                    .child(
                        row()
                            .key("account.pass.reveal")
                            .role("button")
                            .label(if s.account_edit_pass_shown {
                                "Hide password"
                            } else {
                                "Show saved password"
                            })
                            .focusable(true)
                            .gap(5.0)
                            .px(10.0)
                            .py(5.0)
                            .radius(999.0)
                            .fill(sc.surface_container_high)
                            .center_y()
                            .press_scale(0.95)
                            .on_press(|s: &mut AppState| s.reveal_saved_password())
                            .child(lucide(
                                if s.account_edit_pass_shown {
                                    Icon::EyeOff
                                } else {
                                    Icon::Eye
                                },
                                14.0,
                                sc.on_surface_variant,
                            ))
                            .child(
                                text(if s.account_edit_pass_shown {
                                    "Hide"
                                } else {
                                    "Show saved"
                                })
                                .sp(ty::LABEL_MEDIUM)
                                .color(sc.on_surface_variant),
                            ),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text("Username")
                            .sp(ty::LABEL_MEDIUM)
                            .color(sc.on_surface_variant),
                    )
                    .child(
                        row()
                            .w_full()
                            .px(14.0)
                            .py(11.0)
                            .radius(14.0)
                            .fill(sc.surface_container_low)
                            .border(1.0, sc.outline_variant)
                            .center_y()
                            .gap(10.0)
                            .child(lucide(Icon::User, 18.0, sc.on_surface_variant))
                            .child(
                                text_input(&s.account_edit_user, ty::BODY_LARGE)
                                    .key("account.edit.user")
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .color(sc.on_surface)
                                    .placeholder("VTOP username", sc.on_surface_variant.alpha(0.55))
                                    .autofill(Autofill::Username)
                                    .enter_key_hint(EnterKeyHint::Next)
                                    .on_edit(|s: &mut AppState| &mut s.account_edit_user),
                            ),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text("Password")
                            .sp(ty::LABEL_MEDIUM)
                            .color(sc.on_surface_variant),
                    )
                    .child(
                        row()
                            .w_full()
                            .px(14.0)
                            .py(11.0)
                            .radius(14.0)
                            .fill(sc.surface_container_low)
                            .border(1.0, sc.outline_variant)
                            .center_y()
                            .gap(10.0)
                            .child(lucide(Icon::Lock, 18.0, sc.on_surface_variant))
                            .child({
                                let mut pw = text_input(&s.account_edit_pass, ty::BODY_LARGE)
                                    .key("account.edit.pass")
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .color(sc.on_surface)
                                    .placeholder(
                                        "New or current VTOP password",
                                        sc.on_surface_variant.alpha(0.55),
                                    )
                                    .autofill(Autofill::CurrentPassword)
                                    .enter_key_hint(EnterKeyHint::Done)
                                    .on_edit(|s: &mut AppState| &mut s.account_edit_pass);
                                if !s.account_edit_pass_shown {
                                    pw = pw.secure();
                                }
                                pw
                            }),
                    ),
            );
        if let Some(err) = &s.account_save_error {
            cred_card = cred_card.child(
                text(err.clone())
                    .sp(ty::BODY_SMALL)
                    .color(sc.danger.base)
                    .wrap(),
            );
        }
        cred_card = cred_card.child(
            button(
                sc,
                "account.save",
                if s.account_saving {
                    "Verifying with VTOP…"
                } else {
                    "Save details"
                },
                Some(Icon::Check),
                ButtonKind::Filled,
            )
            .w_full()
            .disabled(!can_save)
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.save_account_credentials();
            }),
        );
        root = root.child(cred_card);

        if let Some(sharing) = s.regno_sharing {
            let is_shared = matches!(sharing, vmate_domain::policy::consent::RegnoSharing::Shared);
            root = root.child(list_group_ex(
                sc,
                "account.regno_sharing",
                Some("Privacy & server sync"),
                None,
                None,
                Some("Share your registration number with Vitap Mate's server to link devices, upvote community projects, and sync OTP forwarding."),
                vec![
                    group_item_row_ex(
                        sc,
                        "account.regno_sharing.toggle",
                        "Share registration number",
                        Some(if is_shared {
                            "Shared · server features enabled".into()
                        } else {
                            "Not shared · local-only on this phone".into()
                        }),
                        Icon::ShieldCheck,
                        Some(if is_shared { sc.success } else { sc.neutral }),
                        is_shared,
                        !s.regno_sharing_busy,
                        Some(switch(sc, is_shared, !s.regno_sharing_busy)),
                    )
                    .focusable(true)
                    .disabled(s.regno_sharing_busy)
                    .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                        if st.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        st.set_regno_sharing_now(!is_shared);
                    }),
                ],
            ));
        }
    }

    if let Some(err) = &s.account_error {
        root = root.child(problem_banner(sc, err.clone(), |s: &mut AppState| {
            s.load_account_info();
        }));
    }

    // Account summary card / group
    if s.account_loading && s.server_account.is_none() && !demo {
        root = root.child(skeleton_list(sc, 2));
    } else {
        let reg_copy = regno.clone();
        let sem_label = s
            .server_account
            .as_ref()
            .and_then(|a| a.semester_id.as_deref())
            .filter(|id| !id.is_empty())
            .map(|id| format!("{} ({id})", s.full_semester_label()))
            .unwrap_or_else(|| s.full_semester_label());

        let mut summary_rows = vec![
            group_item_row(
                sc,
                "account.regno",
                "Registration number",
                Some(regno.clone()),
                Icon::CircleUser,
                Some(sc.accent),
                Some(lucide(Icon::Copy, 16.0, sc.on_surface_variant)),
            )
            .focusable(true)
            .press_scale(0.985)
            .on_press(move |s: &mut AppState| {
                s.copy_text(&reg_copy, "Registration number copied");
            }),
            group_item_row(
                sc,
                "account.semester",
                "Active semester",
                Some(sem_label),
                Icon::CalendarRange,
                None,
                Some(chevron()),
            )
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| {
                s.semester_sheet_target = Some(SemesterTarget::Global);
            }),
        ];

        if let Some(acc) = &s.server_account {
            let since = acc
                .created_at
                .map(|ts| format!(" · since {}", format_ago(ts, s.now_ms)))
                .unwrap_or_default();
            let (link_title, link_detail, link_icon, link_tone) = match &acc.link {
                ServerLink::Linked { phones } => (
                    "Linked to Vitap Mate",
                    format!(
                        "{} device{}{} ",
                        phones.len(),
                        if phones.len() == 1 { "" } else { "s" },
                        since
                    )
                    .trim()
                    .to_string(),
                    Icon::BadgeCheck,
                    Some(sc.success),
                ),
                ServerLink::Unlinked => (
                    "This phone isn't linked",
                    "Links automatically when you use Connected apps or OTP auto-fill".into(),
                    Icon::Unplug,
                    None,
                ),
            };
            summary_rows.push(group_item_row(
                sc,
                "account.server.link",
                link_title,
                Some(link_detail),
                link_icon,
                link_tone,
                None,
            ));

            let (stor_chip, stor_detail) = storage_summary(&acc.storage, s.now_ms);
            let stor_tone = match &acc.storage {
                ServerStorage::Off => sc.neutral,
                ServerStorage::SessionOnly { .. } => sc.accent,
                ServerStorage::OfflineSignIn { .. } => sc.success,
            };
            summary_rows.push(group_item_row(
                sc,
                "account.server.storage",
                "Server session storage",
                Some(stor_detail),
                Icon::Server,
                None,
                Some(status_chip(stor_chip, stor_tone, false, sc.card)),
            ));

            summary_rows.push(group_item_row(
                sc,
                "account.server.forwarding",
                "OTP mail forwarding",
                Some(if acc.forwarding {
                    "Active — VTOP OTP emails forward to your account".into()
                } else {
                    "Not set up".into()
                }),
                Icon::Mail,
                if acc.forwarding {
                    Some(sc.accent)
                } else {
                    None
                },
                Some(status_chip(
                    if acc.forwarding { "Active" } else { "Off" },
                    if acc.forwarding {
                        sc.success
                    } else {
                        sc.neutral
                    },
                    false,
                    sc.card,
                )),
            ));

            if let Some(rej_at) = acc.credentials_rejected_at {
                summary_rows.push(
                    group_item_row_ex(
                        sc,
                        "account.server.rejected",
                        "VTOP didn't accept your saved offline password",
                        Some(format!(
                            "Rejected {}. Update your VTOP credentials to restore background sign-in.",
                            format_ago(rej_at, s.now_ms)
                        )),
                        Icon::TriangleAlert,
                        Some(sc.warning),
                        false,
                        true,
                        None,
                    )
                    .fill(sc.warning.subtle.alpha(0.45)),
                );
            }
        }

        root = root.child(list_group_ex(
            sc,
            "account.summary",
            Some("Vitap Mate account"),
            None,
            None,
            Some("Syncs your connected apps, OTP auto-fill and notifications across devices."),
            summary_rows,
        ));

        // Linked phones if present (`AccountServer.kt`)
        if let Some(acc) = &s.server_account
            && let ServerLink::Linked { phones } = &acc.link
            && !phones.is_empty()
        {
            let phone_rows: Vec<El> = phones
                .iter()
                .map(|p| linked_phone_row(p, s.now_ms, sc))
                .collect();
            root = root.child(list_group_ex(
                sc,
                "account.phones",
                Some("Linked devices"),
                Some(format!("{}", phones.len())),
                None,
                Some("Linked devices can approve sign-ins for connected apps."),
                phone_rows,
            ));
        }
    }

    // Sign-in history section
    let sign_in_rows: Vec<El> = if s.server_sign_ins.is_empty() {
        vec![group_item_row(
            sc,
            "account.sign_ins.empty",
            "No sign-in history",
            Some(if demo {
                "Sign-in events appear here for real VTOP accounts".into()
            } else {
                "Recent server and connected-app sign-ins appear here".into()
            }),
            Icon::History,
            None,
            None,
        )]
    } else {
        s.server_sign_ins
            .iter()
            .enumerate()
            .map(|(i, si)| sign_in_row(si, i, s.now_ms, sc))
            .collect()
    };

    let mut sign_ins_section = col().w_full().gap(8.0).child(list_group_ex(
        sc,
        "account.sign_ins",
        Some("Sign-in history"),
        if s.server_sign_ins.is_empty() {
            None
        } else {
            Some(format!("{}", s.server_sign_ins.len()))
        },
        None,
        None,
        sign_in_rows,
    ));
    if !demo {
        let can_clear = !busy && !s.server_sign_ins.is_empty();
        sign_ins_section = sign_ins_section.child(
            row().w_full().justify_end().child(
                button(
                    sc,
                    "account.sign_ins.clear",
                    "Clear sign-in history",
                    Some(Icon::Trash2),
                    ButtonKind::Tonal,
                )
                .disabled(!can_clear)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if !s.account_busy && !s.server_sign_ins.is_empty() {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.clear_server_sign_ins_now();
                    }
                }),
            ),
        );
    }
    root = root.child(sign_ins_section);

    // Server session & device section
    let mut device_rows = Vec::new();
    match &s.server_device {
        Some(ServerDevice::Registered {
            id,
            label,
            push_token,
            registered_at,
        }) => {
            let reg_part = registered_at
                .map(|ts| format!(" · registered {}", format_ago(ts, s.now_ms)))
                .unwrap_or_default();
            let push_part = if *push_token {
                "Push token active"
            } else {
                "No push token"
            };
            let short_id: String = id.chars().take(8).collect();
            device_rows.push(group_item_row(
                sc,
                "account.device.status",
                label.clone(),
                Some(format!("{push_part} · #{short_id}{reg_part}")),
                Icon::Phone,
                Some(sc.success),
                Some(status_chip("Registered", sc.success, false, sc.card)),
            ));
        }
        Some(ServerDevice::Unregistered { label }) => {
            device_rows.push(group_item_row(
                sc,
                "account.device.status",
                label.clone(),
                Some("This install is not registered on the server".into()),
                Icon::Phone,
                None,
                Some(status_chip("Unregistered", sc.neutral, false, sc.card)),
            ));
        }
        None => {
            device_rows.push(group_item_row(
                sc,
                "account.device.status",
                "This device",
                Some(if demo {
                    "Not registered in demo mode".into()
                } else {
                    "Tap Refresh above to load server device registration".into()
                }),
                Icon::Phone,
                None,
                Some(status_chip(
                    if demo { "Demo" } else { "Unknown" },
                    sc.neutral,
                    false,
                    sc.card,
                )),
            ));
        }
    }

    let can_server_act = !demo && !busy;
    device_rows.push(
        group_item_row_ex(
            sc,
            "account.clear_session",
            "Clear server session",
            Some("Erase any cached VTOP cookie currently held on the server".into()),
            Icon::RefreshCw,
            None,
            false,
            can_server_act,
            Some(chevron()),
        )
        .fill(sc.card)
        .focusable(can_server_act)
        .press_scale(0.985)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if can_server_act {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.clear_server_session_now();
            }
        }),
    );

    let can_remove_dev =
        can_server_act && matches!(s.server_device, Some(ServerDevice::Registered { .. }));
    device_rows.push(
        group_item_row_ex(
            sc,
            "account.remove_device",
            "Remove device",
            Some("Unregister this phone and clear its push token on the server".into()),
            Icon::Trash2,
            Some(sc.danger),
            false,
            can_remove_dev,
            Some(chevron()),
        )
        .fill(sc.card)
        .focusable(can_remove_dev)
        .press_scale(0.985)
        .on_press(move |s: &mut AppState| {
            if can_remove_dev {
                s.active_dialog = Some(ActiveDialog::ConfirmDeleteServerDevice);
            }
        }),
    );

    root = root.child(list_group_ex(
        sc,
        "account.device_section",
        Some("Server session & device"),
        None,
        None,
        Some("Clearing the server session forces a fresh sign-in next time a connected app asks."),
        device_rows,
    ));

    // Session sharing consents section (`s.cookie_consents`)
    let mut consent_rows = Vec::new();
    if s.cookie_consents.is_empty() {
        consent_rows.push(group_item_row(
            sc,
            "account.consents.none",
            "Always ask before sharing",
            Some("You'll be prompted before your VTOP session cookie leaves this phone".into()),
            Icon::Lock,
            Some(sc.success),
            Some(status_chip("Ask every time", sc.neutral, false, sc.card)),
        ));
    } else {
        for &kind in &s.cookie_consents {
            let (title, detail, icon) = match kind {
                CookieKind::Account => (
                    "Account & server sync",
                    "Remembered permission to verify your account on the server",
                    Icon::Server,
                ),
                CookieKind::Handover => (
                    "Connected app handovers",
                    "Remembered permission to send live sessions to paired apps",
                    Icon::Unplug,
                ),
            };
            consent_rows.push(group_item_row(
                sc,
                format!("account.consent.{}", kind.as_str()),
                title,
                Some(detail.into()),
                icon,
                Some(sc.accent),
                Some(status_chip("Remembered", sc.accent, false, sc.card)),
            ));
        }
    }
    let has_consents = !s.cookie_consents.is_empty();
    consent_rows.push(
        group_item_row_ex(
            sc,
            "account.consents.reset",
            "Reset session sharing choices",
            Some("Ask again next time any feature needs your VTOP session".into()),
            Icon::RotateCcw,
            None,
            false,
            has_consents,
            Some(chevron()),
        )
        .fill(sc.card)
        .focusable(has_consents)
        .press_scale(0.985)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if has_consents {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.reset_cookie_consent_now();
            }
        }),
    );

    root = root.child(list_group_ex(
        sc,
        "account.consents",
        Some("Session sharing"),
        None,
        None,
        Some("Vitap Mate never shares your VTOP session in the background without your explicit choice."),
        consent_rows,
    ));

    // Danger zone
    let danger_rows = vec![
        group_item_row_ex(
            sc,
            "account.delete_server_data",
            "Delete server data",
            Some("Removes connected apps, linked devices, sign-in history and OTP address".into()),
            Icon::Trash2,
            Some(sc.danger),
            false,
            can_server_act,
            Some(chevron()),
        )
        .fill(sc.card)
        .focusable(can_server_act)
        .press_scale(0.985)
        .on_press(move |s: &mut AppState| {
            if can_server_act {
                s.active_dialog = Some(ActiveDialog::ConfirmDeleteServerAccount);
            }
        }),
    ];

    root = root.child(list_group_ex(
        sc,
        "account.danger",
        Some("Danger zone"),
        None,
        None,
        Some("Deleting server data keeps your offline cache on this phone. Signing out clears local data too."),
        danger_rows,
    ));

    let sign_out_label = if demo {
        "Sign in with VTOP"
    } else {
        "Sign out"
    };
    let mut sign_out_row = col().w_full().gap(8.0).child(
        danger_pill_button(
            sc,
            "account.sign_out",
            sign_out_label,
            if demo { Icon::LogIn } else { Icon::LogOut },
            !busy,
        )
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            if demo {
                s.sign_out();
            } else {
                s.active_dialog = Some(ActiveDialog::ConfirmSignOut);
            }
        }),
    );
    if !demo {
        sign_out_row = sign_out_row.child(
            button(
                sc,
                "account.sign_out_everywhere",
                "Sign out everywhere",
                Some(Icon::LogOut),
                ButtonKind::Outlined,
            )
            .w_full()
            .disabled(busy)
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.active_dialog = Some(ActiveDialog::ConfirmSignOutEverywhere);
            }),
        );
    }
    root.child(sign_out_row)
}

fn linked_phone_row(phone: &LinkedPhone, now_ms: i64, sc: Scheme) -> El {
    let label = phone
        .label
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("Phone");
    let dates = format!(
        "seen {} · added {}",
        format_ago(phone.seen_at, now_ms),
        format_ago(phone.added_at, now_ms)
    );
    let pid = phone.id.clone();
    group_item_row(
        sc,
        format!("account.phone.{}", phone.id),
        label,
        Some(dates),
        Icon::Phone,
        if phone.this_phone {
            Some(sc.accent)
        } else {
            None
        },
        if phone.this_phone {
            Some(status_chip("This phone", sc.accent, true, sc.card))
        } else {
            Some(
                button(
                    sc,
                    format!("account.phone.rm.{}", phone.id),
                    "Remove",
                    None,
                    ButtonKind::Tonal,
                )
                .on_press(move |s: &mut AppState| {
                    s.remove_linked_phone_now(pid.clone());
                }),
            )
        },
    )
}

fn sign_in_row(si: &ServerSignIn, idx: usize, now_ms: i64, sc: Scheme) -> El {
    let source = if si.by_server {
        "Server sign-in"
    } else {
        "Phone sign-in"
    };
    let when = format_ago(si.at, now_ms);
    let (chip_label, chip_tone, detail, icon) = match &si.outcome {
        SignInOutcome::SignedIn => ("Signed in", sc.success, when, Icon::CircleCheck),
        SignInOutcome::Failed { reason } => {
            let extra = reason
                .as_deref()
                .filter(|r| !r.is_empty())
                .map(|r| format!("{when} · {r}"))
                .unwrap_or(when);
            ("Failed", sc.danger, extra, Icon::TriangleAlert)
        }
    };
    group_item_row(
        sc,
        format!("account.sign_in.{idx}"),
        source,
        Some(detail),
        icon,
        Some(chip_tone),
        Some(status_chip(chip_label, chip_tone, false, sc.card)),
    )
}

// =============================================================================================
// 2. Connected apps screen (`ConnectedAppsScreen.kt` + `ConnectedAppsSheets.kt`)

pub fn connected_apps_view(s: &AppState, sc: Scheme) -> El {
    let demo = s.is_demo();
    let busy = s.pair_busy;
    let mcp_url = format!("{}/mcp", s.dev_server_current.trim_end_matches('/'));
    let invite_gated = !demo
        && (s
            .connected_apps_error
            .as_deref()
            .is_some_and(|e| e.to_lowercase().contains("invite"))
            || matches!(
                s.shell_view.as_ref().map(|v| &v.phase),
                Some(vmate_domain::foundations::session_phase::AppPhase::InviteGate { .. })
            ));
    if invite_gated {
        return col()
            .key("connected-apps-invite-only")
            .w_full()
            .gap(16.0)
            .child(callout_card(
                "connected_apps.invite_only",
                Icon::Lock,
                sc.accent,
                Some("Invite only"),
                "Connected apps aren't enabled for this account yet.",
            ));
    }

    let mut root = col().key("connected-apps-screen").w_full().gap(16.0);

    // Header actions strip
    let header_bar = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(
            text("Browser extension & AI apps")
                .sp(ty::TITLE_SMALL)
                .color(sc.on_surface_variant)
                .grow(1.0)
                .shrink(),
        )
        .child(
            button(
                sc,
                "connected_apps.refresh",
                if s.connected_apps_loading {
                    "Refreshing…"
                } else {
                    "Refresh"
                },
                Some(Icon::RefreshCw),
                ButtonKind::Tonal,
            )
            .disabled(s.connected_apps_loading || demo)
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if !s.is_demo() {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.load_connected_apps();
                }
            }),
        );
    root = root.child(header_bar);

    if demo {
        root = root.child(callout_card(
            "connected_apps.demo_notice",
            Icon::Info,
            sc.accent,
            Some("Demo mode"),
            "Connected apps let the browser extension and MCP-compatible AI assistants reach your VTOP account without seeing your password. Sign in with a real VTOP account to pair apps.",
        ));
    }

    if let Some(err) = &s.connected_apps_error {
        root = root.child(problem_banner(sc, err.clone(), |s: &mut AppState| {
            s.load_connected_apps();
        }));
    }

    // One-time revealed key banner (`s.created_key_token`)
    if let Some((token, key_mcp_url)) = &s.created_key_token {
        let tok_copy = token.clone();
        let url_copy = key_mcp_url.clone();
        let reveal_card = col()
            .key("connected_apps.created_key")
            .w_full()
            .padding(16.0)
            .gap(12.0)
            .radius(24.0)
            .fill(sc.success.subtle)
            .border(1.5, sc.success.base.alpha(0.45))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(lucide(Icon::KeyRound, 20.0, sc.success.base))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Access key created")
                                    .sp(ty::TITLE_SMALL_EMPH)
                                    .color(sc.success.on_subtle),
                            )
                            .child(
                                text("Copy it now — it won't be shown again once dismissed.")
                                    .sp(ty::BODY_SMALL)
                                    .color(sc.success.on_subtle.alpha(0.88))
                                    .wrap(),
                            ),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .padding(12.0)
                    .gap(6.0)
                    .radius(14.0)
                    .fill(sc.card)
                    .child(
                        text("API key")
                            .sp(ty::LABEL_SMALL)
                            .color(sc.on_surface_variant),
                    )
                    .child(
                        text(token.clone())
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface)
                            .wrap(),
                    )
                    .child(divider(sc).my(2.0))
                    .child(
                        text("MCP URL")
                            .sp(ty::LABEL_SMALL)
                            .color(sc.on_surface_variant),
                    )
                    .child(
                        text(key_mcp_url.clone())
                            .sp(ty::BODY_SMALL)
                            .color(sc.on_surface_variant)
                            .wrap(),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        button(
                            sc,
                            "connected_apps.created.copy_key",
                            "Copy key",
                            Some(Icon::Copy),
                            ButtonKind::Filled,
                        )
                        .grow(1.0)
                        .shrink()
                        .on_press(move |s: &mut AppState| {
                            s.copy_text(&tok_copy, "Access key copied");
                        }),
                    )
                    .child(
                        button(
                            sc,
                            "connected_apps.created.copy_url",
                            "Copy MCP URL",
                            Some(Icon::Globe),
                            ButtonKind::Tonal,
                        )
                        .grow(1.0)
                        .shrink()
                        .on_press(move |s: &mut AppState| {
                            s.copy_text(&url_copy, "MCP URL copied");
                        }),
                    ),
            )
            .child(
                row().w_full().justify_end().child(
                    button(
                        sc,
                        "connected_apps.created.dismiss",
                        "Dismiss",
                        Some(Icon::X),
                        ButtonKind::Ghost,
                    )
                    .on_press(|s: &mut AppState| {
                        s.created_key_token = None;
                    }),
                ),
            );
        root = root.child(reveal_card);
    }

    // Pair an app card
    let mcp_url_copy = mcp_url.clone();
    let pair_card = section_card(sc, "connected_apps.pair_card")
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    44.0,
                    sc.accent.subtle,
                    lucide(Icon::ScanFace, 20.0, sc.accent.base),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text("Pair an app")
                                .sp(ty::TITLE_MEDIUM_EMPH)
                                .color(sc.on_surface),
                        )
                        .child(
                            text("Enter the code from the Chrome/Firefox extension or an AI app. Neither sees your password.")
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        ),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .grow(1.0)
                        .shrink()
                        .h(48.0)
                        .px(14.0)
                        .center_y()
                        .radius(14.0)
                        .fill(sc.surface_container_high)
                        .border(
                            if s.pair_code_input.focused { 1.8 } else { 0.0 },
                            sc.primary,
                        )
                        .child(
                            text_input(&s.pair_code_input, ty::BODY_LARGE)
                                .sp(ty::BODY_LARGE)
                                .key("connected_apps.pair_code")
                                .label("Pairing code")
                                .single_line()
                                .disabled(busy || demo)
                                .enter_key_hint(EnterKeyHint::Done)
                                .grow(1.0)
                                .shrink()
                                .h(24.0)
                                .placeholder("Pairing code", sc.on_surface_variant.alpha(0.58))
                                .color(sc.on_surface)
                                .caret(sc.primary, sc.accent.subtle)
                                .on_edit(|s: &mut AppState| &mut s.pair_code_input)
                                .on_submit(|s: &mut AppState, _tx| {
                                    if !s.pair_busy && !s.is_demo() {
                                        s.pair_app_now();
                                    }
                                }),
                        ),
                )
                .child(
                    button(
                        sc,
                        "connected_apps.pair_submit",
                        if busy { "Pairing…" } else { "Pair" },
                        None,
                        ButtonKind::Filled,
                    )
                    .h(48.0)
                    .disabled(busy || demo)
                    .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                        if !s.pair_busy && !s.is_demo() {
                            if s.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            s.pair_app_now();
                        }
                    }),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    button(
                        sc,
                        "connected_apps.copy_mcp",
                        "Copy AI app link",
                        Some(Icon::Copy),
                        ButtonKind::Tonal,
                    )
                    .grow(1.0)
                    .shrink()
                    .on_press(move |s: &mut AppState| {
                        s.copy_text(&mcp_url_copy, "AI app link copied");
                    }),
                )
                .child(
                    button(
                        sc,
                        "connected_apps.get_ext",
                        "Get extension",
                        Some(Icon::Download),
                        ButtonKind::Outlined,
                    )
                    .grow(1.0)
                    .shrink()
                    .on_press(|s: &mut AppState| {
                        s.open_url(EXTENSION_URL);
                    }),
                ),
        );
    root = root.child(pair_card);

    // Create manual MCP / API key card
    let can_create = !busy && !demo;
    let create_card = section_card(sc, "connected_apps.create_key_card")
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(expressive_badge(
                    BadgeShape::Cookie7,
                    44.0,
                    sc.lab.subtle,
                    lucide(Icon::KeyRound, 20.0, sc.lab.base),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text("Create an access key")
                                .sp(ty::TITLE_MEDIUM_EMPH)
                                .color(sc.on_surface),
                        )
                        .child(
                            text("For AI apps that ask for an API key instead of QR pairing.")
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        ),
                ),
        )
        .child(
            row()
                .w_full()
                .h(48.0)
                .px(14.0)
                .center_y()
                .radius(14.0)
                .fill(sc.surface_container_high)
                .border(if s.new_key_label.focused { 1.8 } else { 0.0 }, sc.primary)
                .child(
                    text_input(&s.new_key_label, ty::BODY_LARGE)
                        .sp(ty::BODY_LARGE)
                        .key("connected_apps.new_key_label")
                        .label("Key label")
                        .single_line()
                        .disabled(!can_create)
                        .enter_key_hint(EnterKeyHint::Done)
                        .grow(1.0)
                        .shrink()
                        .h(24.0)
                        .placeholder(
                            "Name (e.g. Claude Desktop)",
                            sc.on_surface_variant.alpha(0.58),
                        )
                        .color(sc.on_surface)
                        .caret(sc.primary, sc.accent.subtle)
                        .on_edit(|s: &mut AppState| &mut s.new_key_label)
                        .on_submit(|s: &mut AppState, _tx| {
                            if !s.pair_busy && !s.is_demo() {
                                s.create_key_now();
                            }
                        }),
                ),
        )
        .child(
            row()
                .key("connected_apps.new_key_outings")
                .role("switch")
                .label("Allow outing requests")
                .checked(s.new_key_outings)
                .focusable(can_create)
                .disabled(!can_create)
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .radius(16.0)
                .fill(sc.surface_container)
                .press_scale(0.985)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if can_create {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.new_key_outings = !s.new_key_outings;
                    }
                })
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text("Allow outing actions")
                                .sp(ty::BODY_LARGE)
                                .color(sc.on_surface),
                        )
                        .child(
                            text("Let this key submit or cancel campus outing requests")
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        ),
                )
                .child(switch(sc, s.new_key_outings, can_create)),
        )
        .child(
            button(
                sc,
                "connected_apps.create_key_submit",
                if busy { "Creating…" } else { "Create key" },
                Some(Icon::Plus),
                ButtonKind::Filled,
            )
            .w_full()
            .h(46.0)
            .disabled(!can_create)
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if !s.pair_busy && !s.is_demo() {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.create_key_now();
                }
            }),
        );
    root = root.child(create_card);

    // Connected keys list + elsewhere
    if s.connected_apps_loading && s.connected_apps.is_none() && !demo {
        root = root.child(skeleton_list(sc, 2));
    } else if let Some(apps) = &s.connected_apps {
        let mut conn_rows = Vec::new();
        if apps.push == ServerPush::NoToken && !apps.keys.is_empty() {
            conn_rows.push(
                group_item_row_ex(
                    sc,
                    "connected_apps.push_warning",
                    "Background notifications unavailable",
                    Some(
                        "Keep Vitap Mate open when approving sign-in requests from connected apps."
                            .into(),
                    ),
                    Icon::Bell,
                    Some(sc.warning),
                    false,
                    true,
                    None,
                )
                .fill(sc.warning.subtle.alpha(0.45)),
            );
        }
        if !apps.linked {
            conn_rows.push(group_item_row(
                sc,
                "connected_apps.unlinked",
                "This phone isn't linked yet",
                Some("Link this phone to approve connected apps and manage access keys.".into()),
                Icon::Unplug,
                Some(sc.accent),
                Some(
                    button(
                        sc,
                        "connected_apps.link_phone",
                        if busy { "Linking…" } else { "Link phone" },
                        None,
                        ButtonKind::Filled,
                    )
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.link_phone_now()),
                ),
            ));
        } else if apps.keys.is_empty() {
            conn_rows.push(group_item_row(
                sc,
                "connected_apps.empty",
                "No keys yet",
                Some("Pair a browser extension or an AI app above.".into()),
                Icon::KeyRound,
                None,
                None,
            ));
        } else {
            for key in &apps.keys {
                conn_rows.push(access_key_row(key, busy, s.now_ms, sc));
            }
        }

        let title_end = if apps.linked {
            Some(format!("{} of 10", apps.keys.len()))
        } else {
            None
        };
        let below_title = if apps.linked {
            Some(pips(
                10,
                apps.keys.len().min(10),
                sc.primary,
                sc.surface_container_highest,
            ))
        } else {
            None
        };
        root = root.child(list_group_ex(
            sc,
            "connected_apps.list",
            Some("Connected"),
            title_end,
            below_title,
            Some("Up to 10 connections. Disconnect any you no longer use to cut off access immediately."),
            conn_rows,
        ));

        if !apps.elsewhere.is_empty() {
            let other_rows: Vec<El> = apps
                .elsewhere
                .iter()
                .enumerate()
                .map(|(i, kp)| elsewhere_phone_row(kp, i, s.now_ms, sc))
                .collect();
            root = root.child(list_group_ex(
                sc,
                "connected_apps.elsewhere",
                Some("On another device"),
                Some(format!("{}", apps.elsewhere.len())),
                None,
                Some("Connected apps ask the phone that paired them to approve sign-ins."),
                other_rows,
            ));
        }

        // Wave 10: SessionHandover (`Sign-in & offline access`) + HandoverDetails (`Details`)
        root = root.child(session_handover_section(s, apps, busy, sc));
        root = root.child(handover_details_section(apps, sc));
    } else if !demo {
        root = root.child(empty_state(
            sc,
            "connected_apps.not_loaded",
            Icon::Unplug,
            "No connected apps loaded",
            "Tap Refresh above to load your paired browsers and AI apps.",
        ));
    }

    root
}

fn access_key_row(key: &AccessKey, busy: bool, now_ms: i64, sc: Scheme) -> El {
    let (icon, kind_label, badge_shape, kind_tone) = match key.kind {
        KeyKind::Browser => (Icon::Globe, "Browser", BadgeShape::Circle, sc.accent),
        KeyKind::Mcp => (Icon::Sparkles, "AI app", BadgeShape::Cookie7, sc.lab),
    };
    let last_used = key
        .last_used_at
        .map(|ts| format!("Used {}", format_ago(ts, now_ms)))
        .unwrap_or_else(|| "Never used".into());
    let created = format!("Added {}", format_ago(key.created_at, now_ms));

    let kid_out = key.id.clone();
    let outings_now = key.outings;
    let kid_sess = key.id.clone();
    let session_now = key.session;
    let kid_rev = key.id.clone();
    let klabel_rev = key.label.clone();

    let mut chips = row()
        .gap(6.0)
        .center_y()
        .child(tone_badge(kind_label, kind_tone))
        .child(
            text(last_used)
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant),
        );
    if key.outings {
        chips = chips.child(tone_badge("Outings on", sc.warning));
    }

    col()
        .key(format!("connected_apps.key.{}", key.id))
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .fill(sc.card)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(expressive_badge(
                    badge_shape,
                    42.0,
                    kind_tone.subtle,
                    lucide(icon, 20.0, kind_tone.base),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            text(key.label.clone())
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(sc.on_surface)
                                .wrap(),
                        )
                        .child(chips)
                        .child(
                            text(created)
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant),
                        ),
                ),
        )
        .child(divider(sc))
        .child(
            row()
                .key(format!("connected_apps.key.{}.outings", key.id))
                .role("switch")
                .label(format!("Allow outings for {}", key.label))
                .checked(outings_now)
                .focusable(!busy)
                .disabled(busy)
                .w_full()
                .py(4.0)
                .gap(12.0)
                .center_y()
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if !s.pair_busy {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.set_key_outings_now(kid_out.clone(), !outings_now);
                    }
                })
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text("Allow outings")
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface),
                        )
                        .child(
                            text("Can submit or cancel campus outings")
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        ),
                )
                .child(switch(sc, outings_now, !busy)),
        )
        .child(
            row()
                .key(format!("connected_apps.key.{}.session", key.id))
                .role("switch")
                .label(format!("Session handover for {}", key.label))
                .checked(session_now)
                .focusable(!busy)
                .disabled(busy)
                .w_full()
                .py(4.0)
                .gap(12.0)
                .center_y()
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if !s.pair_busy {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.set_key_session_now(kid_sess.clone(), !session_now);
                    }
                })
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text("Allow live session handover")
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface),
                        )
                        .child(
                            text("Can request a live VTOP session from this phone")
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        ),
                )
                .child(switch(sc, session_now, !busy)),
        )
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child({
                    let kid_ren = key.id.clone();
                    let klabel_ren = key.label.clone();
                    button(
                        sc,
                        format!("connected_apps.key.{}.rename", key.id),
                        "Rename",
                        None,
                        ButtonKind::Tonal,
                    )
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| {
                        if !s.pair_busy {
                            s.key_rename_input.replace_text(&klabel_ren);
                            s.active_dialog = Some(ActiveDialog::RenameKey {
                                id: kid_ren.clone(),
                                label: klabel_ren.clone(),
                            });
                        }
                    })
                })
                .child(
                    danger_tonal_button(
                        sc,
                        format!("connected_apps.key.{}.revoke", key.id),
                        "Disconnect",
                        Some(Icon::Unplug),
                        !busy,
                    )
                    .on_press(move |s: &mut AppState| {
                        if !s.pair_busy {
                            s.active_dialog = Some(ActiveDialog::ConfirmRevokeKey {
                                id: kid_rev.clone(),
                                label: klabel_rev.clone(),
                            });
                        }
                    }),
                ),
        )
}

fn elsewhere_phone_row(phone: &KeyPhone, idx: usize, now_ms: i64, sc: Scheme) -> El {
    let key_count = if phone.keys == 1 {
        "1 key".to_string()
    } else {
        format!("{} keys", phone.keys)
    };
    let owner_desc = match &phone.owner {
        KeyOwner::Phone { label, seen_at, .. } => format!(
            "On {}, seen {}",
            label.as_deref().unwrap_or("another phone"),
            format_ago(*seen_at, now_ms)
        ),
        KeyOwner::Unlinked => "On a phone that is no longer linked".into(),
    };
    let from_id = match &phone.owner {
        KeyOwner::Phone { id, .. } => Some(id.clone()),
        KeyOwner::Unlinked => None,
    };
    group_item_row(
        sc,
        format!("connected_apps.elsewhere.{idx}"),
        key_count,
        Some(owner_desc),
        Icon::Phone,
        Some(sc.accent),
        Some(
            button(
                sc,
                format!("connected_apps.move.{idx}"),
                "Move here",
                None,
                ButtonKind::Tonal,
            )
            .on_press(move |s: &mut AppState| s.move_keys_now(from_id.clone())),
        ),
    )
}

/// `SessionHandover.kt` — `Sign-in & offline access` group in Connected Apps.
fn session_handover_section(s: &AppState, apps: &ConnectedApps, busy: bool, sc: Scheme) -> El {
    let storage = &apps.storage;
    let on = !matches!(storage, ServerStorage::Off);
    let session = match storage {
        ServerStorage::Off => &ServerSession::None,
        ServerStorage::SessionOnly { session } | ServerStorage::OfflineSignIn { session, .. } => {
            session
        }
    };
    let vault = match storage {
        ServerStorage::OfflineSignIn { vault, options, .. } => Some((vault, options)),
        _ => None,
    };
    let has_vault = vault.is_some();
    let asks_cookie = !s.cookie_consents.contains(&CookieKind::Handover);

    let mut rows: Vec<El> = Vec::new();

    // 1. CookieAskSetting(CookieKind.HANDOVER)
    rows.push(
        group_item_row_ex(
            sc,
            "connected_apps.ask_cookie",
            "Ask before signing in connected apps",
            Some(if asks_cookie {
                "Confirm every time before sharing".into()
            } else {
                "Shared automatically for connected apps".into()
            }),
            Icon::ShieldCheck,
            if asks_cookie { Some(sc.accent) } else { None },
            asks_cookie,
            true,
            Some(switch(sc, asks_cookie, true)),
        )
        .focusable(true)
        .press_scale(0.985)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            // asks_cookie = !remembered; toggling asks_cookie flips remembered
            s.set_cookie_consent_now(CookieKind::Handover, asks_cookie);
        }),
    );

    // 2. Keep signed in for offline use
    rows.push(
        group_item_row_ex(
            sc,
            "connected_apps.storage",
            "Keep signed in for offline use",
            Some(if on {
                "Connected apps work while your phone is off".into()
            } else {
                "Off — nothing is saved on our servers".into()
            }),
            Icon::Server,
            if on { Some(sc.accent) } else { None },
            on,
            !busy,
            Some(switch(sc, on, !busy)),
        )
        .focusable(!busy)
        .press_scale(0.985)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if !s.pair_busy {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.active_dialog = Some(ActiveDialog::ConfirmServerStorage {
                    enable: !on,
                    has_vault,
                });
            }
        }),
    );

    // 3. One-time "Storage stayed on" notice when vault existed before
    if has_vault && !s.settings.storage_note_seen {
        rows.push(group_item_row(
            sc,
            "connected_apps.storage_note",
            "Storage stayed on",
            Some("You saved your password on the server before, so it keeps storing for you. Turn storage off to delete both.".into()),
            Icon::Info,
            Some(sc.accent),
            Some(
                button(sc, "connected_apps.storage_note.ok", "Got it", None, ButtonKind::Ghost)
                    .on_press(|s: &mut AppState| {
                        s.set_setting(SettingChange::StorageNoteSeen { value: true });
                    }),
            ),
        ));
    }

    // 4. Saved sign-in & Save password for offline sign-in (when storage is on)
    if on {
        let (session_desc, has_session) = match session {
            ServerSession::None => ("None kept yet".to_string(), false),
            ServerSession::Saved { at, by } => {
                let who = match by {
                    SessionSource::Server => "the server",
                    SessionSource::Phone => "a phone",
                };
                (
                    format!("Saved {} by {who}", format_ago(*at, s.now_ms)),
                    true,
                )
            }
        };
        rows.push(group_item_row(
            sc,
            "connected_apps.session",
            "Saved sign-in",
            Some(session_desc),
            Icon::KeyRound,
            None,
            Some(
                button(
                    sc,
                    "connected_apps.session.clear",
                    "Clear",
                    None,
                    ButtonKind::Ghost,
                )
                .disabled(!has_session || busy)
                .on_press(|s: &mut AppState| {
                    if !s.pair_busy {
                        s.active_dialog = Some(ActiveDialog::ConfirmClearServerSession);
                    }
                }),
            ),
        ));

        let vault_desc = if let Some((v, _)) = vault {
            let mut parts = vec![format!("Saved {}", format_ago(v.at, s.now_ms))];
            if v.gmail {
                parts.push("with Gmail access".into());
            }
            if let Some(exp) = v.expires_at {
                let hrs = ((exp - (s.now_ms / 1000)) / 3600).max(0);
                parts.push(format!("expires in {hrs} h"));
            } else {
                parts.push("kept until your password changes".into());
            }
            parts.join(" · ")
        } else {
            "The server signs in by itself when no phone answers".into()
        };
        let has_gmail = vault.is_some_and(|(v, _)| v.gmail);
        rows.push(
            group_item_row_ex(
                sc,
                "connected_apps.password",
                "Save password for offline sign-in",
                Some(vault_desc),
                Icon::Lock,
                if has_vault { Some(sc.accent) } else { None },
                has_vault,
                !busy,
                Some(switch(sc, has_vault, !busy)),
            )
            .focusable(!busy)
            .press_scale(0.985)
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if !s.pair_busy {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.active_dialog = Some(if has_vault {
                        ActiveDialog::ConfirmForgetServerPassword { has_gmail }
                    } else {
                        ActiveDialog::ConfirmSaveServerPassword
                    });
                }
            }),
        );
    }

    // 5. Vault options when OfflineSignIn is active
    if let Some((_, o)) = vault {
        let always = o.always_use_vault;
        let opts_toggle = VaultOptions {
            always_use_vault: !always,
            phone_wait_secs: o.phone_wait_secs,
            vault_ttl_secs: o.vault_ttl_secs,
        };
        rows.push(
            group_item_row_ex(
                sc,
                "connected_apps.always_vault",
                "Sign in automatically",
                Some(if always {
                    "Use your saved password without pinging your phone first".into()
                } else {
                    "Ask this phone first before using your saved password".into()
                }),
                Icon::Zap,
                if always { Some(sc.accent) } else { None },
                always,
                !busy,
                Some(switch(sc, always, !busy)),
            )
            .focusable(!busy)
            .press_scale(0.985)
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if !s.pair_busy {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.set_vault_options_now(opts_toggle.clone());
                }
            }),
        );

        let mut choices_col = col()
            .key("connected_apps.vault_choices")
            .w_full()
            .padding(16.0)
            .gap(10.0)
            .fill(sc.card);

        let choice_w = (sc.content_w - 32.0).max(240.0);
        if !always {
            let wait_idx = [10u32, 20, 45]
                .iter()
                .position(|&v| v == o.phone_wait_secs)
                .unwrap_or(1);
            let wait_choices = vec![
                Choice {
                    key: "connected_apps.phone_wait.10".into(),
                    label: "10 s".into(),
                    icon: None,
                    badge: None,
                },
                Choice {
                    key: "connected_apps.phone_wait.20".into(),
                    label: "20 s".into(),
                    icon: None,
                    badge: None,
                },
                Choice {
                    key: "connected_apps.phone_wait.45".into(),
                    label: "45 s".into(),
                    icon: None,
                    badge: None,
                },
            ];
            choices_col = choices_col
                .child(
                    text("Wait for the phone before signing in")
                        .sp(ty::LABEL_LARGE)
                        .color(sc.on_surface_variant),
                )
                .child(connected_choice(
                    sc,
                    "connected_apps.phone_wait",
                    choice_w,
                    wait_choices,
                    wait_idx,
                    false,
                    |s: &mut AppState, i| {
                        if s.pair_busy {
                            return;
                        }
                        if let Some(apps) = &s.connected_apps
                            && let ServerStorage::OfflineSignIn { options, .. } = &apps.storage
                        {
                            let mut next = options.clone();
                            next.phone_wait_secs = [10u32, 20, 45][i.min(2)];
                            s.set_vault_options_now(next);
                        }
                    },
                ));
        }

        let ttl_idx = match o.vault_ttl_secs {
            Some(86_400) => 0,
            Some(172_800) => 1,
            _ => 2,
        };
        let ttl_choices = vec![
            Choice {
                key: "connected_apps.vault_ttl.86400".into(),
                label: "1 day".into(),
                icon: None,
                badge: None,
            },
            Choice {
                key: "connected_apps.vault_ttl.172800".into(),
                label: "2 days".into(),
                icon: None,
                badge: None,
            },
            Choice {
                key: "connected_apps.vault_ttl.rejected".into(),
                label: "Until changed".into(),
                icon: None,
                badge: None,
            },
        ];
        choices_col = choices_col
            .child(
                text("Keep saved password for")
                    .sp(ty::LABEL_LARGE)
                    .color(sc.on_surface_variant),
            )
            .child(connected_choice(
                sc,
                "connected_apps.vault_ttl",
                choice_w,
                ttl_choices,
                ttl_idx,
                false,
                |s: &mut AppState, i| {
                    if s.pair_busy {
                        return;
                    }
                    if let Some(apps) = &s.connected_apps
                        && let ServerStorage::OfflineSignIn { options, .. } = &apps.storage
                    {
                        let mut next = options.clone();
                        next.vault_ttl_secs = [Some(86_400_i64), Some(172_800_i64), None][i.min(2)];
                        s.set_vault_options_now(next);
                    }
                },
            ));
        rows.push(choices_col);
    }

    list_group_ex(
        sc,
        "connected_apps.handover",
        Some("Sign-in & offline access"),
        None,
        None,
        Some(
            "Connected apps ask this phone whenever they need to sign in to VTOP. Anything stored for offline use is encrypted and used only to sign in for you.",
        ),
        rows,
    )
}

/// `HandoverDetails` in `SessionHandover.kt`.
fn handover_details_section(apps: &ConnectedApps, sc: Scheme) -> El {
    let sem_label = apps
        .semester_id
        .as_deref()
        .filter(|v| !v.is_empty())
        .unwrap_or("The newest")
        .to_string();
    let rows = vec![
        group_item_row(
            sc,
            "connected_apps.semester",
            "Semester for connected apps",
            Some("Follows the semester picked in the app".into()),
            Icon::CalendarRange,
            None,
            Some(text(sem_label).sp(ty::LABEL_LARGE).color(sc.on_surface)),
        ),
        group_item_row(
            sc,
            "connected_apps.sign_ins",
            "Recent sign-ins",
            Some("Phones and the server signing in to VTOP".into()),
            Icon::History,
            None,
            Some(lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant)),
        )
        .focusable(true)
        .press_scale(0.985)
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.open_sign_ins_sheet();
        }),
    ];
    list_group_ex(
        sc,
        "connected_apps.details",
        Some("Details"),
        None,
        None,
        None,
        rows,
    )
}

/// `SignInsSheet` (`ConnectedAppsSheets.kt`) — modal bottom sheet listing recent VTOP sign-ins.
pub fn sign_ins_sheet_view(s: &AppState, sc: Scheme) -> El {
    let mut sheet = col().key("sheet.sign_ins").w_full().gap(12.0).child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(
                text("Recent sign-ins")
                    .sp(ty::HEADLINE_SMALL_EMPH)
                    .color(sc.on_surface),
            )
            .child(if !s.server_sign_ins.is_empty() && !s.is_demo() {
                button(
                    sc,
                    "sign_ins.clear",
                    "Clear",
                    Some(Icon::Trash2),
                    ButtonKind::Ghost,
                )
                .disabled(s.account_busy)
                .on_press(|s: &mut AppState| s.clear_server_sign_ins_now())
            } else {
                el()
            }),
    );

    if s.sign_ins_loading && s.server_sign_ins.is_empty() {
        sheet = sheet.child(skeleton_list(sc, 3));
    } else if s.server_sign_ins.is_empty() {
        sheet = sheet.child(empty_state(
            sc,
            "sign_ins.empty",
            Icon::History,
            "No recent sign-ins",
            "Server and connected-app sign-ins appear here.",
        ));
    } else {
        let rows: Vec<El> = s
            .server_sign_ins
            .iter()
            .enumerate()
            .map(|(i, si)| sign_in_row(si, i, s.now_ms, sc))
            .collect();
        sheet = sheet.child(list_group(sc, "sign_ins.list", None, rows));
    }
    sheet
}

// =============================================================================================
// 3. Connection / VTOP Route screen (`ConnectionScreen.kt`)

pub fn connection_view(s: &AppState, sc: Scheme) -> El {
    let status = s.route_status.clone().unwrap_or(RouteStatus {
        chosen: Route::Direct,
        last_use: None,
        skipped: Vec::new(),
        retry_in_secs: None,
    });
    let chosen = status.chosen;

    // Path diagram (`RouteHero` in `ConnectionScreen.kt`)
    let path_node = |icon: Icon, label: &str, shape: BadgeShape, dim: bool| {
        let alpha = if dim { 0.38 } else { 1.0 };
        col()
            .w(68.0)
            .gap(6.0)
            .items_center()
            .child(expressive_badge(
                shape,
                42.0,
                sc.card,
                lucide(icon, 20.0, sc.on_surface.alpha(alpha)),
            ))
            .child(
                text(label.to_string())
                    .sp(ty::LABEL_SMALL)
                    .color(sc.accent.on_subtle.alpha(alpha))
                    .align(Align::Center),
            )
    };

    let path_link = |caption: Option<&str>| {
        let mut c = col()
            .grow(1.0)
            .shrink()
            .items_center()
            .gap(4.0)
            .pt(19.0)
            .child(el().w_full().h(3.0).radius(1.5).fill(sc.accent.base));
        if let Some(cap) = caption {
            c = c.child(
                text(cap.to_string())
                    .sp(ty::LABEL_SMALL)
                    .color(sc.accent.base)
                    .truncate(),
            );
        }
        c
    };

    let last_line = match status.last_use {
        Some(last) => format!(
            "Last refresh: {}, {}",
            last.route.display_name(),
            format_ago(last.at, s.now_ms)
        ),
        None => "No refreshes yet since opening the app".into(),
    };

    let hero = hero_container(
        sc,
        "connection.hero",
        sc.accent.subtle,
        sc.accent.base.alpha(0.14),
    )
    .gap(4.0)
    .child(
        text("Current mode")
            .sp(ty::LABEL_LARGE)
            .color(sc.accent.on_subtle),
    )
    .child(
        text(chosen.display_name())
            .sp(ty::HEADLINE_SMALL_EMPH)
            .color(sc.on_surface),
    )
    .child(
        row()
            .w_full()
            .py(14.0)
            .gap(4.0)
            .child(path_node(
                Icon::Phone,
                "This phone",
                BadgeShape::Circle,
                false,
            ))
            .child(path_link(if chosen == Route::Proxy {
                Some("6× smaller")
            } else {
                None
            }))
            .child(path_node(
                Icon::Server,
                "Vitap Mate",
                BadgeShape::Cookie7,
                chosen == Route::Direct,
            ))
            .child(path_link(None))
            .child(path_node(Icon::School, "VTOP", BadgeShape::Circle, false)),
    )
    .child(
        row()
            .key("connection.last_used")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(8.0)
            .center_y()
            .radius(16.0)
            .fill(sc.card)
            .child(dot(
                8.0,
                if status.last_use.is_some() {
                    sc.success.base
                } else {
                    sc.outline_variant
                },
            ))
            .child(
                text(last_line)
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
            ),
    );

    let mut root = col()
        .key("connection-screen")
        .w_full()
        .gap(16.0)
        .child(hero);

    // Cooldown / skipped banner if any route is currently skipped
    if !status.skipped.is_empty() || status.retry_in_secs.is_some() {
        let mut warn = col()
            .key("connection.cooldown")
            .w_full()
            .padding(14.0)
            .gap(8.0)
            .radius(20.0)
            .fill(sc.warning.subtle);
        let head = match status.retry_in_secs {
            Some(secs) => format!(
                "Temporary fallback active · retry in {}",
                format_cooldown(secs)
            ),
            None => "Temporary fallback active".into(),
        };
        warn = warn.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(lucide(Icon::TriangleAlert, 18.0, sc.warning.base))
                .child(
                    text(head)
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(sc.warning.on_subtle)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        );
        for skip in &status.skipped {
            let until = format_clock_unix_secs(skip.until, s.use_24h);
            warn = warn.child(
                text(format!(
                    "{} skipped until {until}: {}",
                    skip.route.display_name(),
                    skip.reason
                ))
                .sp(ty::BODY_SMALL)
                .color(sc.warning.on_subtle)
                .wrap(),
            );
        }
        root = root.child(warn);
    }

    // Route choices group
    let choice_rows: Vec<El> = [Route::Direct, Route::Proxy]
        .into_iter()
        .map(|route| {
            let selected = chosen == route;
            let skip = status.skipped.iter().find(|sk| sk.route == route);
            route_choice_row(route, selected, skip, s.use_24h, sc)
        })
        .collect();

    root = root.child(list_group_ex(
        sc,
        "connection.choices",
        Some("Connection mode"),
        None,
        None,
        Some("If Data saver fails, the app skips it for 5 minutes and goes straight to VTOP, so you still get your data."),
        choice_rows,
    ));

    // Refresh status button
    root.child(
        row().w_full().justify_end().child(
            button(
                sc,
                "connection.refresh",
                "Refresh status",
                Some(Icon::RefreshCw),
                ButtonKind::Tonal,
            )
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.load_route_status();
                s.show_toast("Connection status refreshed", None, ToastKind::Neutral);
            }),
        ),
    )
}

fn route_choice_row(
    route: Route,
    selected: bool,
    skip: Option<&SkippedRoute>,
    use_24h: bool,
    sc: Scheme,
) -> El {
    let (key, title, icon, summary) = match route {
        Route::Direct => (
            "connection.direct",
            "Direct",
            Icon::Phone,
            "Connects straight from your device to VTOP",
        ),
        Route::Proxy => (
            "connection.proxy",
            "Data saver (Proxy)",
            Icon::Server,
            "Routes & trims VTOP pages via Cloudflare edge proxy — uses ~6× less data and helps when campus or ISP blocks VTOP",
        ),
    };
    let check_badge = if selected {
        el().size(24.0, 24.0)
            .radius(12.0)
            .fill(sc.primary)
            .center()
            .child(lucide(Icon::Check, 14.0, sc.on_primary))
    } else {
        el().size(24.0, 24.0)
            .radius(12.0)
            .border(2.0, sc.outline_variant)
    };

    let mut card = col()
        .key(key)
        .role("button")
        .label(title.to_string())
        .checked(selected)
        .focusable(true)
        .w_full()
        .fill(if selected {
            sc.accent.subtle.alpha(0.35)
        } else {
            sc.card
        })
        .press_scale(0.985)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if !selected {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.set_route_now(route);
            }
        })
        .child(group_item_row_ex(
            sc,
            format!("{key}.inner"),
            title,
            Some(summary.into()),
            icon,
            None,
            selected,
            true,
            Some(check_badge),
        ));

    if let Some(sk) = skip {
        let until = format_clock_unix_secs(sk.until, use_24h);
        card = card.child(
            row().w_full().px(16.0).pb(12.0).child(
                row()
                    .w_full()
                    .px(11.0)
                    .py(9.0)
                    .gap(9.0)
                    .radius(14.0)
                    .fill(sc.warning.subtle)
                    .child(
                        el().pt(1.0)
                            .child(lucide(Icon::TriangleAlert, 16.0, sc.warning.base)),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(format!("Skipped until {until}"))
                                    .sp(ty::LABEL_LARGE)
                                    .color(sc.warning.on_subtle),
                            )
                            .child(
                                text(sk.reason.clone())
                                    .sp(ty::BODY_SMALL)
                                    .color(sc.warning.on_subtle)
                                    .wrap(),
                            ),
                    ),
            ),
        );
    }
    card
}

// =============================================================================================
// 4. Feedback screen (`FeedbackScreen.kt` + `FeedbackSheets.kt`)

pub fn feedback_view(s: &AppState, sc: Scheme) -> El {
    // Mode A: Composer
    if s.feedback_composer {
        return feedback_composer_view(s, sc);
    }

    // Mode B: Thread detail
    if let Some(open_id) = &s.feedback_open_id
        && let Some(inbox) = &s.feedback_inbox
        && let Some(thread) = inbox.threads.iter().find(|t| t.id == *open_id)
    {
        return feedback_thread_view(s, thread, sc);
    }

    // Mode C: Inbox list
    feedback_inbox_view(s, sc)
}

fn feedback_composer_view(s: &AppState, sc: Scheme) -> El {
    let busy = s.feedback_busy;
    let demo = s.is_demo();
    let cats: [(FeedbackCategory, &str, Icon); 4] = [
        (FeedbackCategory::Bug, "Bug", Icon::TriangleAlert),
        (FeedbackCategory::Feature, "Feature", Icon::Sparkles),
        (FeedbackCategory::Vtop, "VTOP", Icon::Unplug),
        (FeedbackCategory::Other, "Other", Icon::MessageSquare),
    ];

    let mut cat_row = row().w_full().gap(6.0);
    for (idx, (_, lbl, icon)) in cats.iter().enumerate() {
        let on = s.feedback_category == idx;
        let fill = if on {
            sc.primary
        } else {
            sc.surface_container_high
        };
        let fg = if on {
            sc.on_primary
        } else {
            sc.on_surface_variant
        };
        cat_row = cat_row.child(
            row()
                .key(format!("feedback.cat.{idx}"))
                .role("button")
                .label((*lbl).to_string())
                .checked(on)
                .focusable(!busy)
                .disabled(busy)
                .grow(1.0)
                .shrink()
                .h(38.0)
                .px(8.0)
                .gap(4.0)
                .center()
                .radius(14.0)
                .fill(fill)
                .press_scale(0.95)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if !s.feedback_busy {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.feedback_category = idx;
                    }
                })
                .child(lucide(if on { Icon::Check } else { *icon }, 14.0, fg))
                .child(text(*lbl).sp(ty::LABEL_MEDIUM_SEMI).color(fg).truncate()),
        );
    }

    let mut root = col().key("feedback-composer").w_full().gap(14.0).child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(
                button(
                    sc,
                    "feedback.composer.back",
                    "Back to inbox",
                    Some(Icon::ArrowLeft),
                    ButtonKind::Ghost,
                )
                .on_press(|s: &mut AppState| {
                    s.feedback_composer = false;
                }),
            )
            .child(tone_badge("New feedback", sc.accent)),
    );

    if demo {
        root = root.child(callout_card(
            "feedback.composer.demo",
            Icon::Info,
            sc.warning,
            Some("Demo mode"),
            "Feedback submissions are disabled in demo mode. Sign in with your VTOP account to send a message.",
        ));
    }

    let form_card = section_card(sc, "feedback.composer.card")
        .gap(14.0)
        .child(
            text("What is this about?")
                .sp(ty::LABEL_LARGE)
                .color(sc.on_surface_variant),
        )
        .child(cat_row)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    text("Title")
                        .sp(ty::LABEL_LARGE)
                        .color(sc.on_surface_variant),
                )
                .child(
                    row()
                        .w_full()
                        .h(48.0)
                        .px(14.0)
                        .center_y()
                        .radius(14.0)
                        .fill(sc.surface_container_high)
                        .border(
                            if s.feedback_title.focused { 1.8 } else { 0.0 },
                            sc.primary,
                        )
                        .child(
                            text_input(&s.feedback_title, ty::BODY_LARGE)
                                .sp(ty::BODY_LARGE)
                                .key("feedback.title")
                                .label("Title")
                                .single_line()
                                .disabled(busy)
                                .max_len(120)
                                .enter_key_hint(EnterKeyHint::Next)
                                .grow(1.0)
                                .shrink()
                                .h(24.0)
                                .placeholder("Short summary", sc.on_surface_variant.alpha(0.58))
                                .color(sc.on_surface)
                                .caret(sc.primary, sc.accent.subtle)
                                .on_edit(|s: &mut AppState| &mut s.feedback_title),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    text("Message")
                        .sp(ty::LABEL_LARGE)
                        .color(sc.on_surface_variant),
                )
                .child(
                    el().w_full()
                        .min_h(112.0)
                        .padding(14.0)
                        .radius(14.0)
                        .fill(sc.surface_container_high)
                        .border(
                            if s.feedback_body.focused { 1.8 } else { 0.0 },
                            sc.primary,
                        )
                        .child(
                            text_input(&s.feedback_body, ty::BODY_LARGE)
                                .sp(ty::BODY_LARGE)
                                .key("feedback.body")
                                .label("Message")
                                .disabled(busy)
                                .max_len(2000)
                                .w_full()
                                .min_h(84.0)
                                .placeholder(
                                    "Describe what happened or what you'd like to see…",
                                    sc.on_surface_variant.alpha(0.58),
                                )
                                .color(sc.on_surface)
                                .caret(sc.primary, sc.accent.subtle)
                                .on_edit(|s: &mut AppState| &mut s.feedback_body),
                        ),
                ),
        )
        .child(
            row()
                .key("feedback.include_logs")
                .role("switch")
                .label("Include recent app logs")
                .checked(s.feedback_include_logs)
                .focusable(!busy)
                .disabled(busy)
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .radius(16.0)
                .fill(sc.surface_container)
                .press_scale(0.985)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if !s.feedback_busy {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.feedback_include_logs = !s.feedback_include_logs;
                    }
                })
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text("Include recent app logs")
                                .sp(ty::BODY_LARGE)
                                .color(sc.on_surface),
                        )
                        .child(
                            text("Helps trace crashes or VTOP parsing errors. Never includes passwords or cookies.")
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        ),
                )
                .child(switch(sc, s.feedback_include_logs, !busy)),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .justify_end()
                .child(
                    button(
                        sc,
                        "feedback.cancel",
                        "Cancel",
                        None,
                        ButtonKind::Ghost,
                    )
                    .disabled(busy)
                    .on_press(|s: &mut AppState| {
                        s.feedback_composer = false;
                    }),
                )
                .child(
                    button(
                        sc,
                        "feedback.send",
                        if busy { "Sending…" } else { "Send feedback" },
                        Some(Icon::Send),
                        ButtonKind::Filled,
                    )
                    .disabled(busy)
                    .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                        if !s.feedback_busy {
                            if s.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            s.submit_feedback_now();
                        }
                    }),
                ),
        );

    root.child(form_card)
}

fn feedback_thread_view(s: &AppState, thread: &FeedbackThread, sc: Scheme) -> El {
    let busy = s.feedback_busy;
    let tid = thread.id.clone();

    let top_bar = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(
            button(
                sc,
                "feedback.thread.back",
                "Back to inbox",
                Some(Icon::ArrowLeft),
                ButtonKind::Ghost,
            )
            .on_press(|s: &mut AppState| {
                s.feedback_open_id = None;
            }),
        )
        .child(
            button(
                sc,
                "feedback.thread.refresh",
                "Refresh",
                Some(Icon::RefreshCw),
                ButtonKind::Tonal,
            )
            .disabled(s.feedback_loading)
            .on_press(|s: &mut AppState| s.load_feedback()),
        );

    let (st_label, st_tone) = feedback_status_badge(thread.status, sc);
    let (cat_label, _) = feedback_category_info(thread.category);

    let mut chips = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(status_chip(st_label, st_tone, false, sc.card))
        .child(status_chip(cat_label, sc.neutral, false, sc.card))
        .child(status_chip(
            format!("#{}", thread.short_id),
            sc.neutral,
            false,
            sc.card,
        ));
    if thread.logs_attached {
        chips = chips.child(status_chip("Logs", sc.accent, false, sc.card));
    }

    let mut header_card = section_card(sc, "feedback.thread.header")
        .gap(10.0)
        .child(
            text(thread.title.clone())
                .sp(ty::TITLE_LARGE_EMPH)
                .color(sc.on_surface)
                .wrap(),
        )
        .child(chips);

    if let Some(diag) = &thread.diagnostics {
        header_card = header_card.child(diagnostics_box(diag, sc));
    }

    let mut msgs_col = col().w_full().gap(10.0);
    if thread.message_count as usize > thread.messages.len() {
        msgs_col = msgs_col.child(
            text(format!(
                "Showing latest {} of {} messages",
                thread.messages.len(),
                thread.message_count
            ))
            .sp(ty::LABEL_MEDIUM)
            .color(sc.on_surface_variant)
            .align(Align::Center)
            .w_full(),
        );
    }
    for msg in &thread.messages {
        msgs_col = msgs_col.child(feedback_message_bubble(msg, s.now_ms, sc));
    }

    let tid_submit = tid.clone();
    let reply_card = section_card(sc, "feedback.reply_card").gap(10.0).child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                row()
                    .grow(1.0)
                    .shrink()
                    .min_h(46.0)
                    .px(14.0)
                    .py(8.0)
                    .center_y()
                    .radius(16.0)
                    .fill(sc.surface_container_high)
                    .border(if s.feedback_reply.focused { 1.8 } else { 0.0 }, sc.primary)
                    .child(
                        text_input(&s.feedback_reply, ty::BODY_LARGE)
                            .sp(ty::BODY_LARGE)
                            .key("feedback.reply")
                            .label("Write a reply")
                            .single_line()
                            .disabled(busy)
                            .enter_key_hint(EnterKeyHint::Done)
                            .grow(1.0)
                            .shrink()
                            .h(24.0)
                            .placeholder(
                                if matches!(thread.status, FeedbackStatus::Resolved) {
                                    "Reply to reopen this thread…"
                                } else {
                                    "Write a reply…"
                                },
                                sc.on_surface_variant.alpha(0.58),
                            )
                            .color(sc.on_surface)
                            .caret(sc.primary, sc.accent.subtle)
                            .on_edit(|s: &mut AppState| &mut s.feedback_reply)
                            .on_submit(move |s: &mut AppState, _tx| {
                                if !s.feedback_busy {
                                    s.reply_feedback_now(tid_submit.clone());
                                }
                            }),
                    ),
            )
            .child(
                button(
                    sc,
                    "feedback.reply.send",
                    if busy { "…" } else { "Send" },
                    Some(Icon::Send),
                    ButtonKind::Filled,
                )
                .h(46.0)
                .disabled(busy)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if !s.feedback_busy {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.reply_feedback_now(tid.clone());
                    }
                }),
            ),
    );

    col()
        .key(format!("feedback.thread.{}", thread.id))
        .w_full()
        .gap(14.0)
        .child(top_bar)
        .child(header_card)
        .child(msgs_col)
        .child(reply_card)
}

fn diagnostics_box(diag: &FeedbackDiagnostics, sc: Scheme) -> El {
    let ver = if diag.build_code > 0 {
        format!("{} ({})", diag.app_version, diag.build_code)
    } else {
        diag.app_version.clone()
    };
    let rows = [
        ("App version", ver),
        ("Route", diag.route.clone()),
        ("Platform", diag.platform.clone()),
        ("System", diag.os_version.clone()),
    ];
    let mut box_el = col()
        .w_full()
        .padding(12.0)
        .gap(4.0)
        .radius(14.0)
        .fill(sc.surface_container_high)
        .child(
            text("App diagnostics")
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(sc.on_surface),
        );
    for (k, v) in rows {
        if !v.trim().is_empty() {
            box_el = box_el.child(
                row()
                    .w_full()
                    .justify_between()
                    .gap(8.0)
                    .child(text(k).sp(ty::BODY_SMALL).color(sc.on_surface_variant))
                    .child(text(v).sp(ty::BODY_SMALL).color(sc.on_surface).truncate()),
            );
        }
    }
    box_el.child(
        row()
            .pt(4.0)
            .gap(6.0)
            .center_y()
            .child(lucide(Icon::BadgeCheck, 14.0, sc.success.base))
            .child(
                text("No passwords, cookies, or VTOP data.")
                    .sp(ty::LABEL_SMALL)
                    .color(sc.on_surface_variant),
            ),
    )
}

fn feedback_message_bubble(msg: &FeedbackMessage, now_ms: i64, sc: Scheme) -> El {
    let mine = msg.sender == FeedbackSender::Student;
    let bubble_bg = if mine { sc.primary_container } else { sc.card };
    let bubble_fg = if mine {
        sc.on_primary_container
    } else {
        sc.on_surface
    };
    let corners = if mine {
        [20.0, 20.0, 6.0, 20.0]
    } else {
        [20.0, 20.0, 20.0, 6.0]
    };

    let mut c = col()
        .key(format!("feedback.msg.{}", msg.id))
        .w_full()
        .gap(4.0);
    if mine {
        c = c.pl(40.0).items_end();
    } else {
        c = c
            .pr(40.0)
            .child(status_chip("Vitap Mate", sc.accent, true, sc.card));
    }

    c.child(
        el().px(14.0)
            .py(10.0)
            .corners(corners)
            .fill(bubble_bg)
            .child(
                text(msg.body.clone())
                    .sp(ty::BODY_LARGE)
                    .color(bubble_fg)
                    .wrap(),
            ),
    )
    .child(
        text(format_ago(msg.created_at, now_ms))
            .sp(ty::LABEL_SMALL)
            .color(sc.on_surface_variant)
            .px(4.0),
    )
}

fn feedback_inbox_view(s: &AppState, sc: Scheme) -> El {
    let demo = s.is_demo();
    let regno = s
        .feedback_inbox
        .as_ref()
        .map(|i| i.registration_number.clone())
        .filter(|r| !r.is_empty())
        .or_else(|| {
            s.profile
                .as_ref()
                .map(|p| p.registration_number.clone())
                .filter(|r| !r.is_empty())
        })
        .unwrap_or_else(|| {
            if demo {
                "DEMO2026".into()
            } else {
                "Student".into()
            }
        });

    let hero = hero_container(
        sc,
        "feedback.hero",
        sc.accent.subtle,
        sc.accent.base.alpha(0.14),
    )
    .gap(12.0)
    .child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(status_chip(
                if demo {
                    format!("{regno} · Demo")
                } else {
                    format!("{regno} · Verified")
                },
                sc.accent,
                true,
                sc.card,
            ))
            .child(
                button(
                    sc,
                    "feedback.refresh",
                    if s.feedback_loading { "…" } else { "Refresh" },
                    Some(Icon::RefreshCw),
                    ButtonKind::Tonal,
                )
                .disabled(s.feedback_loading || demo)
                .on_press(|s: &mut AppState| {
                    if !s.is_demo() {
                        s.load_feedback();
                    }
                }),
            ),
    )
    .child(
        text("Private channel with the Vitap Mate developer. Replies show up here.")
            .sp(ty::BODY_MEDIUM)
            .color(sc.accent.on_subtle)
            .wrap(),
    )
    .child(
        button(
            sc,
            "feedback.new",
            "New feedback",
            Some(Icon::Plus),
            ButtonKind::Filled,
        )
        .w_full()
        .h(46.0)
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.feedback_composer = true;
        }),
    );

    let mut root = col().key("feedback-screen").w_full().gap(16.0).child(hero);

    if demo {
        root = root.child(callout_card(
            "feedback.demo_notice",
            Icon::Info,
            sc.neutral,
            Some("Demo mode"),
            "Your private feedback threads sync when signed in with a real VTOP account. You can still preview the composer above.",
        ));
    }

    if let Some(err) = &s.feedback_error {
        root = root.child(problem_banner(sc, err.clone(), |s: &mut AppState| {
            s.load_feedback();
        }));
    }

    if s.feedback_loading && s.feedback_inbox.is_none() && !demo {
        return root.child(skeleton_list(sc, 3));
    }

    let threads = s
        .feedback_inbox
        .as_ref()
        .map(|i| i.threads.as_slice())
        .unwrap_or(&[]);

    if threads.is_empty() {
        root.child(empty_state(
            sc,
            "feedback.empty",
            Icon::MessageSquare,
            "No feedback yet",
            "Found a bug or have an idea? Send it and follow the reply here.",
        ))
    } else {
        let filter_labels = ["All", "Bug", "Feature", "VTOP", "Other"];
        let mut filter_row = row().w_full().gap(6.0);
        for (idx, lbl) in filter_labels.iter().enumerate() {
            let sel = s.feedback_category_filter == idx;
            filter_row = filter_row.child(
                el().key(format!("feedback.filter.{idx}"))
                    .role("button")
                    .label(*lbl)
                    .focusable(true)
                    .px(12.0)
                    .py(6.0)
                    .radius(999.0)
                    .fill(if sel {
                        sc.primary_container
                    } else {
                        sc.surface_container_high
                    })
                    .press_scale(0.95)
                    .on_press(move |st: &mut AppState| st.feedback_category_filter = idx)
                    .child(text(*lbl).sp(ty::LABEL_MEDIUM_SEMI).color(if sel {
                        sc.on_primary_container
                    } else {
                        sc.on_surface_variant
                    })),
            );
        }
        root = root.child(filter_row);
        let filtered: Vec<&FeedbackThread> = threads
            .iter()
            .filter(|t| match s.feedback_category_filter {
                1 => t.category == FeedbackCategory::Bug,
                2 => t.category == FeedbackCategory::Feature,
                3 => t.category == FeedbackCategory::Vtop,
                4 => t.category == FeedbackCategory::Other,
                _ => true,
            })
            .collect();
        let unread_count = s
            .feedback_inbox
            .as_ref()
            .map(|i| i.unread_count)
            .unwrap_or(0);
        let title_end = if unread_count > 0 {
            format!("{unread_count} unread · {}", filtered.len())
        } else {
            format!("{}", filtered.len())
        };
        if filtered.is_empty() {
            root.child(empty_state(
                sc,
                "feedback.filter.empty",
                Icon::MessageSquare,
                "Nothing in this category",
                "Switch filters above to see your other feedback threads.",
            ))
        } else {
            let rows: Vec<El> = filtered
                .into_iter()
                .map(|t| feedback_thread_row(t, s.now_ms, sc))
                .collect();
            root.child(list_group_ex(
                sc,
                "feedback.threads",
                Some("Your threads"),
                Some(title_end),
                None,
                None,
                rows,
            ))
        }
    }
}

fn feedback_thread_row(thread: &FeedbackThread, now_ms: i64, sc: Scheme) -> El {
    let (st_label, st_tone) = feedback_status_badge(thread.status, sc);
    let (_, cat_icon) = feedback_category_info(thread.category);
    let preview = if thread.last_sender == FeedbackSender::Student {
        format!("You: {}", thread.last_message_preview)
    } else {
        thread.last_message_preview.clone()
    };
    let tid = thread.id.clone();
    let unread = thread.unread;

    let trailing = if unread {
        dot(10.0, sc.accent.base)
    } else {
        lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant)
    };

    col()
        .key(format!("feedback.thread.{}", thread.short_id))
        .role("button")
        .label(thread.title.clone())
        .focusable(true)
        .w_full()
        .padding(14.0)
        .gap(8.0)
        .fill(if unread {
            sc.accent.subtle.alpha(0.35)
        } else {
            sc.card
        })
        .press_scale(0.985)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.feedback_open_id = Some(tid.clone());
            if unread {
                s.mark_feedback_read_now(tid.clone());
            }
        })
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    el().size(40.0, 40.0)
                        .radius(if unread { 14.0 } else { 20.0 })
                        .fill(if unread {
                            sc.primary
                        } else {
                            sc.surface_container_high
                        })
                        .center()
                        .child(lucide(
                            cat_icon,
                            20.0,
                            if unread {
                                sc.on_primary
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
                            text(thread.title.clone())
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(sc.on_surface)
                                .truncate(),
                        )
                        .child(
                            text(preview)
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface_variant)
                                .truncate(),
                        ),
                )
                .child(trailing),
        )
        .child(
            row()
                .w_full()
                .pl(52.0)
                .gap(6.0)
                .center_y()
                .child(status_chip(st_label, st_tone, false, sc.card))
                .child(tone_badge(format!("#{}", thread.short_id), sc.neutral))
                .child(
                    text(format_ago(thread.updated_at, now_ms))
                        .sp(ty::LABEL_MEDIUM)
                        .color(if unread {
                            sc.accent.on_subtle
                        } else {
                            sc.on_surface_variant
                        }),
                ),
        )
}

fn feedback_status_badge(status: FeedbackStatus, sc: Scheme) -> (&'static str, Tone) {
    match status {
        FeedbackStatus::Open => ("Open", sc.neutral),
        FeedbackStatus::Replied => ("Replied", sc.accent),
        FeedbackStatus::Planned => ("Planned", sc.warning),
        FeedbackStatus::Resolved => ("Resolved", sc.success),
    }
}

fn feedback_category_info(cat: FeedbackCategory) -> (&'static str, Icon) {
    match cat {
        FeedbackCategory::Bug => ("Bug report", Icon::TriangleAlert),
        FeedbackCategory::Feature => ("Feature idea", Icon::Sparkles),
        FeedbackCategory::Vtop => ("VTOP broke", Icon::Unplug),
        FeedbackCategory::Other => ("Other", Icon::MessageSquare),
    }
}

// =============================================================================================
// 5. VITian backup screen (`VitianBackupScreen.kt`)

pub fn vitian_backup_view(s: &AppState, sc: Scheme) -> El {
    let demo = s.is_demo();
    let busy = s.vitian_busy;
    let v = s.vitian.clone().unwrap_or_default();

    let (status_title, chip_tone, dot_color) = match &v.status {
        VitianStatus::Disconnected => ("Off", sc.neutral, sc.outline_variant),
        VitianStatus::AwaitingOtp { .. } => ("Verification needed", sc.accent, sc.accent.base),
        VitianStatus::Connected { .. } => {
            if v.enabled {
                ("Active", sc.success, sc.success.base)
            } else {
                ("Paused", sc.neutral, sc.outline_variant)
            }
        }
        VitianStatus::Expired { .. } => ("Session expired", sc.warning, sc.warning.base),
    };

    let status_line = match &v.status {
        VitianStatus::Disconnected => "Not connected yet".to_string(),
        VitianStatus::AwaitingOtp { .. } => {
            "Check your VIT-AP email for the 6-digit code".to_string()
        }
        VitianStatus::Connected { linked_at } => {
            let linked = format_ago(*linked_at, s.now_ms);
            match v.last_used_at {
                Some(used) => format!("Linked {linked} · Last used {}", format_ago(used, s.now_ms)),
                None => format!("Linked {linked} · Not used yet"),
            }
        }
        VitianStatus::Expired { linked_at } => {
            let linked = format_ago(*linked_at, s.now_ms);
            match v.last_used_at {
                Some(used) => format!("Linked {linked} · Last used {}", format_ago(used, s.now_ms)),
                None => format!("Linked {linked} · Renew to resume"),
            }
        }
    };

    let hero = hero_container(sc, "vitian.hero", sc.accent.subtle, sc.accent.base.alpha(0.14))
        .gap(12.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(
                            text("Backup session")
                                .sp(ty::LABEL_LARGE)
                                .color(sc.accent.on_subtle),
                        )
                        .child(status_chip(status_title, chip_tone, false, sc.card)),
                )
                .child(
                    text(status_title)
                        .sp(ty::HEADLINE_SMALL_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text("Uses a long-lived VITian session when VTOP is down or expires, so daily refreshes don't keep asking for OTP.")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.accent.on_subtle)
                        .wrap(),
                ),
        )
        .child(
            row()
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(8.0)
                .center_y()
                .radius(16.0)
                .fill(sc.card)
                .child(dot(8.0, dot_color))
                .child(
                    text(status_line)
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        );

    let mut root = col()
        .key("vitian-backup-screen")
        .w_full()
        .gap(16.0)
        .child(hero);

    if demo {
        root = root.child(callout_card(
            "vitian.demo_notice",
            Icon::Info,
            sc.neutral,
            Some("Demo mode"),
            "VITian backup isn't available in demo mode. Sign in with your real VTOP account to link a backup session.",
        ));
    } else if !v.available {
        root = root.child(callout_card(
            "vitian.unavailable_notice",
            Icon::Info,
            sc.neutral,
            Some("Not eligible for this account"),
            "VITian backup is available when your VTOP username differs from your registration number.",
        ));
    }

    if let Some(err) = &s.vitian_error {
        root = root.child(callout_card(
            "vitian.error",
            Icon::TriangleAlert,
            sc.danger,
            Some("Couldn't complete VITian action"),
            err.clone(),
        ));
    }

    // Status-specific controls for all 4 VitianStatus variants
    let can_act = !busy && !demo;
    let controls = match &v.status {
        VitianStatus::Disconnected => list_group_ex(
            sc,
            "vitian.setup",
            Some("Set up"),
            None,
            None,
            Some("Uses your saved VTOP credentials and sends a one-time email code. Signing in here may sign out the official VITian-AP app on your phone."),
            vec![
                col()
                    .w_full()
                    .padding(16.0)
                    .gap(10.0)
                    .fill(sc.card)
                    .child(
                        button(
                            sc,
                            "vitian.connect",
                            if busy {
                                "Connecting…"
                            } else {
                                "Connect VITian"
                            },
                            Some(Icon::Cookie),
                            ButtonKind::Filled,
                        )
                        .w_full()
                        .h(48.0)
                        .disabled(!can_act)
                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                            if can_act {
                                if s.settings.haptics {
                                    tx.haptic(Haptic::Selection);
                                }
                                s.vitian_connect_now();
                            }
                        }),
                    ),
            ],
        ),
        VitianStatus::AwaitingOtp { message, .. } => {
            let prompt = if message.trim().is_empty() {
                "Enter the 6-digit code sent to your VIT-AP email."
            } else {
                message.as_str()
            };
            list_group_ex(
                sc,
                "vitian.otp_group",
                Some("Verify your email"),
                None,
                None,
                Some("Enter the 6-digit code VITian sent to your VIT-AP email."),
                vec![
                    col()
                        .w_full()
                        .padding(16.0)
                        .gap(12.0)
                        .fill(sc.card)
                        .child(
                            text(prompt.to_string())
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface_variant)
                                .wrap(),
                        )
                        .child(
                            row()
                                .w_full()
                                .min_h(56.0)
                                .px(14.0)
                                .center_y()
                                .radius(16.0)
                                .fill(sc.surface_container_high)
                                .border(
                                    if s.vitian_error.is_some() {
                                        2.0
                                    } else if s.vitian_otp.focused {
                                        1.8
                                    } else {
                                        0.0
                                    },
                                    if s.vitian_error.is_some() {
                                        sc.error
                                    } else {
                                        sc.primary
                                    },
                                )
                                .child(
                                    text_input(&s.vitian_otp, ty::TITLE_LARGE_EMPH)
                                        .sp(ty::TITLE_LARGE_EMPH)
                                        .key("vitian.otp_input")
                                        .label("6-digit verification code")
                                        .single_line()
                                        .disabled(busy)
                                        .autofill(Autofill::OneTimeCode)
                                        .enter_key_hint(EnterKeyHint::Done)
                                        .max_len(6)
                                        .grow(1.0)
                                        .shrink()
                                        .h(28.0)
                                        .align(Align::Center)
                                        .placeholder("000000", sc.on_surface_variant.alpha(0.55))
                                        .color(sc.on_surface)
                                        .caret(sc.primary, sc.accent.subtle)
                                        .on_edit(|s: &mut AppState| &mut s.vitian_otp)
                                        .on_input_change(|s: &mut AppState, _tx| {
                                            let clean: String = s
                                                .vitian_otp
                                                .text
                                                .chars()
                                                .filter(|c| c.is_ascii_digit())
                                                .take(6)
                                                .collect();
                                            s.vitian_otp.amend_text(clean);
                                            if s.vitian_error.is_some() {
                                                s.vitian_error = None;
                                            }
                                        })
                                        .on_submit(|s: &mut AppState, _tx| {
                                            if !s.vitian_busy {
                                                s.vitian_submit_otp_now();
                                            }
                                        }),
                                ),
                        )
                        .child(
                            button(
                                sc,
                                "vitian.otp_submit",
                                if busy { "Verifying…" } else { "Verify" },
                                Some(Icon::Check),
                                ButtonKind::Filled,
                            )
                            .w_full()
                            .h(48.0)
                            .disabled(busy)
                            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                                if !s.vitian_busy {
                                    if s.settings.haptics {
                                        tx.haptic(Haptic::Selection);
                                    }
                                    s.vitian_submit_otp_now();
                                }
                            }),
                        )
                        .child(
                            row()
                                .w_full()
                                .gap(8.0)
                                .child(
                                    button(
                                        sc,
                                        "vitian.otp_resend",
                                        "Resend",
                                        Some(Icon::RefreshCw),
                                        ButtonKind::Tonal,
                                    )
                                    .grow(1.0)
                                    .shrink()
                                    .disabled(busy)
                                    .on_press(|s: &mut AppState| {
                                        if !s.vitian_busy {
                                            s.vitian_resend_otp_now();
                                        }
                                    }),
                                )
                                .child(
                                    button(
                                        sc,
                                        "vitian.otp_cancel",
                                        "Cancel",
                                        None,
                                        ButtonKind::Ghost,
                                    )
                                    .grow(1.0)
                                    .shrink()
                                    .disabled(busy)
                                    .on_press(|s: &mut AppState| {
                                        if !s.vitian_busy {
                                            s.vitian_cancel_otp_now();
                                        }
                                    }),
                                ),
                        ),
                ],
            )
        }
        VitianStatus::Connected { linked_at } => {
            let next_enabled = !v.enabled;
            let last_detail = match v.last_used_at {
                Some(used) => format!(
                    "Linked {} · Last fallback {}",
                    format_ago(*linked_at, s.now_ms),
                    format_ago(used, s.now_ms)
                ),
                None => format!(
                    "Linked {} · No fallback needed yet",
                    format_ago(*linked_at, s.now_ms)
                ),
            };
            list_group_ex(
                sc,
                "vitian.controls",
                Some("Controls"),
                None,
                None,
                None,
                vec![
                    group_item_row_ex(
                        sc,
                        "vitian.toggle",
                        "Use when VTOP session expires",
                        Some(if v.enabled {
                            "Steps in automatically when Web VTOP asks for OTP".into()
                        } else {
                            "Paused — Web VTOP only until turned back on".into()
                        }),
                        Icon::BadgeCheck,
                        None,
                        v.enabled,
                        !busy,
                        Some(switch(sc, v.enabled, !busy)),
                    )
                    .fill(sc.card)
                    .role("switch")
                    .checked(v.enabled)
                    .focusable(!busy)
                    .press_scale(0.985)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if !s.vitian_busy {
                            if s.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            s.vitian_toggle_enabled_now(next_enabled);
                        }
                    }),
                    group_item_row(
                        sc,
                        "vitian.last_used",
                        "Session activity",
                        Some(last_detail),
                        Icon::Clock,
                        None,
                        None,
                    ),
                    group_item_row_ex(
                        sc,
                        "vitian.disconnect",
                        "Disconnect",
                        Some("Sign out of VITian and remove this backup session".into()),
                        Icon::Unplug,
                        Some(sc.danger),
                        false,
                        !busy,
                        Some(lucide(Icon::ChevronRight, 18.0, sc.danger.base)),
                    )
                    .fill(sc.card)
                    .focusable(!busy)
                    .press_scale(0.985)
                    .on_press(|s: &mut AppState| {
                        if !s.vitian_busy {
                            s.active_dialog = Some(ActiveDialog::ConfirmDisconnectVitian);
                        }
                    }),
                ],
            )
        }
        VitianStatus::Expired { linked_at } => list_group_ex(
            sc,
            "vitian.renew",
            Some("Renew"),
            None,
            None,
            Some("Uses your saved VTOP credentials and sends a one-time email code to renew your backup session."),
            vec![
                col()
                    .w_full()
                    .padding(16.0)
                    .gap(10.0)
                    .fill(sc.card)
                    .child(
                        text(format!(
                            "Your backup session (linked {}) expired. Reconnect to resume automatic fallback.",
                            format_ago(*linked_at, s.now_ms)
                        ))
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .wrap(),
                    )
                    .child(
                        button(
                            sc,
                            "vitian.reconnect",
                            if busy {
                                "Reconnecting…"
                            } else {
                                "Reconnect VITian"
                            },
                            Some(Icon::RefreshCw),
                            ButtonKind::Filled,
                        )
                        .w_full()
                        .h(48.0)
                        .disabled(!can_act)
                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                            if can_act {
                                if s.settings.haptics {
                                    tx.haptic(Haptic::Selection);
                                }
                                s.vitian_connect_now();
                            }
                        }),
                    )
                    .child(
                        danger_tonal_button(
                            sc,
                            "vitian.expired.disconnect",
                            "Disconnect",
                            Some(Icon::Unplug),
                            !busy,
                        )
                        .w_full()
                        .on_press(|s: &mut AppState| {
                            if !s.vitian_busy {
                                s.active_dialog = Some(ActiveDialog::ConfirmDisconnectVitian);
                            }
                        }),
                    ),
            ],
        ),
    };
    root = root.child(controls);

    // Coverage group (`CoverageGroup` in `VitianBackupScreen.kt`)
    let mut cov_list = col().w_full().padding(16.0).gap(8.0).fill(sc.card);
    for area in VITIAN_COVERED_AREAS {
        cov_list = cov_list.child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(lucide(Icon::Check, 16.0, sc.success.base))
                .child(text(area).sp(ty::BODY_MEDIUM).color(sc.on_surface)),
        );
    }

    root.child(list_group_ex(
        sc,
        "vitian.coverage",
        Some("What it covers"),
        None,
        None,
        Some("Past semesters, Biometric, Outings, Calendar, Grades, Course page, Profile, and Wrapped always use Web VTOP."),
        vec![cov_list],
    ))
}

// =============================================================================================
// 6. Updates / About screen (`UpdatesScreen.kt`)

fn hero_link_button(
    sc: Scheme,
    key: &'static str,
    label: &'static str,
    icon: Icon,
    url: &'static str,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(40.0, 40.0)
        .radius(20.0)
        .fill(sc.card)
        .center()
        .press_scale(0.93)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.open_url(url);
        })
        .child(lucide(icon, 18.0, sc.on_surface))
}

fn note_line(sc: Scheme, note: &str) -> El {
    row()
        .w_full()
        .gap(10.0)
        .child(el().pt(5.0).child(expressive_badge(
            BadgeShape::Sunny,
            8.0,
            sc.accent.base,
            el(),
        )))
        .child(
            text(note.to_string())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
}

fn note_segments(sc: Scheme, key: String, items: &[String]) -> El {
    let count = items.len();
    let mut stack = col()
        .key(key)
        .w_full()
        .gap(2.0)
        .radius(24.0)
        .clip_rounded(24.0);
    for (idx, item) in items.iter().enumerate() {
        let c = segmented_corners(idx, count, 24.0, 4.0);
        stack = stack.child(
            el().w_full()
                .px(16.0)
                .py(12.0)
                .corners(c)
                .fill(sc.card)
                .child(note_line(sc, item)),
        );
    }
    stack
}

fn latest_release_section(release: &GuideRelease, selected_tab: usize, sc: Scheme) -> El {
    let (headline, rest) = match release.summary.find(". ") {
        Some(cut) => (
            release.summary[..=cut].to_string(),
            Some(release.summary[cut + 2..].to_string()),
        ),
        None => (release.summary.clone(), None),
    };

    let mut summary_card = section_card(sc, format!("updates.release.{}", release.version))
        .gap(6.0)
        .child(
            text(headline)
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.on_surface)
                .wrap(),
        );
    if let Some(body) = rest
        && !body.trim().is_empty()
    {
        summary_card = summary_card.child(
            text(body)
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
        );
    }

    let mut col_el = col()
        .key(format!("updates.latest.{}", release.version))
        .w_full()
        .gap(10.0)
        .child(
            text(format!("What's new in {}", release.version))
                .sp(ty::TITLE_SMALL)
                .color(sc.primary)
                .px(16.0),
        )
        .child(summary_card);

    if !release.sections.is_empty() {
        let sec_idx = selected_tab.min(release.sections.len() - 1);
        if release.sections.len() > 1 {
            let choices: Vec<Choice> = release
                .sections
                .iter()
                .map(|sec| {
                    Choice::new(
                        sec.title.clone(),
                        format!("{} · {}", sec.title, sec.items.len()),
                        None,
                    )
                })
                .collect();
            col_el = col_el.child(connected_choice(
                sc,
                "updates.section",
                sc.content_w.max(200.0),
                choices,
                sec_idx,
                false,
                |s: &mut AppState, i| {
                    s.updates_tab = i;
                },
            ));
        }
        if let Some(sec) = release.sections.get(sec_idx)
            && !sec.items.is_empty()
        {
            col_el = col_el.child(note_segments(
                sc,
                format!("updates.latest.notes.{}", sec.title),
                &sec.items,
            ));
        }
    }

    col_el
}

fn earlier_releases_section(releases: &[GuideRelease], expanded: Option<&str>, sc: Scheme) -> El {
    let shapes = [
        BadgeShape::Clover4,
        BadgeShape::Cookie7,
        BadgeShape::Circle,
        BadgeShape::Sunny,
    ];
    let rows: Vec<El> = releases
        .iter()
        .enumerate()
        .map(|(i, rel)| {
            let open = expanded == Some(rel.version.as_str());
            let shape = shapes[i % shapes.len()];
            let short_ver = rel
                .version
                .rsplit_once('.')
                .map(|(head, _)| head)
                .unwrap_or(&rel.version);
            let ver_toggle = rel.version.clone();

            let mut chips = row().flex_wrap().mt(6.0).gap(4.0);
            for sec in &rel.sections {
                chips = chips.child(status_chip(
                    format!("{} {}", sec.items.len(), sec.title.to_lowercase()),
                    sc.accent,
                    false,
                    sc.card,
                ));
            }

            let mut info = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
                text(rel.version.clone())
                    .sp(ty::TITLE_MEDIUM)
                    .color(sc.on_surface),
            );
            if !open {
                info = info.child(
                    text(rel.summary.clone())
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .truncate(),
                );
            }
            info = info.child(chips);

            let header = row()
                .key(format!("updates.release.{}.toggle", rel.version))
                .role("button")
                .label(if open {
                    format!("{}, open", rel.version)
                } else {
                    rel.version.clone()
                })
                .focusable(true)
                .w_full()
                .gap(12.0)
                .center_y()
                .press_scale(0.985)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    if s.updates_expanded_release.as_deref() == Some(ver_toggle.as_str()) {
                        s.updates_expanded_release = None;
                    } else {
                        s.updates_expanded_release = Some(ver_toggle.clone());
                    }
                })
                .child(expressive_badge(
                    shape,
                    48.0,
                    if open {
                        sc.primary
                    } else {
                        sc.secondary_container
                    },
                    text(short_ver.to_string())
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(if open {
                            sc.on_primary
                        } else {
                            sc.on_secondary_container
                        }),
                ))
                .child(info)
                .child(lucide(
                    if open {
                        Icon::ChevronUp
                    } else {
                        Icon::ChevronDown
                    },
                    18.0,
                    sc.on_surface_variant,
                ));

            let mut item_col = col()
                .key(format!("updates.release.{}", rel.version))
                .w_full()
                .padding(14.0)
                .fill(sc.card)
                .motion(springs::default_spatial())
                .child(header);

            if open {
                let mut body = col().w_full().pt(12.0).gap(10.0).child(
                    text(rel.summary.clone())
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .wrap(),
                );
                for sec in &rel.sections {
                    let mut sec_col = col().w_full().gap(6.0).child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(
                                text(sec.title.clone())
                                    .sp(ty::TITLE_SMALL)
                                    .color(sc.primary),
                            )
                            .child(
                                text(format!("{}", sec.items.len()))
                                    .sp(ty::LABEL_MEDIUM)
                                    .color(sc.on_surface_variant),
                            ),
                    );
                    for note in &sec.items {
                        sec_col = sec_col.child(note_line(sc, note));
                    }
                    body = body.child(sec_col);
                }
                item_col = item_col.child(body);
            }
            item_col
        })
        .collect();

    list_group(sc, "updates.earlier", Some("Earlier versions"), rows)
}

fn feature_section_icon(title: &str) -> Icon {
    match title.to_lowercase().as_str() {
        "classes" | "academics" => Icon::CalendarDays,
        "exams and results" | "exams" => Icon::CalendarClock,
        "campus" => Icon::DoorOpen,
        "tools" => Icon::Files,
        _ => Icon::Sparkles,
    }
}

fn feature_sections_view(features: &[GuideSection], sc: Scheme) -> El {
    let shapes = [
        BadgeShape::Cookie9,
        BadgeShape::Clover4,
        BadgeShape::Cookie7,
        BadgeShape::Sunny,
        BadgeShape::Burst,
    ];
    let mut wrap = col().key("updates.features").w_full().gap(10.0).child(
        text("What's in the app")
            .sp(ty::TITLE_SMALL)
            .color(sc.primary)
            .px(16.0),
    );

    for (i, sec) in features.iter().enumerate() {
        let shape = shapes[i % shapes.len()];
        let icon = feature_section_icon(&sec.title);
        let mut card = section_card(sc, format!("updates.features.{}", sec.title))
            .gap(10.0)
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(expressive_badge(
                        shape,
                        42.0,
                        sc.secondary_container,
                        lucide(icon, 20.0, sc.on_secondary_container),
                    ))
                    .child(
                        text(sec.title.clone())
                            .sp(ty::TITLE_MEDIUM_EMPH)
                            .color(sc.on_surface)
                            .grow(1.0)
                            .shrink(),
                    )
                    .child(status_chip(
                        format!("{}", sec.items.len()),
                        sc.accent,
                        false,
                        sc.card,
                    )),
            );
        for item in &sec.items {
            card = card.child(note_line(sc, item));
        }
        wrap = wrap.child(card);
    }
    wrap
}

fn credit_tile(
    sc: Scheme,
    key: &'static str,
    title: &'static str,
    sub: &'static str,
    icon: Icon,
    shape: BadgeShape,
    corners: [f32; 4],
) -> El {
    col()
        .key(key)
        .role("button")
        .label(format!("{title}, {sub}"))
        .focusable(true)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .px(10.0)
        .py(14.0)
        .gap(8.0)
        .items_center()
        .corners(corners)
        .fill(sc.card)
        .press_scale(0.96)
        .child(expressive_badge(
            shape,
            44.0,
            sc.secondary_container,
            lucide(icon, 20.0, sc.on_secondary_container),
        ))
        .child(
            text(title)
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.on_surface)
                .align(Align::Center)
                .truncate()
                .w_full(),
        )
        .child(
            text(sub)
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .align(Align::Center)
                .truncate()
                .w_full(),
        )
}

pub fn updates_view(s: &AppState, sc: Scheme) -> El {
    let dev_on = s.settings.developer_enabled;
    let version_text = format!("Version {APP_VERSION_LINE}");

    // Hero card (`UpdatesScreen.kt::Hero`) with 7-tap developer mode Easter egg
    let version_pill = row()
        .key("updates.version")
        .role("button")
        .label(version_text.clone())
        .focusable(true)
        .px(14.0)
        .py(8.0)
        .gap(6.0)
        .center_y()
        .radius(14.0)
        .fill(sc.accent.base)
        .press_scale(0.95)
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            if s.settings.developer_enabled {
                s.show_toast(
                    "Developer options already enabled",
                    Some("Open from Settings → Advanced".into()),
                    ToastKind::Neutral,
                );
                return;
            }
            s.updates_dev_taps = s.updates_dev_taps.saturating_add(1);
            let taps = s.updates_dev_taps;
            if taps >= 7 {
                s.updates_dev_taps = 0;
                s.set_setting(SettingChange::DeveloperEnabled { value: true });
                s.show_toast(
                    "Developer options enabled",
                    Some("Open from Settings → Advanced".into()),
                    ToastKind::Success,
                );
            } else if (4..=6).contains(&taps) {
                let left = 7 - taps;
                s.show_toast(
                    format!(
                        "{left} more tap{} to enable Developer options",
                        if left == 1 { "" } else { "s" }
                    ),
                    None,
                    ToastKind::Neutral,
                );
            }
        })
        .child(lucide(Icon::Sparkles, 14.0, sc.background))
        .child(
            text(version_text)
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(sc.background),
        );

    let hero_actions = row()
        .flex_wrap()
        .gap(8.0)
        .center()
        .mt(6.0)
        .child(version_pill)
        .child(hero_link_button(
            sc,
            "updates.hero.website",
            "Website",
            Icon::Globe,
            WEBSITE_URL,
        ))
        .child(hero_link_button(
            sc,
            "updates.hero.github",
            "Source code",
            Icon::Terminal,
            GITHUB_URL,
        ))
        .child(hero_link_button(
            sc,
            "updates.hero.instagram",
            "Instagram",
            Icon::Camera,
            INSTAGRAM_URL,
        ));

    let mut hero = hero_container(
        sc,
        "updates.hero",
        sc.accent.subtle,
        sc.accent.base.alpha(0.14),
    )
    .items_center()
    .gap(8.0)
    .py(22.0)
    .child(expressive_badge(
        BadgeShape::Burst,
        96.0,
        sc.primary,
        lucide(Icon::Sparkles, 42.0, sc.on_primary),
    ))
    .child(
        text("Vitap Mate")
            .sp(ty::HEADLINE_LARGE_EMPH)
            .color(sc.on_surface)
            .mt(6.0),
    )
    .child(
        text("Unofficial VTOP companion app for VIT-AP.")
            .sp(ty::BODY_MEDIUM)
            .color(sc.accent.on_subtle)
            .wrap()
            .align(Align::Center),
    )
    .child(hero_actions);

    if dev_on {
        hero = hero.child(status_chip(
            "Developer options enabled",
            sc.warning,
            false,
            sc.card,
        ));
    }

    let mut root = col().key("updates-screen").w_full().gap(16.0).child(hero);

    // Real UpdatesGuide from Core (loading / error / retry / releases / features)
    if let Some(guide) = &s.updates_guide {
        if let Some(latest) = guide.releases.first() {
            root = root.child(latest_release_section(latest, s.updates_tab, sc));
        }
        if guide.releases.len() > 1 {
            root = root.child(earlier_releases_section(
                &guide.releases[1..],
                s.updates_expanded_release.as_deref(),
                sc,
            ));
        }
        if !guide.features.is_empty() {
            root = root.child(feature_sections_view(&guide.features, sc));
        }
    } else if s.updates_loading {
        root = root.child(
            col()
                .key("updates.loading")
                .w_full()
                .gap(8.0)
                .child(
                    text("Loading release notes…")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .px(16.0),
                )
                .child(skeleton_list(sc, 2)),
        );
    } else if let Some(err) = &s.updates_error {
        root = root.child(
            section_card(sc, "updates.error")
                .items_center()
                .gap(10.0)
                .py(20.0)
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    56.0,
                    sc.warning.subtle,
                    lucide(Icon::TriangleAlert, 24.0, sc.warning.base),
                ))
                .child(
                    text("Couldn't load release notes")
                        .sp(ty::TITLE_MEDIUM_EMPH)
                        .color(sc.on_surface)
                        .align(Align::Center),
                )
                .child(
                    text(err.clone())
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .wrap()
                        .align(Align::Center),
                )
                .child(
                    button(
                        sc,
                        "updates.retry",
                        "Try again",
                        Some(Icon::RefreshCw),
                        ButtonKind::Filled,
                    )
                    .mt(4.0)
                    .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.fetch_updates_guide_now();
                    }),
                ),
        );
    } else {
        let mut empty_card = section_card(sc, "updates.offline")
            .items_center()
            .gap(10.0)
            .py(20.0)
            .child(expressive_badge(
                BadgeShape::Cookie9,
                56.0,
                sc.surface_container_highest,
                lucide(Icon::Sparkles, 24.0, sc.on_surface_variant),
            ))
            .child(
                text("Release notes")
                    .sp(ty::TITLE_MEDIUM_EMPH)
                    .color(sc.on_surface),
            )
            .child(
                text(if s.is_demo() {
                    "Sign in with a VTOP account to fetch the latest release notes and feature guide."
                } else {
                    "Tap below to load the latest release notes and feature guide."
                })
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap()
                .align(Align::Center),
            );
        if !s.is_demo() {
            empty_card = empty_card.child(
                button(
                    sc,
                    "updates.load",
                    "Load release notes",
                    Some(Icon::RefreshCw),
                    ButtonKind::Tonal,
                )
                .mt(4.0)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.fetch_updates_guide_now();
                }),
            );
        }
        root = root.child(empty_card);
    }

    // Credits tiles (`UpdatesScreen.kt::Credits`) + quick links
    let credits_row = row()
        .w_full()
        .gap(2.0)
        .child(
            credit_tile(
                sc,
                "updates.website",
                "Website",
                "aster0.dev/vitapmate",
                Icon::Globe,
                BadgeShape::Circle,
                row_corners(0, 3, 24.0, 4.0),
            )
            .on_press(|s: &mut AppState| s.open_url(WEBSITE_URL)),
        )
        .child(
            credit_tile(
                sc,
                "updates.github",
                "Source code",
                "itsAster0/vitap-mate",
                Icon::Terminal,
                BadgeShape::Clover4,
                row_corners(1, 3, 24.0, 4.0),
            )
            .on_press(|s: &mut AppState| s.open_url(GITHUB_URL)),
        )
        .child(
            credit_tile(
                sc,
                "updates.instagram",
                "Instagram",
                "@itsaster0",
                Icon::Camera,
                BadgeShape::Cookie7,
                row_corners(2, 3, 24.0, 4.0),
            )
            .on_press(|s: &mut AppState| s.open_url(INSTAGRAM_URL)),
        );

    let app_links_row = row()
        .w_full()
        .gap(2.0)
        .child(
            credit_tile(
                sc,
                "updates.link.community",
                "Community",
                "Campus tools",
                Icon::Shapes,
                BadgeShape::Sunny,
                row_corners(0, 2, 24.0, 4.0),
            )
            .on_press(|s: &mut AppState| s.push(SubScreen::Community)),
        )
        .child(
            credit_tile(
                sc,
                "updates.link.feedback",
                "Feedback",
                "Bugs & ideas",
                Icon::MessageSquare,
                BadgeShape::Cookie9,
                row_corners(1, 2, 24.0, 4.0),
            )
            .on_press(|s: &mut AppState| s.push(SubScreen::Feedback)),
        );

    let credits_section = col()
        .key("updates.credits")
        .w_full()
        .gap(8.0)
        .child(
            text("Credits")
                .sp(ty::TITLE_SMALL)
                .color(sc.primary)
                .px(16.0),
        )
        .child(
            col()
                .w_full()
                .gap(2.0)
                .radius(24.0)
                .clip_rounded(24.0)
                .child(credits_row)
                .child(app_links_row),
        )
        .child(
            text("Built by Aster0.")
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .px(16.0),
        );

    root.child(credits_section)
}

// =============================================================================================
// 7. VTOP browser launcher (`VtopScreen.kt` fallback until Rune hosts an embedded WebView)

pub fn vtop(s: &AppState, sc: Scheme) -> El {
    vtop_view(s, sc)
}

pub fn vtop_view(s: &AppState, sc: Scheme) -> El {
    let status_text = if s.is_demo() {
        "In-app VTOP browser isn't available in demo mode. Open VTOP in your external browser or sign in with your VIT-AP account."
    } else if s.vtop_loading {
        "Signing in to VTOP and preparing your session…"
    } else if let Some(err) = &s.vtop_error {
        err.as_str()
    } else if s.vtop_url.is_some() {
        "VTOP session is active in the in-app WebView."
    } else {
        "Opening VTOP in-app…"
    };

    let mut card = hero_container(
        sc,
        "vtop.hero",
        sc.accent.subtle,
        sc.accent.base.alpha(0.14),
    )
    .gap(14.0)
    .child(
        row()
            .w_full()
            .gap(16.0)
            .center_y()
            .child(expressive_badge(
                BadgeShape::Cookie9,
                68.0,
                sc.primary_container,
                lucide(Icon::Globe, 28.0, sc.on_primary_container),
            ))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(3.0)
                    .child(
                        text("VTOP")
                            .sp(ty::HEADLINE_SMALL_EMPH)
                            .color(sc.on_surface),
                    )
                    .child(
                        text(status_text)
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.accent.on_subtle)
                            .wrap(),
                    ),
            ),
    );

    let mut actions = row().w_full().gap(8.0);
    if !s.is_demo() {
        actions = actions.child(
            button(
                sc,
                "vtop.retry",
                if s.vtop_loading {
                    "Opening…"
                } else {
                    "Reload session"
                },
                Some(Icon::RefreshCw),
                ButtonKind::Filled,
            )
            .grow(1.0)
            .disabled(s.vtop_loading)
            .on_press(|s: &mut AppState| s.prepare_vtop_web_session(true)),
        );
    }
    actions = actions.child(
        button(
            sc,
            "vtop.open",
            "Browser",
            Some(Icon::ExternalLink),
            ButtonKind::Tonal,
        )
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.open_url(VTOP_OPEN_URL);
        }),
    );
    card = card.child(actions);

    col().key("vtop-screen").w_full().gap(16.0).child(card)
}
