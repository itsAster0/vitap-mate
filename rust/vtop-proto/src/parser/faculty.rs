//! VTOP's faculty directory (`hrms/EmployeeSearchForStudent`) and per-faculty
//! detail page (`hrms/EmployeeSearch1ForStudent`).

use std::collections::HashSet;

use super::html::{
    Tag, Tags, find_first, for_each_element, for_each_row_all_cells, for_each_row_cells,
};
use super::profile::photo;
use super::word_text;
use crate::course_pages::plain_id;
use crate::types::{
    FacultyDetailData, FacultyDirectoryData, FacultyDirectoryEntry, FacultyOpenHour, ProfileField,
};

/// Parses VTOP's faculty directory table (`div#4a table`, or the first matching
/// table in the fragment). Each row has name, designation, school/department,
/// and an action button carrying the faculty's `emp_id`.
pub fn parse_faculty_directory(html: &str, now_unix: u64) -> FacultyDirectoryData {
    let scope = find_first(html, |tag, attrs| {
        tag.eq_ignore_ascii_case("div") && attrs.eq_attr("id", "4a")
    })
    .map_or(html, |elem| elem.inner);

    let mut entries = Vec::new();
    let mut seen = HashSet::new();

    for_each_element(
        scope,
        |tag, _| tag.eq_ignore_ascii_case("table"),
        |table| {
            let mut cols: Option<(usize, Option<usize>, Option<usize>)> = None;
            for_each_row_all_cells(table.inner, |_, cells, _| {
                if cells.is_empty() {
                    return;
                }
                let texts: Vec<String> = cells.iter().map(|cell| word_text(cell)).collect();
                if cols.is_none()
                    && let Some(found) = detect_directory_columns(&texts)
                {
                    cols = Some(found);
                    return;
                }
                if is_directory_header(&texts) {
                    return;
                }
                let Some(emp_id) = extract_row_emp_id(cells) else {
                    return;
                };
                let (name_idx, desig_idx, school_idx) = cols.unwrap_or((0, Some(1), Some(2)));
                let name = texts.get(name_idx).cloned().unwrap_or_default();
                if name.is_empty() {
                    return;
                }
                if !seen.insert(emp_id.clone()) {
                    return;
                }
                let designation = desig_idx
                    .and_then(|idx| texts.get(idx))
                    .cloned()
                    .unwrap_or_default();
                let school = school_idx
                    .and_then(|idx| texts.get(idx))
                    .cloned()
                    .unwrap_or_default();
                entries.push(FacultyDirectoryEntry {
                    emp_id,
                    name,
                    designation,
                    school,
                });
            });
        },
    );

    FacultyDirectoryData {
        entries,
        update_time: now_unix,
    }
}

fn detect_directory_columns(texts: &[String]) -> Option<(usize, Option<usize>, Option<usize>)> {
    let lower: Vec<String> = texts.iter().map(|t| t.to_ascii_lowercase()).collect();
    let name_idx = lower.iter().position(|h| {
        h.contains("name of the faculty") || h.contains("faculty name") || h == "name"
    })?;
    let desig_idx = lower
        .iter()
        .position(|h| h.contains("designation") || h.contains("title"));
    let school_idx = lower.iter().position(|h| {
        h.contains("school")
            || h.contains("department")
            || h.contains("centre")
            || h.contains("center")
    });
    Some((name_idx, desig_idx, school_idx))
}

fn is_directory_header(texts: &[String]) -> bool {
    texts.iter().any(|t| {
        let lower = t.to_ascii_lowercase();
        lower == "name of the faculty"
            || lower == "faculty name"
            || lower == "designation"
            || lower == "name of school"
            || lower == "view"
    })
}

/// Extracts a faculty `emp_id` from the action button/link in a directory row.
/// Checks the last cell first (VTOP places the `+` button in the final column),
/// then falls back to scanning the remaining cells.
fn extract_row_emp_id(cells: &[&str]) -> Option<String> {
    if let Some(last) = cells.last()
        && let Some(id) = extract_emp_id_from_html(last)
    {
        return Some(id);
    }
    cells
        .iter()
        .rev()
        .skip(1)
        .find_map(|cell| extract_emp_id_from_html(cell))
}

fn extract_emp_id_from_html(cell: &str) -> Option<String> {
    for tok in Tags::new(cell) {
        let Tag::Start { name, attrs, .. } = tok else {
            continue;
        };
        if !(name.eq_ignore_ascii_case("button")
            || name.eq_ignore_ascii_case("a")
            || name.eq_ignore_ascii_case("input"))
        {
            continue;
        }
        for attr_name in ["id", "data-id", "data-empid", "value"] {
            if let Some(raw) = attrs.get(attr_name)
                && let Some(id) = valid_emp_id(&raw)
            {
                return Some(id);
            }
        }
        if let Some(onclick) = attrs.get("onclick")
            && let Some(id) = extract_emp_id_from_onclick(&onclick)
        {
            return Some(id);
        }
    }
    None
}

