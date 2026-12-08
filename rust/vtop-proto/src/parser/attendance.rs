//! Attendance summary and per-class attendance detail.

use super::html::{Tag, Tags, find_header, for_each_row_all_cells, js_call_args, normalize_header};
use super::{compact_cell, compact_text};
use crate::types::{AttendanceData, AttendanceRecord, FullAttendanceData, FullAttendanceRecord};

/// Header texts naming one column: exact ones, then substrings.
type Labels = (&'static [&'static str], &'static [&'static str]);

/// The cell index of each field, `None` where the table has no such column.
type Columns<const N: usize> = [Option<usize>; N];

fn find_columns<const N: usize>(cells: &[&str], labels: &[Labels; N]) -> Columns<N> {
    let headers: Vec<String> = cells.iter().map(|cell| normalize_header(cell)).collect();
    labels.map(|(exact, contains)| find_header(&headers, exact, contains))
}

/// Whether every column that was found sits where `known` has it. Columns
/// VTOP words differently are not found, and do not count against it.
fn agrees<const N: usize>(found: &Columns<N>, known: &Columns<N>) -> bool {
    found
        .iter()
        .zip(known)
        .all(|(found, known)| found.is_none() || found == known)
}

/// Whether the row is long enough to hold every column.
fn reaches_all(cells: &[&str], columns: &[Option<usize>]) -> bool {
    columns.iter().flatten().all(|&index| index < cells.len())
}

fn column_text(cells: &[&str], column: Option<usize>) -> String {
    compact_cell(column.and_then(|index| cells.get(index)))
}

const DETAIL_CALLS: [&str; 2] = [
    "callStudentAttendanceDetailDisplay(",
    "processViewAttendanceDetail(",
];

/// Summary rows have at least this many cells, counting the detail link.
/// Rows with exactly this many have no FAT/CAT column.
const SUMMARY_MIN_CELLS: usize = 10;

const COURSE_NAME: usize = 2;
const COURSE_CODE: usize = 3;
const ATTENDED: usize = 5;
const FAT_CAT: usize = 8;

type SummaryColumns = Columns<10>;

/// In the order of [`SUMMARY_FULL`]. VTOP also words the course columns as
/// "Course Detail" (name) and "Class Detail" (code).
const SUMMARY_LABELS: [Labels; 10] = [
    (
        &["sl.no", "sl. no", "sl no", "s.no", "s. no", "sr.no", "#"],
        &["serial"],
    ),
    (&["category", "class group"], &["category", "class group"]),
    (
        &["course name", "course title", "course detail"],
        &["course name", "course title", "course detail"],
    ),
    (&["course code"], &["course code", "class detail"]),
    (&[], &["faculty"]),
    (&["attended classes", "classes attended"], &["attended"]),
    (&["total classes"], &["total"]),
    (
        &["attendance percentage", "percentage", "attendance %"],
        &["percentage", "attendance %"],
    ),
    (&[], &["fat"]),
    (&["debar status"], &["debar"]),
];

const SUMMARY_FULL: SummaryColumns = [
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
];

/// `columns` for a row that leaves the FAT/CAT cell out.
fn without_fat_cat(columns: SummaryColumns) -> SummaryColumns {
    let Some(fat_cat) = columns[FAT_CAT] else {
        return columns;
    };
    columns.map(|column| match column {
        Some(index) if index > fat_cat => Some(index - 1),
        Some(index) if index == fat_cat => None,
        _ => column,
    })
}

/// Where the summary table keeps its columns.
#[derive(Clone, Copy)]
enum SummaryLayout {
    /// VTOP's usual order; each row's width tells if it has a FAT/CAT cell.
    Usual,
    /// Moved or extra columns, read from a header row of `width` cells.
    Moved {
        columns: SummaryColumns,
        width: usize,
    },
}

impl SummaryLayout {
    /// The layout a column header row describes, `None` for any other row.
    fn from_header(cells: &[&str]) -> Option<Self> {
        let mut columns = find_columns(cells, &SUMMARY_LABELS);
        let attended = columns[ATTENDED]?;
        let course = columns[COURSE_CODE].or(columns[COURSE_NAME])?;
        if attended == course {
            // One cell of prose that mentions both.
            return None;
        }
        // "Debar Status (CAT/FAT)" is not the FAT/CAT column.
        let claims = columns.iter().filter(|c| **c == columns[FAT_CAT]).count();
        if claims > 1 {
            columns[FAT_CAT] = None;
        }
        let usual = agrees(&columns, &SUMMARY_FULL)
            || (cells.len() <= SUMMARY_MIN_CELLS
                && agrees(&columns, &without_fat_cat(SUMMARY_FULL)));
        Some(if usual {
            Self::Usual
        } else {
            Self::Moved {
                columns,
                width: cells.len(),
            }
        })
    }

