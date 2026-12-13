//! Port of `features/coursepage/` (`CoursePageScreen.kt` with `CourseCard`, then
//! `CourseScreen.kt`: `ClassHeader`, 2-column file tiles, section selector, lecture filter,
//! and the lecture plan split into coming up and covered with `LectureCard`s).

use std::collections::HashSet;

use crate::design::SpFont;
use rune::{Color, El, Haptic, LineCap, Shape, Tx, canvas, col, el, row, text, text_input};
use vtop_analytics::course_page::{CourseSection, Lecture};

use crate::design::{
    ButtonKind, Choice, MONTHS, Scheme, button, civil, connected_choice, empty_state,
    loading_indicator, problem_banner, problem_view, progress_bar, row_corners, section_header,
    segmented_corners, skeleton_list, springs, tone_badge, ty, updated_footer_live,
};
use crate::icons::{BadgeShape, Icon, expressive_badge, lucide};
use crate::state::AppState;

const UPCOMING_SHOWN: usize = 3;
const MINOR_WORDS: [&str; 6] = ["and", "of", "the", "to", "in", "for"];
const FACULTY_TITLES: [&str; 5] = ["dr", "prof", "mr", "mrs", "ms"];

const PAPERCLIP_SVG: &[&str] = &[
    "m16 6-8.414 8.586a2 2 0 0 0 2.829 2.829l8.414-8.586a4 4 0 1 0-5.657-5.657l-8.379 8.551a6 6 0 1 0 8.485 8.485l8.379-8.551",
];

const ARROW_LEFT_RIGHT_SVG: &[&str] = &["M8 3 4 7l4 4", "M4 7h16", "m16 21 4-4-4-4", "M20 17H4"];

fn svg_icon(paths: &[&str], size: f32, color: Color) -> El {
    let mut shape = Shape::new();
    for d in paths {
        shape = shape.stroke_svg(d, 2.0, LineCap::Round, color);
    }
    canvas(shape.view_box(24.0, 24.0)).size(size, size)
}

fn start_file_download(s: &mut AppState, tag: String, path: String) {
    s.download_course_file(tag, path);
}

fn start_plan_download(s: &mut AppState, class_id: String) {
    s.download_course_plan(class_id);
}

