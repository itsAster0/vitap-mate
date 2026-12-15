//! The student profile (`studentsRecord/StudentProfileAllView`).
//!
//! The page is a header card (photo, name, register number, VIT email,
//! program, school) and an accordion of label/value tables: personal,
//! educational, family, proctor and hostel information. The tables are read
//! generically, so their rows stay in VTOP's order and wording.

use super::html::{
    Attrs, Tag, Tags, decode_entities, find_element_end, find_first, for_each_element,
    for_each_row_cells,
};
use super::word_text;
use crate::types::{ProfileField, ProfileGroup, ProfileSection, StudentProfile};

pub fn parse_profile(html: &str, now_unix: u64) -> StudentProfile {
    let header = header_fields(html);
    let header_value = |key: &str| {
        header
            .iter()
            .find(|(label, _)| label.eq_ignore_ascii_case(key))
            .map_or_default(|(_, value)| value.clone())
    };
    let mut sections = Vec::new();
    for_each_element(
        html,
        |_, attrs| attrs.has_class("accordion-item"),
        |item| {
            let item_groups = groups(item.inner);
            if item_groups.is_empty() {
                return;
            }
            let title = find_first(item.inner, |_, attrs| attrs.has_class("accordion-header"))
                .map_or_default(|header| word_text(header.inner));
            sections.push(ProfileSection {
                title,
                groups: item_groups,
            });
        },
    );

    let mut name = header_name(html);
    if name.is_empty() {
        name = field(&sections, "STUDENT NAME");
    }
    let mut registration_number = header_value("REGISTER NUMBER");
    if registration_number.is_empty() {
        registration_number = field(&sections, "Register Number");
    }

    StudentProfile {
        name,
        registration_number,
        vit_email: header_value("VIT EMAIL"),
        program: header_value("PROGRAM & BRANCH"),
        school: header_value("SCHOOL NAME"),
        photo: photo(html),
        sections,
        update_time: now_unix,
    }
}

fn is_alert_or_notice(attrs: Attrs<'_>) -> bool {
    attrs.eq_attr("role", "alert")
        || attrs.get_raw("class").is_some_and(|raw| {
            let decoded = decode_entities(raw);
            decoded.split_whitespace().any(|cls| {
                cls.eq_ignore_ascii_case("alert")
                    || cls.eq_ignore_ascii_case("notice")
                    || cls.eq_ignore_ascii_case("banner")
                    || cls
                        .get(..6)
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("alert-"))
            })
        })
}

fn looks_like_student_name(text: &str) -> bool {
    if text.is_empty() || text.len() > 100 {
        return false;
    }
    if text.contains(':') || text.contains('!') || text.contains('?') {
        return false;
    }
    if text.split_whitespace().count() > 10 {
        return false;
    }
    let first_word = text.split_whitespace().next().unwrap_or("");
    !(first_word.eq_ignore_ascii_case("note")
        || first_word.eq_ignore_ascii_case("notice")
        || first_word.eq_ignore_ascii_case("important"))
}

/// First short name `<p>` in the header area, skipping alerts, notices, and
/// accordion bodies so banners never mask the student's name.
fn header_name(html: &str) -> String {
    let mut tags = Tags::new(html);
    while let Some(tok) = tags.next() {
        let Tag::Start {
            name, attrs, after, ..
        } = tok
        else {
            continue;
        };
        if is_alert_or_notice(attrs) || attrs.has_class("accordion-item") {
            let (_, elem_end) = find_element_end(html, name, after);
            tags.set_pos(elem_end);
            continue;
        }
        if name.eq_ignore_ascii_case("p") {
            let (inner_end, elem_end) = find_element_end(html, name, after);
            let inner = html.get(after..inner_end).unwrap_or("");
            tags.set_pos(elem_end);
            let text = word_text(inner);
            if looks_like_student_name(&text) {
                return text;
            }
        }
    }
    String::new()
}

/// The header card's `LABEL:` / value label pairs, keys without the colon.
fn header_fields(html: &str) -> Vec<(String, String)> {
    let mut labels = Vec::new();
    for_each_element(
        html,
        |tag, _| tag.eq_ignore_ascii_case("label"),
        |label| labels.push(word_text(label.inner)),
    );
    labels
        .windows(2)
        .filter_map(|pair| {
            let [key, value] = pair else {
                return None;
            };
            let key = key.strip_suffix(':')?.trim();
            (!value.ends_with(':')).then(|| (key.to_owned(), value.clone()))
        })
        .collect()
}

