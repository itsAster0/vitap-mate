//! Biometric punch history.

use super::html::{for_each_row_cells, word_text_cow};
use super::word_text;
use crate::types::{BiometricData, BiometricRecord};

pub fn parse_biometric(html: &str, requested_date: &str, now_unix: u64) -> BiometricData {
    let mut records = Vec::new();
    for_each_row_cells(html, |_, cells| {
        let Some([serial, punch_date, punch_time, venue]) = cells.get(0..4) else {
            return;
        };
        let serial = word_text_cow(serial);
        if serial.eq_ignore_ascii_case("sl.no") || serial.parse::<u32>().is_err() {
            return;
        }
        records.push(BiometricRecord {
            serial: serial.into_owned(),
            punch_date: word_text(punch_date),
            punch_time: word_text(punch_time),
            venue: word_text(venue),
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
}