pub fn view(s: &AppState, sc: Scheme) -> El {
    let mut root = col().key("coursepage-screen").w_full().gap(8.0);

    if s.course_page.is_none() {
        if s.page_loading.contains("course_page") || s.syncing {
            return root.child(skeleton_list(sc, 6));
        }
        if let Some(err) = s.page_error.get("course_page") {
            return root.child(problem_view(
                sc,
                "coursepage-error",
                "Couldn't load courses",
                err.clone(),
                |s| s.refresh_current_page(),
            ));
        }
        return empty_state(
            sc,
            "coursepage-empty",
            Icon::BookOpen,
            "No courses this semester",
            "",
        );
    }

    if let Some(err) = s.page_error.get("course_page") {
        root = root.child(problem_banner(sc, err.clone(), |s| {
            s.refresh_current_page()
        }));
    }

    let Some(cp) = s.course_page.as_ref().filter(|c| !c.groups.is_empty()) else {
        return root.child(empty_state(
            sc,
            "coursepage-empty",
            Icon::BookOpen,
            "No courses this semester",
            "",
        ));
    };

    let shapes = [
        BadgeShape::Cookie7,
        BadgeShape::Clover4,
        BadgeShape::Sunny,
        BadgeShape::Cookie6,
    ];
    let tones = [sc.accent, sc.lab, sc.success, sc.warning];

    for g in &cp.groups {
        let pick = java_hash(&g.code);
        let shape = shapes[pick.rem_euclid(4) as usize];
        // Kotlin's `pick / 4` truncates toward zero; `.mod(4)` is then non-negative.
        let tone = tones[(pick / 4).rem_euclid(4) as usize];
        let monogram = course_monogram(&g.title, &g.code);
        let part_n = g.parts.len();
        let mut parts = row()
            .w_full()
            .gap(2.0)
            .mt(12.0)
            .radius(22.0)
            .clip_rounded(22.0);
        for (pi, p) in g.parts.iter().enumerate() {
            let pt = if p.lab { sc.lab } else { sc.accent };
            let id = p.id.clone();
            parts = parts.child(
                row()
                    .key(format!("coursepage.part.{}", p.id))
                    .role("button")
                    .label(format!("{} {}", g.title, p.label))
                    .focusable(true)
                    .grow(1.0)
                    .shrink()
                    .h(44.0)
                    .px(8.0)
                    .center()
                    .corners(row_corners(pi, part_n, 22.0, 4.0))
                    .fill(pt.subtle)
                    .press_scale(0.97)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.course_lecture_filter.replace_text("");
                        s.course_only_material = false;
                        s.course_show_all_planned = false;
                        s.course_section_sheet_open = false;
                        s.open_course_view(id.clone());
                    })
                    .child(lucide(
                        if p.lab {
                            Icon::FlaskConical
                        } else {
                            Icon::BookOpen
                        },
                        16.0,
                        pt.on_subtle,
                    ))
                    .child(
                        text(p.label.clone())
                            .sp(ty::LABEL_LARGE)
                            .color(pt.on_subtle)
                            .truncate()
                            .ml(8.0)
                            .mr(4.0),
                    )
                    .child(lucide(Icon::ChevronRight, 15.0, pt.on_subtle)),
            );
        }
        root = root.child(
            col()
                .key(format!("coursepage.course.{}", g.code))
                .w_full()
                // `SectionCard(shape = AppTheme.shapes.extraLarge)`: 16dp padding, 24dp corners.
                .padding(16.0)
                .radius(24.0)
                .fill(sc.card)
                .child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .center_y()
                        .child(expressive_badge(
                            shape,
                            46.0,
                            tone.subtle,
                            text(monogram)
                                .sp(ty::LABEL_LARGE_EMPH)
                                .color(tone.on_subtle),
                        ))
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .child(
                                    text(g.code.clone())
                                        .sp(ty::LABEL_MEDIUM)
                                        .color(sc.on_surface_variant),
                                )
                                .child(
                                    text(g.title.clone())
                                        .sp(ty::TITLE_MEDIUM_EMPH)
                                        .color(sc.on_surface)
                                        .wrap()
                                        .max_lines(2),
                                ),
                        ),
                )
                .child(parts),
        );
    }

    let updated = s
        .page_updated_ms
        .get("course_page")
        .copied()
        .or_else(|| (cp.updated_at > 0).then_some(cp.updated_at * 1000));
    root.child(updated_footer_live(
        sc,
        updated,
        s.now_ms,
        s.page_loading.contains("course_page"),
    ))
}

