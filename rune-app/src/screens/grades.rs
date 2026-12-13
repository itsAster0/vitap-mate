//! Port of `features/grades/` (`GradesScreen.kt`, `SemesterView.kt`, `SemesterSummaryCard.kt`,
//! `GradeCard.kt`, `GradeDetailsPanel.kt`, `GradeBadge.kt`, `GradeLegend.kt`, `HistoryView.kt`,
//! `CgpaCard.kt`, `GradeMix.kt`, `GpaTrend.kt`, `HistoryCourseCard.kt`, `PlannerView.kt`,
//! `PlanCourseCard.kt`): semester grades with on-demand cutoff/details fetch, grade history with
//! interactive GPA trend & curriculum breakdown, and full GPA planner with editable base CGPA/credits.

use std::collections::BTreeMap;

use crate::design::SpFont;
use rune::{Color, El, Haptic, InputMode, Transition, col, el, row, text, text_input};
use vmate_domain::policy::settings_rows::rows::SettingsPage;
use vtop_analytics::grades_plan::{
    GradeCount, GradeCourse, GradeDetails, GradeSession, HistoryCourse, PlannedCourse,
    TargetOutlook, plan_gpa, semester_summary,
};

use crate::design::{
    ButtonKind, Choice, Scheme, button, circular_wavy_progress, connected_choice, empty_state,
    grade_tone, problem_banner, problem_view, progress_bar, row_corners, section_header,
    section_header_el, segmented_corners, semester_dropdown, skeleton_box, skeleton_list, springs,
    tone_badge, ty, updated_footer_live,
};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};
use crate::state::{AppState, SemesterTarget, SubScreen};

/// Grades offered in the GPA planner (`PlanCourseCard.kt`: S through F; N carries no points).
const GRADES: [&str; 7] = ["S", "A", "B", "C", "D", "E", "F"];

pub fn view(s: &AppState, sc: Scheme) -> El {
    let insights = s.settings.calculated_insights;
    let mut options = vec![
        Choice::new("semester", "Semester", Some(Icon::GraduationCap)),
        Choice::new("history", "History", Some(Icon::History)),
    ];
    if insights {
        options.push(Choice::new("planner", "Planner", Some(Icon::Calculator)));
    }
    let active_view = if insights {
        s.grades_view.min(2)
    } else {
        s.grades_view.min(1)
    };
    let choice = connected_choice(
        sc,
        "grades.view",
        sc.content_w,
        options,
        active_view,
        true,
        |s: &mut AppState, i| s.grades_view = i,
    );
    let max_idx = if insights { 2usize } else { 1usize };
    let body = match active_view {
        0 => semester(s, insights, sc),
        1 => history(s, insights, sc),
        _ => planner(s, sc),
    };
    let mut root = col()
        .key("grades-screen")
        .w_full()
        .gap(12.0)
        .claims_drag_axis(true)
        .on_drag(move |s: &mut AppState, d, tx| {
            if d.phase == rune::Phase::Up
                && !d.cancelled()
                && d.dx.abs() > 48.0
                && d.dx.abs() > d.dy.abs() * 1.4
            {
                let cur = s.grades_view.min(max_idx);
                let next = if d.dx < 0.0 {
                    (cur + 1).min(max_idx)
                } else {
                    cur.saturating_sub(1)
                };
                if next != cur {
                    s.grades_view = next;
                    if s.settings.haptics {
                        tx.haptic(rune::Haptic::Selection);
                    }
                }
            }
        });
    if s.settings.semester_picker {
        root = root.child(semester_dropdown(s, SemesterTarget::Grades, sc));
    }
    root.child(choice).child(body)
}

