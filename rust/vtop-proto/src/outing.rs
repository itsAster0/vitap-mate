//! Hostel outings: the lists, apply and cancel, and the pass. Apply and
//! cancel first read the list (VTOP's form fields and what it still lets
//! be cancelled), then send the action once, never retried.
//!
//! Also the app's rules for a request, as pure functions of the form and
//! the time in India: one copy that the app's sheets and the MCP tools both
//! check against, each with its own messages.

use crate::dates::{ist_day_from_secs, weekday};
use crate::error::{VtopError, VtopResult};
use crate::http::{Request, Response, form_encode, http_date, vtop_outage_error};
use crate::inputs::{ContactNumber, OutingDate, OutingPassId, OutingTime};
use crate::machine::{Machine, Signed, Step, is_login_url, signed_page};
use crate::parser::hostel;
use crate::types::{
    GeneralOutingData, OutingApplyResult, OutingCancelResult, OutingStudent, WeekendOutingData,
};

#[derive(Debug, Clone)]
pub struct GeneralOutingApplication {
    pub place: String,
    pub purpose: String,
    pub out_date: OutingDate,
    pub out_time: OutingTime,
    pub in_date: OutingDate,
    pub in_time: OutingTime,
}

#[derive(Debug, Clone)]
pub struct WeekendOutingApplication {
    pub place: String,
    pub purpose: String,
    pub date: OutingDate,
    pub time_slot: String,
    pub contact_number: ContactNumber,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutingKind {
    General,
    /// A longer leave (VTOP's "Vacation Request"): the general outing's page
    /// and fields with its own limits.
    Vacation,
    Weekend,
}

impl OutingKind {
    fn list_path(self) -> &'static str {
        match self {
            Self::General => "/vtop/hostel/StudentGeneralOuting",
            Self::Vacation => "/vtop/hostel/StudentVacationRequest",
            Self::Weekend => "/vtop/hostel/StudentWeekendOuting",
        }
    }

    fn id_field(self) -> &'static str {
        match self {
            Self::General | Self::Vacation => "LeaveId",
            Self::Weekend => "BookingId",
        }
    }
}

/// The outing list of `kind`. Weekend is opened as the side menu does; the
/// general and vacation pages sit behind `hostel/StudentLeaveSelection` now,
/// and VTOP answers "This menu is not available at present" when they are
/// opened with `verifyMenu`.
pub fn list(s: &Signed, kind: OutingKind, now_unix: u64) -> Request {
    match kind {
        OutingKind::Weekend => Request::post(
            s.url(kind.list_path()),
            format!(
                "verifyMenu=true&authorizedID={}&_csrf={}&nocache=@(new Date().getTime())",
                s.registration_number, s.csrf,
            ),
        ),
        OutingKind::General | OutingKind::Vacation => Request::form(
            s.url(kind.list_path()),
            &[
                ("authorizedID", &s.registration_number),
                ("_csrf", &s.csrf),
                ("x", &http_date(now_unix)),
            ],
        ),
    }
}

/// The pass PDF of an approved outing.
pub fn pass(s: &Signed, kind: OutingKind, id: &OutingPassId, now_unix: u64) -> Request {
    let path = match kind {
        OutingKind::General | OutingKind::Vacation => "/vtop/hostel/downloadLeavePass/",
        OutingKind::Weekend => "/vtop/hostel/downloadOutingForm/",
    };
    let query = form_encode(&[
        ("authorizedID", &s.registration_number),
        ("_csrf", &s.csrf),
        ("x", &http_date(now_unix)),
    ]);
    Request::get(format!(
        "{}?{query}",
        s.url(&format!("{path}{}", id.as_str()))
    ))
}

/// The pass bytes from [`pass`]'s answer: a PDF, or an error.
pub fn read_pass(response: &Response) -> VtopResult<Vec<u8>> {
    if is_login_url(&response.url) || response.redirect().is_some_and(is_login_url) {
        return Err(VtopError::SessionExpired);
    }
    if !(200..=299).contains(&response.status) {
        return Err(vtop_outage_error(response.status).unwrap_or_else(|| {
            VtopError::VtopServerError("VTOP returned an error. Please try again.".into())
        }));
    }
    if !response.body.starts_with(b"%PDF") {
        return Err(VtopError::VtopServerError(
            "Couldn't download the outing pass. Please try again.".into(),
        ));
    }
    Ok(response.body.clone())
}

/// What the apply machine sends, once VTOP's form is read.
pub enum Application {
    General(GeneralOutingApplication),
    Vacation(GeneralOutingApplication),
    Weekend(WeekendOutingApplication),
}

