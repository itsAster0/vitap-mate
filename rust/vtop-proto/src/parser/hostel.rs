//! Hostel outing pages (general, vacation and weekend).
//!
//! Both pages are the request form followed by the student's requests in
//! `table#BookingRequests`. The form's limits (offered hours, slots, places,
//! date range, allowed weekdays) are read from the page itself so the app
//! follows VTOP when they change; the defaults below are what VTOP served
//! when this was written and only apply when a value cannot be read.

use super::html::{
    Element, Tag, Tags, collapse_whitespace, find_first, for_each_descendant, for_each_element,
    normalize_header,
};
use super::word_text;
use crate::dates::{day_number, days_in_month, iso_date, parse_iso_date, parse_month_prefix_ci};
use crate::types::{
    GeneralOutingData, GeneralOutingRecord, OutingApplyResult, OutingCancelResult, OutingOption,
    OutingStudent, WeekendOutingData, WeekendOutingRecord,
};

const DEFAULT_OUT_HOURS: std::ops::RangeInclusive<u8> = 6..=22;
const DEFAULT_IN_HOURS: std::ops::RangeInclusive<u8> = 6..=20;
const DEFAULT_TEXT_LENGTH: u32 = 20;
const DEFAULT_GENERAL_DAYS_AHEAD: u32 = 30;
const DEFAULT_GENERAL_DAYS_AWAY: u32 = 15;
const DEFAULT_VACATION_DAYS: u32 = 30;
const DEFAULT_WEEKEND_DAYS_AHEAD: u32 = 6;
const DEFAULT_WEEKEND_DAYS: [u8; 2] = [0, 1];

pub fn parse_general_outing(html: &str, now_unix: u64) -> GeneralOutingData {
    GeneralOutingData {
        max_days_ahead: datepicker_number(html, "outDate", "maxDate")
            .unwrap_or(DEFAULT_GENERAL_DAYS_AHEAD),
        // `maxDate.setDate(maxDate.getDate() + 15)` once a leaving date is set.
        max_days_away: number_after(html, "getDate() +").unwrap_or(DEFAULT_GENERAL_DAYS_AWAY),
        ..leave_page(html, now_unix)
    }
}

/// The vacation request page: the general outing's form and list, with the
/// longest stay in `input#maxAllowed` (days, both ends counted) and no
/// leaving-day limit (`max_days_ahead` stays 0; the rules ignore it).
pub fn parse_vacation_outing(html: &str, now_unix: u64) -> GeneralOutingData {
    GeneralOutingData {
        max_days_ahead: datepicker_number(html, "outDate", "maxDate").unwrap_or(0),
        max_days_away: input_value(html, "maxAllowed")
            .parse()
            .ok()
            .filter(|days| *days > 0)
            .unwrap_or(DEFAULT_VACATION_DAYS),
        ..leave_page(html, now_unix)
    }
}

/// What the general and vacation pages share; the date limits are the
/// caller's.
fn leave_page(html: &str, now_unix: u64) -> GeneralOutingData {
    let table = booking_table(html);
    let records = table
        .map(request_rows)
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            let (from_date, from_time) = date_and_time(&row, "from date", "from time", "from");
            let (to_date, to_time) = date_and_time(&row, "to date", "to time", "to");
            GeneralOutingRecord {
                serial: row.serial(),
                place: row.cell("place of visit"),
                purpose: row.cell("purpose of visit"),
                from_date,
                from_time,
                to_date,
                to_time,
                status: row.cell("status"),
                pass_id: row.pass_id,
                cancel_id: row.cancel_id,
            }
        })
        .collect();

    GeneralOutingData {
        student: student(html),
        notice: notice(html, table.map(|t| (t.start, t.end))),
        records,
        out_hours: hours(html, "outTimeHr", DEFAULT_OUT_HOURS),
        in_hours: hours(html, "inTimeHr", DEFAULT_IN_HOURS),
        place_max_length: max_length(html, "placeOfVisit"),
        purpose_max_length: max_length(html, "purposeOfVisit"),
        max_days_ahead: 0,
        max_days_away: 0,
        update_time: now_unix,
    }
}

pub fn parse_weekend_outing(html: &str, now_unix: u64) -> WeekendOutingData {
    let table = booking_table(html);
    let records = table
        .map(request_rows)
        .unwrap_or_default()
        .into_iter()
        .map(|row| WeekendOutingRecord {
            serial: row.serial(),
            hostel_block: row.cell("hostel block"),
            room_number: row.cell("room number"),
            place: row.cell("place of visit"),
            purpose: row.cell("purpose of visit"),
            time_slot: row.cell("time"),
            date: normalize_date(&row.cell("date")),
            status: row.cell("status"),
            pass_id: row.pass_id,
            cancel_id: row.cancel_id,
        })
        .collect();

    WeekendOutingData {
        student: student(html),
        notice: notice(html, table.map(|t| (t.start, t.end))),
        records,
        places: options(html, "outPlace"),
        time_slots: options(html, "outTime"),
        purpose_max_length: max_length(html, "purposeOfVisit"),
        max_days_ahead: datepicker_number(html, "outingDate", "maxDate")
            .unwrap_or(DEFAULT_WEEKEND_DAYS_AHEAD),
        weekdays: allowed_weekdays(html),
        update_time: now_unix,
    }
}