    /// The columns of a data row whose detail link is in cell `link`.
    fn columns_for(self, cells: &[&str], link: usize) -> Option<SummaryColumns> {
        match self {
            Self::Usual => {
                if cells.len() < SUMMARY_MIN_CELLS {
                    return None;
                }
                // The link follows the data cells, so cells after it do not
                // count towards the row's width.
                let width = if link + 1 >= SUMMARY_MIN_CELLS {
                    link + 1
                } else {
                    cells.len()
                };
                Some(if width > SUMMARY_MIN_CELLS {
                    SUMMARY_FULL
                } else {
                    without_fat_cat(SUMMARY_FULL)
                })
            }
            Self::Moved { columns, width } => {
                let columns = if cells.len() + 1 == width {
                    without_fat_cat(columns)
                } else {
                    columns
                };
                reaches_all(cells, &columns).then_some(columns)
            }
        }
    }
}

/// Extracts `(course_id, course_type)` from a 4-argument attendance detail
/// `onclick` call such as
/// `callStudentAttendanceDetailDisplay('sem','regno','course','type')` or
/// `processViewAttendanceDetail('sem','regno','course','type')`.
fn detail_args_from_onclick(onclick: &str) -> Option<(String, String)> {
    let args = DETAIL_CALLS
        .iter()
        .find_map(|name| js_call_args(onclick, name))
        .or_else(|| {
            // Fallback for any renamed 4-arg handler in `onclick`, while still
            // ignoring other HTML attributes on the element.
            let open = onclick.find('(')?;
            let prefix = onclick.get(..=open)?;
            let parsed = js_call_args(onclick, prefix)?;
            (parsed.len() >= 4).then_some(parsed)
        })?;
    let mut tail = args.into_iter().skip(2);
    let course_id = tail.next()?;
    let course_type = tail.next()?;
    (!course_id.is_empty() && !course_type.is_empty()).then_some((course_id, course_type))
}

/// The cell holding the detail link, and `(course_id, course_type)` from its
/// `onclick` call.
fn detail_link(cells: &[&str]) -> Option<(usize, String, String)> {
    cells.iter().enumerate().rev().find_map(|(index, cell)| {
        for tok in Tags::new(cell) {
            if let Tag::Start { attrs, .. } = tok
                && let Some(onclick) = attrs.get("onclick")
                && let Some((course_id, course_type)) = detail_args_from_onclick(&onclick)
            {
                return Some((index, course_id, course_type));
            }
        }
        None
    })
}

pub fn parse_attendance(html: &str, sem: &str, now_unix: u64) -> AttendanceData {
    let mut records = Vec::with_capacity(10);
    let mut layout = SummaryLayout::Usual;
    for_each_row_all_cells(html, |_, cells, _| {
        let Some((link, course_id, course_type)) = detail_link(cells) else {
            if let Some(found) = SummaryLayout::from_header(cells) {
                layout = found;
            }
            return;
        };
        let Some(columns) = layout.columns_for(cells, link) else {
            return;
        };
        let [
            serial,
            category,
            course_name,
            course_code,
            faculty_detail,
            classes_attended,
            total_classes,
            attendance_percentage,
            fat_cat,
            debar_status,
        ] = columns.map(|column| column_text(cells, column));
        records.push(AttendanceRecord {
            serial,
            category,
            course_name,
            course_code,
            faculty_detail,
            classes_attended,
            total_classes,
            attendance_percentage,
            attendence_fat_cat: if columns[FAT_CAT].is_some() {
                fat_cat
            } else {
                "-".to_string()
            },
            debar_status,
            course_id,
            course_type,
        });
    });
    AttendanceData {
        records,
        semester_id: sem.to_string(),
        update_time: now_unix,
    }
}

type DetailColumns = Columns<6>;

