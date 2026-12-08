//! Biometric punch history.

use super::html::{find_header, for_each_row_all_cells, normalize_header, word_text_cow};
use super::word_text;
use crate::types::{BiometricData, BiometricRecord};

#[derive(Debug, Clone, Copy)]
struct Columns {
    serial: usize,
    punch_date: usize,
    punch_time: usize,
    venue: usize,
}

impl Default for Columns {
    fn default() -> Self {
        Self {
            serial: 0,
            punch_date: 1,
            punch_time: 2,
            venue: 3,
        }
    }
}

fn detect_columns(cells: &[&str]) -> Option<Columns> {
    if cells.len() < 4 {
        return None;
    }
    let headers: Vec<String> = cells.iter().map(|cell| normalize_header(cell)).collect();
    let serial = find_header(
        &headers,
        &[
            "sl.no",
            "sl. no",
            "sl no",
            "s.no",
            "sno",
            "serial",
            "serial no",
            "#",
        ],
        &["sl.no", "sl. no", "sl no", "s.no", "serial"],
    )?;
    let punch_date = find_header(&headers, &["punch date", "date"], &["punch date", "date"])?;
    let punch_time = find_header(&headers, &["punch time", "time"], &["punch time", "time"])?;
    let venue = find_header(&headers, &["venue", "location"], &["venue", "location"])?;
    if serial == punch_date
        || serial == punch_time
        || serial == venue
        || punch_date == punch_time
        || punch_date == venue
        || punch_time == venue
    {
        return None;
    }
    Some(Columns {
        serial,
        punch_date,
        punch_time,
        venue,
    })
}

pub fn parse_biometric(html: &str, requested_date: &str, now_unix: u64) -> BiometricData {
    let mut records = Vec::new();
    let mut cols = Columns::default();

    for_each_row_all_cells(html, |_, cells, is_th_only| {
        if let Some(detected) = detect_columns(cells) {
            cols = detected;
            return;
        }
        if is_th_only {
            return;
        }
        let (Some(serial_cell), Some(date_cell), Some(time_cell), Some(venue_cell)) = (
            cells.get(cols.serial),
            cells.get(cols.punch_date),
            cells.get(cols.punch_time),
            cells.get(cols.venue),
        ) else {
            return;
        };
        let serial = word_text_cow(serial_cell);
        if serial.eq_ignore_ascii_case("sl.no") || serial.parse::<u32>().is_err() {
            return;
        }
        records.push(BiometricRecord {
            serial: serial.into_owned(),
            punch_date: word_text(date_cell),
            punch_time: word_text(time_cell),
            venue: word_text(venue_cell),
        });
    });

    BiometricData {
        records,
        requested_date: requested_date.to_string(),
        update_time: now_unix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vtop_biometric_rows_and_skips_header() {
        let html = r#"<table><tr><td><b>Sl.No</b></td><td>Punch Date</td><td>Punch Time</td><td>Venue</td></tr>
            <tr><td>1</td><td>18/07/2026</td><td>19:38</td><td>MH2-IN-6-(349)</td></tr></table>"#;
        let data = parse_biometric(html, "18/07/2026", 0);
        assert_eq!(data.records.len(), 1);
        assert_eq!(data.records[0].punch_time, "19:38");
        assert_eq!(data.records[0].venue, "MH2-IN-6-(349)");

        let extra_col = r#"<table><tr><td>1</td><td>18/07/2026</td><td>19:38</td><td>MH2-IN-6-(349)</td><td>FACE</td></tr></table>"#;
        let data = parse_biometric(extra_col, "18/07/2026", 0);
        assert_eq!(data.records.len(), 1);
        assert_eq!(data.records[0].venue, "MH2-IN-6-(349)");
    }

    #[test]
    fn detects_th_headers_and_inserted_columns() {
        let html = r#"<table>
            <thead><tr>
                <th><input type="checkbox" /></th>
                <th>Sl.No.</th>
                <th>Date</th>
                <th>Time</th>
                <th>Device Mode</th>
                <th>Location</th>
            </tr></thead>
            <tbody><tr>
                <td><input type="checkbox" /></td>
                <td>1</td>
                <td>19/07/2026</td>
                <td>08:15</td>
                <td>FACE</td>
                <td>AB2-GF-Gate</td>
            </tr></tbody>
        </table>"#;
        let data = parse_biometric(html, "19/07/2026", 42);
        assert_eq!(data.records.len(), 1);
        assert_eq!(data.records[0].serial, "1");
        assert_eq!(data.records[0].punch_date, "19/07/2026");
        assert_eq!(data.records[0].punch_time, "08:15");
        assert_eq!(data.records[0].venue, "AB2-GF-Gate");
    }

    #[test]
    fn detects_td_headers_with_reordered_columns() {
        let html = r#"<table>
            <tr><td>Venue</td><td>Punch Time</td><td>Punch Date</td><td>Sl. No.</td></tr>
            <tr><td>Central Library</td><td>14:05</td><td>20/07/2026</td><td>2</td></tr>
        </table>"#;
        let data = parse_biometric(html, "20/07/2026", 0);
        assert_eq!(data.records.len(), 1);
        assert_eq!(data.records[0].serial, "2");
        assert_eq!(data.records[0].punch_date, "20/07/2026");
        assert_eq!(data.records[0].punch_time, "14:05");
        assert_eq!(data.records[0].venue, "Central Library");
    }
}