pub fn course_view(s: &AppState, sc: Scheme) -> El {
    let mut root = col().key("course-screen").w_full().gap(12.0);

    if s.course_view.is_none() {
        if s.page_loading.contains("course_view") || s.syncing {
            return root.child(skeleton_list(sc, 6));
        }
        if let Some(err) = s.page_error.get("course_view") {
            return root.child(problem_view(
                sc,
                "course-error",
                "Couldn't load course",
                err.clone(),
                |s| {
                    if let Some(id) = s.active_course_id.clone() {
                        s.open_course_view(id);
                    } else {
                        s.refresh_current_page();
                    }
                },
            ));
        }
        return empty_state(
            sc,
            "course-empty",
            Icon::BookOpen,
            "Course not loaded",
            "Open it again from the course page.",
        );
    }

    if let Some(err) = s.page_error.get("course_view") {
        root = root.child(problem_banner(sc, err.clone(), |s| {
            if let Some(id) = s.active_course_id.clone() {
                s.open_course_view(id);
            } else {
                s.refresh_current_page();
            }
        }));
    }

    let Some(v) = &s.course_view else {
        return root;
    };

    if v.sections.is_empty() {
        return root.child(empty_state(
            sc,
            "course-empty",
            Icon::BookOpen,
            "No sections listed",
            "Sections for this course haven't been posted yet.",
        ));
    }

    let insights = s.settings.calculated_insights;
    let updated = s
        .page_updated_ms
        .get("course_view")
        .copied()
        .or_else(|| (v.updated_at > 0).then_some(v.updated_at * 1000));

    // SectionPicker mode when no section is selected yet or the selected section has no plan.
    let selected_sec = v
        .selected
        .as_ref()
        .and_then(|sel| v.sections.iter().find(|sec| &sec.class_id == sel));

    let (Some(sec), Some(plan)) = (selected_sec, &v.plan) else {
        let code_label = join_non_blank(&[&v.course.code, &v.course.label]);
        root = root
            .child(
                col()
                    .key("course.title")
                    .w_full()
                    .gap(2.0)
                    .child(
                        text(code_label)
                            .sp(ty::LABEL_MEDIUM)
                            .color(sc.on_surface_variant),
                    )
                    .child(
                        text(v.course.title.clone())
                            .sp(ty::HEADLINE_SMALL_EMPH)
                            .color(sc.on_surface)
                            .wrap(),
                    ),
            )
            .child(section_header(
                sc,
                "Sections",
                Some(format!("{}", v.sections.len())),
            ));
        let mut list = col().key("coursepage.sections").w_full().gap(6.0);
        for s_row in &v.sections {
            list = list.child(section_row(s_row, false, insights, sc));
        }
        return root.child(list).child(updated_footer_live(
            sc,
            updated,
            s.now_ms,
            s.page_loading.contains("course_page"),
        ));
    };

    // 1. ClassHeader (`ClassHeader.kt`)
    let code_label = join_non_blank(&[&v.course.code, &v.course.label]);
    let mut header = col()
        .key("course.header")
        .w_full()
        .padding(18.0)
        .gap(10.0)
        .radius(28.0)
        .clip_rounded(28.0)
        .fill(sc.accent.subtle)
        .child(
            expressive_badge(BadgeShape::Cookie9, 170.0, sc.accent.base.alpha(0.14), el())
                .absolute(sc.content_w - 125.0, -28.0),
        )
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(
                    text(code_label)
                        .sp(ty::LABEL_MEDIUM)
                        .color(sc.accent.on_subtle),
                )
                .child(
                    text(v.course.title.clone())
                        .sp(ty::HEADLINE_SMALL_EMPH)
                        .color(sc.on_surface)
                        .wrap(),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    el().size(42.0, 42.0)
                        .radius(21.0)
                        .fill(sc.card)
                        .center()
                        .child(
                            text(faculty_initials(&sec.faculty))
                                .sp(ty::TITLE_SMALL)
                                .color(sc.on_surface),
                        ),
                )
                .child({
                    let mut info = col().grow(1.0).shrink().min_w(0.0).gap(1.0).child(
                        text(sec.faculty.clone())
                            .sp(ty::TITLE_SMALL)
                            .color(sc.on_surface)
                            .truncate(),
                    );
                    if !sec.school.trim().is_empty() {
                        info = info.child(
                            text(sec.school.clone())
                                .sp(ty::BODY_MEDIUM)
                                .color(sc.accent.on_subtle)
                                .truncate(),
                        );
                    }
                    info
                }),
        );

    // Slot pill + YOUR SECTION / OTHER SECTION badge
    let mut slot_row = row().w_full().gap(8.0).center_y().child(
        row()
            .px(10.0)
            .py(4.0)
            .gap(6.0)
            .center_y()
            .radius(999.0)
            .fill(sc.card)
            .child(lucide(Icon::Clock, 14.0, sc.on_surface_variant))
            .child(
                text(format!("Slot {}", sec.slot))
                    .sp(ty::LABEL_LARGE)
                    .color(sc.on_surface)
                    .truncate(),
            ),
    );
    if insights {
        slot_row = slot_row.child(if sec.mine {
            solid_tone_badge("YOUR SECTION", sc.accent, sc)
        } else {
            tone_badge("OTHER SECTION", sc.neutral)
        });
    }
    header = header.child(slot_row);

    // Covered progress bar (when calculated_insights is on)
    if insights && !plan.lectures.is_empty() {
        let covered_count = plan
            .lectures
            .iter()
            .filter(|l| l.day.is_none_or(|d| d < s.today))
            .count();
        let frac = covered_count as f32 / plan.lectures.len() as f32;
        header = header.child(
            col()
                .w_full()
                .gap(6.0)
                .mt(2.0)
                .child(progress_bar(
                    "course.progress",
                    frac,
                    8.0,
                    sc.accent.base,
                    sc.card,
                ))
                .child(
                    text(format!(
                        "{covered_count} of {} lectures covered",
                        plan.lectures.len()
                    ))
                    .sp(ty::LABEL_MEDIUM)
                    .color(sc.accent.on_subtle),
                ),
        );
    }

    // "See all N sections" switcher button (`ClassHeader.kt:84`, ArrowLeftRight icon)
    if v.sections.len() > 1 {
        let btn_label = format!("See all {} sections", v.sections.len());
        header = header.child(
            row().w_full().mt(2.0).child(
                row()
                    .key("coursepage.sections.open")
                    .role("button")
                    .label(btn_label.clone())
                    .focusable(true)
                    .h(40.0)
                    .px(16.0)
                    .gap(8.0)
                    .center()
                    .radius(20.0)
                    .border(1.0, sc.outline_variant)
                    .press_scale(0.95)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.course_section_sheet_open = true;
                    })
                    .child(svg_icon(ARROW_LEFT_RIGHT_SVG, 18.0, sc.primary))
                    .child(text(btn_label).sp(ty::LABEL_LARGE_EMPH).color(sc.primary)),
            ),
        );
    }

    root = root.child(header);

    // 2. 2-column File Tiles grid (`CourseScreen.kt:157-199`)
    enum FileAction {
        File(String),
        Plan(String),
    }
    let mut files: Vec<(&'static str, Icon, &'static str, FileAction)> = Vec::new();
    if !plan.syllabus_path.trim().is_empty() {
        files.push((
            "syllabus",
            Icon::FileText,
            "Syllabus",
            FileAction::File(plan.syllabus_path.clone()),
        ));
    }
    if plan.has_course_plan {
        files.push((
            "course-plan",
            Icon::FileSpreadsheet,
            "Course plan",
            FileAction::Plan(plan.class_id.clone()),
        ));
    }
    if !plan.general_materials_path.trim().is_empty() {
        files.push((
            "general",
            Icon::Files,
            "General material",
            FileAction::File(plan.general_materials_path.clone()),
        ));
    }
    if !plan.all_materials_path.trim().is_empty() {
        files.push((
            "all",
            Icon::Download,
            "All material (zip)",
            FileAction::File(plan.all_materials_path.clone()),
        ));
    }

    if !files.is_empty() {
        let mut grid = col()
            .key("coursepage.files")
            .w_full()
            .gap(2.0)
            .radius(24.0)
            .clip_rounded(24.0);
        for chunk in files.chunks(2) {
            let mut r = row().w_full().gap(2.0);
            for (tag, icon, label, action) in chunk {
                let tag_s = *tag;
                let busy = s.course_busy_files.contains(tag_s)
                    || s.course_busy_file.as_deref() == Some(tag_s);
                let mut tile = row()
                    .key(format!("coursepage.file.{tag_s}"))
                    .role("button")
                    .label(*label)
                    .focusable(!busy)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .min_h(60.0)
                    .px(14.0)
                    .py(12.0)
                    .gap(10.0)
                    .center_y()
                    .radius(4.0)
                    .fill(sc.card)
                    .press_scale(0.97)
                    .child(
                        el().size(36.0, 36.0)
                            .radius(12.0)
                            .fill(sc.accent.subtle)
                            .center()
                            .child(if busy {
                                loading_indicator(18.0, sc.accent.base)
                            } else {
                                lucide(*icon, 18.0, sc.accent.base)
                            }),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(1.0)
                            .child(
                                text(*label)
                                    .sp(ty::LABEL_LARGE)
                                    .color(sc.on_surface)
                                    .wrap()
                                    .max_lines(2),
                            )
                            .child(if busy {
                                text("Downloading…")
                                    .sp(ty::LABEL_SMALL)
                                    .color(sc.accent.base)
                            } else {
                                el()
                            }),
                    );
                if busy {
                    tile = tile.opacity(0.75);
                } else {
                    match action {
                        FileAction::File(path) => {
                            let path_c = path.clone();
                            tile = tile.on_press(move |s: &mut AppState, tx: &mut Tx| {
                                if sc.haptics {
                                    tx.haptic(Haptic::Selection);
                                }
                                start_file_download(s, tag_s.to_string(), path_c.clone());
                            });
                        }
                        FileAction::Plan(cid) => {
                            let cid_c = cid.clone();
                            tile = tile.on_press(move |s: &mut AppState, tx: &mut Tx| {
                                if sc.haptics {
                                    tx.haptic(Haptic::Selection);
                                }
                                start_plan_download(s, cid_c.clone());
                            });
                        }
                    }
                }
                r = r.child(tile);
            }
            grid = grid.child(r);
        }
        root = root.child(grid);
    }

    // 3. Lecture filter choice ("All lectures" / "With material") decoupled from text search
    let with_material_only = s.course_only_material;
    let raw_query = s.course_lecture_filter.text.trim().to_lowercase();
    let text_terms: Vec<&str> = raw_query.split_whitespace().collect();
    let with_material_count = plan
        .lectures
        .iter()
        .filter(|l| !l.materials.is_empty())
        .count();

    root = root.child(connected_choice(
        sc,
        "coursepage.filter",
        sc.content_w,
        vec![
            Choice::new(
                "all",
                format!("All lectures ({})", plan.lectures.len()),
                None,
            ),
            Choice::new(
                "material",
                format!("With material ({with_material_count})"),
                None,
            ),
        ],
        usize::from(with_material_only),
        false,
        |s: &mut AppState, idx| {
            s.course_only_material = idx == 1;
        },
    ));

    let mut search_bar = row()
        .key("coursepage.search.box")
        .w_full()
        .h(44.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .radius(22.0)
        .fill(sc.card)
        .child(lucide(Icon::Search, 16.0, sc.on_surface_variant))
        .child(
            text_input(&s.course_lecture_filter, ty::BODY_MEDIUM)
                .key("coursepage.search")
                .label("Filter lectures")
                .single_line()
                .grow(1.0)
                .shrink()
                .h(22.0)
                .placeholder(
                    "Search lectures or materials…",
                    sc.on_surface_variant.alpha(0.6),
                )
                .color(sc.on_surface)
                .caret(sc.primary, sc.accent.subtle)
                .on_edit(|s: &mut AppState| &mut s.course_lecture_filter),
        );
    if !s.course_lecture_filter.text.is_empty() {
        search_bar = search_bar.child(
            el().key("coursepage.search.clear")
                .role("button")
                .label("Clear filter")
                .focusable(true)
                .size(28.0, 28.0)
                .radius(14.0)
                .center()
                .press_scale(0.90)
                .on_press(|s: &mut AppState| s.course_lecture_filter.replace_text(""))
                .child(lucide(Icon::X, 15.0, sc.on_surface_variant)),
        );
    }
    root = root.child(search_bar);

    // 4. Filter lectures
    let lectures: Vec<&Lecture> = plan
        .lectures
        .iter()
        .filter(|l| {
            if with_material_only && l.materials.is_empty() {
                return false;
            }
            if text_terms.is_empty() {
                return true;
            }
            let topic_l = l.topic.to_lowercase();
            let serial_l = l.serial.to_lowercase();
            let weekday_l = l.weekday.to_lowercase();
            text_terms.iter().all(|term| {
                topic_l.contains(term)
                    || serial_l.contains(term)
                    || weekday_l.contains(term)
                    || l.materials
                        .iter()
                        .any(|m| m.label.to_lowercase().contains(term))
            })
        })
        .collect();

    if lectures.is_empty() {
        root = root.child(empty_state(
            sc,
            "coursepage.lectures.empty",
            Icon::BookOpen,
            "Nothing here yet",
            "No lectures match your current filter.",
        ));
    } else if !insights {
        root = root.child(section_header(
            sc,
            "Lectures",
            Some(format!("{}", lectures.len())),
        ));
        let mut block = col()
            .key("coursepage.lectures")
            .w_full()
            .gap(2.0)
            .radius(24.0)
            .clip_rounded(24.0);
        let n = lectures.len();
        for (i, l) in lectures.iter().enumerate() {
            block = block.child(lecture_card(
                l,
                false,
                false,
                s.today,
                &s.course_busy_files,
                s.course_busy_file.as_deref(),
                segmented_corners(i, n, 24.0, 4.0),
                sc,
            ));
        }
        root = root.child(block);
    } else {
        let upcoming: Vec<&Lecture> = lectures
            .iter()
            .copied()
            .filter(|l| l.day.is_some_and(|d| d >= s.today))
            .collect();
        let covered: Vec<&Lecture> = lectures
            .iter()
            .copied()
            .filter(|l| l.day.is_none_or(|d| d < s.today))
            .rev()
            .collect();

        if !upcoming.is_empty() {
            root = root.child(section_header(
                sc,
                "Coming up",
                Some(format!("{} planned", upcoming.len())),
            ));
            // Next lecture stands alone as an extraLarge card
            if let Some(first) = upcoming.first() {
                root = root.child(lecture_card(
                    first,
                    true,
                    true,
                    s.today,
                    &s.course_busy_files,
                    s.course_busy_file.as_deref(),
                    [24.0; 4],
                    sc,
                ));
            }
            if upcoming.len() > 1 {
                let rest_end = if s.course_show_all_planned {
                    upcoming.len()
                } else {
                    UPCOMING_SHOWN.min(upcoming.len())
                };
                let rest = &upcoming[1..rest_end];
                if !rest.is_empty() {
                    let mut block = col()
                        .key("coursepage.upcoming.rest")
                        .w_full()
                        .gap(2.0)
                        .radius(24.0)
                        .clip_rounded(24.0)
                        .motion(springs::default_spatial());
                    let n = rest.len();
                    for (i, l) in rest.iter().enumerate() {
                        block = block.child(lecture_card(
                            l,
                            true,
                            false,
                            s.today,
                            &s.course_busy_files,
                            s.course_busy_file.as_deref(),
                            segmented_corners(i, n, 24.0, 4.0),
                            sc,
                        ));
                    }
                    root = root.child(block);
                }
            }
            if upcoming.len() > UPCOMING_SHOWN {
                let toggle_label = if s.course_show_all_planned {
                    "Show fewer".to_string()
                } else {
                    format!("Show all {} planned", upcoming.len())
                };
                root = root.child(
                    button(
                        sc,
                        "coursepage.upcoming.toggle",
                        toggle_label,
                        Some(if s.course_show_all_planned {
                            Icon::ChevronUp
                        } else {
                            Icon::ChevronDown
                        }),
                        ButtonKind::Ghost,
                    )
                    .w_full()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        s.course_show_all_planned = !s.course_show_all_planned;
                    }),
                );
            }
        }

        if !covered.is_empty() {
            root = root.child(section_header(
                sc,
                "Covered",
                Some(format!("{}", covered.len())),
            ));
            let mut block = col()
                .key("coursepage.covered")
                .w_full()
                .gap(2.0)
                .radius(24.0)
                .clip_rounded(24.0);
            let n = covered.len();
            for (i, l) in covered.iter().enumerate() {
                block = block.child(lecture_card(
                    l,
                    false,
                    false,
                    s.today,
                    &s.course_busy_files,
                    s.course_busy_file.as_deref(),
                    segmented_corners(i, n, 24.0, 4.0),
                    sc,
                ));
            }
            root = root.child(block);
        }
    }

    root.child(updated_footer_live(
        sc,
        updated,
        s.now_ms,
        s.page_loading.contains("course_page"),
    ))
}

