//! Registered courses and the weekly timetable grid, plus the semester list
//! from the same page.

use std::borrow::Cow;

use super::compact_text;
use super::html::{
    Tag, Tags, compact_text_cow, find_first, first_text_node, for_each_element, for_each_row_cells,
    is_table, is_table_section_tag, is_td, is_th, is_tr, last_word, small_uint_string,
};
use crate::types::{
    ClassKind, SemesterData, SemesterInfo, TimetableCourse, TimetableData, TimetableSlot,
};

struct RegEntry {
    code: String,
    name: String,
    theory_faculty: Option<String>,
    lab_faculty: Option<String>,
    project_faculty: Option<String>,
    theory_credits: String,
    lab_credits: String,
    project_credits: String,
}

/// What the registration table says about each course.
struct Registration {
    courses: Vec<TimetableCourse>,
    by_code: Vec<RegEntry>,
}

impl Default for Registration {
    fn default() -> Self {
        Self {
            courses: Vec::with_capacity(10),
            by_code: Vec::with_capacity(8),
        }
    }
}

impl Registration {
    #[inline]
    fn lookup(&self, code: &str, kind: crate::CourseTypeKind) -> (&str, &str, &str) {
        if let Some(entry) = self.by_code.iter().find(|e| e.code == code) {
            let (faculty, credits) = match kind {
                crate::CourseTypeKind::Lab => (
                    entry.lab_faculty.as_deref().unwrap_or(""),
                    entry.lab_credits.as_str(),
                ),
                crate::CourseTypeKind::Project => (
                    entry.project_faculty.as_deref().unwrap_or(""),
                    entry.project_credits.as_str(),
                ),
                crate::CourseTypeKind::Theory => (
                    entry.theory_faculty.as_deref().unwrap_or(""),
                    entry.theory_credits.as_str(),
                ),
            };
            (entry.name.as_str(), faculty, credits)
        } else {
            ("", "", "")
        }
    }

    /// Reads a "CODE - Name (Type)" row with credits in cell 3 ("L T P J C")
    /// and faculty in cell 8.
    fn add_row(&mut self, cells: &[&str]) {
        let (Some(course), Some(credits), Some(faculty)) =
            (cells.get(2), cells.get(3), cells.get(8))
        else {
            return;
        };
        let course = compact_text_cow(course);
        let Some((code, rest)) = course.split_once('-') else {
            return;
        };
        if code.is_empty() || rest.is_empty() {
            return;
        }
        let code_str = code.trim();
        let (name_raw, type_raw) = rest.rsplit_once('(').unwrap_or(("", ""));
        let name_str = name_raw.trim();
        let type_str = type_raw.trim().trim_end_matches(')').trim();
        let course_kind = crate::classify_course_type(type_str);
        let credits = last_word(credits);

        if let Some(entry) = self.by_code.iter_mut().find(|e| e.code == code_str) {
            match course_kind {
                crate::CourseTypeKind::Lab => {
                    entry.lab_credits.clone_from(&credits);
                    if entry.lab_faculty.is_none() {
                        entry.lab_faculty = Some(compact_text(faculty));
                    }
                }
                crate::CourseTypeKind::Project => {
                    entry.project_credits.clone_from(&credits);
                    if entry.project_faculty.is_none() {
                        entry.project_faculty = Some(compact_text(faculty));
                    }
                }
                crate::CourseTypeKind::Theory => {
                    entry.theory_credits.clone_from(&credits);
                    if entry.theory_faculty.is_none() {
                        entry.theory_faculty = Some(compact_text(faculty));
                    }
                }
            }
        } else {
            let fac = compact_text(faculty);
            let mut entry = RegEntry {
                code: code_str.to_owned(),
                name: name_str.to_owned(),
                theory_faculty: None,
                lab_faculty: None,
                project_faculty: None,
                theory_credits: String::new(),
                lab_credits: String::new(),
                project_credits: String::new(),
            };
            match course_kind {
                crate::CourseTypeKind::Lab => {
                    entry.lab_faculty = Some(fac);
                    entry.lab_credits.clone_from(&credits);
                }
                crate::CourseTypeKind::Project => {
                    entry.project_faculty = Some(fac);
                    entry.project_credits.clone_from(&credits);
                }
                crate::CourseTypeKind::Theory => {
                    entry.theory_faculty = Some(fac);
                    entry.theory_credits.clone_from(&credits);
                }
            }
            self.by_code.push(entry);
        }

        if !self
            .courses
            .iter()
            .any(|known| known.course_code == code_str && known.course_type == type_str)
        {
            self.courses.push(TimetableCourse {
                course_code: code_str.to_owned(),
                name: name_str.to_owned(),
                course_type: type_str.to_owned(),
                credits,
            });
        }
    }
}