/// Reads the page VTOP sends back after an application.
///
/// VTOP no longer shows a confirmation: the save handler just reloads the
/// outing page. So the request list is the evidence — [`requests_before`]
/// is how many requests there were before submitting, and one more now
/// means it went through. A message in the `success` / `jsonBom` inputs or a
/// coloured form-level span (outside the list, whose red "Waiting for ...
/// Approval" statuses are not errors) is passed on when present.
pub fn parse_apply_response(html: &str, requests_before: usize) -> OutingApplyResult {
    let table = booking_table(html);
    let success = non_null_input(html, "success");
    let error = notice(html, table.map(|t| (t.start, t.end)));
    let requests_now = table.map(request_rows).map_or(0, |rows| rows.len());

    if !error.is_empty() {
        return OutingApplyResult {
            applied: false,
            message: error,
        };
    }
    if !success.is_empty() || requests_now > requests_before {
        return OutingApplyResult {
            applied: true,
            message: if success.is_empty() {
                "Application submitted. Waiting for approval.".to_string()
            } else {
                success
            },
        };
    }
    OutingApplyResult {
        applied: false,
        message: if table.is_some() {
            "VTOP did not add the request. Check the list before trying again.".to_string()
        } else {
            "VTOP sent an unexpected response. Check your requests list before trying again."
                .to_string()
        },
    }
}

/// Reads the page VTOP sends back after a delete: the outing page reloaded.
/// The request is cancelled when no row carries [cancel_id] any more.
pub fn parse_cancel_response(html: &str, cancel_id: &str) -> OutingCancelResult {
    let table = booking_table(html);
    let error = notice(html, table.map(|t| (t.start, t.end)));
    if !error.is_empty() {
        return OutingCancelResult {
            cancelled: false,
            message: error,
        };
    }
    let Some(table) = table else {
        return OutingCancelResult {
            cancelled: false,
            message: "VTOP sent an unexpected response. Check your requests list to confirm."
                .to_string(),
        };
    };
    let still_there = request_rows(table)
        .iter()
        .any(|row| row.cancel_id == cancel_id);
    OutingCancelResult {
        cancelled: !still_there,
        message: if still_there {
            "VTOP did not cancel the request. Check the list.".to_string()
        } else {
            "Request cancelled.".to_string()
        },
    }
}

fn booking_table(html: &str) -> Option<Element<'_>> {
    find_first(html, |tag, attrs| {
        tag.eq_ignore_ascii_case("table") && attrs.eq_attr("id", "BookingRequests")
    })
}

/// One row of `#BookingRequests`, its cells keyed by normalized header.
struct RequestRow {
    cells: Vec<(String, String)>,
    pass_id: String,
    cancel_id: String,
}

impl RequestRow {
    fn cell(&self, header: &str) -> String {
        self.cells
            .iter()
            .find(|(name, _)| name == header)
            .map_or_default(|(_, value)| value.clone())
    }

    fn serial(&self) -> String {
        self.cells
            .iter()
            .find(|(name, _)| name == "s.no" || name == "sl.no")
            .map_or_default(|(_, value)| value.clone())
    }
}

fn request_rows(table: Element<'_>) -> Vec<RequestRow> {
    let mut headers = Vec::new();
    for_each_element(
        table.inner,
        |tag, _| tag.eq_ignore_ascii_case("th"),
        |th| headers.push(normalize_header(th.inner)),
    );

    let mut rows = Vec::new();
    let mut cells: Vec<&str> = Vec::with_capacity(16);
    for_each_element(
        table.inner,
        |tag, _| tag.eq_ignore_ascii_case("tr"),
        |row| {
            cells.clear();
            for_each_element(
                row.inner,
                |tag, _| tag.eq_ignore_ascii_case("td"),
                |td| cells.push(td.inner),
            );
            // DataTables renders "No data available in table" as one cell.
            if cells.is_empty() || cells.len() < headers.len() {
                return;
            }

            let mut pass_id = String::new();
            let mut cancel_id = String::new();
            for tok in Tags::new(row.inner) {
                let Tag::Start { name, attrs, .. } = tok else {
                    continue;
                };
                let is_link = name.eq_ignore_ascii_case("a");
                let delete_call = (is_link || name.eq_ignore_ascii_case("button"))
                    .then(|| attrs.get("onclick"))
                    .flatten()
                    .filter(|call| call.contains("deleteStudentBookingInfo"));
                if is_link && delete_call.is_none() {
                    if pass_id.is_empty()
                        && let Some(url) = attrs
                            .get("data-url")
                            .or_else(|| attrs.get("data-leave-url"))
                        && let Some(id) = url
                            .split('?')
                            .next()
                            .and_then(|path| path.rsplit('/').next())
                    {
                        pass_id = id.to_string();
                    }
                } else if cancel_id.is_empty()
                    && let Some(call) = delete_call
                {
                    // `deleteStudentBookingInfo(this.getAttribute('data-bookingId'))`
                    // with the id in `data-bookingId` (matched case-insensitively),
                    // or the id written into the call itself.
                    let raw = attrs
                        .get("data-bookingid")
                        .map(|id| id.into_owned())
                        .or_else(|| {
                            let (_, args) = call.split_once("deleteStudentBookingInfo(")?;
                            let arg = args.split(')').next()?.trim();
                            arg.starts_with('\'')
                                .then(|| arg.trim_matches('\'').to_string())
                        });
                    if let Some(id) = raw.map(|id| id.trim().to_string()).filter(|id| {
                        !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())
                    }) {
                        cancel_id = id;
                    }
                }
            }

            rows.push(RequestRow {
                cells: headers
                    .iter()
                    .cloned()
                    .zip(cells.iter().map(|c| word_text(c)))
                    .collect(),
                pass_id,
                cancel_id,
            });
        },
    );
    rows
}