/// `SectionRow.kt`: initials badge (Cookie9 solid accent when yours), faculty, slot · school,
/// YOURS badge, Check / ChevronRight, tappable to switch section.
fn section_row(sec: &CourseSection, selected: bool, insights: bool, sc: Scheme) -> El {
    let mine = insights && sec.mine;
    let cid = sec.class_id.clone();
    let avatar = if mine {
        expressive_badge(
            BadgeShape::Cookie9,
            42.0,
            sc.accent.base,
            text(faculty_initials(&sec.faculty))
                .sp(ty::TITLE_SMALL_EMPH)
                .color(sc.background),
        )
    } else {
        el().size(42.0, 42.0)
            .radius(21.0)
            .fill(sc.secondary_container)
            .center()
            .child(
                text(faculty_initials(&sec.faculty))
                    .sp(ty::TITLE_SMALL_EMPH)
                    .color(sc.on_secondary_container),
            )
    };
    let mut name_row = row().gap(8.0).center_y().child(
        text(sec.faculty.clone())
            .sp(ty::TITLE_SMALL_EMPH)
            .color(sc.on_surface)
            .truncate()
            .grow(1.0)
            .shrink(),
    );
    if mine {
        name_row = name_row.child(tone_badge("YOURS", sc.accent));
    }
    let subtitle = join_non_blank(&[&sec.slot, &sec.school]);
    let mut body = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(name_row);
    if !subtitle.is_empty() {
        body = body.child(
            text(subtitle)
                .sp(ty::LABEL_MEDIUM)
                .color(sc.on_surface_variant)
                .truncate(),
        );
    }

    row()
        .key(format!("coursepage.section.{}", sec.class_id))
        .role("button")
        .label(sec.faculty.clone())
        .focusable(true)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .radius(20.0)
        .fill(if selected { sc.accent.subtle } else { sc.card })
        .press_scale(0.98)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if sc.haptics {
                tx.haptic(Haptic::Selection);
            }
            s.pick_course_section(cid.clone());
        })
        .child(avatar)
        .child(body)
        .child(lucide(
            if selected {
                Icon::Check
            } else {
                Icon::ChevronRight
            },
            16.0,
            if selected {
                sc.accent.base
            } else {
                sc.on_surface_variant
            },
        ))
}