fn join_non_blank(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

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

/// `GradeLegend.kt`: wrapping flow of 8x8 square dots and `"grade count"` labels.
fn grade_legend(counts: &[GradeCount], sc: Scheme) -> El {
    let mut r = row().w_full().flex_wrap().gaps(4.0, 12.0);
    for gc in counts {
        r = r.child(
            row()
                .gap(4.0)
                .center_y()
                .child(
                    el().size(8.0, 8.0)
                        .radius(2.0)
                        .fill(grade_tone(&gc.grade, sc).base),
                )
                .child(
                    text(format!("{} {}", gc.grade, gc.count))
                        .sp(ty::LABEL_MEDIUM)
                        .color(sc.on_surface_variant),
                ),
        );
    }
    r
}

fn semester(s: &AppState, insights: bool, sc: Scheme) -> El {
    if s.grades.is_none() {
        if s.page_loading.contains("grades") || s.syncing {
            return skeleton_list(sc, 4);
        }
        if let Some(err) = s.page_error.get("grades") {
            return problem_view(
                sc,
                "grades-error",
                "Couldn't load grades",
                err.clone(),
                |s| s.refresh_current_page(),
            );
        }
    }

    let Some(g) = s.grades.as_ref().filter(|g| !g.courses.is_empty()) else {
        return empty_state(
            sc,
            "grades-empty",
            Icon::School,
            "No grades for this semester",
            "",
        );
    };

    let mut out = col().w_full().gap(10.0);
    if let Some(err) = s.page_error.get("grades") {
        out = out.child(problem_banner(sc, err.clone(), |s| {
            s.refresh_current_page()
        }));
    }

    let n = g.courses.len();
    if insights {
        let sum = semester_summary(g.courses.clone(), s.grade_history.clone());
        let muted = sc.accent.on_subtle;
        let flexes: Vec<i32> = (0..n)
            .map(|i| {
                ((sum.course_credits.get(i).copied().flatten().unwrap_or(0.0) * 10.0).round()
                    as i32)
                    .max(5)
            })
            .collect();
        let total_flex: f32 = flexes.iter().map(|&f| f as f32).sum::<f32>().max(1.0);
        let bar_room = (sc.content_w - 32.0 - 3.0 * (n.saturating_sub(1) as f32)).max(1.0);

        let mut bars = row().w_full().gap(3.0);
        for (i, c) in g.courses.iter().enumerate() {
            let flex = flexes[i];
            let approx_w = bar_room * (flex as f32 / total_flex);
            let id = c.course_id.clone();
            let letter = c.grade.trim().to_uppercase();
            let mut seg = el()
                .key(format!("grades.summary.course.{i}"))
                .role("button")
                .label(format!("{}, grade {}", c.title, letter))
                .focusable(true)
                .grow(flex as f32)
                .shrink()
                .h(30.0)
                .my(6.0)
                .corners(row_corners(i, n, 15.0, 9.0))
                .fill(grade_tone(&c.grade, sc).base)
                .center()
                .press_scale(0.9)
                .on_press(move |s: &mut AppState| {
                    s.grades_open.insert(id.clone());
                    s.grade_open = Some(id.clone());
                    let needs_fetch = match s.grade_details.get(&id) {
                        None => true,
                        Some(d) => d.placeholder,
                    };
                    if needs_fetch && s.grade_details_loading.as_deref() != Some(id.as_str()) {
                        s.fetch_grade_details_now(id.clone());
                    }
                });
            if !letter.is_empty() && approx_w >= 16.0 {
                seg = seg.child(text(letter).sp(ty::LABEL_LARGE_EMPH).color(sc.background));
            }
            bars = bars.child(seg);
        }

        let mut side = col().pb(8.0).items_end();
        if sum.gpa.is_some() {
            side = side.child(
                text(format!("{} credits", fmt_credits(sum.credits)))
                    .sp(ty::LABEL_LARGE_EMPH)
                    .color(muted),
            );
        }
        side = side.child(
            text(format!("{n} courses"))
                .sp(ty::LABEL_LARGE_EMPH)
                .color(muted),
        );

        let gpa_el = match sum.gpa {
            Some(v) => text(format!("{v:.2}"))
                .sp(ty::DISPLAY_LARGE_EMPH)
                .color(sc.on_surface),
            None => text("—").sp(ty::DISPLAY_LARGE_EMPH).color(muted),
        };

        let mut summary = col()
            .key("grades.summary")
            .w_full()
            .padding(16.0)
            .radius(24.0)
            .fill(sc.accent.subtle)
            .child(
                row()
                    .w_full()
                    .items_end()
                    .child(
                        col()
                            .grow(1.0)
                            .child(text("Semester GPA").sp(ty::LABEL_MEDIUM_SEMI).color(muted))
                            .child(gpa_el),
                    )
                    .child(side),
            )
            .child(bars.mt(8.0));
        if !sum.counts.is_empty() {
            summary = summary.child(grade_legend(&sum.counts, sc).mt(4.0));
        }
        out = out.child(summary);
    } else {
        out = out.child(insights_hint(sc));
    }

    let mut list = col().w_full().gap(3.0);
    for (i, c) in g.courses.iter().enumerate() {
        let open = s.grades_open.contains(&c.course_id)
            || s.grade_open.as_deref() == Some(c.course_id.as_str());
        let is_loading = s.grade_details_loading.as_deref() == Some(c.course_id.as_str());
        let error = if open && s.grade_open.as_deref() == Some(c.course_id.as_str()) {
            s.grade_details_error.as_deref()
        } else {
            None
        };
        list = list.child(grade_card(
            c,
            s.grade_details.get(&c.course_id),
            open,
            is_loading,
            error,
            insights,
            segmented_corners(i, n, 28.0, 6.0),
            sc,
        ));
    }

    out.child(list).child(updated_footer_live(
        sc,
        s.page_updated_ms.get("grades").copied(),
        s.now_ms,
        s.page_loading.contains("grades"),
    ))
}

fn fmt_credits(c: f64) -> String {
    if (c - c.round()).abs() < 0.01 {
        format!("{:.0}", c.round())
    } else {
        format!("{c:.1}")
    }
}

/// `GradeBadge.kt`: Cookie9 for uppercase S, rounded tile otherwise; "–" when empty.
fn grade_badge(grade: &str, sc: Scheme) -> El {
    let letter = grade.trim().to_uppercase();
    let t = grade_tone(&letter, sc);
    let shown = if letter.is_empty() {
        "–".to_string()
    } else {
        letter.clone()
    };
    let g = text(shown).sp(ty::TITLE_MEDIUM_EMPH).color(t.on_subtle);
    if letter == "S" {
        expressive_badge(BadgeShape::Cookie9, 44.0, t.subtle, g)
    } else {
        el().size(44.0, 44.0)
            .radius(14.0)
            .fill(t.subtle)
            .center()
            .child(g)
    }
}

/// `GradeCard.kt` with inline `GradeDetailsPanel` and on-demand details fetching.
#[allow(clippy::too_many_arguments)]
fn grade_card(
    c: &GradeCourse,
    d: Option<&GradeDetails>,
    open: bool,
    loading: bool,
    error: Option<&str>,
    insights: bool,
    corners: [f32; 4],
    sc: Scheme,
) -> El {
    let id = c.course_id.clone();
    let title = if c.title.trim().is_empty() {
        c.code.clone()
    } else {
        c.title.clone()
    };
    let sub = join_non_blank(&[&c.code, &c.course_type]);
    let total_txt = if c.total.trim().is_empty() {
        "–".to_string()
    } else {
        c.total.clone()
    };
    let grade_desc = if c.grade.trim().is_empty() {
        "none"
    } else {
        c.grade.trim()
    };

    let mut info = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(title.clone())
            .sp(ty::TITLE_MEDIUM)
            .color(sc.on_surface)
            .wrap()
            .max_lines(2),
    );
    if !sub.is_empty() {
        info = info.child(
            text(sub)
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant)
                .truncate(),
        );
    }

    let head = row()
        .w_full()
        .center_y()
        .child(grade_badge(&c.grade, sc))
        .child(info.ml(12.0))
        .child(
            col()
                .items_end()
                .ml(12.0)
                .child(
                    text(total_txt.clone())
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text("total")
                        .sp(ty::LABEL_SMALL)
                        .color(sc.on_surface_variant),
                ),
        )
        .child(
            el().size(18.0, 18.0)
                .ml(4.0)
                .center()
                .rotate(if open { std::f32::consts::PI } else { 0.0 })
                .rotate_motion(springs::default_spatial())
                .child(lucide(Icon::ChevronDown, 16.0, sc.on_surface_variant)),
        );

    let mut card = col()
        .key(format!("grades.course.{}", c.course_id))
        .role("button")
        .label(format!(
            "{title}, grade {grade_desc}, total {total_txt}, {}",
            if open { "expanded" } else { "collapsed" }
        ))
        .focusable(true)
        .w_full()
        .padding(16.0)
        .corners(corners)
        .fill(sc.card)
        .press_scale(0.99)
        .motion(springs::default_spatial())
        .on_press(move |s: &mut AppState| {
            let was_open =
                s.grades_open.remove(&id) || s.grade_open.as_deref() == Some(id.as_str());
            if was_open {
                if s.grade_open.as_deref() == Some(id.as_str()) {
                    s.grade_open = s.grades_open.iter().next().cloned();
                }
            } else {
                s.grades_open.insert(id.clone());
                s.grade_open = Some(id.clone());
                let needs_fetch = match s.grade_details.get(&id) {
                    None => true,
                    Some(d) => d.placeholder,
                };
                if needs_fetch && s.grade_details_loading.as_deref() != Some(id.as_str()) {
                    s.fetch_grade_details_now(id.clone());
                }
            }
        })
        .child(head);
    if open {
        card = card.child(details_panel(c, d, loading, error, insights, sc).mt(12.0));
    }
    card
}

