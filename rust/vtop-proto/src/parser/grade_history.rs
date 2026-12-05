//! Grade history: student details, every course attempt and the CGPA table.

use std::borrow::Cow;

use super::html::{
    Attrs, Tag, Tags, is_table, is_table_section_tag, is_td, is_th, is_tr, word_text_cow,
};
use super::word_cell;
use crate::types::{
    GradeHistoryAttempt, GradeHistoryCgpa, GradeHistoryData, GradeHistoryRecord,
    GradeHistoryStudentInfo,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TableMode {
    None,
    Student,
    Courses,
    PlainCandidate,
    Skip,
}

struct RowCells<'a> {
    inline: [&'a str; 16],
    len: usize,
    overflow: Vec<&'a str>,
}

impl<'a> RowCells<'a> {
    const fn new() -> Self {
        Self {
            inline: [""; 16],
            len: 0,
            overflow: Vec::new(),
        }
    }

    #[inline]
    fn clear(&mut self) {
        self.len = 0;
        self.overflow.clear();
    }

    #[inline]
    fn push(&mut self, cell: &'a str) {
        if !self.overflow.is_empty() {
            self.overflow.push(cell);
        } else if let Some(slot) = self.inline.get_mut(self.len) {
            *slot = cell;
            self.len += 1;
        } else {
            self.overflow.reserve(32);
            self.overflow.extend_from_slice(&self.inline);
            self.overflow.push(cell);
        }
    }

    #[inline]
    fn as_slice(&self) -> &[&'a str] {
        if !self.overflow.is_empty() {
            &self.overflow
        } else {
            self.inline.get(..self.len).unwrap_or(&[])
        }
    }
}

/// Single-pass streaming parser over grade history tables, including nested
/// `detailsView_<course>` attempt tables.
pub fn parse_grade_history(html: &str, now_unix: u64) -> GradeHistoryData {
    let mut student = GradeHistoryStudentInfo {
        reg_no: String::new(),
        name: String::new(),
        programme_branch: String::new(),
        programme_mode: String::new(),
        study_system: String::new(),
        gender: String::new(),
        year_joined: String::new(),
        edu_status: String::new(),
        school: String::new(),
        campus: String::new(),
    };
    let mut cgpa = GradeHistoryCgpa {
        credits_registered: String::new(),
        credits_earned: String::new(),
        cgpa: String::new(),
        s_grades: String::new(),
        a_grades: String::new(),
        b_grades: String::new(),
        c_grades: String::new(),
        d_grades: String::new(),
        e_grades: String::new(),
        f_grades: String::new(),
        n_grades: String::new(),
    };

    let mut records = Vec::<GradeHistoryRecord>::with_capacity(16);
    let mut out_of_order_attempts: Vec<(String, Vec<GradeHistoryAttempt>)> = Vec::new();

    let mut custom_table_index = 0usize;
    let mut got_student = false;
    let mut cgpa_found = false;

    let mut table_depth = 0usize;
    let mut mode = TableMode::None;

    // Outer row state (at table_depth == 1).
    let mut in_row = false;
    let mut row_attrs = Attrs::default();
    let mut td_start: Option<usize> = None;
    let mut cells = RowCells::new();

    // Nested attempt state (when inside `<tr class="tableContent" id="detailsView_...">`).
    let mut details_course: Option<Cow<'_, str>> = None;
    let mut details_attempts: Vec<GradeHistoryAttempt> = Vec::new();
    let mut in_nested_row = false;
    let mut nested_row_ok = false;
    let mut nested_td_start: Option<usize> = None;
    let mut nested_cells = RowCells::new();

    // Plain-table CGPA candidate tracking.
    let mut plain_has_marker = false;
    let mut plain_candidate: Option<GradeHistoryCgpa> = None;

    let flush_details =
        |details_course: &mut Option<Cow<'_, str>>,
         details_attempts: &mut Vec<GradeHistoryAttempt>,
         records: &mut Vec<GradeHistoryRecord>,
         out_of_order_attempts: &mut Vec<(String, Vec<GradeHistoryAttempt>)>| {
            if let Some(course_code) = details_course.take() {
                let attempts = std::mem::take(details_attempts);
                if let Some(last) = records.last_mut()
                    && last.course_code == course_code.as_ref()
                {
                    last.attempts = attempts;
                } else if let Some(entry) = out_of_order_attempts
                    .iter_mut()
                    .find(|(k, _)| k == course_code.as_ref())
                {
                    entry.1 = attempts;
                } else {
                    out_of_order_attempts.push((course_code.into_owned(), attempts));
                }
            }
        };

    let flush_nested_row =
        |nested_row_ok: bool,
         nested_cells: &RowCells<'_>,
         details_attempts: &mut Vec<GradeHistoryAttempt>| {
            if !nested_row_ok {
                return;
            }
            let nc = nested_cells.as_slice();
            if nc.len() < 7 {
                return;
            }
            details_attempts.push(GradeHistoryAttempt {
                course_code: word_cell(nc.first()),
                course_title: word_cell(nc.get(1)),
                course_type: word_cell(nc.get(2)),
                credits: word_cell(nc.get(3)),
                grade: word_cell(nc.get(4)),
                exam_month: word_cell(nc.get(5)),
                result_declared: word_cell(nc.get(6)),
            });
        };

    let flush_outer_row =
        |mode: TableMode,
         row_attrs: Attrs<'_>,
         cells: &RowCells<'_>,
         got_student: &mut bool,
         student: &mut GradeHistoryStudentInfo,
         records: &mut Vec<GradeHistoryRecord>,
         plain_has_marker: &mut bool,
         plain_candidate: &mut Option<GradeHistoryCgpa>| {
            let slice = cells.as_slice();
            match mode {
                TableMode::Student => {
                    if *got_student || !row_attrs.has_class("tableContent") {
                        return;
                    }
                    *got_student = true;
                    if slice.len() >= 10 {
                        *student = GradeHistoryStudentInfo {
                            reg_no: word_cell(slice.first()),
                            name: word_cell(slice.get(1)),
                            programme_branch: word_cell(slice.get(2)),
                            programme_mode: word_cell(slice.get(3)),
                            study_system: word_cell(slice.get(4)),
                            gender: word_cell(slice.get(5)),
                            year_joined: word_cell(slice.get(6)),
                            edu_status: word_cell(slice.get(7)),
                            school: word_cell(slice.get(8)),
                            campus: word_cell(slice.get(9)),
                        };
                    }
                }
                TableMode::Courses => {
                    if !row_attrs.has_class("tableContent")
                        || row_attrs.has("id")
                        || slice.len() < 9
                    {
                        return;
                    }
                    let serial = slice
                        .first()
                        .map_or(Cow::Borrowed(""), |c| word_text_cow(c));
                    if serial.parse::<u32>().is_err() {
                        return;
                    }
                    records.push(GradeHistoryRecord {
                        serial: serial.into_owned(),
                        course_code: word_cell(slice.get(1)),
                        course_title: word_cell(slice.get(2)),
                        course_type: word_cell(slice.get(3)),
                        credits: word_cell(slice.get(4)),
                        grade: word_cell(slice.get(5)),
                        exam_month: word_cell(slice.get(6)),
                        result_declared: word_cell(slice.get(7)),
                        course_distribution: word_cell(slice.get(8)),
                        attempts: Vec::new(),
                    });
                }
                TableMode::PlainCandidate => {
                    if !*plain_has_marker {
                        for &c in slice {
                            if c.contains("CGPA") || c.contains("Credits Registered") || {
                                let w = word_text_cow(c);
                                w.contains("CGPA") || w.contains("Credits Registered")
                            } {
                                *plain_has_marker = true;
                                break;
                            }
                        }
                    }
                    if plain_candidate.is_none() && slice.len() >= 11 {
                        let first = slice
                            .first()
                            .map_or(Cow::Borrowed(""), |c| word_text_cow(c));
                        if !first.eq_ignore_ascii_case("Credits Registered") {
                            *plain_candidate = Some(GradeHistoryCgpa {
                                credits_registered: first.into_owned(),
                                credits_earned: word_cell(slice.get(1)),
                                cgpa: word_cell(slice.get(2)),
                                s_grades: word_cell(slice.get(3)),
                                a_grades: word_cell(slice.get(4)),
                                b_grades: word_cell(slice.get(5)),
                                c_grades: word_cell(slice.get(6)),
                                d_grades: word_cell(slice.get(7)),
                                e_grades: word_cell(slice.get(8)),
                                f_grades: word_cell(slice.get(9)),
                                n_grades: word_cell(slice.get(10)),
                            });
                        }
                    }
                }
                TableMode::None | TableMode::Skip => {}
            }
        };

    for tok in Tags::new(html) {
        match tok {
            Tag::Start {
                name,
                attrs,
                start,
                after,
            } => {
                if name.len() == 5 && is_table(name) {
                    if table_depth == 0 {
                        table_depth = 1;
                        in_row = false;
                        td_start = None;
                        cells.clear();
                        plain_has_marker = false;
                        plain_candidate = None;

                        if attrs.has_class("customTable") {
                            mode = match custom_table_index {
                                0 => TableMode::Student,
                                1 => TableMode::Courses,
                                _ => TableMode::Skip,
                            };
                            custom_table_index += 1;
                        } else if !cgpa_found && attrs.has_class("table") {
                            mode = TableMode::PlainCandidate;
                        } else {
                            mode = TableMode::Skip;
                        }
                    } else {
                        table_depth += 1;
                    }
                    continue;
                }

                if table_depth == 0 || mode == TableMode::Skip {
                    continue;
                }

                if table_depth == 2 && details_course.is_some() {
                    match name.len() {
                        2 if is_tr(name) => {
                            if in_nested_row {
                                if let Some(s) = nested_td_start.take() {
                                    nested_cells.push(html.get(s..start).unwrap_or(""));
                                }
                                flush_nested_row(
                                    nested_row_ok,
                                    &nested_cells,
                                    &mut details_attempts,
                                );
                            }
                            in_nested_row = true;
                            nested_row_ok = attrs.has_class("tableContent-level1");
                            nested_td_start = None;
                            nested_cells.clear();
                        }
                        2 if in_nested_row && nested_row_ok && is_td(name) => {
                            if let Some(s) = nested_td_start.take() {
                                nested_cells.push(html.get(s..start).unwrap_or(""));
                            }
                            nested_td_start = Some(after);
                        }
                        2 if in_nested_row && nested_row_ok && is_th(name) => {
                            if let Some(s) = nested_td_start.take() {
                                nested_cells.push(html.get(s..start).unwrap_or(""));
                            }
                        }
                        _ => {}
                    }
                    continue;
                }

                if table_depth != 1 {
                    continue;
                }

                match name.len() {
                    2 if is_tr(name) => {
                        if in_row {
                            if details_course.is_some() {
                                flush_details(
                                    &mut details_course,
                                    &mut details_attempts,
                                    &mut records,
                                    &mut out_of_order_attempts,
                                );
                            } else {
                                if let Some(s) = td_start.take() {
                                    cells.push(html.get(s..start).unwrap_or(""));
                                }
                                flush_outer_row(
                                    mode,
                                    row_attrs,
                                    &cells,
                                    &mut got_student,
                                    &mut student,
                                    &mut records,
                                    &mut plain_has_marker,
                                    &mut plain_candidate,
                                );
                            }
                        }
                        in_row = true;
                        row_attrs = attrs;
                        td_start = None;
                        cells.clear();
                        if mode == TableMode::Courses
                            && attrs.has_class("tableContent")
                            && let Some(id) = attrs.get("id")
                            && let Some(code) = id.strip_prefix("detailsView_")
                        {
                            details_course = Some(match id {
                                Cow::Borrowed(b) => {
                                    Cow::Borrowed(b.strip_prefix("detailsView_").unwrap_or(""))
                                }
                                Cow::Owned(_) => Cow::Owned(code.to_owned()),
                            });
                            details_attempts.clear();
                        }
                    }
                    2 if in_row && details_course.is_none() && is_td(name) => {
                        if let Some(s) = td_start.take() {
                            cells.push(html.get(s..start).unwrap_or(""));
                        }
                        td_start = Some(after);
                    }
                    2 if in_row && details_course.is_none() && is_th(name) => {
                        if let Some(s) = td_start.take() {
                            cells.push(html.get(s..start).unwrap_or(""));
                        }
                    }
                    5 if in_row && is_table_section_tag(name) => {
                        if details_course.is_some() {
                            flush_details(
                                &mut details_course,
                                &mut details_attempts,
                                &mut records,
                                &mut out_of_order_attempts,
                            );
                        } else {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            flush_outer_row(
                                mode,
                                row_attrs,
                                &cells,
                                &mut got_student,
                                &mut student,
                                &mut records,
                                &mut plain_has_marker,
                                &mut plain_candidate,
                            );
                        }
                        in_row = false;
                    }
                    _ => {}
                }
            }
            Tag::End { name, start, .. } => {
                if table_depth == 0 {
                    continue;
                }
                if name.len() == 5 && is_table(name) {
                    if table_depth == 2 && details_course.is_some() && in_nested_row {
                        if let Some(s) = nested_td_start.take() {
                            nested_cells.push(html.get(s..start).unwrap_or(""));
                        }
                        flush_nested_row(nested_row_ok, &nested_cells, &mut details_attempts);
                        in_nested_row = false;
                    }
                    table_depth -= 1;
                    if table_depth == 0 {
                        if in_row {
                            if details_course.is_some() {
                                flush_details(
                                    &mut details_course,
                                    &mut details_attempts,
                                    &mut records,
                                    &mut out_of_order_attempts,
                                );
                            } else {
                                if let Some(s) = td_start.take() {
                                    cells.push(html.get(s..start).unwrap_or(""));
                                }
                                flush_outer_row(
                                    mode,
                                    row_attrs,
                                    &cells,
                                    &mut got_student,
                                    &mut student,
                                    &mut records,
                                    &mut plain_has_marker,
                                    &mut plain_candidate,
                                );
                            }
                            in_row = false;
                        }
                        if mode == TableMode::PlainCandidate
                            && plain_has_marker
                            && let Some(found) = plain_candidate.take()
                        {
                            cgpa = found;
                            cgpa_found = true;
                        }
                        mode = TableMode::None;
                        if custom_table_index >= 2 && cgpa_found {
                            break;
                        }
                    }
                    continue;
                }

                if mode == TableMode::Skip {
                    continue;
                }

                if table_depth == 2 && details_course.is_some() && in_nested_row {
                    match name.len() {
                        2 if nested_row_ok && is_td(name) => {
                            if let Some(s) = nested_td_start.take() {
                                nested_cells.push(html.get(s..start).unwrap_or(""));
                            }
                        }
                        2 if is_tr(name) => {
                            if let Some(s) = nested_td_start.take() {
                                nested_cells.push(html.get(s..start).unwrap_or(""));
                            }
                            flush_nested_row(nested_row_ok, &nested_cells, &mut details_attempts);
                            in_nested_row = false;
                        }
                        _ => {}
                    }
                    continue;
                }

                if table_depth != 1 || !in_row {
                    continue;
                }

                match name.len() {
                    2 if details_course.is_none() && is_td(name) => {
                        if let Some(s) = td_start.take() {
                            cells.push(html.get(s..start).unwrap_or(""));
                        }
                    }
                    2 if is_tr(name) => {
                        if details_course.is_some() {
                            flush_details(
                                &mut details_course,
                                &mut details_attempts,
                                &mut records,
                                &mut out_of_order_attempts,
                            );
                        } else {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            flush_outer_row(
                                mode,
                                row_attrs,
                                &cells,
                                &mut got_student,
                                &mut student,
                                &mut records,
                                &mut plain_has_marker,
                                &mut plain_candidate,
                            );
                        }
                        in_row = false;
                    }
                    5 if is_table_section_tag(name) => {
                        if details_course.is_some() {
                            flush_details(
                                &mut details_course,
                                &mut details_attempts,
                                &mut records,
                                &mut out_of_order_attempts,
                            );
                        } else {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            flush_outer_row(
                                mode,
                                row_attrs,
                                &cells,
                                &mut got_student,
                                &mut student,
                                &mut records,
                                &mut plain_has_marker,
                                &mut plain_candidate,
                            );
                        }
                        in_row = false;
                    }
                    _ => {}
                }
            }
        }
    }

    if in_nested_row && details_course.is_some() {
        if let Some(s) = nested_td_start.take() {
            nested_cells.push(html.get(s..html.len()).unwrap_or(""));
        }
        flush_nested_row(nested_row_ok, &nested_cells, &mut details_attempts);
    }
    if in_row {
        if details_course.is_some() {
            flush_details(
                &mut details_course,
                &mut details_attempts,
                &mut records,
                &mut out_of_order_attempts,
            );
        } else {
            if let Some(s) = td_start.take() {
                cells.push(html.get(s..html.len()).unwrap_or(""));
            }
            flush_outer_row(
                mode,
                row_attrs,
                &cells,
                &mut got_student,
                &mut student,
                &mut records,
                &mut plain_has_marker,
                &mut plain_candidate,
            );
        }
    }
    if mode == TableMode::PlainCandidate
        && plain_has_marker
        && let Some(found) = plain_candidate.take()
    {
        cgpa = found;
    }

    if !out_of_order_attempts.is_empty() {
        for record in &mut records {
            if let Some(pos) = out_of_order_attempts
                .iter()
                .position(|(code, _)| code == &record.course_code)
            {
                record.attempts = out_of_order_attempts.swap_remove(pos).1;
            }
        }
    }

    GradeHistoryData {
        student,
        records,
        cgpa,
        update_time: now_unix,
    }
}