/// `LectureCard.kt` & `FileChip.kt`: date tile, serial · weekday, TODAY/NEXT/PLANNED badge,
/// full topic text, and tappable material chips with busy state.
#[allow(clippy::too_many_arguments)]
fn lecture_card(
    l: &Lecture,
    planned: bool,
    next: bool,
    today: i32,
    busy_files: &HashSet<String>,
    busy_file: Option<&str>,
    corners: [f32; 4],
    sc: Scheme,
) -> El {
    let faded = planned && !next;
    let strong = if faded {
        sc.on_surface_variant
    } else {
        sc.on_surface
    };
    let (top_date, dn) = l
        .day
        .map(|d| {
            let (_, m, dd) = civil(d);
            (MONTHS[m - 1][..3].to_uppercase(), format!("{dd}"))
        })
        .unwrap_or_else(|| {
            let wd = l.weekday.trim();
            (
                if wd.is_empty() {
                    "—".to_string()
                } else {
                    wd.to_uppercase()
                },
                "—".to_string(),
            )
        });
    let meta_text = join_non_blank(&[&format!("#{}", l.serial), &l.weekday]);
    let mut meta = row().gap(8.0).center_y().child(
        text(meta_text)
            .sp(ty::LABEL_MEDIUM)
            .color(sc.on_surface_variant),
    );
    if next {
        meta = meta.child(solid_tone_badge(
            if l.day == Some(today) {
                "TODAY"
            } else {
                "NEXT"
            },
            sc.accent,
            sc,
        ));
    } else if planned {
        meta = meta.child(tone_badge("PLANNED", sc.neutral));
    }

    let mut body = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(4.0)
        .child(meta)
        .child(
            text(if l.topic.trim().is_empty() {
                "No topic given".to_string()
            } else {
                l.topic.clone()
            })
            .sp(ty::BODY_LARGE)
            .color(strong)
            .wrap(),
        );

    if !l.materials.is_empty() {
        let mut chip_rows = col().w_full().gap(6.0).mt(4.0);
        for (row_idx, chunk) in l.materials.chunks(2).enumerate() {
            let mut r = row().gap(6.0);
            for (ci, m) in chunk.iter().enumerate() {
                let busy =
                    busy_files.contains(m.path.as_str()) || busy_file == Some(m.path.as_str());
                let (bg, fg) = if next {
                    (sc.accent.base, sc.background)
                } else {
                    (sc.accent.subtle, sc.accent.on_subtle)
                };
                let path = m.path.clone();
                let mut chip = row()
                    .key(format!(
                        "coursepage.material.{}.{}",
                        l.serial,
                        row_idx * 2 + ci
                    ))
                    .role("button")
                    .label(m.label.clone())
                    .focusable(!busy)
                    .h(34.0)
                    .px(12.0)
                    .gap(6.0)
                    .center_y()
                    .radius(17.0)
                    .fill(bg)
                    .press_scale(0.95)
                    .child(if busy {
                        loading_indicator(16.0, fg)
                    } else {
                        svg_icon(PAPERCLIP_SVG, 14.0, fg)
                    })
                    .child(
                        text(if busy {
                            "Loading…".to_string()
                        } else {
                            m.label.clone()
                        })
                        .sp(ty::LABEL_MEDIUM_SEMI)
                        .color(fg)
                        .truncate(),
                    );
                if busy {
                    chip = chip.opacity(0.75);
                } else {
                    chip = chip.on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if sc.haptics {
                            tx.haptic(Haptic::Selection);
                        }
                        start_file_download(s, path.clone(), path.clone());
                    });
                }
                r = r.child(chip);
            }
            chip_rows = chip_rows.child(r);
        }
        body = body.child(chip_rows);
    }

    row()
        .key(format!("course.lecture.{}", l.serial))
        .w_full()
        .pl(14.0)
        .pt(14.0)
        .pr(16.0)
        .pb(if l.materials.is_empty() { 14.0 } else { 10.0 })
        .gap(14.0)
        .corners(corners)
        .fill(if next { sc.accent.subtle } else { sc.card })
        .motion(springs::default_spatial())
        .child(
            col()
                .size(44.0, 48.0)
                .radius(16.0)
                .fill(if next {
                    sc.card
                } else {
                    sc.surface_container_high
                })
                .center()
                .child(
                    text(top_date)
                        .sp(ty::LABEL_SMALL)
                        .color(sc.on_surface_variant),
                )
                .child(text(dn).sp(ty::TITLE_MEDIUM_EMPH).color(strong)),
        )
        .child(body)
}