impl Application {
    fn kind(&self) -> OutingKind {
        match self {
            Self::General(_) => OutingKind::General,
            Self::Vacation(_) => OutingKind::Vacation,
            Self::Weekend(_) => OutingKind::Weekend,
        }
    }
}

/// Said when VTOP never answered a write: it may have gone through, and a second try could make
/// a second request.
const UNCONFIRMED: &str = "VTOP didn't confirm this. Check your requests list before trying again.";

/// Reads the outing list, checks the application against VTOP's form,
/// then sends it once.
pub struct Apply {
    signed: Signed,
    application: Application,
    now_unix: u64,
    /// Requests on the list before applying, once it is read.
    before: Option<usize>,
}

impl Apply {
    pub fn new(signed: Signed, application: Application, now_unix: u64) -> Self {
        Self {
            signed,
            application,
            now_unix,
            before: None,
        }
    }

    /// The save request for VTOP's form, or the answer without sending.
    fn save(&mut self, page: &str) -> Result<Request, VtopResult<OutingApplyResult>> {
        let s = &self.signed;
        let x = http_date(self.now_unix);
        let (path, mut fields) = match &self.application {
            Application::General(application) | Application::Vacation(application) => {
                let vacation = matches!(self.application, Application::Vacation(_));
                let form = if vacation {
                    hostel::parse_vacation_outing(page, self.now_unix)
                } else {
                    hostel::parse_general_outing(page, self.now_unix)
                };
                let Some(student) = form.student.as_ref() else {
                    return Err(Ok(form_closed(&form.notice)));
                };
                let (place, purpose) = check_general_outing(&form, application).map_err(Err)?;
                self.before = Some(form.records.len());
                let mut fields = student_fields(&s.registration_number, student, "LeaveId");
                fields.extend([
                    ("placeOfVisit", place),
                    ("purposeOfVisit", purpose),
                    ("outDate", application.out_date.as_str().to_string()),
                    ("outTimeHr", application.out_time.hour_field()),
                    ("outTimeMin", application.out_time.minute_field()),
                    ("inDate", application.in_date.as_str().to_string()),
                    ("inTimeHr", application.in_time.hour_field()),
                    ("inTimeMin", application.in_time.minute_field()),
                ]);
                let path = if vacation {
                    "/vtop/hostel/saveVacationForm"
                } else {
                    "/vtop/hostel/saveGeneralOutingForm"
                };
                (path, fields)
            }
            Application::Weekend(application) => {
                let form = hostel::parse_weekend_outing(page, self.now_unix);
                let Some(student) = form.student.as_ref() else {
                    return Err(Ok(form_closed(&form.notice)));
                };
                let today_ist = ist_day_from_secs(self.now_unix as i64);
                let purpose = check_weekend_outing(&form, application, today_ist).map_err(Err)?;
                self.before = Some(form.records.len());
                let mut fields = student_fields(&s.registration_number, student, "BookingId");
                fields.extend([
                    ("outPlace", application.place.clone()),
                    ("purposeOfVisit", purpose),
                    ("outingDate", application.date.as_str().to_string()),
                    ("outTime", application.time_slot.clone()),
                    (
                        "contactNumber",
                        application.contact_number.as_str().to_string(),
                    ),
                ]);
                ("/vtop/hostel/saveOutingForm", fields)
            }
        };
        fields.extend([("_csrf", s.csrf.clone()), ("x", x)]);
        let pairs: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        Ok(Request::form(s.url(path), &pairs).once())
    }
}

impl Machine for Apply {
    type Output = OutingApplyResult;

    fn start(&mut self) -> Step<OutingApplyResult> {
        Step::Send(list(&self.signed, self.application.kind(), self.now_unix))
    }

    fn feed(&mut self, response: Response) -> Step<OutingApplyResult> {
        let page = match signed_page(&response) {
            Ok(page) => page,
            Err(error) => return Step::Done(unconfirmed_or(error, self.unanswered())),
        };
        match self.before {
            None => match self.save(&page) {
                Ok(request) => Step::Send(request),
                Err(done) => Step::Done(done),
            },
            Some(before) => Step::Done(Ok(hostel::parse_apply_response(&page, before))),
        }
    }

    fn unanswered(&self) -> Option<OutingApplyResult> {
        self.before.map(|_| OutingApplyResult {
            applied: false,
            message: UNCONFIRMED.into(),
        })
    }
}

/// `unanswered` when `error` is VTOP being down or slow (502-504), else `error`.
fn unconfirmed_or<T>(error: VtopError, unanswered: Option<T>) -> VtopResult<T> {
    match unanswered {
        Some(result) if matches!(error, VtopError::VtopUnavailable(_)) => Ok(result),
        _ => Err(error),
    }
}

