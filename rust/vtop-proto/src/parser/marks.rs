//! Continuous assessment marks.
//!
//! VTOP lists each course as a `tr.tableContent` row followed by another
//! `tr.tableContent` row whose first cell nests the course's mark rows.

use super::compact_cell;
use super::html::{for_each_row_cells, small_uint_string};
use crate::types::{MarksData, MarksRecord, MarksRecordEach};

fn course_row(cells: &[&str]) -> MarksRecord {
    let cell = |index: usize| compact_cell(cells.get(index));
    MarksRecord {
        serial: cell(0),
        coursecode: cell(2),
        coursetitle: cell(3),
        coursetype: cell(4),
        faculity: cell(6),
        slot: cell(7),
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

fn mark_rows(container: Option<&&str>) -> Vec<MarksRecordEach> {
    let Some(container) = container else {
        return Vec::new();
    };
    let mut rows = Vec::with_capacity(8);
    for_each_row_cells(container, |attrs, cells| {
        if !attrs.has_class("tableContent-level1") {
            return;
        }
        let cell = |index: usize| compact_cell(cells.get(index));
        rows.push(MarksRecordEach {
            serial: String::new(),
            markstitle: cell(1),
            maxmarks: cell(2),
            weightage: cell(3),
            status: cell(4),
            scoredmark: cell(5),
            weightagemark: cell(6),
            remark: cell(7),
        });
    });
    in_fixed_order(rows)
}

pub fn parse_marks(html: &str, sem: &str, now_unix: u64) -> MarksData {
    let mut records = Vec::with_capacity(8);
    let mut course: Option<MarksRecord> = None;
    let mut index = 0usize;

    for_each_row_cells(html, |attrs, cells| {
        if !attrs.has_class("tableContent") {
            return;
        }
        if index.is_multiple_of(2) {
            course = Some(course_row(cells));
        } else {
            let mut record = course.take().unwrap_or_else(|| course_row(&[]));
            record.marks = mark_rows(cells.first());
            records.push(record);
        }
        index += 1;
    });

    MarksData {
        records,
        semester_id: sem.to_string(),
        update_time: now_unix,
    }
}