/// VTOP leaves the student fields out while it is not taking applications.
fn student(html: &str) -> Option<OutingStudent> {
    let student = OutingStudent {
        registration_number: input_value(html, "regNo"),
        name: input_value(html, "name"),
        application_no: input_value(html, "applicationNo"),
        gender: input_value(html, "gender"),
        hostel_block: input_value(html, "hostelBlock"),
        room_number: input_value(html, "roomNo"),
        parent_contact_number: input_value(html, "parentContactNumber"),
    };
    (!student.registration_number.is_empty()).then_some(student)
}

/// VTOP's message about the form: the `jsonBom` input it raises as an error
/// popup (e.g. "You are eligible to fill this form from Tuesday 12:00AM to
/// Friday 11:59PM"), else a red form-level span, else the vacation page's
/// `.locked-banner` / `.lv-locked` (shown in place of the form while it is shut).
fn notice(html: &str, booking_range: Option<(usize, usize)>) -> String {
    let popup = non_null_input(html, "jsonBom");
    if !popup.is_empty() {
        return popup;
    }
    let mut found = String::new();
    for_each_descendant(
        html,
        |tag, attrs| tag.eq_ignore_ascii_case("span") && attrs.has("style"),
        |span| {
            if !found.is_empty() {
                return;
            }
            if let Some((start, end)) = booking_range
                && span.start >= start
                && span.start < end
            {
                return;
            }
            let style = span.attrs.get("style").unwrap_or_default().replace(' ', "");
            if style.to_ascii_lowercase().contains("color:red") {
                let text = word_text(span.inner);
                if !text.is_empty() {
                    found = text;
                }
            }
        },
    );
    if found.is_empty()
        && let Some(banner) = find_first(html, |tag, attrs| {
            tag.eq_ignore_ascii_case("div")
                && attrs.get("class").is_some_and(|class| {
                    class
                        .split_whitespace()
                        .any(|c| c == "locked-banner" || c == "lv-locked")
                })
        })
    {
        let mut parts = Vec::new();
        for_each_descendant(
            banner.inner,
            |tag, _| {
                tag.eq_ignore_ascii_case("h2")
                    || tag.eq_ignore_ascii_case("h3")
                    || tag.eq_ignore_ascii_case("p")
            },
            |el| {
                let text = word_text(el.inner);
                if !text.is_empty() {
                    parts.push(text);
                }
            },
        );
        found = if parts.is_empty() {
            word_text(banner.inner)
        } else {
            parts.join(" ")
        };
    }
    found
}

fn non_null_input(html: &str, id: &str) -> String {
    let value = input_value(html, id);
    if value.eq_ignore_ascii_case("null") {
        String::new()
    } else {
        value
    }
}

fn input_value(html: &str, id: &str) -> String {
    for tok in Tags::new(html) {
        if let Tag::Start { name, attrs, .. } = tok
            && name.eq_ignore_ascii_case("input")
            && attrs.eq_attr("id", id)
        {
            return attrs
                .get("value")
                .map_or_default(|value| collapse_whitespace(&value));
        }
    }
    String::new()
}

fn max_length(html: &str, id: &str) -> u32 {
    for tok in Tags::new(html) {
        if let Tag::Start { name, attrs, .. } = tok
            && name.eq_ignore_ascii_case("input")
            && attrs.eq_attr("id", id)
        {
            return attrs
                .get("maxlength")
                .and_then(|value| value.trim().parse().ok())
                .filter(|length| *length > 0)
                .unwrap_or(DEFAULT_TEXT_LENGTH);
        }
    }
    DEFAULT_TEXT_LENGTH
}

fn for_each_select_option(html: &str, id: &str, mut f: impl FnMut(&str)) {
    let Some(select) = find_first(html, |tag, attrs| {
        tag.eq_ignore_ascii_case("select") && attrs.eq_attr("id", id)
    }) else {
        return;
    };
    for_each_element(
        select.inner,
        |tag, _| tag.eq_ignore_ascii_case("option"),
        |option| {
            if let Some(value) = option.attrs.get("value") {
                f(&value);
            }
        },
    );
}

/// The options of `select#id`, without the empty placeholder.
fn options(html: &str, id: &str) -> Vec<OutingOption> {
    let mut out = Vec::new();
    for_each_select_option(html, id, |raw| {
        let value = raw.trim().to_string();
        if value.is_empty() {
            return;
        }
        out.push(OutingOption {
            // The label carries typos ("12:30 AM- 6:30PM" for the 12:30 PM
            // slot); the value is what VTOP stores and shows in the list.
            label: value.clone(),
            value,
        });
    });
    out
}

fn hours(html: &str, id: &str, default: std::ops::RangeInclusive<u8>) -> Vec<u8> {
    let mut hours = Vec::new();
    for_each_select_option(html, id, |raw| {
        if let Ok(hour) = raw.trim().parse::<u8>()
            && hour < 24
        {
            hours.push(hour);
        }
    });
    if !hours.is_empty() {
        return hours;
    }
    fill_hours(html, id).unwrap_or_else(|| default.collect())
}

