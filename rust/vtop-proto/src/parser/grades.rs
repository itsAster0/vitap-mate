//! Per-semester grade view and per-course grade details.

use std::borrow::Cow;

use super::html::{
    Tag, Tags, find_first, find_header, for_each_descendant, for_each_element,
    for_each_element_while, for_each_row_all_cells, is_table, is_table_section_tag, is_td, is_th,
    is_tr, js_call_args, normalize_header, word_text_cow,
};
use super::{word_cell, word_text};
use crate::types::{
    GradeCourseRecord, GradeDetailMark, GradeDetailsData, GradeRange, GradeViewData, SemesterInfo,
};

const GRADE_LABELS: [&str; 7] = ["S", "A", "B", "C", "D", "E", "F"];

#[derive(Clone, Copy)]
struct GradeViewCols {
    serial: usize,
    course_code: usize,
    course_title: usize,
    course_type: usize,
    grading_type: usize,
    grand_total: usize,
    grade: usize,
}

impl Default for GradeViewCols {
    fn default() -> Self {
        Self {
            serial: 0,
            course_code: 1,
            course_title: 2,
            course_type: 3,
            grading_type: 4,
            grand_total: 5,
            grade: 6,
        }
    }
}

impl GradeViewCols {
    fn from_headers(headers: &[String]) -> Option<Self> {
        let course_code = find_header(headers, &["course code"], &["course code"])?;
        let course_title = find_header(
            headers,
            &["course title", "course name"],
            &["course title", "course name"],
        );
        let grade =
            find_header(headers, &["grade", "final grade", "grade obtained"], &[]).or_else(|| {
                headers.iter().position(|h| {
                    h.contains("grade") && !h.contains("view") && !h.contains("detail")
                })
            });
        if course_title.is_none() && grade.is_none() {
            return None;
        }
        let defaults = Self::default();
        Some(Self {
            serial: find_header(
                headers,
                &[
                    "sl.no", "sl. no", "sl no", "s.no", "s no", "sno", "serial", "#",
                ],
                &["sl.no", "sl no", "serial"],
            )
            .unwrap_or(defaults.serial),
            course_code,
            course_title: course_title.unwrap_or(defaults.course_title),
            course_type: find_header(headers, &["course type"], &["course type"])
                .unwrap_or(defaults.course_type),
            grading_type: find_header(headers, &["grading type", "grading"], &["grading"])
                .unwrap_or(defaults.grading_type),
            grand_total: find_header(
                headers,
                &["grand total", "total", "total marks"],
                &["grand total", "total"],
            )
            .unwrap_or(defaults.grand_total),
            grade: grade.unwrap_or(defaults.grade),
        })
    }
}

#[derive(Clone, Copy)]
struct DetailMarkCols {
    serial: usize,
    mark_title: usize,
    max_mark: usize,
    weightage: usize,
    status: usize,
    scored_mark: usize,
    weightage_mark: usize,
}

impl Default for DetailMarkCols {
    fn default() -> Self {
        Self {
            serial: 0,
            mark_title: 1,
            max_mark: 2,
            weightage: 3,
            status: 4,
            scored_mark: 5,
            weightage_mark: 6,
        }
    }
}