/// Reads the outing list, checks VTOP still lets `id` be cancelled, then
/// cancels it once.
pub struct Cancel {
    signed: Signed,
    kind: OutingKind,
    id: OutingPassId,
    now_unix: u64,
    sent: bool,
}

impl Cancel {
    pub fn new(signed: Signed, kind: OutingKind, id: OutingPassId, now_unix: u64) -> Self {
        Self {
            signed,
            kind,
            id,
            now_unix,
            sent: false,
        }
    }
}

impl Machine for Cancel {
    type Output = OutingCancelResult;

    fn start(&mut self) -> Step<OutingCancelResult> {
        Step::Send(list(&self.signed, self.kind, self.now_unix))
    }

    fn feed(&mut self, response: Response) -> Step<OutingCancelResult> {
        let page = match signed_page(&response) {
            Ok(page) => page,
            Err(error) => return Step::Done(unconfirmed_or(error, self.unanswered())),
        };
        if self.sent {
            return Step::Done(Ok(hostel::parse_cancel_response(&page, self.id.as_str())));
        }
        let id = self.id.as_str();
        let cancellable = match self.kind {
            OutingKind::General => hostel::parse_general_outing(&page, self.now_unix)
                .records
                .iter()
                .any(|r| r.cancel_id == id),
            OutingKind::Vacation => hostel::parse_vacation_outing(&page, self.now_unix)
                .records
                .iter()
                .any(|r| r.cancel_id == id),
            OutingKind::Weekend => hostel::parse_weekend_outing(&page, self.now_unix)
                .records
                .iter()
                .any(|r| r.cancel_id == id),
        };
        if !cancellable {
            return Step::Done(Err(invalid(
                "VTOP no longer lets this request be cancelled",
            )));
        }
        self.sent = true;
        let path = match self.kind {
            OutingKind::General => "/vtop/hostel/deleteGeneralOutingInfo",
            OutingKind::Vacation => "/vtop/hostel/deleteVacationInfo",
            OutingKind::Weekend => "/vtop/hostel/deleteBookingInfo",
        };
        let s = &self.signed;
        let x = http_date(self.now_unix);
        let request = Request::form(
            s.url(path),
            &[
                ("_csrf", &s.csrf),
                (self.kind.id_field(), id),
                ("authorizedID", &s.registration_number),
                ("x", &x),
            ],
        );
        Step::Send(request.once())
    }

    fn unanswered(&self) -> Option<OutingCancelResult> {
        self.sent.then(|| OutingCancelResult {
            cancelled: false,
            message: UNCONFIRMED.into(),
        })
    }
}

pub fn check_general_outing(
    form: &GeneralOutingData,
    application: &GeneralOutingApplication,
) -> VtopResult<(String, String)> {
    let place = limited_text(&application.place, "place", form.place_max_length)?;
    let purpose = limited_text(&application.purpose, "purpose", form.purpose_max_length)?;
    offered_time(application.out_time, &form.out_hours, "leaving")?;
    offered_time(application.in_time, &form.in_hours, "return")?;
    Ok((place, purpose))
}

pub fn check_weekend_outing(
    form: &WeekendOutingData,
    application: &WeekendOutingApplication,
    today_ist: i64,
) -> VtopResult<String> {
    let purpose = limited_text(&application.purpose, "purpose", form.purpose_max_length)?;
    if application.date.day_number() <= today_ist {
        return Err(invalid(
            "You can't apply for a weekend outing on the same day.",
        ));
    }
    if !form.places.iter().any(|o| o.value == application.place) {
        return Err(invalid("Pick a place from VTOP's list."));
    }
    if !form
        .time_slots
        .iter()
        .any(|o| o.value == application.time_slot)
    {
        return Err(invalid("Pick a time slot from VTOP's list."));
    }
    Ok(purpose)
}

/// How long before leaving a general outing has to be applied for
/// (minutes); VTOP's page refuses less. A vacation needs no notice.
pub const NOTICE_MINUTES: i64 = 24 * 60;
/// The days weekend outings are usually on (0 = Sunday).
pub const USUAL_WEEKEND_DAYS: [u8; 2] = [0, 1];

/// Collapses runs of whitespace, as VTOP's own form effectively does.
pub fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A place or purpose the form would refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextProblem {
    Missing,
    TooLong { max_length: u32 },
}

/// What is wrong with `value` once [`tidy`]: empty, or over `max_length`
/// characters.
pub fn text_problem(value: &str, max_length: u32) -> Option<TextProblem> {
    let value = tidy(value);
    if value.is_empty() {
        Some(TextProblem::Missing)
    } else if value.chars().count() > max_length as usize {
        Some(TextProblem::TooLong { max_length })
    } else {
        None
    }
}

