//! Sign-in screen, OTP verification sheet, and Choose your semester screen matching
//! `features/login/LoginScreen.kt`, `OtpSheet.kt`, `OtpField.kt`, `ChooseSemester.kt`,
//! and `design/ui/SemesterSheet.kt`.

use std::f32::consts::TAU;

use rune::tok::TextStyle;
use rune::{
    Align, Autofill, Color, El, EnterKeyHint, Haptic, InputMode, LineCap, ScrollSpec, Shape,
    canvas, col, edit_access_opt, el, row, text, text_input,
};
use vmate_core::{otp_code_is_valid, otp_code_max_len, otp_lifetime_secs};
use vtop_analytics::records::Semester;

use crate::design::{
    ButtonKind, Scheme, SpFont, Tone, button, loading_indicator, problem_banner, progress_bar,
    segmented_corners, springs, ty,
};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide, lucide_stroke};
use crate::state::{AppState, AuthPhase, ToastKind};

/// Quiet tinted note matching `design/src/vitapmate/ui/Callout.kt` (16dp radius, 12dp pad, 18dp icon, bodySmall).
fn callout(icon: Icon, tone: Tone, title: Option<&str>, message: impl Into<String>) -> El {
    let mut body = col().grow(1.0).shrink().min_w(0.0).gap(2.0);
    if let Some(t) = title {
        body = body.child(
            text(t.to_string())
                .sp(ty::TITLE_SMALL_EMPH)
                .color(tone.on_subtle)
                .wrap(),
        );
    }
    body = body.child(
        text(message.into())
            .sp(ty::BODY_SMALL)
            .color(tone.on_subtle)
            .wrap(),
    );
    row()
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(16.0)
        .fill(tone.subtle)
        .child(el().pt(1.0).child(lucide(icon, 18.0, tone.base)))
        .child(body)
}

/// 6-sided Material Expressive cookie badge (`MaterialShapes.Cookie6Sided`) used in `LoginScreen.kt:218`.
fn cookie6_badge(size: f32, fill: Color, content: El) -> El {
    let cx = size * 0.5;
    let cy = size * 0.5;
    let lobes = 6.0_f32;
    let amp = 0.095_f32;
    let steps = 96usize;
    let r_base = (size * 0.48) / (1.0 + amp);
    let mut pts = Vec::with_capacity(steps);
    for i in 0..steps {
        let theta = (i as f32 / steps as f32) * TAU;
        let r = r_base * (1.0 + amp * (lobes * theta).cos());
        pts.push([cx + r * theta.cos(), cy + r * theta.sin()]);
    }
    let shape = Shape::new().fill(pts, fill).view_box(size, size);
    el().size(size, size)
        .center()
        .child(canvas(shape).size(size, size).absolute(0.0, 0.0))
        .child(content)
}

/// Exact Lucide `MailCheck` 24x24 vector icon matching `OtpSheet.kt:153`.
fn mail_check_icon(size: f32, color: Color) -> El {
    let shape = Shape::new()
        .stroke_svg(
            "M22 13V6a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v12c0 1.1.9 2 2 2h8",
            2.0,
            LineCap::Round,
            color,
        )
        .stroke_svg(
            "m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7",
            2.0,
            LineCap::Round,
            color,
        )
        .stroke_svg("m16 19 2 2 4-4", 2.0, LineCap::Round, color)
        .view_box(24.0, 24.0);
    canvas(shape).size(size, size)
}

/// Exact Lucide `Minimize2` 24x24 vector icon matching `OtpSheet.kt:167`.
fn minimize2_icon(size: f32, color: Color) -> El {
    let shape = Shape::new()
        .stroke_svg("M4 14h6v6", 2.0, LineCap::Round, color)
        .stroke_svg("M20 10h-6V4", 2.0, LineCap::Round, color)
        .stroke_svg("M14 10l7-7", 2.0, LineCap::Round, color)
        .stroke_svg("M3 21l7-7", 2.0, LineCap::Round, color)
        .view_box(24.0, 24.0);
    canvas(shape).size(size, size)
}

