//! Grade history: student details, every course attempt and the CGPA table.
//!
//! Tables and columns are recognised by their header labels, not by CSS class
//! or order, so extra notice tables and moved columns do not shift the data.
//! Tables without a header row are read by position after the whole page was
//! searched.

use super::html::{
    Attrs, find_header, for_each_element, for_each_element_while, for_each_row_all_cells, is_table,
    normalize_header, word_text_cow,
};
use super::word_cell;
use crate::types::{
    GradeHistoryAttempt, GradeHistoryCgpa, GradeHistoryData, GradeHistoryRecord,
    GradeHistoryStudentInfo,
};

/// A column's normalized header labels: exact ones, then substrings to try
/// among the headers no other column claimed exactly.
type Field = (&'static [&'static str], &'static [&'static str]);

/// The cell index of each field; `None` reads as empty.
type Columns<const N: usize> = [Option<usize>; N];

const STUDENT: [Field; 10] = [
    (
        &["reg.no", "reg. no", "reg no"],
        &[
            "reg.no",
            "reg. no",
            "reg no",
            "register n",
            "registration n",
        ],
    ),
    (&["name", "student name"], &["student name", "name of"]),
    (
        &[
            "programme / branch",
            "programme/branch",
            "programme",
            "branch",
        ],
        &["branch", "program"],
    ),
    (&["mode", "programme mode", "program mode"], &["mode"]),
    (&["system", "study system"], &["system"]),
    (&["gender", "sex"], &["gender"]),
    (&["year joined"], &["joined", "joining"]),
    (&["status", "edu. status", "edu status"], &["status"]),
    (&["school"], &["school"]),
    (&["campus"], &["campus"]),
];

const CODE: Field = (&["course code"], &["course code"]);
const TITLE: Field = (&["course title"], &["title", "course name"]);
const TYPE: Field = (&["course type"], &["type"]);
const CREDITS: Field = (&["credits"], &["credit"]);
// No bare "grade" substring: "Grade Point" is a different column.
const GRADE: Field = (
    &["grade"],
    &["letter grade", "final grade", "grade obtained"],
);
const EXAM_MONTH: Field = (&["exam month"], &["month"]);
const RESULT: Field = (&["result declared", "result declared on"], &["result"]);

const COURSE: [Field; 9] = [
    (
        &["sl.no", "sl. no", "sl no", "s.no", "s. no", "s no", "#"],
        &["serial", "sl.no", "sl. no"],
    ),
    CODE,
    TITLE,
    TYPE,
    CREDITS,
    GRADE,
    EXAM_MONTH,
    RESULT,
    (&["course distribution"], &["distribution"]),
];

const ATTEMPT: [Field; 7] = [CODE, TITLE, TYPE, CREDITS, GRADE, EXAM_MONTH, RESULT];

const CGPA: [Field; 11] = [
    (&["credits registered"], &["credits registered"]),
    (&["credits earned"], &["credits earned"]),
    (&["cgpa"], &["cgpa"]),
    (&["s", "s grade", "s grades"], &[]),
    (&["a", "a grade", "a grades"], &[]),
    (&["b", "b grade", "b grades"], &[]),
    (&["c", "c grade", "c grades"], &[]),
    (&["d", "d grade", "d grades"], &[]),
    (&["e", "e grade", "e grades"], &[]),
    (&["f", "f grade", "f grades"], &[]),
    (&["n", "n grade", "n grades"], &[]),
];

/// Finds each field's column by its label.
fn label_columns<const N: usize>(headers: &[String], fields: &[Field; N]) -> Columns<N> {
    let mut free = headers.to_vec();
    let mut columns = [None; N];
    for exact_pass in [true, false] {
        for (column, &(exact, contains)) in columns.iter_mut().zip(fields) {
            if column.is_some() {
                continue;
            }
            *column = if exact_pass {
                find_header(&free, exact, &[])
            } else {
                find_header(&free, &[], contains)
            };
            if let Some(claimed) = column.and_then(|i| free.get_mut(i)) {
                claimed.clear();
            }
        }
    }
    columns
}

/// Gives fields with an unknown label their usual position, but only while
/// every known label is at its own: otherwise columns moved and it would guess.
fn fill_unlabelled<const N: usize>(mut columns: Columns<N>, width: usize) -> Columns<N> {
    let unmoved = columns
        .iter()
        .enumerate()
        .all(|(i, column)| column.is_none_or(|c| c == i));
    if unmoved {
        for (i, column) in columns.iter_mut().enumerate().take(width) {
            *column = Some(i);
        }
    }
    columns
}

