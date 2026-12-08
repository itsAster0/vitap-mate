//! Exam schedule, grouped by exam (CAT1, FAT, ...).

use super::html::{find_header, for_each_row_all_cells, normalize_header};
use super::{compact_cell, compact_text};
use crate::types::{ExamScheduleData, ExamScheduleRecord, PerExamScheduleRecord};

/// Without a column header, unmarked one-cell rows this early are page
/// banners, not exam names.
const BANNER_ROWS: usize = 2;

/// Rows with no more cells than this name the next exam group.
const TITLE_MAX_CELLS: usize = 2;

const FIELDS: usize = 13;
const COURSE_CODE: usize = 1;
const EXAM_DATE: usize = 6;
const VENUE: usize = 10;

/// The cell index of each field, `None` where the table has no such column.
type Columns = [Option<usize>; FIELDS];

/// Header texts naming each column (exact ones, then substrings), in the
/// order of [`USUAL`].
const LABELS: [(&[&str], &[&str]); FIELDS] = [
    (
        &["s.no", "s. no", "sl.no", "sl. no", "sl no", "sr.no", "#"],
        &["serial"],
    ),
    (&["course code"], &["course code"]),
    (
        &["course title", "course name"],
        &["course title", "course name"],
    ),
    (&["course type", "type"], &["course type"]),
    (&["class id"], &["class id"]),
    (&["slot"], &["slot"]),
    (&["exam date", "date"], &["exam date"]),
    (&["exam session", "session"], &["session"]),
    (&["reporting time"], &["reporting"]),
    (&["exam time", "time"], &["exam time"]),
    (&["venue"], &["venue"]),
    (&["seat location"], &["seat loc", "location"]),
    (&["seat no", "seat number"], &["seat no", "seat num"]),
];

/// VTOP's usual order, also used when the page has no column header.
const USUAL: Columns = [
    Some(0),
    Some(1),
    Some(2),
    Some(3),
    Some(4),
    Some(5),
    Some(6),
    Some(7),
    Some(8),
    Some(9),
    Some(10),
    Some(11),
    Some(12),
];

/// The columns a header row describes, `None` for any other row.
fn header_columns(cells: &[&str]) -> Option<Columns> {
    if cells.len() <= TITLE_MAX_CELLS {
        return None;
    }
    let headers: Vec<String> = cells.iter().map(|cell| normalize_header(cell)).collect();
    let columns = LABELS.map(|(exact, contains)| find_header(&headers, exact, contains));
    let code = columns[COURSE_CODE]?;
    if code == columns[EXAM_DATE].or(columns[VENUE])? {
        // One cell of prose that mentions both.
        return None;
    }
    // A column VTOP words differently is not found; while the others have not
    // moved, it has not either.
    let unmoved = cells.len() >= FIELDS
        && columns
            .iter()
            .zip(&USUAL)
            .all(|(found, usual)| found.is_none() || found == usual);
    Some(if unmoved { USUAL } else { columns })
}

