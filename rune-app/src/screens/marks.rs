//! Pixel-parity port of `features/marks/` (`MarksScreen.kt`, `MarksCard.kt`, `WeightBar.kt`,
//! `AssessmentRow.kt`, `Score.kt`): All/Theory/Lab filter, weighted score + StatusChip + WeightBar
//! (gated on `calculated_insights`), Sparkles latest footer, spring-expanding `surfaceContainerHigh`
//! assessment panel with `surfaceContainerHighest` Total bar, `InsightsHint`, and `UpdatedFooter`.

use crate::design::SpFont;
use rune::{El, Transition, col, el, row, text};
use vmate_domain::policy::settings_rows::rows::SettingsPage;
use vtop_analytics::marks::{Assessment, MarksCourse, ScoreBand};
use vtop_analytics::records::ClassKind;

use crate::design::{
    Choice, Scheme, Tone, connected_choice, empty_state, kind_chip, problem_banner, problem_view,
    progress_bar, section_card, semester_dropdown, skeleton_list, springs, status_chip, ty,
    updated_footer_live, weight_bar,
};
use crate::icons::{Icon, lucide};
use crate::state::{AppState, AttendanceFilter, SemesterTarget, SubScreen};

pub fn view(s: &AppState, sc: Scheme) -> El {
    let mut root = col().key("marks-screen").w_full().gap(12.0);
    if s.settings.semester_picker {
        root = root.child(semester_dropdown(s, SemesterTarget::Marks, sc));
    }

    if s.marks.is_none() {
        if s.page_loading.contains("marks") || s.syncing {
            return root.child(skeleton_list(sc, 4));
        }
        if let Some(err) = s.page_error.get("marks") {
            return root.child(problem_view(
                sc,
                "marks-error",
                "Couldn't load marks",
                err.clone(),
                |s| s.refresh_current_page(),
            ));
        }
    }

    let Some(marks) = s.marks.as_ref().filter(|m| !m.courses.is_empty()) else {
        return root.child(empty_state(
            sc,
            "marks-empty",
            Icon::ClipboardList,
            "No marks yet",
            "",
        ));
    };

    if let Some(err) = s.page_error.get("marks") {
        root = root.child(problem_banner(sc, err.clone(), |s| {
            s.refresh_current_page()
        }));
    }

    let all_n = marks.courses.len();
    let lab_n = marks
        .courses
        .iter()
        .filter(|c| c.kind == ClassKind::Lab)
        .count();
    let theory_n = all_n.saturating_sub(lab_n);
    let show_filter = lab_n > 0 && lab_n < all_n;
    let active_filter = if show_filter {
        s.marks_filter
    } else {
        AttendanceFilter::All
    };

    if show_filter {
        let counts = [all_n, theory_n, lab_n];
        let filter_idx = AttendanceFilter::ALL
            .iter()
            .position(|k| *k == active_filter)
            .unwrap_or(0);
        let filter_bar = connected_choice(
            sc,
            "marks.filter",
            sc.content_w,
            AttendanceFilter::ALL
                .iter()
                .enumerate()
                .map(|(i, k)| {
                    Choice::new(
                        k.label().to_lowercase(),
                        format!("{} {}", k.label(), counts[i]),
                        Some(k.icon()),
                    )
                })
                .collect(),
            filter_idx,
            true,
            |s: &mut AppState, i| s.marks_filter = AttendanceFilter::ALL[i],
        );
        root = root.child(filter_bar);
    }

    let filter_tag = match active_filter {
        AttendanceFilter::All => "all",
        AttendanceFilter::Theory => "theory",
        AttendanceFilter::Lab => "lab",
    };
    let mut course_list = col()
        .key(format!("marks.list.{filter_tag}"))
        .w_full()
        .gap(12.0)
        .transition(Transition::opacity())
        .motion(springs::default_spatial())
        .claims_drag_axis(true)
        .on_drag(move |s: &mut AppState, d, tx| {
            if !show_filter {
                return;
            }
            if d.phase == rune::Phase::Up
                && !d.cancelled()
                && d.dx.abs() > 48.0
                && d.dx.abs() > d.dy.abs() * 1.4
            {
                let cur = AttendanceFilter::ALL
                    .iter()
                    .position(|k| *k == s.marks_filter)
                    .unwrap_or(0);
                let next = if d.dx < 0.0 {
                    (cur + 1).min(2)
                } else {
                    cur.saturating_sub(1)
                };
                if next != cur {
                    s.marks_filter = AttendanceFilter::ALL[next];
                    if s.settings.haptics {
                        tx.haptic(rune::Haptic::Selection);
                    }
                }
            }
        });
    let insights = s.settings.calculated_insights;
    for c in marks.courses.iter().filter(|c| match active_filter {
        AttendanceFilter::All => true,
        AttendanceFilter::Theory => c.kind != ClassKind::Lab,
        AttendanceFilter::Lab => c.kind == ClassKind::Lab,
    }) {
        let expanded = s.marks_open.contains(&c.key);
        course_list = course_list.child(marks_card(c, expanded, insights, sc));
    }
    root = root.child(course_list);

    if !insights {
        root = root.child(insights_hint(sc));
    }

    root = root.child(updated_footer_live(
        sc,
        s.page_updated_ms.get("marks").copied(),
        s.now_ms,
        s.page_loading.contains("marks"),
    ));

    root
}

