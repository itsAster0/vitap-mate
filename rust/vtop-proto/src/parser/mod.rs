//! HTML parsers for VTOP pages. Each takes the raw page and returns the
//! typed data from [`crate::types`]; none of them touch the network.
//!
//! Parsers never panic on unexpected markup: rows that do not have the
//! expected shape are skipped and missing cells read as empty strings.

pub mod attendance;
pub mod biometric;
pub mod calendar;
pub mod course_page;
pub mod exam_schedule;
pub mod faculty;
pub mod grade_history;
pub mod grades;
pub mod hostel;
pub(crate) mod html;
pub mod marks;
pub mod mentor;
pub mod page;
pub mod profile;
pub mod timetable;

pub(crate) use html::{compact_cell, compact_text, word_cell, word_text};

#[cfg(test)]
mod tests {
    use super::*;

    fn first_td(html_src: &str) -> String {
        let cell = html::find_first(html_src, |tag, _| tag.eq_ignore_ascii_case("td")).expect("td");
        format!("{}|{}", compact_text(cell.inner), word_text(cell.inner))
    }

    #[test]
    fn text_helpers_match_the_original_cleanup() {
        assert_eq!(
            first_td("<table><tr><td>\t Data\tStructures \n</td></tr></table>"),
            "DataStructures|Data Structures"
        );
        assert_eq!(
            first_td("<table><tr><td><b>A</b>  <i>B</i></td></tr></table>"),
            "A  B|A B"
        );
    }
}
