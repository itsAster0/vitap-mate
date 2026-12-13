//! Settings, every page drawn from Rust's `settings_rows` (as `SettingsList.kt` does): sections
//! become `ListGroup`s with corner notes, switches confirm when needed and light up their icon box,
//! numbers open the edit dialog, links route cleanly, actions confirm/run with cookie badges for
//! helpers, and every `CustomRow` variant plus all settings sub-screens match Compose parity.

use crate::design::SpFont;
use rune::{Align, Color, El, Haptic, Shape, canvas, col, el, row, text};
use vmate_domain::forwarding::{Forwarding, ForwardingHint};
use vmate_domain::pages::nav_tabs::{
    NAV_TABS_MAX, NAV_TABS_MORE, nav_tabs_add, nav_tabs_move, nav_tabs_normalize, nav_tabs_remove,
};
use vmate_domain::policy::otp_autofill::AutofillState;
use vmate_domain::policy::settings_rows::rows::{
    CustomRow, RowItem, RowTone, SettingAction, SettingConfirm, SettingIcon, SettingRow,
    SettingsHost, SettingsPage, settings_rows,
};
use vmate_domain::policy::settings_rows::{
    DownloadFolder, LiveUpdateKind, OtpSource, SettingChange, Settings, ThemeMode,
    display_size_choices, sync_hour_choices,
};
use vmate_domain::policy::sync_health::SyncHealth;
use vmate_domain::vitian::VitianStatus;
use vtop_analytics::changes_diff::ChangeKind;

use crate::design::{
    AppPaletteId, ButtonKind, Choice, Scheme, Tone, button, connected_choice, format_minutes,
    group_item_row_ex, list_group, pips, progress_bar, row_corners, section_card,
    segmented_corners, springs, status_chip, ty,
};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};
use crate::state::{ActiveDialog, AppState, SemesterTarget, SubScreen, ToastKind};

fn icon_of(i: SettingIcon) -> Icon {
    match i {
        SettingIcon::BellRing => Icon::BellRing,
        SettingIcon::CalendarCheck => Icon::CalendarCheck,
        SettingIcon::CalendarMinus => Icon::CalendarMinus,
        SettingIcon::CalendarRange => Icon::CalendarRange,
        SettingIcon::CalendarX => Icon::CalendarX,
        SettingIcon::CircleMinus => Icon::Minus,
        SettingIcon::CircleUser => Icon::CircleUser,
        SettingIcon::ClipboardList => Icon::ClipboardList,
        SettingIcon::Cookie => Icon::Cookie,
        SettingIcon::Database => Icon::Layers,
        SettingIcon::Download => Icon::Download,
        SettingIcon::FlaskConical => Icon::FlaskConical,
        SettingIcon::History => Icon::History,
        SettingIcon::KeySquare => Icon::Hash,
        SettingIcon::MessageSquare => Icon::MessageSquare,
        SettingIcon::Bug => Icon::SquareActivity,
        SettingIcon::Palette => Icon::Palette,
        SettingIcon::Radio => Icon::CircleDot,
        SettingIcon::RefreshCcw | SettingIcon::RefreshCw => Icon::RefreshCw,
        SettingIcon::RotateCw => Icon::RotateCcw,
        SettingIcon::Scan => Icon::ScanFace,
        SettingIcon::Sparkles => Icon::Sparkles,
        SettingIcon::Trash => Icon::Trash2,
        SettingIcon::Unplug => Icon::Unplug,
        SettingIcon::Utensils => Icon::Utensils,
        SettingIcon::Wrench => Icon::Wrench,
        SettingIcon::Zap => Icon::Zap,
    }
}

fn tone_of(sc: Scheme, tone: Option<RowTone>) -> Option<Tone> {
    match tone {
        Some(RowTone::Danger) => Some(sc.danger),
        Some(RowTone::Warning) => Some(sc.warning),
        None => None,
    }
}

/// The M3 Expressive switch: 52×32 track, thumb 16dp → 24dp (expands toward 28dp on press), 16dp check.
fn switch(sc: Scheme, on: bool, enabled: bool) -> El {
    let (track, thumb, border) = if on {
        (sc.primary, sc.on_primary, sc.primary)
    } else {
        (
            sc.surface_container_highest,
            sc.on_surface_variant,
            sc.outline_variant,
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
                .press_scale(if on { 28.0 / 24.0 } else { 24.0 / 16.0 })
                .motion(springs::fast_spatial())
                .child(if on {
                    lucide(Icon::Check, 16.0, sc.primary)
                } else {
                    el()
                }),
        )
}

fn item_row_ex(sc: Scheme, item: &RowItem, lit: bool, enabled: bool, trailing: Option<El>) -> El {
    group_item_row_ex(
        sc,
        format!("settings.{}", item.tag),
        item.label.clone(),
        (!item.detail.is_empty()).then(|| item.detail.clone()),
        item.icon.map(icon_of).unwrap_or(Icon::Settings),
        tone_of(sc, item.tone),
        lit,
        enabled,
        trailing,
    )
    .fill(sc.card)
}

/// Action row with Cookie7 scalloped icon when `helper` is true (`SettingsList.kt:121`).
fn action_row(
    sc: Scheme,
    item: &RowItem,
    action: SettingAction,
    enabled: bool,
    helper: bool,
    confirm: Option<SettingConfirm>,
) -> El {
    let tone = tone_of(sc, item.tone);
    let icon = item.icon.map(icon_of).unwrap_or(Icon::Settings);
    let mut r = if helper {
        let (icon_bg, icon_fg, title_fg) = if let Some(t) = tone {
            (t.subtle, t.on_subtle, t.on_subtle)
        } else {
            (
                sc.secondary_container,
                sc.on_secondary_container,
                sc.on_surface,
            )
        };
        let label_s = if item.detail.is_empty() {
            item.label.clone()
        } else {
            format!("{}, {}", item.label, item.detail)
        };
        let mut labels = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
            text(item.label.clone())
                .sp(ty::BODY_LARGE)
                .color(title_fg)
                .wrap(),
        );
        if !item.detail.is_empty() {
            labels = labels.child(
                text(item.detail.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant)
                    .wrap(),
            );
        }
        let mut base = row()
            .key(format!("settings.{}", item.tag))
            .role("button")
            .label(label_s)
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(14.0)
            .center_y()
            .fill(sc.card)
            .child(expressive_badge(
                BadgeShape::Cookie7,
                40.0,
                icon_bg,
                lucide(icon, 20.0, icon_fg),
            ))
            .child(labels);
        if !enabled {
            base = base.opacity(0.5);
        }
        base
    } else {
        item_row_ex(sc, item, false, enabled, None)
    };
    if enabled {
        r = r.focusable(true).press_scale(0.985).on_press(
            move |s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                if let Some(c) = &confirm {
                    s.active_dialog = Some(ActiveDialog::ConfirmSettingAction {
                        title: c.title.clone(),
                        body: c.body.clone(),
                        accept: c.accept.clone(),
                        danger: c.danger,
                        wait_s: c.wait_s,
                        opened_at_ms: s.now_ms,
                        action,
                    });
                } else {
                    s.run_setting_action(action);
                }
            },
        );
    }
    r
}

/// Number tunable row (`SettingsList.kt:152-170`): 64×40 pill (primary when changed from default),
/// optional default chip below detail, tapping opens `ActiveDialog::EditNumber`.
#[allow(clippy::too_many_arguments)]
fn number_row(
    sc: Scheme,
    item: &RowItem,
    key: vmate_domain::policy::settings_rows::TunableKey,
    value: i32,
    shown: String,
    default_shown: Option<String>,
    note: String,
    min: i32,
    max: i32,
) -> El {
    let changed = default_shown.is_some();
    let (pill_bg, pill_fg) = if changed {
        (sc.primary, sc.on_primary)
    } else {
        (sc.secondary_container, sc.on_secondary_container)
    };
    let pill = el()
        .size(64.0, 40.0)
        .px(4.0)
        .radius(14.0)
        .fill(pill_bg)
        .center()
        .child(text(shown).sp(ty::LABEL_MEDIUM).color(pill_fg).truncate());

    let mut labels = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(item.label.clone())
            .sp(ty::BODY_LARGE)
            .color(sc.on_surface)
            .wrap(),
    );
    if !item.detail.is_empty() {
        labels = labels.child(
            text(item.detail.clone())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
        );
    }
    if let Some(def) = default_shown {
        labels = labels.child(
            row()
                .mt(4.0)
                .child(status_chip(def, sc.neutral, false, sc.card)),
        );
    }
    let title_for_dlg = item.label.clone();
    row()
        .key(format!("settings.{}", item.tag))
        .role("button")
        .label(item.label.clone())
        .focusable(true)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(14.0)
        .center_y()
        .fill(sc.card)
        .press_scale(0.985)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.open_edit_number(key, title_for_dlg.clone(), note.clone(), value, min, max);
        })
        .child(pill)
        .child(labels)
}

fn autofill_state(s: &AppState) -> AutofillState {
    AutofillState::from_parts(
        s.settings.otp_source,
        s.forwarding.uses(),
        s.gmail_account.as_ref(),
        true,
    )
}

/// Exact `TimeFormat.kt::ago(at, nowMs)` formatting (`"16 min ago"`, `"2 h ago"`, `"3 d ago"`).
fn ago_secs(at_secs: i64, now_ms: i64) -> String {
    let s = ((now_ms - at_secs * 1000) / 1000).max(0);
    if s < 60 {
        "just now".into()
    } else if s < 3_600 {
        format!("{} min ago", s / 60)
    } else if s < 86_400 {
        format!("{} h ago", s / 3_600)
    } else {
        format!("{} d ago", s / 86_400)
    }
}

/// Exact `OtpAutofillSetting.kt::otpWarning()`.
fn otp_warning(s: &AppState) -> Option<String> {
    match autofill_state(s).selected() {
        OtpSource::Forwarding => match &s.forwarding {
            Forwarding::On {
                hint, confirmation, ..
            } => match hint {
                Some(ForwardingHint::TypedOtp { .. }) => Some(
                    "Mail forwarding · Last OTP wasn't auto-filled — check your Gmail filter"
                        .into(),
                ),
                None if confirmation.is_some() => {
                    Some("Mail forwarding · new confirmation in Gmail".into())
                }
                None => None,
            },
            _ => None,
        },
        OtpSource::Gmail => {
            let account = s.gmail_account.as_ref()?;
            if account.needs_reconnect {
                Some("Gmail · reconnect needed".into())
            } else if let Some(days) = account.days_left
                && days <= 2
            {
                let suffix = if days == 0 {
                    "<1 day".to_string()
                } else if days == 1 {
                    "1 day".to_string()
                } else {
                    format!("{days} days")
                };
                Some(format!("Gmail · Reconnect in {suffix}"))
            } else {
                None
            }
        }
    }
}

fn host(s: &AppState) -> SettingsHost {
    let autofill = autofill_state(s);
    SettingsHost {
        demo: s.is_demo(),
        rejected: false,
        live_updates: true,
        class_mode: true,
        assistant: true,
        http_engine: false,
        debuggable: cfg!(debug_assertions),
        otp_ready: autofill.background_sync_available(),
        otp_warning: if s.is_demo() { None } else { otp_warning(s) },
        dnd_access: true,
        live_promoted: true,
        semester: Some(s.full_semester_label()),
        vitian_available: !s.is_demo(),
        connected_apps: !s.is_demo(),
        proxy: !s.is_demo(),
    }
}

/// Renders a segmented group with optional title, trailing corner note, and bottom footer.
fn settings_group(
    sc: Scheme,
    key: String,
    title: Option<String>,
    note: Option<String>,
    footer: Option<String>,
    rows: Vec<El>,
) -> El {
    let mut g = col().key(key).w_full().gap(8.0);
    if title.is_some() || note.is_some() {
        let mut hdr = row().w_full().px(16.0).justify_between().center_y();
        hdr = hdr.child(
            text(title.unwrap_or_default())
                .sp(ty::TITLE_SMALL)
                .color(sc.primary),
        );
        if let Some(n) = note {
            hdr = hdr.child(text(n).sp(ty::LABEL_MEDIUM).color(sc.on_surface_variant));
        }
        g = g.child(hdr);
    }
    let count = rows.len();
    let mut stack = col().w_full().gap(2.0).radius(24.0).clip_rounded(24.0);
    for (idx, item) in rows.into_iter().enumerate() {
        let c = segmented_corners(idx, count, 24.0, 4.0);
        stack = stack.child(item.corners(c));
    }
    g = g.child(stack);
    if let Some(f) = footer {
        g = g.child(
            text(f)
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .wrap()
                .px(16.0),
        );
    }
    g
}

