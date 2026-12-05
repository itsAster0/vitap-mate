//! Attendance summary and per-class attendance detail.

use super::html::{decode_entities, for_each_row_cells};
use super::{compact_cell, compact_text};
use crate::types::{AttendanceData, AttendanceRecord, FullAttendanceData, FullAttendanceRecord};

/// Summary rows have at least this many cells; the last holds the detail
/// link. Rows with exactly this many have no FAT/CAT column.
const SUMMARY_MIN_CELLS: usize = 10;

fn strip_single_quotes(s: &str) -> String {
    let trimmed = s.trim_matches('\'');
    if !trimmed.contains('\'') {
        return trimmed.to_owned();
    }
    let mut out = String::with_capacity(trimmed.len());
    for part in trimmed.split('\'') {
        out.push_str(part);
    }
    out
}

/// Pulls `(course_id, course_type)` out of the detail link's
/// `processViewAttendanceDetail('sem','regno','course','type')` call.
fn detail_link_args(cell_html: &str) -> Option<(String, String)> {
    let decoded = decode_entities(cell_html);
    let mut args = decoded.split(',');
    let course_id = strip_single_quotes(args.nth(2)?);
    let course_type = strip_single_quotes(args.next()?.split(')').next()?);
    Some((course_id, course_type))
}

fn summary_row(cells: &[&str]) -> Option<AttendanceRecord> {
    if cells.len() < SUMMARY_MIN_CELLS {
        return None;
    }
    let (course_id, course_type) = detail_link_args(cells.last()?)?;
    let has_fat_cat = cells.len() > SUMMARY_MIN_CELLS;
    let mut values = cells.iter();
    let mut next = || compact_cell(values.next());
    Some(AttendanceRecord {
        serial: next(),
        category: next(),
        course_name: next(),
        course_code: next(),
        faculty_detail: next(),
        classes_attended: next(),
        total_classes: next(),
        attendance_percentage: next(),
        attendence_fat_cat: if has_fat_cat { next() } else { "-".to_string() },
        debar_status: next(),
        course_id,
        course_type,
    })
}

pub fn parse_attendance(html: &str, sem: &str, now_unix: u64) -> AttendanceData {
    let mut records = Vec::with_capacity(10);
    let mut row_index = 0usize;
    for_each_row_cells(html, |_, cells| {
        if row_index >= 1
            && let Some(record) = summary_row(cells)
        {
            records.push(record);
        }
        row_index += 1;
    });
    AttendanceData {
        records,
        semester_id: sem.to_string(),
        update_time: now_unix,
    }
}

/// The detail page starts with course, faculty and column header rows.
const DETAIL_HEADER_ROWS: usize = 3;

pub fn parse_full_attendance(
    html: &str,
    sem: &str,
    course_id: &str,
    course_type: &str,
    now_unix: u64,
) -> FullAttendanceData {
    let mut records = Vec::with_capacity(32);
    let mut row_index = 0usize;
    for_each_row_cells(html, |_, cells| {
        if row_index >= DETAIL_HEADER_ROWS
            && let [serial, date, slot, day_time, status, remark, ..] = cells
        {
            records.push(FullAttendanceRecord {
                serial: compact_text(serial),
                date: compact_text(date),
                slot: compact_text(slot),
                day_time: compact_text(day_time),
                status: compact_text(status),
                remark: compact_text(remark),
            });
        }
        row_index += 1;
    });
    FullAttendanceData {
        records,
        semester_id: sem.to_string(),
        update_time: now_unix,
        course_id: course_id.to_string(),
        course_type: course_type.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_without_a_detail_link_are_skipped() {
        let html = "<table><tr><th>h</th></tr><tr><td>1</td><td>2</td><td>3</td><td>4</td><td>5</td>\
                    <td>6</td><td>7</td><td>8</td><td>9</td><td>no link</td></tr></table>";
        assert!(parse_attendance(html, "S", 0).records.is_empty());
    }
}
