//! Continuous assessment marks.
//!
//! VTOP lists each course as an outer table row followed by a row whose cell
//! nests the course's mark table. Detection is purely structural (nested
//! `<table>` vs header vs numeric-serial course row) so missing mark tables,
//! banner rows, renamed CSS classes, or shifted columns never throw rows out
//! of phase.

use super::compact_cell;
use super::html::{
    Tag, Tags, find_header, for_each_row_all_cells, is_table, normalize_header, small_uint_string,
};
use crate::types::{MarksData, MarksRecord, MarksRecordEach};

#[derive(Clone, Copy)]
struct CourseCols {
    serial: usize,
    course_code: usize,
    course_title: usize,
    course_type: Option<usize>,
    faculty: Option<usize>,
    slot: Option<usize>,
}

impl Default for CourseCols {
    fn default() -> Self {
        Self {
            serial: 0,
            course_code: 2,
            course_title: 3,
            course_type: Some(4),
            faculty: Some(6),
            slot: Some(7),
        }
    }
}

impl CourseCols {
    fn from_headers(headers: &[String]) -> Option<Self> {
        let course_code = find_header(headers, &["course code"], &["course code"])?;
        let course_title = find_header(
            headers,
            &["course title", "course name"],
            &["course title", "course name"],
        )?;
        let defaults = Self::default();
        let serial = find_header(
            headers,
            &[
                "sl.no", "sl. no", "sl no", "s.no", "s no", "sno", "serial", "#",
            ],
            &["sl.no", "sl no", "serial"],
        );
        let course_type = find_header(headers, &["course type"], &["course type"]);
        let faculty = find_header(
            headers,
            &["faculty", "faculty detail", "faculty name", "faculity"],
            &["faculty", "faculity"],
        );
        let slot = find_header(headers, &["slot"], &["slot"]);

        let used = [
            serial,
            Some(course_code),
            Some(course_title),
            course_type,
            faculty,
            slot,
        ];
        Some(Self {
            serial: serial.unwrap_or(defaults.serial),
            course_code,
            course_title,
            course_type: or_unused(course_type, 4, &used),
            faculty: or_unused(faculty, 6, &used),
            slot: or_unused(slot, 7, &used),
        })
    }
}

#[derive(Clone, Copy)]
struct MarkCols {
    serial: usize,
    mark_title: usize,
    max_mark: Option<usize>,
    weightage: Option<usize>,
    status: Option<usize>,
    scored_mark: Option<usize>,
    weightage_mark: Option<usize>,
    remark: Option<usize>,
}

impl Default for MarkCols {
    fn default() -> Self {
        Self {
            serial: 0,
            mark_title: 1,
            max_mark: Some(2),
            weightage: Some(3),
            status: Some(4),
            scored_mark: Some(5),
            weightage_mark: Some(6),
            remark: Some(7),
        }
    }
}

impl MarkCols {
    fn from_headers(headers: &[String]) -> Option<Self> {
        let mark_title = find_header(
            headers,
            &["mark title", "marks title", "title"],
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
        let serial = find_header(
            headers,
            &[
                "sl.no", "sl. no", "sl no", "s.no", "s no", "sno", "serial", "#",
            ],
            &["sl.no", "sl no", "serial"],
        );
        let remark = find_header(headers, &["remark", "remarks"], &["remark"]);

        let used = [
            serial,
            Some(mark_title),
            max_mark,
            weightage,
            status,
            scored_mark,
            weightage_mark,
            remark,
        ];
        Some(Self {
            serial: serial.unwrap_or(defaults.serial),
            mark_title,
            max_mark: or_unused(max_mark, 2, &used),
            weightage: or_unused(weightage, 3, &used),
            status: or_unused(status, 4, &used),
            scored_mark: or_unused(scored_mark, 5, &used),
            weightage_mark: or_unused(weightage_mark, 6, &used),
            remark: or_unused(remark, 7, &used),
        })
    }
}

fn or_unused(found: Option<usize>, fallback: usize, used: &[Option<usize>]) -> Option<usize> {
    found.or_else(|| (!used.contains(&Some(fallback))).then_some(fallback))
}

fn opt_cell(cells: &[&str], index: Option<usize>) -> String {
    index.map_or_default(|i| compact_cell(cells.get(i)))
}

fn contains_table(cell: &str) -> bool {
    Tags::new(cell).any(|tok| matches!(tok, Tag::Start { name, .. } if is_table(name)))
}

fn course_row(cells: &[&str], cols: CourseCols) -> MarksRecord {
    MarksRecord {
        serial: compact_cell(cells.get(cols.serial)),
        coursecode: compact_cell(cells.get(cols.course_code)),
        coursetitle: compact_cell(cells.get(cols.course_title)),
        coursetype: opt_cell(cells, cols.course_type),
        faculity: opt_cell(cells, cols.faculty),
        slot: opt_cell(cells, cols.slot),
        marks: Vec::new(),
    }
}

/// Compares two strings in natural order: "Experiment-2" before
/// "Experiment-10", case ignored — without allocating keys.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        return natural_cmp_ascii(a.as_bytes(), b.as_bytes());
    }
    natural_cmp_unicode(a, b)
}