/// Full-screen Sign-in view matching `LoginScreen.kt`.
pub fn view(s: &AppState, sc: Scheme, safe_top: f32, bottom_inset: f32) -> El {
    let busy = s.login_busy;

    // Brand emblem cluster matching `LoginScreen.kt:214-224` (148x104):
    // scalloped badges draw at 0.96*size, so 92/46/42dp matches Kotlin's full-bleed 88/44/40dp shapes.
    let emblem = el()
        .size(148.0, 104.0)
        .child(
            expressive_badge(
                BadgeShape::Cookie9,
                92.0,
                sc.primary_container,
                lucide(Icon::GraduationCap, 40.0, sc.on_primary_container),
            )
            .absolute(28.0, 6.0),
        )
        .child(
            cookie6_badge(
                46.0,
                sc.accent.subtle,
                lucide(Icon::CalendarDays, 20.0, sc.accent.base),
            )
            .absolute(0.0, 58.0),
        )
        .child(
            expressive_badge(
                BadgeShape::Cookie4,
                42.0,
                sc.success.subtle,
                lucide(Icon::Check, 18.0, sc.success.base),
            )
            .absolute(106.0, 0.0),
        );

    let err_str = s.login_error.as_deref();
    let user_err = err_str.filter(|e| *e == "Enter your VTOP username");
    let rejected = err_str == Some("VTOP didn't accept this username and password");
    let pass_err = err_str.filter(|e| *e == "Enter your VTOP password" || rejected);
    let problem_err = err_str.filter(|_| user_err.is_none() && pass_err.is_none());

    let user_invalid = user_err.is_some() || rejected;
    let pass_invalid = pass_err.is_some();

    let leading_circle = |icon: Icon, is_err: bool| {
        el().size(42.0, 42.0)
            .radius(21.0)
            .fill(if is_err {
                sc.danger.subtle
            } else {
                sc.secondary_container
            })
            .center()
            .child(lucide(
                icon,
                20.0,
                if is_err {
                    sc.danger.base
                } else {
                    sc.on_secondary_container
                },
            ))
    };

    // Username segmented field (`LoginScreen.kt:293-317`)
    let user_floating = !s.login_user.text.is_empty() || s.login_user.focused;
    let user_label_color = if user_invalid {
        sc.error
    } else if s.login_user.focused {
        sc.primary
    } else {
        sc.on_surface_variant
    };
    let mut user_col = col().grow(1.0).shrink().min_w(0.0).gap(2.0);
    if user_floating {
        user_col = user_col.child(text("Username").sp(ty::LABEL_SMALL).color(user_label_color));
    }
    user_col = user_col.child(
        text_input(&s.login_user, ty::BODY_LARGE)
            .sp(ty::BODY_LARGE)
            .key("login.username")
            .label("Username")
            .single_line()
            .disabled(busy)
            .autofill(Autofill::Username)
            .input_mode(InputMode::Text)
            .enter_key_hint(EnterKeyHint::Next)
            .w_full()
            .min_h(24.0)
            .placeholder(
                if user_floating { "" } else { "Username" },
                if user_invalid {
                    sc.error
                } else {
                    sc.on_surface_variant
                },
            )
            .color(sc.on_surface)
            .caret(sc.primary, sc.accent.subtle)
            .on_edit(|s: &mut AppState| &mut s.login_user)
            .on_input_change(|s: &mut AppState, _tx| {
                // Trim whitespace and control chars from VTOP usernames while preserving caret/undo.
                let clean: String = s
                    .login_user
                    .text
                    .chars()
                    .filter(|c| !c.is_whitespace() && !c.is_control())
                    .collect();
                s.login_user.amend_text(clean);
                if s.login_error.is_some() {
                    s.login_error = None;
                }
            })
            .on_submit(|_s: &mut AppState, tx| {
                tx.focus("login.password", true);
            }),
    );
    if let Some(msg) = user_err {
        user_col = user_col.child(
            text(msg.to_string())
                .key("login.username.error")
                .sp(ty::BODY_SMALL)
                .color(sc.error)
                .wrap(),
        );
    }

    let mut user_row = row()
        .key("login.username.box")
        .w_full()
        .min_h(68.0)
        .px(14.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .corners(segmented_corners(0, 2, 26.0, 4.0))
        .fill(sc.card)
        .border(
            if user_invalid { 2.0 } else { 0.0 },
            if user_invalid {
                sc.error
            } else {
                Color::TRANSPARENT
            },
        )
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if !s.login_busy {
                tx.focus("login.username", true);
            }
        })
        .child(leading_circle(Icon::User, user_invalid))
        .child(user_col);
    if !s.login_user.text.is_empty() && !busy {
        user_row = user_row.child(
            el().key("login.username.clear")
                .role("button")
                .label("Clear username")
                .focusable(true)
                .size(34.0, 34.0)
                .radius(17.0)
                .center()
                .press_scale(0.9)
                .on_press(|s: &mut AppState| {
                    s.login_user.replace_text("");
                    s.login_error = None;
                })
                .child(lucide(Icon::X, 16.0, sc.on_surface_variant)),
        );
    }

    // Password segmented field (`LoginScreen.kt:318-337`)
    let pass_floating = !s.login_pass.text.is_empty() || s.login_pass.focused;
    let pass_label_color = if pass_invalid {
        sc.error
    } else if s.login_pass.focused {
        sc.primary
    } else {
        sc.on_surface_variant
    };
    let mut pass_col = col().grow(1.0).shrink().min_w(0.0).gap(2.0);
    if pass_floating {
        pass_col = pass_col.child(text("Password").sp(ty::LABEL_SMALL).color(pass_label_color));
    }
    pass_col = pass_col.child(
        text_input(&s.login_pass, ty::BODY_LARGE)
            .sp(ty::BODY_LARGE)
            .key("login.password")
            .label("Password")
            .single_line()
            .disabled(busy)
            .autofill(Autofill::CurrentPassword)
            .enter_key_hint(EnterKeyHint::Done)
            .w_full()
            .min_h(24.0)
            .placeholder(
                if pass_floating { "" } else { "Password" },
                if pass_invalid {
                    sc.error
                } else {
                    sc.on_surface_variant
                },
            )
            .color(sc.on_surface)
            .caret(sc.primary, sc.accent.subtle)
            .on_edit(|s: &mut AppState| &mut s.login_pass)
            .on_input_change(|s: &mut AppState, _tx| {
                if s.login_error.is_some() {
                    s.login_error = None;
                }
            })
            .on_submit(|s: &mut AppState, _tx| {
                s.submit_login();
            }),
    );
    if let Some(msg) = pass_err {
        pass_col = pass_col.child(
            text(msg.to_string())
                .key("login.password.error")
                .sp(ty::BODY_SMALL)
                .color(sc.error)
                .wrap(),
        );
    }

    let mut pass_row = row()
        .key("login.password.box")
        .w_full()
        .min_h(68.0)
        .pl(14.0)
        .pr(8.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .corners(segmented_corners(1, 2, 26.0, 4.0))
        .fill(sc.card)
        .border(
            if pass_invalid { 2.0 } else { 0.0 },
            if pass_invalid {
                sc.error
            } else {
                Color::TRANSPARENT
            },
        )
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if !s.login_busy {
                tx.focus("login.password", true);
            }
        })
        .child(leading_circle(Icon::Lock, pass_invalid))
        .child(pass_col);
    if !s.login_pass.text.is_empty() && !busy {
        pass_row = pass_row.child(
            el().key("login.password.clear")
                .role("button")
                .label("Clear password")
                .focusable(true)
                .size(34.0, 34.0)
                .radius(17.0)
                .center()
                .press_scale(0.9)
                .on_press(|s: &mut AppState| {
                    s.login_pass.replace_text("");
                    s.login_error = None;
                })
                .child(lucide(Icon::X, 16.0, sc.on_surface_variant)),
        );
    }
    pass_row = pass_row.child(
        el().key("login.password.toggle")
            .role("button")
            .label(if s.login_pass_shown {
                "Hide password"
            } else {
                "Show password"
            })
            .focusable(true)
            .size(44.0, 44.0)
            .radius(22.0)
            .center()
            .press_scale(0.92)
            .on_press(|s: &mut AppState| {
                s.toggle_password_visible();
            })
            .child(lucide_stroke(
                if s.login_pass_shown {
                    Icon::EyeOff
                } else {
                    Icon::Eye
                },
                24.0,
                1.85,
                sc.on_surface_variant,
            )),
    );

    // MediumContainerHeight (56dp) primary button matching `LoginScreen.kt:340-350`.
    let mut submit_btn = row()
        .key("login.submit")
        .role("button")
        .label(if busy { "Signing in" } else { "Sign in" })
        .focusable(true)
        .disabled(busy)
        .w_full()
        .h(56.0)
        .radius(28.0)
        .fill(if busy {
            sc.primary.alpha(0.55)
        } else {
            sc.primary
        })
        .center()
        .gap(10.0)
        .press_scale(0.97)
        .motion(springs::fast_spatial())
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if !s.login_busy {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.submit_login();
            }
        });
    if busy {
        submit_btn = submit_btn.child(loading_indicator(20.0, sc.on_primary));
    }
    submit_btn = submit_btn.child(
        text(if busy { "Signing in…" } else { "Sign in" })
            .sp(ty::TITLE_SMALL_EMPH)
            .color(sc.on_primary),
    );

    let form = col()
        .key("login-screen")
        .w_full()
        .max_w(420.0)
        .items_center()
        .child(emblem)
        .child(
            text("Vitap Mate")
                .sp(ty::HEADLINE_LARGE_EMPH)
                .color(sc.on_surface)
                .mt(24.0),
        )
        .child(
            text("Your timetable, attendance and marks from VTOP, on your phone. Sign in with your VTOP account.")
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .px(4.0)
                .wrap()
                .align(Align::Center)
                .mt(8.0),
        );

    let mut form = form;

    // LoginPausedCard replaces the sign-in form when `client_config.login_paused` is active (`LoginScreen.kt:239-270`).
    if let Some(paused) = s
        .shell_view
        .as_ref()
        .and_then(|v| v.client_config.login_paused.clone())
    {
        let mut paused_card = col()
            .key("login.paused")
            .w_full()
            .padding(18.0)
            .gap(12.0)
            .radius(24.0)
            .fill(sc.warning.subtle)
            .mt(20.0)
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(expressive_badge(
                        BadgeShape::Cookie9,
                        44.0,
                        sc.warning.base,
                        lucide(Icon::TriangleAlert, 20.0, sc.warning.subtle),
                    ))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(paused.title.clone())
                                    .sp(ty::TITLE_MEDIUM_EMPH)
                                    .color(sc.warning.on_subtle)
                                    .wrap(),
                            )
                            .child(
                                text(paused.message.clone())
                                    .sp(ty::BODY_MEDIUM)
                                    .color(sc.warning.on_subtle.alpha(0.88))
                                    .wrap(),
                            ),
                    ),
            );
        if let Some(eta) = paused
            .eta_detail
            .as_deref()
            .filter(|t| !t.trim().is_empty())
        {
            paused_card = paused_card.child(
                text(eta.to_string())
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.warning.on_subtle.alpha(0.80))
                    .wrap(),
            );
        }
        let mut actions = row().w_full().gap(8.0).center_y();
        if let vmate_domain::client_config::StatusFixAction::Update { url, label } =
            &paused.fix_action
        {
            let u = url.clone();
            let lbl = if label.trim().is_empty() {
                "Update app".to_string()
            } else {
                label.clone()
            };
            actions = actions.child(
                button(
                    sc,
                    "login.paused.update",
                    lbl,
                    Some(Icon::ExternalLink),
                    ButtonKind::Filled,
                )
                .grow(1.0)
                .on_press(move |st: &mut AppState| st.open_url(&u)),
            );
        }
        actions = actions.child(
            button(
                sc,
                "login.paused.check",
                "Check again",
                Some(Icon::RefreshCw),
                ButtonKind::Tonal,
            )
            .grow(1.0)
            .on_press(|st: &mut AppState| st.retry_access_check_now()),
        );
        paused_card = paused_card.child(actions);

        let paused_footer = row()
            .w_full()
            .mt(12.0)
            .gap(8.0)
            .center()
            .child(
                button(
                    sc,
                    "login.paused.demo",
                    if busy {
                        "Opening demo…"
                    } else {
                        "Try demo account"
                    },
                    None,
                    ButtonKind::Ghost,
                )
                .disabled(busy)
                .on_press(|st: &mut AppState| st.enter_demo()),
            )
            .child(text("·").sp(ty::BODY_MEDIUM).color(sc.on_surface_variant))
            .child(
                button(
                    sc,
                    "login.paused.vtop",
                    "Open VTOP",
                    None,
                    ButtonKind::Ghost,
                )
                .on_press(|st: &mut AppState| st.open_url("https://vtop.vitap.ac.in/")),
            );

        form = form.child(paused_card).child(paused_footer);
    } else {
        if let Some(notice) = s.shell_view.as_ref().and_then(|v| {
            v.client_config
                .notices
                .iter()
                .find(|n| !s.dismissed_notice_ids.contains(&n.id))
                .cloned()
        }) {
            let tone = match notice.severity {
                vmate_domain::client_config::NoticeSeverity::Danger => sc.danger,
                vmate_domain::client_config::NoticeSeverity::Warning => sc.warning,
                vmate_domain::client_config::NoticeSeverity::Info => sc.accent,
            };
            let nid = notice.id.clone();
            let nrev = notice.revision;
            let mut banner = row()
                .key("login.notice")
                .w_full()
                .px(14.0)
                .py(12.0)
                .gap(10.0)
                .center_y()
                .radius(18.0)
                .fill(tone.subtle)
                .mt(16.0)
                .child(lucide(Icon::Info, 18.0, tone.base))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(notice.title.clone())
                                .sp(ty::LABEL_LARGE_EMPH)
                                .color(tone.on_subtle)
                                .wrap(),
                        )
                        .child(
                            text(if notice.short_message.trim().is_empty() {
                                notice.body.clone()
                            } else {
                                notice.short_message.clone()
                            })
                            .sp(ty::BODY_SMALL)
                            .color(tone.on_subtle.alpha(0.86))
                            .wrap(),
                        ),
                );
            if notice.dismissible {
                banner = banner.child(
                    el().key("login.notice.dismiss")
                        .role("button")
                        .label("Dismiss notice")
                        .focusable(true)
                        .size(32.0, 32.0)
                        .radius(16.0)
                        .center()
                        .press_scale(0.9)
                        .on_press(move |st: &mut AppState| st.dismiss_notice_now(nid.clone(), nrev))
                        .child(lucide(Icon::X, 16.0, tone.on_subtle)),
                );
            }
            form = form.child(banner);
        }

        if let Some(err) = problem_err {
            form = form.child(
                problem_banner(sc, err.to_string(), |s: &mut AppState| s.submit_login()).mt(20.0),
            );
        }

        form = form
            .child(
                col()
                    .w_full()
                    .gap(2.0)
                    .mt(24.0)
                    .child(user_row)
                    .child(pass_row),
            )
            .child(submit_btn.mt(24.0))
            .child(
                callout(
                    Icon::Info,
                    sc.neutral,
                    None,
                    "Trouble signing in? Check that you can sign in on the VTOP website, then try again here.",
                )
                .mt(16.0),
            );
    }

    col()
        .key("login-scroll")
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .fill(sc.background)
        .child(
            col()
                .w_full()
                .min_h_frac(1.0)
                .justify_center()
                .items_center()
                .pt(safe_top + 32.0)
                .pb(bottom_inset + 32.0)
                .px(24.0)
                .child(form),
        )
}