/// Reads `fillHours("id", from, to)` (single or double quotes) when VTOP
/// populates `<select id="...">` from script instead of server-rendered options.
fn fill_hours(html: &str, id: &str) -> Option<Vec<u8>> {
    let rest = [format!("fillHours(\"{id}\""), format!("fillHours('{id}'")]
        .iter()
        .find_map(|marker| html.split_once(marker).map(|(_, rest)| rest))?;
    let args = rest.split(')').next()?;
    let mut nums = args.split(',').skip(1).filter_map(|part| {
        part.trim()
            .trim_matches(|c| c == '\'' || c == '"')
            .parse::<u8>()
            .ok()
    });
    let from = nums.next()?;
    let to = nums.next()?;
    (from <= to && to < 24).then(|| (from..=to).collect())
}

/// Reads a row's date and time from either VTOP's legacy split columns
/// (`From Date` + `From Time`) or the combined `From` / `To` column
/// (`"16 May 2026, 06:00 AM"`, `"05 Mar 2026, null"`).
fn date_and_time(
    row: &RequestRow,
    date_header: &str,
    time_header: &str,
    combined_header: &str,
) -> (String, String) {
    let date = row.cell(date_header);
    let time = row.cell(time_header);
    if !date.is_empty() || !time.is_empty() {
        return (normalize_date(&date), clean_time(&time));
    }
    let combined = row.cell(combined_header);
    if combined.is_empty() {
        return (String::new(), String::new());
    }
    if let Some((raw_date, raw_time)) = combined.split_once(',') {
        return (normalize_date(raw_date), clean_time(raw_time));
    }
    let words: Vec<&str> = combined.split_whitespace().collect();
    if let [d, m, y, rest @ ..] = words.as_slice()
        && !rest.is_empty()
        && let Some(iso) = parse_dmy_tokens(d, m, y)
    {
        return (iso, clean_time(&rest.join(" ")));
    }
    (normalize_date(&combined), String::new())
}

/// Normalizes VTOP's outing dates to `YYYY-MM-DD`:
/// `2026-05-16 00:00:00.0` or `16 May 2026` or `16-May-2026` → `2026-05-16`.
fn normalize_date(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") || trimmed == "-" {
        return String::new();
    }
    if let Some(day) = parse_iso_date(trimmed) {
        return iso_date(day);
    }
    let parts: Vec<&str> = trimmed
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|part| !part.is_empty())
        .collect();
    if let [d, m, y] = parts.as_slice()
        && let Some(iso) = parse_dmy_tokens(d, m, y)
    {
        return iso;
    }
    date_part(trimmed)
}

fn parse_dmy_tokens(day: &str, month: &str, year: &str) -> Option<String> {
    let day: i64 = day.parse().ok()?;
    let month = i64::from(parse_month_prefix_ci(month)?);
    let year: i64 = year.parse().ok()?;
    if !(1900..=2999).contains(&year) {
        return None;
    }
    let max_day = days_in_month(year, month)?;
    if !(1..=max_day).contains(&day) {
        return None;
    }
    Some(iso_date(day_number(day, month, year)))
}

fn clean_time(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") || trimmed == "-" {
        String::new()
    } else {
        trimmed.to_string()
    }
}

/// `2026-05-16 00:00:00.0` → `2026-05-16`.
fn date_part(value: &str) -> String {
    value
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string()
}

/// A number set for `key` in the `$("#id").datepicker({...})` or `$('#id').datepicker({...})`
/// call, e.g. `maxDate : '6'`. The first call wins; later ones are commented out.
fn datepicker_number(html: &str, id: &str, key: &str) -> Option<u32> {
    let start = html
        .find(&format!("#{id}\").datepicker("))
        .or_else(|| html.find(&format!("#{id}').datepicker(")))?;
    let call = html.get(start..)?.split("})").next()?;
    number_after(call, key)
}