pub fn view(s: &AppState, page: SettingsPage, sc: Scheme) -> El {
    let rows = settings_rows(page, s.settings.clone(), host(s));
    let chevron = || lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant);
    let mut root = col()
        .key(format!("settings.page.{page:?}").to_lowercase())
        .w_full()
        .gap(16.0);
    if page == SettingsPage::Main {
        root = root.child(account_hero_card(s, sc));
        if let Some(needs) = needs_attention_card(s, sc) {
            root = root.child(needs);
        }
    }
    let mut title: Option<String> = None;
    let mut note: Option<String> = None;
    let mut footer: Option<String> = None;
    let mut group: Vec<El> = Vec::new();
    let mut gi = 0usize;

    let flush = |root: El,
                 title: &mut Option<String>,
                 note: &mut Option<String>,
                 footer: &mut Option<String>,
                 group: &mut Vec<El>,
                 gi: &mut usize|
     -> El {
        if group.is_empty() {
            *title = None;
            *note = None;
            *footer = None;
            return root;
        }
        let g = settings_group(
            sc,
            format!("settings.group.{gi}"),
            title.take(),
            note.take(),
            footer.take(),
            std::mem::take(group),
        );
        *gi += 1;
        root.child(g)
    };

    for r in rows {
        match r {
            SettingRow::Section {
                title: t,
                footer: f,
                note: n,
            } => {
                root = flush(
                    root,
                    &mut title,
                    &mut note,
                    &mut footer,
                    &mut group,
                    &mut gi,
                );
                title = t;
                note = n;
                footer = f;
            }
            SettingRow::Block { id } => {
                root = flush(
                    root,
                    &mut title,
                    &mut note,
                    &mut footer,
                    &mut group,
                    &mut gi,
                );
                root = root.child(block(s, id, sc));
            }
            SettingRow::Custom { id } => {
                if id == CustomRow::SignOut {
                    root = flush(
                        root,
                        &mut title,
                        &mut note,
                        &mut footer,
                        &mut group,
                        &mut gi,
                    );
                    root = root.child(sign_out_pill(s, sc));
                } else if id == CustomRow::LiveUpdateKinds {
                    if let Some(kinds) = live_update_kinds_row(s, sc) {
                        group.push(kinds);
                    }
                } else if id == CustomRow::AllowLiveUpdates {
                    if let Some(allow) = allow_live_updates_row(s, sc) {
                        group.push(allow);
                    }
                } else if id == CustomRow::DeveloperTiles {
                    let tile_title = if group.is_empty() { title.take() } else { None };
                    root = flush(
                        root,
                        &mut title,
                        &mut note,
                        &mut footer,
                        &mut group,
                        &mut gi,
                    );
                    if let Some(t) = tile_title {
                        root = root.child(text(t).sp(ty::TITLE_SMALL).color(sc.primary).px(16.0));
                    }
                    root = root.child(developer_tiles_row(sc));
                } else {
                    group.push(custom(s, id, sc));
                }
            }
            SettingRow::Switch {
                item,
                key,
                on,
                enabled,
                confirm,
            } => {
                let mut row_el = item_row_ex(sc, &item, on, enabled, Some(switch(sc, on, enabled)))
                    .role("switch")
                    .checked(on);
                if enabled {
                    row_el = row_el.focusable(true).press_scale(0.985).on_press(
                        move |s: &mut AppState, tx: &mut rune::Tx| {
                            if s.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            if !on && let Some(c) = &confirm {
                                s.active_dialog = Some(ActiveDialog::ConfirmSwitch {
                                    title: c.title.clone(),
                                    body: c.body.clone(),
                                    accept: c.accept.clone(),
                                    danger: c.danger,
                                    wait_s: c.wait_s,
                                    opened_at_ms: s.now_ms,
                                    key,
                                    next_value: true,
                                });
                            } else {
                                s.set_setting(SettingChange::Switch { key, value: !on });
                            }
                        },
                    );
                }
                group.push(row_el);
            }
            SettingRow::Number {
                item,
                key,
                value,
                shown,
                default_shown,
                note: num_note,
                min,
                max,
            } => {
                group.push(number_row(
                    sc,
                    &item,
                    key,
                    value,
                    shown,
                    default_shown,
                    num_note,
                    min,
                    max,
                ));
            }
            SettingRow::Link { item, to } => {
                let dest = to.clone();
                group.push(
                    item_row_ex(sc, &item, false, true, Some(chevron()))
                        .focusable(true)
                        .press_scale(0.985)
                        .on_press(move |s: &mut AppState| s.open_setting_link(&dest)),
                );
            }
            SettingRow::Page { item, page } => group.push(
                item_row_ex(sc, &item, false, true, Some(chevron()))
                    .focusable(true)
                    .press_scale(0.985)
                    .on_press(move |s: &mut AppState| s.push(SubScreen::Settings(page))),
            ),
            SettingRow::Action {
                item,
                action,
                enabled,
                helper,
                confirm,
            } => {
                group.push(action_row(sc, &item, action, enabled, helper, confirm));
            }
        }
    }
    flush(
        root,
        &mut title,
        &mut note,
        &mut footer,
        &mut group,
        &mut gi,
    )
}

/// `"Needs attention · N"` warning card on main Settings (`SettingsScreen.kt:106-115, 250-273`).
fn needs_attention_card(s: &AppState, sc: Scheme) -> Option<El> {
    struct Need {
        title: String,
        body: String,
        tag: &'static str,
        action: NeedAction,
    }
    #[derive(Clone, Copy)]
    enum NeedAction {
        OpenNotifications,
        OpenAccount,
        OpenVitian,
    }

    let autofill = autofill_state(s);
    let mut items: Vec<Need> = Vec::new();
    if s.settings.background_sync
        && autofill.background_sync_available()
        && let SyncHealth::Paused { reason } = &s.settings.sync_health
    {
        items.push(Need {
            title: "Check for changes".into(),
            body: format!("Paused: {}", reason.text()),
            tag: "sync",
            action: NeedAction::OpenNotifications,
        });
    }
    if !s.is_demo()
        && let Some(warn) = otp_warning(s)
    {
        items.push(Need {
            title: "OTP auto-fill".into(),
            body: warn,
            tag: "otp",
            action: NeedAction::OpenAccount,
        });
    }
    if !s.is_demo()
        && s.vitian
            .as_ref()
            .is_some_and(|v| matches!(v.status, VitianStatus::Expired { .. }))
    {
        items.push(Need {
            title: "VITian backup".into(),
            body: "Backup session expired — tap to renew".into(),
            tag: "vitian",
            action: NeedAction::OpenVitian,
        });
    }
    if items.is_empty() {
        return None;
    }

    let mut card = col()
        .key("settings.needs_you")
        .w_full()
        .pt(14.0)
        .pb(6.0)
        .radius(24.0)
        .fill(sc.warning.subtle)
        .child(
            text(format!("Needs attention · {}", items.len()))
                .sp(ty::LABEL_LARGE_EMPH)
                .color(sc.warning.base)
                .px(18.0)
                .pb(4.0),
        );
    for need in items {
        let act = need.action;
        card = card.child(
            row()
                .key(format!("settings.needs_you.{}", need.tag))
                .role("button")
                .label(need.title.clone())
                .focusable(true)
                .w_full()
                .px(18.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .press_scale(0.985)
                .on_press(move |s: &mut AppState| match act {
                    NeedAction::OpenNotifications => {
                        s.push(SubScreen::Settings(SettingsPage::Notifications))
                    }
                    NeedAction::OpenAccount => s.push(SubScreen::Account),
                    NeedAction::OpenVitian => s.push(SubScreen::VitianBackup),
                })
                .child(lucide(Icon::TriangleAlert, 20.0, sc.warning.base))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(need.title)
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(sc.warning.on_subtle)
                                .wrap(),
                        )
                        .child(
                            text(need.body)
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.warning.on_subtle.alpha(0.88))
                                .wrap(),
                        ),
                )
                .child(lucide(Icon::ChevronRight, 18.0, sc.warning.on_subtle)),
        );
    }
    Some(card)
}

fn mess_timings_summary(s: &AppState) -> String {
    let t = s.mess_timings;
    format!(
        "Breakfast {} · Lunch {} · Dinner {}",
        format_minutes(t[0].0),
        format_minutes(t[1].0),
        format_minutes(t[3].0),
    )
}

fn custom(s: &AppState, id: CustomRow, sc: Scheme) -> El {
    let chevron = || lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant);
    match id {
        CustomRow::Semester => {
            let sem_detail = s
                .semesters
                .as_ref()
                .and_then(|x| x.items.iter().find(|i| Some(&i.id) == x.selected.as_ref()))
                .map(|_| s.full_semester_label())
                .unwrap_or_else(|| "Not chosen".into());
            group_item_row_ex(
                sc,
                "settings.semester",
                "Semester",
                Some(sem_detail),
                Icon::CalendarRange,
                None,
                false,
                true,
                Some(chevron()),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| {
                s.semester_sheet_target = Some(SemesterTarget::Global);
            })
        }
        CustomRow::OtpAutofill => {
            let picked = autofill_state(s).selected();
            let warning = otp_warning(s);
            let detail = warning.clone().unwrap_or_else(|| match picked {
                OtpSource::Forwarding => match &s.forwarding {
                    Forwarding::Off { .. } => "Mail forwarding · Not set up yet".into(),
                    Forwarding::Waiting { .. } => {
                        "Mail forwarding · finish setting up in Gmail".into()
                    }
                    Forwarding::On { last_otp_at, .. } => match last_otp_at {
                        Some(at) => {
                            format!("Mail forwarding · last OTP {}", ago_secs(*at, s.now_ms))
                        }
                        None => "Mail forwarding".into(),
                    },
                },
                OtpSource::Gmail => match &s.gmail_account {
                    None => "Gmail · not connected yet".into(),
                    Some(account) => format!("Gmail · {}", account.email),
                },
            });
            let icon = if picked == OtpSource::Gmail {
                Icon::Mail
            } else {
                Icon::Forward
            };
            group_item_row_ex(
                sc,
                "settings.otp_autofill",
                "OTP auto-fill",
                Some(detail),
                icon,
                warning.as_ref().map(|_| sc.warning),
                false,
                true,
                Some(chevron()),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.open_otp_autofill_sheet();
            })
        }
        CustomRow::VitianBackup => {
            let status = s
                .vitian
                .as_ref()
                .map(|v| &v.status)
                .unwrap_or(&VitianStatus::Disconnected);
            let enabled = s.vitian.as_ref().is_some_and(|v| v.enabled);
            let detail = match status {
                VitianStatus::Disconnected => "Off · keeps refreshing without VTOP OTP",
                VitianStatus::AwaitingOtp { .. } => "Waiting for email code",
                VitianStatus::Connected { .. } => {
                    if enabled {
                        "Connected · backup active"
                    } else {
                        "Connected · paused"
                    }
                }
                VitianStatus::Expired { .. } => "Session expired · tap to renew",
            };
            let expired = matches!(status, VitianStatus::Expired { .. });
            let lit = enabled && matches!(status, VitianStatus::Connected { .. });
            group_item_row_ex(
                sc,
                "settings.vitian_backup",
                "VITian backup",
                Some(detail.into()),
                Icon::ShieldCheck,
                expired.then_some(sc.warning),
                lit,
                true,
                Some(chevron()),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| s.push(SubScreen::VitianBackup))
        }
        CustomRow::BackgroundSync => background_sync_block(s, sc),
        CustomRow::Connection => {
            let route_label = s
                .route_status
                .as_ref()
                .map(|r| r.chosen.display_name())
                .unwrap_or("Direct");
            let route_detail = match &s.route_status {
                Some(r) if !r.skipped.is_empty() => format!(
                    "{} · {} temporarily skipped",
                    r.chosen.display_name(),
                    r.skipped[0].route.display_name()
                ),
                Some(r) => match r.last_use {
                    Some(last) => format!(
                        "Last reached VTOP via {} · tap to change route",
                        last.route.display_name()
                    ),
                    None => "Use Data saver to shrink VTOP pages on slow networks".into(),
                },
                None => "Use Data saver to shrink VTOP pages on slow networks".into(),
            };
            let trailing = row()
                .center_y()
                .gap(8.0)
                .child(status_chip(route_label, sc.neutral, false, sc.card))
                .child(chevron());
            group_item_row_ex(
                sc,
                "settings.connection",
                "How the app reaches VTOP",
                Some(route_detail),
                Icon::Globe,
                None,
                false,
                true,
                Some(trailing),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| {
                s.push(SubScreen::Connection);
            })
        }
        CustomRow::AttendanceGuide => group_item_row_ex(
            sc,
            "settings.attendance_guide",
            "How the numbers work",
            Some("What each number means and when it can be off".into()),
            Icon::BookOpen,
            None,
            false,
            true,
            Some(chevron()),
        )
        .fill(sc.card)
        .focusable(true)
        .press_scale(0.985)
        .on_press(|s: &mut AppState| {
            s.push(SubScreen::AttendanceGuide);
        }),
        CustomRow::AllowLiveUpdates => allow_live_updates_row(s, sc).unwrap_or_else(el),
        CustomRow::LiveUpdateKinds => live_update_kinds_row(s, sc).unwrap_or_else(el),
        CustomRow::ClassMode => class_mode_block(s, sc),
        CustomRow::Assistant => assistant_block(s, sc),
        CustomRow::Calendar => calendar_block(s, sc),
        CustomRow::Appearance => appearance_block(s, sc),
        CustomRow::DownloadFolder => {
            let detail = match &s.settings.download_folder {
                DownloadFolder::Chosen { uri } if !uri.is_empty() => uri.clone(),
                _ => "Downloads/vitapmate".into(),
            };
            group_item_row_ex(
                sc,
                "settings.download_folder",
                "Download folder",
                Some(detail),
                Icon::Download,
                None,
                false,
                true,
                Some(chevron()),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| {
                s.set_setting(SettingChange::DownloadFolder {
                    value: DownloadFolder::Default,
                });
                s.show_toast(
                    "Download folder",
                    Some("Saving files to Downloads/vitapmate".into()),
                    ToastKind::Neutral,
                );
            })
        }
        CustomRow::MessTimings => group_item_row_ex(
            sc,
            "settings.mess_timings",
            "Mess timings",
            Some(mess_timings_summary(s)),
            Icon::Utensils,
            None,
            false,
            true,
            Some(chevron()),
        )
        .fill(sc.card)
        .focusable(true)
        .press_scale(0.985)
        .on_press(|s: &mut AppState| {
            s.active_dialog = Some(ActiveDialog::MessTimingsEditor);
        }),
        CustomRow::SignOut => sign_out_pill(s, sc),
        CustomRow::DeveloperOptions => developer_options_block(sc),
        CustomRow::DeveloperTiles => developer_tiles_row(sc),
        CustomRow::Server => {
            let server_detail = if s.dev_server_current.trim().is_empty() {
                "Default server".to_string()
            } else {
                s.dev_server_current.clone()
            };
            group_item_row_ex(
                sc,
                "settings.server",
                "Server",
                Some(server_detail),
                Icon::Server,
                None,
                false,
                true,
                Some(chevron()),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| {
                s.push(SubScreen::Server);
            })
        }
        CustomRow::ServerDevice => {
            let (detail, chip_label, chip_tone, removable) = if s.is_demo() {
                ("Not registered in demo mode", "Demo", sc.neutral, false)
            } else if let Some(dev) = &s.server_device {
                let is_reg = matches!(dev, vmate_domain::server::ServerDevice::Registered { .. });
                let d = if is_reg {
                    "Registered on server · receives forwarding & handovers"
                } else {
                    "Not registered on server yet"
                };
                (
                    d,
                    if is_reg { "Linked" } else { "Unlinked" },
                    if is_reg { sc.success } else { sc.neutral },
                    is_reg,
                )
            } else {
                (
                    "Manage this phone on the server",
                    "Account",
                    sc.neutral,
                    false,
                )
            };
            let mut trailing = row()
                .center_y()
                .gap(8.0)
                .child(status_chip(chip_label, chip_tone, false, sc.card));
            if removable {
                trailing = trailing.child(
                    button(
                        sc,
                        "dev.server_device.remove",
                        "Remove",
                        None,
                        ButtonKind::Tonal,
                    )
                    .on_press(|st: &mut AppState| {
                        st.active_dialog = Some(ActiveDialog::ConfirmDeleteServerDevice);
                    }),
                );
            } else {
                trailing = trailing.child(chevron());
            }
            group_item_row_ex(
                sc,
                "dev.server_device",
                "This phone on the server",
                Some(detail.into()),
                Icon::CircleUser,
                None,
                false,
                true,
                Some(trailing),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| {
                s.push(SubScreen::Account);
            })
        }
        CustomRow::Feedback => {
            let unread = s.feedback_unread;
            let detail = if unread > 0 {
                "You have a new reply".to_string()
            } else {
                "Report a bug or suggest an idea".to_string()
            };
            let trailing = if unread > 0 {
                row()
                    .gap(6.0)
                    .center_y()
                    .child(status_chip(
                        format!("{unread} new"),
                        sc.accent,
                        false,
                        sc.card,
                    ))
                    .child(chevron())
            } else {
                chevron()
            };
            group_item_row_ex(
                sc,
                "settings.feedback",
                "Feedback",
                Some(detail),
                Icon::MessageSquare,
                if unread > 0 { Some(sc.accent) } else { None },
                unread > 0,
                true,
                Some(trailing),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| s.push(SubScreen::Feedback))
        }
        CustomRow::About => group_item_row_ex(
            sc,
            "settings.about",
            "About",
            Some("Version 26.12.26-rune · What's new and credits".into()),
            Icon::Info,
            None,
            false,
            true,
            Some(chevron()),
        )
        .fill(sc.card)
        .focusable(true)
        .press_scale(0.985)
        .on_press(|s: &mut AppState| s.push(SubScreen::Updates)),
    }
}