fn natural_cmp_ascii(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    let mut i = 0usize;
    let mut j = 0usize;
    loop {
        match (a.get(i).copied(), b.get(j).copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ab), Some(bb)) => {
                let a_dig = ab.is_ascii_digit();
                let b_dig = bb.is_ascii_digit();
                match (a_dig, b_dig) {
                    (true, false) => return std::cmp::Ordering::Less,
                    (false, true) => return std::cmp::Ordering::Greater,
                    (true, true) => {
                        let na = take_u64_bytes(a, &mut i);
                        let nb = take_u64_bytes(b, &mut j);
                        let ord = na.cmp(&nb);
                        if ord != std::cmp::Ordering::Equal {
                            return ord;
                        }
                    }
                    (false, false) => {
                        let ord = ab.to_ascii_lowercase().cmp(&bb.to_ascii_lowercase());
                        if ord != std::cmp::Ordering::Equal {
                            return ord;
                        }
                        i += 1;
                        j += 1;
                    }
                }
            }
        }
    }
}

fn take_u64_bytes(bytes: &[u8], pos: &mut usize) -> u64 {
    let mut val: u64 = 0;
    let mut overflow = false;
    while let Some(&b) = bytes.get(*pos) {
        if !b.is_ascii_digit() {
            break;
        }
        *pos += 1;
        if !overflow {
            let d = u64::from(b - b'0');
            if let Some(next) = val.checked_mul(10).and_then(|v| v.checked_add(d)) {
                val = next;
            } else {
                overflow = true;
            }
        }
    }
    if overflow { u64::MAX } else { val }
}

fn natural_cmp_unicode(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ac), Some(bc)) => {
                let a_dig = ac.is_ascii_digit();
                let b_dig = bc.is_ascii_digit();
                match (a_dig, b_dig) {
                    (true, false) => return std::cmp::Ordering::Less,
                    (false, true) => return std::cmp::Ordering::Greater,
                    (true, true) => {
                        let na = take_u64(&mut ai);
                        let nb = take_u64(&mut bi);
                        let ord = na.cmp(&nb);
                        if ord != std::cmp::Ordering::Equal {
                            return ord;
                        }
                    }
                    (false, false) => {
                        let ord = cmp_text_run(&mut ai, &mut bi);
                        if ord != std::cmp::Ordering::Equal {
                            return ord;
                        }
                    }
                }
            }
        }
    }
}

