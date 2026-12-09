//! Academic calendar: the semester's month list and each month's grid.

use super::html::{Tag, Tags, for_each_descendant, for_each_element, js_call_args};
use super::word_text;
use crate::types::CalendarEntry;

/// The `calDate` of every month button on the semester's calendar page
/// (`getDateForSemesterPreview`), e.g. `01-JUL-2026`, in page order.
pub fn parse_calendar_months(html: &str) -> Vec<String> {
    let mut months = Vec::new();
    for tok in Tags::new(html) {
        if let Tag::Start { name, attrs, .. } = tok
            && (name.eq_ignore_ascii_case("a") || name.eq_ignore_ascii_case("button"))
            && let Some(onclick) = attrs.get_raw("onclick")
            && onclick.contains("processViewCalendar(")
            && let Some(args) = js_call_args(onclick, "processViewCalendar")
            && let Some(date) = args.into_iter().next()
            && month_of(&date).is_some()
        {
            months.push(date);
        }
    }
    months
}

/// If `text` is a single outer parenthesized note such as `"(Exam Days)"`,
/// returns the trimmed text inside the parentheses.
fn parenthesized_note(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('(')?.strip_suffix(')')?;
    let mut depth = 1usize;
    for ch in inner.chars() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return None;
                }
            }
            _ => {}
        }
    }
    (depth == 1).then_some(inner.trim())
}

/// The entries of one month page (`processViewCalendar`). [`cal_date`] is
/// the `01-OCT-2026` the page was requested with; the cells only hold the
/// day of the month.
pub fn parse_calendar_month(html: &str, cal_date: &str) -> Vec<CalendarEntry> {
    let Some((year, month)) = month_of(cal_date) else {
        return Vec::new();
    };
    let mut entries: Vec<CalendarEntry> = Vec::new();
    let mut spans: Vec<String> = Vec::new();

    for_each_element(
        html,
        |tag, _| tag.eq_ignore_ascii_case("td"),
        |cell| {
            spans.clear();
            for_each_descendant(
                cell.inner,
                |tag, _| tag.eq_ignore_ascii_case("span"),
                |span| {
                    let text = word_text(span.inner);
                    if !text.is_empty() {
                        spans.push(text);
                    }
                },
            );
            let Some(day) = spans.first().and_then(|day| day.parse::<u32>().ok()) else {
                return;
            };
            if !(1..=31).contains(&day) {
                return;
            }
            let date = format!("{year:04}-{month:02}-{day:02}");
            let cell_start = entries.len();
            // After the day: "Kind - Group" events optionally followed by "(Note)".
            for span in spans.get(1..).unwrap_or_default() {
                if let Some(note) = parenthesized_note(span) {
                    if entries.len() > cell_start
                        && let Some(prev) = entries.last_mut()
                        && prev.note.is_empty()
                    {
                        prev.note = note.to_string();
                    }
                    continue;
                }
                let (kind, group) = span.rsplit_once(" - ").unwrap_or((span.as_str(), ""));
                entries.push(CalendarEntry {
                    date: date.clone(),
                    kind: kind.trim().to_string(),
                    group: group.trim().to_string(),
                    note: String::new(),
                });
            }
        },
    );
    entries
}

/// (year, month 1-12) of a `01-OCT-2026` calendar date.
pub fn month_of(cal_date: &str) -> Option<(u32, u32)> {
    let mut parts = cal_date.split('-');
    let _day = parts.next()?;
    let month = crate::dates::parse_month_ascii_ci(parts.next()?)?;
    let year = parts.next()?.parse().ok()?;
    Some((year, month))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_of_reads_vtop_dates() {
        assert_eq!(month_of("01-OCT-2026"), Some((2026, 10)));
        assert_eq!(month_of("01-oct-2026"), Some((2026, 10)));
        assert_eq!(month_of("01-XYZ-2026"), None);
        assert_eq!(month_of(""), None);
    }

    #[test]
    fn parse_calendar_months_supports_links_buttons_and_quote_styles() {
        let html = r#"
            <a onclick="javascript:processViewCalendar(&#39;01-JUL-2026&#39;);">JUL</a>
            <button type="button" onclick='processViewCalendar("01-AUG-2026")'>AUG</button>
            <button onclick="processViewCalendar(&quot;01-SEP-2026&quot;)">SEP</button>
            <button onclick="processViewCalendar('not-a-date')">BAD</button>
            <div onclick="processViewCalendar('01-OCT-2026')">DIV</div>
        "#;
        assert_eq!(
            parse_calendar_months(html),
            vec!["01-JUL-2026", "01-AUG-2026", "01-SEP-2026"]
        );
    }

    #[test]
    fn a_cell_with_two_events_gives_two_entries() {
        let html = "<table><tr><td><span>5</span>\
            <span>Holiday - General (Semester)</span><span>(Holiday)</span>\
            <span>CAT - I - Freshers</span><span>(Exam Days)</span></td></tr></table>";
        let entries = parse_calendar_month(html, "01-AUG-2026");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].date, "2026-08-05");
        assert_eq!(entries[1].kind, "CAT - I");
        assert_eq!(entries[1].group, "Freshers");
        assert_eq!(entries[1].note, "Exam Days");
    }

    #[test]
    fn handles_stray_empty_spans_and_missing_notes() {
        let html = "<table><tr>\
            <td><span>4</span><span>Instructional Day - General (Semester)</span></td>\
            <td><span class=\"dot\"></span><span>5</span><span>   </span>\
                <span>(Orphan Note)</span>\
                <span>Holiday - General (Semester)</span>\
                <span></span>\
                <span>CAT - I - Freshers</span><span> </span><span>(Exam Days)</span></td>\
        </tr></table>";
        let entries = parse_calendar_month(html, "01-AUG-2026");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].date, "2026-08-04");
        assert_eq!(entries[0].note, "");

        assert_eq!(entries[1].date, "2026-08-05");
        assert_eq!(entries[1].kind, "Holiday");
        assert_eq!(entries[1].group, "General (Semester)");
        assert_eq!(entries[1].note, "");

        assert_eq!(entries[2].date, "2026-08-05");
        assert_eq!(entries[2].kind, "CAT - I");
        assert_eq!(entries[2].group, "Freshers");
        assert_eq!(entries[2].note, "Exam Days");
    }
}