/// Top-level `SettingRow::Block` renderer — handles every block type cleanly.
fn block(s: &AppState, id: CustomRow, sc: Scheme) -> El {
    match id {
        CustomRow::Appearance => appearance_block(s, sc),
        CustomRow::BackgroundSync => background_sync_block(s, sc),
        CustomRow::ClassMode => class_mode_block(s, sc),
        CustomRow::Assistant => assistant_block(s, sc),
        CustomRow::Calendar => calendar_block(s, sc),
        CustomRow::DeveloperOptions => developer_options_block(sc),
        CustomRow::SignOut => sign_out_pill(s, sc),
        other => list_group(
            sc,
            &format!("settings.block.{other:?}").to_lowercase(),
            None,
            vec![custom(s, other, sc)],
        ),
    }
}

/// Notifications → Check for changes card + Sync options (`BackgroundSyncSetting.kt`).
fn background_sync_block(s: &AppState, sc: Scheme) -> El {
    let available = autofill_state(s).background_sync_available();
    let on = s.settings.background_sync && available;
    let paused = match &s.settings.sync_health {
        SyncHealth::Paused { reason } if on => Some(reason.text()),
        _ => None,
    };
    let summary = if !available {
        "Set up OTP auto-fill first".to_string()
    } else if let Some(why) = &paused {
        format!("Paused: {why}")
    } else if on {
        let h = s.settings.sync_hours;
        if h == 1 {
            "Checks VTOP every hour and notifies you of changes".to_string()
        } else {
            format!("Checks VTOP every {h} hours and notifies you of changes")
        }
    } else {
        "Check VTOP in the background and notify you of updates".to_string()
    };

    let card_bg = if paused.is_some() {
        sc.warning.subtle
    } else if on {
        sc.accent.subtle
    } else {
        sc.surface_container_high
    };

    let mut toggle_row = group_item_row_ex(
        sc,
        "sync.toggle",
        "Check for changes",
        Some(summary),
        Icon::RefreshCw,
        paused.as_ref().map(|_| sc.warning),
        on,
        available,
        Some(switch(sc, on, available)),
    )
    .role("switch")
    .checked(on);
    if available {
        toggle_row = toggle_row.focusable(true).press_scale(0.985).on_press(
            move |s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                let next = !on;
                s.set_setting(SettingChange::BackgroundSync { value: next });
                if next {
                    s.set_setting(SettingChange::SyncHealth {
                        value: SyncHealth::OK,
                    });
                }
            },
        );
    }

    let mut hero = col()
        .key("settings.background_sync")
        .w_full()
        .py(6.0)
        .radius(24.0)
        .fill(card_bg)
        .child(toggle_row);
    if !available {
        hero = hero.child(
            row().w_full().px(16.0).pb(10.0).justify_end().child(
                button(
                    sc,
                    "sync.set_up_otp",
                    "Set up",
                    Some(Icon::Mail),
                    ButtonKind::Tonal,
                )
                .on_press(|s: &mut AppState| {
                    s.open_otp_autofill_sheet();
                }),
            ),
        );
    }

    // Sync options: How often + Tell me about
    let hour_choices = sync_hour_choices();
    let hour_selected = hour_choices
        .iter()
        .position(|c| c.hours == s.settings.sync_hours)
        .unwrap_or(2);
    let hour_opts: Vec<Choice> = hour_choices
        .iter()
        .map(|c| Choice::new(format!("{}", c.hours), c.label.clone(), None))
        .collect();

    let kinds_top = [
        (ChangeKind::Attendance, "Attendance"),
        (ChangeKind::Marks, "Marks"),
        (ChangeKind::Timetable, "Timetable"),
        (ChangeKind::Exams, "Exams"),
    ];
    let kinds_bottom = [
        (ChangeKind::Grades, "Grades"),
        (ChangeKind::Outing, "Outing"),
        (ChangeKind::Files, "Files"),
        (ChangeKind::Calendar, "Calendar"),
    ];

    let build_chip_row = |pairs: [(ChangeKind, &'static str); 4]| {
        let mut r = row().w_full().gap(6.0);
        for (kind, lbl) in pairs {
            let active = !s.settings.notify_off.contains(&kind);
            let mut chip = row()
                .key(format!("settings.notify.{}", lbl.to_lowercase()))
                .role("button")
                .label(lbl)
                .checked(active)
                .grow(1.0)
                .shrink()
                .h(34.0)
                .px(8.0)
                .gap(4.0)
                .center()
                .radius(12.0)
                .fill(if active {
                    sc.secondary_container
                } else {
                    sc.surface_container
                });
            if on {
                chip = chip.focusable(true).press_scale(0.95).on_press(
                    move |s: &mut AppState, tx: &mut rune::Tx| {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.set_setting(SettingChange::Notifies { kind, on: !active });
                    },
                );
            }
            if active {
                chip = chip.child(lucide(Icon::Check, 13.0, sc.on_secondary_container));
            }
            chip = chip.child(
                text(lbl)
                    .sp(ty::LABEL_MEDIUM)
                    .color(if active {
                        sc.on_secondary_container
                    } else {
                        sc.on_surface_variant
                    })
                    .truncate(),
            );
            r = r.child(chip);
        }
        r
    };

    let mut options_inner = col()
        .key("settings.sync_options")
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(24.0)
        .fill(sc.card)
        .child(
            text("How often")
                .sp(ty::LABEL_LARGE)
                .color(sc.on_surface_variant),
        )
        .child(connected_choice(
            sc,
            "settings.sync_hours",
            (sc.content_w - 32.0).max(200.0),
            hour_opts,
            hour_selected,
            false,
            |s: &mut AppState, i| {
                if !s.settings.background_sync || !autofill_state(s).background_sync_available() {
                    return;
                }
                let choices = sync_hour_choices();
                if let Some(c) = choices.get(i) {
                    s.set_setting(SettingChange::SyncHours { value: c.hours });
                }
            },
        ))
        .child(
            text("Tell me about")
                .sp(ty::LABEL_LARGE)
                .color(sc.on_surface_variant)
                .mt(4.0),
        )
        .child(build_chip_row(kinds_top))
        .child(build_chip_row(kinds_bottom));
    if !on {
        options_inner = options_inner.opacity(0.5);
    }

    let mut wrap = col().w_full().gap(10.0).child(hero).child(options_inner);
    if !on {
        wrap = wrap.child(
            text("Turn on Check for changes to get these")
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .px(16.0),
        );
    }
    wrap
}

/// Notifications → Live updates kind cards (`LiveUpdatesSetting.kt:72-130`).
fn live_update_kinds_row(s: &AppState, sc: Scheme) -> Option<El> {
    if !s.settings.live_updates {
        return None;
    }
    let mut cards = row()
        .key("settings.live_updates.kinds")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .fill(sc.card);
    for kind in LiveUpdateKind::ALL {
        let on = s.settings.live_update_enabled(kind);
        let icon = match kind {
            LiveUpdateKind::Timetable => Icon::CalendarClock,
            LiveUpdateKind::Exams => Icon::GraduationCap,
            LiveUpdateKind::Outings => Icon::MapPin,
        };
        let label = kind.label();
        let fill = if on {
            sc.accent.subtle
        } else {
            sc.surface_container_highest
        };
        let ink = if on {
            sc.accent.on_subtle
        } else {
            sc.on_surface_variant
        };
        let badge_bg = if on {
            sc.accent.base
        } else {
            sc.surface_container_low
        };
        let badge_fg = if on {
            sc.on_primary
        } else {
            sc.on_surface_variant
        };
        cards = cards.child(
            col()
                .key(format!("settings.live_updates.{kind:?}").to_lowercase())
                .role("button")
                .label(label.clone())
                .checked(on)
                .focusable(true)
                .grow(1.0)
                .shrink()
                .min_h(76.0)
                .px(8.0)
                .py(10.0)
                .gap(6.0)
                .center()
                .radius(if on { 22.0 } else { 12.0 })
                .fill(fill)
                .press_scale(0.95)
                .motion(springs::fast_spatial())
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.set_setting(SettingChange::LiveUpdate { kind, on: !on });
                })
                .child(
                    el().size(32.0, 32.0)
                        .radius(16.0)
                        .fill(badge_bg)
                        .center()
                        .child(lucide(icon, 16.0, badge_fg)),
                )
                .child(text(label).sp(ty::LABEL_LARGE).color(ink).truncate()),
        );
    }
    Some(cards)
}

fn allow_live_updates_row(_s: &AppState, _sc: Scheme) -> Option<El> {
    // Matches `LiveUpdatesSetting.kt:54-67`: only render warning row when not promotable.
    None
}

fn class_mode_block(s: &AppState, sc: Scheme) -> El {
    let on = s.settings.class_mode;
    let row_el = group_item_row_ex(
        sc,
        "settings.class_mode",
        "Silent in class",
        Some("Mute your phone automatically during scheduled classes".into()),
        Icon::Ban,
        None,
        on,
        true,
        Some(switch(sc, on, true)),
    )
    .fill(sc.card)
    .role("switch")
    .checked(on)
    .focusable(true)
    .press_scale(0.985)
    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
        if s.settings.haptics {
            tx.haptic(Haptic::Selection);
        }
        s.set_setting(SettingChange::ClassMode { value: !on });
    });
    list_group(
        sc,
        "settings.class_mode.group",
        Some("Class mode"),
        vec![row_el],
    )
}

fn calendar_block(s: &AppState, sc: Scheme) -> El {
    let on = s.settings.calendar_sync;
    let row_el = group_item_row_ex(
        sc,
        "settings.calendar_sync",
        "Sync to device calendar",
        Some("Keep classes and exam schedules mirrored in your calendar".into()),
        Icon::CalendarCheck,
        None,
        on,
        true,
        Some(switch(sc, on, true)),
    )
    .fill(sc.card)
    .role("switch")
    .checked(on)
    .focusable(true)
    .press_scale(0.985)
    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
        if s.settings.haptics {
            tx.haptic(Haptic::Selection);
        }
        s.set_setting(SettingChange::CalendarSync { value: !on });
    });
    list_group(
        sc,
        "settings.calendar.group",
        Some("Calendar"),
        vec![row_el],
    )
}

fn assistant_block(s: &AppState, sc: Scheme) -> El {
    let on = s.settings.assistant;
    let row_el = group_item_row_ex(
        sc,
        "settings.assistant",
        "Assistant",
        Some("Quick answers about your timetable, attendance and exams".into()),
        Icon::Sparkles,
        None,
        on,
        true,
        Some(switch(sc, on, true)),
    )
    .fill(sc.card)
    .role("switch")
    .checked(on)
    .focusable(true)
    .press_scale(0.985)
    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
        if s.settings.haptics {
            tx.haptic(Haptic::Selection);
        }
        s.set_setting(SettingChange::Assistant { value: !on });
    });
    list_group(
        sc,
        "settings.assistant.group",
        Some("Assistant"),
        vec![row_el],
    )
}

/// Developer options banner card (`DeveloperScreen.kt:173-186`).
fn developer_options_block(sc: Scheme) -> El {
    row()
        .key("dev.enabled")
        .role("switch")
        .label("Developer options")
        .checked(true)
        .focusable(true)
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(12.0)
        .center_y()
        .radius(24.0)
        .fill(sc.warning.subtle)
        .press_scale(0.985)
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.set_setting(SettingChange::DeveloperEnabled { value: false });
            s.pop();
        })
        .child(
            el().size(40.0, 40.0)
                .radius(14.0)
                .fill(sc.warning.base)
                .center()
                .child(lucide(Icon::SquareActivity, 20.0, sc.warning.subtle)),
        )
        .child(
            text("Developer options")
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.warning.on_subtle)
                .grow(1.0)
                .shrink(),
        )
        .child(switch(sc, true, true))
}