/// The first unsigned number after `marker`, skipping `:`, quotes, `+` and spaces.
fn number_after(text: &str, marker: &str) -> Option<u32> {
    let (_, rest) = text.split_once(marker)?;
    let rest =
        rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '\'' | '"' | '+'));
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Weekdays left open by `beforeShowDay`, which blocks days with
/// `day != 2 && day != 3 ...` (0 = Sunday).
fn allowed_weekdays(html: &str) -> Vec<u8> {
    let Some((_, body)) = html.split_once("beforeShowDay") else {
        return DEFAULT_WEEKEND_DAYS.to_vec();
    };
    let body = body.split(']').next().unwrap_or_default();
    let blocked: Vec<u8> = body
        .split("!=")
        .skip(1)
        .filter_map(|after| {
            after
                .trim_start()
                .chars()
                .next()
                .and_then(|c| c.to_digit(10))
                .map(|day| day as u8)
        })
        .collect();
    if blocked.is_empty() {
        return DEFAULT_WEEKEND_DAYS.to_vec();
    }
    (0..7).filter(|day| !blocked.contains(day)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW_STYLE: &str = r##"style="border: 1px solid #195e86""##;

    fn general_page(form_open: bool, rows: &str) -> String {
        let student = if form_open {
            r##"<input value="23ABC4567" id="regNo" name="regNo" readonly />
               <input value="A STUDENT" id="name" />
               <input value="2024751891" id="applicationNo" />
               <input value="MALE" id="gender" />
               <input value="MH-2" id="hostelBlock" />
               <input value="911" id="roomNo" />
               <input value="9000000000" id="parentContactNumber" />"##
        } else {
            ""
        };
        format!(
            r##"<form id="outingForm">
              <input type="hidden" id="success" value="" />
              <input type="hidden" id="jsonBom" value="{notice}" />
              {student}
              <input id="placeOfVisit" maxlength="20" />
              <input id="purposeOfVisit" maxlength="25" />
              <select id="outTimeHr"><option value="">-- HH --</option>
                <option value="06">06</option><option value="22">22</option></select>
              <select id="inTimeHr"><option value="">-- HH --</option>
                <option value="06">06</option><option value="20">20</option>
                <!-- <option value="21">21</option> --></select>
            </form>
            <table id="BookingRequests"><thead><tr>
              <th>S.No</th><th>Registration Number</th><th>Place Of Visit</th>
              <th>Purpose Of Visit</th><th>From Date</th><th>From Time</th>
              <th>To Date</th><th>To Time</th><th>Action</th><th>Status</th>
              <th>Download OutPass</th></tr></thead><tbody>{rows}</tbody></table>
            <script>
              $("#outDate").datepicker({{ dateFormat: 'dd-M-yy', minDate: 0, maxDate: 30 }});
              maxDate.setDate(maxDate.getDate() + 15);
              /* $("#outDate").datepicker({{ minDate : '0', maxDate : 99 }}) */
            </script>"##,
            notice = if form_open {
                ""
            } else {
                "You are eligible to fill this form from Tuesday 12:00AM"
            },
        )
    }

    fn general_row(place: &str, status_colour: &str, status: &str, pass: &str) -> String {
        let link = if pass.is_empty() {
            String::new()
        } else {
            format!(r##"<a data-url="/vtop/hostel/downloadLeavePass/{pass}">x</a>"##)
        };
        format!(
            r##"<tr><td {ROW_STYLE}>1</td><td>23ABC4567</td><td>{place} </td>
            <td>ugadi
               trip</td><td>2026-03-18 00:00:00.0</td><td>01:00 PM</td>
            <td>2026-03-22 00:00:00.0</td><td>09:00 PM</td><td> </td>
            <td><span> <span style="color: {status_colour};">{status}</span></span></td>
            <td><span>{link}</span></td></tr>"##
        )
    }

    #[test]
    fn reads_general_requests_by_header() {
        let page = general_page(
            true,
            &format!(
                "{}{}",
                general_row("Home", "red", "Waiting for\n Warden's Approval", ""),
                general_row("Guntur", "green", "Leave Request Accepted", "L24790947224"),
            ),
        );
        let data = parse_general_outing(&page, 0);
        assert_eq!(data.records.len(), 2);
        let pending = &data.records[0];
        assert_eq!(pending.place, "Home");
        assert_eq!(pending.purpose, "ugadi trip");
        assert_eq!(pending.from_date, "2026-03-18");
        assert_eq!(pending.to_time, "09:00 PM");
        assert_eq!(pending.status, "Waiting for Warden's Approval");
        assert_eq!(pending.pass_id, "");
        assert_eq!(data.records[1].pass_id, "L24790947224");
        // The pending status is red but lives in the list: not a notice.
        assert_eq!(data.notice, "");
    }

    #[test]
    fn reads_general_form_limits_from_the_page() {
        let data = parse_general_outing(&general_page(true, ""), 0);
        let student = data.student.expect("form is open");
        assert_eq!(student.registration_number, "23ABC4567");
        assert_eq!(student.hostel_block, "MH-2");
        assert_eq!(data.out_hours, vec![6, 22]);
        // The commented-out 21 must not count.
        assert_eq!(data.in_hours, vec![6, 20]);
        assert_eq!(data.place_max_length, 20);
        assert_eq!(data.purpose_max_length, 25);
        assert_eq!(data.max_days_ahead, 30);
        assert_eq!(data.max_days_away, 15);
    }

    #[test]
    fn closed_form_has_no_student_and_carries_the_notice() {
        let data = parse_general_outing(&general_page(false, ""), 0);
        assert!(data.student.is_none());
        assert!(data.notice.starts_with("You are eligible"));
    }

    #[test]
    fn reads_the_vacation_page() {
        let open = general_page(true, &general_row("Home", "red", "Waiting", ""))
            .replace(", maxDate: 30", "")
            .replace(
                "<form id=\"outingForm\">",
                "<form id=\"outingForm\"><input type=\"hidden\" id=\"maxAllowed\" value=\"21\" />",
            );
        let data = parse_vacation_outing(&open, 7);
        assert!(data.student.is_some());
        assert_eq!(data.records.len(), 1);
        assert_eq!((data.max_days_ahead, data.max_days_away), (0, 21));
        assert_eq!(data.update_time, 7);

        let locked = r#"<div class="card locked-banner"><h3>Vacation requests are closed</h3>
            <p>You are not eligible right now.</p></div>"#;
        let data = parse_vacation_outing(locked, 0);
        assert!(data.student.is_none());
        assert_eq!(
            data.notice,
            "Vacation requests are closed You are not eligible right now."
        );
        assert_eq!(data.max_days_away, 30);
    }

    #[test]
    fn falls_back_when_the_form_is_missing() {
        let data = parse_general_outing("<html></html>", 0);
        assert!(data.records.is_empty());
        assert_eq!(data.out_hours.first(), Some(&6));
        assert_eq!(data.out_hours.last(), Some(&22));
        assert_eq!(data.in_hours.last(), Some(&20));
        assert_eq!(data.place_max_length, 20);
        assert_eq!(data.max_days_ahead, 30);
    }

    const WEEKEND_PAGE: &str = r##"
        <input type="hidden" id="jsonBom" value="" />
        <input value="23ABC4567" id="regNo" />
        <span style="font-size: 20px; color: red; text-align: center;"></span>
        <select name="outPlace" id="outPlace">
          <option value="Vijayawada">Vijayawada</option>
          <option value="Others">Others</option></select>
        <input id="purposeOfVisit" maxlength="20" />
        <select name="outTime" id="outTime">
          <!-- <option value="7 AM - 1PM">7 AM - 1PM</option> -->
          <option value="9:30 AM- 3:30PM">9:30 AM- 3:30PM</option>
          <option value="12:30 PM- 6:30PM">12:30 AM- 6:30PM</option></select>
        <table id="BookingRequests"><thead><tr>
          <th>S.No</th><th>Registration Number</th><th>Hostel Block</th>
          <th>Room Number</th><th>Place Of Visit</th><th>Purpose Of Visit</th>
          <th>Time</th><!-- <th>Contact Number</th> --><th>Date</th>
          <th>Action</th><th>Status</th><th>Download OutPass</th></tr></thead>
        <tbody><tr><td>1</td><td>23ABC4567</td><td>MH-4</td><td>211</td>
          <td>Vijayawada</td><td>Movie </td><td>9:30 AM- 3:30PM</td>
          <td>2026-03-29</td><td></td>
          <td><span><span style="color: green;">Outing
            Request Accepted</span></span></td>
          <td><a data-leave-url="/vtop/hostel/downloadOutingForm/W24859931194">
            Download</a></td></tr></tbody></table>
        <script>
          $("#outingDate").datepicker({ autoClose : true, dateFormat : 'dd-M-yy',
            minDate : '0', maxDate : '6',
            beforeShowDay : function(d) { var day = d.getDay();
              return [ day != 2 && day != 3 && day != 4
                && day != 5 && day != 6 ]; }, })
        </script>"##;

    #[test]
    fn reads_weekend_page() {
        let data = parse_weekend_outing(WEEKEND_PAGE, 0);
        assert!(data.student.is_some());
        assert_eq!(data.notice, "");
        assert_eq!(data.places.len(), 2);
        assert_eq!(data.places[0].value, "Vijayawada");
        // Commented-out slots are ignored and the value wins over a typo'd label.
        assert_eq!(data.time_slots.len(), 2);
        assert_eq!(data.time_slots[1].label, "12:30 PM- 6:30PM");
        assert_eq!(data.purpose_max_length, 20);
        assert_eq!(data.max_days_ahead, 6);
        assert_eq!(data.weekdays, vec![0, 1]);

        let record = &data.records[0];
        assert_eq!(record.hostel_block, "MH-4");
        assert_eq!(record.purpose, "Movie");
        assert_eq!(record.time_slot, "9:30 AM- 3:30PM");
        assert_eq!(record.date, "2026-03-29");
        assert_eq!(record.status, "Outing Request Accepted");
        assert_eq!(record.pass_id, "W24859931194");
    }

    #[test]
    fn weekdays_default_without_a_rule() {
        assert_eq!(allowed_weekdays("no picker here"), vec![0, 1]);
    }

    #[test]
    fn apply_counts_a_new_request_as_applied() {
        let before = general_page(
            true,
            &general_row("Home", "green", "Leave Request Accepted", "L1"),
        );
        let after = general_page(
            true,
            &format!(
                "{}{}",
                general_row("Guntur", "red", "Waiting for Warden's Approval", ""),
                general_row("Home", "green", "Leave Request Accepted", "L1"),
            ),
        );
        let requests_before = parse_general_outing(&before, 0).records.len();
        assert!(parse_apply_response(&after, requests_before).applied);
        let unchanged = parse_apply_response(&before, requests_before);
        assert!(!unchanged.applied);
    }

    #[test]
    fn apply_reports_vtop_error() {
        let page = r##"<input id="jsonBom" value="You have already applied for this weekend" />
            <table id="BookingRequests"></table>"##;
        let result = parse_apply_response(page, 0);
        assert!(!result.applied);
        assert_eq!(result.message, "You have already applied for this weekend");
    }

    /// The live markup of a request VTOP still lets the student delete,
    /// beside one it does not.
    fn cancellable_page(with_cancellable: bool) -> String {
        let cancellable = if with_cancellable {
            r##"<tr><td>1</td><td>23ABC4567</td><td>Home</td><td>Holidays</td>
              <td>2026-10-17 00:00:00.0</td><td>11:30 AM</td>
              <td>2026-10-21 00:00:00.0</td><td>08:00 PM</td>
              <td><span> <button id="eventsbtn" class="btn btn-danger btn-sm"
                onclick="deleteStudentBookingInfo(this.getAttribute('data-bookingId'));"
                data-bookingId="L25677109842"><span class="bi bi-trash-fill"></span></button></span></td>
              <td><span><span style="color: red;">Waiting for Mentor's Approval</span></span></td>
              <td></td></tr>"##
        } else {
            ""
        };
        format!(
            r##"<input id="jsonBom" value="" />
            <table id="BookingRequests"><thead><tr>
              <th>S.No</th><th>Registration Number</th><th>Place Of Visit</th>
              <th>Purpose Of Visit</th><th>From Date</th><th>From Time</th>
              <th>To Date</th><th>To Time</th><th>Action</th><th>Status</th>
              <th>Download OutPass</th></tr></thead><tbody>{cancellable}
              <tr><td>2</td><td>23ABC4567</td><td>Home</td><td>summer vacation</td>
              <td>2026-05-16 00:00:00.0</td><td>06:00 AM</td>
              <td>2026-07-16 00:00:00.0</td><td>08:00 PM</td><td> </td>
              <td><span><span style="color: red;">Waiting for Warden's Approval</span></span></td>
              <td></td></tr></tbody></table>"##
        )
    }

    #[test]
    fn reads_which_requests_can_be_cancelled() {
        let data = parse_general_outing(&cancellable_page(true), 0);
        assert_eq!(data.records.len(), 2);
        assert_eq!(data.records[0].cancel_id, "L25677109842");
        assert_eq!(data.records[1].cancel_id, "");
    }

    #[test]
    fn cancel_is_confirmed_by_the_row_going() {
        let gone = parse_cancel_response(&cancellable_page(false), "L25677109842");
        assert!(gone.cancelled);
        let kept = parse_cancel_response(&cancellable_page(true), "L25677109842");
        assert!(!kept.cancelled);
        let odd = parse_cancel_response("<html></html>", "L25677109842");
        assert!(!odd.cancelled);
    }

    #[test]
    fn datepicker_single_quotes_plus_and_data_url_query_string() {
        let html = r##"
            <script>
              $('#outDate').datepicker({ maxDate: "+14" });
              maxDate.setDate(maxDate.getDate() + "20");
            </script>
            <table id="BookingRequests">
              <thead><tr><th>S.No</th><th>Place Of Visit</th><th>Purpose Of Visit</th>
                <th>From Date</th><th>From Time</th><th>To Date</th><th>To Time</th>
                <th>Status</th><th>Download OutPass</th></tr></thead>
              <tbody><tr><td>1</td><td>Home</td><td>Break</td>
                <td>2026-10-17</td><td>10:00 AM</td><td>2026-10-19</td><td>06:00 PM</td>
                <td>Accepted</td>
                <td><a data-url="/vtop/hostel/downloadLeavePass/L999_01?csrf=abc">PDF</a></td>
              </tr></tbody>
            </table>"##;
        let data = parse_general_outing(html, 0);
        assert_eq!(data.max_days_ahead, 14);
        assert_eq!(data.max_days_away, 20);
        assert_eq!(data.records.len(), 1);
        assert_eq!(data.records[0].pass_id, "L999_01");
    }

    #[test]
    fn request_headers_accept_aliases_case_and_punctuation() {
        for serial in ["S.No", "S.No.", "Sl.No", "SL.NO.:"] {
            let general = cancellable_page(true)
                .replace("<th>S.No</th>", &format!("<th>{serial}</th>"))
                .replace("<th>Status</th>", "<th> STATUS : </th>");
            let data = parse_general_outing(&general, 0);
            assert_eq!(data.records[0].serial, "1", "{serial}");
            assert_eq!(data.records[0].status, "Waiting for Mentor's Approval");

            let weekend = WEEKEND_PAGE.replace("<th>S.No</th>", &format!("<th>{serial}</th>"));
            let data = parse_weekend_outing(&weekend, 0);
            assert_eq!(data.records[0].serial, "1", "{serial}");
        }
    }

    #[test]
    fn red_notice_matches_any_case() {
        for style in ["color:red", "Color: Red", "font-size: 20px; COLOR : RED;"] {
            let html = format!(r##"<span style="{style}">Form is closed</span>"##);
            assert_eq!(
                parse_general_outing(&html, 0).notice,
                "Form is closed",
                "{style}"
            );
        }
        let green = r##"<span style="COLOR: GREEN">Saved</span>"##;
        assert_eq!(parse_general_outing(green, 0).notice, "");
    }

    #[test]
    fn cancel_link_works_like_the_button() {
        for delete in [
            r##"<a data-bookingId="L1" onclick="deleteStudentBookingInfo(this.getAttribute('data-bookingId'));">x</a>"##,
            r##"<a onclick="deleteStudentBookingInfo('L1')">x</a>"##,
            r##"<a data-url="/vtop/hostel/delete/L1" onclick="deleteStudentBookingInfo(&#39;L1&#39;)">x</a>"##,
            r##"<button onclick="deleteStudentBookingInfo('L1')">x</button>"##,
        ] {
            let pass = r##"<a data-url="/vtop/hostel/downloadLeavePass/P9">PDF</a>"##;
            // The cancel control is found on either side of the pass link.
            for (action, download) in [(delete, pass), (pass, delete)] {
                let html = format!(
                    r##"<table id="BookingRequests"><tr><th>S.No</th><th>Action</th><th>Download</th></tr>
                    <tr><td>1</td><td>{action}</td><td>{download}</td></tr></table>"##
                );
                let data = parse_general_outing(&html, 0);
                assert_eq!(data.records[0].cancel_id, "L1", "{html}");
                assert_eq!(data.records[0].pass_id, "P9", "{html}");
                assert!(!parse_cancel_response(&html, "L1").cancelled);
            }
        }
    }

    #[test]
    fn reads_redesigned_general_and_vacation_pages() {
        let general = r##"
            <form id="outingForm">
              <input type="hidden" id="success" value="null" />
              <input type="hidden" id="jsonBom" value="null" />
              <input value="23ABC4567" id="regNo" name="regNo" readonly />
              <input value="A STUDENT" id="name" name="name" readonly />
              <input value="2024751891" id="applicationNo" name="applicationNo" readonly />
              <input value="MALE" id="gender" name="gender" readonly />
              <input value="MH-2" id="hostelBlock" name="hostelBlock" readonly />
              <input value="911" id="roomNo" name="roomNo" readonly />
              <input id="placeOfVisit" maxlength="20" />
              <input id="purposeOfVisit" maxlength="20" />
              <select id="outTimeHr"><option value="">HH</option></select>
              <select id="inTimeHr"><option value="">HH</option></select>
            </form>
            <table id="BookingRequests">
              <thead><tr>
                <th>S.No</th><th>Registration number</th><th>Place of visit</th>
                <th>Purpose of visit</th><th>From</th><th>To</th>
                <th>Action</th><th>Status</th><th>Out pass</th>
              </tr></thead>
              <tbody>
                <tr class="st-wait">
                  <td>1</td><td>23ABC4567</td><td>Home</td><td>summer vacation</td>
                  <td>16 May 2026, 06:00 AM</td><td>16 Jul 2026, 08:00 PM</td>
                  <td></td>
                  <td><span><span class="pill wait">Waiting for warden</span></span></td>
                  <td></td>
                </tr>
                <tr class="st-ok">
                  <td>2</td><td>23ABC4567</td><td>Tadepalligudem </td><td>General visit</td>
                  <td>26 Feb 2026, 06:00 AM</td><td>05 Mar 2026, null</td>
                  <td></td>
                  <td><span><span class="pill ok">Approved</span></span></td>
                  <td><span><a href="javascript:void(0);"
                    onclick="vtopDownload(this.getAttribute('data-url'))"
                    data-url="/vtop/hostel/downloadLeavePass/L24640467644">Download</a></span></td>
                </tr>
              </tbody>
            </table>
            <script>
              function fillHours(id, from, to) {}
              fillHours("outTimeHr", 7, 21);
              fillHours("inTimeHr", 8, 19);
              $("#outDate").datepicker({ dateFormat: 'dd-M-yy', minDate: 0, maxDate: 30 });
              maxDate.setDate(maxDate.getDate() + 15);
            </script>"##;
        let data = parse_general_outing(general, 42);
        assert!(data.student.is_some());
        assert_eq!(data.notice, "");
        assert_eq!(data.out_hours, (7..=21).collect::<Vec<_>>());
        assert_eq!(data.in_hours, (8..=19).collect::<Vec<_>>());
        assert_eq!((data.max_days_ahead, data.max_days_away), (30, 15));
        assert_eq!(data.records.len(), 2);
        assert_eq!(data.records[0].from_date, "2026-05-16");
        assert_eq!(data.records[0].from_time, "06:00 AM");
        assert_eq!(data.records[0].to_date, "2026-07-16");
        assert_eq!(data.records[0].to_time, "08:00 PM");
        assert_eq!(data.records[0].status, "Waiting for warden");
        assert_eq!(data.records[1].from_date, "2026-02-26");
        assert_eq!(data.records[1].from_time, "06:00 AM");
        assert_eq!(data.records[1].to_date, "2026-03-05");
        assert_eq!(data.records[1].to_time, "");
        assert_eq!(data.records[1].status, "Approved");
        assert_eq!(data.records[1].pass_id, "L24640467644");
        assert!(!parse_apply_response(general, 2).applied);

        let vacation = r##"
            <form id="outingForm">
              <input type="hidden" id="maxAllowed" value="19" />
              <input value="23ABC4567" id="regNo" readonly />
              <select id="outTimeHr"><option value="">HH</option></select>
              <select id="inTimeHr"><option value="">HH</option></select>
            </form>
            <table id="BookingRequests">
              <thead><tr>
                <th>S.No</th><th>Registration number</th><th>Place of visit</th>
                <th>Purpose of visit</th><th>From</th><th>To</th>
                <th>Action</th><th>Status</th><th>Out pass</th>
              </tr></thead>
              <tbody>
                <tr class="st-ok">
                  <td>1</td><td>23ABC4567</td><td>Guntur</td><td>Winter holidays</td>
                  <td>18 Dec 2026, 09:30 AM</td><td>06 Jan 2027, 08:00 PM</td>
                  <td></td>
                  <td><span><span class="pill ok">Approved</span></span></td>
                  <td><a data-url="/vtop/hostel/downloadLeavePass/L26203952015">Download</a></td>
                </tr>
              </tbody>
            </table>
            <script>
              fillHours("outTimeHr", 6, 22);
              fillHours("inTimeHr", 6, 20);
              $("#outDate").datepicker({ dateFormat: 'dd-M-yy', minDate: MIN_FROM, maxDate: VACATION_END });
            </script>"##;
        let data = parse_vacation_outing(vacation, 99);
        assert!(data.student.is_some());
        assert_eq!((data.max_days_ahead, data.max_days_away), (0, 19));
        assert_eq!(data.records.len(), 1);
        assert_eq!(data.records[0].from_date, "2026-12-18");
        assert_eq!(data.records[0].from_time, "09:30 AM");
        assert_eq!(data.records[0].to_date, "2027-01-06");
        assert_eq!(data.records[0].to_time, "08:00 PM");
        assert_eq!(data.records[0].pass_id, "L26203952015");

        let locked = r#"<div class="lv-locked"><h2>Vacation requests are closed</h2>
            <p>You are not eligible right now.</p></div>"#;
        let data = parse_vacation_outing(locked, 0);
        assert!(data.student.is_none());
        assert_eq!(
            data.notice,
            "Vacation requests are closed You are not eligible right now."
        );
    }
}