/// Verification OTP bottom sheet matching `OtpSheet.kt` and `OtpField.kt` (B1).
pub fn otp_sheet(s: &AppState, sc: Scheme) -> El {
    let Some(otp) = &s.otp_prompt else {
        return el();
    };
    let busy = otp.busy;
    let resending = otp.resending;
    let locked = busy || resending;
    let in_app = matches!(s.auth, AuthPhase::SignedIn { .. });
    let has_err = otp.error.is_some();
    let max_len = otp_code_max_len() as usize;
    let can_submit = otp_code_is_valid(otp.code.text.clone());

    let lifetime_secs = otp_lifetime_secs().max(1);
    let lifetime_ms = i64::from(lifetime_secs) * 1000;
    let elapsed_ms = (s.now_ms - otp.issued_at_ms).max(0);
    let rem_ms = (lifetime_ms - elapsed_ms).max(0);
    let rem_secs = if rem_ms > 0 { (rem_ms + 999) / 1000 } else { 0 };
    let remaining_frac = (rem_ms as f32 / lifetime_ms as f32).clamp(0.0, 1.0);
    let can_resend = rem_ms == 0 && !locked;

    let countdown_label = if rem_secs > 0 {
        let m = rem_secs / 60;
        let ss = rem_secs % 60;
        format!("Code expires in {m}:{ss:02}")
    } else {
        "Code expired".into()
    };

    let subtitle = if otp.message.trim().is_empty() {
        "Additional verification is required."
    } else {
        otp.message.as_str()
    };

    // Header row matching `OtpSheet.kt:148-173`: 48dp Cookie9 MailCheck + title/subtitle + Minimize2.
    let header = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(expressive_badge(
            BadgeShape::Cookie9,
            48.0,
            sc.accent.subtle,
            mail_check_icon(22.0, sc.accent.on_subtle),
        ))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Enter your VTOP code")
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text(subtitle.to_string())
                        .key("otp.message")
                        .sp(ty::BODY_SMALL)
                        .color(sc.on_surface_variant)
                        .wrap(),
                ),
        )
        .child(
            el().key("otp.minimize")
                .role("button")
                .label("Minimise")
                .focusable(true)
                .disabled(busy)
                .opacity(if busy { 0.38 } else { 1.0 })
                .size(40.0, 40.0)
                .radius(20.0)
                .center()
                .press_scale(0.92)
                .on_press(|s: &mut AppState| {
                    if s.otp_prompt.as_ref().is_some_and(|p| !p.busy) {
                        if matches!(s.auth, AuthPhase::SignedIn { .. }) {
                            s.otp_view = crate::state::OtpView::Compact;
                        } else {
                            s.cancel_otp();
                        }
                    }
                })
                .child(minimize2_icon(20.0, sc.on_surface_variant)),
        );

    // One wide free text field matching `OtpField.kt:41-117`:
    // 60dp min height, surfaceContainerHigh, 2dp border (error / primary / transparent),
    // centred monospace SemiBold (`HEADLINE_SMALL_EMPH` + 2.5 tracking <= 12 chars,
    // `TITLE_MEDIUM` + 1.0 tracking > 12 chars), printable ASCII 0x21..=0x7E up to `otp_code_max_len()`.
    let input_border = if has_err {
        sc.error
    } else if otp.code.focused {
        sc.primary
    } else {
        Color::TRANSPARENT
    };
    let compact = otp.code.text.chars().count() > 12;
    let input_style = if otp.code.text.is_empty() {
        ty::TITLE_MEDIUM
    } else {
        let base = if compact {
            ty::TITLE_MEDIUM
        } else {
            ty::HEADLINE_SMALL_EMPH
        };
        TextStyle {
            weight: 600.0,
            ..base.mono().tracking(if compact { 1.0 } else { 2.5 })
        }
    };

    let trailing_slot = if !otp.code.text.is_empty() && !locked {
        el().key("otp.clear")
            .role("button")
            .label("Clear code")
            .focusable(true)
            .size(36.0, 36.0)
            .radius(18.0)
            .center()
            .press_scale(0.9)
            .on_press(|s: &mut AppState| {
                if let Some(p) = s.otp_prompt.as_mut() {
                    p.code.replace_text("");
                    p.error = None;
                }
            })
            .child(lucide(Icon::X, 18.0, sc.on_surface_variant))
    } else {
        el().size(36.0, 36.0)
    };

    let code_box = row()
        .key("otp.code.box")
        .w_full()
        .min_h(60.0)
        .px(12.0)
        .center_y()
        .radius(16.0)
        .fill(sc.surface_container_high)
        .border(2.0, input_border)
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if s.otp_prompt
                .as_ref()
                .is_some_and(|p| !p.busy && !p.resending)
            {
                tx.focus("otp.code", true);
            }
        })
        // Mirror the 36dp clear button slot on the left so centred text never shifts.
        .child(el().size(36.0, 36.0))
        .child(
            text_input(&otp.code, input_style)
                .sp(input_style)
                .key("otp.code")
                .label("Code from email")
                .single_line()
                .disabled(locked)
                .autofill(Autofill::OneTimeCode)
                .input_mode(InputMode::Text)
                .enter_key_hint(EnterKeyHint::Done)
                .max_len(max_len)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .min_h(28.0)
                .align(Align::Center)
                .placeholder("Code from email", sc.on_surface_variant.alpha(0.60))
                .color(sc.on_surface)
                .caret(sc.primary, sc.accent.subtle)
                .on_edit_opt(edit_access_opt(|s: &mut AppState| {
                    s.otp_prompt.as_mut().map(|p| &mut p.code)
                }))
                .on_input_change(|s: &mut AppState, _tx| {
                    if let Some(p) = s.otp_prompt.as_mut() {
                        let max = otp_code_max_len() as usize;
                        let clean: String = p
                            .code
                            .text
                            .chars()
                            .filter(|c| ('\x21'..='\x7E').contains(c))
                            .take(max)
                            .collect();
                        p.code.amend_text(clean);
                        if p.error.is_some() {
                            p.error = None;
                        }
                    }
                })
                .on_submit(|s: &mut AppState, _tx| {
                    if s.otp_prompt.as_ref().is_some_and(|p| {
                        !p.busy && !p.resending && otp_code_is_valid(p.code.text.clone())
                    }) {
                        s.submit_otp();
                    }
                }),
        )
        .child(trailing_slot);

    // Countdown row + Ghost "Resend code" (disabled while timer > 0) + full-width progress bar (`OtpSheet.kt:239-257`).
    let resend_row = row()
        .w_full()
        .center_y()
        .justify_between()
        .gap(8.0)
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .child(lucide(Icon::Clock, 14.0, sc.on_surface_variant))
                .child(
                    text(countdown_label)
                        .key("otp.countdown")
                        .sp(ty::nums(ty::LABEL_MEDIUM))
                        .color(sc.on_surface_variant)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        )
        .child(
            button(
                sc,
                "otp.resend",
                if resending {
                    "Sending…"
                } else {
                    "Resend code"
                },
                None,
                ButtonKind::Ghost,
            )
            .disabled(!can_resend)
            .opacity(if can_resend { 1.0 } else { 0.38 })
            .on_press(|s: &mut AppState| {
                let allowed = s.otp_prompt.as_ref().is_some_and(|p| {
                    let life_ms = i64::from(otp_lifetime_secs().max(1)) * 1000;
                    !p.busy && !p.resending && (s.now_ms - p.issued_at_ms) >= life_ms
                });
                if allowed {
                    s.resend_otp();
                }
            }),
        );

    let expiry_bar = progress_bar(
        "otp.timeleft",
        remaining_frac,
        4.0,
        sc.accent.base,
        sc.surface_container_highest,
    );

    let expiry_block = col().w_full().gap(6.0).child(resend_row).child(expiry_bar);

    // Action row (`OtpSheet.kt:259-294`): Outlined Cancel / Not now + Filled Open Mail / Verify.
    let secondary_btn = if in_app {
        button(sc, "otp.not_now", "Not now", None, ButtonKind::Outlined)
            .h(44.0)
            .px(20.0)
            .radius(22.0)
            .disabled(busy)
            .opacity(if busy { 0.38 } else { 1.0 })
            .on_press(|s: &mut AppState| {
                if s.otp_prompt.as_ref().is_some_and(|p| !p.busy) {
                    s.otp_view = crate::state::OtpView::Compact;
                }
            })
    } else {
        button(sc, "otp.cancel", "Cancel", None, ButtonKind::Outlined)
            .h(44.0)
            .px(20.0)
            .radius(22.0)
            .disabled(busy)
            .opacity(if busy { 0.38 } else { 1.0 })
            .on_press(|s: &mut AppState| {
                if s.otp_prompt.as_ref().is_some_and(|p| !p.busy) {
                    s.cancel_otp();
                }
            })
    };

    let show_open_mail = !busy && !can_submit;
    let mut primary_btn = row()
        .key("otp.submit")
        .role("button")
        .label(if busy {
            "Verifying"
        } else if can_submit {
            "Verify"
        } else {
            "Open Mail"
        })
        .focusable(true)
        .disabled(busy)
        .grow(1.0)
        .shrink()
        .h(56.0)
        .px(20.0)
        .radius(28.0)
        .fill(if busy {
            sc.primary.alpha(0.55)
        } else {
            sc.primary
        })
        .center()
        .gap(8.0)
        .press_scale(0.97)
        .motion(springs::fast_spatial())
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            let Some((is_busy, valid)) = s
                .otp_prompt
                .as_ref()
                .map(|p| (p.busy, otp_code_is_valid(p.code.text.clone())))
            else {
                return;
            };
            if is_busy {
                return;
            }
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            if valid {
                s.submit_otp();
            } else {
                s.open_mail_app();
            }
        });
    if busy {
        primary_btn = primary_btn.child(loading_indicator(22.0, sc.on_primary));
    } else if show_open_mail {
        primary_btn = primary_btn.child(lucide(Icon::ExternalLink, 18.0, sc.on_primary));
    }
    primary_btn = primary_btn.child(
        text(if busy {
            "Verifying…"
        } else if can_submit {
            "Verify"
        } else {
            "Open Mail"
        })
        .sp(ty::TITLE_SMALL_EMPH)
        .color(sc.on_primary),
    );

    let actions = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(secondary_btn)
        .child(primary_btn);

    // 1-tap clipboard paste chip (`OtpSheet.kt:123-220`)
    let paste_chip = row().w_full().justify_center().mt(8.0).child(
        row()
            .key("otp.paste")
            .role("button")
            .label("Paste code from clipboard")
            .focusable(!locked)
            .disabled(locked)
            .px(12.0)
            .py(6.0)
            .gap(6.0)
            .center_y()
            .radius(999.0)
            .fill(sc.surface_container_high)
            .press_scale(0.95)
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                if s.otp_prompt.as_ref().is_some_and(|p| p.busy || p.resending) {
                    return;
                }
                tx.read_clipboard(|st: &mut AppState, content, _| {
                    let raw = content.text();
                    let max = otp_code_max_len() as usize;
                    let clean: String = raw
                        .trim()
                        .chars()
                        .filter(|c| ('\x21'..='\x7E').contains(c))
                        .take(max)
                        .collect();
                    if clean.is_empty() {
                        st.show_toast("Clipboard is empty", None, ToastKind::Neutral);
                    } else if let Some(p) = st.otp_prompt.as_mut() {
                        p.code.replace_text(&clean);
                        p.error = None;
                    }
                });
            })
            .child(lucide(Icon::ClipboardList, 14.0, sc.primary))
            .child(
                text("Paste from clipboard")
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.primary),
            ),
    );

    let mut root = col()
        .key("otp-sheet")
        .w_full()
        .child(header)
        .child(code_box.mt(16.0))
        .child(paste_chip);

    if let Some(err) = &otp.error {
        root = root.child(
            text(err.clone())
                .key("otp.error")
                .w_full()
                .sp(ty::BODY_SMALL)
                .color(sc.danger.base)
                .align(Align::Center)
                .wrap()
                .mt(8.0),
        );
    }

    root = root.child(expiry_block.mt(12.0)).child(actions.mt(16.0));

    // Auto-fill nudge when prompted in-app (`OtpSheet.kt:295-337`).
    if in_app && !s.is_demo() {
        root = root.child(
            row()
                .key("otp.autofill_nudge")
                .role("button")
                .label("Skip codes next time")
                .focusable(true)
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .radius(18.0)
                .fill(sc.accent.subtle)
                .press_scale(0.98)
                .mt(12.0)
                .on_press(|s: &mut AppState| {
                    s.cancel_otp();
                    s.open_otp_autofill_sheet();
                })
                .child(expressive_badge(
                    BadgeShape::Cookie9,
                    32.0,
                    sc.accent.base,
                    lucide(Icon::Sparkles, 16.0, sc.accent.subtle),
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text("Skip codes next time")
                                .sp(ty::LABEL_LARGE_EMPH)
                                .color(sc.accent.on_subtle)
                                .truncate(),
                        )
                        .child(
                            text("Set up auto-fill")
                                .sp(ty::LABEL_MEDIUM)
                                .color(sc.accent.base),
                        ),
                )
                .child(lucide(Icon::ArrowRight, 16.0, sc.accent.base)),
        );
    }

    if in_app {
        root = root.child(
            row().w_full().center().mt(4.0).child(
                button(sc, "otp.cancel", "Cancel sign-in", None, ButtonKind::Ghost)
                    .disabled(busy)
                    .opacity(if busy { 0.38 } else { 1.0 })
                    .on_press(|s: &mut AppState| {
                        if s.otp_prompt.as_ref().is_some_and(|p| !p.busy) {
                            s.cancel_otp();
                        }
                    }),
            ),
        );
    }

    root
}