impl DetailMarkCols {
    fn from_headers(headers: &[String]) -> Option<Self> {
        let mark_title = find_header(
            headers,
            &["mark title", "marks title", "title", "component"],
            &["mark title", "marks title"],
        )?;
        let max_mark = find_header(
            headers,
            &[
                "max. mark",
                "max mark",
                "max. marks",
                "max marks",
                "maximum mark",
                "maximum marks",
                "max",
            ],
            &["max"],
        );
        let weightage = find_header(
            headers,
            &[
                "weightage %",
                "weightage%",
                "weightage percentage",
                "weightage",
            ],
            &["weightage %", "weightage%", "weightage pct"],
        )
        .or_else(|| {
            headers
                .iter()
                .position(|h| h.contains("weightage") && !h.contains("mark"))
        });
        let status = find_header(headers, &["status"], &["status"]);
        let scored_mark = find_header(
            headers,
            &[
                "scored mark",
                "scored marks",
                "marks scored",
                "mark scored",
                "scored",
            ],
            &["scored"],
        );
        let weightage_mark = find_header(
            headers,
            &[
                "weightage mark",
                "weightage marks",
                "weighted mark",
                "weighted marks",
            ],
            &["weightage mark", "weightage marks", "weighted mark"],
        );
        if max_mark.is_none()
            && weightage.is_none()
            && status.is_none()
            && scored_mark.is_none()
            && weightage_mark.is_none()
        {
            return None;
        }
        let defaults = Self::default();
        Some(Self {
            serial: find_header(
                headers,
                &[
                    "sl.no", "sl. no", "sl no", "s.no", "s no", "sno", "serial", "#",
                ],
                &["sl.no", "sl no", "serial"],
            )
            .unwrap_or(defaults.serial),
            mark_title,
            max_mark: max_mark.unwrap_or(defaults.max_mark),
            weightage: weightage.unwrap_or(defaults.weightage),
            status: status.unwrap_or(defaults.status),
            scored_mark: scored_mark.unwrap_or(defaults.scored_mark),
            weightage_mark: weightage_mark.unwrap_or(defaults.weightage_mark),
        })
    }
}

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

fn find_grade_detail_course_id(cells: &[&str]) -> Option<String> {
    for cell in cells {
        let mut found: Option<String> = None;
        for_each_element_while(
            cell,
            |tag, attrs| {
                ((tag.len() == 6 && tag.eq_ignore_ascii_case("button"))
                    || (tag.len() == 1 && tag.eq_ignore_ascii_case("a")))
                    && (attrs.has("onclick") || attrs.has("href"))
            },
            |el| {
                for attr in ["onclick", "href"] {
                    if let Some(val) = el.attrs.get(attr)
                        && let Some(args) = js_call_args(&val, "getGradeViewDetails")
                    {
                        found = Some(args.into_iter().next().unwrap_or_default());
                        return false;
                    }
                }
                true
            },
        );
        if found.is_some() {
            return found;
        }
    }
    None
}

fn detect_grade_range_headers(cells: &[&str]) -> Option<[Option<usize>; 7]> {
    if cells.len() < 6 {
        return None;
    }
    let normalized: Vec<String> = cells.iter().map(|c| normalize_header(c)).collect();
    let mut cols = [None; 7];
    let mut matched = 0usize;
    for (slot, label) in cols.iter_mut().zip(GRADE_LABELS) {
        let lower = label.to_ascii_lowercase();
        let grade_prefix = format!("grade {lower}");
        let grade_suffix = format!("{lower} grade");
        if let Some(pos) = normalized
            .iter()
            .position(|h| h == &lower || h == &grade_prefix || h == &grade_suffix)
        {
            *slot = Some(pos);
            matched += 1;
        }
    }
    (matched >= 6).then_some(cols)
}

fn collect_grade_ranges_from_start(cells: &[&str], start: usize) -> Vec<GradeRange> {
    let mut parsed = Vec::with_capacity(7);
    for (i, label) in GRADE_LABELS.iter().enumerate() {
        let txt = clean_grade_range_cell(cells.get(start + i));
        if txt.is_empty() || !looks_like_grade_range(&txt) {
            continue;
        }
        parsed.push(GradeRange {
            grade: (*label).to_string(),
            range: txt,
        });
    }
    parsed
}

