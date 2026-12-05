//! Per-semester grade view and per-course grade details.

use super::html::{
    Tag, Tags, find_first, for_each_descendant, for_each_element, for_each_element_while,
    for_each_row_cells, is_table, is_td, is_th, is_tr, word_text_cow,
};
use super::{word_cell, word_text};
use crate::types::{
    GradeCourseRecord, GradeDetailMark, GradeDetailsData, GradeRange, GradeViewData, SemesterInfo,
};

const GRADE_LABELS: [&str; 7] = ["S", "A", "B", "C", "D", "E", "F"];

fn clean_grade_range_str(input: &str) -> String {
    if !input.contains('#') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    for part in input.split('#') {
        out.push_str(part);
    }
    let end = out.trim_end().len();
    out.truncate(end);
    let lead = out.len() - out.trim_start().len();
    if lead > 0 {
        out.drain(..lead);
    }
    out
}

fn clean_grade_range_cell(cell: Option<&&str>) -> String {
    let Some(cell) = cell else {
        return String::new();
    };
    let w = word_text_cow(cell);
    clean_grade_range_str(&w)
}

fn strip_colon_trimmed(s: &str) -> String {
    let s = s.trim();
    if !s.contains(':') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    for part in s.split(':') {
        out.push_str(part);
    }
    let end = out.trim_end().len();
    out.truncate(end);
    let lead = out.len() - out.trim_start().len();
    if lead > 0 {
        out.drain(..lead);
    }
    out
}

fn looks_like_grade_range(input: &str) -> bool {
    input.contains('>') || input.contains('<')
}

fn extract_course_id(onclick: &str) -> String {
    if let Some((_, call)) = onclick.split_once("getGradeViewDetails(")
        && let Some((_, right)) = call.split_once('\'')
        && let Some((id, _)) = right.split_once('\'')
    {
        return id.to_string();
    }
    String::new()
}

pub fn parse_grade_view(html: &str, sem: &str, now_unix: u64) -> GradeViewData {
    let mut semesters = Vec::new();
    if let Some(select) = find_first(html, |tag, attrs| {
        tag.len() == 6 && tag.eq_ignore_ascii_case("select") && attrs.eq_attr("id", "semesterSubId")
    }) {
        for_each_element(
            select.inner,
            |tag, _| tag.len() == 6 && tag.eq_ignore_ascii_case("option"),
            |option| {
                if let Some(id) = option.attrs.get("value") {
                    let id_trim = id.trim();
                    if id_trim.is_empty() {
                        return;
                    }
                    semesters.push(SemesterInfo {
                        id: id_trim.to_string(),
                        name: word_text(option.inner),
                    });
                }
            },
        );
    }

    let mut courses = Vec::new();
    for_each_row_cells(html, |_, cells| {
        if cells.len() < 8 {
            return;
        }
        let Some(button_cell) = cells.last() else {
            return;
        };
        let Some(button) = find_first(button_cell, |tag, attrs| {
            tag.len() == 6 && tag.eq_ignore_ascii_case("button") && attrs.has("onclick")
        }) else {
            return;
        };
        let serial = cells
            .first()
            .map_or(std::borrow::Cow::Borrowed(""), |c| word_text_cow(c));
        if serial.parse::<u32>().is_err() {
            return;
        }

        let course_id = button
            .attrs
            .get("onclick")
            .map_or_default(|call| extract_course_id(&call));
        courses.push(GradeCourseRecord {
            serial: serial.into_owned(),
            course_code: word_cell(cells.get(1)),
            course_title: word_cell(cells.get(2)),
            course_type: word_cell(cells.get(3)),
            grading_type: word_cell(cells.get(4)),
            grand_total: word_cell(cells.get(5)),
            grade: word_cell(cells.get(6)),
            course_id,
        });
    });

    GradeViewData {
        courses,
        semesters,
        semester_id: sem.to_string(),
        update_time: now_unix,
    }
}