fn season_icon(season: &str) -> Icon {
    match season.to_ascii_lowercase().as_str() {
        "winter" => Icon::Snowflake,
        "fall" => Icon::Leaf,
        "summer" => Icon::Sun,
        _ => Icon::Calendar,
    }
}

/// `InviteGateScreen.kt`: shown when invite-only mode is active and the student is not yet allowlisted.
pub fn invite_gate_view(s: &AppState, sc: Scheme, safe_top: f32, bottom_inset: f32) -> El {
    let msg = s
        .shell_view
        .as_ref()
        .and_then(|v| v.invite_message.clone())
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| {
            "Vitap Mate is currently in invite-only access. Ask for an invite on Discord, then tap Check again.".into()
        });
    let discord = s
        .shell_view
        .as_ref()
        .and_then(|v| v.discord_url.clone())
        .filter(|u| !u.trim().is_empty());

    let mut card = col()
        .key("invite-gate-screen")
        .w_full()
        .max_w(420.0)
        .items_center()
        .gap(14.0)
        .child(expressive_badge(
            BadgeShape::Cookie9,
            76.0,
            sc.accent.subtle,
            lucide(Icon::KeyRound, 32.0, sc.accent.base),
        ))
        .child(
            text("Invite required")
                .sp(ty::HEADLINE_MEDIUM_EMPH)
                .color(sc.on_surface),
        )
        .child(
            text(msg)
                .sp(ty::BODY_MEDIUM)
                .color(sc.on_surface_variant)
                .align(Align::Center)
                .wrap(),
        )
        .child(
            button(
                sc,
                "invite.retry",
                "Check again",
                Some(Icon::RefreshCw),
                ButtonKind::Filled,
            )
            .w_full()
            .on_press(|st: &mut AppState| st.retry_access_check_now()),
        );
    if let Some(url) = discord {
        card = card.child(
            button(
                sc,
                "invite.discord",
                "Join Discord",
                Some(Icon::ExternalLink),
                ButtonKind::Tonal,
            )
            .w_full()
            .on_press(move |st: &mut AppState| st.open_url(&url)),
        );
    }
    card = card.child(
        button(sc, "invite.sign_out", "Sign out", None, ButtonKind::Ghost)
            .on_press(|st: &mut AppState| st.sign_out()),
    );

    col()
        .w_full()
        .h_full()
        .px(24.0)
        .pt(safe_top + 48.0)
        .pb(bottom_inset + 32.0)
        .center()
        .child(card)
}