/// Start and end times for each grid column, for theory and lab rows.
struct ColumnTimes<'a> {
    theory: Vec<(Cow<'a, str>, Cow<'a, str>)>,
    lab: Vec<(Cow<'a, str>, Cow<'a, str>)>,
}

impl Default for ColumnTimes<'_> {
    fn default() -> Self {
        Self {
            theory: Vec::with_capacity(16),
            lab: Vec::with_capacity(16),
        }
    }
}

impl<'a> ColumnTimes<'a> {
    #[inline]
    fn for_kind(&self, kind: ClassKind) -> &[(Cow<'a, str>, Cow<'a, str>)] {
        match kind {
            ClassKind::Theory => &self.theory,
            ClassKind::Lab => &self.lab,
        }
    }
}

/// Reads one grid cell such as `A1-CSE2001-ETH-107-AB1-ALL`
/// (slot-code-type-room-block...). Free slots hold just the slot name.
fn grid_slot(
    text: &str,
    column: usize,
    day: &str,
    kind: ClassKind,
    registration: &Registration,
    times: &ColumnTimes<'_>,
) -> Option<TimetableSlot> {
    if text.len() <= 5 || column == 0 {
        return None;
    }
    let mut parts = text.split('-');
    let p0 = parts.next();
    let p1 = parts.next();
    let p2 = parts.next();
    let p3 = parts.next();
    let p4 = parts.next();
    let p5 = parts.next();
    let mut non_empty = usize::from(p0.is_some_and(|s| !s.is_empty()))
        + usize::from(p1.is_some_and(|s| !s.is_empty()))
        + usize::from(p2.is_some_and(|s| !s.is_empty()))
        + usize::from(p3.is_some_and(|s| !s.is_empty()))
        + usize::from(p4.is_some_and(|s| !s.is_empty()))
        + usize::from(p5.is_some_and(|s| !s.is_empty()));
    if non_empty <= 2 {
        for p in parts {
            if !p.is_empty() {
                non_empty += 1;
                if non_empty > 2 {
                    break;
                }
            }
        }
        if non_empty <= 2 {
            return None;
        }
    }
    let slot = p0.unwrap_or("").trim().to_owned();
    let course_code_raw = p1.unwrap_or("").trim();
    let course_type = p2.unwrap_or("").trim().to_owned();
    let room_no = p3.unwrap_or("").trim().to_owned();
    let block = match (p4, p5) {
        (Some(a), Some(b)) => {
            let mut s = String::with_capacity(a.len() + 1 + b.len());
            s.push_str(a);
            s.push(' ');
            s.push_str(b);
            s
        }
        (Some(a), None) => a.to_owned(),
        _ => String::new(),
    };
    let (start_time, end_time) = times.for_kind(kind).get(column).map_or_else(
        || (String::new(), String::new()),
        |(s, e)| (s.as_ref().to_owned(), e.as_ref().to_owned()),
    );
    let slot_kind = if kind == ClassKind::Lab {
        crate::CourseTypeKind::Lab
    } else {
        crate::classify_course_type(&course_type)
    };
    let (name, faculty, credits) = registration.lookup(course_code_raw, slot_kind);

    Some(TimetableSlot {
        serial: small_uint_string(column),
        day: day.to_owned(),
        slot,
        course_code: course_code_raw.to_owned(),
        course_type,
        room_no,
        block,
        start_time,
        end_time,
        name: name.to_owned(),
        kind,
        faculty: faculty.to_owned(),
        credits: credits.to_owned(),
    })
}