fn positional<const N: usize>() -> Columns<N> {
    std::array::from_fn(Some)
}

/// The text of each field, or `None` when the row is too short to be data.
fn read_fields<const N: usize>(cells: &[&str], columns: &Columns<N>) -> Option<[String; N]> {
    let last = columns.iter().flatten().max()?;
    (cells.len() > *last).then(|| columns.map(|c| word_cell(c.and_then(|i| cells.get(i)))))
}

fn has_digit(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit())
}

fn has_letter(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_alphabetic())
}

enum Layout {
    Student(Columns<10>),
    Courses(Columns<9>),
    Cgpa(Columns<11>),
}

#[derive(Default)]
struct Page {
    student: Option<GradeHistoryStudentInfo>,
    records: Vec<GradeHistoryRecord>,
    /// Attempts whose details row does not directly follow its course.
    detached_attempts: Vec<(String, Vec<GradeHistoryAttempt>)>,
    cgpa: Option<GradeHistoryCgpa>,
}

impl Page {
    fn is_complete(&self) -> bool {
        self.student.is_some() && !self.records.is_empty() && self.cgpa.is_some()
    }

    /// The table a header row belongs to, among those still missing.
    fn layout_of(&self, cells: &[&str]) -> Option<Layout> {
        if cells.len() < 2 {
            return None;
        }
        let headers: Vec<String> = cells.iter().map(|c| normalize_header(c)).collect();
        let width = headers.len();

        if self.records.is_empty() {
            let columns = label_columns(&headers, &COURSE);
            let [_, code, _, _, credits, grade, month, _, _] = columns;
            if code.is_some() && grade.is_some() && credits.or(month).is_some() {
                return Some(Layout::Courses(fill_unlabelled(columns, width)));
            }
        }
        if self.student.is_none() {
            let columns = label_columns(&headers, &STUDENT);
            let [reg_no, _, programme, _, _, _, _, _, school, campus] = columns;
            if reg_no.is_some() && programme.or(school).or(campus).is_some() {
                return Some(Layout::Student(fill_unlabelled(columns, width)));
            }
        }
        if self.cgpa.is_none() {
            let columns = label_columns(&headers, &CGPA);
            let [registered, _, cgpa, ..] = columns;
            // A second label, so a notice that mentions the CGPA is not a header.
            if registered.or(cgpa).is_some() && columns.iter().flatten().count() >= 2 {
                return Some(Layout::Cgpa(fill_unlabelled(columns, width)));
            }
        }
        None
    }

    /// Reads a table that names its columns; `false` when it has no known header.
    fn read_labelled(&mut self, table: &str) -> bool {
        let mut layout = None;
        for_each_row_all_cells(table, |attrs, cells, th_only| match &layout {
            Some(layout) => self.read_row(layout, attrs, cells, th_only),
            None => layout = self.layout_of(cells),
        });
        layout.is_some()
    }

    fn read_positional(&mut self, table: &str, layout: &Layout) {
        for_each_row_all_cells(table, |attrs, cells, th_only| {
            self.read_row(layout, attrs, cells, th_only);
        });
    }

    fn read_row(&mut self, layout: &Layout, attrs: Attrs<'_>, cells: &[&str], th_only: bool) {
        if let Layout::Courses(_) = layout
            && let Some(id) = attrs.get("id")
            && let Some(code) = id.strip_prefix("detailsView_")
        {
            self.add_attempts(code, parse_attempts(cells));
            return;
        }
        if th_only {
            return;
        }
        match layout {
            Layout::Student(columns) if self.student.is_none() => {
                self.student = read_fields(cells, columns)
                    // The length tells a registration number from a serial.
                    .filter(|[reg_no, ..]| has_digit(reg_no) && reg_no.len() > 4)
                    .map(student_info);
            }
            Layout::Courses(columns) => self.records.extend(
                read_fields(cells, columns)
                    .filter(|[serial, code, ..]| serial.parse::<u32>().is_ok() && has_letter(code))
                    .map(course_record),
            ),
            Layout::Cgpa(columns) if self.cgpa.is_none() => {
                self.cgpa = read_fields(cells, columns)
                    .filter(|[registered, earned, cgpa, ..]| {
                        !has_letter(registered)
                            && !has_letter(earned)
                            && [registered, earned, cgpa].into_iter().any(|s| has_digit(s))
                    })
                    .map(cgpa_summary);
            }
            Layout::Student(_) | Layout::Cgpa(_) => {}
        }
    }