/// A section's rows: a lone (spanning) cell starts a new group, two or
/// more cells are a label and its value; anything after the value, like
/// the proctor's picture, is left out.
pub(crate) fn groups(html: &str) -> Vec<ProfileGroup> {
    let mut groups = vec![ProfileGroup {
        title: String::new(),
        fields: Vec::new(),
    }];
    for_each_row_cells(html, |_, cells| match cells {
        [title] => {
            let title = word_text(title);
            if !title.is_empty() {
                groups.push(ProfileGroup {
                    title,
                    fields: Vec::new(),
                });
            }
        }
        [label, value, ..] => {
            let label = word_text(label);
            if label.is_empty() {
                return;
            }
            if let Some(group) = groups.last_mut() {
                group.fields.push(ProfileField {
                    label,
                    value: word_text(value),
                });
            }
        }
        [] => {}
    });
    groups.retain(|group| !group.fields.is_empty());
    groups
}

/// The first value labelled `label` (any case) in any section.
fn field(sections: &[ProfileSection], label: &str) -> String {
    sections
        .iter()
        .flat_map(|section| &section.groups)
        .flat_map(|group| &group.fields)
        .find(|field| field.label.eq_ignore_ascii_case(label))
        .map_or_default(|field| field.value.clone())
}

/// The inline photo's base64, without the `data:...;base64,` prefix.
pub(crate) fn photo(html: &str) -> String {
    for tok in Tags::new(html) {
        if let Tag::Start { name, attrs, .. } = tok
            && name.eq_ignore_ascii_case("img")
            && let Some(src) = attrs.get("src")
            && src.starts_with("data:")
            && let Some((_, data)) = src.split_once("base64,")
        {
            return data.chars().filter(|c| !c.is_whitespace()).collect();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_header_groups_and_photo() {
        let html = r#"<div><img src="data:null;base64,/9j/AB CD=" /><p> JANE DOE </p>
            <label>REGISTER NUMBER:</label> <label>24ABC0001</label>
            <label>PROGRAM &amp; BRANCH:</label> <label>BTECH - CSE</label></div>
            <div class="accordion-item"><h2 class="accordion-header"><button><strong>PERSONAL
              INFORMATION</strong></button></h2><table>
              <tr><td>BLOOD GROUP</td><td colspan="2">O+</td></tr>
              <tr><td colspan="3">CURRENT ADDRESS</td></tr>
              <tr><td>CITY</td><td>GUNTUR</td><td></td></tr></table></div>
            <div class="accordion-item"><h2 class="accordion-header">EMPTY</h2></div>"#;
        let profile = parse_profile(html, 0);
        assert_eq!(profile.name, "JANE DOE");
        assert_eq!(profile.registration_number, "24ABC0001");
        assert_eq!(profile.program, "BTECH - CSE");
        assert_eq!(profile.photo, "/9j/ABCD=");
        assert_eq!(profile.sections.len(), 1);
        let section = &profile.sections[0];
        assert_eq!(section.title, "PERSONAL INFORMATION");
        assert_eq!(section.groups.len(), 2);
        assert_eq!(section.groups[0].fields[0].value, "O+");
        assert_eq!(section.groups[1].title, "CURRENT ADDRESS");
        assert_eq!(section.groups[1].fields[0].label, "CITY");
    }

    #[test]
    fn ignores_alert_and_note_paragraphs_when_finding_student_name() {
        let with_banners = r#"
            <div class="alert alert-info"><p>Please verify your details.</p></div>
            <p class="notice">Scheduled maintenance tonight</p>
            <p>Note: Contact your proctor if any detail is wrong.</p>
            <p>This is a very long informational paragraph explaining the university profile update policy and how students should contact their mentors for corrections.</p>
            <div><p>ALICE SMITH</p></div>
        "#;
        let profile = parse_profile(with_banners, 0);
        assert_eq!(profile.name, "ALICE SMITH");

        let fallback_to_table = r#"
            <div class="alert alert-warning"><p>Update your phone number</p></div>
            <p>NOTE: Profile editing closes Friday.</p>
            <div class="accordion-item">
                <h2 class="accordion-header">PERSONAL INFORMATION</h2>
                <p>Table intro text</p>
                <table><tr><td>STUDENT NAME</td><td>BOB JONES</td></tr></table>
            </div>
        "#;
        let profile = parse_profile(fallback_to_table, 0);
        assert_eq!(profile.name, "BOB JONES");
    }

    #[test]
    fn header_value_lookup_is_case_insensitive() {
        let html = r#"
            <div>
                <p>JANE DOE</p>
                <label>Register Number:</label><label>24ABC0001</label>
                <label>Vit Email:</label><label>jane@vitapstudent.ac.in</label>
                <label>Program &amp; Branch:</label><label>BTECH - CSE</label>
                <label>School Name:</label><label>SCOPE</label>
            </div>
        "#;
        let profile = parse_profile(html, 0);
        assert_eq!(profile.registration_number, "24ABC0001");
        assert_eq!(profile.vit_email, "jane@vitapstudent.ac.in");
        assert_eq!(profile.program, "BTECH - CSE");
        assert_eq!(profile.school, "SCOPE");
    }
}