/// Developer Inspector & Share logs side-by-side tiles + quick links (`DeveloperScreen.kt:187-190`).
fn developer_tiles_row(sc: Scheme) -> El {
    let corners = [row_corners(0, 2, 24.0, 4.0), row_corners(1, 2, 24.0, 4.0)];
    let chevron = || lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant);
    let tiles = row()
        .key("dev.tiles")
        .w_full()
        .gap(2.0)
        .child(
            col()
                .key("dev.inspector")
                .role("button")
                .label("Inspector")
                .focusable(true)
                .grow(1.0)
                .shrink()
                .padding(16.0)
                .gap(10.0)
                .corners(corners[0])
                .fill(sc.card)
                .press_scale(0.97)
                .on_press(|s: &mut AppState| {
                    s.open_setting_link("inspector");
                })
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    42.0,
                    sc.accent.subtle,
                    lucide(Icon::SquareActivity, 20.0, sc.accent.on_subtle),
                ))
                .child(
                    text("Inspector")
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text("Flows and live state dump")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .wrap(),
                ),
        )
        .child(
            col()
                .key("dev.share_logs")
                .role("button")
                .label("Share logs")
                .focusable(true)
                .grow(1.0)
                .shrink()
                .padding(16.0)
                .gap(10.0)
                .corners(corners[1])
                .fill(sc.card)
                .press_scale(0.97)
                .on_press(|s: &mut AppState| {
                    let summary = format!(
                        "Vitap Mate Rune v26.12.26-rune · sem={} · demo={} · changes={}",
                        s.short_semester_label(),
                        s.is_demo(),
                        s.changes.len()
                    );
                    s.copy_text(&summary, "Diagnostics copied to clipboard");
                })
                .child(expressive_badge(
                    BadgeShape::Circle,
                    42.0,
                    sc.secondary_container,
                    lucide(Icon::Share2, 20.0, sc.on_secondary_container),
                ))
                .child(
                    text("Share logs")
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text("Copy diagnostic summary")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .wrap(),
                ),
        );

    let dev_links = list_group(
        sc,
        "dev.quick_links",
        None,
        vec![
            group_item_row_ex(
                sc,
                "dev.link.sync_history",
                "Sync history",
                Some("Every check and what changed".into()),
                Icon::History,
                None,
                false,
                true,
                Some(chevron()),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| s.open_setting_link("sync_history")),
            group_item_row_ex(
                sc,
                "dev.link.activity",
                "Activity",
                Some("What the app checked on VTOP".into()),
                Icon::ClipboardList,
                None,
                false,
                true,
                Some(chevron()),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| s.open_setting_link("activity.history")),
            group_item_row_ex(
                sc,
                "dev.link.connection",
                "Connection",
                Some("Direct vs Data saver route diagnostics".into()),
                Icon::Globe,
                None,
                false,
                true,
                Some(chevron()),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| s.open_setting_link("connection")),
            group_item_row_ex(
                sc,
                "dev.link.server",
                "Server",
                Some("Convex backend URL override".into()),
                Icon::Server,
                None,
                false,
                true,
                Some(chevron()),
            )
            .fill(sc.card)
            .focusable(true)
            .press_scale(0.985)
            .on_press(|s: &mut AppState| s.open_setting_link("server")),
        ],
    );

    col().w_full().gap(10.0).child(tiles).child(dev_links)
}

/// Visual 54dp mini-UI preview card for System / Light / Dark (`Appearance.kt:321-335`).
fn theme_preview_canvas(light: Scheme, dark: Scheme, mode: ThemeMode) -> El {
    let w = 96.0_f32;
    let h = 54.0_f32;
    let pad = 8.0_f32;
    let bar = 8.0_f32;
    let rect = |x: f32, y: f32, rw: f32, rh: f32| -> Vec<[f32; 2]> {
        vec![[x, y], [x + rw, y], [x + rw, y + rh], [x, y + rh]]
    };
    let draw_bars = |mut sh: Shape, scheme: Scheme, x_min: f32, x_max: f32| -> Shape {
        for r in 0..3 {
            let bw = (w - pad * 2.0) * if r == 0 { 0.55 } else { 1.0 };
            let x0 = pad.max(x_min);
            let x1 = (pad + bw).min(x_max);
            if x1 > x0 {
                let y = pad + (r as f32) * (bar + 4.0);
                let c = if r == 0 {
                    scheme.primary
                } else {
                    scheme.surface_container_high
                };
                sh = sh.fill(rect(x0, y, x1 - x0, bar), c);
            }
        }
        sh
    };
    let mut sh = Shape::new();
    match mode {
        ThemeMode::Light => {
            sh = sh.fill(rect(0.0, 0.0, w, h), light.background);
            sh = draw_bars(sh, light, 0.0, w);
        }
        ThemeMode::Dark => {
            sh = sh.fill(rect(0.0, 0.0, w, h), dark.background);
            sh = draw_bars(sh, dark, 0.0, w);
        }
        ThemeMode::System => {
            sh = sh.fill(rect(0.0, 0.0, w, h), light.background);
            sh = draw_bars(sh, light, 0.0, w * 0.58);
            // Diagonal right half for dark theme matching `Appearance.kt:333`.
            let diag = vec![[w * 0.62, 0.0], [w, 0.0], [w, h], [w * 0.38, h]];
            sh = sh.fill(diag, dark.background);
            sh = draw_bars(sh, dark, w * 0.50, w);
        }
    }
    el().w_full()
        .h(h)
        .radius(11.0)
        .clip_rounded(11.0)
        .child(canvas(sh.view_box(w, h)).w_full().h(h))
}

fn segment_label(sc: Scheme, icon: Icon, label: &str) -> El {
    row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            el().size(40.0, 40.0)
                .radius(20.0)
                .fill(sc.secondary_container)
                .center()
                .child(lucide(icon, 20.0, sc.on_secondary_container)),
        )
        .child(
            text(label.to_string())
                .sp(ty::BODY_LARGE)
                .color(sc.on_surface),
        )
}

/// Appearance block (`Appearance.kt` parity): Theme preview tiles, Pure black (disabled & dimmed in
/// light mode), Haptics, Display size, Colours with Cookie12 selected dots & capitalized save,
/// Theme Studio, and Tabs in the bar.
fn appearance_block(s: &AppState, sc: Scheme) -> El {
    appearance_block_inner(s, sc, true)
}

fn appearance_block_inner(s: &AppState, sc: Scheme, include_nav_links: bool) -> El {
    let light_preview = Scheme::resolve(s.palette, false, false, 2.0, sc.content_w, false);
    let dark_preview = Scheme::resolve(s.palette, true, s.pure_black, 2.0, sc.content_w, false);

    // 1. Theme preview tiles (keeping keys settings.theme.system / light / dark)
    let mut theme_row = row().w_full().gap(8.0);
    for (mode, id, label) in [
        (ThemeMode::System, "system", "System"),
        (ThemeMode::Light, "light", "Light"),
        (ThemeMode::Dark, "dark", "Dark"),
    ] {
        let selected = s.settings.theme_mode == mode;
        let mut tile = col()
            .key(format!("settings.theme.{id}"))
            .role("button")
            .label(if mode == ThemeMode::System {
                "Follow the system"
            } else {
                label
            })
            .checked(selected)
            .focusable(true)
            .grow(1.0)
            .shrink()
            .padding(8.0)
            .gap(7.0)
            .center()
            .radius(16.0)
            .fill(sc.surface_container_high)
            .border(
                2.0,
                if selected {
                    sc.primary
                } else {
                    Color::TRANSPARENT
                },
            )
            .press_scale(0.96)
            .motion(springs::default_spatial())
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.set_setting(SettingChange::ThemeMode { value: mode });
            })
            .child(theme_preview_canvas(light_preview, dark_preview, mode))
            .child(text(label).sp(ty::LABEL_MEDIUM).color(if selected {
                sc.on_surface
            } else {
                sc.on_surface_variant
            }));
        if selected {
            tile = tile.child(
                el().absolute(4.0, 4.0)
                    .size(20.0, 20.0)
                    .radius(10.0)
                    .fill(sc.primary)
                    .border(2.0, sc.card)
                    .center()
                    .child(lucide(Icon::Check, 11.0, sc.on_primary)),
            );
        }
        theme_row = theme_row.child(tile);
    }
    let theme_seg = col()
        .key("settings.theme.row")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .fill(sc.card)
        .child(segment_label(sc, Icon::Sun, "Theme"))
        .child(theme_row);

    // 2. Pure black — disabled and dimmed to 50% in light mode (`Appearance.kt:164-173`)
    let pure = s.pure_black;
    let dark_mode = sc.dark;
    let mut pure_black_row = group_item_row_ex(
        sc,
        "settings.pure_black",
        "Pure black",
        Some(
            if dark_mode {
                "Black backgrounds, for OLED screens"
            } else {
                "Only in dark theme"
            }
            .into(),
        ),
        Icon::Moon,
        None,
        pure && dark_mode,
        dark_mode,
        Some(switch(sc, pure, dark_mode)),
    )
    .fill(sc.card)
    .role("switch")
    .checked(pure);
    if dark_mode {
        pure_black_row = pure_black_row.focusable(true).press_scale(0.985).on_press(
            move |s: &mut AppState, tx: &mut rune::Tx| {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                let next = !pure;
                s.pure_black = next;
                s.set_setting(SettingChange::PureBlack { value: next });
            },
        );
    }

    // 3. Haptics
    let haptics_on = s.settings.haptics;
    let haptics_row = group_item_row_ex(
        sc,
        "settings.haptics",
        "Haptics",
        None,
        Icon::Zap,
        None,
        haptics_on,
        true,
        Some(switch(sc, haptics_on, true)),
    )
    .fill(sc.card)
    .role("switch")
    .checked(haptics_on)
    .focusable(true)
    .press_scale(0.985)
    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
        let next = !haptics_on;
        s.set_setting(SettingChange::Haptics { value: next });
        if next {
            tx.haptic(Haptic::Selection);
        }
    });

    // 4. Display size (`display_size_choices()` labels, keys settings.display_size.system/90/100/110)
    let size_choices = display_size_choices();
    let size_selected = size_choices
        .iter()
        .position(|c| c.percent == s.settings.display_size)
        .unwrap_or(0);
    let size_opts: Vec<Choice> = size_choices
        .iter()
        .map(|c| {
            let k: &'static str = match c.percent {
                0 => "system",
                90 => "90",
                100 => "100",
                _ => "110",
            };
            Choice::new(k, c.label.clone(), None)
        })
        .collect();
    let display_seg = col()
        .key("settings.display_size.row")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .fill(sc.card)
        .child(segment_label(sc, Icon::Search, "Display size"))
        .child(connected_choice(
            sc,
            "settings.display_size",
            (sc.content_w - 32.0).max(200.0),
            size_opts,
            size_selected,
            false,
            |s: &mut AppState, i| {
                let choices = display_size_choices();
                if let Some(c) = choices.get(i) {
                    s.set_setting(SettingChange::DisplaySize { value: c.percent });
                }
            },
        ));

    // 0. Design style preset strip (`Appearance.kt:72-97`)
    let style_presets: &[(&str, &str, Color, Option<&str>)] = &[
        ("default", "Expressive", sc.primary, None),
        (
            "pixel",
            "Pixel",
            Color::srgb(0x4F46E5),
            Some(r#"{"v":1,"preset":"pixel"}"#),
        ),
        (
            "liquid_glass",
            "Liquid Glass",
            Color::srgb(0x0EA5E9),
            Some(r#"{"v":1,"preset":"liquid_glass"}"#),
        ),
        (
            "atmosphere",
            "Atmosphere",
            Color::srgb(0x8B5CF6),
            Some(r#"{"v":1,"preset":"atmosphere"}"#),
        ),
    ];
    let active_design = s.settings.design_config.as_deref();
    let active_preset_label = style_presets
        .iter()
        .find(|(_, _, _, cfg)| *cfg == active_design)
        .map(|(_, label, _, _)| *label)
        .unwrap_or("Custom");
    let mut style_row = row().w_full().gap(10.0).scroll_x().scroll_x_wheel(true);
    for &(id, label, swatch, cfg_json) in style_presets {
        let on = cfg_json == active_design;
        let cfg_owned = cfg_json.map(str::to_string);
        style_row = style_row.child(
            col()
                .key(format!("settings.design_style.{id}"))
                .role("button")
                .label(label)
                .checked(on)
                .focusable(true)
                .w(104.0)
                .padding(10.0)
                .gap(6.0)
                .center()
                .radius(16.0)
                .fill(if on {
                    sc.primary_container
                        .alpha(if sc.dark { 0.45 } else { 0.22 })
                } else {
                    sc.surface_container_high
                })
                .border(2.0, if on { sc.primary } else { Color::TRANSPARENT })
                .press_scale(0.96)
                .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                    if st.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    st.set_setting(SettingChange::DesignConfig {
                        value: cfg_owned.clone(),
                    });
                })
                .child(
                    el().size(32.0, 22.0)
                        .radius(9.0)
                        .fill(swatch.alpha(0.22))
                        .center()
                        .child(el().size(14.0, 8.0).radius(4.0).fill(swatch)),
                )
                .child(
                    text(label)
                        .sp(ty::LABEL_SMALL)
                        .color(if on {
                            sc.primary
                        } else {
                            sc.on_surface_variant
                        })
                        .truncate(),
                ),
        );
    }
    let design_style_seg = col()
        .key("settings.design_style.row")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .fill(sc.card)
        .child(segment_label(sc, Icon::Sparkles, "Design style"))
        .child(style_row);

    // 5. Colours — 48dp two-tone PaletteDots (`Appearance.kt:283-286`), Cookie12 (Burst) when selected!
    let mut swatches = row().w_full().gap(8.0);
    for pal in AppPaletteId::ALL {
        let on = s.palette == pal;
        let pal_sc = Scheme::resolve(pal, sc.dark, false, 2.0, sc.content_w, false);
        let two_tone = col()
            .size(48.0, 48.0)
            .radius(if on { 16.0 } else { 24.0 })
            .clip_rounded(if on { 16.0 } else { 24.0 })
            .fill(pal_sc.surface_container_high)
            .child(el().w_full().h(24.0).fill(pal_sc.primary))
            .child(
                el().w_full()
                    .h(24.0)
                    .pb(5.0)
                    .center()
                    .child(el().size(10.0, 10.0).radius(5.0).fill(pal_sc.accent.base)),
            );
        let mut dot = el().size(52.0, 52.0).center().child(if on {
            expressive_badge(BadgeShape::Burst, 52.0, sc.primary.alpha(0.18), two_tone)
        } else {
            two_tone
        });
        if on {
            dot = dot.child(
                el().absolute(32.0, 0.0)
                    .size(20.0, 20.0)
                    .radius(10.0)
                    .fill(sc.primary)
                    .border(2.0, sc.card)
                    .center()
                    .child(lucide(Icon::Check, 11.0, sc.on_primary)),
            );
        }
        swatches = swatches.child(
            col()
                .key(format!("settings.palette.{}", pal.label().to_lowercase()))
                .role("button")
                .label(pal.label())
                .checked(on)
                .focusable(true)
                .grow(1.0)
                .shrink()
                .py(8.0)
                .center()
                .gap(6.0)
                .radius(16.0)
                .press_scale(0.95)
                .motion(springs::default_spatial())
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.palette = pal;
                    // Save capitalized palette name ("Graphite", "Indigo", "Ocean", "Violet")
                    // matching Kotlin `Appearance.kt`.
                    s.set_setting(SettingChange::ColorChoice {
                        value: Some(pal.label().to_string()),
                    });
                })
                .child(dot)
                .child(text(pal.label()).sp(ty::LABEL_MEDIUM).color(if on {
                    sc.on_surface
                } else {
                    sc.on_surface_variant
                })),
        );
    }
    let colours_seg = col()
        .key("settings.colours.row")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .fill(sc.card)
        .child(segment_label(sc, Icon::Palette, "Colours"))
        .child(swatches);

    // 6. Theme Studio row (`Appearance.kt:101-108`)
    let studio_row = group_item_row_ex(
        sc,
        "settings.theme_studio",
        "Theme Studio",
        Some(format!(
            "{active_preset_label} · Mix surfaces, glass, pixel & atmospheres"
        )),
        Icon::Sparkles,
        None,
        false,
        true,
        Some(lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant)),
    )
    .fill(sc.card)
    .focusable(true)
    .press_scale(0.985)
    .on_press(|s: &mut AppState| s.push(SubScreen::ThemeStudio));

    // 7. Tabs in the bar row (`Appearance.kt:253-261` + `BarPreview`)
    let active_tab_ids = s.nav_tab_ids();
    let tabs_detail = active_tab_ids
        .iter()
        .filter_map(|id| tab_choice(id).map(|c| c.label))
        .collect::<Vec<_>>()
        .join(", ");
    let tabs_row = row()
        .key("settings.tabs")
        .role("button")
        .label(format!("Tabs in the bar, {tabs_detail}"))
        .focusable(true)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(14.0)
        .center_y()
        .fill(sc.card)
        .press_scale(0.985)
        .on_press(|s: &mut AppState| s.push(SubScreen::Tabs))
        .child(
            el().size(40.0, 40.0)
                .radius(20.0)
                .fill(sc.secondary_container)
                .center()
                .child(lucide(Icon::LayoutGrid, 20.0, sc.on_secondary_container)),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Tabs in the bar")
                        .sp(ty::BODY_LARGE)
                        .color(sc.on_surface),
                )
                .child(
                    text(tabs_detail)
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant)
                        .wrap(),
                )
                .child(row().mt(5.0).child(bar_preview(&active_tab_ids, sc))),
        )
        .child(lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant));

    let mut rows = vec![design_style_seg];
    if include_nav_links {
        rows.push(studio_row);
    }
    rows.extend([
        theme_seg,
        pure_black_row,
        haptics_row,
        display_seg,
        colours_seg,
    ]);
    if include_nav_links {
        rows.push(tabs_row);
    }
    list_group(sc, "settings.appearance", None, rows)
}