/// `GradeDetailsPanel.kt`: loading skeletons, error/retry, wrapping cutoff chips, unboxed mark
/// sections with insights-gated weighted totals & progress bars, and Ghost Refresh button.
fn details_panel(
    c: &GradeCourse,
    d: Option<&GradeDetails>,
    loading: bool,
    error: Option<&str>,
    insights: bool,
    sc: Scheme,
) -> El {
    let divider = el().w_full().h(sc.hair).fill(sc.outline_variant);
    let cid_refresh = c.course_id.clone();

    let Some(d) = d else {
        let mut wrap = col()
            .key(format!("grades.course.{}.details", c.course_id))
            .w_full()
            .gap(12.0)
            .transition(Transition::opacity())
            .motion(springs::default_spatial())
            .child(divider);
        if loading {
            wrap = wrap.child(
                col()
                    .w_full()
                    .gap(8.0)
                    .child(skeleton_box(sc, 0.0, 28.0, 8.0))
                    .child(skeleton_box(sc, 0.0, 44.0, 8.0))
                    .child(skeleton_box(sc, 0.0, 44.0, 8.0)),
            );
        } else if let Some(err_msg) = error {
            let cid_retry = c.course_id.clone();
            wrap = wrap.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Couldn't load the breakdown")
                                    .sp(ty::BODY_MEDIUM)
                                    .color(sc.on_surface_variant)
                                    .wrap(),
                            )
                            .child(
                                text(err_msg.to_string())
                                    .sp(ty::BODY_SMALL)
                                    .color(sc.danger.on_subtle)
                                    .wrap(),
                            ),
                    )
                    .child(
                        button(
                            sc,
                            format!("grades.course.{}.retry", c.course_id),
                            "Try again",
                            None,
                            ButtonKind::Ghost,
                        )
                        .on_press(move |s: &mut AppState| {
                            s.fetch_grade_details_now(cid_retry.clone());
                        }),
                    ),
            );
        } else {
            wrap = wrap.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        text("No breakdown for this course")
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface_variant)
                            .grow(1.0)
                            .shrink(),
                    )
                    .child(
                        button(
                            sc,
                            format!("grades.course.{}.refresh", c.course_id),
                            "Refresh",
                            Some(Icon::RefreshCw),
                            ButtonKind::Ghost,
                        )
                        .on_press(move |s: &mut AppState| {
                            s.fetch_grade_details_now(cid_refresh.clone());
                        }),
                    ),
            );
        }
        return wrap;
    };

    let mut panel = col()
        .key("grades.details")
        .w_full()
        .gap(0.0)
        .transition(Transition::opacity())
        .motion(springs::default_spatial())
        .child(divider);

    if !d.cutoffs.is_empty() {
        let heading = join_non_blank(&["Grade cut-offs", &c.grading_type]);
        let mut chips = row().w_full().flex_wrap().gap(6.0);
        for cut in &d.cutoffs {
            let hit = cut.grade.trim().eq_ignore_ascii_case(c.grade.trim());
            let t = grade_tone(&cut.grade, sc);
            chips = chips.child(
                row()
                    .key(format!("grades.cutoff.{}", cut.grade))
                    .px(10.0)
                    .py(5.0)
                    .gap(4.0)
                    .center_y()
                    .radius(if hit { 15.0 } else { 10.0 })
                    .fill(if hit { t.subtle } else { Color::TRANSPARENT })
                    .border(1.0, if hit { t.base } else { sc.outline_variant })
                    .child(
                        text(cut.grade.clone())
                            .sp(ty::LABEL_MEDIUM_SEMI)
                            .color(if hit { t.on_subtle } else { sc.on_surface }),
                    )
                    .child(text(cut.range.clone()).sp(ty::LABEL_MEDIUM).color(if hit {
                        t.on_subtle
                    } else {
                        sc.on_surface_variant
                    })),
            );
        }
        panel = panel
            .child(
                text(heading)
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.on_surface_variant)
                    .pt(12.0)
                    .pb(8.0),
            )
            .child(chips);
    }

    if !insights && !d.grand_total.is_empty() && d.sections.len() > 1 {
        panel = panel.child(
            row()
                .w_full()
                .pt(12.0)
                .justify_between()
                .center_y()
                .child(
                    text("Grand total")
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.on_surface_variant),
                )
                .child(
                    text(d.grand_total.clone())
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(sc.on_surface),
                ),
        );
    }

    for sec in &d.sections {
        let mut sec_head = row()
            .w_full()
            .pt(16.0)
            .pb(4.0)
            .justify_between()
            .center_y()
            .child(
                text(sec.title.clone())
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.on_surface_variant)
                    .grow(1.0)
                    .shrink()
                    .truncate(),
            );
        if insights && !sec.total.is_empty() {
            sec_head = sec_head.child(
                text(format!("{} weighted", sec.total))
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.on_surface),
            );
        } else if !insights && d.sections.len() == 1 && !d.grand_total.is_empty() {
            sec_head = sec_head.child(
                text(format!("Total {}", d.grand_total))
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(sc.on_surface),
            );
        }
        panel = panel.child(sec_head);

        for (i, m) in sec.marks.iter().enumerate() {
            if i > 0 {
                panel = panel.child(el().w_full().h(sc.hair).fill(sc.outline_variant.alpha(0.6)));
            }
            let tone = crate::screens::marks::band_tone(m.band, sc);
            let scored = if m.scored.is_empty() {
                "–"
            } else {
                &m.scored
            };
            let weighted = if m.weighted.is_empty() {
                "–"
            } else {
                &m.weighted
            };

            let mut bottom = row().w_full().mt(6.0).center_y();
            if insights {
                bottom = bottom
                    .gap(12.0)
                    .child(el().grow(1.0).shrink().child(progress_bar(
                        format!("grades.mark.bar.{i}"),
                        (m.percent.unwrap_or(0.0) / 100.0) as f32,
                        8.0,
                        tone.base,
                        sc.surface_container_highest,
                    )));
            }
            bottom = bottom.child(
                text(format!("{weighted} of {}", m.weightage))
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.on_surface_variant),
            );

            panel = panel.child(
                col()
                    .key(format!("grades.mark.{i}"))
                    .w_full()
                    .py(8.0)
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .center_y()
                            .child(
                                text(m.title.clone())
                                    .sp(ty::TITLE_SMALL)
                                    .color(sc.on_surface)
                                    .wrap()
                                    .max_lines(2)
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0),
                            )
                            .child(
                                row()
                                    .child(
                                        text(scored.to_string())
                                            .sp(ty::TITLE_SMALL)
                                            .color(sc.on_surface),
                                    )
                                    .child(
                                        text(format!(" / {}", m.max))
                                            .sp(ty::TITLE_SMALL)
                                            .color(sc.on_surface_variant),
                                    ),
                            ),
                    )
                    .child(bottom),
            );
        }
    }

    let mut refresh_btn = button(
        sc,
        format!("grades.course.{}.refresh", c.course_id),
        if loading { "Refreshing…" } else { "Refresh" },
        Some(Icon::RefreshCw),
        ButtonKind::Ghost,
    );
    if loading {
        refresh_btn = refresh_btn.opacity(0.6);
    } else {
        refresh_btn = refresh_btn.on_press(move |s: &mut AppState| {
            s.fetch_grade_details_now(cid_refresh.clone());
        });
    }
    panel = panel.child(
        row()
            .w_full()
            .pt(4.0)
            .justify_end()
            .center_y()
            .child(refresh_btn),
    );

    panel
}

struct TrendPoint {
    short: String,
    label: String,
    gpa: f64,
    credits: f64,
    courses: usize,
}

