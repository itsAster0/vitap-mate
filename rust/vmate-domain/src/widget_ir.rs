//! Cacheable results of WidgetSpec.view and LiveCardSpec.view in scripts/engine.d.luau.
//! The cache key includes the widget size. Reading either view needs no script runtime.

#![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))]

use crate::ui_ir::Tone;
use serde::{Deserialize, Serialize};

pub const MAX_WIDGET_ROWS: usize = 64;
pub const MAX_WIDGET_TEXT_BYTES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct WidgetRow {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supporting: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default)]
    pub tone: Tone,
}

/// WidgetView. A short widget shows a single row, a tall one can include the rest of the agenda.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct WidgetSnapshot {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<WidgetRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_ms: Option<f64>,
}

/// The system animates progress between these Unix millisecond timestamps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct LiveCardView {
    pub title: String,
    pub text: String,
    pub icon: String,
    #[serde(default)]
    pub tone: Tone,
    pub from_ms: f64,
    pub to_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotError {
    TooManyRows,
    TextTooLong,
    InvalidTime,
}

fn check_text(fields: &[Option<&str>]) -> Result<(), SnapshotError> {
    if fields
        .iter()
        .flatten()
        .any(|s| s.len() > MAX_WIDGET_TEXT_BYTES)
    {
        return Err(SnapshotError::TextTooLong);
    }
    Ok(())
}

// Luau numbers can represent every integer millisecond exactly up to 2^53 - 1.
fn valid_ms(ms: f64) -> bool {
    ms.is_finite() && ms.abs() < 9_007_199_254_740_992.0 && ms.fract() == 0.0
}

pub fn validate_widget_snapshot(view: &WidgetSnapshot) -> Result<(), SnapshotError> {
    if view.rows.len() > MAX_WIDGET_ROWS {
        return Err(SnapshotError::TooManyRows);
    }
    if view.next_ms.is_some_and(|ms| !valid_ms(ms)) {
        return Err(SnapshotError::InvalidTime);
    }
    check_text(&[
        Some(&view.title),
        view.value.as_deref(),
        view.empty.as_deref(),
        view.route.as_deref(),
    ])?;
    for row in &view.rows {
        check_text(&[
            Some(&row.title),
            row.supporting.as_deref(),
            row.at.as_deref(),
        ])?;
    }
    Ok(())
}

pub fn validate_live_card(card: &LiveCardView) -> Result<(), SnapshotError> {
    if !valid_ms(card.from_ms) || !valid_ms(card.to_ms) || card.from_ms >= card.to_ms {
        return Err(SnapshotError::InvalidTime);
    }
    check_text(&[
        Some(&card.title),
        Some(&card.text),
        Some(&card.icon),
        card.route.as_deref(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json, to_value};

    #[test]
    fn empty_short_and_tall_round_trip() {
        let row = json!({"title":"Calculus", "supporting":"AB2", "at":"9:00 AM", "tone":"accent"});
        for wire in [
            json!({"title":"Timetable", "empty":"No classes coming up"}),
            json!({"title":"Now", "value":"Calculus", "rows":[row]}),
            json!({"title":"Today", "rows":[row,row], "route":"timetable", "next_ms":1234.0}),
        ] {
            let view: WidgetSnapshot = from_value(wire.clone()).unwrap();
            assert_eq!(validate_widget_snapshot(&view), Ok(()));
            assert_eq!(to_value(view).unwrap(), wire);
        }
        assert!(from_value::<WidgetSnapshot>(json!({"title":"Now", "extra":1})).is_err());
        assert!(from_value::<WidgetRow>(json!({"title":"Class", "extra":1})).is_err());
    }

    #[test]
    fn bounds_apply_to_the_last_row_and_count_utf8_bytes() {
        let mut view: WidgetSnapshot = from_value(json!({"title":"Attendance"})).unwrap();
        let row = from_value(json!({"title":"Lab", "supporting":"é".repeat(128)})).unwrap();
        view.rows = vec![row; MAX_WIDGET_ROWS];
        assert_eq!(validate_widget_snapshot(&view), Ok(()));
        view.rows.push(view.rows[0].clone());
        assert_eq!(
            validate_widget_snapshot(&view),
            Err(SnapshotError::TooManyRows)
        );
        view.rows.pop();
        view.rows
            .last_mut()
            .unwrap()
            .supporting
            .as_mut()
            .unwrap()
            .push('!');
        assert_eq!(
            validate_widget_snapshot(&view),
            Err(SnapshotError::TextTooLong)
        );
        view.rows.clear();
        for ms in [f64::NAN, f64::INFINITY, 0.5, f64::MAX] {
            view.next_ms = Some(ms);
            assert_eq!(
                validate_widget_snapshot(&view),
                Err(SnapshotError::InvalidTime)
            );
        }
    }

    #[test]
    fn live_card_needs_a_bounded_progress_interval() {
        let mut wire = json!({"title":"Lab","text":"AB1","icon":"clock","tone":"lab",
            "from_ms":100.0,"to_ms":200.0,"route":"timetable"});
        let mut card: LiveCardView = from_value(wire.clone()).unwrap();
        assert_eq!(validate_live_card(&card), Ok(()));
        assert_eq!(to_value(&card).unwrap(), wire);
        wire["extra"] = json!(true);
        assert!(from_value::<LiveCardView>(wire).is_err());
        for end in [f64::NAN, f64::INFINITY, 100.0, 99.0] {
            card.to_ms = end;
            assert_eq!(validate_live_card(&card), Err(SnapshotError::InvalidTime));
        }
        card.to_ms = 200.0;
        card.icon = "x".repeat(MAX_WIDGET_TEXT_BYTES + 1);
        assert_eq!(validate_live_card(&card), Err(SnapshotError::TextTooLong));
    }
}