/// Lavender account hero card at top of Settings (`ProfileHeader.kt` parity).
fn account_hero_card(s: &AppState, sc: Scheme) -> El {
    let profile_name = s
        .profile
        .as_ref()
        .map(|p| p.name.trim())
        .filter(|n| !n.is_empty());
    let username = s
        .username
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty());
    let title = profile_name.or(username).unwrap_or("…").to_string();
    let initial = profile_name
        .and_then(|n| n.chars().next())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| s.avatar_initial());
    let regno = s
        .profile
        .as_ref()
        .map(|p| p.registration_number.trim())
        .filter(|r| !r.is_empty() && username.is_none_or(|u| !r.eq_ignore_ascii_case(u)));
    let sem = s.full_semester_label();
    let sub_line = match regno {
        Some(r) if !sem.is_empty() => format!("{r} · {sem}"),
        Some(r) => r.to_string(),
        None => sem,
    };

    let (chip_label, chip_tone) = if s.otp_prompt.is_some() {
        ("OTP waiting", sc.danger)
    } else if username.is_none() && !s.is_demo() {
        ("Not signed in", sc.warning)
    } else {
        ("Signed in", sc.success)
    };

    let avatar_face = if let Some(img) = s.active_avatar_image() {
        el().size(78.0, 78.0)
            .radius(39.0)
            .clip_rounded(39.0)
            .fill(sc.primary_container)
            .center()
            .child(
                text(initial)
                    .sp(ty::HEADLINE_MEDIUM_EMPH)
                    .color(sc.on_primary_container),
            )
            .child(
                el().key("settings.avatar.photo")
                    .absolute(0.0, 0.0)
                    .size(78.0, 78.0)
                    .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
            )
    } else {
        expressive_badge(
            BadgeShape::Cookie9,
            78.0,
            sc.primary_container,
            text(initial)
                .sp(ty::HEADLINE_MEDIUM_EMPH)
                .color(sc.on_primary_container),
        )
    };
    let avatar = el()
        .key("settings.avatar")
        .role("button")
        .label("Change profile photo")
        .focusable(true)
        .size(78.0, 78.0)
        .press_scale(0.95)
        .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
            if st.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            st.toast = None;
            st.avatar_sheet_open = true;
        })
        .child(avatar_face)
        .child(
            el().absolute(54.0, 52.0)
                .size(28.0, 28.0)
                .radius(14.0)
                .fill(sc.accent.base)
                .border(2.5, sc.accent.subtle)
                .center()
                .child(lucide(Icon::Camera, 14.0, sc.background)),
        );

    let mut info = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(title.clone())
            .sp(ty::TITLE_LARGE_EMPH)
            .color(sc.on_surface)
            .wrap()
            .max_lines(2),
    );
    if profile_name.is_some()
        && let Some(user) = username
    {
        info = info.child(
            text(user.to_string())
                .sp(ty::LABEL_LARGE)
                .color(sc.accent.on_subtle)
                .truncate(),
        );
    }
    if !sub_line.is_empty() {
        info = info.child(
            text(sub_line.clone())
                .sp(ty::BODY_MEDIUM)
                .color(sc.accent.on_subtle)
                .truncate(),
        );
    }
    info = info.child(
        row()
            .mt(6.0)
            .child(status_chip(chip_label, chip_tone, false, sc.card)),
    );

    row()
        .key("settings.account_hero")
        .role("button")
        .label(format!(
            "{title}, {sub_line}, {chip_label}, Open profile and mentor"
        ))
        .focusable(true)
        .w_full()
        .pl(18.0)
        .pr(14.0)
        .py(18.0)
        .gap(16.0)
        .center_y()
        .radius(28.0)
        .clip_rounded(28.0)
        .fill(sc.accent.subtle)
        .press_scale(0.985)
        .on_press(|s: &mut AppState| s.push(SubScreen::Profile))
        .child(
            expressive_badge(BadgeShape::Cookie9, 156.0, sc.accent.base.alpha(0.14), el())
                .absolute(sc.content_w - 110.0, -24.0),
        )
        .child(avatar)
        .child(info)
        .child(lucide(Icon::ChevronRight, 20.0, sc.accent.on_subtle))
}

/// Full-width rose-red sign-out pill at bottom of Settings (`SettingsScreen.kt:277-301`).
/// Opens `ActiveDialog::ConfirmSignOut` for real accounts; switches directly to Login in demo.
fn sign_out_pill(s: &AppState, sc: Scheme) -> El {
    let demo = s.is_demo();
    let label = if demo {
        "Sign in with VTOP"
    } else {
        "Sign out"
    };
    row()
        .key("settings.sign_out")
        .role("button")
        .label(label)
        .focusable(true)
        .w_full()
        .h(56.0)
        .radius(28.0)
        .fill(sc.danger.base)
        .center()
        .gap(8.0)
        .press_scale(0.97)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            if demo {
                s.sign_out();
            } else {
                s.active_dialog = Some(ActiveDialog::ConfirmSignOut);
            }
        })
        .child(lucide(
            if demo { Icon::LogIn } else { Icon::LogOut },
            18.0,
            sc.background,
        ))
        .child(text(label).sp(ty::TITLE_SMALL_EMPH).color(sc.background))
}

/// All 18 pinnable bottom-bar features matching `shell/src/vitapmate/Features.kt::tabChoices`.
#[derive(Clone, Copy)]
struct TabChoice {
    id: &'static str,
    label: &'static str,
    icon: Icon,
}

const TAB_CHOICES: [TabChoice; 18] = [
    TabChoice {
        id: "timetable",
        label: "Timetable",
        icon: Icon::CalendarDays,
    },
    TabChoice {
        id: "attendance",
        label: "Attendance",
        icon: Icon::UserCheck,
    },
    TabChoice {
        id: "coursepage",
        label: "Course page",
        icon: Icon::BookOpen,
    },
    TabChoice {
        id: "exams",
        label: "Exams",
        icon: Icon::CalendarClock,
    },
    TabChoice {
        id: "marks",
        label: "Marks",
        icon: Icon::ChartColumn,
    },
    TabChoice {
        id: "grades",
        label: "Grades",
        icon: Icon::GraduationCap,
    },
    TabChoice {
        id: "calendar",
        label: "Calendar",
        icon: Icon::Calendar,
    },
    TabChoice {
        id: "outing",
        label: "Outing",
        icon: Icon::DoorOpen,
    },
    TabChoice {
        id: "biometric",
        label: "Biometric",
        icon: Icon::Fingerprint,
    },
    TabChoice {
        id: "mess",
        label: "Mess",
        icon: Icon::Utensils,
    },
    TabChoice {
        id: "docs",
        label: "Docs",
        icon: Icon::Files,
    },
    TabChoice {
        id: "profile",
        label: "Profile",
        icon: Icon::CircleUser,
    },
    TabChoice {
        id: "vtop",
        label: "VTOP",
        icon: Icon::Globe,
    },
    TabChoice {
        id: "mess_or_exams",
        label: "Mess or exams",
        icon: Icon::Utensils,
    },
    TabChoice {
        id: "community",
        label: "Community",
        icon: Icon::Shapes,
    },
    TabChoice {
        id: "inbox",
        label: "Changes",
        icon: Icon::Bell,
    },
    TabChoice {
        id: "more",
        label: "More",
        icon: Icon::LayoutGrid,
    },
    TabChoice {
        id: "settings",
        label: "Settings",
        icon: Icon::Settings,
    },
];

fn tab_choice(id: &str) -> Option<TabChoice> {
    TAB_CHOICES.iter().copied().find(|c| c.id == id)
}

fn tab_ordinal(i: usize) -> String {
    match i {
        0 => "1st".into(),
        1 => "2nd".into(),
        2 => "3rd".into(),
        n => format!("{}th", n + 1),
    }
}

/// Compact pill preview of the active bottom-bar icons (`TabsScreen.kt::BarPreview`).
fn bar_preview(ids: &[String], sc: Scheme) -> El {
    let mut r = row()
        .px(10.0)
        .py(5.0)
        .gap(12.0)
        .radius(14.0)
        .fill(sc.surface_container_high)
        .center_y();
    for id in ids {
        if let Some(c) = tab_choice(id) {
            r = r.child(lucide(c.icon, 15.0, sc.on_surface));
        }
    }
    r
}

fn bar_stage_skeleton_row(width_frac: f32, sc: Scheme) -> El {
    let bar_w = (sc.content_w - 110.0).max(120.0);
    row()
        .w_full()
        .h(40.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(14.0)
        .fill(sc.surface_container)
        .child(
            el().size(22.0, 22.0)
                .radius(11.0)
                .fill(sc.surface_container_highest),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(5.0)
                .child(
                    el().w((bar_w * width_frac).max(40.0))
                        .h(7.0)
                        .radius(3.5)
                        .fill(sc.surface_container_highest),
                )
                .child(
                    el().w((bar_w * (width_frac - 0.28).max(0.2)).max(28.0))
                        .h(7.0)
                        .radius(3.5)
                        .fill(sc.surface_container_highest.alpha(0.6)),
                ),
        )
}

/// Interactive live bottom-bar preview (`TabsPreview.kt::BarStage`).
fn bar_stage(s: &AppState, sc: Scheme) -> El {
    let visible = s.visible_nav_tabs();
    let active_idx = visible
        .iter()
        .position(|t| t.id == s.active_tab_id)
        .unwrap_or(0);
    let active_title = visible
        .get(active_idx)
        .map(|t| t.label.clone())
        .unwrap_or_else(|| "More".into());

    let mut preview_bar = row()
        .w_full()
        .h(58.0)
        .padding(5.0)
        .radius(29.0)
        .fill(sc.surface_container_high)
        .border(1.0, sc.outline_variant.alpha(0.5))
        .center_y();
    for (idx, item) in visible.iter().enumerate() {
        let active = idx == active_idx;
        let fg = if active {
            sc.on_primary_container
        } else {
            sc.on_surface_variant
        };
        let pick_id = item.id.clone();
        preview_bar = preview_bar.child(
            col()
                .key(format!("settings.tabs.preview.{}", item.id))
                .role("tab")
                .label(item.label.clone())
                .checked(active)
                .focusable(true)
                .grow(1.0)
                .shrink()
                .h_full()
                .center()
                .gap(2.0)
                .radius(24.0)
                .fill(if active {
                    sc.primary_container.alpha(0.85)
                } else {
                    Color::TRANSPARENT
                })
                .press_scale(0.95)
                .motion(springs::fast_spatial())
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.active_tab_id = pick_id.clone();
                })
                .child(lucide(item.icon, 19.0, fg))
                .child(
                    text(item.label.clone())
                        .sp(if active {
                            ty::NAV_LABEL_ACTIVE
                        } else {
                            ty::NAV_LABEL
                        })
                        .color(fg)
                        .truncate(),
                ),
        );
    }

    let phone_stage = col()
        .w_full()
        .h(192.0)
        .px(12.0)
        .pt(12.0)
        .pb(6.0)
        .justify_between()
        .radius(20.0)
        .clip_rounded(20.0)
        .fill(sc.background)
        .border(1.0, sc.outline_variant)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    text(active_title)
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(sc.on_surface)
                        .truncate(),
                )
                .child(bar_stage_skeleton_row(0.70, sc))
                .child(bar_stage_skeleton_row(0.52, sc)),
        )
        .child(
            col()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(preview_bar)
                .child(
                    el().w(64.0)
                        .h(3.0)
                        .radius(1.5)
                        .fill(sc.on_surface.alpha(0.4)),
                ),
        );

    section_card(sc, "settings.tabs.preview")
        .gap(10.0)
        .child(
            row()
                .w_full()
                .px(4.0)
                .justify_between()
                .center_y()
                .child(
                    text("Live preview")
                        .sp(ty::TITLE_SMALL)
                        .color(sc.on_surface),
                )
                .child(
                    text("Tap the bar to try it")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant),
                ),
        )
        .child(phone_stage)
}