fn history(s: &AppState, insights: bool, sc: Scheme) -> El {
    if s.grade_history.is_none() {
        if s.page_loading.contains("grades") || s.syncing {
            return skeleton_list(sc, 4);
        }
        if let Some(err) = s.page_error.get("grades") {
            return problem_view(
                sc,
                "grades-history-error",
                "Couldn't load grade history",
                err.clone(),
                |s| s.refresh_current_page(),
            );
        }
    }

    let Some(h) = &s.grade_history else {
        return empty_state(
            sc,
            "grades-history-empty",
            Icon::History,
            "No grade history",
            "",
        );
    };

    let mut root = col().w_full().gap(10.0);
    if let Some(err) = s.page_error.get("grades") {
        root = root.child(problem_banner(sc, err.clone(), |s| {
            s.refresh_current_page()
        }));
    }

    let muted = sc.accent.on_subtle;
    let stat = |label: &str, v: &str| {
        let shown = if v.trim().is_empty() { "–" } else { v.trim() };
        col()
            .grow(1.0)
            .shrink()
            .px(12.0)
            .py(10.0)
            .radius(14.0)
            .fill(sc.surface.alpha(0.35))
            .child(
                text(shown.to_string())
                    .sp(ty::TITLE_LARGE_EMPH)
                    .color(sc.on_surface),
            )
            .child(
                text(label.to_string())
                    .sp(ty::LABEL_MEDIUM_SEMI)
                    .color(muted),
            )
    };

    let trend_points: Vec<TrendPoint> = if insights {
        h.sessions
            .iter()
            .filter_map(|x| {
                let gpa = x.gpa?;
                let credits: f64 = x.courses.iter().filter_map(|c| c.credits).sum();
                Some(TrendPoint {
                    short: x.short.clone(),
                    label: x.label.clone(),
                    gpa,
                    credits,
                    courses: x.courses.len(),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let has_trend = trend_points.len() >= 2;
    let blocks = if has_trend { 2 } else { 1 };

    let mut cgpa_block = col()
        .key("grades.cgpa")
        .w_full()
        .padding(16.0)
        .corners(segmented_corners(0, blocks, 24.0, 6.0))
        .fill(sc.accent.subtle);

    let who = join_non_blank(&[&h.name, &h.reg_no]);
    if !who.is_empty() {
        cgpa_block = cgpa_block.child(
            text(who)
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(muted)
                .truncate()
                .mb(12.0),
        );
    }

    let cgpa_str = if h.cgpa.trim().is_empty() {
        "—".to_string()
    } else {
        h.cgpa.trim().to_string()
    };
    cgpa_block = cgpa_block
        .child(text("CGPA").sp(ty::LABEL_MEDIUM_SEMI).color(muted))
        .child(
            text(cgpa_str)
                .sp(ty::DISPLAY_LARGE_EMPH)
                .color(sc.on_surface),
        )
        .child(
            row()
                .w_full()
                .mt(12.0)
                .gap(3.0)
                .child(stat("Credits earned", &h.credits_earned))
                .child(stat("Registered", &h.credits_registered)),
        );

    if !h.mix.is_empty() {
        cgpa_block = cgpa_block.child(grade_mix(&h.mix, sc).mt(16.0));
    }

    let mut cgpa_stack = col().w_full().gap(3.0).child(cgpa_block);
    if has_trend {
        let selected = s.grade_chart_selected.filter(|&i| i < trend_points.len());
        let mut trend_block = col()
            .key("grades.trend.block")
            .w_full()
            .padding(16.0)
            .gap(8.0)
            .corners(segmented_corners(1, 2, 24.0, 6.0))
            .fill(sc.accent.subtle)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        text("GPA by semester")
                            .sp(ty::LABEL_MEDIUM_SEMI)
                            .color(muted),
                    )
                    .child(if selected.is_some() {
                        text("Tap point to clear")
                            .sp(ty::LABEL_SMALL)
                            .color(muted.alpha(0.75))
                    } else {
                        text("Tap a semester")
                            .sp(ty::LABEL_SMALL)
                            .color(muted.alpha(0.75))
                    }),
            )
            .child(gpa_trend(&trend_points, selected, sc));

        if let Some(idx) = selected {
            let pt = &trend_points[idx];
            let delta = idx.checked_sub(1).map(|p| pt.gpa - trend_points[p].gpa);
            let mut detail_row = row()
                .key("grades.trend.selected")
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(8.0)
                .center_y()
                .radius(14.0)
                .fill(sc.surface.alpha(0.35))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(pt.label.clone())
                                .sp(ty::LABEL_LARGE_EMPH)
                                .color(sc.on_surface)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{} cr · {} {}",
                                fmt_credits(pt.credits),
                                pt.courses,
                                if pt.courses == 1 { "course" } else { "courses" }
                            ))
                            .sp(ty::LABEL_SMALL)
                            .color(muted),
                        ),
                )
                .child(
                    text(format!("SGPA {:.2}", pt.gpa))
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(sc.on_surface),
                );
            if let Some(d) = delta
                && d.abs() >= 0.005
            {
                let up = d > 0.0;
                detail_row = detail_row.child(tone_badge(
                    format!("{}{:.2}", if up { "+" } else { "−" }, d.abs()),
                    if up { sc.success } else { sc.danger },
                ));
            }
            trend_block = trend_block.child(detail_row);
        }
        cgpa_stack = cgpa_stack.child(trend_block);
    }

    root = root.child(cgpa_stack);

    if !insights {
        root = root.child(insights_hint(sc));
    }

    // Curriculum / credit distribution breakdown aggregated from history courses.
    let mut by_dist: BTreeMap<String, (f64, usize)> = BTreeMap::new();
    for sess in &h.sessions {
        for c in &sess.courses {
            let key = c.distribution.trim();
            if key.is_empty() {
                continue;
            }
            let entry = by_dist.entry(key.to_string()).or_insert((0.0, 0));
            entry.0 += c.credits.unwrap_or(0.0);
            entry.1 += 1;
        }
    }
    if !by_dist.is_empty() {
        let mut items: Vec<(String, f64, usize)> = by_dist
            .into_iter()
            .map(|(k, (cr, cnt))| (k, cr, cnt))
            .collect();
        items.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        let mut pills = row().w_full().flex_wrap().gap(6.0);
        for (dist, cr, cnt) in &items {
            pills = pills.child(
                row()
                    .px(10.0)
                    .py(6.0)
                    .gap(6.0)
                    .center_y()
                    .radius(12.0)
                    .fill(sc.surface_container_high)
                    .child(
                        text(dist.clone())
                            .sp(ty::LABEL_MEDIUM_SEMI)
                            .color(sc.on_surface),
                    )
                    .child(
                        text(format!("{} cr · {cnt}", fmt_credits(*cr)))
                            .sp(ty::LABEL_MEDIUM)
                            .color(sc.on_surface_variant),
                    ),
            );
        }
        root = root
            .child(section_header(
                sc,
                "Curriculum breakdown",
                Some(format!("{} categories", items.len())),
            ))
            .child(
                col()
                    .key("grades.curriculum")
                    .w_full()
                    .padding(14.0)
                    .radius(24.0)
                    .fill(sc.card)
                    .child(pills),
            );
    }

    let active_filter = s
        .grade_history_filter
        .as_deref()
        .filter(|f| h.filters.iter().any(|gc| gc.grade == *f));
    let filtered_sessions: Vec<(&GradeSession, Vec<&HistoryCourse>)> = h
        .sessions
        .iter()
        .filter_map(|sess| {
            let courses: Vec<&HistoryCourse> = match active_filter {
                None => sess.courses.iter().collect(),
                Some(f) => sess.courses.iter().filter(|c| c.grade == f).collect(),
            };
            if courses.is_empty() {
                None
            } else {
                Some((sess, courses))
            }
        })
        .collect();

    if h.course_count > 0 {
        let shown: usize = filtered_sessions.iter().map(|(_, cs)| cs.len()).sum();
        root = root.child(section_header(
            sc,
            "Courses",
            Some(format!("{shown} of {}", h.course_count)),
        ));

        // Grade filter ChoiceChip row (`HistoryView.kt:66-86`): All, S n, A n, ...
        if !h.filters.is_empty() {
            let mut chips = row().key("grades.filter").gap(8.0);
            let all_on = active_filter.is_none();
            let mut all_chip = row()
                .key("grades.filter.all")
                .role("tab")
                .label("All")
                .checked(all_on)
                .focusable(true)
                .h(34.0)
                .px(12.0)
                .gap(6.0)
                .center()
                .radius(10.0)
                .press_scale(0.95)
                .motion(springs::fast_spatial())
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.grade_history_filter = None;
                });
            all_chip = if all_on {
                all_chip.fill(sc.secondary_container).child(lucide(
                    Icon::Check,
                    16.0,
                    sc.on_secondary_container,
                ))
            } else {
                all_chip.border(1.0, sc.outline_variant)
            };
            all_chip = all_chip.child(text("All").sp(ty::LABEL_LARGE).color(if all_on {
                sc.on_secondary_container
            } else {
                sc.on_surface_variant
            }));
            chips = chips.child(all_chip);

            for gc in &h.filters {
                let on = active_filter == Some(gc.grade.as_str());
                let grade_val = gc.grade.clone();
                let mut chip = row()
                    .key(format!("grades.filter.{}", gc.grade))
                    .role("tab")
                    .label(format!("{} {}", gc.grade, gc.count))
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
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        if s.grade_history_filter.as_deref() == Some(grade_val.as_str()) {
                            s.grade_history_filter = None;
                        } else {
                            s.grade_history_filter = Some(grade_val.clone());
                        }
                    });
                chip = if on {
                    chip.fill(sc.secondary_container).child(lucide(
                        Icon::Check,
                        16.0,
                        sc.on_secondary_container,
                    ))
                } else {
                    chip.border(1.0, sc.outline_variant)
                };
                chip = chip.child(
                    text(format!("{}  {}", gc.grade, gc.count))
                        .sp(ty::nums(ty::LABEL_LARGE))
                        .color(if on {
                            sc.on_secondary_container
                        } else {
                            sc.on_surface_variant
                        }),
                );
                chips = chips.child(chip);
            }

            root = root.child(
                el().key("grades.filter.scroll")
                    .w_full()
                    .pt(2.0)
                    .pb(4.0)
                    .scroll_x()
                    .scroll_x_wheel(true)
                    .child(chips.pr(8.0)),
            );
        }
    }

    if filtered_sessions.is_empty() {
        root = root.child(empty_state(
            sc,
            "grades.history.empty",
            Icon::FileText,
            "No courses yet",
            "",
        ));
    }

    for (sess, courses) in filtered_sessions {
        let trailing = if insights {
            sess.gpa.map(|g| {
                el().px(10.0)
                    .py(3.0)
                    .radius(11.0)
                    .fill(sc.surface_container_high)
                    .child(
                        text(format!("GPA {g:.2}"))
                            .sp(ty::LABEL_MEDIUM_SEMI)
                            .color(sc.on_surface),
                    )
            })
        } else {
            None
        };
        root = root.child(section_header_el(sc, sess.label.clone(), trailing));

        let n = courses.len();
        let mut list = col().w_full().gap(3.0);
        for (i, c) in courses.iter().enumerate() {
            let hkey = format!("history/{}", c.key);
            let open = s.grades_open.contains(&hkey);
            list = list.child(history_course_card(
                c,
                open,
                segmented_corners(i, n, 28.0, 6.0),
                sc,
            ));
        }
        root = root.child(list);
    }

    root.child(updated_footer_live(
        sc,
        s.page_updated_ms.get("grades").copied(),
        s.now_ms,
        s.page_loading.contains("grades"),
    ))
}