fn valid_emp_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let id = plain_id(trimmed, "faculty id").ok()?;
    // VTOP employee ids always include at least one digit (avoids stray ids like "viewBtn").
    if !id.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(id.to_owned())
}

fn extract_emp_id_from_onclick(onclick: &str) -> Option<String> {
    let start = onclick.find('(')?;
    let rest = onclick.get(start + 1..)?;
    let end = rest.find(')')?;
    let args = rest.get(..end)?;
    for part in args.split(',') {
        let cleaned = part.trim().trim_matches(|c| c == '\'' || c == '"');
        if let Some(id) = valid_emp_id(cleaned) {
            return Some(id);
        }
    }
    None
}

/// Parses VTOP's per-faculty detail page (`hrms/EmployeeSearch1ForStudent`):
/// key/value profile fields, optional inline base64 photo, and open hours.
pub fn parse_faculty_detail(html: &str, emp_id: &str, now_unix: u64) -> FacultyDetailData {
    let mut detail = FacultyDetailData {
        emp_id: emp_id.trim().to_owned(),
        name: String::new(),
        designation: String::new(),
        department: String::new(),
        school: String::new(),
        email: String::new(),
        cabin: String::new(),
        intercom: String::new(),
        mobile: String::new(),
        research: String::new(),
        photo: photo(html),
        open_hours: Vec::new(),
        extra: Vec::new(),
        update_time: now_unix,
    };

    let mut seen_hours: HashSet<(String, String)> = HashSet::new();

    for_each_element(
        html,
        |tag, _| tag.eq_ignore_ascii_case("table"),
        |table| {
            let table_text = word_text(table.inner).to_ascii_lowercase();
            let looks_like_hours = is_open_hours_table(&table_text);
            let mut in_hours_section = looks_like_hours;

            for_each_row_all_cells(table.inner, |_, cells, _| match cells {
                [] => {}
                [only] => {
                    let heading = word_text(only).to_ascii_lowercase();
                    if heading.contains("open hours") || heading.contains("visiting hours") {
                        in_hours_section = true;
                    } else if heading.contains("faculty") || heading.contains("profile") {
                        in_hours_section = false;
                    }
                }
                [first_cell, second_cell, ..] => {
                    let first = word_text(first_cell);
                    let second = word_text(second_cell);
                    if first.is_empty() && second.is_empty() {
                        return;
                    }
                    if is_open_hours_header(&first, &second) {
                        in_hours_section = true;
                        return;
                    }
                    if in_hours_section {
                        if !first.is_empty()
                            && !second.is_empty()
                            && !is_open_hours_header(&first, &second)
                            && seen_hours.insert((first.clone(), second.clone()))
                        {
                            detail.open_hours.push(FacultyOpenHour {
                                day: first,
                                timings: second,
                            });
                        }
                        return;
                    }
                    if first.is_empty() || second.is_empty() {
                        return;
                    }
                    assign_detail_field(&mut detail, first, second);
                }
            });
        },
    );

    // Fallback: if no tables matched standard all-cells rows, try plain td rows.
    if detail.name.is_empty()
        && detail.email.is_empty()
        && detail.cabin.is_empty()
        && detail.extra.is_empty()
    {
        for_each_row_cells(html, |_, cells| {
            if let [label, value, ..] = cells {
                let first = word_text(label);
                let second = word_text(value);
                if !first.is_empty() && !second.is_empty() {
                    assign_detail_field(&mut detail, first, second);
                }
            }
        });
    }

    detail
}

fn is_open_hours_table(table_lower: &str) -> bool {
    let has_hours_keyword = table_lower.contains("open hours")
        || table_lower.contains("visiting hours")
        || table_lower.contains("weekday")
        || table_lower.contains("week day");
    let has_profile_keyword = table_lower.contains("e-mail")
        || table_lower.contains("email")
        || table_lower.contains("cabin")
        || table_lower.contains("designation");
    has_hours_keyword && !has_profile_keyword
}

fn is_open_hours_header(first: &str, second: &str) -> bool {
    let a = first.to_ascii_lowercase();
    let b = second.to_ascii_lowercase();
    matches!(a.as_str(), "weekday" | "week day" | "day" | "days")
        && (b.contains("timing") || b.contains("hour") || b.contains("time") || b.contains("slot"))
}