pub fn band_tone(band: ScoreBand, sc: Scheme) -> Tone {
    match band {
        ScoreBand::Strong => sc.success,
        ScoreBand::Fair => sc.warning,
        ScoreBand::Low | ScoreBand::Absent => sc.danger,
        ScoreBand::NotPosted => sc.neutral,
    }
}

/// Half-up rounding to 2 decimals with trailing zeros stripped (`Score.kt:Double.marks()`).
fn fmt_mark(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let scaled = if v >= 0.0 {
        (v * 100.0 + 0.5 + 1e-9).floor() as i64
    } else {
        -((-v) * 100.0 + 0.5 + 1e-9).floor() as i64
    };
    if scaled == 0 {
        return "0".into();
    }
    let sign = if scaled < 0 { "-" } else { "" };
    let abs = scaled.unsigned_abs();
    let whole = abs / 100;
    let frac = abs % 100;
    if frac == 0 {
        format!("{sign}{whole}")
    } else if frac % 10 == 0 {
        format!("{sign}{whole}.{}", frac / 10)
    } else {
        format!("{sign}{whole}.{frac:02}")
    }
}

/// Half-up rounding to 0 decimals (`Score.kt:Double.percentLabel()`).
fn fmt_percent(v: f64) -> String {
    if !v.is_finite() {
        return "0%".into();
    }
    let n = if v >= 0.0 {
        (v + 0.5 + 1e-9).floor() as i64
    } else {
        -((-v) + 0.5 + 1e-9).floor() as i64
    };
    format!("{n}%")
}

/// `Score.kt:Assessment.scoreLabel`.
fn score_label(a: &Assessment) -> String {
    if a.band == ScoreBand::Absent {
        "Absent".into()
    } else if let Some(s) = a.scored {
        format!("{} / {}", fmt_mark(s), fmt_mark(a.max))
    } else {
        "Not posted".into()
    }
}

fn join_non_blank(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// `InsightsHint.kt`: centered pill prompting the user to enable Insights in Settings.
fn insights_hint(sc: Scheme) -> El {
    row().w_full().center().py(4.0).child(
        row()
            .key("insights.hint")
            .role("button")
            .label("Turn on Insights in Settings for tips & calculators")
            .focusable(true)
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
                    .wrap()
                    .shrink(),
            )
            .child(lucide(Icon::ChevronRight, 16.0, sc.on_surface_variant)),
    )
}

