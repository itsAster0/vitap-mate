//! The mentor (proctor) pages: `proctor/viewProctorDetails`, a table of
//! label/value rows, and `proctor/viewMessagesSendByProctor`, the messages
//! of the last week.

use super::html::for_each_element;
use super::profile::groups;
use super::word_text;
use crate::types::{MentorData, MentorMessage, ProfileField};

pub fn parse_mentor(details_html: &str, messages_html: &str, now_unix: u64) -> MentorData {
    MentorData {
        details: groups(details_html)
            .into_iter()
            .flat_map(|group| group.fields)
            .collect(),
        messages: parse_messages(messages_html),
        update_time: now_unix,
    }
}

/// Each table's first row names the columns; every later row is a
/// message, kept as heading/cell pairs since VTOP's columns are not fixed.
/// With no messages the page has no table.
pub fn parse_messages(html: &str) -> Vec<MentorMessage> {
    let mut messages = Vec::new();
    for_each_element(
        html,
        |tag, _| tag.eq_ignore_ascii_case("table"),
        |table| {
            let mut headings: Option<Vec<String>> = None;
            for_each_element(
                table.inner,
                |tag, _| tag.eq_ignore_ascii_case("tr"),
                |row| {
                    let values = cells(row.inner);
                    let Some(ref heading_row) = headings else {
                        headings = Some(values);
                        return;
                    };
                    if values.iter().all(String::is_empty) {
                        return;
                    }
                    let fields = values
                        .into_iter()
                        .enumerate()
                        .map(|(index, value)| ProfileField {
                            label: heading_row.get(index).cloned().unwrap_or_default(),
                            value,
                        })
                        .collect();
                    messages.push(MentorMessage { fields });
                },
            );
        },
    );
    messages
}

fn cells(row_html: &str) -> Vec<String> {
    let mut headings = Vec::new();
    let mut data_cells = Vec::new();
    for_each_element(
        row_html,
        |tag, _| tag.eq_ignore_ascii_case("th") || tag.eq_ignore_ascii_case("td"),
        |cell| {
            if cell.name.eq_ignore_ascii_case("th") {
                headings.push(word_text(cell.inner));
            } else {
                data_cells.push(word_text(cell.inner));
            }
        },
    );
    headings.extend(data_cells);
    headings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_details_and_messages() {
        let details = r#"<table><tr><td> Faculty ID</td><td>10001</td><td rowspan="9"><img src="a.png"></td></tr>
            <tr><td>Faculty Email</td><td>a@vitap.ac.in</td></tr></table>"#;
        let messages = r#"<table><tr><th>Sl.No</th><th>Message</th><th>Sent On</th></tr>
            <tr><td>1</td><td>Meet me  at noon</td><td>27-Oct-2026</td></tr></table>"#;
        let data = parse_mentor(details, messages, 0);
        assert_eq!(data.details.len(), 2);
        assert_eq!(data.details[0].label, "Faculty ID");
        assert_eq!(data.details[1].value, "a@vitap.ac.in");
        assert_eq!(data.messages.len(), 1);
        assert_eq!(data.messages[0].fields[1].label, "Message");
        assert_eq!(data.messages[0].fields[1].value, "Meet me at noon");
    }

    #[test]
    fn no_messages_is_empty() {
        let html = "<h3>No Messages Sent by Mentee/Faculty Adviser</h3>";
        assert!(parse_messages(html).is_empty());
    }
}
