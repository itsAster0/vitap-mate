//! Hostel outings: the general (day leave), vacation and weekend requests
//! with their status, the forms' rules and checks.

pub mod form;
pub mod time;
pub mod view;

use vtop_proto::types::{OutingApplyResult, OutingCancelResult};

use crate::records;
use form::{default_return, earliest_leaving, general_check, weekend_check};

/// How far the date pickers go when VTOP sets no limit.
const OPEN_PICKER_DAYS: i32 = 365;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum OutingKind {
    General,
    Weekend,
    /// VTOP's vacation request: the general outing's form with longer stays
    /// and no notice.
    Vacation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum OutingStanding {
    Pending,
    Approved,
    Rejected,
    Other,
}

/// A wall-clock moment in India: days since 1970-01-01 and minutes since
/// midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OutingMoment {
    pub day: i32,
    pub minute: i32,
}

/// A small label over a short value, for the rules panel.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OutingFact {
    pub label: String,
    pub value: String,
}

/// A `<select>` option: what VTOP expects back and what to show.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OutingChoice {
    pub value: String,
    pub label: String,
}

/// One line of when a request is: "Sat 10 Oct, 9:00 AM" with an optional
/// label ("Out", "Back", "Away").
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OutingWhen {
    pub label: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OutingRequest {
    /// Unique in its list.
    pub key: String,
    pub kind: OutingKind,
    pub place: String,
    pub purpose: String,
    /// VTOP's words, e.g. "Waiting for Mentor's Approval".
    pub status: String,
    pub standing: OutingStanding,
    /// "APPROVED", "PENDING", "REJECTED", else VTOP's status in capitals.
    pub status_label: String,
    pub when: Vec<OutingWhen>,
    /// "OUT NOW", "TODAY", "TOMORROW", "IN 3 DAYS" for a trip not over
    /// (and not rejected).
    pub highlight: Option<String>,
    /// Set once VTOP accepted the request.
    pub pass_id: Option<String>,
    /// Set while VTOP still lets the request be cancelled.
    pub cancel_id: Option<String>,
}

/// What the general or vacation form allows, from VTOP's page.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GeneralOutingRules {
    /// General or Vacation: which date limits apply.
    pub kind: OutingKind,
    /// Hours (24 h) offered for leaving and for coming back; the last one
    /// only at :00. Empty: any time.
    pub out_hours: Vec<u8>,
    pub in_hours: Vec<u8>,
    pub place_max_length: u32,
    pub purpose_max_length: u32,
    /// General only: the leaving day is at most this many days ahead.
    pub max_days_ahead: u32,
    /// The longest trip in days (0: no limit); a vacation counts both ends.
    pub max_days_away: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GeneralOuting {
    /// Unix seconds.
    pub updated_at: i64,
    /// VTOP takes applications.
    pub open: bool,
    /// VTOP's reason while it does not; may be empty.
    pub notice: String,
    /// "MH-2 · Room 911" while open.
    pub hostel: Option<String>,
    pub rules: GeneralOutingRules,
    /// Apply, Leave, Back by.
    pub facts: Vec<OutingFact>,
    /// "6:00 AM – 10:00 PM", for the fields.
    pub out_window: Option<String>,
    pub in_window: Option<String>,
    /// The days the leaving date can be on (epoch days, India).
    pub first_day: i32,
    pub last_day: i32,
    /// Newest first.
    pub requests: Vec<OutingRequest>,
}

/// What the weekend outing form allows, from VTOP's page.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct WeekendOutingRules {
    pub purpose_max_length: u32,
    pub max_days_ahead: u32,
    /// 0 = Sunday … 6 = Saturday.
    pub weekdays: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct WeekendOuting {
    pub updated_at: i64,
    /// VTOP takes applications and a day is left in the coming week.
    pub open: bool,
    /// Why not, when not open; may be empty.
    pub notice: String,
    pub hostel: Option<String>,
    /// The parent number VTOP has on file.
    pub parent_contact: Option<String>,
    pub rules: WeekendOutingRules,
    /// Outing days, Next, Time slots, Places.
    pub facts: Vec<OutingFact>,
    /// "Sundays and Mondays".
    pub days_label: String,
    /// The days one can apply for (epoch days), from tomorrow.
    pub dates: Vec<i32>,
    pub places: Vec<OutingChoice>,
    /// Labels as "9:30 AM – 3:30 PM".
    pub slots: Vec<OutingChoice>,
    /// Newest first.
    pub requests: Vec<OutingRequest>,
}

/// A field's problem, or none. `away` ("Away for 1 d 3 h") while both
/// times are fine.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GeneralOutingCheck {
    pub place: Option<String>,
    pub purpose: Option<String>,
    pub leaving: Option<String>,
    pub returning: Option<String>,
    pub away: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct WeekendOutingCheck {
    pub purpose: Option<String>,
    pub day: Option<String>,
    pub contact: Option<String>,
}

/// The form's starting times: just over a day ahead, in the offered hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GeneralOutingTimes {
    pub leaving: OutingMoment,
    pub returning: OutingMoment,
}

/// A general outing to apply for.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GeneralOutingForm {
    pub place: String,
    pub purpose: String,
    pub leaving: OutingMoment,
    pub returning: OutingMoment,
}

/// A weekend outing to apply for; `place` and `slot` are option values.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct WeekendOutingForm {
    pub place: String,
    pub purpose: String,
    pub day: i32,
    pub slot: String,
    pub contact: String,
}

/// What VTOP said to an application or a cancel.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OutingResult {
    /// The request is in the list (applied) or gone from it (cancelled).
    pub done: bool,
    pub message: String,
}

/// The problems with a general outing, by field, as of unix ms `at_ms` (read in India).
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn check_general_outing(
    rules: GeneralOutingRules,
    place: String,
    purpose: String,
    leaving: OutingMoment,
    returning: OutingMoment,
    at_ms: i64,
) -> GeneralOutingCheck {
    general_check(
        &rules,
        &place,
        &purpose,
        leaving,
        returning,
        records::ist_at(at_ms),
    )
}

/// The problems with a weekend outing, by field, as of `at_ms`'s day in India.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn check_weekend_outing(
    rules: WeekendOutingRules,
    purpose: String,
    day: Option<i32>,
    contact: String,
    at_ms: i64,
) -> WeekendOutingCheck {
    weekend_check(&rules, &purpose, day, &contact, records::ist_day(at_ms))
}

/// Where the general outing form starts, opened at unix ms `at_ms`.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn general_outing_times(rules: GeneralOutingRules, at_ms: i64) -> GeneralOutingTimes {
    let leaving = earliest_leaving(&rules, records::ist_at(at_ms));
    GeneralOutingTimes {
        leaving,
        returning: default_return(&rules, leaving),
    }
}

/// The last day the return date picker offers for a trip leaving on `day`.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn general_return_last_day(rules: GeneralOutingRules, day: i32) -> i32 {
    rules
        .shared()
        .last_return_day(i64::from(day))
        .map_or(day + OPEN_PICKER_DAYS, |last| last as i32)
}

impl From<OutingApplyResult> for OutingResult {
    fn from(result: OutingApplyResult) -> Self {
        Self {
            done: result.applied,
            message: result.message,
        }
    }
}

impl From<OutingCancelResult> for OutingResult {
    fn from(result: OutingCancelResult) -> Self {
        Self {
            done: result.cancelled,
            message: result.message,
        }
    }
}

#[cfg(test)]
mod tests;