/// Full-screen "Choose your semester" view matching `ChooseSemester.kt` and `SemesterSheet.kt` (B2).
pub fn choose_semester_view(s: &AppState, sc: Scheme, safe_top: f32, bottom_inset: f32) -> El {
    let items = s
        .semesters
        .as_ref()
        .map(|sems| sems.items.as_slice())
        .unwrap_or(&[]);

    let mut content = col()
        .w_full()
        .max_w(480.0)
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .pt(safe_top + 32.0)
        .pb(bottom_inset + 16.0)
        .px(24.0)
        .items_center()
        .child(expressive_badge(
            BadgeShape::Cookie9,
            72.0,
            sc.primary_container,
            lucide(Icon::CalendarRange, 32.0, sc.on_primary_container),
        ))
        .child(
            text("Choose your semester")
                .sp(ty::HEADLINE_MEDIUM_EMPH)
                .color(sc.on_surface)
                .align(Align::Center)
                .mt(16.0),
        )
        .child(
            text("The app shows this semester's timetable, attendance and marks. You can change it later in Settings.")
                .sp(ty::BODY_LARGE)
                .color(sc.on_surface_variant)
                .align(Align::Center)
                .wrap()
                .mt(8.0),
        );

    if let Some(err) = &s.picking_semesters_error {
        content = content.child(
            problem_banner(sc, err.clone(), |s: &mut AppState| {
                s.start_picking_semester();
            })
            .key("semester.choose.problem")
            .mt(16.0),
        );
    }

    let middle = if !items.is_empty() {
        // Group by academic year while preserving VTOP's newest-first ordering (`SemesterSheet.kt:71`).
        let mut groups: Vec<(&str, Vec<&Semester>)> = Vec::new();
        for sem in items {
            let year = if sem.year.is_empty() {
                "Other"
            } else {
                sem.year.as_str()
            };
            if let Some((_, list)) = groups.iter_mut().find(|(y, _)| *y == year) {
                list.push(sem);
            } else {
                groups.push((year, vec![sem]));
            }
        }

        let mut list = col()
            .key("semester.choose.list")
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .pb(16.0)
            .gap(6.0);

        for (year, group) in groups {
            list = list.child(
                text(year.to_string())
                    .key(format!("year.{year}"))
                    .pl(8.0)
                    .pt(12.0)
                    .pb(2.0)
                    .sp(ty::LABEL_LARGE)
                    .color(sc.on_surface_variant),
            );
            for sem in group {
                let selected = s.picking_semester_id.as_deref() == Some(sem.id.as_str());
                let title = if sem.season.is_empty() {
                    sem.name.as_str()
                } else {
                    sem.season.as_str()
                };
                let title_style = TextStyle {
                    weight: if selected { 600.0 } else { 500.0 },
                    ..ty::TITLE_MEDIUM
                };
                let mut labels = col().grow(1.0).shrink().min_w(0.0).child(
                    text(title.to_string())
                        .sp(title_style)
                        .color(if selected {
                            sc.accent.on_subtle
                        } else {
                            sc.on_surface
                        })
                        .wrap(),
                );
                if !sem.note.is_empty() {
                    labels = labels.child(
                        text(sem.note.clone())
                            .sp(ty::BODY_SMALL)
                            .color(sc.on_surface_variant)
                            .wrap(),
                    );
                }

                let sem_id = sem.id.clone();
                let mut item_row = row()
                    .key(format!("semester.item.{}", sem.id))
                    .role("radio")
                    .label(sem.name.clone())
                    .checked(selected)
                    .focusable(true)
                    .w_full()
                    .px(14.0)
                    .py(12.0)
                    .gap(12.0)
                    .center_y()
                    .radius(16.0)
                    .fill(if selected {
                        sc.accent.subtle
                    } else {
                        sc.surface_container_highest
                    })
                    .border(
                        1.5,
                        if selected {
                            sc.accent.base
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .press_scale(0.98)
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if s.settings.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.picking_semester_id = Some(sem_id.clone());
                    })
                    .child(
                        el().size(36.0, 36.0)
                            .radius(18.0)
                            .fill(if selected {
                                sc.accent.base
                            } else {
                                sc.surface_container_low
                            })
                            .center()
                            .child(lucide(
                                season_icon(&sem.season),
                                18.0,
                                if selected {
                                    sc.on_primary
                                } else {
                                    sc.on_surface_variant
                                },
                            )),
                    )
                    .child(labels);

                if selected {
                    item_row = item_row.child(lucide(Icon::Check, 20.0, sc.accent.on_subtle));
                }
                list = list.child(item_row);
            }
        }
        list
    } else if s.picking_semesters_loading || s.picking_semesters_error.is_none() {
        col()
            .key("semester.choose.loading")
            .w_full()
            .grow(1.0)
            .shrink()
            .center()
            .gap(12.0)
            .child(loading_indicator(44.0, sc.primary))
            .child(
                text("Loading semesters…")
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface_variant),
            )
    } else {
        el().w_full().grow(1.0).shrink()
    };

    let can_continue = s
        .picking_semester_id
        .as_deref()
        .is_some_and(|id| items.iter().any(|it| it.id == id));

    let continue_btn = row()
        .key("semester.choose.continue")
        .role("button")
        .label("Continue")
        .focusable(true)
        .disabled(!can_continue)
        .w_full()
        .h(56.0)
        .radius(28.0)
        .fill(if can_continue {
            sc.primary
        } else {
            sc.on_surface.alpha(0.12)
        })
        .center()
        .press_scale(0.97)
        .motion(springs::fast_spatial())
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            let valid = s.picking_semester_id.as_deref().is_some_and(|id| {
                s.semesters
                    .as_ref()
                    .is_some_and(|sems| sems.items.iter().any(|it| it.id == id))
            });
            if valid {
                if s.settings.haptics {
                    tx.haptic(Haptic::Selection);
                }
                s.confirm_picked_semester();
            }
        })
        .child(
            text("Continue")
                .sp(ty::TITLE_SMALL_EMPH)
                .color(if can_continue {
                    sc.on_primary
                } else {
                    sc.on_surface.alpha(0.38)
                }),
        );

    content = content.child(middle.mt(16.0)).child(continue_btn);

    col()
        .key("semester.choose.screen")
        .w_full()
        .h_full()
        .fill(sc.background)
        .items_center()
        .child(content)
}

