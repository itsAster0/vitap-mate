//! Registered courses and the weekly timetable grid, plus the semester list
//! from the same page.

use std::borrow::Cow;

use super::compact_text;
use super::html::{
    Tag, Tags, compact_text_cow, find_first, find_header, first_text_node, for_each_element,
    is_table, is_table_section_tag, is_td, is_th, is_tr, last_word, normalize_header,
    small_uint_string,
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

#[derive(Clone, Copy)]
struct RegColumns {
    course: usize,
    credits: usize,
    faculty: usize,
}

impl Default for RegColumns {
    fn default() -> Self {
        Self {
            course: 2,
            credits: 3,
            faculty: 8,
        }
    }
}

/// What the registration table says about each course.
struct Registration {
    courses: Vec<TimetableCourse>,
    by_code: Vec<RegEntry>,
    columns: RegColumns,
}

impl Default for Registration {
    fn default() -> Self {
        Self {
            courses: Vec::with_capacity(10),
            by_code: Vec::with_capacity(8),
            columns: RegColumns::default(),
        }
    }
}

impl Registration {
    /// Detects the `Course`, `L T P J C` (credits) and `Faculty` column
    /// indices from the registration table's `<th>` header row so extra
    /// columns (such as VTOP's invoice `Select` checkbox) do not shift parses.
    fn set_headers(&mut self, headers: &[&str]) {
        if headers.len() < 5 {
            return;
        }
        let headers: Vec<String> = headers.iter().map(|cell| normalize_header(cell)).collect();
        if let (Some(course), Some(credits), Some(faculty)) = (
            find_header(&headers, &["course"], &[]),
            find_header(&headers, &["l t p j c"], &["credit"]),
            find_header(&headers, &[], &["faculty"]),
        ) {
            self.columns = RegColumns {
                course,
                credits,
                faculty,
            };
        }
    }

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

    /// Reads a "CODE - Name (Type)" row using the detected column indices
    /// (defaulting to cells 2, 3, and 8 when no header row is present).
    fn add_row(&mut self, cells: &[&str]) {
        let cols = self.columns;
        let (Some(course), Some(credits), Some(faculty)) = (
            cells.get(cols.course),
            cells.get(cols.credits),
            cells.get(cols.faculty),
        ) else {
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

    fn for_kind_mut(&mut self, kind: ClassKind) -> &mut Vec<(Cow<'a, str>, Cow<'a, str>)> {
        match kind {
            ClassKind::Theory => &mut self.theory,
            ClassKind::Lab => &mut self.lab,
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
    /// Rows read so far; places the rows of a grid without labels.
    row_index: usize,
    /// The section of the last labelled `Start` row, which a bare `End` row
    /// closes.
    header: Option<ClassKind>,
    /// Whether a `THEORY` / `LAB` class row was seen. From then on a row
    /// without a label is a divider, not classes.
    labelled_days: bool,
}

impl Default for GridBuilder<'_> {
    fn default() -> Self {
        Self {
            times: ColumnTimes::default(),
            slots: Vec::with_capacity(32),
            day: Cow::Borrowed(""),
            row_index: 0,
            header: None,
            labelled_days: false,
        }
    }
}

/// What a grid row holds.
#[derive(Clone, Copy)]
enum GridRow {
    Starts(ClassKind),
    Ends(ClassKind),
    Classes(ClassKind),
}

fn kind_label(text: &str) -> Option<ClassKind> {
    if text.eq_ignore_ascii_case("theory") {
        Some(ClassKind::Theory)
    } else if text.eq_ignore_ascii_case("lab") {
        Some(ClassKind::Lab)
    } else {
        None
    }
}

/// `MON`, or a longer form of it such as `THURS` or `Monday`.
fn is_weekday(text: &str) -> bool {
    const DAYS: [&str; 7] = [
        "MONDAY",
        "TUESDAY",
        "WEDNESDAY",
        "THURSDAY",
        "FRIDAY",
        "SATURDAY",
        "SUNDAY",
    ];
    text.len() >= 3
        && DAYS.iter().any(|day| {
            day.get(..text.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(text))
        })
}

impl<'a> GridBuilder<'a> {
    /// Reads a row's kind from its labels, and whether its first cell (the
    /// section or weekday) sits before the columns.
    fn labelled_row(&self, first: &str, second: &str) -> Option<(GridRow, bool)> {
        if let Some(kind) = kind_label(first) {
            return if second.eq_ignore_ascii_case("start") {
                Some((GridRow::Starts(kind), true))
            } else if second.eq_ignore_ascii_case("end") {
                Some((GridRow::Ends(kind), true))
            } else {
                is_weekday(&self.day).then_some((GridRow::Classes(kind), false))
            };
        }
        if first.eq_ignore_ascii_case("end") {
            return self.header.map(|kind| (GridRow::Ends(kind), false));
        }
        if !is_weekday(first) {
            return None;
        }
        // A day opens with its theory row, so that is what a day row missing
        // its label is, once the grid is known to have labels.
        kind_label(second)
            .or(self.labelled_days.then_some(ClassKind::Theory))
            .map(|kind| (GridRow::Classes(kind), true))
    }

    /// The row's kind by position alone: four time rows, then a theory and a
    /// lab row per day, the first row of each pair led by an extra cell.
    fn positional_row(&self) -> (GridRow, bool) {
        let leads_pair = self.row_index.is_multiple_of(2);
        let kind = match self.row_index {
            0 => GridRow::Starts(ClassKind::Theory),
            1 => GridRow::Ends(ClassKind::Theory),
            2 => GridRow::Starts(ClassKind::Lab),
            3 => GridRow::Ends(ClassKind::Lab),
            _ if leads_pair => GridRow::Classes(ClassKind::Theory),
            _ => GridRow::Classes(ClassKind::Lab),
        };
        (kind, leads_pair)
    }

    fn add_row(&mut self, all: &[&'a str], registration: &Registration) {
        if all.len() <= 6 {
            return;
        }
        let [first, rest @ ..] = all else {
            return;
        };
        let lead = compact_text_cow(first);
        let second = rest.first().map_or_default(|cell| compact_text_cow(cell));
        let labelled = self.labelled_row(&lead, &second);
        if labelled.is_none()
            && (self.labelled_days || (self.row_index < 4 && self.header.is_some()))
        {
            return;
        }
        let (row, has_lead) = labelled.unwrap_or_else(|| self.positional_row());
        let cells = if has_lead { rest } else { all };
        match row {
            GridRow::Starts(kind) => {
                if labelled.is_some() {
                    self.header = Some(kind);
                }
                let times = self.times.for_kind_mut(kind);
                // A divider above the header may have been read as times.
                times.clear();
                times.extend(
                    cells
                        .iter()
                        .map(|cell| (compact_text_cow(cell), Cow::Borrowed(""))),
                );
            }
            GridRow::Ends(kind) => {
                for (entry, cell) in self.times.for_kind_mut(kind).iter_mut().zip(cells) {
                    entry.1 = compact_text_cow(cell);
                }
            }
            GridRow::Classes(kind) => {
                self.labelled_days |= labelled.is_some();
                if has_lead {
                    self.day = lead;
                }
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum TableKind {
    Registration,
    Grid,
}

#[derive(Default)]
struct RowBuf<'a> {
    in_row: bool,
    cell_start: Option<usize>,
    cell_is_th: bool,
    has_th: bool,
    has_td: bool,
    cells: [&'a str; 16],
    len: usize,
    overflow: Vec<&'a str>,
}

impl<'a> RowBuf<'a> {
    fn reset(&mut self, in_row: bool) {
        self.in_row = in_row;
        self.cell_start = None;
        self.cell_is_th = false;
        self.has_th = false;
        self.has_td = false;
        self.len = 0;
        self.overflow.clear();
    }

    fn close_cell(&mut self, html: &'a str, end: usize) {
        let Some(start) = self.cell_start.take() else {
            return;
        };
        let slice = html.get(start..end).unwrap_or("");
        if !self.overflow.is_empty() {
            self.overflow.push(slice);
        } else if let Some(slot) = self.cells.get_mut(self.len) {
            *slot = slice;
            self.len += 1;
        } else {
            self.overflow.reserve(32);
            self.overflow.extend_from_slice(&self.cells);
            self.overflow.push(slice);
        }
    }

    fn flush(
        &mut self,
        html: &'a str,
        end: usize,
        kind: TableKind,
        registration: &mut Registration,
        grid: &mut GridBuilder<'a>,
    ) {
        if !self.in_row {
            return;
        }
        self.close_cell(html, end);
        let slice = if !self.overflow.is_empty() {
            self.overflow.as_slice()
        } else {
            self.cells.get(..self.len).unwrap_or(&[])
        };
        match kind {
            TableKind::Registration => {
                if self.has_th && !self.has_td {
                    registration.set_headers(slice);
                } else if self.has_td {
                    registration.add_row(slice);
                }
            }
            TableKind::Grid => {
                if self.has_td {
                    grid.add_row(slice, registration);
                }
            }
        }
        self.in_row = false;
    }
}

/// Single-pass streaming parse of the registration and weekly grid `<table>`
/// elements, independent of whether `<thead>`/`<tbody>` wrappers are present.
pub fn parse_timetable(html: &str, sem: &str, now_unix: u64) -> TimetableData {
    let mut registration = Registration::default();
    let mut grid = GridBuilder::default();

    let has_grid_id = html.contains("timeTableStyle");
    let mut table_depth = 0usize;
    let mut table_index = 0usize;
    let mut current_kind: Option<TableKind> = None;
    let mut row = RowBuf::default();

    for tok in Tags::new(html) {
        match tok {
            Tag::Start {
                name,
                attrs,
                start,
                after,
            } => {
                if is_table(name) {
                    if table_depth == 0 {
                        table_index += 1;
                        current_kind = if attrs.eq_attr("id", "timeTableStyle") {
                            Some(TableKind::Grid)
                        } else if has_grid_id {
                            if registration.courses.is_empty() {
                                registration.columns = RegColumns::default();
                                Some(TableKind::Registration)
                            } else {
                                None
                            }
                        } else if table_index == 1 {
                            Some(TableKind::Registration)
                        } else if table_index == 2 && grid.slots.is_empty() {
                            Some(TableKind::Grid)
                        } else {
                            None
                        };
                        row.reset(false);
                    }
                    table_depth += 1;
                    continue;
                }
                let Some(kind) = (table_depth == 1).then_some(current_kind).flatten() else {
                    continue;
                };
                if is_tr(name) {
                    row.flush(html, start, kind, &mut registration, &mut grid);
                    row.reset(true);
                } else if row.in_row {
                    if is_td(name) {
                        row.close_cell(html, start);
                        row.cell_start = Some(after);
                        row.cell_is_th = false;
                        row.has_td = true;
                    } else if is_th(name) {
                        row.close_cell(html, start);
                        if kind == TableKind::Registration {
                            row.cell_start = Some(after);
                            row.cell_is_th = true;
                            row.has_th = true;
                        }
                    } else if is_table_section_tag(name) {
                        row.flush(html, start, kind, &mut registration, &mut grid);
                    }
                }
            }
            Tag::End { name, start, .. } => {
                if is_table(name) {
                    if table_depth == 1
                        && let Some(kind) = current_kind.take()
                    {
                        row.flush(html, start, kind, &mut registration, &mut grid);
                        if kind == TableKind::Grid && !grid.slots.is_empty() {
                            break;
                        }
                    }
                    table_depth = table_depth.saturating_sub(1);
                    continue;
                }
                let Some(kind) = (table_depth == 1).then_some(current_kind).flatten() else {
                    continue;
                };
                if row.in_row {
                    if (is_td(name) && !row.cell_is_th) || (is_th(name) && row.cell_is_th) {
                        row.close_cell(html, start);
                    } else if is_tr(name) || is_table_section_tag(name) {
                        row.flush(html, start, kind, &mut registration, &mut grid);
                    }
                }
            }
        }
    }

    if table_depth == 1
        && let Some(kind) = current_kind
    {
        row.flush(html, html.len(), kind, &mut registration, &mut grid);
    }

    TimetableData {
        slots: grid.slots,
        courses: registration.courses,
        semester_id: sem.to_string(),
        update_time: now_unix,
    }
}

/// The semester picker on the timetable page, without its "choose"
/// placeholder, which has no value.
pub fn parse_semid_timetable(html: &str, now_unix: u64) -> SemesterData {
    let mut semesters = Vec::new();
    if let Some(select) = find_first(html, |tag, attrs| {
        tag.len() == 6
            && tag.eq_ignore_ascii_case("select")
            && (attrs.eq_attr("name", "semesterSubId") || attrs.eq_attr("id", "semesterSubId"))
    }) {
        for_each_element(
            select.inner,
            |tag, _| tag.len() == 6 && tag.eq_ignore_ascii_case("option"),
            |option| {
                let id = option.attrs.get("value").unwrap_or_default();
                let id = id.trim();
                if id.is_empty() {
                    return;
                }
                let Some(name) = first_text_node(option.inner) else {
                    return;
                };
                semesters.push(SemesterInfo {
                    id: id.to_string(),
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
    use super::{parse_semid_timetable, parse_timetable};
    use crate::types::ClassKind;

    const THEORY_START: &str = "<tr><td rowspan=2>THEORY</td><td>Start</td><td>08:00</td><td>09:00</td><td>10:00</td><td>11:00</td><td>12:00</td></tr>";
    const THEORY_END: &str = "<tr><td>End</td><td>08:50</td><td>09:50</td><td>10:50</td><td>11:50</td><td>12:50</td><td></td></tr>";
    const LAB_START: &str = "<tr><td rowspan=2>LAB</td><td>Start</td><td>08:01</td><td>08:51</td><td>10:01</td><td>10:51</td><td>12:01</td></tr>";
    const LAB_END: &str = "<tr><td>End</td><td>08:49</td><td>09:40</td><td>10:49</td><td>11:40</td><td>12:49</td><td></td></tr>";
    const MON_THEORY: &str = "<tr><td rowspan=2>MON</td><td>THEORY</td><td>A1-CSE1001-ETH-101-CB-ALL</td><td></td><td></td><td></td><td></td></tr>";
    const MON_LAB: &str = "<tr><td>LAB</td><td></td><td>L2-CSE1001-ELA-102-CB-ALL</td><td></td><td></td><td></td><td></td></tr>";
    const TUE_THEORY: &str = "<tr><td rowspan=2>TUE</td><td>THEORY</td><td></td><td>B1-CSE1002-ETH-103-CB-ALL</td><td></td><td></td><td></td></tr>";
    const TUE_LAB: &str = "<tr><td>LAB</td><td>L7-CSE1002-ELA-104-CB-ALL</td><td></td><td></td><td></td><td></td><td></td></tr>";
    const GRID: [&str; 8] = [
        THEORY_START,
        THEORY_END,
        LAB_START,
        LAB_END,
        MON_THEORY,
        MON_LAB,
        TUE_THEORY,
        TUE_LAB,
    ];

    /// Each class as "day kind slot start-end".
    fn grid_classes(rows: &[&str]) -> Vec<String> {
        let html = format!("<table id=\"timeTableStyle\">{}</table>", rows.concat());
        parse_timetable(&html, "AP2026", 0)
            .slots
            .iter()
            .map(|s| {
                format!(
                    "{} {:?} {} {}-{}",
                    s.day, s.kind, s.slot, s.start_time, s.end_time
                )
            })
            .collect()
    }

    const GRID_CLASSES: [&str; 4] = [
        "MON Theory A1 08:00-08:50",
        "MON Lab L2 08:51-09:40",
        "TUE Theory B1 09:00-09:50",
        "TUE Lab L7 08:01-08:49",
    ];

    #[test]
    fn divider_rows_anywhere_do_not_shift_the_grid() {
        assert_eq!(grid_classes(&GRID), GRID_CLASSES);
        for divider in [
            "<tr><td></td><td></td><td></td><td></td><td></td><td></td><td></td><td></td></tr>",
            "<tr><td>Note</td><td>x</td><td>x</td><td>Lunch</td><td>x</td><td>x</td><td>x</td></tr>",
        ] {
            for at in 0..=GRID.len() {
                for count in 1..=5 {
                    let mut rows = GRID.to_vec();
                    rows.splice(at..at, std::iter::repeat_n(divider, count));
                    assert_eq!(grid_classes(&rows), GRID_CLASSES, "{count} at {at}");
                }
            }
        }
    }

    #[test]
    fn grid_sections_are_read_by_label_not_order() {
        let lab_first = [
            LAB_START,
            LAB_END,
            THEORY_START,
            THEORY_END,
            MON_THEORY,
            MON_LAB,
            TUE_THEORY,
            TUE_LAB,
        ];
        assert_eq!(grid_classes(&lab_first), GRID_CLASSES);

        // A day with only a lab row, and one that repeats its day cell.
        let mon_lab = MON_LAB.replace("<td>LAB</td>", "<td>Mon</td><td>Lab</td>");
        let rows = [
            THEORY_START,
            THEORY_END,
            LAB_START,
            LAB_END,
            &mon_lab,
            TUE_THEORY,
            TUE_LAB,
        ];
        assert_eq!(
            grid_classes(&rows),
            [
                "Mon Lab L2 08:51-09:40",
                "TUE Theory B1 09:00-09:50",
                "TUE Lab L7 08:01-08:49",
            ]
        );
    }

    #[test]
    fn a_day_row_without_its_label_still_moves_the_day() {
        let tue_theory = TUE_THEORY.replace("<td>THEORY</td>", "<td></td>");
        let mut rows = GRID;
        rows[6] = &tue_theory;
        assert_eq!(grid_classes(&rows), GRID_CLASSES);
    }

    #[test]
    fn weekdays_match_short_and_long_names() {
        for day in ["MON", "tue", "THURS", "Saturday", "SUN"] {
            assert!(super::is_weekday(day), "{day}");
        }
        for text in ["", "MO", "MONTH", "08:00", "THEORY", "MONDAYS", "सोम"] {
            assert!(!super::is_weekday(text), "{text}");
        }
    }

    #[test]
    fn registration_headers_ignore_case_spacing_and_punctuation() {
        let html = "<table><tr><th>Select</th><th>Sl.No.</th><th> COURSE : </th><th>Credits.</th><th>Faculty\n Details:</th></tr>\
            <tr><td></td><td>1</td><td>CSE3008 - Machine Learning (Theory Only)</td><td>3.0</td><td>Dr. ML - SCOPE</td></tr></table>";
        let timetable = parse_timetable(html, "AP2026", 0);
        assert_eq!(timetable.courses.len(), 1);
        assert_eq!(timetable.courses[0].course_code, "CSE3008");
        assert_eq!(timetable.courses[0].credits, "3.0");
    }

    #[test]
    fn semesters_match_by_name_or_id_and_skip_only_empty_values() {
        for attr in ["name", "id"] {
            let html = format!(
                "<select {attr}=\"semesterSubId\"><option value=\"AP2026271\">Fall 2026-27 - AMR</option>\
                 <option value=\" \">--Choose--</option><option>No value</option>\
                 <option value=\" AP2025264 \">Winter 2025-26</option></select>"
            );
            let ids: Vec<String> = parse_semid_timetable(&html, 0)
                .semesters
                .into_iter()
                .map(|semester| semester.id)
                .collect();
            assert_eq!(ids, ["AP2026271", "AP2025264"], "{attr}");
        }
    }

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

    #[test]
    fn timetable_handles_select_column_and_tbody_only_in_registration_table() {
        let cells = |first: &str, second: &str, third: &str| {
            format!(
                "<tr><td>{first}</td><td>{second}</td><td>{third}</td><td>09:00</td><td></td><td></td><td></td><td></td></tr>"
            )
        };
        let html = format!(
            concat!(
                "<table class=\"table tt-table\">",
                "<thead><tr>",
                "<th>Select</th><th>Sl.No</th><th>Class Group</th><th>Course</th>",
                "<th>L T P J C</th><th>Category</th><th>Course Option</th><th>Class Nbr</th>",
                "<th>Slot - Venue</th><th>Faculty Details</th><th>Status</th>",
                "</tr></thead>",
                "<tbody>",
                "<tr><td><input type=\"checkbox\" disabled></td><td>1</td><td>General (Semester)</td>",
                "<td><p>CSE1006 - Foundations for Data Analytics</p><p>( Embedded Theory )</p></td>",
                "<td>3 0 0 0 3.0</td><td>-</td><td>Regular</td><td>AP2026275000851</td>",
                "<td>C1+TC1 - 407-CB</td><td>Palacharla Ravi Kumar - SCOPE</td><td>Active</td></tr>",
                "<tr><td><input type=\"checkbox\" disabled></td><td>2</td><td>General (Semester)</td>",
                "<td><p>CSE1006 - Foundations for Data Analytics</p><p>( Embedded Lab )</p></td>",
                "<td>0 0 2 0 1.0</td><td>-</td><td>Regular</td><td>AP2026275000894</td>",
                "<td>L45+L46 - 409-CB</td><td>Prashanth Rajam - SCOPE</td><td>Active</td></tr>",
                "</tbody></table>",
                "<table id=\"timeTableStyle\" class=\"w3-table-all\">",
                "{}{}{}{}",
                "<tr><td>THU</td><td>THEORY</td><td>TEE1</td><td>C1-CSE1006-ETH-407-CB-ALL</td><td></td><td></td><td></td><td></td></tr>",
                "<tr><td>LAB</td><td>L45-CSE1006-ELA-409-CB-ALL</td><td></td><td></td><td></td><td></td><td></td></tr>",
                "</table>",
            ),
            cells("THEORY", "Start", "08:00"),
            "<tr><td>End</td><td>08:50</td><td>09:50</td><td></td><td></td><td></td><td></td></tr>",
            cells("LAB", "Start", "08:00"),
            "<tr><td>End</td><td>08:50</td><td>09:40</td><td></td><td></td><td></td><td></td></tr>",
        );

        let timetable = parse_timetable(&html, "AP2026275", 42);
        assert_eq!(timetable.courses.len(), 2);
        assert_eq!(timetable.courses[0].course_code, "CSE1006");
        assert_eq!(timetable.courses[0].name, "Foundations for Data Analytics");
        assert_eq!(timetable.courses[0].course_type, "Embedded Theory");
        assert_eq!(timetable.courses[0].credits, "3.0");
        assert_eq!(timetable.courses[1].course_type, "Embedded Lab");
        assert_eq!(timetable.courses[1].credits, "1.0");

        assert_eq!(timetable.slots.len(), 2);
        let theory = timetable
            .slots
            .iter()
            .find(|s| s.kind == ClassKind::Theory)
            .expect("theory slot");
        assert_eq!(theory.course_code, "CSE1006");
        assert_eq!(theory.name, "Foundations for Data Analytics");
        assert_eq!(theory.faculty, "Palacharla Ravi Kumar - SCOPE");
        assert_eq!(theory.credits, "3.0");
        assert_eq!(theory.start_time, "09:00");
        assert_eq!(theory.end_time, "09:50");

        let lab = timetable
            .slots
            .iter()
            .find(|s| s.kind == ClassKind::Lab)
            .expect("lab slot");
        assert_eq!(lab.course_code, "CSE1006");
        assert_eq!(lab.faculty, "Prashanth Rajam - SCOPE");
        assert_eq!(lab.credits, "1.0");
    }

    #[test]
    fn timetable_skips_unrelated_tables_when_grid_id_present() {
        let html = concat!(
            "<table class=\"notice\"><tbody><tr><td>Invoice notice</td></tr></tbody></table>",
            "<table><thead><tr><th>Select</th><th>Sl.No</th><th>Course</th><th>L T P J C</th><th>Faculty Details</th></tr></thead>",
            "<tbody><tr><td></td><td>1</td><td>CSE3008 - Machine Learning (Embedded Theory)</td><td>3 0 0 0 3.0</td><td>Dr. ML - SCOPE</td></tr></tbody></table>",
            "<table class=\"summary\"><tr><td>Total credits: 3.0</td></tr></table>",
            "<table id=\"timeTableStyle\">",
            "<tr><td>THEORY</td><td>Start</td><td>08:00</td><td>09:00</td><td>10:00</td><td>11:00</td><td>12:00</td><td>14:00</td></tr>",
            "<tr><td>End</td><td>08:50</td><td>09:50</td><td>10:50</td><td>11:50</td><td>12:50</td><td>14:50</td></tr>",
            "<tr><td>LAB</td><td>Start</td><td>08:00</td><td>08:50</td><td>09:50</td><td>10:50</td><td>11:50</td><td>14:00</td></tr>",
            "<tr><td>End</td><td>08:50</td><td>09:40</td><td>10:40</td><td>11:40</td><td>12:40</td><td>14:50</td></tr>",
            "<tr><td>WED</td><td>THEORY</td><td>F1-CSE3008-ETH-407-CB-ALL</td><td></td><td></td><td></td><td></td><td></td></tr>",
            "<tr><td>LAB</td><td></td><td></td><td></td><td></td><td></td><td></td></tr>",
            "</table>",
        );

        let timetable = parse_timetable(html, "AP2026275", 0);
        assert_eq!(timetable.courses.len(), 1);
        assert_eq!(timetable.slots.len(), 1);
        assert_eq!(timetable.slots[0].name, "Machine Learning");
        assert_eq!(timetable.slots[0].faculty, "Dr. ML - SCOPE");
        assert_eq!(timetable.slots[0].credits, "3.0");
    }
}