/// In the order of [`DETAIL_USUAL`].
const DETAIL_LABELS: [Labels; 6] = [
    (
        &["sl.no", "sl. no", "sl no", "s.no", "s. no", "sr.no", "#"],
        &["serial"],
    ),
    (&["date", "attendance date", "class date"], &["date"]),
    (&["slot"], &["slot"]),
    (&["day / time", "day/time", "day"], &["day", "timing"]),
    (&["status", "attendance status"], &["status"]),
    (&["remark", "remarks"], &["remark"]),
];

const DETAIL_USUAL: DetailColumns = [Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)];

/// The columns a header row of the class list describes, `None` for any
/// other row.
fn detail_header(cells: &[&str]) -> Option<DetailColumns> {
    let columns = find_columns(cells, &DETAIL_LABELS);
    let [_, date, slot, day_time, status, _] = columns;
    let (date, status, class) = (date?, status?, slot.or(day_time)?);
    if date == status || date == class || status == class {
        return None;
    }
    Some(
        if cells.len() >= DETAIL_USUAL.len() && agrees(&columns, &DETAIL_USUAL) {
            DETAIL_USUAL
        } else {
            columns
        },
    )
}

/// "01-Jul-2026", "31-10-2026", "31/10/2026" or "2026-10-31".
fn is_date(text: &str) -> bool {
    let mut parts = text.trim().split(['-', '/', '.', ' ']);
    let (Some(first), Some(month), Some(last)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    is_number(first)
        && is_number(last)
        && (is_number(month) || crate::dates::parse_month_prefix_ci(month).is_some())
}

fn is_serial(text: &str) -> bool {
    let digits = text.trim().trim_end_matches('.');
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_class_status(text: &str) -> bool {
    ["present", "absent", "on duty", "od"]
        .iter()
        .any(|status| text.trim().eq_ignore_ascii_case(status))
}

pub fn parse_full_attendance(
    html: &str,
    sem: &str,
    course_id: &str,
    course_type: &str,
    now_unix: u64,
) -> FullAttendanceData {
    let mut records = Vec::with_capacity(32);
    let mut header: Option<DetailColumns> = None;
    for_each_row_all_cells(html, |_, cells, is_th_only| {
        let columns = header.unwrap_or(DETAIL_USUAL);
        if !is_th_only && reaches_all(cells, &columns) {
            let [serial, date, slot, day_time, status, remark] =
                columns.map(|column| column.and_then(|index| cells.get(index)).copied());
            let text = |cell: Option<&str>| cell.map_or_default(compact_text);
            let (serial, date, status) = (text(serial), text(date), text(status));
            // Above the column header, a numbered row may be the course's own
            // details, so there it also needs a class status.
            if is_date(&date)
                || (is_serial(&serial) && (header.is_some() || is_class_status(&status)))
            {
                records.push(FullAttendanceRecord {
                    serial,
                    date,
                    slot: text(slot),
                    day_time: text(day_time),
                    status,
                    remark: text(remark),
                });
                return;
            }
        }
        if let Some(found) = detail_header(cells) {
            header = Some(found);
        }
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

    const LINK: &str = r#"<a title="View, print, or save" onclick="processViewAttendanceDetail(&#39;S&#39;, &#39;R&#39;, &#39;C1&#39;, &#39;ETH&#39;);">View, all</a>"#;

    fn row(tag: &str, cells: &[&str]) -> String {
        let cells: String = cells
            .iter()
            .map(|cell| format!("<{tag}>{cell}</{tag}>"))
            .collect();
        format!("<tr>{cells}</tr>")
    }

    fn summary(rows: &[String]) -> Vec<AttendanceRecord> {
        parse_attendance(&format!("<table>{}</table>", rows.concat()), "S", 0).records
    }

    fn detail(rows: &[String]) -> Vec<FullAttendanceRecord> {
        let html = format!("<table>{}</table>", rows.concat());
        parse_full_attendance(&html, "S", "C", "T", 0).records
    }

    /// Checks every field of the one course the summary tests use.
    fn assert_course(record: &AttendanceRecord, fat_cat: &str) {
        let fields = [
            &record.serial,
            &record.category,
            &record.course_name,
            &record.course_code,
            &record.faculty_detail,
            &record.classes_attended,
            &record.total_classes,
            &record.attendance_percentage,
            &record.attendence_fat_cat,
            &record.debar_status,
            &record.course_id,
            &record.course_type,
        ];
        assert_eq!(
            fields,
            [
                "1", "Core", "DS", "CSE1", "Dr. A", "9", "10", "90%", fat_cat, "Ok", "C1", "ETH"
            ]
        );
    }

    #[test]
    fn rows_without_a_detail_link_are_skipped() {
        let html = "<table><tr><th>h</th></tr><tr><td>1</td><td>2</td><td>3</td><td>4</td><td>5</td>\
                    <td>6</td><td>7</td><td>8</td><td>9</td><td>no link</td></tr></table>";
        assert!(parse_attendance(html, "S", 0).records.is_empty());
    }

    #[test]
    fn summary_without_a_header_uses_the_usual_columns() {
        let full = [
            "1", "Core", "DS", "CSE1", "Dr. A", "9", "10", "90%", "7", "Ok", LINK,
        ];
        let no_fat_cat = [
            "1", "Core", "DS", "CSE1", "Dr. A", "9", "10", "90%", "Ok", LINK,
        ];
        let link_not_last = [
            "1", "Core", "DS", "CSE1", "Dr. A", "9", "10", "90%", "Ok", LINK, "a, b",
        ];
        let records = summary(&[
            row("td", &full),
            row("td", &no_fat_cat),
            row("td", &link_not_last),
        ]);
        assert_eq!(records.len(), 3);
        assert_course(&records[0], "7");
        assert_course(&records[1], "-");
        assert_course(&records[2], "-");
    }

    #[test]
    fn summary_follows_inserted_columns() {
        let header = [
            "<input type=checkbox> Select",
            "Sl.No.",
            "Category",
            "Course Name",
            "Course Code",
            "Faculty Detail",
            "Status",
            "Attended Classes",
            "Total Classes",
            "Attendance Percentage",
            "Attendance Fat Cat",
            "Debar Status",
            "View",
        ];
        let full = [
            "<input>", "1", "Core", "DS", "CSE1", "Dr. A", "Open", "9", "10", "90%", "7", "Ok",
            LINK,
        ];
        let no_fat_cat = [
            "<input>", "1", "Core", "DS", "CSE1", "Dr. A", "Open", "9", "10", "90%", "Ok", LINK,
        ];
        for tag in ["th", "td"] {
            let records = summary(&[
                row("td", &["Attended classes by course code"]),
                row(tag, &header),
                row("td", &full),
                row("td", &[""]),
                row("td", &no_fat_cat),
                row("td", &["Note: updated daily."]),
            ]);
            assert_eq!(records.len(), 2);
            assert_course(&records[0], "7");
            assert_course(&records[1], "-");
        }
    }

    #[test]
    fn summary_follows_reordered_columns_and_a_leading_link() {
        let records = summary(&[
            row(
                "th",
                &[
                    "View",
                    "Course Code",
                    "Course Title",
                    "Sl.No.",
                    "Category",
                    "Total Classes",
                    "Attended Classes",
                    "Percentage",
                    "Debar Status (CAT/FAT)",
                    "Faculty",
                ],
            ),
            row(
                "td",
                &[
                    LINK, "CSE1", "DS", "1", "Core", "10", "9", "90%", "Ok", "Dr. A",
                ],
            ),
        ]);
        assert_eq!(records.len(), 1);
        assert_course(&records[0], "-");
    }

    #[test]
    fn summary_reads_detail_worded_headers() {
        let usual = [
            "Sl.No.",
            "Class Group",
            "Course Detail",
            "Class Detail",
            "Faculty Detail",
            "Attended Classes",
            "Total Classes",
            "Attendance Percentage",
            "Debar Status",
            "Attendance View",
        ];
        let data = [
            "1", "Core", "DS", "CSE1", "Dr. A", "9", "10", "90%", "Ok", LINK,
        ];
        let records = summary(&[row("th", &usual), row("td", &data)]);
        assert_course(&records[0], "-");

        let records = summary(&[
            row("th", &[&["Select"], usual.as_slice()].concat()),
            row("td", &[&[""], data.as_slice()].concat()),
        ]);
        assert_course(&records[0], "-");
    }

    #[test]
    fn unfamiliar_header_wording_keeps_the_usual_columns() {
        let records = summary(&[
            row(
                "th",
                &[
                    "No",
                    "Group",
                    "Course Detail",
                    "Class",
                    "Teacher",
                    "Attended",
                    "Held",
                    "Share",
                    "Between exams",
                    "Eligibility",
                    "",
                ],
            ),
            row(
                "td",
                &[
                    "1", "Core", "DS", "CSE1", "Dr. A", "9", "10", "90%", "7", "Ok", LINK,
                ],
            ),
        ]);
        assert_course(&records[0], "7");
    }

    #[test]
    fn summary_reads_live_vtop_onclick_handler_and_renamed_handlers() {
        let live_link = r#"<a id="studentAttendanceDetilShow_0" onclick="javascript: callStudentAttendanceDetailDisplay('AP2026275','24MIC7076','AM_CSE1006_00200','ETH');" href="javascript:void(0);"><span title="Show, details"></span></a>"#;
        let renamed_link = r#"<button onclick="openAttendanceDetail('AP2026275','24MIC7076','AM_CSE1006_00200','ELA');">View</button>"#;
        let header = [
            "Sl.No.",
            "Class Group",
            "Course Detail",
            "Class Detail",
            "Faculty Detail",
            "Attended Classes",
            "Total Classes",
            "Attendance Percentage",
            "Debar Status",
            "Attendance Detail",
        ];
        let records = summary(&[
            row("td", &header),
            row(
                "td",
                &[
                    "1",
                    "General (Semester)",
                    "CSE1006 - Foundations",
                    "AP2026275000851 - C1 - 407",
                    "Dr. A - SCOPE",
                    "1",
                    "1",
                    "100%",
                    "-",
                    live_link,
                ],
            ),
            row(
                "td",
                &[
                    "2",
                    "General (Semester)",
                    "CSE1006 - Foundations Lab",
                    "AP2026275000894 - L45 - 409",
                    "Dr. B - SCOPE",
                    "1",
                    "1",
                    "100%",
                    "-",
                    renamed_link,
                ],
            ),
        ]);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].course_id, "AM_CSE1006_00200");
        assert_eq!(records[0].course_type, "ETH");
        assert_eq!(records[0].attendence_fat_cat, "-");
        assert_eq!(records[0].debar_status, "-");
        assert_eq!(records[1].course_id, "AM_CSE1006_00200");
        assert_eq!(records[1].course_type, "ELA");
    }

    #[test]
    fn detail_without_a_header_keeps_only_class_rows() {
        let records = detail(&[
            row("td", &["1", "CSE1", "Data Structures", "ETH", "Dr. A", "-"]),
            row(
                "td",
                &["1", "31-10-2026", "A1", "SAT / 08:00", "Present", ""],
            ),
            row("td", &["2", "-", "A1", "SUN / 08:00", "On Duty", "Club"]),
            row("td", &["Total", "2", "", "", "100%", ""]),
        ]);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].date, "31-10-2026");
        assert_eq!(records[1].remark, "Club");
    }

    #[test]
    fn detail_follows_moved_columns_past_banners_and_notes() {
        let header = ["", "Sl.No.", "Status", "Date", "Day / Time", "Type", "Slot"];
        for tag in ["th", "td"] {
            let records = detail(&[
                row("td", &["CSE1 - Data Structures"]),
                row("td", &["Faculty: Dr. A"]),
                row("td", &[""]),
                row("td", &["Semester: Fall"]),
                row(tag, &header),
                row("td", &["", "1", "Absent", "01-Jul-2026", "WED", "Th", "A1"]),
                row("td", &["", "", "", "", "", "", ""]),
                row(tag, &header),
                row("td", &["", "2", "Leave", "-", "THU", "Th", "B1"]),
                row("td", &["Note: posted daily", "", "", "", "", "", ""]),
            ]);
            assert_eq!(records.len(), 2);
            let first = &records[0];
            assert_eq!(
                [
                    &first.serial,
                    &first.date,
                    &first.slot,
                    &first.day_time,
                    &first.status,
                    &first.remark
                ],
                ["1", "01-Jul-2026", "A1", "WED", "Absent", ""]
            );
            assert_eq!(records[1].status, "Leave");
        }
    }

    #[test]
    fn detail_dates_are_told_from_other_text() {
        for date in ["01-Jul-2026", "31-10-2026", "31/10/2026", "2026-10-31"] {
            assert!(is_date(date), "{date}");
        }
        for text in ["", "-", "Date", "1-2", "CSE-2001-1", "1-ETH-2"] {
            assert!(!is_date(text), "{text}");
        }
    }
}