/// Tabs in the bar customizer (`TabsScreen.kt` + `TabsPreview.kt` full parity).
pub fn tabs_view(s: &AppState, sc: Scheme) -> El {
    let tabs = nav_tabs_normalize(s.nav_tab_ids());
    let max = NAV_TABS_MAX;
    let full = tabs.len() >= max;
    let demo = s.is_demo();
    let default_tabs = Settings::default().nav_tabs;
    let is_default = tabs == default_tabs;

    let mut root = col()
        .key("settings.tabs")
        .w_full()
        .gap(14.0)
        .child(bar_stage(s, sc));

    // Inline Undo banner after removing a tab or resetting
    if let Some(prev) = s.tabs_undo.clone() {
        let prev_for_undo = prev.clone();
        root = root.child(
            row()
                .key("settings.tabs.undo")
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .radius(18.0)
                .fill(sc.secondary_container)
                .motion(springs::fast_spatial())
                .child(lucide(Icon::Undo2, 18.0, sc.on_secondary_container))
                .child(
                    text("Tab bar updated")
                        .sp(ty::LABEL_LARGE)
                        .color(sc.on_secondary_container)
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    row()
                        .key("settings.tabs.undo.btn")
                        .role("button")
                        .label("Undo")
                        .focusable(true)
                        .px(12.0)
                        .py(6.0)
                        .radius(14.0)
                        .fill(sc.primary)
                        .press_scale(0.95)
                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                            if s.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            s.tabs_undo = None;
                            s.set_setting(SettingChange::NavTabs {
                                ids: prev_for_undo.clone(),
                            });
                            s.show_toast("Restored tabs", None, ToastKind::Neutral);
                        })
                        .child(text("Undo").sp(ty::LABEL_MEDIUM_SEMI).color(sc.on_primary)),
                )
                .child(
                    el().key("settings.tabs.undo.dismiss")
                        .role("button")
                        .label("Dismiss")
                        .focusable(true)
                        .size(28.0, 28.0)
                        .radius(14.0)
                        .center()
                        .on_press(|s: &mut AppState| s.tabs_undo = None)
                        .child(lucide(Icon::X, 15.0, sc.on_secondary_container)),
                ),
        );
    }

    // "In the bar" header + pips + count + Reset button
    let tabs_for_reset = tabs.clone();
    let in_bar_header = row()
        .w_full()
        .px(16.0)
        .gap(8.0)
        .center_y()
        .child(
            text("In the bar")
                .sp(ty::TITLE_SMALL)
                .color(sc.primary)
                .grow(1.0)
                .shrink(),
        )
        .child(el().w((max as f32) * 10.0).child(pips(
            max,
            tabs.len(),
            sc.primary,
            sc.surface_container_highest,
        )))
        .child(
            text(format!("{} of {max}", tabs.len()))
                .sp(ty::nums(ty::LABEL_MEDIUM))
                .color(sc.on_surface_variant),
        )
        .child(
            row()
                .key("settings.tabs.reset")
                .role("button")
                .label("Reset")
                .focusable(!is_default)
                .disabled(is_default)
                .px(10.0)
                .py(5.0)
                .gap(5.0)
                .center_y()
                .radius(14.0)
                .fill(if is_default {
                    Color::TRANSPARENT
                } else {
                    sc.secondary_container
                })
                .opacity(if is_default { 0.45 } else { 1.0 })
                .press_scale(0.95)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    let def = Settings::default().nav_tabs;
                    if tabs_for_reset == def {
                        return;
                    }
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.tabs_undo = Some(tabs_for_reset.clone());
                    if !def.iter().any(|t| t == &s.active_tab_id)
                        && let Some(first) = def.first()
                    {
                        s.active_tab_id = first.clone();
                    }
                    let summary = def
                        .iter()
                        .filter_map(|id| tab_choice(id).map(|c| c.label))
                        .collect::<Vec<_>>()
                        .join(", ");
                    s.set_setting(SettingChange::NavTabs { ids: def });
                    s.show_toast("Tabs reset", Some(summary), ToastKind::Neutral);
                })
                .child(lucide(
                    Icon::RotateCcw,
                    14.0,
                    if is_default {
                        sc.on_surface_variant
                    } else {
                        sc.on_secondary_container
                    },
                ))
                .child(
                    text("Reset")
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(if is_default {
                            sc.on_surface_variant
                        } else {
                            sc.on_secondary_container
                        }),
                ),
        );

    // Current bar rows + empty dashed slots
    let empty_slots = max.saturating_sub(tabs.len());
    let total_rows = tabs.len() + empty_slots;
    let mut bar_stack = col().w_full().gap(2.0).radius(24.0).clip_rounded(24.0);

    for (i, id) in tabs.iter().enumerate() {
        let Some(choice) = tab_choice(id) else {
            continue;
        };
        let locked = id == NAV_TABS_MORE;
        let current = s.active_tab_id == *id;
        let corners = segmented_corners(i, total_rows, 24.0, 4.0);
        let can_left = i > 0;
        let can_right = i + 1 < tabs.len();

        let tabs_l = tabs.clone();
        let id_l = id.clone();
        let left_btn = el()
            .key(format!("settings.tab.{id}.up"))
            .role("button")
            .label(format!("Move {} left", choice.label))
            .focusable(can_left)
            .disabled(!can_left)
            .size(34.0, 34.0)
            .radius(17.0)
            .fill(if can_left {
                sc.surface_container_high
            } else {
                Color::TRANSPARENT
            })
            .opacity(if can_left { 1.0 } else { 0.35 })
            .center()
            .press_scale(0.92)
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if !can_left {
                    return;
                }
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                let next = nav_tabs_move(tabs_l.clone(), id_l.clone(), i as i32 - 1);
                if next != tabs_l {
                    s.set_setting(SettingChange::NavTabs { ids: next });
                }
            })
            .child(lucide(Icon::ChevronLeft, 17.0, sc.on_surface_variant));

        let tabs_r = tabs.clone();
        let id_r = id.clone();
        let right_btn = el()
            .key(format!("settings.tab.{id}.down"))
            .role("button")
            .label(format!("Move {} right", choice.label))
            .focusable(can_right)
            .disabled(!can_right)
            .size(34.0, 34.0)
            .radius(17.0)
            .fill(if can_right {
                sc.surface_container_high
            } else {
                Color::TRANSPARENT
            })
            .opacity(if can_right { 1.0 } else { 0.35 })
            .center()
            .press_scale(0.92)
            .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if !can_right {
                    return;
                }
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                let next = nav_tabs_move(tabs_r.clone(), id_r.clone(), i as i32 + 1);
                if next != tabs_r {
                    s.set_setting(SettingChange::NavTabs { ids: next });
                }
            })
            .child(lucide(Icon::ChevronRight, 17.0, sc.on_surface_variant));

        let trailing_btn = if locked {
            el().key(format!("settings.tab.{id}.locked"))
                .label("More can't be removed")
                .size(34.0, 34.0)
                .center()
                .child(lucide(Icon::Lock, 17.0, sc.on_surface_variant.alpha(0.6)))
        } else {
            let tabs_rm = tabs.clone();
            let id_rm = id.clone();
            let lbl_rm = choice.label;
            el().key(format!("settings.tab.{id}.remove"))
                .role("button")
                .label(format!("Remove {lbl_rm}"))
                .focusable(true)
                .size(34.0, 34.0)
                .radius(17.0)
                .fill(sc.danger.subtle)
                .center()
                .press_scale(0.92)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    let next = nav_tabs_remove(tabs_rm.clone(), id_rm.clone());
                    if next == tabs_rm {
                        return;
                    }
                    s.tabs_undo = Some(tabs_rm.clone());
                    if s.active_tab_id == id_rm
                        && let Some(fallback) = next.get(i.min(next.len().saturating_sub(1)))
                    {
                        s.active_tab_id = fallback.clone();
                    }
                    s.set_setting(SettingChange::NavTabs { ids: next });
                    s.show_toast(format!("Removed {lbl_rm}"), None, ToastKind::Neutral);
                })
                .child(lucide(Icon::Minus, 16.0, sc.danger.base))
        };

        let pick_id = id.clone();
        let tab_row = row()
            .key(format!("settings.tab.{id}"))
            .w_full()
            .min_h(64.0)
            .px(14.0)
            .py(10.0)
            .gap(10.0)
            .center_y()
            .corners(corners)
            .fill(sc.card)
            .motion(springs::default_spatial())
            .child(
                row()
                    .role("button")
                    .label(choice.label)
                    .focusable(true)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(12.0)
                    .center_y()
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.active_tab_id = pick_id.clone();
                    })
                    .child(
                        el().size(40.0, 40.0)
                            .radius(14.0)
                            .fill(if current {
                                sc.accent.subtle
                            } else {
                                sc.secondary_container
                            })
                            .center()
                            .child(lucide(
                                choice.icon,
                                20.0,
                                if current {
                                    sc.accent.on_subtle
                                } else {
                                    sc.on_secondary_container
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
                                text(choice.label)
                                    .sp(ty::BODY_LARGE)
                                    .color(sc.on_surface)
                                    .truncate(),
                            )
                            .child(
                                text(if locked {
                                    format!("{} · always stays", tab_ordinal(i))
                                } else {
                                    format!("{} in the bar", tab_ordinal(i))
                                })
                                .sp(ty::BODY_SMALL)
                                .color(sc.on_surface_variant)
                                .truncate(),
                            ),
                    ),
            )
            .child(
                row()
                    .gap(4.0)
                    .center_y()
                    .child(left_btn)
                    .child(right_btn)
                    .child(trailing_btn),
            );
        bar_stack = bar_stack.child(tab_row);
    }

    for slot in 0..empty_slots {
        let corners = segmented_corners(tabs.len() + slot, total_rows, 24.0, 4.0);
        bar_stack = bar_stack.child(
            row()
                .key(format!("settings.tabs.empty.{slot}"))
                .w_full()
                .min_h(54.0)
                .px(18.0)
                .gap(12.0)
                .center_y()
                .corners(corners)
                .fill(sc.surface_container_low)
                .border(1.5, sc.outline_variant)
                .child(lucide(Icon::Plus, 16.0, sc.on_surface_variant))
                .child(
                    text("Empty slot · add a tab below")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant),
                ),
        );
    }

    root = root.child(
        col()
            .w_full()
            .gap(8.0)
            .child(in_bar_header)
            .child(bar_stack)
            .child(
                text("More always stays: it holds everything else. Long-press the bar anywhere to come back here.")
                    .sp(ty::BODY_SMALL)
                    .color(sc.on_surface_variant)
                    .wrap()
                    .px(16.0),
            ),
    );

    // Available tabs to add
    let available: Vec<TabChoice> = TAB_CHOICES
        .iter()
        .copied()
        .filter(|c| !tabs.iter().any(|t| t == c.id) && !(demo && c.id == "vtop"))
        .collect();
    let smart = available.iter().copied().find(|c| c.id == "mess_or_exams");
    let tiles: Vec<TabChoice> = available
        .iter()
        .copied()
        .filter(|c| c.id != "mess_or_exams")
        .collect();

    let mut add_section = col().w_full().gap(8.0).child(
        row()
            .w_full()
            .px(16.0)
            .pt(6.0)
            .justify_between()
            .center_y()
            .child(text("Add to the bar").sp(ty::TITLE_SMALL).color(sc.primary))
            .child(
                text(if available.is_empty() {
                    "All in the bar".to_string()
                } else {
                    format!("{} available", available.len())
                })
                .sp(ty::nums(ty::LABEL_MEDIUM))
                .color(sc.on_surface_variant),
            ),
    );

    if full && !available.is_empty() {
        add_section = add_section.child(
            row()
                .key("settings.tabs.full")
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(8.0)
                .center_y()
                .radius(16.0)
                .fill(sc.warning.subtle)
                .child(lucide(Icon::Info, 16.0, sc.warning.on_subtle))
                .child(
                    text("The bar is full. Remove a tab to add another.")
                        .sp(ty::BODY_SMALL)
                        .color(sc.warning.on_subtle)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        );
    }

    // SmartCard for "mess_or_exams"
    if let Some(smart_choice) = smart {
        let tabs_add = tabs.clone();
        let enabled = !full;
        add_section = add_section.child(
            row()
                .key("settings.add.mess_or_exams")
                .w_full()
                .padding(14.0)
                .gap(12.0)
                .center_y()
                .radius(24.0)
                .fill(sc.accent.subtle)
                .opacity(if enabled { 1.0 } else { 0.55 })
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    44.0,
                    sc.accent.base.alpha(0.18),
                    lucide(Icon::Utensils, 20.0, sc.accent.base),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .gap(6.0)
                                .center_y()
                                .child(
                                    text(smart_choice.label)
                                        .sp(ty::TITLE_MEDIUM)
                                        .color(sc.accent.on_subtle)
                                        .truncate(),
                                )
                                .child(
                                    row()
                                        .h(18.0)
                                        .px(6.0)
                                        .gap(3.0)
                                        .center_y()
                                        .radius(9.0)
                                        .fill(sc.accent.base)
                                        .child(lucide(Icon::Sparkles, 10.0, sc.accent.subtle))
                                        .child(
                                            text("SMART")
                                                .sp(ty::NAV_LABEL_ACTIVE)
                                                .color(sc.accent.subtle),
                                        ),
                                ),
                        )
                        .child(
                            text("Shows Exams from 1 hour before a paper, and your mess menu the rest of the time.")
                                .sp(ty::BODY_SMALL)
                                .color(sc.accent.on_subtle.alpha(0.85))
                                .wrap(),
                        ),
                )
                .child(
                    el().key("settings.add.mess_or_exams.add")
                        .role("button")
                        .label("Add Mess or exams")
                        .focusable(enabled)
                        .disabled(!enabled)
                        .size(38.0, 38.0)
                        .radius(19.0)
                        .fill(if enabled {
                            sc.primary
                        } else {
                            sc.surface_container_highest
                        })
                        .center()
                        .press_scale(0.92)
                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                            if !enabled {
                                return;
                            }
                            let next = nav_tabs_add(tabs_add.clone(), "mess_or_exams".into());
                            if next == tabs_add {
                                return;
                            }
                            if s.settings.haptics {
                                tx.haptic(Haptic::Selection);
                            }
                            s.tabs_undo = None;
                            s.active_tab_id = "mess_or_exams".into();
                            s.set_setting(SettingChange::NavTabs { ids: next });
                        })
                        .child(lucide(
                            Icon::Plus,
                            18.0,
                            if enabled {
                                sc.on_primary
                            } else {
                                sc.on_surface_variant
                            },
                        )),
                ),
        );
    }

    // 3-column AddTile grid for remaining available tabs
    if !tiles.is_empty() {
        let enabled = !full;
        let mut grid = col()
            .key("settings.tabs.add_grid")
            .w_full()
            .gap(2.0)
            .radius(24.0)
            .clip_rounded(24.0);
        for chunk in tiles.chunks(3) {
            let mut r = row().w_full().gap(2.0);
            for c in chunk {
                let tabs_add = tabs.clone();
                let id_s = c.id.to_string();
                let tile = el()
                    .key(format!("settings.add.{}", c.id))
                    .role("button")
                    .label(format!("Add {}", c.label))
                    .focusable(enabled)
                    .disabled(!enabled)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .radius(8.0)
                    .fill(sc.card)
                    .opacity(if enabled { 1.0 } else { 0.4 })
                    .press_scale(0.96)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if !enabled {
                            return;
                        }
                        let next = nav_tabs_add(tabs_add.clone(), id_s.clone());
                        if next == tabs_add {
                            return;
                        }
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.tabs_undo = None;
                        s.active_tab_id = id_s.clone();
                        s.set_setting(SettingChange::NavTabs { ids: next });
                    })
                    .child(
                        col()
                            .w_full()
                            .px(6.0)
                            .pt(16.0)
                            .pb(12.0)
                            .gap(8.0)
                            .items_center()
                            .child(expressive_badge(
                                BadgeShape::Cookie7,
                                46.0,
                                sc.secondary_container,
                                lucide(c.icon, 22.0, sc.on_secondary_container),
                            ))
                            .child(
                                text(c.label)
                                    .sp(ty::LABEL_LARGE)
                                    .color(sc.on_surface)
                                    .align(Align::Center)
                                    .truncate()
                                    .w_full(),
                            ),
                    )
                    .child(
                        el().absolute(8.0, 8.0)
                            .size(20.0, 20.0)
                            .radius(10.0)
                            .fill(sc.accent.subtle)
                            .center()
                            .child(lucide(Icon::Plus, 12.0, sc.accent.on_subtle)),
                    );
                r = r.child(tile);
            }
            for _ in chunk.len()..3 {
                r = r.child(el().grow(1.0).shrink().min_w(0.0));
            }
            grid = grid.child(r);
        }
        add_section = add_section.child(grid);
    }

    root.child(add_section)
}