fn parse_grade_ranges_from_cells(
    cells: &[&str],
    header_cols: Option<[Option<usize>; 7]>,
) -> Option<Vec<GradeRange>> {
    if let Some(cols) = header_cols {
        let mut parsed = Vec::with_capacity(7);
        for (label, maybe_idx) in GRADE_LABELS.iter().zip(cols) {
            let Some(idx) = maybe_idx else {
                continue;
            };
            let txt = clean_grade_range_cell(cells.get(idx));
            if txt.is_empty() || !looks_like_grade_range(&txt) {
                continue;
            }
            parsed.push(GradeRange {
                grade: (*label).to_string(),
                range: txt,
            });
        }
        if parsed.len() >= 6 {
            return Some(parsed);
        }
    }

    // Prefer a contiguous 7-grade run starting at the first range cell so
    // inserted/removed prefix columns never shift grade labels.
    let mut first_partial: Option<Vec<GradeRange>> = None;
    for start in 0..cells.len() {
        let first_txt = clean_grade_range_cell(cells.get(start));
        if first_txt.is_empty() || !looks_like_grade_range(&first_txt) {
            continue;
        }
        let parsed = collect_grade_ranges_from_start(cells, start);
        if parsed.len() == 7 {
            return Some(parsed);
        }
        if parsed.len() >= 6 && first_partial.is_none() {
            first_partial = Some(parsed);
        }
    }

    // Positional fallback (4 + i) preserves missing-first-cell behavior on classic layouts.
    if cells.len() >= 11 {
        let parsed = collect_grade_ranges_from_start(cells, 4);
        if parsed.len() >= 6 {
            return Some(parsed);
        }
    }

    first_partial
}

fn extract_td_total(tds: &[&str]) -> Option<String> {
    let (last, prefix) = tds.split_last()?;
    let has_total = prefix.iter().any(|td| {
        let norm = normalize_header(td);
        norm == "total" || norm == "grand total"
    });
    if !has_total {
        return None;
    }
    let val = word_text(last);
    (!val.is_empty() && val.parse::<f64>().is_ok()).then_some(val)
}