/// Whether the form offers `minute` (since midnight) for `hours`: its hour
/// is listed, and the last hour only at :00. No hours: any time.
pub fn offered(hours: &[u8], minute: i32) -> bool {
    let Some(last) = hours.last() else {
        return true;
    };
    let hour = minute / 60;
    hours.iter().any(|h| i32::from(*h) == hour) && (hour != i32::from(*last) || minute % 60 == 0)
}

/// What the general or vacation form allows. The two share VTOP's page and
/// differ only in their date limits, which [`Self::kind`] picks.
#[derive(Debug, Clone, Copy)]
pub struct GeneralRules<'a> {
    /// General or Vacation; Weekend has its own rules and reads as General.
    pub kind: OutingKind,
    pub out_hours: &'a [u8],
    pub in_hours: &'a [u8],
    pub place_max_length: u32,
    pub purpose_max_length: u32,
    /// General: the leaving day is at most this many days after today (0:
    /// today). A vacation can be applied for any day ahead.
    pub max_days_ahead: u32,
    /// The longest trip (0: no limit). General: the return day is at most
    /// this many days after leaving. Vacation: the trip spans at most this
    /// many days, both ends counted.
    pub max_days_away: u32,
}

impl GeneralRules<'_> {
    /// How long before leaving the form must be sent (minutes).
    pub fn notice_minutes(&self) -> i64 {
        match self.kind {
            OutingKind::Vacation => 0,
            OutingKind::General | OutingKind::Weekend => NOTICE_MINUTES,
        }
    }

    /// The last day one can leave on, as of `today`; `None`: no limit.
    pub fn last_leaving_day(&self, today: i64) -> Option<i64> {
        match self.kind {
            OutingKind::Vacation => None,
            OutingKind::General | OutingKind::Weekend => {
                Some(today + i64::from(self.max_days_ahead))
            }
        }
    }

    /// The last day one can be back on, leaving on `leaving_day`; `None`: no
    /// limit.
    pub fn last_return_day(&self, leaving_day: i64) -> Option<i64> {
        let away = i64::from(self.max_days_away);
        (away > 0).then(|| match self.kind {
            OutingKind::Vacation => leaving_day + away - 1,
            OutingKind::General | OutingKind::Weekend => leaving_day + away,
        })
    }
}