/// Theme Studio (`ThemeStudioScreen.kt`): live theme preview card + interactive Design Lab +
/// full Appearance controls + Reset.
pub fn theme_studio_view(s: &AppState, sc: Scheme) -> El {
    let preview_tabs = [
        ("Timetable", Icon::Calendar),
        ("Attendance", Icon::GraduationCap),
        ("More", Icon::LayoutGrid),
    ];
    let mut mini_bar = row()
        .key("theme_studio.mini_nav")
        .px(6.0)
        .py(5.0)
        .gap(4.0)
        .radius(999.0)
        .fill(sc.surface_container_high)
        .border(1.0, sc.outline_variant.alpha(0.45));
    for (idx, (lbl, ic)) in preview_tabs.iter().enumerate() {
        let active = s.theme_studio_preview_tab == idx;
        let mut pill = row()
            .key(format!("theme_studio.mini_nav.{idx}"))
            .role("button")
            .label(*lbl)
            .focusable(true)
            .h(38.0)
            .px(12.0)
            .gap(6.0)
            .center()
            .radius(999.0)
            .press_scale(0.95)
            .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                if st.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                st.theme_studio_preview_tab = idx;
            });
        if active {
            pill = pill
                .fill(sc.primary_container)
                .child(lucide(*ic, 16.0, sc.on_primary_container))
                .child(
                    text(*lbl)
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.on_primary_container),
                );
        } else {
            pill = pill.child(lucide(*ic, 16.0, sc.on_surface_variant));
        }
        mini_bar = mini_bar.child(pill);
    }

    let preview = col()
        .key("theme_studio.preview")
        .w_full()
        .padding(14.0)
        .gap(12.0)
        .radius(24.0)
        .fill(sc.surface_container)
        .border(1.0, sc.outline_variant.alpha(0.55))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Live preview")
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.on_surface_variant),
                )
                .child(status_chip(s.palette.label(), sc.accent, false, sc.card)),
        )
        .child(
            col()
                .w_full()
                .padding(14.0)
                .gap(8.0)
                .radius(20.0)
                .fill(sc.card)
                .child(
                    text("CSE3002 · Artificial Intelligence")
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(sc.on_surface)
                        .truncate(),
                )
                .child(
                    text("AB1-304 · Next in 12 min")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(status_chip("86.4%", sc.success, true, sc.card))
                        .child(status_chip("Safe · +3", sc.accent, false, sc.card))
                        .child(el().grow(1.0))
                        .child(
                            text("Slot A1")
                                .sp(ty::LABEL_MEDIUM)
                                .color(sc.on_surface_variant),
                        ),
                ),
        )
        .child(row().w_full().justify_center().child(mini_bar));

    // Interactive Design Lab (`ThemeStudioScreen.kt:623`)
    let chip_labels = ["Theory", "Lab", "All"];
    let mut chip_row = row().w_full().gap(8.0).center_y();
    for (idx, lbl) in chip_labels.iter().enumerate() {
        let sel = s.theme_studio_lab_chip == idx;
        chip_row = chip_row.child(
            el().key(format!("theme_studio.lab.chip.{idx}"))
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
                .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                    if st.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    st.theme_studio_lab_chip = idx;
                })
                .child(text(*lbl).sp(ty::LABEL_MEDIUM_SEMI).color(if sel {
                    sc.on_primary_container
                } else {
                    sc.on_surface_variant
                })),
        );
    }
    chip_row = chip_row.child(el().grow(1.0)).child(
        el().key("theme_studio.lab.switch")
            .role("switch")
            .label("Preview switch")
            .focusable(true)
            .press_scale(0.96)
            .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
                if st.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                st.theme_studio_lab_switch = !st.theme_studio_lab_switch;
            })
            .child(switch(sc, s.theme_studio_lab_switch, true)),
    );

    let progress_pct = (s.theme_studio_lab_progress * 100.0).round() as i32;
    let lab = section_card(sc, "theme_studio.lab")
        .gap(12.0)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(
                    text("Interactive Design Lab")
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text("Test semantic controls under your active theme.")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    button(
                        sc,
                        "theme_studio.lab.primary",
                        "Primary",
                        None,
                        ButtonKind::Filled,
                    )
                    .grow(1.0)
                    .on_press(|st: &mut AppState| {
                        st.show_toast(
                            "Primary pressed",
                            Some("Toast rendered with active theme".into()),
                            ToastKind::Success,
                        );
                    }),
                )
                .child(
                    button(
                        sc,
                        "theme_studio.lab.tonal",
                        "Spark",
                        Some(Icon::Sparkles),
                        ButtonKind::Tonal,
                    )
                    .grow(1.0)
                    .on_press(|st: &mut AppState| {
                        st.theme_studio_lab_progress = if st.theme_studio_lab_progress >= 0.90 {
                            0.35
                        } else {
                            (st.theme_studio_lab_progress + 0.15).min(1.0)
                        };
                    }),
                )
                .child(
                    button(
                        sc,
                        "theme_studio.lab.outline",
                        "Outline",
                        None,
                        ButtonKind::Outlined,
                    )
                    .grow(1.0)
                    .on_press(|st: &mut AppState| {
                        st.show_toast("Outline pressed", None, ToastKind::Neutral);
                    }),
                ),
        )
        .child(chip_row)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .child(
                            text("Progress")
                                .sp(ty::LABEL_MEDIUM)
                                .color(sc.on_surface_variant),
                        )
                        .child(
                            text(format!("{progress_pct}%"))
                                .sp(ty::LABEL_MEDIUM_SEMI)
                                .color(sc.accent.base),
                        ),
                )
                .child(progress_bar(
                    "theme_studio.lab.progress",
                    s.theme_studio_lab_progress,
                    8.0,
                    sc.accent.base,
                    sc.surface_container_high,
                )),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .padding(14.0)
                        .gap(4.0)
                        .radius(18.0)
                        .fill(sc.success.subtle)
                        .child(
                            text("89.2%")
                                .sp(ty::HEADLINE_SMALL_EMPH)
                                .color(sc.success.on_subtle),
                        )
                        .child(
                            text("Attendance")
                                .sp(ty::LABEL_MEDIUM)
                                .color(sc.success.on_subtle.alpha(0.85)),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .padding(14.0)
                        .gap(4.0)
                        .radius(18.0)
                        .fill(sc.accent.subtle)
                        .child(
                            text("9.14")
                                .sp(ty::HEADLINE_SMALL_EMPH)
                                .color(sc.accent.on_subtle),
                        )
                        .child(
                            text("CGPA")
                                .sp(ty::LABEL_MEDIUM)
                                .color(sc.accent.on_subtle.alpha(0.85)),
                        ),
                ),
        );

    let reset = row().w_full().justify_end().child(
        button(
            sc,
            "theme_studio.reset",
            "Reset defaults",
            Some(Icon::RotateCcw),
            ButtonKind::Tonal,
        )
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.palette = AppPaletteId::Graphite;
            s.pure_black = false;
            s.set_setting(SettingChange::ThemeMode {
                value: ThemeMode::System,
            });
            s.set_setting(SettingChange::ColorChoice {
                value: Some("Graphite".into()),
            });
            s.set_setting(SettingChange::PureBlack { value: false });
            s.set_setting(SettingChange::DisplaySize { value: 100 });
            s.show_toast("Theme reset to defaults", None, ToastKind::Neutral);
        }),
    );

    col()
        .key("theme-studio")
        .w_full()
        .gap(14.0)
        .child(preview)
        .child(appearance_block_inner(s, sc, false))
        .child(lab)
        .child(reset)
}

fn guide_mark(n: u8, sc: Scheme) -> El {
    el().size(20.0, 20.0)
        .radius(10.0)
        .fill(sc.primary_container)
        .center()
        .child(
            text(format!("{n}"))
                .sp(ty::LABEL_SMALL)
                .color(sc.on_primary_container),
        )
}

fn guide_dot(tone: Tone, hollow: bool) -> El {
    let base = el().size(10.0, 10.0).radius(5.0);
    if hollow {
        base.border(1.5, tone.base)
    } else {
        base.fill(tone.base)
    }
}

fn guide_skip_strip(sc: Scheme) -> El {
    let mut dots = row().gap(3.0).center_y();
    for _ in 0..8 {
        dots = dots.child(guide_dot(sc.success, false));
    }
    dots = dots.child(text("…").sp(ty::LABEL_SMALL).color(sc.on_surface_variant));
    for _ in 0..2 {
        dots = dots.child(guide_dot(sc.danger, false));
    }
    dots = dots.child(el().w(4.0));
    for _ in 0..5 {
        dots = dots.child(guide_dot(sc.success, true));
    }
    dots = dots.child(guide_dot(sc.danger, true));

    col().w_full().mt(4.0).gap(4.0).child(dots).child(
        text("Attended and missed so far, then 5 skips that keep 75%. The 6th doesn't.")
            .sp(ty::LABEL_SMALL)
            .color(sc.on_surface_variant)
            .wrap(),
    )
}

fn guide_explained(
    n: u8,
    title: &str,
    body: &str,
    math: Option<&str>,
    visual: Option<El>,
    sc: Scheme,
) -> El {
    let mut content = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(title.to_string())
                .sp(ty::TITLE_SMALL)
                .color(sc.on_surface),
        )
        .child(
            text(body.to_string())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap(),
        );
    if let Some(m) = math {
        content = content.child(
            el().mt(2.0)
                .px(12.0)
                .py(8.0)
                .radius(12.0)
                .fill(sc.surface_container_high)
                .child(
                    text(m.to_string())
                        .sp(ty::nums(ty::BODY_SMALL))
                        .color(sc.on_surface)
                        .wrap(),
                ),
        );
    }
    if let Some(v) = visual {
        content = content.child(v);
    }
    row()
        .w_full()
        .gap(12.0)
        .child(el().pt(2.0).child(guide_mark(n, sc)))
        .child(content)
}

fn guide_off_reason(icon: Icon, body: &str, sc: Scheme) -> El {
    row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            el().size(36.0, 36.0)
                .radius(18.0)
                .fill(sc.secondary_container)
                .center()
                .child(lucide(icon, 18.0, sc.on_secondary_container)),
        )
        .child(
            text(body.to_string())
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
}

