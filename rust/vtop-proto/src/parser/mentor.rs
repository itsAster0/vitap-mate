//! The mentor (proctor) pages: `proctor/viewProctorDetails`, a table of
//! label/value rows, and `proctor/viewMessagesSendByProctor`, the messages
//! of the last week.

use super::html::{for_each_element, for_each_row_all_cells};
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

/// Each table's first non-empty row names the columns; every later row is a
/// message, kept as heading/cell pairs since VTOP's columns are not fixed.
/// With no messages the page has no table.
pub fn parse_messages(html: &str) -> Vec<MentorMessage> {
    let mut messages = Vec::new();
    for_each_element(
        html,
        |tag, _| tag.eq_ignore_ascii_case("table"),
        |table| {
            let mut headings: Option<Vec<String>> = None;
            for_each_row_all_cells(table.inner, |_, cells, _| {
                let values: Vec<String> = cells.iter().map(|cell| word_text(cell)).collect();
                if values.iter().all(String::is_empty) {
                    return;
                }
                let Some(ref heading_row) = headings else {
                    headings = Some(values);
                    return;
                };
                let fields = values
                    .into_iter()
                    .enumerate()
                    .map(|(index, value)| ProfileField {
                        label: heading_row.get(index).cloned().unwrap_or_default(),
                        value,
                    })
                    .collect();
                messages.push(MentorMessage { fields });
            });
        },
    );
    messages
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

    fn pairs(html: &str) -> Vec<Vec<(String, String)>> {
        parse_messages(html)
            .into_iter()
            .map(|message| {
                message
                    .fields
                    .into_iter()
                    .map(|field| (field.label, field.value))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn mixed_th_and_td_cells_keep_document_order() {
        let html = "<table><tr><td>Sl.No</td><th>Message</th><td>Sent On</td></tr>\
            <tr><td>1</td><td>Hello</td><th>27-Oct-2026</th></tr></table>";
        let expected = [
            ("Sl.No", "1"),
            ("Message", "Hello"),
            ("Sent On", "27-Oct-2026"),
        ]
        .map(|(label, value)| (label.to_string(), value.to_string()));
        assert_eq!(pairs(html), [expected]);
    }

    #[test]
    fn empty_rows_before_the_header_are_skipped() {
        let html = "<table><tr></tr><tr><td> </td><td>&nbsp;</td></tr>\
            <tr><th>Message</th><th>Sent On</th></tr><tr><td></td><td></td></tr>\
            <tr><td>Hello</td><td>27-Oct-2026</td></tr></table>";
        let expected = [("Message", "Hello"), ("Sent On", "27-Oct-2026")]
            .map(|(label, value)| (label.to_string(), value.to_string()));
        assert_eq!(pairs(html), [expected]);
    }
}