fn marks_card(c: &MarksCourse, expanded: bool, insights: bool, sc: Scheme) -> El {
    let tone = band_tone(c.band, sc);
    let key_clone = c.key.clone();
    let name = if c.name.trim().is_empty() {
        c.code.clone()
    } else {
        c.name.clone()
    };
    let latest = if insights {
        c.latest.and_then(|i| c.assessments.get(i as usize))
    } else {
        None
    };
    let assessed = c.max_weighted > 0.0;

    let mut a11y_parts = vec![
        name.clone(),
        if insights {
            if assessed {
                format!("{} of {}", fmt_mark(c.weighted), fmt_mark(c.max_weighted))
            } else {
                "no marks yet".into()
            }
        } else {
            format!("{} assessments", c.assessments.len())
        },
    ];
    if let Some(lat) = latest {
        a11y_parts.push(format!("latest {} {}", lat.title, score_label(lat)));
    }
    a11y_parts.push(if expanded { "expanded" } else { "collapsed" }.into());

    let mut head = row().w_full().gap(12.0).items_start().child(
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(4.0)
            .child(
                text(name)
                    .sp(ty::TITLE_MEDIUM)
                    .color(sc.on_surface)
                    .wrap()
                    .max_lines(2),
            )
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(kind_chip(c.kind == ClassKind::Lab, c.is_project, sc))
                    .child(
                        text(c.code.clone())
                            .sp(ty::LABEL_MEDIUM)
                            .color(sc.on_surface_variant)
                            .truncate(),
                    ),
            ),
    );

    if insights {
        let mut right_score = col().items_end().gap(4.0).child(
            row()
                .child(
                    text(fmt_mark(c.weighted))
                        .sp(ty::HEADLINE_MEDIUM_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text(format!(" / {}", fmt_mark(c.max_weighted)))
                        .sp(ty::HEADLINE_MEDIUM_EMPH)
                        .color(sc.on_surface_variant),
                ),
        );
        if let Some(pct) = c.percent {
            right_score = right_score.child(status_chip(fmt_percent(pct), tone, false, sc.card));
        }
        head = head.child(right_score);
    }

    let middle = if insights {
        let segments: Vec<(f32, f32, rune::Color)> = c
            .assessments
            .iter()
            .filter_map(|a| {
                let wt = a.weightage?;
                if a.reevaluation || (a.scored.is_none() && a.band != ScoreBand::Absent) {
                    return None;
                }
                let fill = ((a.weighted.unwrap_or(0.0) / wt) as f32).clamp(0.0, 1.0);
                Some((wt as f32, fill, band_tone(a.band, sc).base))
            })
            .collect();
        weight_bar(&segments, sc).my(12.0)
    } else {
        el().h(12.0)
    };

    let mut footer = row().w_full().center_y().gap(4.0);
    if insights {
        let to_come = (100.0 - c.max_weighted).max(0.0);
        if let Some(lat) = latest {
            let lt = band_tone(lat.band, sc);
            footer = footer.child(lucide(Icon::Sparkles, 14.0, lt.base)).child(
                text(format!("{} · {}", lat.title, score_label(lat)))
                    .sp(ty::LABEL_LARGE)
                    .color(sc.on_surface_variant)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .truncate(),
            );
        } else {
            footer = footer.child(
                text("No marks yet")
                    .sp(ty::LABEL_LARGE)
                    .color(sc.on_surface_variant)
                    .grow(1.0)
                    .shrink(),
            );
        }
        footer = footer.child(
            text(if to_come > 0.0 {
                format!("{} to come", fmt_mark(to_come))
            } else {
                "All assessed".into()
            })
            .sp(ty::LABEL_MEDIUM)
            .color(sc.on_surface_variant),
        );
    } else {
        let count = c.assessments.len();
        footer = footer.child(
            text(if count == 0 {
                "No marks yet".into()
            } else {
                format!(
                    "{count} {}",
                    if count == 1 {
                        "assessment"
                    } else {
                        "assessments"
                    }
                )
            })
            .sp(ty::LABEL_LARGE)
            .color(sc.on_surface_variant)
            .grow(1.0)
            .shrink(),
        );
    }
    footer = footer.child(
        el().size(18.0, 18.0)
            .center()
            .rotate(if expanded { std::f32::consts::PI } else { 0.0 })
            .rotate_motion(springs::default_spatial())
            .child(lucide(Icon::ChevronDown, 16.0, sc.on_surface_variant)),
    );

    let mut card = section_card(sc, format!("marks-{}", c.key))
        .role("button")
        .label(a11y_parts.join(", "))
        .focusable(true)
        .press_scale(0.99)
        .motion(springs::default_spatial())
        .on_press(move |s: &mut AppState| {
            if !s.marks_open.remove(&key_clone) {
                s.marks_open.insert(key_clone.clone());
            }
        })
        .child(head)
        .child(middle)
        .child(footer);

    if expanded {
        let faculty_line = join_non_blank(&[&c.faculty, &c.slot]);
        let mut inner = col()
            .w_full()
            .px(12.0)
            .pt(12.0)
            .pb(if c.assessments.is_empty() { 12.0 } else { 0.0 })
            .gap(0.0);

        if !faculty_line.is_empty() {
            inner = inner.child(
                row()
                    .gap(4.0)
                    .center_y()
                    .child(lucide(Icon::User, 14.0, sc.on_surface_variant))
                    .child(
                        text(faculty_line)
                            .sp(ty::LABEL_LARGE)
                            .color(sc.on_surface_variant)
                            .truncate(),
                    ),
            );
        }

        for (i, a) in c.assessments.iter().enumerate() {
            if i > 0 {
                inner = inner.child(el().w_full().h(sc.hair).fill(sc.outline_variant.alpha(0.6)));
            }
            inner = inner.child(assessment_row(
                c,
                i,
                a,
                insights && c.latest == Some(i as i32),
                insights,
                sc,
            ));
        }

        let mut panel = col()
            .key(format!("marks-panel-{}", c.key))
            .w_full()
            .mt(12.0)
            .radius(16.0)
            .clip_rounded(16.0)
            .fill(sc.surface_container_high)
            .transition(Transition::opacity())
            .motion(springs::default_spatial())
            .child(inner);

        if insights && !c.assessments.is_empty() {
            let total_bar = row()
                .w_full()
                .px(12.0)
                .py(12.0)
                .fill(sc.surface_container_highest)
                .justify_between()
                .center_y()
                .child(text("Total").sp(ty::TITLE_SMALL).color(sc.on_surface))
                .child(
                    text(format!(
                        "{}% → {}",
                        fmt_mark(c.max_weighted),
                        fmt_mark(c.weighted)
                    ))
                    .sp(ty::TITLE_SMALL)
                    .color(sc.on_surface),
                );
            panel = panel.child(total_bar);
        }

        card = card.child(panel);
    }

    card
}