    fn add_attempts(&mut self, code: &str, attempts: Vec<GradeHistoryAttempt>) {
        if let Some(last) = self.records.last_mut()
            && last.course_code == code
        {
            last.attempts = attempts;
        } else if let Some(entry) = self.detached_attempts.iter_mut().find(|(c, _)| c == code) {
            entry.1 = attempts;
        } else {
            self.detached_attempts.push((code.to_owned(), attempts));
        }
    }
}

/// The attempt tables nested in a `detailsView_<course>` row.
fn parse_attempts(cells: &[&str]) -> Vec<GradeHistoryAttempt> {
    let mut attempts = Vec::new();
    for cell in cells {
        for_each_element(
            cell,
            |tag, _| is_table(tag),
            |table| {
                let mut columns = positional();
                let mut has_header = false;
                for_each_row_all_cells(table.inner, |_, cells, th_only| {
                    if !has_header {
                        let headers: Vec<String> =
                            cells.iter().map(|c| normalize_header(c)).collect();
                        let labelled = label_columns(&headers, &ATTEMPT);
                        let [code, _, _, _, grade, _, _] = labelled;
                        if code.is_some() && grade.is_some() {
                            columns = fill_unlabelled(labelled, headers.len());
                            has_header = true;
                            return;
                        }
                    }
                    if !th_only {
                        attempts.extend(
                            read_fields(cells, &columns)
                                .filter(|[code, ..]| has_letter(code) && has_digit(code))
                                .map(course_attempt),
                        );
                    }
                });
            },
        );
    }
    attempts
}

fn student_info(fields: [String; 10]) -> GradeHistoryStudentInfo {
    let [
        reg_no,
        name,
        programme_branch,
        programme_mode,
        study_system,
        gender,
        year_joined,
        edu_status,
        school,
        campus,
    ] = fields;
    GradeHistoryStudentInfo {
        reg_no,
        name,
        programme_branch,
        programme_mode,
        study_system,
        gender,
        year_joined,
        edu_status,
        school,
        campus,
    }
}

fn course_record(fields: [String; 9]) -> GradeHistoryRecord {
    let [
        serial,
        course_code,
        course_title,
        course_type,
        credits,
        grade,
        exam_month,
        result_declared,
        course_distribution,
    ] = fields;
    GradeHistoryRecord {
        serial,
        course_code,
        course_title,
        course_type,
        credits,
        grade,
        exam_month,
        result_declared,
        course_distribution,
        attempts: Vec::new(),
    }
}

fn course_attempt(fields: [String; 7]) -> GradeHistoryAttempt {
    let [
        course_code,
        course_title,
        course_type,
        credits,
        grade,
        exam_month,
        result_declared,
    ] = fields;
    GradeHistoryAttempt {
        course_code,
        course_title,
        course_type,
        credits,
        grade,
        exam_month,
        result_declared,
    }
}

fn cgpa_summary(fields: [String; 11]) -> GradeHistoryCgpa {
    let [
        credits_registered,
        credits_earned,
        cgpa,
        s_grades,
        a_grades,
        b_grades,
        c_grades,
        d_grades,
        e_grades,
        f_grades,
        n_grades,
    ] = fields;
    GradeHistoryCgpa {
        credits_registered,
        credits_earned,
        cgpa,
        s_grades,
        a_grades,
        b_grades,
        c_grades,
        d_grades,
        e_grades,
        f_grades,
        n_grades,
    }
}