/// Modal section picker sheet (`SectionSheet.kt`), mounted in `lib.rs` as `sheet-course-sections`.
pub fn section_sheet(s: &AppState, sc: Scheme) -> Option<El> {
    let v = s.course_view.as_ref()?;
    if v.sections.len() <= 1 {
        return None;
    }
    let insights = s.settings.calculated_insights;
    let mut list = col()
        .key("coursepage.sections.picker")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Switch section")
                        .sp(ty::TITLE_LARGE_EMPH)
                        .color(sc.on_surface),
                )
                .child(
                    text(format!("{} sections", v.sections.len()))
                        .sp(ty::LABEL_MEDIUM)
                        .color(sc.on_surface_variant),
                ),
        );
    for s_row in &v.sections {
        let is_sel = v.selected.as_deref() == Some(s_row.class_id.as_str());
        list = list.child(section_row(s_row, is_sel, insights, sc));
    }
    Some(list)
}

fn solid_tone_badge(label: &str, tone: crate::design::Tone, sc: Scheme) -> El {
    el().px(8.0)
        .py(2.0)
        .radius(999.0)
        .fill(tone.base)
        .child(text(label).sp(ty::NAV_LABEL_ACTIVE).color(sc.background))
}

fn join_non_blank(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn java_hash(s: &str) -> i32 {
    s.encode_utf16()
        .fold(0i32, |h, u| h.wrapping_mul(31).wrapping_add(i32::from(u)))
}

fn course_monogram(title: &str, code: &str) -> String {
    let mono: String = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !MINOR_WORDS.contains(&w.to_lowercase().as_str()))
        .take(2)
        .filter_map(|w| w.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    if mono.is_empty() {
        code.chars().take(2).collect()
    } else {
        mono
    }
}

fn faculty_initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split([' ', '.'])
        .filter(|w| !w.is_empty() && !FACULTY_TITLES.contains(&w.to_lowercase().as_str()))
        .collect();
    let mut out = String::new();
    if let Some(first) = words.first().and_then(|w| w.chars().next()) {
        for c in first.to_uppercase() {
            out.push(c);
        }
    }
    if words.len() > 1
        && let Some(last) = words.last().and_then(|w| w.chars().next())
    {
        for c in last.to_uppercase() {
            out.push(c);
        }
    }
    if out.is_empty() {
        "•".to_string()
    } else {
        out
    }
}