/// Full attendance guide screen matching `features/attendance/.../AttendanceGuide.kt`.
pub fn attendance_guide_view(_s: &AppState, sc: Scheme) -> El {
    let warning_card = row()
        .key("attendance.guide.warning")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .radius(26.0)
        .fill(sc.warning.subtle)
        .child(el().pt(2.0).child(lucide(Icon::TriangleAlert, 22.0, sc.warning.on_subtle)))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text("Estimates only, not official")
                        .sp(ty::TITLE_MEDIUM)
                        .color(sc.warning.on_subtle),
                )
                .child(
                    text("The app works these numbers out from VTOP's attendance, your timetable and the academic calendar. They can be wrong. Check VTOP before you skip a class. The app isn't responsible for attendance you lose by relying on them.")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.warning.on_subtle)
                        .wrap(),
                ),
        );

    let example_card = section_card(sc, "attendance.guide.example")
        .gap(12.0)
        .child(
            text("An example course")
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.on_surface),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text("92%")
                        .sp(ty::nums(ty::DISPLAY_SMALL))
                        .color(sc.on_surface),
                )
                .child(guide_mark(1, sc))
                .child(el().grow(1.0).shrink())
                .child(
                    text("22/24")
                        .sp(ty::nums(ty::TITLE_MEDIUM))
                        .color(sc.on_surface_variant),
                )
                .child(guide_mark(2, sc))
                .child(
                    text("· 1 not posted")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant),
                )
                .child(guide_mark(3, sc)),
        )
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    el().px(12.0)
                        .py(4.0)
                        .radius(999.0)
                        .fill(sc.success.subtle)
                        .child(
                            text("Can skip 5")
                                .sp(ty::LABEL_LARGE)
                                .color(sc.success.on_subtle),
                        ),
                )
                .child(guide_mark(4, sc)),
        )
        .child(
            row()
                .flex_wrap()
                .gap(6.0)
                .center_y()
                .child(text("16 left ·").sp(ty::BODY_MEDIUM).color(sc.on_surface))
                .child(guide_mark(5, sc))
                .child(
                    text("8 to spare ·")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface),
                )
                .child(guide_mark(6, sc))
                .child(text("95% max").sp(ty::BODY_MEDIUM).color(sc.on_surface))
                .child(guide_mark(7, sc)),
        );

    let numbers_card = section_card(sc, "attendance.guide.numbers")
        .gap(16.0)
        .child(
            text("What each number means")
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.on_surface),
        )
        .child(guide_explained(
            1,
            "92%",
            "VTOP's own percentage. VTOP rounds up, so 74.5% shows as 75%. The app checks 75% against the exact figure, so a course showing 75% can still say Attend 1.",
            None,
            None,
            sc,
        ))
        .child(guide_explained(
            2,
            "22/24",
            "Classes VTOP has posted, attended out of held. On duty counts as attended.",
            None,
            None,
            sc,
        ))
        .child(guide_explained(
            3,
            "1 not posted",
            "Classes already held that VTOP hasn't posted yet. The app can't know whether you went, so it still counts them as open.",
            None,
            None,
            sc,
        ))
        .child(guide_explained(
            4,
            "Can skip 5",
            "Classes you can miss in a row and stay at 75% or above. Below 75% it reads Attend 2, the classes in a row you need to get back. Don't skip means the next miss takes you below 75%.",
            Some("22 ÷ 29 = 75.9%     22 ÷ 30 = 73.3%"),
            Some(guide_skip_strip(sc)),
            sc,
        ))
        .child(guide_explained(
            5,
            "16 left",
            "Classes still to come, from your timetable and the academic calendar. Holidays, exam days and Sundays don't count. Today's classes count until they start.",
            None,
            None,
            sc,
        ))
        .child(guide_explained(
            6,
            "8 to spare",
            "How many of the 17 open classes you can miss and still finish at 75% or above. Below 75% it reads 3 needed. Short of 75% means attending every open class won't get you there.",
            Some("(22 + 9) ÷ (24 + 17) = 75.6%"),
            None,
            sc,
        ))
        .child(guide_explained(
            7,
            "95% max",
            "Where you finish if you attend every open class.",
            Some("(22 + 17) ÷ (24 + 17) = 95.1%"),
            None,
            sc,
        ));

    let labs_card = section_card(sc, "attendance.guide.labs")
        .gap(10.0)
        .child(
            text("Labs")
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.on_surface),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(el().pt(2.0).child(lucide(Icon::FlaskConical, 20.0, sc.on_surface_variant)))
                .child(
                    text("VTOP counts each two-period lab session as 2 classes. The percentage and Can skip use VTOP's count. Left and to spare count whole sessions. Labs stop at the lab FAT.")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        );

    let off_card = section_card(sc, "attendance.guide.off")
        .gap(12.0)
        .child(
            text("Where it can be off")
                .sp(ty::TITLE_MEDIUM_EMPH)
                .color(sc.on_surface),
        )
        .child(guide_off_reason(
            Icon::RotateCcw,
            "A day that follows another day's timetable, such as a Saturday running Monday's classes.",
            sc,
        ))
        .child(guide_off_reason(
            Icon::CalendarX,
            "A holiday announced after the academic calendar, or one VTOP adds late.",
            sc,
        ))
        .child(guide_off_reason(
            Icon::CalendarClock,
            "The college counting attendance only up to a cut-off date before an exam, not every class.",
            sc,
        ))
        .child(guide_off_reason(
            Icon::Ban,
            "Cancelled, extra or rescheduled classes.",
            sc,
        ))
        .child(guide_off_reason(
            Icon::Clock,
            "Attendance posted late, or corrected by the faculty afterwards.",
            sc,
        ))
        .child(guide_off_reason(
            Icon::RefreshCw,
            "Saved data is older than VTOP. Pull down to refresh for the latest numbers.",
            sc,
        ));

    col()
        .key("attendance.guide")
        .w_full()
        .gap(12.0)
        .child(warning_card)
        .child(example_card)
        .child(numbers_card)
        .child(labs_card)
        .child(off_card)
}

/// Full `OtpAutofillSheet.kt` + `ForwardingContent.kt` + `ForwardingSetup.kt` modal bottom sheet.
pub fn otp_autofill_sheet(s: &AppState, sc: Scheme) -> El {
    use vmate_domain::forwarding::{ConfirmBy, SetupStep};

    let selected = autofill_state(s).selected();
    let sel_idx = if selected == OtpSource::Gmail { 0 } else { 1 };
    let busy = s.forwarding_busy;

    let mut root = col()
        .key("otp_autofill.sheet")
        .w_full()
        .gap(14.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("OTP auto-fill")
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(sc.on_surface),
                )
                .child(status_chip(
                    if selected == OtpSource::Forwarding {
                        "Mail forwarding"
                    } else {
                        "Gmail"
                    },
                    sc.accent,
                    false,
                    sc.surface_container_low,
                )),
        )
        .child(connected_choice(
            sc,
            "otp_autofill.choice",
            (sc.content_w - 4.0).max(240.0),
            vec![
                Choice {
                    key: "gmail".into(),
                    label: "Gmail".into(),
                    icon: Some(Icon::Mail),
                    badge: None,
                },
                Choice {
                    key: "forwarding".into(),
                    label: "Mail forwarding".into(),
                    icon: Some(Icon::Forward),
                    badge: None,
                },
            ],
            sel_idx,
            false,
            |st: &mut AppState, i| {
                let next = if i == 0 {
                    OtpSource::Gmail
                } else {
                    OtpSource::Forwarding
                };
                st.set_setting(SettingChange::OtpSource { value: Some(next) });
            },
        ))
        .child(
            text("Only the selected option fills in VTOP OTPs. Your other setup stays saved if you switch back.")
                .sp(ty::BODY_SMALL)
                .color(sc.on_surface_variant)
                .wrap(),
        );

    if let Some(err) = &s.forwarding_error {
        root = root.child(
            row()
                .w_full()
                .padding(12.0)
                .gap(8.0)
                .radius(14.0)
                .fill(sc.danger.subtle)
                .center_y()
                .child(lucide(Icon::TriangleAlert, 16.0, sc.danger.base))
                .child(
                    text(err.clone())
                        .sp(ty::BODY_SMALL)
                        .color(sc.danger.on_subtle)
                        .grow(1.0)
                        .wrap(),
                ),
        );
    }

    if selected == OtpSource::Gmail {
        let gmail_card = match &s.gmail_account {
            Some(acc) => section_card(sc, "otp_autofill.gmail")
                .gap(8.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(
                            text(acc.email.clone())
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(sc.on_surface),
                        )
                        .child(status_chip("Connected", sc.success, false, sc.card)),
                )
                .child(
                    text("Reads only VTOP OTP emails directly from your Gmail inbox.")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .wrap(),
                ),
            None => section_card(sc, "otp_autofill.gmail.off")
                .gap(8.0)
                .child(
                    text("Gmail isn't connected on this build yet")
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text("Use Mail forwarding for instant automatic OTP fill across VTOP sign-ins and background sync — no Google OAuth permissions needed.")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .wrap(),
                ),
        };
        return root.child(gmail_card);
    }

    // Mail forwarding flow (`ForwardingContent.kt` + `ForwardingSetup.kt`)
    match &s.forwarding {
        Forwarding::Off { .. } => {
            let intro = section_card(sc, "forwarding.intro")
                .gap(12.0)
                .child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .center_y()
                        .child(expressive_badge(
                            BadgeShape::Cookie9,
                            48.0,
                            sc.accent.subtle,
                            lucide(Icon::Forward, 22.0, sc.accent.base),
                        ))
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .gap(2.0)
                                .child(
                                    text("Forward only VTOP OTPs")
                                        .sp(ty::TITLE_MEDIUM_EMPH)
                                        .color(sc.on_surface),
                                )
                                .child(
                                    text("Create a private forwarding address in Gmail so Vitap Mate fills OTPs automatically.")
                                        .sp(ty::BODY_SMALL)
                                        .color(sc.on_surface_variant)
                                        .wrap(),
                                ),
                        ),
                )
                .child(
                    button(
                        sc,
                        "forwarding.setup",
                        if busy { "Setting up…" } else { "Set up mail forwarding" },
                        Some(Icon::Forward),
                        ButtonKind::Filled,
                    )
                    .w_full()
                    .disabled(busy || s.is_demo())
                    .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
                        if st.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        st.forwarding_setup_now();
                    }),
                );
            root = root.child(intro);
        }
        Forwarding::Waiting {
            address,
            confirmation,
            step,
            ..
        } => {
            let addr_copy = address.clone();
            let step_num = match step {
                SetupStep::AddAddress => 1,
                SetupStep::Confirm => 2,
                SetupStep::Filter => 3,
                SetupStep::Rejoining => 4,
            };
            let addr_card = section_card(sc, "forwarding.addr")
                .gap(8.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(
                            text("Your OTP address")
                                .sp(ty::LABEL_MEDIUM)
                                .color(sc.on_surface_variant),
                        )
                        .child(status_chip("Setup in progress", sc.warning, false, sc.card)),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(address.clone())
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(sc.on_surface)
                                .grow(1.0)
                                .wrap(),
                        )
                        .child(
                            button(
                                sc,
                                "forwarding.copy",
                                "Copy",
                                Some(Icon::Copy),
                                ButtonKind::Tonal,
                            )
                            .on_press(
                                move |st: &mut AppState, tx: &mut rune::Tx| {
                                    tx.copy(addr_copy.clone());
                                    st.show_toast(
                                        "Copied forwarding address",
                                        None,
                                        ToastKind::Success,
                                    );
                                },
                            ),
                        ),
                );
            root = root.child(addr_card);

            let mut steps_card = section_card(sc, "forwarding.steps")
                .gap(10.0)
                .child(
                    text(format!("Step {step_num} of 3"))
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(sc.accent.base),
                )
                .child(
                    text("1. In Gmail Settings → Forwarding, add the address above and keep \"Disable forwarding\" selected.")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface)
                        .wrap(),
                )
                .child(
                    text("2. Confirm the Gmail verification link once it arrives here.")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface)
                        .wrap(),
                )
                .child(
                    text("3. Create a Gmail filter matching VTOP's OTP sender and forward matching mail to your OTP address.")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface)
                        .wrap(),
                );

            if let Some(conf) = confirmation {
                let link_opt = match &conf.confirm_by {
                    ConfirmBy::Link { link } | ConfirmBy::CodeAndLink { link, .. } => {
                        Some(link.clone())
                    }
                    _ => None,
                };
                if let Some(link) = link_opt {
                    steps_card = steps_card.child(
                        button(
                            sc,
                            "forwarding.confirm_link",
                            "Open Gmail confirmation link",
                            Some(Icon::ExternalLink),
                            ButtonKind::Filled,
                        )
                        .w_full()
                        .on_press(move |st: &mut AppState| {
                            st.forwarding_opened_confirm_now(&link);
                        }),
                    );
                }
            }

            let mut action_row = row().w_full().gap(8.0).child(
                button(
                    sc,
                    "forwarding.check",
                    if busy { "Checking…" } else { "Check now" },
                    Some(Icon::RefreshCw),
                    ButtonKind::Tonal,
                )
                .grow(1.0)
                .disabled(busy)
                .on_press(|st: &mut AppState| st.forwarding_check_now(false)),
            );
            if *step == SetupStep::Filter {
                action_row = action_row.child(
                    button(
                        sc,
                        "forwarding.done",
                        "I've done this",
                        Some(Icon::Check),
                        ButtonKind::Filled,
                    )
                    .grow(1.0)
                    .on_press(|st: &mut AppState| st.forwarding_mark_done_now()),
                );
            }
            steps_card = steps_card.child(action_row);
            root = root.child(steps_card).child(
                button(
                    sc,
                    "forwarding.off",
                    "Turn off forwarding",
                    Some(Icon::Trash2),
                    ButtonKind::Outlined,
                )
                .w_full()
                .disabled(busy)
                .on_press(|st: &mut AppState| st.forwarding_turn_off_now()),
            );
        }
        Forwarding::On {
            address,
            last_otp_at,
            ..
        } => {
            let addr_copy = address.clone();
            let last_line = match last_otp_at {
                Some(at) => format!("Active · last OTP {}", ago_secs(*at, s.now_ms)),
                None => "Active · ready for automatic OTP fill".into(),
            };
            let active_card = section_card(sc, "forwarding.active")
                .gap(10.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(
                            text("Mail forwarding")
                                .sp(ty::TITLE_SMALL_EMPH)
                                .color(sc.on_surface),
                        )
                        .child(status_chip("Active", sc.success, false, sc.card)),
                )
                .child(
                    text(last_line)
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(address.clone())
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.on_surface)
                                .grow(1.0)
                                .wrap(),
                        )
                        .child(
                            button(
                                sc,
                                "forwarding.copy",
                                "Copy",
                                Some(Icon::Copy),
                                ButtonKind::Tonal,
                            )
                            .on_press(
                                move |st: &mut AppState, tx: &mut rune::Tx| {
                                    tx.copy(addr_copy.clone());
                                    st.show_toast(
                                        "Copied forwarding address",
                                        None,
                                        ToastKind::Success,
                                    );
                                },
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
                                "forwarding.check",
                                if busy { "Checking…" } else { "Check status" },
                                Some(Icon::RefreshCw),
                                ButtonKind::Tonal,
                            )
                            .grow(1.0)
                            .disabled(busy)
                            .on_press(|st: &mut AppState| st.forwarding_check_now(false)),
                        )
                        .child(
                            button(
                                sc,
                                "forwarding.off",
                                "Turn off",
                                Some(Icon::Trash2),
                                ButtonKind::Outlined,
                            )
                            .disabled(busy)
                            .on_press(|st: &mut AppState| st.forwarding_turn_off_now()),
                        ),
                );
            root = root.child(active_card);
        }
    }

    root
}