fn assign_detail_field(detail: &mut FacultyDetailData, label: String, value: String) {
    let key = label.to_ascii_lowercase();
    let set_if_empty = |slot: &mut String, val: String| {
        if slot.is_empty() {
            *slot = val;
        }
    };
    if (key.contains("e-mail") || key.contains("email")) && !key.contains("personal") {
        set_if_empty(&mut detail.email, value);
    } else if key.contains("cabin") || key.contains("office") || key.contains("room") {
        set_if_empty(&mut detail.cabin, value);
    } else if key.contains("designation") {
        set_if_empty(&mut detail.designation, value);
    } else if key.contains("department") {
        set_if_empty(&mut detail.department, value);
    } else if key.contains("school") || key.contains("centre") || key.contains("center") {
        set_if_empty(&mut detail.school, value);
    } else if key.contains("intercom") {
        set_if_empty(&mut detail.intercom, value);
    } else if key.contains("mobile") || key.contains("phone") || key.contains("contact") {
        set_if_empty(&mut detail.mobile, value);
    } else if key.contains("research")
        || key.contains("specialization")
        || key.contains("specialisation")
    {
        set_if_empty(&mut detail.research, value);
    } else if key.contains("name") && !key.contains("school") && !key.contains("department") {
        set_if_empty(&mut detail.name, value);
    } else if key.contains("employee id") || key.contains("emp id") || key == "faculty id" {
        if detail.emp_id.is_empty() {
            detail.emp_id = value;
        }
    } else {
        detail.extra.push(ProfileField { label, value });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_directory_from_div_4a_and_deduplicates() {
        let html = r#"
        <div id="4a">
          <table class="table table-bordered">
            <tr><th>Name of the Faculty</th><th>Designation</th><th>Name of School</th><th>View</th></tr>
            <tr>
              <td>Dr. Asha Rao</td>
              <td>Associate Professor</td>
              <td>SCOPE</td>
              <td><button type="button" class="btn" id="70123">+</button></td>
            </tr>
            <tr>
              <td>Dr. Asha Rao</td>
              <td>Associate Professor</td>
              <td>SCOPE</td>
              <td><button type="button" class="btn" id="70123">+</button></td>
            </tr>
            <tr>
              <td>Dr. Kiran Verma</td>
              <td>Assistant Professor</td>
              <td>SENSE</td>
              <td><button type="button" onclick="getEmployeeIdNo('70456')">+</button></td>
            </tr>
            <tr>
              <td>Missing Button</td>
              <td>Professor</td>
              <td>SAS</td>
              <td><span>-</span></td>
            </tr>
          </table>
        </div>"#;
        let data = parse_faculty_directory(html, 42);
        assert_eq!(data.update_time, 42);
        assert_eq!(data.entries.len(), 2);
        assert_eq!(data.entries[0].emp_id, "70123");
        assert_eq!(data.entries[0].name, "Dr. Asha Rao");
        assert_eq!(data.entries[0].designation, "Associate Professor");
        assert_eq!(data.entries[0].school, "SCOPE");
        assert_eq!(data.entries[1].emp_id, "70456");
        assert_eq!(data.entries[1].school, "SENSE");
    }

    #[test]
    fn parses_detail_fields_photo_and_open_hours() {
        let html = r#"
        <table class="table table-bordered">
          <tr><td>Name of the Faculty</td><td>Dr. Asha Rao</td><td rowspan="8"><img src="data:image/jpeg;base64,/9j/AA BB=="/></td></tr>
          <tr><td>Designation</td><td>Associate Professor</td></tr>
          <tr><td>Name of Department</td><td>CSE</td></tr>
          <tr><td>School / Centre Name</td><td>SCOPE</td></tr>
          <tr><td>E-Mail Id</td><td>asha.rao@vitap.ac.in</td></tr>
          <tr><td>Cabin Number</td><td>CB-214</td></tr>
          <tr><td>Intercom</td><td>5124</td></tr>
          <tr><td>Research Area of Specialization</td><td>Distributed Systems, Cloud Computing</td></tr>
          <tr><td>Additional Role</td><td>Program Chair</td></tr>
        </table>
        <table class="table table-bordered">
          <tr><th colspan="2">Open Hours</th></tr>
          <tr><th>Week Day</th><th>Timings</th></tr>
          <tr><td>MON</td><td>02:00 PM - 04:00 PM</td></tr>
          <tr><td>WED</td><td>10:00 AM - 12:00 PM</td></tr>
        </table>"#;
        let detail = parse_faculty_detail(html, "70123", 99);
        assert_eq!(detail.emp_id, "70123");
        assert_eq!(detail.name, "Dr. Asha Rao");
        assert_eq!(detail.designation, "Associate Professor");
        assert_eq!(detail.department, "CSE");
        assert_eq!(detail.school, "SCOPE");
        assert_eq!(detail.email, "asha.rao@vitap.ac.in");
        assert_eq!(detail.cabin, "CB-214");
        assert_eq!(detail.intercom, "5124");
        assert_eq!(detail.research, "Distributed Systems, Cloud Computing");
        assert_eq!(detail.photo, "/9j/AABB==");
        assert_eq!(detail.open_hours.len(), 2);
        assert_eq!(detail.open_hours[0].day, "MON");
        assert_eq!(detail.open_hours[0].timings, "02:00 PM - 04:00 PM");
        assert_eq!(detail.extra.len(), 1);
        assert_eq!(detail.extra[0].label, "Additional Role");
        assert_eq!(detail.extra[0].value, "Program Chair");
    }

    #[test]
    fn empty_or_garbage_html_never_panics() {
        let dir = parse_faculty_directory("<html><body>No records found</body></html>", 0);
        assert!(dir.entries.is_empty());
        let detail = parse_faculty_detail("<table><tr></tr><td>broken", "70123", 0);
        assert_eq!(detail.emp_id, "70123");
        assert!(detail.open_hours.is_empty());
    }
}