/// Accumulates grid rows as they stream in.
struct GridBuilder<'a> {
    times: ColumnTimes<'a>,
    slots: Vec<TimetableSlot>,
    day: Cow<'a, str>,
    row_index: usize,
}

impl Default for GridBuilder<'_> {
    fn default() -> Self {
        Self {
            times: ColumnTimes::default(),
            slots: Vec::with_capacity(32),
            day: Cow::Borrowed(""),
            row_index: 0,
        }
    }
}

impl<'a> GridBuilder<'a> {
    fn add_row(&mut self, all: &[&'a str], registration: &Registration) {
        if all.len() <= 6 {
            return;
        }
        let mut cells = all;
        if self.row_index.is_multiple_of(2)
            && let Some((first, rest)) = cells.split_first()
        {
            self.day = compact_text_cow(first);
            cells = rest;
        }
        match self.row_index {
            0 => {
                for cell in cells {
                    self.times
                        .theory
                        .push((compact_text_cow(cell), Cow::Borrowed("")));
                }
            }
            1 => {
                for (column, cell) in cells.iter().enumerate() {
                    if let Some(entry) = self.times.theory.get_mut(column) {
                        entry.1 = compact_text_cow(cell);
                    }
                }
            }
            2 => {
                for cell in cells {
                    self.times
                        .lab
                        .push((compact_text_cow(cell), Cow::Borrowed("")));
                }
            }
            3 => {
                for (column, cell) in cells.iter().enumerate() {
                    if let Some(entry) = self.times.lab.get_mut(column) {
                        entry.1 = compact_text_cow(cell);
                    }
                }
            }
            _ => {
                let kind = if !self.row_index.is_multiple_of(2) {
                    ClassKind::Lab
                } else {
                    ClassKind::Theory
                };
                for (column, cell) in cells.iter().enumerate().skip(1) {
                    if cell.len() <= 5 {
                        continue;
                    }
                    let text = compact_text_cow(cell);
                    if let Some(slot) =
                        grid_slot(&text, column, &self.day, kind, registration, &self.times)
                    {
                        self.slots.push(slot);
                    }
                }
            }
        }
        self.row_index += 1;
    }
}

/// Single-pass streaming parse of the first two `<tbody>` (or `<table>` when
/// `<tbody>` is omitted) sections.
pub fn parse_timetable(html: &str, sem: &str, now_unix: u64) -> TimetableData {
    let mut registration = Registration::default();
    let mut grid = GridBuilder::default();

    let has_explicit_tbody = html.contains("tbody") || html.contains("TBODY");
    let mut section_index = 0usize; // 1 = registration, 2 = grid
    let mut in_section = false;
    let mut in_row = false;
    let mut td_start: Option<usize> = None;
    let mut cells: [&str; 16] = [""; 16];
    let mut cell_len = 0usize;
    let mut overflow: Vec<&str> = Vec::new();

    fn push_cell<'a>(
        slice: &'a str,
        cells: &mut [&'a str; 16],
        cell_len: &mut usize,
        overflow: &mut Vec<&'a str>,
    ) {
        if !overflow.is_empty() {
            overflow.push(slice);
        } else if let Some(slot) = cells.get_mut(*cell_len) {
            *slot = slice;
            *cell_len += 1;
        } else {
            overflow.reserve(32);
            overflow.extend_from_slice(cells);
            overflow.push(slice);
        }
    }

    fn flush_row<'a>(
        section_index: usize,
        cells: &[&'a str; 16],
        cell_len: usize,
        overflow: &[&'a str],
        registration: &mut Registration,
        grid: &mut GridBuilder<'a>,
    ) {
        let slice = if !overflow.is_empty() {
            overflow
        } else {
            cells.get(..cell_len).unwrap_or(&[])
        };
        if section_index == 1 {
            if slice.len() > 8 {
                registration.add_row(slice);
            }
        } else if section_index == 2 {
            grid.add_row(slice, registration);
        }
    }

    for tok in Tags::new(html) {
        match tok {
            Tag::Start {
                name, start, after, ..
            } => {
                let is_section_open = if has_explicit_tbody {
                    name.len() == 5 && name.eq_ignore_ascii_case("tbody")
                } else {
                    is_table(name)
                };
                if is_section_open {
                    if in_row {
                        if let Some(s) = td_start.take() {
                            push_cell(
                                html.get(s..start).unwrap_or(""),
                                &mut cells,
                                &mut cell_len,
                                &mut overflow,
                            );
                        }
                        flush_row(
                            section_index,
                            &cells,
                            cell_len,
                            &overflow,
                            &mut registration,
                            &mut grid,
                        );
                        in_row = false;
                    }
                    section_index += 1;
                    if section_index > 2 {
                        break;
                    }
                    in_section = true;
                    continue;
                }
                if !in_section {
                    continue;
                }
                if is_tr(name) {
                    if in_row {
                        if let Some(s) = td_start.take() {
                            push_cell(
                                html.get(s..start).unwrap_or(""),
                                &mut cells,
                                &mut cell_len,
                                &mut overflow,
                            );
                        }
                        flush_row(
                            section_index,
                            &cells,
                            cell_len,
                            &overflow,
                            &mut registration,
                            &mut grid,
                        );
                    }
                    in_row = true;
                    td_start = None;
                    cell_len = 0;
                    overflow.clear();
                } else if in_row {
                    if is_td(name) {
                        if let Some(s) = td_start.take() {
                            push_cell(
                                html.get(s..start).unwrap_or(""),
                                &mut cells,
                                &mut cell_len,
                                &mut overflow,
                            );
                        }
                        td_start = Some(after);
                    } else if is_th(name) {
                        if let Some(s) = td_start.take() {
                            push_cell(
                                html.get(s..start).unwrap_or(""),
                                &mut cells,
                                &mut cell_len,
                                &mut overflow,
                            );
                        }
                    } else if is_table_section_tag(name) {
                        if let Some(s) = td_start.take() {
                            push_cell(
                                html.get(s..start).unwrap_or(""),
                                &mut cells,
                                &mut cell_len,
                                &mut overflow,
                            );
                        }
                        flush_row(
                            section_index,
                            &cells,
                            cell_len,
                            &overflow,
                            &mut registration,
                            &mut grid,
                        );
                        in_row = false;
                        in_section = false;
                    }
                }
            }
            Tag::End { name, start, .. } => {
                if !in_section {
                    continue;
                }
                let is_section_close = if has_explicit_tbody {
                    (name.len() == 5 && name.eq_ignore_ascii_case("tbody")) || is_table(name)
                } else {
                    is_table(name)
                };
                if is_section_close {
                    if in_row {
                        if let Some(s) = td_start.take() {
                            push_cell(
                                html.get(s..start).unwrap_or(""),
                                &mut cells,
                                &mut cell_len,
                                &mut overflow,
                            );
                        }
                        flush_row(
                            section_index,
                            &cells,
                            cell_len,
                            &overflow,
                            &mut registration,
                            &mut grid,
                        );
                        in_row = false;
                    }
                    in_section = false;
                    if section_index >= 2 {
                        break;
                    }
                } else if in_row {
                    if is_td(name) {
                        if let Some(s) = td_start.take() {
                            push_cell(
                                html.get(s..start).unwrap_or(""),
                                &mut cells,
                                &mut cell_len,
                                &mut overflow,
                            );
                        }
                    } else if is_tr(name) {
                        if let Some(s) = td_start.take() {
                            push_cell(
                                html.get(s..start).unwrap_or(""),
                                &mut cells,
                                &mut cell_len,
                                &mut overflow,
                            );
                        }
                        flush_row(
                            section_index,
                            &cells,
                            cell_len,
                            &overflow,
                            &mut registration,
                            &mut grid,
                        );
                        in_row = false;
                    }
                }
            }
        }
    }

    if in_section && in_row {
        if let Some(s) = td_start.take() {
            push_cell(
                html.get(s..html.len()).unwrap_or(""),
                &mut cells,
                &mut cell_len,
                &mut overflow,
            );
        }
        flush_row(
            section_index,
            &cells,
            cell_len,
            &overflow,
            &mut registration,
            &mut grid,
        );
    }

    // Fallback when `html` contained "tbody" only in text/comments, not as a tag.
    if has_explicit_tbody && section_index == 0 {
        let mut table_idx = 0usize;
        for_each_element(
            html,
            |tag, _| is_table(tag),
            |table| {
                table_idx += 1;
                if table_idx == 1 {
                    for_each_row_cells(table.inner, |_, row_cells| {
                        if row_cells.len() > 8 {
                            registration.add_row(row_cells);
                        }
                    });
                } else if table_idx == 2 {
                    for_each_row_cells(table.inner, |_, row_cells| {
                        grid.add_row(row_cells, &registration);
                    });
                }
            },
        );
    }

    TimetableData {
        slots: grid.slots,
        courses: registration.courses,
        semester_id: sem.to_string(),
        update_time: now_unix,
    }
}

/// The semester picker on the timetable page. The first option is the
/// "choose" placeholder.
pub fn parse_semid_timetable(html: &str, now_unix: u64) -> SemesterData {
    let mut semesters = Vec::new();
    if let Some(select) = find_first(html, |tag, attrs| {
        tag.len() == 6
            && tag.eq_ignore_ascii_case("select")
            && attrs.eq_attr("name", "semesterSubId")
    }) {
        let mut option_index = 0usize;
        for_each_element(
            select.inner,
            |tag, _| tag.len() == 6 && tag.eq_ignore_ascii_case("option"),
            |option| {
                let current = option_index;
                option_index += 1;
                if current == 0 {
                    return;
                }
                let Some(id) = option.attrs.get("value") else {
                    return;
                };
                let Some(name) = first_text_node(option.inner) else {
                    return;
                };
                semesters.push(SemesterInfo {
                    id: id.trim().to_string(),
                    name: name.trim().replace("- AMR", ""),
                });
            },
        );
    }
    SemesterData {
        semesters,
        update_time: now_unix,
    }
}

#[cfg(test)]
mod tests {
    use super::parse_timetable;
    use crate::types::ClassKind;

    #[test]
    fn timetable_keeps_component_credit_values() {
        let registration_row = |course_type: &str, credit_line: &str| {
            format!(
                "<tr><td>1</td><td>General</td><td>CSE4007 - Digital Image Processing ({course_type})</td><td>{credit_line}</td><td>-</td><td>Regular</td><td>1</td><td>B2</td><td>Faculty</td><td>Active</td></tr>"
            )
        };
        let cells = |first: &str| {
            format!(
                "<tr><td>{first}</td><td></td><td></td><td></td><td></td><td></td><td></td><td></td><td></td></tr>"
            )
        };
        let html = format!(
            "<table><tbody>{}{}</tbody></table><table><tbody>{}{}{}{}<tr><td>MON</td><td></td><td>B2-CSE4007-ETH-315-CB-X-Y</td><td></td><td></td><td></td><td></td><td></td><td></td></tr><tr><td>MON</td><td>L25-CSE4007-ELA-101-CB-X-Y</td><td></td><td></td><td></td><td></td><td></td><td></td></tr></tbody></table>",
            registration_row("Embedded Theory", "3 0 0 0 3.0"),
            registration_row("Embedded Lab", "0 0 2 0 1.0"),
            cells("08:00"),
            cells("08:50"),
            cells("09:00"),
            cells("10:40"),
        );

        let timetable = parse_timetable(&html, "AP2026", 0);
        let theory = timetable
            .slots
            .iter()
            .find(|slot| slot.kind == ClassKind::Theory)
            .expect("theory slot");
        let lab = timetable
            .slots
            .iter()
            .find(|slot| slot.kind == ClassKind::Lab)
            .expect("lab slot");

        assert_eq!(theory.credits, "3.0");
        assert_eq!(lab.credits, "1.0");
        assert_eq!(timetable.courses.len(), 2);
        assert_eq!(timetable.courses[0].credits, "3.0");
        assert_eq!(timetable.courses[1].credits, "1.0");
    }

    #[test]
    fn embedded_project_row_does_not_overwrite_theory_credits_or_faculty() {
        let registration_row = |course_type: &str, credit_line: &str, faculty: &str| {
            format!(
                "<tr><td>1</td><td>General</td><td>CSE4006 - Deep Learning ({course_type})</td><td>{credit_line}</td><td>-</td><td>Regular</td><td>1</td><td>D1</td><td>{faculty}</td><td>Active</td></tr>"
            )
        };
        let cells = |first: &str| {
            format!(
                "<tr><td>{first}</td><td></td><td></td><td></td><td></td><td></td><td></td><td></td><td></td></tr>"
            )
        };
        for project_first in [false, true] {
            let theory_row =
                registration_row("Embedded Theory", "3 0 0 0 3.0", "Bileesh P Babu - SCOPE");
            let project_row =
                registration_row("Embedded Project", "0 0 0 4 1.0", "Project Guide - SCOPE");
            let (first_row, second_row) = if project_first {
                (&project_row, &theory_row)
            } else {
                (&theory_row, &project_row)
            };
            let html = format!(
                "<table><tbody>{first_row}{second_row}</tbody></table><table><tbody>{}{}{}{}<tr><td>TUE</td><td></td><td>D1-CSE4006-ETH-526-CB-ALL</td><td></td><td></td><td></td><td></td><td></td><td></td></tr><tr><td>TUE</td><td></td><td></td><td></td><td></td><td></td><td></td><td></td></tr></tbody></table>",
                cells("12:00"),
                cells("12:50"),
                cells("14:00"),
                cells("15:40"),
            );
            let timetable = parse_timetable(&html, "AP2026", 0);
            let theory = timetable
                .slots
                .iter()
                .find(|slot| slot.course_code == "CSE4006" && slot.kind == ClassKind::Theory)
                .expect("theory slot");
            assert_eq!(theory.credits, "3.0", "project_first={project_first}");
            assert_eq!(
                theory.faculty, "Bileesh P Babu - SCOPE",
                "project_first={project_first}"
            );
            assert_eq!(timetable.courses.len(), 2);
        }
    }

    #[test]
    fn timetable_preserves_parentheses_in_course_titles() {
        let html = "<table><tbody><tr><td>1</td><td>General</td><td>CSE1001 - Programming (Python) (Embedded Theory)</td><td>3 0 0 0 3.0</td><td>-</td><td>Regular</td><td>1</td><td>A1</td><td>Faculty</td><td>Active</td></tr></tbody></table><table><tbody></tbody></table>";
        let timetable = parse_timetable(html, "AP2026", 0);
        assert_eq!(timetable.courses.len(), 1);
        assert_eq!(timetable.courses[0].name, "Programming (Python)");
        assert_eq!(timetable.courses[0].course_type, "Embedded Theory");
    }
}