pub fn parse_grade_view_details(
    html: &str,
    sem: &str,
    course_id: &str,
    now_unix: u64,
) -> GradeDetailsData {
    let mut class_number = String::new();
    let mut class_course_type = String::new();
    let mut grand_total = String::new();
    let mut marks = Vec::new();
    let mut grade_ranges = Vec::new();

    let mut class_numbers = Vec::<String>::new();
    let mut class_types = Vec::<String>::new();
    let mut class_totals = Vec::<String>::new();
    let mut per_class_marks = Vec::<(String, Vec<GradeDetailMark>)>::new();

    let mut outputs: Vec<&str> = Vec::with_capacity(8);
    let mut row_ths: Vec<&str> = Vec::with_capacity(4);

    for_each_element(
        html,
        |tag, _| is_table(tag),
        |table| {
            // Extract grade ranges from the "Range of Grades" distribution table if present.
            if grade_ranges.is_empty() && table.inner.contains("Range of Grades") {
                for_each_row_cells(table.inner, |_, cells| {
                    if !grade_ranges.is_empty() {
                        return;
                    }
                    let mut parsed = Vec::with_capacity(7);
                    if cells.len() >= 11 {
                        for (i, label) in GRADE_LABELS.iter().enumerate() {
                            let txt = clean_grade_range_cell(cells.get(4 + i));
                            if txt.is_empty() || !looks_like_grade_range(&txt) {
                                continue;
                            }
                            parsed.push(GradeRange {
                                grade: (*label).to_string(),
                                range: txt,
                            });
                        }
                    }
                    if parsed.len() >= 6 {
                        grade_ranges = parsed;
                    }
                });
                // Fallback to span parsing when cells did not hold 6+ ranges.
                if grade_ranges.is_empty() {
                    for_each_element_while(
                        table.inner,
                        |tag, _| is_tr(tag),
                        |row| {
                            let mut cleaned_spans = Vec::new();
                            for_each_descendant(
                                row.inner,
                                |tag, _| tag.len() == 4 && tag.eq_ignore_ascii_case("span"),
                                |sp| {
                                    let w = word_text_cow(sp.inner);
                                    let txt = clean_grade_range_str(&w);
                                    if !txt.is_empty() && looks_like_grade_range(&txt) {
                                        cleaned_spans.push(txt);
                                    }
                                },
                            );
                            if cleaned_spans.len() >= 7 {
                                grade_ranges = GRADE_LABELS
                                    .iter()
                                    .zip(cleaned_spans)
                                    .map(|(label, range)| GradeRange {
                                        grade: (*label).to_string(),
                                        range,
                                    })
                                    .collect();
                                return false;
                            }
                            true
                        },
                    );
                }
            }

            // Class mark tables have at least two <th> cells, with the first naming Class Number.
            if !table.inner.contains("Class Number") {
                return;
            }
            let mut first_th: Option<&str> = None;
            let mut second_th: Option<&str> = None;
            let mut parsed_grand_total = String::new();
            let mut table_marks = Vec::<GradeDetailMark>::new();

            // Single-pass scan over the table's rows for header <th>s, <output> marks, and Total <th>.
            let mut in_row = false;
            let mut has_td = false;
            let mut out_start: Option<usize> = None;
            let mut th_start: Option<usize> = None;
            outputs.clear();
            row_ths.clear();

            let finish_row = |outputs: &mut Vec<&str>,
                              has_td: bool,
                              row_ths: &mut Vec<&str>,
                              table_marks: &mut Vec<GradeDetailMark>,
                              parsed_grand_total: &mut String| {
                if outputs.len() == 7 {
                    table_marks.push(GradeDetailMark {
                        serial: word_cell(outputs.first()),
                        mark_title: word_cell(outputs.get(1)),
                        max_mark: word_cell(outputs.get(2)),
                        weightage: word_cell(outputs.get(3)),
                        status: word_cell(outputs.get(4)),
                        scored_mark: word_cell(outputs.get(5)),
                        weightage_mark: word_cell(outputs.get(6)),
                    });
                } else if has_td && !row_ths.is_empty() {
                    let has_total = row_ths
                        .iter()
                        .any(|th| th.contains("Total") || word_text_cow(th).contains("Total"));
                    if has_total && let Some(last) = row_ths.last() {
                        *parsed_grand_total = word_text(last);
                    }
                }
                outputs.clear();
                row_ths.clear();
            };

            fn record_th<'a>(
                slice: &'a str,
                first_th: &mut Option<&'a str>,
                second_th: &mut Option<&'a str>,
                row_ths: &mut Vec<&'a str>,
            ) {
                if first_th.is_none() {
                    *first_th = Some(slice);
                } else if second_th.is_none() {
                    *second_th = Some(slice);
                }
                row_ths.push(slice);
            }

            for tok in Tags::new(table.inner) {
                match tok {
                    Tag::Start {
                        name, start, after, ..
                    } => {
                        if is_tr(name) {
                            if in_row {
                                if let Some(s) = out_start.take() {
                                    outputs.push(table.inner.get(s..start).unwrap_or(""));
                                }
                                if let Some(s) = th_start.take() {
                                    record_th(
                                        table.inner.get(s..start).unwrap_or(""),
                                        &mut first_th,
                                        &mut second_th,
                                        &mut row_ths,
                                    );
                                }
                                finish_row(
                                    &mut outputs,
                                    has_td,
                                    &mut row_ths,
                                    &mut table_marks,
                                    &mut parsed_grand_total,
                                );
                            }
                            in_row = true;
                            has_td = false;
                        } else if in_row {
                            if name.len() == 6 && name.eq_ignore_ascii_case("output") {
                                out_start = Some(after);
                            } else if is_td(name) {
                                if let Some(s) = th_start.take() {
                                    record_th(
                                        table.inner.get(s..start).unwrap_or(""),
                                        &mut first_th,
                                        &mut second_th,
                                        &mut row_ths,
                                    );
                                }
                                has_td = true;
                            } else if is_th(name) {
                                if let Some(s) = th_start.take() {
                                    record_th(
                                        table.inner.get(s..start).unwrap_or(""),
                                        &mut first_th,
                                        &mut second_th,
                                        &mut row_ths,
                                    );
                                }
                                th_start = Some(after);
                            }
                        }
                    }
                    Tag::End { name, start, .. } => {
                        if !in_row {
                            continue;
                        }
                        if name.len() == 6 && name.eq_ignore_ascii_case("output") {
                            if let Some(s) = out_start.take() {
                                outputs.push(table.inner.get(s..start).unwrap_or(""));
                            }
                        } else if is_th(name) {
                            if let Some(s) = th_start.take() {
                                record_th(
                                    table.inner.get(s..start).unwrap_or(""),
                                    &mut first_th,
                                    &mut second_th,
                                    &mut row_ths,
                                );
                            }
                        } else if is_tr(name) {
                            if let Some(s) = out_start.take() {
                                outputs.push(table.inner.get(s..start).unwrap_or(""));
                            }
                            if let Some(s) = th_start.take() {
                                record_th(
                                    table.inner.get(s..start).unwrap_or(""),
                                    &mut first_th,
                                    &mut second_th,
                                    &mut row_ths,
                                );
                            }
                            finish_row(
                                &mut outputs,
                                has_td,
                                &mut row_ths,
                                &mut table_marks,
                                &mut parsed_grand_total,
                            );
                            in_row = false;
                        }
                    }
                }
            }
            if in_row {
                if let Some(s) = out_start.take() {
                    outputs.push(table.inner.get(s..table.inner.len()).unwrap_or(""));
                }
                if let Some(s) = th_start.take() {
                    record_th(
                        table.inner.get(s..table.inner.len()).unwrap_or(""),
                        &mut first_th,
                        &mut second_th,
                        &mut row_ths,
                    );
                }
                finish_row(
                    &mut outputs,
                    has_td,
                    &mut row_ths,
                    &mut table_marks,
                    &mut parsed_grand_total,
                );
            }

            let (Some(th0), Some(th1)) = (first_th, second_th) else {
                return;
            };
            let header_line = word_text_cow(th0);
            if !header_line.contains("Class Number") {
                return;
            }
            let parsed_class_number = header_line
                .split_once("Class Number")
                .map_or_else(String::new, |(_, tail)| strip_colon_trimmed(tail));
            let parsed_class_course_type = word_text_cow(th1)
                .split_once("Course Type")
                .map_or_else(String::new, |(_, tail)| strip_colon_trimmed(tail));

            if !parsed_class_number.is_empty() {
                class_numbers.push(parsed_class_number);
            }
            if !parsed_class_course_type.is_empty() {
                class_types.push(parsed_class_course_type.clone());
            }
            if !parsed_grand_total.is_empty() {
                class_totals.push(parsed_grand_total);
            }
            per_class_marks.push((parsed_class_course_type, table_marks));
        },
    );

    if !class_numbers.is_empty() {
        class_number = class_numbers.join(" | ");
    }
    if !class_types.is_empty() {
        class_course_type = class_types.join(" | ");
    }
    if !class_totals.is_empty() {
        grand_total = class_totals.join(" | ");
    }

    let has_multiple_classes = per_class_marks.len() > 1;
    for (class_type, table_marks) in per_class_marks {
        for mut mark in table_marks {
            if has_multiple_classes && !class_type.is_empty() {
                mark.mark_title = format!("{} • {}", class_type, mark.mark_title);
            }
            marks.push(mark);
        }
    }

    GradeDetailsData {
        semester_id: sem.to_string(),
        course_id: course_id.to_string(),
        class_number,
        class_course_type,
        grand_total,
        marks,
        grade_ranges,
        update_time: now_unix,
    }
}