/// `GradeMix.kt`: segmented bar of grade letters across all history + wrapping legend.
fn grade_mix(counts: &[GradeCount], sc: Scheme) -> El {
    let total: f32 = counts.iter().map(|c| c.count as f32).sum::<f32>().max(1.0);
    let n = counts.len();
    let room = (sc.content_w - 32.0 - 3.0 * (n.saturating_sub(1) as f32)).max(1.0);
    let mut bar = row().w_full().gap(3.0).h(30.0);
    for (i, gc) in counts.iter().enumerate() {
        let approx_w = room * (gc.count as f32 / total);
        let mut seg = el()
            .grow(gc.count as f32)
            .shrink()
            .h(30.0)
            .corners(row_corners(i, n, 15.0, 9.0))
            .fill(grade_tone(&gc.grade, sc).base)
            .center();
        if approx_w >= 18.0 {
            seg = seg.child(
                text(gc.grade.clone())
                    .sp(ty::LABEL_LARGE_EMPH)
                    .color(sc.background),
            );
        }
        bar = bar.child(seg);
    }
    col()
        .key("grades.mix")
        .w_full()
        .gap(8.0)
        .child(bar)
        .child(grade_legend(counts, sc))
}

/// `HistoryCourseCard.kt`: grade badge, 2-line title, code·distribution, credits right column,
/// and expandable theory/lab/project components.
fn history_course_card(c: &HistoryCourse, open: bool, corners: [f32; 4], sc: Scheme) -> El {
    let has_parts = !c.components.is_empty();
    let sub = join_non_blank(&[&c.code, &c.distribution]);

    let mut info = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(c.title.clone())
            .sp(ty::TITLE_MEDIUM)
            .color(sc.on_surface)
            .wrap()
            .max_lines(2),
    );
    if !sub.is_empty() {
        info = info.child(
            text(sub)
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant)
                .truncate(),
        );
    }

    let mut top = row()
        .w_full()
        .center_y()
        .child(grade_badge(&c.grade, sc))
        .child(info.ml(12.0));

    if let Some(cr) = c.credits {
        top = top.child(
            col()
                .items_end()
                .ml(12.0)
                .child(
                    text(fmt_credits(cr))
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text(if (cr - 1.0).abs() < 0.01 {
                        "credit"
                    } else {
                        "credits"
                    })
                    .sp(ty::LABEL_SMALL)
                    .color(sc.on_surface_variant),
                ),
        );
    }

    // Keep 16dp trailing space even without components so credit columns stay aligned.
    top = top.child(if has_parts {
        el().size(16.0, 16.0)
            .ml(8.0)
            .center()
            .rotate(if open { std::f32::consts::PI } else { 0.0 })
            .rotate_motion(springs::default_spatial())
            .child(lucide(Icon::ChevronDown, 16.0, sc.on_surface_variant))
    } else {
        el().w(16.0).h(1.0).ml(8.0)
    });

    let mut desc = format!("{}, grade {}", c.title, c.grade);
    if let Some(cr) = c.credits {
        desc.push_str(&format!(", {} credits", fmt_credits(cr)));
    }

    let mut card = col()
        .key(format!("grades.history.{}", c.key))
        .label(desc)
        .w_full()
        .padding(16.0)
        .corners(corners)
        .fill(sc.card)
        .motion(springs::default_spatial())
        .child(top);

    if has_parts {
        let hkey = format!("history/{}", c.key);
        card = card
            .role("button")
            .focusable(true)
            .press_scale(0.99)
            .on_press(move |s: &mut AppState| {
                if !s.grades_open.remove(&hkey) {
                    s.grades_open.insert(hkey.clone());
                }
            });
    }

    if open && has_parts {
        let mut parts_col = col()
            .w_full()
            .mt(12.0)
            .gap(8.0)
            .transition(Transition::opacity())
            .motion(springs::default_spatial())
            .child(el().w_full().h(sc.hair).fill(sc.outline_variant));
        for part in &c.components {
            let mut r = row().w_full().gap(8.0).center_y().child(
                text(part.label.clone())
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.on_surface)
                    .grow(1.0)
                    .shrink(),
            );
            if !part.declared.is_empty() {
                r = r.child(
                    text(format!("Declared {}", part.declared))
                        .sp(ty::LABEL_MEDIUM)
                        .color(sc.on_surface_variant),
                );
            }
            parts_col = parts_col.child(r);
        }
        card = card.child(parts_col);
    }

    card
}