fn record(cells: &[&str], columns: &Columns) -> Option<ExamScheduleRecord> {
    if columns.iter().flatten().any(|&index| index >= cells.len()) {
        return None;
    }
    let [
        serial,
        course_code,
        course_name,
        course_type,
        course_id,
        slot,
        exam_date,
        exam_session,
        reporting_time,
        exam_time,
        venue,
        seat_location,
        seat_no,
    ] = columns.map(|column| compact_cell(column.and_then(|index| cells.get(index))));
    if course_code.is_empty() && course_name.is_empty() {
        // A spacer or footer padded to the table's width.
        return None;
    }
    Some(ExamScheduleRecord {
        serial,
        slot,
        course_name,
        course_code,
        course_type,
        course_id,
        exam_date,
        exam_session,
        reporting_time,
        exam_time,
        venue,
        seat_location,
        seat_no,
    })
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// "Note: ...", "* Notes ..." or "Total ...".
fn is_footer(title: &str) -> bool {
    let title = title.trim_start_matches(['*', ' ']);
    starts_with_ignore_case(title, "note") || starts_with_ignore_case(title, "total")
}

/// "CAT1", "CAT - II", "FAT", but not "Category".
fn is_exam_name(title: &str) -> bool {
    (starts_with_ignore_case(title, "cat") || starts_with_ignore_case(title, "fat"))
        && !title
            .chars()
            .nth(3)
            .is_some_and(|next| next.is_alphabetic())
}

pub fn parse_schedule(html: &str, sem: &str, now_unix: u64) -> ExamScheduleData {
    let mut has_header = false;
    for_each_row_all_cells(html, |_, cells, _| {
        has_header = has_header || header_columns(cells).is_some();
    });

    let mut exams: Vec<PerExamScheduleRecord> = Vec::new();
    let mut columns = USUAL;
    let mut in_table = false;
    let mut row_index = 0usize;
    for_each_row_all_cells(html, |attrs, cells, is_th_only| {
        in_table = in_table || (!has_header && row_index >= BANNER_ROWS);
        row_index += 1;
        if let Some(found) = header_columns(cells) {
            columns = found;
            in_table = true;
            return;
        }
        let is_group_row = attrs.has_class("panelHead-secondary");
        if is_th_only && !is_group_row {
            return;
        }
        if cells.len() <= TITLE_MAX_CELLS {
            let Some(title) = cells
                .iter()
                .map(|cell| compact_text(cell))
                .find(|text| !text.is_empty())
            else {
                return;
            };
            if !is_footer(&title) && (in_table || is_group_row || is_exam_name(&title)) {
                exams.push(PerExamScheduleRecord {
                    exam_type: title,
                    records: Vec::new(),
                });
            }
        } else if !attrs.has_class("tableHeader")
            && let Some(record) = record(cells, &columns)
        {
            in_table = true;
            if exams.is_empty() {
                // A record before any group title: keep it in an unnamed group.
                exams.push(PerExamScheduleRecord {
                    exam_type: String::new(),
                    records: Vec::new(),
                });
            }
            if let Some(group) = exams.last_mut() {
                group.records.push(record);
            }
        }
    });

    ExamScheduleData {
        exams,
        semester_id: sem.to_string(),
        update_time: now_unix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: [&str; 13] = [
        "S.No.",
        "Course Code",
        "Course Title",
        "Course Type",
        "Class ID",
        "Slot",
        "Exam Date",
        "Exam Session",
        "Reporting Time",
        "Exam Time",
        "Venue",
        "Seat Location",
        "Seat No.",
    ];
    const EXAM: [&str; 13] = [
        "1", "CSE1", "DS", "ETH", "AP1", "A1", "10-Aug", "FN", "09:15", "09:30", "AB1", "R2", "14",
    ];

    fn row(open: &str, tag: &str, cells: &[&str]) -> String {
        let cells: String = cells
            .iter()
            .map(|cell| format!("<{tag}>{cell}</{tag}>"))
            .collect();
        format!("<{open}>{cells}</tr>")
    }

    fn td(cells: &[&str]) -> String {
        row("tr", "td", cells)
    }

    fn group(title: &str) -> String {
        row("tr class='panelHead-secondary'", "td", &[title])
    }

    fn parse(rows: &[String]) -> Vec<PerExamScheduleRecord> {
        parse_schedule(&format!("<table>{}</table>", rows.concat()), "S", 0).exams
    }

    /// Each group's name and how many exams it has.
    fn groups(exams: &[PerExamScheduleRecord]) -> Vec<(&str, usize)> {
        exams
            .iter()
            .map(|exam| (exam.exam_type.as_str(), exam.records.len()))
            .collect()
    }

    fn assert_exam(record: &ExamScheduleRecord) {
        let fields = [
            &record.serial,
            &record.course_code,
            &record.course_name,
            &record.course_type,
            &record.course_id,
            &record.slot,
            &record.exam_date,
            &record.exam_session,
            &record.reporting_time,
            &record.exam_time,
            &record.venue,
            &record.seat_location,
            &record.seat_no,
        ];
        assert_eq!(fields, EXAM);
    }

    #[test]
    fn follows_inserted_columns() {
        let widen = |cells: &[&'static str; 13], first, middle| {
            let mut cells = cells.to_vec();
            cells.insert(6, middle);
            cells.insert(0, first);
            cells
        };
        let header = widen(&HEADER, "Select", "Mode");
        let exam = widen(&EXAM, "<input type='checkbox'>", "Offline");
        for header in [
            row("tr", "th", &header),
            row("tr class='tableHeader'", "td", &header),
        ] {
            let exams = parse(&[header, group("CAT1"), td(&exam)]);
            assert_eq!(groups(&exams), [("CAT1", 1)]);
            assert_exam(&exams[0].records[0]);
        }
    }

    #[test]
    fn follows_reordered_columns_and_repeated_headers() {
        let reverse = |cells: &[&'static str; 13]| {
            let mut cells = *cells;
            cells.reverse();
            cells
        };
        let exams = parse(&[
            group("CAT1"),
            td(&HEADER),
            td(&EXAM),
            group("FAT"),
            td(&reverse(&HEADER)),
            td(&reverse(&EXAM)),
        ]);
        assert_eq!(groups(&exams), [("CAT1", 1), ("FAT", 1)]);
        assert_exam(&exams[0].records[0]);
        assert_exam(&exams[1].records[0]);
    }

    #[test]
    fn a_missing_column_reads_as_empty() {
        let exams = parse(&[td(&HEADER[..12]), td(&["CAT1"]), td(&EXAM[..12])]);
        assert_eq!(exams[0].records[0].seat_location, "R2");
        assert_eq!(exams[0].records[0].seat_no, "");
    }

    #[test]
    fn unfamiliar_header_wording_keeps_the_usual_columns() {
        let mut header = HEADER;
        header[4] = "Class Nbr";
        header[12] = "Place";
        let exams = parse(&[td(&header), td(&["CAT1"]), td(&EXAM)]);
        assert_exam(&exams[0].records[0]);
    }

    #[test]
    fn banner_spacer_and_note_rows_are_not_groups() {
        let mut total = [""; 13];
        total[0] = "Total";
        let exams = parse(&[
            td(&["Exam Schedule"]),
            td(&["Fall Semester"]),
            td(&["22BCE0000"]),
            td(&[""]),
            td(&HEADER),
            td(&["&nbsp;"]),
            group("CAT1"),
            td(&EXAM),
            td(&[""; 13]),
            td(&["", "FAT"]),
            td(&EXAM),
            td(&total),
            td(&["Total", "2"]),
            td(&["<b>Note:</b> carry your ID card"]),
            td(&["* Note : be on time"]),
        ]);
        assert_eq!(groups(&exams), [("CAT1", 1), ("FAT", 1)]);
    }

    #[test]
    fn without_a_header_the_usual_columns_are_used() {
        let exams = parse(&[td(&["CAT1"]), td(&EXAM), td(&["Re-exam"]), td(&EXAM)]);
        assert_eq!(groups(&exams), [("CAT1", 1), ("Re-exam", 1)]);
        assert_exam(&exams[0].records[0]);

        let exams = parse(&[td(&EXAM)]);
        assert_eq!(groups(&exams), [("", 1)]);
        assert_exam(&exams[0].records[0]);
    }

    #[test]
    fn exam_names_are_told_from_other_text() {
        for name in ["CAT1", "CAT - II", "cat-2", "FAT"] {
            assert!(is_exam_name(name), "{name}");
        }
        for text in ["", "Category", "Fatal", "é", "Exam Schedule"] {
            assert!(!is_exam_name(text), "{text}");
        }
    }
}