/// Exact `Onboarding.kt` post-semester setup screen (`"Make it yours"`).
pub fn onboarding_view(s: &AppState, sc: Scheme, safe_top: f32, bottom_inset: f32) -> El {
    use crate::design::{group_item_row, list_group, springs};
    use vmate_domain::policy::settings_rows::SettingChange;

    let sem_name = s.short_semester_label();
    let sem_intro = if sem_name.is_empty() || sem_name == "Semester" {
        "Your semester is ready. Turn on what you'd like — you can change any of these later in Settings.".to_string()
    } else {
        format!(
            "{sem_name} is ready. Turn on what you'd like — you can change any of these later in Settings."
        )
    };

    let switch_el = |on: bool| {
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
            .fill(track)
            .border(2.0, border)
            .child(
                el().absolute(x, (32.0 - d) / 2.0)
                    .size(d, d)
                    .radius(d / 2.0)
                    .fill(thumb)
                    .center()
                    .motion(springs::fast_spatial())
                    .child(if on {
                        lucide(Icon::Check, 16.0, sc.primary)
                    } else {
                        el()
                    }),
            )
    };

    let hero_cluster = el()
        .w(140.0)
        .h(104.0)
        .child(
            el().absolute(56.0, 46.0)
                .size(52.0, 52.0)
                .radius(26.0)
                .fill(sc.accent.subtle),
        )
        .child(
            el().absolute(88.0, 0.0)
                .size(38.0, 38.0)
                .radius(10.0)
                .rotate(0.31)
                .fill(sc.secondary_container),
        )
        .child(expressive_badge(
            BadgeShape::Cookie9,
            88.0,
            sc.primary_container,
            lucide(Icon::Sparkles, 36.0, sc.on_primary_container),
        ));

    let body = col()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .gap(16.0)
        .pt(safe_top.max(16.0) + 16.0)
        .px(20.0)
        .pb(20.0)
        .child(hero_cluster)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    text("Make it yours")
                        .sp(ty::HEADLINE_LARGE_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text(sem_intro)
                        .sp(ty::BODY_LARGE)
                        .color(sc.on_surface_variant)
                        .wrap(),
                ),
        )
        .child(list_group(
            sc,
            "onboarding.insights",
            Some("Numbers & insights"),
            vec![
                group_item_row(
                    sc,
                    "onboarding.calculated",
                    "Calculated insights",
                    Some("Safe skips, upcoming deadlines, and exam countdowns".into()),
                    Icon::Sparkles,
                    None,
                    Some(switch_el(s.settings.calculated_insights)),
                )
                .focusable(true)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    let next = !s.settings.calculated_insights;
                    s.set_setting(SettingChange::CalculatedInsights { value: next });
                }),
                group_item_row(
                    sc,
                    "onboarding.skip_advice",
                    "Classes you can skip",
                    Some("Show skip margins on attendance cards".into()),
                    Icon::UserCheck,
                    None,
                    Some(switch_el(s.settings.show_skip_advice)),
                )
                .focusable(true)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    let next = !s.settings.show_skip_advice;
                    s.set_setting(SettingChange::ShowSkipAdvice { value: next });
                }),
            ],
        ))
        .child(list_group(
            sc,
            "onboarding.class_mode",
            Some("During class"),
            vec![
                group_item_row(
                    sc,
                    "onboarding.silent_in_class",
                    "Silent in class",
                    Some("Silence notifications during scheduled classes".into()),
                    Icon::Ban,
                    None,
                    Some(switch_el(s.settings.class_mode)),
                )
                .focusable(true)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    let next = !s.settings.class_mode;
                    s.set_setting(SettingChange::ClassMode { value: next });
                }),
            ],
        ))
        .child(list_group(
            sc,
            "onboarding.sync",
            Some("Sync & updates"),
            vec![
                group_item_row(
                    sc,
                    "onboarding.live_updates",
                    "Live updates",
                    Some("Show your current or next class in the notification bar".into()),
                    Icon::Bell,
                    None,
                    Some(switch_el(s.settings.live_updates)),
                )
                .focusable(true)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    let next = !s.settings.live_updates;
                    s.set_setting(SettingChange::LiveUpdates { value: next });
                }),
                group_item_row(
                    sc,
                    "onboarding.bg_sync",
                    "Check for changes",
                    Some("Refresh attendance, marks, and exams in the background".into()),
                    Icon::RefreshCw,
                    None,
                    Some(switch_el(s.settings.background_sync)),
                )
                .focusable(true)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    let next = !s.settings.background_sync;
                    s.set_setting(SettingChange::BackgroundSync { value: next });
                }),
                group_item_row(
                    sc,
                    "onboarding.calendar_sync",
                    "Sync to device calendar",
                    Some("Keep your timetable classes on your phone calendar".into()),
                    Icon::CalendarDays,
                    None,
                    Some(switch_el(s.settings.calendar_sync)),
                )
                .focusable(true)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    if s.settings.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    let next = !s.settings.calendar_sync;
                    s.set_setting(SettingChange::CalendarSync { value: next });
                }),
            ],
        ));

    let body = if !s.is_demo() {
        let mut extra_rows = vec![
            group_item_row(
                sc,
                "onboarding.otp_autofill",
                "OTP auto-fill",
                Some(
                    "Fills in VTOP's login OTP so the app can check for changes while closed"
                        .into(),
                ),
                Icon::Mail,
                None,
                Some(lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant)),
            )
            .focusable(true)
            .on_press(|s: &mut AppState| s.open_otp_autofill_sheet()),
        ];
        let show_vitian = s
            .shell_view
            .as_ref()
            .is_some_and(|v| v.features.vitian_backup && v.vitian.available);
        if show_vitian {
            extra_rows.push(
                group_item_row(
                    sc,
                    "onboarding.vitian_backup",
                    "Backup session",
                    Some(
                        "Stays signed in longer so pages keep refreshing without OTP prompts"
                            .into(),
                    ),
                    Icon::ShieldCheck,
                    None,
                    Some(lucide(Icon::ChevronRight, 18.0, sc.on_surface_variant)),
                )
                .focusable(true)
                .on_press(|s: &mut AppState| s.push(crate::state::SubScreen::VitianBackup)),
            );
        }
        body.child(list_group(
            sc,
            "onboarding.automation",
            Some("Automatic sign-in"),
            extra_rows,
        ))
    } else {
        body
    };

    let done_btn = el()
        .key("onboarding.done")
        .role("button")
        .label("Done")
        .focusable(true)
        .w_full()
        .h(52.0)
        .radius(999.0)
        .fill(sc.primary)
        .center()
        .press_scale(0.97)
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if s.settings.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.finish_onboarding();
        })
        .child(text("Done").sp(ty::TITLE_SMALL_EMPH).color(sc.on_primary));

    col()
        .key("onboarding.screen")
        .w_full()
        .h_full()
        .fill(sc.background)
        .items_center()
        .child(
            col().w_full().max_w(480.0).h_full().child(body).child(
                el().w_full()
                    .px(20.0)
                    .pt(12.0)
                    .pb(bottom_inset.max(16.0) + 8.0)
                    .child(done_btn),
            ),
        )
}