/// `StepButton` (`Connected.kt:32-35`): 34dp tonal round stepper with 16dp icon.
fn step_btn(
    sc: Scheme,
    key: impl Into<String>,
    label: &'static str,
    icon: Icon,
    enabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let base = el()
        .key(key.into())
        .role("button")
        .label(label)
        .size(34.0, 34.0)
        .radius(17.0)
        .fill(sc.secondary_container)
        .center()
        .child(lucide(icon, 16.0, sc.on_secondary_container));
    if enabled {
        base.focusable(true).press_scale(0.9).on_press(
            move |s: &mut AppState, tx: &mut rune::Tx| {
                if sc.haptics {
                    tx.haptic(Haptic::Selection);
                }
                on_press(s);
            },
        )
    } else {
        base.opacity(0.4)
    }
}

fn planner(s: &AppState, sc: Scheme) -> El {
    let hist_cgpa = s
        .grade_history
        .as_ref()
        .and_then(|h| h.cgpa.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite());
    // Kotlin `PlannerView.kt:60` uses `creditsRegistered` for completed credits.
    let hist_credits = s
        .grade_history
        .as_ref()
        .and_then(|h| h.credits_registered.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite());

    let fallback_cgpa = s.plan_base_cgpa.or(hist_cgpa);
    let fallback_credits = s.plan_base_credits.or(hist_credits);
    let typed_cgpa = s.plan_cgpa_input.text.trim();
    let typed_credits = s.plan_credits_input.text.trim();

    let cgpa_str = if s.plan_inputs_open {
        typed_cgpa.to_string()
    } else if !typed_cgpa.is_empty() {
        typed_cgpa.to_string()
    } else {
        fallback_cgpa.map(|v| format!("{v:.2}")).unwrap_or_default()
    };
    let done_str = if s.plan_inputs_open {
        typed_credits.to_string()
    } else if !typed_credits.is_empty() {
        typed_credits.to_string()
    } else {
        fallback_credits.map(fmt_credits).unwrap_or_default()
    };

    let plan = plan_gpa(
        s.plan_rows
            .iter()
            .map(|r| PlannedCourse {
                credits: r.credits,
                grade: r.grade.clone(),
            })
            .collect(),
        cgpa_str.clone(),
        done_str.clone(),
        s.plan_target,
    );

    let ink = sc.accent.on_subtle;
    let ring_tone = grade_tone(&plan.letter, sc);
    let count = s.plan_rows.len();
    let has_target = plan.needed.is_some();

    let mut projected = row().gap(4.0).center_y();
    match (plan.current, plan.projected) {
        (Some(c), Some(p)) => {
            projected = projected
                .child(text(format!("{c:.2}")).sp(ty::BODY_LARGE).color(ink))
                .child(lucide(Icon::ArrowRight, 14.0, ink))
                .child(
                    text(format!("{p:.2}"))
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(sc.on_surface),
                );
            if plan.delta.abs() >= 0.005 {
                let up = plan.delta > 0.0;
                projected = projected.child(
                    tone_badge(
                        format!("{}{:.2}", if up { "+" } else { "−" }, plan.delta.abs()),
                        if up { sc.success } else { sc.danger },
                    )
                    .ml(4.0),
                );
            }
        }
        _ => projected = projected.child(text("—").sp(ty::TITLE_LARGE_EMPH).color(ink)),
    }

    // Collapsible base CGPA & completed credits keyboard inputs (`PlannerView.kt:162-200`).
    let base_summary = if plan.current.is_none() {
        "Current CGPA and credits".to_string()
    } else {
        format!(
            "CGPA {} over {} credits",
            cgpa_str,
            if done_str.is_empty() { "0" } else { &done_str }
        )
    };
    let prefill_cgpa = cgpa_str.clone();
    let prefill_credits = done_str.clone();
    let inputs_visible = s.plan_inputs_open || plan.current.is_none();

    let base_header = row()
        .key("grades.plan.base")
        .role("button")
        .label("Edit current CGPA and credits")
        .focusable(true)
        .w_full()
        .py(4.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .press_scale(0.98)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.plan_inputs_open = !s.plan_inputs_open;
            if s.plan_inputs_open {
                if s.plan_cgpa_input.text.is_empty() && !prefill_cgpa.is_empty() {
                    s.plan_cgpa_input.replace_text(&prefill_cgpa);
                }
                if s.plan_credits_input.text.is_empty() && !prefill_credits.is_empty() {
                    s.plan_credits_input.replace_text(&prefill_credits);
                }
            } else {
                s.plan_base_cgpa = s
                    .plan_cgpa_input
                    .text
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite());
                s.plan_base_credits = s
                    .plan_credits_input
                    .text
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite());
            }
        })
        .child(lucide(Icon::History, 14.0, ink))
        .child(
            text(base_summary)
                .sp(ty::LABEL_MEDIUM)
                .color(ink)
                .grow(1.0)
                .shrink()
                .truncate(),
        )
        .child(
            text(if s.plan_inputs_open { "Done" } else { "Edit" })
                .sp(ty::LABEL_MEDIUM_SEMI)
                .color(sc.accent.base),
        );

    let mut base_section = col()
        .w_full()
        .gap(8.0)
        .motion(springs::default_spatial())
        .child(base_header);
    if inputs_visible {
        let cgpa_field = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .px(12.0)
            .py(8.0)
            .gap(4.0)
            .radius(14.0)
            .fill(sc.card.alpha(0.75))
            .border(1.0, sc.outline_variant)
            .child(
                text("Current CGPA")
                    .sp(ty::LABEL_SMALL)
                    .color(sc.on_surface_variant),
            )
            .child(
                text_input(&s.plan_cgpa_input, ty::nums(ty::BODY_LARGE))
                    .sp(ty::nums(ty::BODY_LARGE))
                    .key("grades.plan.cgpa")
                    .label("Current CGPA")
                    .single_line()
                    .input_mode(InputMode::Decimal)
                    .w_full()
                    .h(24.0)
                    .placeholder("8.35", sc.on_surface_variant.alpha(0.55))
                    .color(sc.on_surface)
                    .caret(sc.primary, sc.accent.subtle)
                    .on_edit(|s: &mut AppState| &mut s.plan_cgpa_input),
            );
        let credits_field = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .px(12.0)
            .py(8.0)
            .gap(4.0)
            .radius(14.0)
            .fill(sc.card.alpha(0.75))
            .border(1.0, sc.outline_variant)
            .child(
                text("Completed credits")
                    .sp(ty::LABEL_SMALL)
                    .color(sc.on_surface_variant),
            )
            .child(
                text_input(&s.plan_credits_input, ty::nums(ty::BODY_LARGE))
                    .sp(ty::nums(ty::BODY_LARGE))
                    .key("grades.plan.completed")
                    .label("Completed credits")
                    .single_line()
                    .input_mode(InputMode::Decimal)
                    .w_full()
                    .h(24.0)
                    .placeholder("54", sc.on_surface_variant.alpha(0.55))
                    .color(sc.on_surface)
                    .caret(sc.primary, sc.accent.subtle)
                    .on_edit(|s: &mut AppState| &mut s.plan_credits_input),
            );
        base_section = base_section.child(
            row()
                .key("grades.plan.inputs")
                .w_full()
                .gap(8.0)
                .transition(Transition::opacity())
                .motion(springs::default_spatial())
                .child(cgpa_field)
                .child(credits_field),
        );
    }

    let summary = col()
        .key("grades.plan.summary")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .corners(segmented_corners(
            0,
            if has_target { 2 } else { 1 },
            24.0,
            6.0,
        ))
        .fill(sc.accent.subtle)
        .motion(springs::default_spatial())
        .child(
            row()
                .w_full()
                .gap(16.0)
                .center_y()
                .child(
                    el().size(104.0, 104.0)
                        .center()
                        .child(
                            circular_wavy_progress(
                                104.0,
                                7.0,
                                (plan.semester_gpa / 10.0) as f32,
                                ring_tone.base.alpha(0.35),
                                ring_tone.base,
                            )
                            .absolute(0.0, 0.0),
                        )
                        .child(
                            text(format!("{:.2}", plan.semester_gpa))
                                .sp(ty::HEADLINE_SMALL_EMPH)
                                .color(sc.on_surface),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text("Semester GPA").sp(ty::LABEL_MEDIUM_SEMI).color(ink))
                        .child(
                            text(format!(
                                "{count} {} · {} credits",
                                if count == 1 { "course" } else { "courses" },
                                fmt_credits(plan.credits)
                            ))
                            .sp(ty::BODY_MEDIUM)
                            .color(sc.on_surface),
                        )
                        .child(
                            text("Projected CGPA")
                                .sp(ty::LABEL_MEDIUM_SEMI)
                                .color(ink)
                                .mt(10.0),
                        )
                        .child(projected),
                ),
        )
        .child(base_section);

    let mut top_stack = col().w_full().gap(3.0).child(summary);

    if let Some(needed) = plan.needed {
        let cur_target = plan.target;
        let can_down = cur_target > 5.001;
        let can_up = cur_target < 9.995;
        let outlook_el = match plan.outlook {
            Some(TargetOutlook::Reached) => text("Already there, whatever you score")
                .sp(ty::BODY_MEDIUM)
                .color(sc.success.on_subtle),
            Some(TargetOutlook::OnTrack) => text("Your plan gets you there")
                .sp(ty::BODY_MEDIUM)
                .color(sc.success.on_subtle),
            Some(TargetOutlook::OutOfReach) => {
                text(format!("Out of reach this semester (needs {needed:.2})"))
                    .sp(ty::BODY_MEDIUM)
                    .color(sc.danger.on_subtle)
                    .wrap()
            }
            _ => row()
                .center_y()
                .child(
                    text("Needs a ")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant),
                )
                .child(
                    text(format!("{needed:.2}"))
                        .sp(ty::LABEL_LARGE_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text(" semester GPA")
                        .sp(ty::BODY_MEDIUM)
                        .color(sc.on_surface_variant),
                ),
        };
        let target_card = col()
            .key("grades.plan.target")
            .w_full()
            .padding(16.0)
            .gap(6.0)
            .corners(segmented_corners(1, 2, 24.0, 6.0))
            .fill(sc.card)
            .child(
                row()
                    .w_full()
                    .gap(4.0)
                    .center_y()
                    .child(
                        text("Target CGPA")
                            .sp(ty::LABEL_MEDIUM_SEMI)
                            .color(sc.on_surface_variant)
                            .grow(1.0),
                    )
                    .child(step_btn(
                        sc,
                        "grades.plan.target.down",
                        "Lower target",
                        Icon::Minus,
                        can_down,
                        move |s: &mut AppState| {
                            let base = s.plan_target.unwrap_or(cur_target);
                            s.plan_target =
                                Some(((base - 0.05) * 100.0).round().clamp(500.0, 1000.0) / 100.0);
                        },
                    ))
                    .child(
                        el().w(64.0).center().child(
                            text(format!("{cur_target:.2}"))
                                .sp(ty::TITLE_LARGE_EMPH)
                                .color(sc.on_surface),
                        ),
                    )
                    .child(step_btn(
                        sc,
                        "grades.plan.target.up",
                        "Raise target",
                        Icon::Plus,
                        can_up,
                        move |s: &mut AppState| {
                            let base = s.plan_target.unwrap_or(cur_target);
                            s.plan_target =
                                Some(((base + 0.05) * 100.0).round().clamp(500.0, 1000.0) / 100.0);
                        },
                    )),
            )
            .child(outlook_el);
        top_stack = top_stack.child(target_card);
    }

    let mut list = col().w_full().gap(3.0);
    for (i, r) in s.plan_rows.iter().enumerate() {
        let mut grades = row().w_full().gap(3.0);
        for (gi, &g) in GRADES.iter().enumerate() {
            let on = r.grade == g;
            let t = grade_tone(g, sc);
            let corners = if on {
                [20.0; 4]
            } else {
                row_corners(gi, GRADES.len(), 20.0, 8.0)
            };
            grades = grades.child(
                el().key(format!("grades.plan.{i}.{g}"))
                    .role("button")
                    .label(format!("Grade {g}"))
                    .checked(on)
                    .focusable(true)
                    .grow(if on { 1.5 } else { 1.0 })
                    .shrink()
                    .h(40.0)
                    .corners(corners)
                    .fill(if on {
                        t.base
                    } else {
                        sc.surface_container_high
                    })
                    .center()
                    .press_scale(0.92)
                    .motion(springs::fast_spatial())
                    .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        if let Some(row) = s.plan_rows.get_mut(i) {
                            row.grade = g.to_string();
                            s.plan_edited = true;
                        }
                    })
                    .child(
                        text(g)
                            .sp(if on {
                                ty::LABEL_LARGE_EMPH
                            } else {
                                ty::LABEL_LARGE
                            })
                            .color(if on {
                                sc.background
                            } else {
                                sc.on_surface_variant
                            }),
                    ),
            );
        }

        let display_name = if r.name.trim().is_empty() {
            format!("Course {}", i + 1)
        } else {
            r.name.clone()
        };
        let mut title_row = row().w_full().gap(8.0).center_y().child(
            text(display_name)
                .sp(ty::TITLE_SMALL)
                .color(sc.on_surface)
                .wrap()
                .max_lines(2)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
        if count > 1 {
            title_row = title_row.child(
                el().key(format!("grades.plan.row.{i}.remove"))
                    .role("button")
                    .label("Remove course")
                    .focusable(true)
                    .size(32.0, 32.0)
                    .radius(16.0)
                    .center()
                    .press_scale(0.9)
                    .on_press(move |s: &mut AppState| s.remove_plan_row(i))
                    .child(lucide(Icon::X, 16.0, sc.on_surface_variant)),
            );
        }

        let cr = r.credits;
        let meta_row = row()
            .w_full()
            .gap(4.0)
            .center_y()
            .child(
                text(r.code.clone())
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.on_surface_variant)
                    .grow(1.0)
                    .shrink()
                    .truncate(),
            )
            .child(step_btn(
                sc,
                format!("grades.plan.row.{i}.less"),
                "Fewer credits",
                Icon::Minus,
                cr > 0.501,
                move |s: &mut AppState| {
                    if let Some(row) = s.plan_rows.get_mut(i) {
                        row.credits = ((row.credits - 0.5) * 2.0).round().clamp(1.0, 60.0) / 2.0;
                        s.plan_edited = true;
                    }
                },
            ))
            .child(
                el().w(58.0).center().child(
                    text(format!("{} cr", fmt_credits(cr)))
                        .sp(ty::TITLE_SMALL_EMPH)
                        .color(sc.on_surface),
                ),
            )
            .child(step_btn(
                sc,
                format!("grades.plan.row.{i}.more"),
                "More credits",
                Icon::Plus,
                cr < 29.999,
                move |s: &mut AppState| {
                    if let Some(row) = s.plan_rows.get_mut(i) {
                        row.credits = ((row.credits + 0.5) * 2.0).round().clamp(1.0, 60.0) / 2.0;
                        s.plan_edited = true;
                    }
                },
            ));

        list = list.child(
            col()
                .key(format!("grades.plan.course.{i}"))
                .w_full()
                .padding(16.0)
                .gap(6.0)
                .corners(segmented_corners(i, count, 28.0, 6.0))
                .fill(sc.card)
                .child(title_row)
                .child(meta_row)
                .child(grades.mt(6.0)),
        );
    }

    let reset_btn = button(
        sc,
        "grades.plan.semester",
        "Current semester",
        Some(Icon::CalendarDays),
        ButtonKind::Ghost,
    )
    .on_press(|s: &mut AppState| {
        s.reset_plan_rows();
        s.plan_cgpa_input.replace_text("");
        s.plan_credits_input.replace_text("");
        s.plan_inputs_open = false;
    });

    let add_btn = button(
        sc,
        "grades.plan.add",
        "Add course",
        Some(Icon::Plus),
        ButtonKind::Outlined,
    )
    .w_full()
    .h(52.0)
    .radius(26.0)
    .on_press(|s: &mut AppState| s.add_plan_row());

    col()
        .w_full()
        .gap(10.0)
        .child(top_stack)
        .child(section_header_el(sc, "Courses", Some(reset_btn)))
        .child(list)
        .child(add_btn)
        .child(updated_footer_live(
            sc,
            s.page_updated_ms.get("grades").copied(),
            s.now_ms,
            s.page_loading.contains("grades"),
        ))
}