pub fn parse_grade_view(html: &str, sem: &str, now_unix: u64) -> GradeViewData {
    let mut semesters = Vec::new();
    if let Some(select) = find_first(html, |tag, attrs| {
        tag.len() == 6
            && tag.eq_ignore_ascii_case("select")
            && (attrs.eq_attr("id", "semesterSubId") || attrs.eq_attr("name", "semesterSubId"))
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
    let mut cols = GradeViewCols::default();
    for_each_row_all_cells(html, |_, cells, is_th_only| {
        if cells.is_empty() {
            return;
        }
        let headers: Vec<String> = cells.iter().map(|c| normalize_header(c)).collect();
        if let Some(detected) = GradeViewCols::from_headers(&headers) {
            cols = detected;
            return;
        }
        if is_th_only || cells.len() < 7 {
            return;
        }
        let Some(course_id) = find_grade_detail_course_id(cells) else {
            return;
        };
        let serial = cells
            .get(cols.serial)
            .map_or(Cow::Borrowed(""), |c| word_text_cow(c));
        if serial.parse::<u32>().is_err() {
            return;
        }

        courses.push(GradeCourseRecord {
            serial: serial.into_owned(),
            course_code: word_cell(cells.get(cols.course_code)),
            course_title: word_cell(cells.get(cols.course_title)),
            course_type: word_cell(cells.get(cols.course_type)),
            grading_type: word_cell(cells.get(cols.grading_type)),
            grand_total: word_cell(cells.get(cols.grand_total)),
            grade: word_cell(cells.get(cols.grade)),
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

struct ClassTableScan<'a> {
    first_th: Option<&'a str>,
    second_th: Option<&'a str>,
    parsed_grand_total: String,
    table_marks: Vec<GradeDetailMark>,
    mark_cols: DetailMarkCols,
    has_header_cols: bool,
    in_row: bool,
    has_td: bool,
    out_start: Option<usize>,
    cell_start: Option<usize>,
    cell_is_th: bool,
    nested_table: usize,
    outputs: Vec<&'a str>,
    row_ths: Vec<&'a str>,
    row_tds: Vec<&'a str>,
    row_cells: Vec<&'a str>,
}

impl<'a> ClassTableScan<'a> {
    fn new() -> Self {
        Self {
            first_th: None,
            second_th: None,
            parsed_grand_total: String::new(),
            table_marks: Vec::new(),
            mark_cols: DetailMarkCols::default(),
            has_header_cols: false,
            in_row: false,
            has_td: false,
            out_start: None,
            cell_start: None,
            cell_is_th: false,
            nested_table: 0,
            outputs: Vec::with_capacity(8),
            row_ths: Vec::with_capacity(4),
            row_tds: Vec::with_capacity(8),
            row_cells: Vec::with_capacity(8),
        }
    }

    fn close_output(&mut self, src: &'a str, end: usize) {
        if let Some(s) = self.out_start.take() {
            self.outputs.push(src.get(s..end).unwrap_or(""));
        }
    }

    fn close_cell(&mut self, src: &'a str, end: usize) {
        let Some(s) = self.cell_start.take() else {
            return;
        };
        let slice = src.get(s..end).unwrap_or("");
        self.row_cells.push(slice);
        if self.cell_is_th {
            if self.first_th.is_none() {
                self.first_th = Some(slice);
            } else if self.second_th.is_none() {
                self.second_th = Some(slice);
            }
            self.row_ths.push(slice);
        } else {
            self.row_tds.push(slice);
        }
    }

    fn finish_row(&mut self) {
        let mut is_header_row = false;
        if !self.row_cells.is_empty() {
            let headers: Vec<String> = self.row_cells.iter().map(|c| normalize_header(c)).collect();
            if let Some(detected) = DetailMarkCols::from_headers(&headers) {
                self.mark_cols = detected;
                self.has_header_cols = true;
                is_header_row = true;
            }
        }

        if !is_header_row {
            let cols = self.mark_cols;
            if self.outputs.len() >= 7 {
                let src: &[&str] =
                    if self.has_header_cols && self.row_tds.len() > self.outputs.len() {
                        &self.row_tds
                    } else {
                        &self.outputs
                    };
                self.table_marks.push(GradeDetailMark {
                    serial: word_cell(src.get(cols.serial)),
                    mark_title: word_cell(src.get(cols.mark_title)),
                    max_mark: word_cell(src.get(cols.max_mark)),
                    weightage: word_cell(src.get(cols.weightage)),
                    status: word_cell(src.get(cols.status)),
                    scored_mark: word_cell(src.get(cols.scored_mark)),
                    weightage_mark: word_cell(src.get(cols.weightage_mark)),
                });
            } else if self.outputs.is_empty() && self.row_tds.len() >= 7 && self.row_ths.is_empty()
            {
                let serial = word_cell(self.row_tds.get(cols.serial));
                let mark_title = word_cell(self.row_tds.get(cols.mark_title));
                if serial.parse::<u32>().is_ok() && !mark_title.is_empty() {
                    self.table_marks.push(GradeDetailMark {
                        serial,
                        mark_title,
                        max_mark: word_cell(self.row_tds.get(cols.max_mark)),
                        weightage: word_cell(self.row_tds.get(cols.weightage)),
                        status: word_cell(self.row_tds.get(cols.status)),
                        scored_mark: word_cell(self.row_tds.get(cols.scored_mark)),
                        weightage_mark: word_cell(self.row_tds.get(cols.weightage_mark)),
                    });
                } else if let Some(total) = extract_td_total(&self.row_tds) {
                    self.parsed_grand_total = total;
                }
            } else if self.has_td && !self.row_ths.is_empty() {
                let has_total = self
                    .row_ths
                    .iter()
                    .any(|th| th.contains("Total") || word_text_cow(th).contains("Total"));
                if has_total && let Some(last) = self.row_ths.last() {
                    self.parsed_grand_total = word_text(last);
                }
            } else if self.outputs.is_empty()
                && self.row_ths.is_empty()
                && self.row_tds.len() >= 2
                && let Some(total) = extract_td_total(&self.row_tds)
            {
                self.parsed_grand_total = total;
            }
        }
        self.outputs.clear();
        self.row_ths.clear();
        self.row_tds.clear();
        self.row_cells.clear();
    }

    fn scan(&mut self, table_inner: &'a str) {
        for tok in Tags::new(table_inner) {
            match tok {
                Tag::Start {
                    name, start, after, ..
                } => {
                    if !self.in_row {
                        if is_tr(name) {
                            self.in_row = true;
                            self.has_td = false;
                            self.out_start = None;
                            self.cell_start = None;
                            self.cell_is_th = false;
                            self.nested_table = 0;
                        }
                        continue;
                    }
                    if is_table(name) {
                        self.nested_table += 1;
                        continue;
                    }
                    if self.nested_table > 0 {
                        continue;
                    }
                    if is_tr(name) {
                        self.close_output(table_inner, start);
                        self.close_cell(table_inner, start);
                        self.finish_row();
                        self.has_td = false;
                        self.cell_is_th = false;
                    } else if is_table_section_tag(name) {
                        self.close_output(table_inner, start);
                        self.close_cell(table_inner, start);
                        self.finish_row();
                        self.in_row = false;
                    } else if name.len() == 6 && name.eq_ignore_ascii_case("output") {
                        self.out_start = Some(after);
                    } else if is_td(name) {
                        self.close_output(table_inner, start);
                        self.close_cell(table_inner, start);
                        self.cell_start = Some(after);
                        self.cell_is_th = false;
                        self.has_td = true;
                    } else if is_th(name) {
                        self.close_output(table_inner, start);
                        self.close_cell(table_inner, start);
                        self.cell_start = Some(after);
                        self.cell_is_th = true;
                    }
                }
                Tag::End { name, start, .. } => {
                    if !self.in_row {
                        continue;
                    }
                    if is_table(name) {
                        self.nested_table = self.nested_table.saturating_sub(1);
                        continue;
                    }
                    if self.nested_table > 0 {
                        continue;
                    }
                    if name.len() == 6 && name.eq_ignore_ascii_case("output") {
                        self.close_output(table_inner, start);
                    } else if (is_td(name) && !self.cell_is_th) || (is_th(name) && self.cell_is_th)
                    {
                        self.close_output(table_inner, start);
                        self.close_cell(table_inner, start);
                    } else if is_tr(name) || is_table_section_tag(name) {
                        self.close_output(table_inner, start);
                        self.close_cell(table_inner, start);
                        self.finish_row();
                        self.in_row = false;
                    }
                }
            }
        }
        if self.in_row {
            self.close_output(table_inner, table_inner.len());
            self.close_cell(table_inner, table_inner.len());
            self.finish_row();
        }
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

    for_each_element(
        html,
        |tag, _| is_table(tag),
        |table| {
            // Extract grade ranges from the "Range of Grades" distribution table if present.
            if grade_ranges.is_empty() && table.inner.contains("Range of Grades") {
                let mut header_cols: Option<[Option<usize>; 7]> = None;
                for_each_row_all_cells(table.inner, |_, cells, is_th_only| {
                    if !grade_ranges.is_empty() || cells.is_empty() {
                        return;
                    }
                    if let Some(detected) = detect_grade_range_headers(cells) {
                        header_cols = Some(detected);
                        return;
                    }
                    if is_th_only {
                        return;
                    }
                    if let Some(parsed) = parse_grade_ranges_from_cells(cells, header_cols) {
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
            let mut scan = ClassTableScan::new();
            scan.scan(table.inner);

            let (Some(th0), Some(th1)) = (scan.first_th, scan.second_th) else {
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
            if !scan.parsed_grand_total.is_empty() {
                class_totals.push(scan.parsed_grand_total);
            }
            per_class_marks.push((parsed_class_course_type, scan.table_marks));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grade_view_matches_select_by_name_reordered_columns_and_anchor_not_in_last_cell() {
        let html = r#"
        <form>
          <select name="semesterSubId">
            <option value="">-- Choose --</option>
            <option value="AP2026271">Fall 2026-27</option>
          </select>
        </form>
        <table>
          <tr>
            <th>View</th><th>Grade</th><th>Grand Total</th><th>Extra</th>
            <th>Grading Type</th><th>Course Type</th><th>Course Title</th>
            <th>Course Code</th><th>Sl.No.</th>
          </tr>
          <tr>
            <td><a href="javascript:getGradeViewDetails('CID-1', 'AP2026271')">Open</a></td>
            <td>S</td><td>94.5</td><td>ignored</td><td>RG</td><td>Theory Only</td>
            <td>Algorithms</td><td>CSE3002</td><td>1</td>
          </tr>
          <tr>
            <td>-</td><td>A</td><td>84.0</td><td>ignored</td><td>RG</td><td>Lab Only</td>
            <td><a onclick="getGradeViewDetails(&#39;CID-2&#39;)">OS Lab</a></td>
            <td>CSE3003</td><td>2</td>
          </tr>
          <tr>
            <td>No details</td><td>P</td><td>-</td><td>ignored</td><td>PF</td><td>Theory Only</td>
            <td>Ethics</td><td>HUM1001</td><td>3</td>
          </tr>
        </table>"#;

        let data = parse_grade_view(html, "AP2026271", 99);
        assert_eq!(data.semesters.len(), 1);
        assert_eq!(data.semesters[0].id, "AP2026271");
        assert_eq!(data.semesters[0].name, "Fall 2026-27");

        assert_eq!(data.courses.len(), 2);
        assert_eq!(data.courses[0].serial, "1");
        assert_eq!(data.courses[0].course_code, "CSE3002");
        assert_eq!(data.courses[0].course_title, "Algorithms");
        assert_eq!(data.courses[0].course_type, "Theory Only");
        assert_eq!(data.courses[0].grading_type, "RG");
        assert_eq!(data.courses[0].grand_total, "94.5");
        assert_eq!(data.courses[0].grade, "S");
        assert_eq!(data.courses[0].course_id, "CID-1");

        assert_eq!(data.courses[1].serial, "2");
        assert_eq!(data.courses[1].course_code, "CSE3003");
        assert_eq!(data.courses[1].course_title, "OS Lab");
        assert_eq!(data.courses[1].course_id, "CID-2");
    }

    #[test]
    fn grade_details_handles_eight_outputs_and_plain_td_rows() {
        let html = r#"
        <div>
          <table class="table">
            <tr><th>Class Number : AP2026001</th><th>Course Type : ETH</th></tr>
            <tr>
              <td><output>1</output></td><td><output>CAT-1</output></td>
              <td><output>50</output></td><td><output>15</output></td>
              <td><output>Present</output></td><td><output>45</output></td>
              <td><output>13.50</output></td><td><output>Extra Remark</output></td>
            </tr>
            <tr><td></td><th>Total</th><th>13.50</th></tr>
          </table>
          <table class="table">
            <tr><th>Class Number : AP2026002</th><th>Course Type : ELA</th></tr>
            <tr>
              <th>Sl.No.</th><th>Extra</th><th>Mark Title</th><th>Max. Mark</th>
              <th>Weightage %</th><th>Status</th><th>Scored Mark</th><th>Weightage Mark</th>
            </tr>
            <tr>
              <td>1</td><td>x</td><td>Lab FAT</td><td>50</td>
              <td>50</td><td>Present</td><td>48</td><td>48.00</td>
            </tr>
            <tr><td colspan="7">Total</td><td>48.00</td></tr>
          </table>
        </div>"#;

        let data = parse_grade_view_details(html, "AP2026271", "AP2026001", 0);
        assert_eq!(data.class_number, "AP2026001 | AP2026002");
        assert_eq!(data.class_course_type, "ETH | ELA");
        assert_eq!(data.grand_total, "13.50 | 48.00");
        assert_eq!(data.marks.len(), 2);

        assert_eq!(data.marks[0].serial, "1");
        assert_eq!(data.marks[0].mark_title, "ETH • CAT-1");
        assert_eq!(data.marks[0].scored_mark, "45");
        assert_eq!(data.marks[0].weightage_mark, "13.50");

        assert_eq!(data.marks[1].serial, "1");
        assert_eq!(data.marks[1].mark_title, "ELA • Lab FAT");
        assert_eq!(data.marks[1].max_mark, "50");
        assert_eq!(data.marks[1].weightage, "50");
        assert_eq!(data.marks[1].status, "Present");
        assert_eq!(data.marks[1].scored_mark, "48");
        assert_eq!(data.marks[1].weightage_mark, "48.00");
    }

    #[test]
    fn grade_details_handles_shifted_and_header_reordered_grade_ranges() {
        // Case 1: Extra prefix columns with NO S..F header row -> scans from first range cell.
        let shifted_no_header = r#"
        <table>
          <tr><th colspan="13">Range of Grades</th></tr>
          <tr>
            <td>Sl</td><td>Course</td><td>Class</td><td>Type</td><td>Mean</td><td>SD</td>
            <td>&gt;= 91</td><td>&gt;= 81 &lt; 91</td><td>&gt;= 71 &lt; 81</td>
            <td>&gt;= 61 &lt; 71</td><td>&gt;= 55 &lt; 61</td><td>&gt;= 50 &lt; 55</td><td>&lt; 50</td>
          </tr>
        </table>"#;
        let d1 = parse_grade_view_details(shifted_no_header, "S", "C", 0);
        assert_eq!(d1.grade_ranges.len(), 7);
        assert_eq!(d1.grade_ranges[0].grade, "S");
        assert_eq!(d1.grade_ranges[0].range, ">= 91");
        assert_eq!(d1.grade_ranges[6].grade, "F");
        assert_eq!(d1.grade_ranges[6].range, "< 50");

        // Case 2: Explicit S..F header row with reordered columns (F..S).
        let reordered_header = r#"
        <table>
          <tr><th colspan="9">Range of Grades</th></tr>
          <tr>
            <th>Course</th><th>Mean</th>
            <th>F</th><th>E</th><th>D</th><th>C</th><th>B</th><th>A</th><th>S</th>
          </tr>
          <tr>
            <td>CSE2001</td><td>75</td>
            <td>&lt; 45</td><td>&gt;= 45 &lt; 50</td><td>&gt;= 50 &lt; 60</td>
            <td>&gt;= 60 &lt; 70</td><td>&gt;= 70 &lt; 80</td><td>&gt;= 80 &lt; 90</td><td>&gt;= 90</td>
          </tr>
        </table>"#;
        let d2 = parse_grade_view_details(reordered_header, "S", "C", 0);
        assert_eq!(d2.grade_ranges.len(), 7);
        assert_eq!(d2.grade_ranges[0].grade, "S");
        assert_eq!(d2.grade_ranges[0].range, ">= 90");
        assert_eq!(d2.grade_ranges[6].grade, "F");
        assert_eq!(d2.grade_ranges[6].range, "< 45");
    }

    #[test]
    fn malformed_and_truncated_grade_html_never_panics() {
        for bad in [
            "",
            "<select name=\"semesterSubId\"><option value=\"1",
            "<table><tr><td>1</td><td",
            "<table><tr><th>Range of Grades</th></tr><tr><td><span",
            "<table><tr><th>Class Number : 1</th><th>Course Type : ETH</th></tr><tr><td><output>1",
        ] {
            let _ = parse_grade_view(bad, "S", 0);
            let _ = parse_grade_view_details(bad, "S", "C", 0);
        }
    }
}