impl GeneralOutingData {
    /// The rules of this page read as `kind` (General or Vacation).
    pub fn rules(&self, kind: OutingKind) -> GeneralRules<'_> {
        GeneralRules {
            kind,
            out_hours: &self.out_hours,
            in_hours: &self.in_hours,
            place_max_length: self.place_max_length,
            purpose_max_length: self.purpose_max_length,
            max_days_ahead: self.max_days_ahead,
            max_days_away: self.max_days_away,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeavingProblem {
    /// After `last_day` (a day number).
    TooFarAhead {
        last_day: i64,
    },
    OutsideHours,
    /// Less than [`GeneralRules::notice_minutes`] from now; `earliest` is
    /// the first moment that is not.
    TooSoon {
        earliest: i64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturningProblem {
    OutsideHours,
    NotAfterLeaving,
    /// After `last_day` (a day number), [`GeneralRules::last_return_day`].
    TooLong {
        last_day: i64,
    },
}

/// The problems with a general outing, by field; none when all are `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeneralProblems {
    pub place: Option<TextProblem>,
    pub purpose: Option<TextProblem>,
    pub leaving: Option<LeavingProblem>,
    pub returning: Option<ReturningProblem>,
}

/// Checks a general outing. `leaving`, `returning` and `now` are minutes
/// since 1970-01-01 00:00 in India.
pub fn check_general(
    rules: &GeneralRules,
    place: &str,
    purpose: &str,
    leaving: i64,
    returning: i64,
    now: i64,
) -> GeneralProblems {
    let minute = |at: i64| at.rem_euclid(1440) as i32;
    let notice = rules.notice_minutes();
    let leaving_problem = match rules.last_leaving_day(now.div_euclid(1440)) {
        Some(last_day) if leaving.div_euclid(1440) > last_day => {
            Some(LeavingProblem::TooFarAhead { last_day })
        }
        _ if !offered(rules.out_hours, minute(leaving)) => Some(LeavingProblem::OutsideHours),
        _ if leaving - now < notice => Some(LeavingProblem::TooSoon {
            earliest: now + notice,
        }),
        _ => None,
    };
    let returning_problem = match rules.last_return_day(leaving.div_euclid(1440)) {
        _ if !offered(rules.in_hours, minute(returning)) => Some(ReturningProblem::OutsideHours),
        _ if returning <= leaving => Some(ReturningProblem::NotAfterLeaving),
        Some(last_day) if returning.div_euclid(1440) > last_day => {
            Some(ReturningProblem::TooLong { last_day })
        }
        _ => None,
    };
    GeneralProblems {
        place: text_problem(place, rules.place_max_length),
        purpose: text_problem(purpose, rules.purpose_max_length),
        leaving: leaving_problem,
        returning: returning_problem,
    }
}

/// What the weekend outing form allows.
#[derive(Debug, Clone, Copy)]
pub struct WeekendRules<'a> {
    pub purpose_max_length: u32,
    /// The outing day is at most this many days after today (0: none).
    pub max_days_ahead: u32,
    /// 0 = Sunday … 6 = Saturday.
    pub weekdays: &'a [u8],
}

impl WeekendOutingData {
    pub fn rules(&self) -> WeekendRules<'_> {
        WeekendRules {
            purpose_max_length: self.purpose_max_length,
            max_days_ahead: self.max_days_ahead,
            weekdays: &self.weekdays,
        }
    }
}

/// The weekdays a weekend outing can be on: the form's, none when it lists
/// none. VTOP's picker also blocks the day before an outing day, so on
/// Saturday it leaves only Monday; tomorrow is added back when it is one of
/// [`USUAL_WEEKEND_DAYS`].
pub fn weekend_days(weekdays: &[u8], today: i64) -> Vec<u8> {
    let tomorrow = weekday(today + 1).sun0();
    let mut days = weekdays.to_vec();
    if USUAL_WEEKEND_DAYS.contains(&tomorrow) {
        days.push(tomorrow);
    }
    days.sort_unstable();
    days.dedup();
    days
}

/// Days a weekend outing can be applied for: tomorrow up to
/// `max_days_ahead`, on [`weekend_days`]. Never today (VTOP's picker allows
/// it).
pub fn weekend_dates(rules: &WeekendRules, today: i64) -> Vec<i64> {
    let days = weekend_days(rules.weekdays, today);
    (1..=i64::from(rules.max_days_ahead))
        .map(|i| today + i)
        .filter(|day| days.contains(&weekday(*day).sun0()))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayProblem {
    Missing,
    /// Not one of [`weekend_dates`].
    NotOffered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactProblem {
    /// Not 10 digits once trimmed.
    NotTenDigits,
}

/// The problems with a weekend outing, by field; none when all are `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeekendProblems {
    pub purpose: Option<TextProblem>,
    pub day: Option<DayProblem>,
    pub contact: Option<ContactProblem>,
}

/// Checks a weekend outing on `day` (a day number) as of `today` in India.
pub fn check_weekend(
    rules: &WeekendRules,
    purpose: &str,
    day: Option<i64>,
    contact: &str,
    today: i64,
) -> WeekendProblems {
    WeekendProblems {
        purpose: text_problem(purpose, rules.purpose_max_length),
        day: match day {
            None => Some(DayProblem::Missing),
            Some(day) if weekend_dates(rules, today).contains(&day) => None,
            Some(_) => Some(DayProblem::NotOffered),
        },
        contact: ContactNumber::parse(contact)
            .is_err()
            .then_some(ContactProblem::NotTenDigits),
    }
}

fn student_fields(
    authorized_id: &str,
    student: &OutingStudent,
    id_field: &'static str,
) -> Vec<(&'static str, String)> {
    vec![
        ("authorizedID", authorized_id.to_string()),
        (id_field, String::new()),
        ("regNo", student.registration_number.clone()),
        ("name", student.name.clone()),
        ("applicationNo", student.application_no.clone()),
        ("gender", student.gender.clone()),
        ("hostelBlock", student.hostel_block.clone()),
        ("roomNo", student.room_number.clone()),
        ("parentContactNumber", student.parent_contact_number.clone()),
    ]
}

fn form_closed(notice: &str) -> OutingApplyResult {
    OutingApplyResult {
        applied: false,
        message: if notice.is_empty() {
            "VTOP is not taking outing applications right now.".to_string()
        } else {
            notice.to_string()
        },
    }
}

fn invalid(message: &str) -> VtopError {
    VtopError::ConfigurationError(message.to_string())
}

fn limited_text(value: &str, label: &str, max_length: u32) -> VtopResult<String> {
    match text_problem(value, max_length) {
        Some(TextProblem::Missing) => Err(invalid(&format!("Enter a {label}."))),
        Some(TextProblem::TooLong { max_length }) => Err(invalid(&format!(
            "{label} can be at most {max_length} characters."
        ))),
        None => Ok(tidy(value)),
    }
}

fn offered_time(time: OutingTime, hours: &[u8], label: &str) -> VtopResult<()> {
    if !offered(
        hours,
        i32::from(time.hour()) * 60 + i32::from(time.minute()),
    ) {
        return Err(invalid(&format!(
            "Pick a {label} time within VTOP's allowed hours."
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offered_time_follows_the_form() {
        let out_hours: Vec<u8> = (6..=22).collect();
        assert!(offered_time(OutingTime::new(6, 0).unwrap(), &out_hours, "x").is_ok());
        assert!(offered_time(OutingTime::new(21, 59).unwrap(), &out_hours, "x").is_ok());
        assert!(offered_time(OutingTime::new(22, 0).unwrap(), &out_hours, "x").is_ok());
        assert!(offered_time(OutingTime::new(22, 1).unwrap(), &out_hours, "x").is_err());
        assert!(offered_time(OutingTime::new(5, 59).unwrap(), &out_hours, "x").is_err());
    }

    #[test]
    fn limited_text_counts_characters_after_tidying() {
        assert_eq!(limited_text("  a   b ", "x", 3).unwrap(), "a b");
        assert!(limited_text("   ", "x", 3).is_err());
        assert!(limited_text("abcd", "x", 3).is_err());
    }

    fn general_form() -> GeneralOutingData {
        GeneralOutingData {
            student: None,
            notice: String::new(),
            records: Vec::new(),
            out_hours: (6..=22).collect(),
            in_hours: (6..=20).collect(),
            place_max_length: 50,
            purpose_max_length: 50,
            max_days_ahead: 7,
            max_days_away: 0,
            update_time: 0,
        }
    }

    #[test]
    fn general_rules() {
        let form = general_form();
        // 11-Oct-2026 is day 20737; now is 10:00 that day.
        let day = 20_737_i64 * 1440;
        let now = day + 600;
        let check = |leaving: i64, returning: i64| {
            check_general(
                &form.rules(OutingKind::General),
                "Home",
                "Visit",
                leaving,
                returning,
                now,
            )
        };
        let ok = check(now + NOTICE_MINUTES, now + NOTICE_MINUTES + 60);
        assert_eq!((ok.leaving, ok.returning), (None, None));
        assert_eq!(
            check(now + NOTICE_MINUTES - 1, now + NOTICE_MINUTES + 60).leaving,
            Some(LeavingProblem::TooSoon {
                earliest: now + NOTICE_MINUTES
            })
        );
        assert_eq!(
            check(now - 1440, now).leaving,
            Some(LeavingProblem::TooSoon {
                earliest: now + NOTICE_MINUTES
            })
        );
        assert_eq!(
            check(day + 8 * 1440 + 600, day + 8 * 1440 + 700).leaving,
            Some(LeavingProblem::TooFarAhead { last_day: 20_744 })
        );
        assert_eq!(
            check(day + 2 * 1440 + 22 * 60 + 1, day + 3 * 1440 + 600).leaving,
            Some(LeavingProblem::OutsideHours)
        );
        let back = |leaving, returning| check(leaving, returning).returning;
        let leaving = day + 2 * 1440 + 600;
        assert_eq!(
            back(leaving, leaving + 11 * 60),
            Some(ReturningProblem::OutsideHours)
        );
        assert_eq!(
            back(leaving, leaving),
            Some(ReturningProblem::NotAfterLeaving)
        );
        let none_ahead = GeneralOutingData {
            max_days_ahead: 0,
            ..form.clone()
        };
        assert!(matches!(
            check_general(
                &none_ahead.rules(OutingKind::General),
                "a",
                "b",
                leaving,
                leaving + 60,
                now
            )
            .leaving,
            Some(LeavingProblem::TooFarAhead { last_day: 20_737 })
        ));
        let texts = check_general(
            &form.rules(OutingKind::General),
            "  ",
            &"x".repeat(51),
            leaving,
            leaving + 60,
            now,
        );
        assert_eq!(texts.place, Some(TextProblem::Missing));
        assert_eq!(texts.purpose, Some(TextProblem::TooLong { max_length: 50 }));
    }

    #[test]
    fn general_and_vacation_trip_limits() {
        let form = GeneralOutingData {
            max_days_ahead: 30,
            max_days_away: 15,
            ..general_form()
        };
        // 11-Oct-2026 is day 20737; now is 10:00 that day.
        let today = 20_737_i64;
        let now = today * 1440 + 600;
        let check = |kind, leaving: i64, returning: i64| {
            check_general(&form.rules(kind), "Home", "Visit", leaving, returning, now)
        };
        let leaving = (today + 2) * 1440 + 600;
        let back_on = |day: i64| day * 1440 + 18 * 60;
        // General: back at most 15 days after leaving.
        assert_eq!(
            check(OutingKind::General, leaving, back_on(today + 17)).returning,
            None
        );
        assert_eq!(
            check(OutingKind::General, leaving, back_on(today + 18)).returning,
            Some(ReturningProblem::TooLong {
                last_day: today + 17
            })
        );
        // Vacation: 15 days counting both ends, any day ahead, no notice.
        assert_eq!(
            check(OutingKind::Vacation, leaving, back_on(today + 16)).returning,
            None
        );
        assert_eq!(
            check(OutingKind::Vacation, leaving, back_on(today + 17)).returning,
            Some(ReturningProblem::TooLong {
                last_day: today + 16
            })
        );
        let far = (today + 90) * 1440 + 600;
        assert_eq!(
            check(OutingKind::Vacation, far, far + 60).leaving,
            None,
            "a vacation has no days-ahead limit"
        );
        assert!(matches!(
            check(OutingKind::General, far, far + 60).leaving,
            Some(LeavingProblem::TooFarAhead { .. })
        ));
        assert_eq!(
            check(OutingKind::Vacation, now + 30, now + 90).leaving,
            None
        );
        assert_eq!(
            check(OutingKind::Vacation, now - 1, now + 90).leaving,
            Some(LeavingProblem::TooSoon { earliest: now })
        );
        // No limit read: any trip length.
        let open = GeneralOutingData {
            max_days_away: 0,
            ..form.clone()
        };
        for kind in [OutingKind::General, OutingKind::Vacation] {
            let problems = check_general(
                &open.rules(kind),
                "a",
                "b",
                leaving,
                back_on(today + 200),
                now,
            );
            assert_eq!(problems.returning, None);
        }
    }

    #[test]
    fn general_and_vacation_lists_skip_verify_menu() {
        for (kind, path) in [
            (OutingKind::General, "/vtop/hostel/StudentGeneralOuting"),
            (OutingKind::Vacation, "/vtop/hostel/StudentVacationRequest"),
        ] {
            let request = list(&signed(), kind, 1_794_165_073);
            assert!(request.url.ends_with(path), "{}", request.url);
            let body = String::from_utf8(request.body).unwrap();
            assert!(!body.contains("verifyMenu"), "{body}");
            assert!(
                body.starts_with("authorizedID=22BCE0001&_csrf=c&x="),
                "{body}"
            );
        }
        let weekend = list(&signed(), OutingKind::Weekend, 1_794_165_073);
        let body = String::from_utf8(weekend.body).unwrap();
        assert!(
            body.starts_with("verifyMenu=true&authorizedID=22BCE0001"),
            "{body}"
        );
    }

    #[test]
    fn vacation_cancel_and_pass_use_their_paths() {
        let mut machine = Cancel::new(
            signed(),
            OutingKind::Vacation,
            OutingPassId::parse("L1").unwrap(),
            1_794_165_073,
        );
        assert!(
            matches!(machine.start(), Step::Send(ref r) if r.url.ends_with("/StudentVacationRequest"))
        );
        let Step::Send(cancel) = machine.feed(page(OUTING_PAGE)) else {
            panic!("expected the cancel")
        };
        assert!(cancel.url.ends_with("/deleteVacationInfo"));
        let body = String::from_utf8(cancel.body).unwrap();
        assert!(body.starts_with("_csrf=c&LeaveId=L1&authorizedID=22BCE0001&x="));
        let pass = pass(
            &signed(),
            OutingKind::Vacation,
            &OutingPassId::parse("L1").unwrap(),
            1_794_165_073,
        );
        assert!(pass.url.contains("/vtop/hostel/downloadLeavePass/L1?"));
    }

    #[test]
    fn weekend_rules() {
        let form = |weekdays: Vec<u8>| WeekendOutingData {
            student: None,
            notice: String::new(),
            records: Vec::new(),
            places: Vec::new(),
            time_slots: Vec::new(),
            purpose_max_length: 50,
            max_days_ahead: 14,
            weekdays,
            update_time: 0,
        };
        // Sunday 11-Oct-2026.
        let sunday = 20_737;
        let sundays = form(vec![0]);
        assert_eq!(
            weekend_dates(&sundays.rules(), sunday),
            [sunday + 1, sunday + 7, sunday + 8, sunday + 14]
        );
        // An empty list allows no day, but tomorrow's weekday when it is a
        // usual one.
        assert_eq!(
            weekend_dates(&form(vec![]).rules(), sunday),
            [sunday + 1, sunday + 8]
        );
        assert!(weekend_dates(&form(vec![]).rules(), sunday + 1).is_empty());
        let check = |day| check_weekend(&sundays.rules(), "Movie", day, " 9876543210 ", sunday);
        assert_eq!(check(Some(sunday + 7)).day, None);
        assert_eq!(check(Some(sunday)).day, Some(DayProblem::NotOffered));
        assert_eq!(check(Some(sunday + 21)).day, Some(DayProblem::NotOffered));
        assert_eq!(check(None).day, Some(DayProblem::Missing));
        assert_eq!(check(None).contact, None);
        assert_eq!(
            check_weekend(&sundays.rules(), "", None, "98765", sunday).contact,
            Some(ContactProblem::NotTenDigits)
        );
    }

    fn signed() -> Signed {
        Signed {
            base_url: "https://vtop.example".into(),
            csrf: "c".into(),
            registration_number: "22BCE0001".into(),
        }
    }

    fn page(html: &str) -> Response {
        Response {
            status: 200,
            headers: Vec::new(),
            url: "https://vtop.example/vtop/x".into(),
            body: html.as_bytes().to_vec(),
        }
    }

    /// A general outing list with one request VTOP still lets be cancelled.
    const OUTING_PAGE: &str = r#"<table id="BookingRequests"><thead><tr>
<th>S.No</th><th>Registration Number</th><th>Place Of Visit</th><th>Purpose Of Visit</th>
<th>From Date</th><th>From Time</th><th>To Date</th><th>To Time</th><th>Action</th>
<th>Status</th><th>Download OutPass</th></tr></thead><tbody>
<tr><td>1</td><td>22BCE0001</td><td>Home</td><td>Holidays</td><td>2026-10-17 00:00:00.0</td>
<td>11:30 AM</td><td>2026-10-21 00:00:00.0</td><td>08:00 PM</td>
<td><button onclick="deleteStudentBookingInfo(this.getAttribute('data-bookingId'));"
data-bookingId="L1">x</button></td><td>Waiting</td><td></td></tr></tbody></table>"#;

    #[test]
    fn cancel_reads_the_list_then_sends_once() {
        let mut machine = Cancel::new(
            signed(),
            OutingKind::General,
            OutingPassId::parse("L1").unwrap(),
            1_794_165_073,
        );
        assert!(
            matches!(machine.start(), Step::Send(ref r) if r.url.ends_with("/StudentGeneralOuting"))
        );
        // Only the list has been asked for: a failure there is just an error.
        assert!(machine.unanswered().is_none());
        let Step::Send(cancel) = machine.feed(page(OUTING_PAGE)) else {
            panic!("expected the cancel")
        };
        let unanswered = machine.unanswered().expect("VTOP may have cancelled it");
        assert!(!unanswered.cancelled);
        assert_eq!(unanswered.message, UNCONFIRMED);
        assert!(!cancel.retry);
        assert!(cancel.url.ends_with("/deleteGeneralOutingInfo"));
        let body = String::from_utf8(cancel.body).unwrap();
        assert!(
            body.starts_with("_csrf=c&LeaveId=L1&authorizedID=22BCE0001&x="),
            "{body}"
        );
        assert!(matches!(
            machine.feed(page("<html></html>")),
            Step::Done(Ok(_))
        ));
    }

    #[test]
    fn cancel_refuses_what_vtop_no_longer_lists() {
        let mut machine = Cancel::new(
            signed(),
            OutingKind::General,
            OutingPassId::parse("L9").unwrap(),
            1_794_165_073,
        );
        machine.start();
        assert!(matches!(
            machine.feed(page(OUTING_PAGE)),
            Step::Done(Err(VtopError::ConfigurationError(_)))
        ));
    }

    #[test]
    fn apply_on_a_closed_form_sends_nothing() {
        let application = Application::General(GeneralOutingApplication {
            place: "Vijayawada".into(),
            purpose: "Shopping".into(),
            out_date: OutingDate::parse("05-Jan-2030").unwrap(),
            out_time: OutingTime::new(9, 0).unwrap(),
            in_date: OutingDate::parse("05-Jan-2030").unwrap(),
            in_time: OutingTime::new(18, 0).unwrap(),
        });
        let mut machine = Apply::new(signed(), application, 1_794_165_073);
        assert!(
            matches!(machine.start(), Step::Send(ref r) if r.url.ends_with("/StudentGeneralOuting"))
        );
        assert!(
            matches!(machine.feed(page("<html></html>")), Step::Done(Ok(ref result)) if !result.applied)
        );
    }

    #[test]
    fn pass_reads_only_pdfs() {
        let request = pass(
            &signed(),
            OutingKind::Weekend,
            &OutingPassId::parse("B7").unwrap(),
            1_794_165_073,
        );
        assert!(request.url.starts_with("https://vtop.example/vtop/hostel/downloadOutingForm/B7?authorizedID=22BCE0001&_csrf=c&x="));
        let pdf = Response {
            body: b"%PDF-1.4".to_vec(),
            ..page("")
        };
        assert_eq!(read_pass(&pdf).unwrap(), b"%PDF-1.4");
        assert!(matches!(
            read_pass(&page("<html>")),
            Err(VtopError::VtopServerError(_))
        ));
    }
}