/// Interactive `GpaTrend.kt`: full-width area, line, tappable dots with selection highlight,
/// values above dots, and semester labels in `accent.on_subtle` underneath.
fn gpa_trend(points: &[TrendPoint], selected: Option<usize>, sc: Scheme) -> El {
    if points.is_empty() {
        return el();
    }
    let w = (sc.content_w - 32.0).max(240.0);
    let h = 96.0_f32;
    let lo = (points.iter().map(|p| p.gpa).fold(f64::MAX, f64::min) - 0.5).clamp(0.0, 10.0);
    let hi = (points.iter().map(|p| p.gpa).fold(f64::MIN, f64::max) + 0.3).clamp(0.0, 10.0);
    let (top, chart) = (30.0_f32, h - 30.0 - 8.0);
    let step = w / points.len() as f32;
    let at: Vec<[f32; 2]> = points
        .iter()
        .enumerate()
        .map(|(i, pt)| {
            [
                step * (i as f32 + 0.5),
                top + chart * (1.0 - ((pt.gpa - lo) / (hi - lo).max(0.01)) as f32),
            ]
        })
        .collect();
    let mut area = at.clone();
    area.push([at[at.len() - 1][0], h]);
    area.push([at[0][0], h]);
    let mut shape = rune::Shape::new()
        .fill(area, sc.accent.base.alpha(0.12))
        .stroke(at.clone(), 3.0, sc.accent.base);
    for (i, p) in at.iter().enumerate() {
        let is_sel = selected == Some(i);
        let is_last = i + 1 == at.len();
        let r = if is_sel {
            7.5
        } else if is_last {
            6.5
        } else {
            5.0
        };
        if is_sel {
            shape = shape.fill(circle(*p, r + 5.0), sc.accent.base.alpha(0.24));
        }
        shape = shape
            .fill(circle(*p, r + 1.5), sc.accent.subtle)
            .fill(circle(*p, r), sc.accent.base);
    }

    let a11y = points
        .iter()
        .map(|p| format!("{} {:.2}", p.short, p.gpa))
        .collect::<Vec<_>>()
        .join(", ");

    let mut chart_box = el()
        .key("grades.trend")
        .label(a11y)
        .w(w)
        .h(h)
        .child(rune::canvas(shape.view_box(w, h)).w(w).h(h));

    for (i, p) in at.iter().enumerate() {
        let is_sel = selected == Some(i);
        let r = if is_sel {
            7.5
        } else if i + 1 == at.len() {
            6.5
        } else {
            5.0
        };
        chart_box = chart_box.child(
            el().absolute(p[0] - 24.0, (p[1] - r - 20.0).max(0.0))
                .w(48.0)
                .center()
                .child(
                    text(format!("{:.2}", points[i].gpa))
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(if is_sel {
                            sc.accent.base
                        } else {
                            sc.on_surface
                        }),
                ),
        );
        // Full-column hit zone for each point so tapping anywhere along a semester selects it.
        let hit_x = step * i as f32;
        chart_box = chart_box.child(
            el().key(format!("grades.trend.point.{i}"))
                .role("button")
                .label(format!("{}, GPA {:.2}", points[i].label, points[i].gpa))
                .checked(is_sel)
                .focusable(true)
                .absolute(hit_x, 0.0)
                .w(step)
                .h(h)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    if sc.haptics {
                        tx.haptic(Haptic::Selection);
                    }
                    s.grade_chart_selected = if s.grade_chart_selected == Some(i) {
                        None
                    } else {
                        Some(i)
                    };
                }),
        );
    }

    let mut labels = row().w(w);
    for (i, pt) in points.iter().enumerate() {
        let is_sel = selected == Some(i);
        labels = labels.child(
            el().w(step).center().child(
                text(pt.short.clone())
                    .sp(if is_sel {
                        ty::LABEL_MEDIUM_SEMI
                    } else {
                        ty::LABEL_SMALL
                    })
                    .color(if is_sel {
                        sc.on_surface
                    } else {
                        sc.accent.on_subtle
                    })
                    .truncate(),
            ),
        );
    }
    col()
        .w_full()
        .center()
        .gap(4.0)
        .child(chart_box)
        .child(labels)
}

fn circle(c: [f32; 2], r: f32) -> Vec<[f32; 2]> {
    (0..24)
        .map(|i| {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}