/// Parses the grade history page, including the nested `detailsView_<course>`
/// attempt tables.
pub fn parse_grade_history(html: &str, now_unix: u64) -> GradeHistoryData {
    let mut page = Page::default();
    let mut unlabelled = Vec::new();
    for_each_element_while(
        html,
        |tag, _| is_table(tag),
        |table| {
            if !page.read_labelled(table.inner) {
                unlabelled.push((table.attrs.has_class("customTable"), table.inner));
            }
            !page.is_complete()
        },
    );

    // A row's shape tells the student table from the courses table here, so a
    // notice with the same class does not take either one's place.
    for &(is_custom, table) in &unlabelled {
        if is_custom && page.student.is_none() {
            page.read_positional(table, &Layout::Student(positional()));
        }
        if is_custom && page.records.is_empty() {
            page.read_positional(table, &Layout::Courses(positional()));
        }
        if page.cgpa.is_none() {
            let text = word_text_cow(table).to_ascii_lowercase();
            if text.contains("cgpa") || text.contains("credits registered") {
                page.read_positional(table, &Layout::Cgpa(positional()));
            }
        }
    }

    let Page {
        student,
        mut records,
        mut detached_attempts,
        cgpa,
    } = page;
    for record in &mut records {
        if let Some(pos) = detached_attempts
            .iter()
            .position(|(code, _)| *code == record.course_code)
        {
            record.attempts = detached_attempts.swap_remove(pos).1;
        }
    }

    GradeHistoryData {
        student: student.unwrap_or_else(|| student_info(Default::default())),
        records,
        cgpa: cgpa.unwrap_or_else(|| cgpa_summary(Default::default())),
        update_time: now_unix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/grade_history.html");
    const BANNER: &str = r#"<table class="customTable"><tr class="tableContent"><td>Notice</td><td>CGPA is provisional</td></tr></table>"#;

    fn json(html: &str) -> serde_json::Value {
        serde_json::to_value(parse_grade_history(html, 0)).expect("serialises")
    }

    /// The page must read exactly like the untouched fixture.
    #[track_caller]
    fn assert_same_as_fixture(html: &str) {
        assert_ne!(html, FIXTURE, "the variant changed nothing");
        assert_eq!(json(html), json(FIXTURE));
    }

    /// `rows` as a table; the first row uses `head` cells, the rest `<td>`.
    fn table(head: &str, rows: &[&[&str]]) -> String {
        let mut out = String::from("<table>");
        for (i, row) in rows.iter().enumerate() {
            let tag = if i == 0 { head } else { "td" };
            out.push_str("<tr>");
            for cell in *row {
                out.push_str(&format!("<{tag}>{cell}</{tag}>"));
            }
            out.push_str("</tr>");
        }
        out + "</table>"
    }

    fn without_header_rows(html: &str) -> String {
        html.lines()
            .filter(|l| !l.contains("tableHeader"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn extra_tables_anywhere_are_ignored() {
        assert_same_as_fixture(&format!("{BANNER}{FIXTURE}"));
        assert_same_as_fixture(&format!("{BANNER}{BANNER}{FIXTURE}{BANNER}"));
        // Before every top-level table.
        assert_same_as_fixture(
            &FIXTURE
                .replace(
                    r#"<table class="customTable">"#,
                    &format!(r#"{BANNER}<table class="customTable">"#),
                )
                .replace(
                    r#"<table class="table">"#,
                    &format!(r#"{BANNER}<table class="table">"#),
                ),
        );
    }

    #[test]
    fn table_classes_do_not_matter() {
        assert_same_as_fixture(&FIXTURE.replace("customTable", "table table-bordered"));
        assert_same_as_fixture(&FIXTURE.replace(r#"class="table""#, ""));
        assert_same_as_fixture(&FIXTURE.replace(r#"class="table""#, r#"class="customTable""#));
    }

    #[test]
    fn row_classes_do_not_matter() {
        assert_same_as_fixture(
            &FIXTURE
                .replace(r#" class="tableContent-level1""#, "")
                .replace(r#" class="tableContent""#, "")
                .replace(r#" class="tableHeader""#, ""),
        );
        // An id that is not a details row is still a course row.
        assert_same_as_fixture(&FIXTURE.replace(
            r#"<tr class="tableContent"><td>2<"#,
            r#"<tr id="row_2"><td>2<"#,
        ));
    }

    #[test]
    fn thead_th_headers_and_title_rows() {
        let html: String = FIXTURE
            .lines()
            .map(|l| {
                if l.contains("tableHeader") || l.contains("Credits Registered") {
                    let th = l.replace("<td>", "<th>").replace("</td>", "</th>");
                    format!("<thead><tr><th colspan=9>Details</th></tr>{th}</thead><tbody>")
                } else {
                    l.to_owned()
                }
            })
            .collect();
        assert_same_as_fixture(&html);
    }

    #[test]
    fn missing_headers_fall_back_to_positions() {
        let html = without_header_rows(FIXTURE);
        assert_same_as_fixture(&html);
        assert_same_as_fixture(&format!("{BANNER}{html}"));
        // Only the courses table lost its header.
        assert_same_as_fixture(
            &FIXTURE
                .lines()
                .filter(|l| !l.contains("<td>Sl.No</td>"))
                .collect::<String>(),
        );
        // The CGPA table has a title but no column names.
        let cgpa: String = FIXTURE
            .lines()
            .map(|l| {
                if l.contains("Credits Registered") {
                    "<tr><td colspan=11>CGPA Details</td></tr>"
                } else {
                    l
                }
            })
            .collect();
        assert_same_as_fixture(&cgpa);
    }

    #[test]
    fn a_renamed_header_keeps_its_position() {
        assert_same_as_fixture(
            &FIXTURE
                .replace("<td>Gender</td>", "<td>M/F</td>")
                .replace("<td>Course Distribution</td>", "<td>Basket</td>")
                .replace("<td>D</td>", "<td>Delta</td>"),
        );
    }

    #[test]
    fn real_vtop_style_labels_are_known() {
        assert_same_as_fixture(
            &FIXTURE
                .replace("<td>Mode</td>", "<td>Programme Mode</td>")
                .replace("<td>System</td>", "<td>Study System</td>")
                .replace("<td>Status</td>", "<td>Edu. Status</td>")
                .replace("<td>Sl.No</td>", "<td>Sl.<br>No.</td>")
                .replace(
                    "<td>Result Declared</td>",
                    "<td>Result&nbsp;Declared On</td>",
                )
                .replace("<td>E</td>", "<td>E Grades</td>"),
        );
    }

    #[test]
    fn reordered_and_inserted_student_columns() {
        for head in ["th", "td"] {
            let html = table(
                head,
                &[
                    &[
                        "Photo",
                        "Campus",
                        "School",
                        "Father Name",
                        "Name",
                        "Reg.No.",
                        "Status",
                        "Year Joined",
                        "Gender",
                        "Study System",
                        "Programme Mode",
                        "Batch",
                        "Programme / Branch",
                    ],
                    &[
                        "img",
                        "AP",
                        "SCOPE",
                        "DAD",
                        "JANE",
                        "22BCE0000",
                        "Studying",
                        "2022",
                        "Other",
                        "CBCS",
                        "Regular",
                        "B1",
                        "B.Tech",
                    ],
                ],
            );
            let s = parse_grade_history(&html, 0).student;
            assert_eq!(
                [
                    s.reg_no,
                    s.name,
                    s.programme_branch,
                    s.programme_mode,
                    s.study_system,
                    s.gender,
                    s.year_joined,
                    s.edu_status,
                    s.school,
                    s.campus,
                ],
                [
                    "22BCE0000",
                    "JANE",
                    "B.Tech",
                    "Regular",
                    "CBCS",
                    "Other",
                    "2022",
                    "Studying",
                    "SCOPE",
                    "AP",
                ]
            );
        }
    }

    #[test]
    fn reordered_and_inserted_course_and_attempt_columns() {
        for head in ["th", "td"] {
            let attempts = table(
                head,
                &[
                    &[
                        "Sl.No",
                        "Grade",
                        "Course Code",
                        "Course Title",
                        "Course Type",
                        "Result Declared",
                        "Exam Month",
                        "Credits",
                    ],
                    &[
                        "1",
                        "F",
                        "MAT1001",
                        "Calculus",
                        "TH",
                        "15-Feb-2023",
                        "Jan-2023",
                        "4",
                    ],
                    &[
                        "2",
                        "A",
                        "MAT1001",
                        "Calculus",
                        "TH",
                        "20-Jun-2023",
                        "May-2023",
                        "4",
                    ],
                ],
            );
            let html = table(
                head,
                &[
                    &[
                        "Select",
                        "Sl.No.",
                        "Grade Point",
                        "Grade",
                        "Course Code",
                        "Option Type",
                        "Course Type",
                        "Course Title",
                        "Credits",
                        "Course Distribution",
                        "Result Declared",
                        "Exam Month",
                    ],
                    &[
                        "",
                        "1",
                        "9",
                        "A",
                        "MAT1001",
                        "RGR",
                        "TH",
                        "Calculus",
                        "4",
                        "FC",
                        "20-Jun-2023",
                        "May-2023",
                    ],
                ],
            )
            .replace(
                "</table>",
                &format!(r#"<tr id="detailsView_MAT1001"><td>{attempts}</td></tr></table>"#),
            );
            let data = parse_grade_history(&html, 0);
            assert_eq!(data.records.len(), 1);
            let r = &data.records[0];
            assert_eq!(
                [
                    &r.serial,
                    &r.course_code,
                    &r.course_title,
                    &r.course_type,
                    &r.credits,
                    &r.grade,
                    &r.exam_month,
                    &r.result_declared,
                    &r.course_distribution,
                ],
                [
                    "1",
                    "MAT1001",
                    "Calculus",
                    "TH",
                    "4",
                    "A",
                    "May-2023",
                    "20-Jun-2023",
                    "FC",
                ]
            );
            assert_eq!(r.attempts.len(), 2);
            let a = &r.attempts[0];
            assert_eq!(
                [
                    &a.course_code,
                    &a.course_title,
                    &a.course_type,
                    &a.credits,
                    &a.grade,
                    &a.exam_month,
                    &a.result_declared,
                ],
                [
                    "MAT1001",
                    "Calculus",
                    "TH",
                    "4",
                    "F",
                    "Jan-2023",
                    "15-Feb-2023"
                ]
            );
        }
    }

    #[test]
    fn reordered_and_inserted_cgpa_columns() {
        for head in ["th", "td"] {
            let html = table(
                head,
                &[
                    &[
                        "CGPA",
                        "Programme",
                        "Credits Earned",
                        "Credits Registered",
                        "N",
                        "F",
                        "E",
                        "D",
                        "C",
                        "B",
                        "A",
                        "S",
                        "P",
                    ],
                    &[
                        "9.12", "B.Tech", "100", "104", "1", "2", "3", "4", "5", "6", "7", "8", "9",
                    ],
                ],
            );
            let c = parse_grade_history(&html, 0).cgpa;
            assert_eq!(
                [
                    c.credits_registered,
                    c.credits_earned,
                    c.cgpa,
                    c.s_grades,
                    c.a_grades,
                    c.b_grades,
                    c.c_grades,
                    c.d_grades,
                    c.e_grades,
                    c.f_grades,
                    c.n_grades,
                ],
                ["104", "100", "9.12", "8", "7", "6", "5", "4", "3", "2", "1"]
            );
        }
    }

    #[test]
    fn a_dropped_column_reads_empty_not_shifted() {
        let html = FIXTURE
            .replace("<td>Gender</td>", "")
            .replace("<td>Other</td>", "");
        let s = parse_grade_history(&html, 0).student;
        assert_eq!(s.gender, "");
        assert_eq!(
            (s.year_joined.as_str(), s.campus.as_str()),
            ("2022", "Amaravati")
        );
    }

    #[test]
    fn tables_in_any_order_and_details_before_their_course() {
        let mut parts: Vec<&str> = FIXTURE.split("\n<table").collect();
        let last = parts.pop().expect("cgpa");
        parts.insert(1, last.trim_end().trim_end_matches("</div>"));
        assert_same_as_fixture(&parts.join("\n<table"));

        let html = r#"<table class="customTable">
            <tr><td>Sl.No</td><td>Course Code</td><td>Course Title</td><td>Course Type</td><td>Credits</td><td>Grade</td><td>Exam Month</td><td>Result Declared</td><td>Course Distribution</td></tr>
            <tr id="detailsView_A1"><td><table><tr><td>A1</td><td>T</td><td>TH</td><td>4</td><td>S</td><td>M</td><td>R</td></tr></table></td></tr>
            <tr><td>1</td><td>A1</td><td>T</td><td>TH</td><td>4</td><td>S</td><td>M</td><td>R</td><td>PC</td></tr>
        </table>"#;
        assert_eq!(parse_grade_history(html, 0).records[0].attempts.len(), 1);
    }

    #[test]
    fn truncated_pages_never_panic() {
        for page in [FIXTURE.to_owned(), without_header_rows(FIXTURE)] {
            for cut in (0..page.len()).filter(|&i| page.is_char_boundary(i)) {
                parse_grade_history(&page[..cut], 0);
                parse_grade_history(&page[cut..], 0);
            }
        }
    }
}