/// `AssessmentRow.kt`: weighted chip (insights), title, Latest / Re-evaluation chips, score,
/// progress bar (insights) or raw weightage line (insights off), and remark.
fn assessment_row(
    c: &MarksCourse,
    i: usize,
    a: &Assessment,
    latest: bool,
    insights: bool,
    sc: Scheme,
) -> El {
    let tone = if insights {
        band_tone(a.band, sc)
    } else if a.band == ScoreBand::Absent {
        sc.danger
    } else {
        sc.neutral
    };
    let weighted_val = if insights {
        a.weighted
    } else {
        a.reported_weighted
    };
    let score_txt = score_label(a);

    let mut a11y_parts = vec![a.title.clone(), score_txt.clone()];
    if let Some(wt) = a.weightage {
        let w_part = match weighted_val {
            Some(w) => format!("weightage {}, weighted {}", fmt_mark(wt), fmt_mark(w)),
            None => format!("weightage {}", fmt_mark(wt)),
        };
        a11y_parts.push(w_part);
    }
    if let Some(rem) = a.remark.as_ref().filter(|r| !r.trim().is_empty()) {
        a11y_parts.push(rem.clone());
    }

    let mut top = row().w_full().gap(8.0).center_y();
    if insights {
        top = match a.weightage {
            Some(_) => top.child(
                el().min_w(48.0)
                    .h(30.0)
                    .px(6.0)
                    .radius(10.0)
                    .fill(tone.subtle)
                    .center()
                    .child(
                        text(
                            weighted_val
                                .map(|w| format!("+{}", fmt_mark(w)))
                                .unwrap_or_else(|| "–".into()),
                        )
                        .sp(ty::LABEL_MEDIUM)
                        .color(tone.on_subtle),
                    ),
            ),
            None => top.child(el().size(10.0, 10.0).radius(3.0).fill(tone.base)),
        };
    }

    top = top.child(
        text(a.title.clone())
            .sp(ty::TITLE_SMALL)
            .color(sc.on_surface)
            .wrap()
            .max_lines(2)
            .grow(1.0)
            .shrink()
            .min_w(0.0),
    );
    if insights && latest {
        top = top.child(status_chip("Latest", sc.accent, false, sc.card));
    }
    if insights && a.reevaluation {
        top = top.child(status_chip(
            "Re-evaluation",
            band_tone(ScoreBand::NotPosted, sc),
            false,
            sc.card,
        ));
    }
    top = match a.scored.filter(|_| a.band != ScoreBand::Absent) {
        Some(v) => top.child(
            row()
                .child(
                    text(fmt_mark(v))
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text(format!(" / {}", fmt_mark(a.max)))
                        .sp(ty::TITLE_SMALL)
                        .color(sc.on_surface_variant),
                ),
        ),
        None => top.child(status_chip(score_txt, tone, false, sc.card)),
    };

    let mut r = col()
        .key(format!("asmt-{}-{i}", c.key))
        .label(a11y_parts.join(", "))
        .w_full()
        .py(12.0)
        .gap(0.0)
        .child(top);

    if insights {
        if a.scored.is_some() || a.weightage.is_some() {
            let mut bar =
                row()
                    .w_full()
                    .mt(8.0)
                    .gap(12.0)
                    .center_y()
                    .child(el().grow(1.0).shrink().child(progress_bar(
                        format!("asmt-bar-{i}"),
                        (a.percent.unwrap_or(0.0) / 100.0) as f32,
                        4.0,
                        tone.base,
                        sc.surface_container_highest,
                    )));
            if let Some(wt) = a.weightage {
                bar = bar.child(
                    el().min_w(84.0).items_end().child(
                        text(format!(
                            "{}% → {}",
                            fmt_mark(wt),
                            weighted_val.map(fmt_mark).unwrap_or_else(|| "–".into())
                        ))
                        .sp(ty::LABEL_MEDIUM)
                        .color(sc.on_surface_variant),
                    ),
                );
            }
            r = r.child(bar);
        }
    } else if a.weightage.is_some() || weighted_val.is_some() {
        let mut parts: Vec<String> = Vec::new();
        if let Some(wt) = a.weightage {
            parts.push(format!("Weightage {}%", fmt_mark(wt)));
        }
        if let Some(w) = weighted_val {
            parts.push(format!("Weighted {}", fmt_mark(w)));
        }
        r = r.child(
            text(parts.join(" · "))
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant)
                .mt(4.0),
        );
    }

    if let Some(rem) = a.remark.as_ref().filter(|r| !r.trim().is_empty()) {
        r = r.child(
            text(rem.clone())
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant)
                .wrap()
                .mt(4.0),
        );
    }

    r
}