fn take_u64(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u64 {
    let mut val: u64 = 0;
    let mut overflow = false;
    while let Some(&c) = chars.peek() {
        if !c.is_ascii_digit() {
            break;
        }
        chars.next();
        if !overflow {
            let d = u64::from(c as u8 - b'0');
            if let Some(next) = val.checked_mul(10).and_then(|v| v.checked_add(d)) {
                val = next;
            } else {
                overflow = true;
            }
        }
    }
    if overflow { u64::MAX } else { val }
}

fn cmp_text_run(
    ai: &mut std::iter::Peekable<std::str::Chars<'_>>,
    bi: &mut std::iter::Peekable<std::str::Chars<'_>>,
) -> std::cmp::Ordering {
    loop {
        let a_next = ai.peek().copied().filter(|c| !c.is_ascii_digit());
        let b_next = bi.peek().copied().filter(|c| !c.is_ascii_digit());
        match (a_next, b_next) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ac), Some(bc)) => {
                ai.next();
                bi.next();
                let ord = if ac.is_ascii() && bc.is_ascii() {
                    ac.to_ascii_lowercase().cmp(&bc.to_ascii_lowercase())
                } else {
                    ac.to_lowercase().cmp(bc.to_lowercase())
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// VTOP lists a course's marks in a different order from one fetch to the
/// next; a fixed order keeps the data (and its hash) the same when nothing
/// changed. Rows are numbered again in that order.
pub fn in_fixed_order(mut marks: Vec<MarksRecordEach>) -> Vec<MarksRecordEach> {
    if marks.len() > 1 {
        marks.sort_by(|a, b| {
            natural_cmp(&a.markstitle, &b.markstitle)
                .then_with(|| natural_cmp(&a.maxmarks, &b.maxmarks))
                .then_with(|| natural_cmp(&a.weightage, &b.weightage))
                .then_with(|| a.scoredmark.cmp(&b.scoredmark))
                .then_with(|| a.status.cmp(&b.status))
                .then_with(|| a.remark.cmp(&b.remark))
        });
    }
    for (index, mark) in marks.iter_mut().enumerate() {
        mark.serial = small_uint_string(index + 1);
    }
    marks
}

fn mark_rows(container: &str) -> Vec<MarksRecordEach> {
    let mut rows = Vec::with_capacity(8);
    let mut cols = MarkCols::default();

    for_each_row_all_cells(container, |attrs, cells, is_th_only| {
        if cells.is_empty() {
            return;
        }
        let headers: Vec<String> = cells.iter().map(|c| normalize_header(c)).collect();
        if let Some(detected) = MarkCols::from_headers(&headers) {
            cols = detected;
            return;
        }
        if is_th_only || attrs.has_class("tableHeader-level1") || attrs.has_class("tableHeader") {
            return;
        }
        if cells.len() < 3 {
            return;
        }
        let serial = compact_cell(cells.get(cols.serial));
        if serial.parse::<u32>().is_err() {
            return;
        }
        let markstitle = compact_cell(cells.get(cols.mark_title));
        if markstitle.is_empty() {
            return;
        }
        rows.push(MarksRecordEach {
            serial: String::new(),
            markstitle,
            maxmarks: opt_cell(cells, cols.max_mark),
            weightage: opt_cell(cells, cols.weightage),
            status: opt_cell(cells, cols.status),
            scoredmark: opt_cell(cells, cols.scored_mark),
            weightagemark: opt_cell(cells, cols.weightage_mark),
            remark: opt_cell(cells, cols.remark),
        });
    });

    in_fixed_order(rows)
}

pub fn parse_marks(html: &str, sem: &str, now_unix: u64) -> MarksData {
    let mut records: Vec<MarksRecord> = Vec::with_capacity(8);
    let mut cols = CourseCols::default();

    for_each_row_all_cells(html, |attrs, cells, is_th_only| {
        if cells.is_empty() {
            return;
        }
        if let Some(nested_cell) = cells.iter().copied().find(|cell| contains_table(cell)) {
            let parsed_marks = mark_rows(nested_cell);
            if records.is_empty() {
                records.push(course_row(&[], cols));
            }
            if let Some(last) = records.last_mut() {
                if last.marks.is_empty() {
                    last.marks = parsed_marks;
                } else {
                    last.marks.extend(parsed_marks);
                    last.marks = in_fixed_order(std::mem::take(&mut last.marks));
                }
            }
            return;
        }

        let headers: Vec<String> = cells.iter().map(|c| normalize_header(c)).collect();
        if let Some(detected) = CourseCols::from_headers(&headers) {
            cols = detected;
            return;
        }
        if is_th_only || attrs.has_class("tableHeader") {
            return;
        }
        if cells.len() < 4 {
            return;
        }
        let serial = compact_cell(cells.get(cols.serial));
        if serial.parse::<u32>().is_err() {
            return;
        }
        let coursecode = compact_cell(cells.get(cols.course_code));
        let coursetitle = compact_cell(cells.get(cols.course_title));
        if coursecode.is_empty() && coursetitle.is_empty() {
            return;
        }

        records.push(course_row(cells, cols));
    });

    MarksData {
        records,
        semester_id: sem.to_string(),
        update_time: now_unix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_nested_marks_row_and_banner_do_not_shift_phase() {
        let html = r#"
        <table class="customTable">
          <tr class="tableHeader">
            <td>Sl.No.</td><td>Class Nbr</td><td>Course Code</td><td>Course Title</td>
            <td>Course Type</td><td>Course System</td><td>Faculty</td><td>Slot</td><td>Course Mode</td>
          </tr>
          <tr><td colspan="9">Notice: Marks are provisional</td></tr>
          <tr class="tableContent">
            <td>1</td><td>C1</td><td>CSE1001</td><td>Intro to CS</td>
            <td>Theory Only</td><td>CBCS</td><td>Dr. Alpha</td><td>A1</td><td>Regular</td>
          </tr>
          <!-- Course 1 intentionally has NO nested marks row -->
          <tr class="tableContent">
            <td>2</td><td>C2</td><td>CSE2001</td><td>Data Structures</td>
            <td>Embedded Theory</td><td>CBCS</td><td>Dr. Beta</td><td>B1</td><td>Regular</td>
          </tr>
          <tr class="tableContent"><td colspan="9">Extra banner before marks</td></tr>
          <tr class="tableContent">
            <td colspan="9">
              <TABLE class="customTable-level1">
                <tr class="tableHeader-level1">
                  <td>Sl.No.</td><td>Mark Title</td><td>Max. Mark</td><td>Weightage %</td>
                  <td>Status</td><td>Scored Mark</td><td>Weightage Mark</td><td>Remark</td>
                </tr>
                <tr class="tableContent-level1">
                  <td>1</td><td>CAT-1</td><td>50</td><td>15</td><td>Present</td><td>42</td><td>12.60</td><td>OK</td>
                </tr>
              </TABLE>
            </td>
          </tr>
          <tr class="tableContent">
            <td>3</td><td>C3</td><td>MAT1001</td><td>Calculus</td>
            <td>Theory Only</td><td>CBCS</td><td>Dr. Gamma</td><td>C1</td><td>Regular</td>
          </tr>
        </table>"#;

        let data = parse_marks(html, "AP2026271", 42);
        assert_eq!(data.records.len(), 3);
        assert_eq!(data.records[0].coursecode, "CSE1001");
        assert!(data.records[0].marks.is_empty());

        assert_eq!(data.records[1].coursecode, "CSE2001");
        assert_eq!(data.records[1].marks.len(), 1);
        assert_eq!(data.records[1].marks[0].markstitle, "CAT-1");
        assert_eq!(data.records[1].marks[0].scoredmark, "42");
        assert_eq!(data.records[1].marks[0].remark, "OK");

        assert_eq!(data.records[2].coursecode, "MAT1001");
        assert!(data.records[2].marks.is_empty());
    }

    #[test]
    fn renamed_or_dropped_css_classes_still_parse() {
        let html = r#"
        <table>
          <thead>
            <tr>
              <th>Sl.No.</th><th>Class Nbr</th><th>Course Code</th><th>Course Title</th>
              <th>Course Type</th><th>Course System</th><th>Faculty</th><th>Slot</th>
            </tr>
          </thead>
          <tbody>
            <tr class="course-row-v2">
              <td>1</td><td>C1</td><td>ECE1001</td><td>Circuits</td>
              <td>Theory Only</td><td>CBCS</td><td>Prof. Ohm</td><td>D1</td>
            </tr>
            <tr class="nested-marks-v2">
              <td colspan="8">
                <table>
                  <thead>
                    <tr>
                      <th>Sl.No.</th><th>Mark Title</th><th>Max. Mark</th><th>Weightage %</th>
                      <th>Status</th><th>Scored Mark</th><th>Weightage Mark</th><th>Remark</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr class="mark-item">
                      <td>1</td><td>Quiz 1</td><td>10</td><td>10</td><td>Present</td><td>9</td><td>9.00</td><td>Nice</td>
                    </tr>
                    <tr>
                      <td></td><td>Total</td><td>10</td><td>10</td><td></td><td>9</td><td>9.00</td><td></td>
                    </tr>
                    <tr>
                      <td>2</td><td></td><td>10</td><td>10</td><td>Present</td><td>0</td><td>0</td><td></td>
                    </tr>
                  </tbody>
                </table>
              </td>
            </tr>
          </tbody>
        </table>"#;

        let data = parse_marks(html, "S", 0);
        assert_eq!(data.records.len(), 1);
        assert_eq!(data.records[0].coursecode, "ECE1001");
        assert_eq!(data.records[0].faculity, "Prof. Ohm");
        assert_eq!(data.records[0].slot, "D1");
        assert_eq!(data.records[0].marks.len(), 1);
        assert_eq!(data.records[0].marks[0].markstitle, "Quiz 1");
        assert_eq!(data.records[0].marks[0].weightagemark, "9.00");
        assert_eq!(data.records[0].marks[0].remark, "Nice");
    }

    #[test]
    fn inserted_and_reordered_columns_in_outer_and_nested_tables() {
        let html = r#"
        <table>
          <tr class="tableHeader">
            <td>Slot</td><td>Course Title</td><td>Extra</td><td>Course Code</td>
            <td>Faculty</td><td>Course Type</td><td>Sl.No.</td>
          </tr>
          <tr>
            <td>G1+TG1</td><td>Operating Systems</td><td>ignored</td><td>CSE3001</td>
            <td>Dr. Kernel</td><td>Embedded Theory</td><td>1</td>
          </tr>
          <tr>
            <td colspan="7">
              <table>
                <tr>
                  <th>Remark</th><th>Weightage Mark</th><th>Scored Mark</th><th>Status</th>
                  <th>Extra Col</th><th>Weightage %</th><th>Max. Mark</th><th>Mark Title</th><th>Sl.No.</th>
                </tr>
                <tr>
                  <td>Top</td><td>14.00</td><td>47</td><td>Present</td>
                  <td>x</td><td>15</td><td>50</td><td>CAT-2</td><td>1</td>
                </tr>
              </table>
            </td>
          </tr>
        </table>"#;

        let data = parse_marks(html, "S", 0);
        assert_eq!(data.records.len(), 1);
        let rec = &data.records[0];
        assert_eq!(rec.serial, "1");
        assert_eq!(rec.coursecode, "CSE3001");
        assert_eq!(rec.coursetitle, "Operating Systems");
        assert_eq!(rec.coursetype, "Embedded Theory");
        assert_eq!(rec.faculity, "Dr. Kernel");
        assert_eq!(rec.slot, "G1+TG1");
        assert_eq!(rec.marks.len(), 1);
        let m = &rec.marks[0];
        assert_eq!(m.serial, "1");
        assert_eq!(m.markstitle, "CAT-2");
        assert_eq!(m.maxmarks, "50");
        assert_eq!(m.weightage, "15");
        assert_eq!(m.status, "Present");
        assert_eq!(m.scoredmark, "47");
        assert_eq!(m.weightagemark, "14.00");
        assert_eq!(m.remark, "Top");
    }

    #[test]
    fn orphan_nested_table_creates_placeholder_and_malformed_html_does_not_panic() {
        let orphan = r#"
        <table>
          <tr>
            <td>
              <table>
                <tr><td>1</td><td>Lab 1</td><td>20</td><td>10</td><td>Present</td><td>18</td><td>9.0</td><td></td></tr>
              </table>
            </td>
          </tr>
        </table>"#;
        let data = parse_marks(orphan, "S", 0);
        assert_eq!(data.records.len(), 1);
        assert_eq!(data.records[0].coursecode, "");
        assert_eq!(data.records[0].marks.len(), 1);
        assert_eq!(data.records[0].marks[0].markstitle, "Lab 1");

        for bad in ["", "<table", "<tr><td><table", "<tr><td>1</td><td"] {
            let _ = parse_marks(bad, "S", 0);
        }
    }
}
