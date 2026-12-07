//! The requests VITian takes and the answers it gives, for signing in and the pages the app reads
//! from it. Keys every mapper relies on are required, so a renamed one fails to parse instead of
//! reading as blank.

use std::fmt;
use std::marker::PhantomData;

use serde::de::{DeserializeOwned, Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::crypto::{aes_decrypt, aes_encrypt, encrypt_credentials};
use crate::{DEFAULT_URL_PATH, VITIAN_ORIGIN, VitianError};

/// A signed-in call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    SemesterList,
    AttendanceView,
    AttendanceCalculator,
    AllDayTimetable,
    RegisteredCourses,
    ActiveSemMarks,
    ExamSchedule,
    ProctorDetail,
    ProctorMessage,
    LogOut,
}

impl Endpoint {
    pub const fn name(self) -> &'static str {
        match self {
            Self::SemesterList => "getSemesterList",
            Self::AttendanceView => "attendanceView",
            Self::AttendanceCalculator => "acadAttendanceCalculator",
            Self::AllDayTimetable => "allDayTimetable",
            Self::RegisteredCourses => "studentRegisteredCourse",
            Self::ActiveSemMarks => "activeSemMarkView",
            Self::ExamSchedule => "examScheduleView",
            Self::ProctorDetail => "proctorDetail",
            Self::ProctorMessage => "proctorMessage",
            Self::LogOut => "logOut",
        }
    }

    /// Where to post it, under the `url_path` that `submitOtp` gave.
    pub fn url(self, url_path: &str) -> String {
        format!(
            "{VITIAN_ORIGIN}{}/{}",
            url_path.trim_matches('/'),
            self.name()
        )
    }
}

/// Mode A: `{"encData": ...}`, the payload's JSON encrypted.
pub fn encrypted_body(payload: &impl Serialize) -> Result<String, VitianError> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Encrypted {
        enc_data: String,
    }
    let enc_data = aes_encrypt(&serde_json::to_string(payload)?)?;
    Ok(serde_json::to_string(&Encrypted { enc_data })?)
}

/// Mode C: the payload as plain JSON.
pub fn plain_body(payload: &impl Serialize) -> Result<String, VitianError> {
    Ok(serde_json::to_string(payload)?)
}

/// A request to [`crate::APP_LOGIN_PATH`], sent as [`encrypted_body`]. No `Debug`: it holds the
/// credentials or the OTP.
#[derive(Serialize)]
#[serde(
    tag = "encryption",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AuthRequest {
    Login {
        user_enc: String,
        #[serde(flatten)]
        device: Device,
    },
    SubmitOtp {
        user_name: String,
        otp_text: String,
        #[serde(flatten)]
        device: Device,
    },
    ResendOtp {
        user_name: String,
        otp_text: String,
        #[serde(flatten)]
        device: Device,
    },
}

/// What each [`AuthRequest`] says about the phone.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    device_type: &'static str,
    fcm_token: String,
    mobile: &'static str,
}

impl Device {
    /// `fcm_token` may be any text that is not empty, the same from sign-in to OTP.
    fn new(fcm_token: &str) -> Self {
        Self {
            device_type: "android",
            fcm_token: fcm_token.into(),
            mobile: "",
        }
    }
}

impl AuthRequest {
    pub fn login(username: &str, password: &str, fcm_token: &str) -> Result<Self, VitianError> {
        Ok(Self::Login {
            user_enc: encrypt_credentials(username, password)?,
            device: Device::new(fcm_token),
        })
    }

    /// `reg_no` is [`LoginResponse::reg_no`]: what the student typed is refused.
    pub fn submit_otp(reg_no: &str, otp: &str, fcm_token: &str) -> Self {
        Self::SubmitOtp {
            user_name: reg_no.into(),
            otp_text: otp.trim().into(),
            device: Device::new(fcm_token),
        }
    }

    pub fn resend_otp(reg_no: &str, fcm_token: &str) -> Self {
        Self::ResendOtp {
            user_name: reg_no.into(),
            otp_text: " ".into(),
            device: Device::new(fcm_token),
        }
    }

    pub fn body(&self) -> Result<String, VitianError> {
        encrypted_body(self)
    }
}

/// The body of every signed-in call but the attendance calculator, sent as [`plain_body`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudentRequest<'a> {
    pub appl_no: &'a str,
}

/// The body of [`Endpoint::AttendanceCalculator`], from [`VitianAttendanceMeta::request`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceCalculatorRequest<'a> {
    appl_no: &'a str,
    semester_sub_id: &'a str,
    class_id: &'a str,
    attendance_slot: &'a str,
    pattern_id: i64,
    course_id: &'a str,
    course_type: &'a str,
    class_grp_id: &'a str,
}

/// The ids a course's class-by-class attendance is asked for with, which VTOP's attendance page
/// has no room for: kept beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VitianAttendanceMeta {
    pub course_id: String,
    pub course_type: String,
    pub semester_sub_id: String,
    pub class_id: String,
    pub attendance_slot: String,
    pub pattern_id: i64,
    pub class_group_id: String,
}

impl VitianAttendanceMeta {
    pub fn request<'a>(&'a self, appl_no: &'a str) -> AttendanceCalculatorRequest<'a> {
        AttendanceCalculatorRequest {
            appl_no,
            semester_sub_id: &self.semester_sub_id,
            class_id: &self.class_id,
            attendance_slot: &self.attendance_slot,
            pattern_id: self.pattern_id,
            course_id: &self.course_id,
            course_type: &self.course_type,
            class_grp_id: &self.class_group_id,
        }
    }
}

/// A value VITian sends as text, a number, a flag or null (blank), spaces tidied as VTOP's
/// parsers do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Text(pub String);

impl std::ops::Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self)
    }
}

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self(match Value::deserialize(d)? {
            Value::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Null => String::new(),
            Value::Array(_) | Value::Object(_) => return Err(D::Error::custom("not a scalar")),
        }))
    }
}

/// Lists under names VITian makes up (a semester, an exam, a weekday), in its order. Anything
/// beside them that is no list, such as status fields, is left out.
#[derive(Debug, Clone)]
pub struct Groups<T>(pub Vec<(String, Vec<T>)>);

impl<T> Default for Groups<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Groups<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Entries<T>(PhantomData<T>);
        impl<'de, T: DeserializeOwned> Visitor<'de> for Entries<T> {
            type Value = Groups<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("lists by name")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Groups<T>, A::Error> {
                let mut groups = Vec::new();
                while let Some((name, value)) = map.next_entry::<String, Value>()? {
                    if value.is_array() {
                        let rows = serde_json::from_value(value).map_err(A::Error::custom)?;
                        groups.push((name, rows));
                    }
                }
                Ok(Groups(groups))
            }
        }
        d.deserialize_map(Entries(PhantomData))
    }
}

/// Null as empty.
fn or_empty<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

/// The status fields any answer may carry.
#[derive(Deserialize)]
struct Envelope {
    #[serde(default, rename = "expireFlag")]
    expired: Value,
    #[serde(default, rename = "service_issue")]
    service_issue: Value,
    #[serde(default, rename = "serviceIssue")]
    service_issue_camel: Value,
    #[serde(default)]
    result: Value,
    #[serde(default)]
    message: Value,
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "" | "0" | "false" | "n" | "no" | "null"
        ),
        Value::Array(list) => !list.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// The result as text; blank when there is none.
fn scalar(value: &Value) -> String {
    match value {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Decrypts an answer and checks its status; what it decrypted to, and whether it says success.
fn open(status: u16, body: &str) -> Result<(String, bool), VitianError> {
    if status != 200 {
        return Err(VitianError::Status(status));
    }
    let json = aes_decrypt(body)?;
    let envelope: Envelope = serde_json::from_str(&json)?;
    if truthy(&envelope.expired) {
        return Err(VitianError::SessionExpired);
    }
    let result = scalar(&envelope.result);
    if truthy(&envelope.service_issue)
        || truthy(&envelope.service_issue_camel)
        || result.to_ascii_lowercase().contains("service unavailable")
    {
        return Err(VitianError::ServiceUnavailable);
    }
    let success = result == "1" || result.eq_ignore_ascii_case("success");
    if !success && !result.is_empty() {
        let message = scalar(&envelope.message);
        // A bare code says less than the message beside it.
        let coded = result.parse::<i64>().is_ok() && !message.is_empty();
        return Err(VitianError::Rejected(if coded { message } else { result }));
    }
    Ok((json, success))
}

/// Reads a signed-in page's answer.
pub fn decode<T: DeserializeOwned>(status: u16, body: &str) -> Result<T, VitianError> {
    let (json, _) = open(status, body)?;
    Ok(serde_json::from_str(&json)?)
}

/// Reads an answer that must say it succeeded, as signing in and out do.
fn decode_success<T: DeserializeOwned>(status: u16, body: &str) -> Result<T, VitianError> {
    let (json, success) = open(status, body)?;
    if !success {
        let message = serde_json::from_str::<Envelope>(&json)?.message;
        return Err(VitianError::Rejected(scalar(&message)));
    }
    Ok(serde_json::from_str(&json)?)
}

/// `resendOtp` and [`Endpoint::LogOut`], which only say whether they worked.
pub fn decode_ack(status: u16, body: &str) -> Result<(), VitianError> {
    decode_success::<Envelope>(status, body).map(drop)
}

/// `login`: the password was right and an OTP is on its way.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    pub reg_no: Text,
    /// The `applNo` of every signed-in call.
    pub student_application_number: Text,
    /// "OTP has been sent successfully to ...".
    #[serde(default)]
    pub otp_msg: Text,
}

impl LoginResponse {
    pub fn decode(status: u16, body: &str) -> Result<Self, VitianError> {
        let login: Self = decode_success(status, body)?;
        if login.reg_no.is_empty() || login.student_application_number.is_empty() {
            return Err(VitianError::Parse("sign-in without a student".into()));
        }
        Ok(login)
    }
}

/// `submitOtp`: signed in.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitOtpResponse {
    /// The `S-API-KEY` from now on.
    #[serde(rename = "data")]
    pub api_key: Text,
    pub reg_no: Text,
    /// Where signed-in calls go, for [`Endpoint::url`].
    #[serde(default)]
    pub url_path: Text,
}

impl SubmitOtpResponse {
    pub fn decode(status: u16, body: &str) -> Result<Self, VitianError> {
        let mut signed_in: Self = decode_success(status, body)?;
        if signed_in.api_key.is_empty() || signed_in.reg_no.is_empty() {
            return Err(VitianError::Parse("sign-in without a key".into()));
        }
        if signed_in.url_path.is_empty() {
            signed_in.url_path = Text(DEFAULT_URL_PATH.into());
        }
        Ok(signed_in)
    }
}

// Neither shows what it holds.
impl fmt::Debug for LoginResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginResponse").finish_non_exhaustive()
    }
}

impl fmt::Debug for SubmitOtpResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubmitOtpResponse").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemesterListResponse {
    #[serde(default, deserialize_with = "or_empty")]
    pub semester_list: Vec<SemesterRow>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemesterRow {
    pub semester_sub_id: Text,
    /// VTOP's name for it; every semester's `statusDescription` says "Open".
    pub semester_description: Text,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceViewResponse {
    #[serde(default, deserialize_with = "or_empty")]
    pub view_attendance_cal: Vec<AttendanceRow>,
}

/// One course; a list can hold two semesters.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceRow {
    pub semester_sub_id: Text,
    pub class_group_id: Text,
    pub course_id: Text,
    pub course_code: Text,
    pub course_title: Text,
    pub course_type: Text,
    pub class_id: Text,
    pub slot_name: Text,
    pub attendance_slot: Text,
    pub pattern_id: i64,
    /// Attended; a lab session counts twice, as on VTOP.
    pub total_student_units: Text,
    pub total_units: Text,
    pub attendance_percentage: Text,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceCalculatorResponse {
    #[serde(default, deserialize_with = "or_empty")]
    pub attendance_detail: Vec<AttendanceDetailRow>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceDetailRow {
    /// "13-11-2026", as VTOP writes it.
    pub attendance_date: Text,
    #[serde(default)]
    pub attendance_day: Text,
    pub attendance_slot: Text,
    /// "04:00 PM - 04:50 PM".
    pub class_time: Text,
    /// "P", "A" or "O".
    pub attendance_status: Text,
    #[serde(default)]
    pub attendance_status_description: Text,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredCoursesResponse {
    #[serde(default, deserialize_with = "or_empty")]
    pub course_page: Vec<RegisteredCourse>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredCourse {
    pub semester_sub_id: Text,
    pub class_id: Text,
    pub course_code: Text,
    pub course_title: Text,
    pub course_type: Text,
    #[serde(default)]
    pub emp_name: Text,
    /// "CB - 423".
    #[serde(default)]
    pub room_number: Text,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AllDayTimetableResponse {
    /// By weekday: "MON".
    #[serde(default, deserialize_with = "or_empty")]
    pub time_table: Groups<TimetableRow>,
}

/// One class; a lab's two periods are one row.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimetableRow {
    pub semester_sub_id: Text,
    pub class_id: Text,
    /// Null in practice: [`RegisteredCourse`] has it.
    #[serde(default)]
    pub course_code: Text,
    pub course_title: Text,
    pub course_type: Text,
    /// "02:00 PM".
    pub class_start_time: Text,
    pub class_end_time: Text,
    #[serde(default)]
    pub room_number: Text,
    /// All of the course's slots ("A1+TA1"), not this class's.
    pub slot_name: Text,
}

/// Courses by semester name.
pub type MarksResponse = Groups<MarksCourse>;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarksCourse {
    pub semester_sub_id: Text,
    pub course_code: Text,
    pub course_title: Text,
    pub course_type: Text,
    pub slot_name: Text,
    #[serde(default, deserialize_with = "or_empty")]
    pub student_mark_list: Vec<MarkRow>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkRow {
    pub mark_title: Text,
    pub marks_given: Text,
    pub max_mark: Text,
    pub weightage_percent: Text,
    pub weightage_mark_view: Text,
    /// "P" or "A".
    #[serde(default)]
    pub student_status: Text,
    #[serde(default)]
    pub remark: Text,
}

/// Papers by exam: "CAT1", "CAT2", "FAT".
pub type ExamScheduleResponse = Groups<ExamPaperRow>;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamPaperRow {
    pub course_code: Text,
    pub course_title: Text,
    pub course_type: Text,
    /// Begins with the semester's id, the only thing that says which semester a paper is in.
    pub class_id: Text,
    pub slot: Text,
    pub exam_date: Text,
    pub exam_session: Text,
    pub exam_time: Text,
    pub venue: Text,
    /// "30/R1C6/09:30 AM": seat, place in the room, reporting time.
    pub seat_no: Text,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProctorDetailResponse {
    pub employee_id: Text,
    pub first_name: Text,
    #[serde(default)]
    pub designation: Text,
    #[serde(default)]
    pub school: Text,
    #[serde(default)]
    pub cabin: Text,
    #[serde(default)]
    pub vit_email_id: Text,
    #[serde(default)]
    pub mobile_number: Text,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProctorMessageResponse {
    #[serde(default, deserialize_with = "or_empty")]
    pub proctor_message: Vec<ProctorMessageRow>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProctorMessageRow {
    pub message: Text,
    #[serde(default)]
    pub posted_date: Text,
    #[serde(default)]
    pub expiry_date: Text,
    #[serde(default)]
    pub first_name: Text,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sealed(answer: Value) -> String {
        aes_encrypt(&answer.to_string()).unwrap()
    }

    /// What an encrypted body holds.
    fn opened(body: &str) -> Value {
        let body: Value = serde_json::from_str(body).unwrap();
        let payload = aes_decrypt(body["encData"].as_str().unwrap()).unwrap();
        serde_json::from_str(&payload).unwrap()
    }

    #[test]
    fn auth_requests() {
        let login = opened(&AuthRequest::login("a", "b", "fcm").unwrap().body().unwrap());
        assert_eq!(login["encryption"], "login");
        assert_eq!(login["userEnc"].as_str().unwrap().len(), 172);
        assert_eq!(login.as_object().unwrap().len(), 5);
        assert_eq!(
            opened(
                &AuthRequest::submit_otp("23BCE0000", " 123456 ", "fcm")
                    .body()
                    .unwrap()
            ),
            json!({"encryption": "submitOtp", "userName": "23BCE0000", "otpText": "123456",
                   "deviceType": "android", "fcmToken": "fcm", "mobile": ""})
        );
        assert_eq!(
            opened(&AuthRequest::resend_otp("23BCE0000", "fcm").body().unwrap()),
            json!({"encryption": "resendOtp", "userName": "23BCE0000", "otpText": " ",
                   "deviceType": "android", "fcmToken": "fcm", "mobile": ""})
        );
    }

    #[test]
    fn signed_in_requests() {
        for path in [DEFAULT_URL_PATH, "/api/vitian"] {
            assert_eq!(
                Endpoint::LogOut.url(path),
                "https://mobileapp.vitap.ac.in/api/vitian/logOut"
            );
        }
        assert_eq!(
            plain_body(&StudentRequest { appl_no: "77" }).as_deref(),
            Ok(r#"{"applNo":"77"}"#)
        );
        let meta = VitianAttendanceMeta {
            course_id: "AM_CSE4007_00100".into(),
            course_type: "ETH".into(),
            semester_sub_id: "AP2026272".into(),
            class_id: "AP2026272000055".into(),
            attendance_slot: "B2+TB2".into(),
            pattern_id: 12,
            class_group_id: "G".into(),
        };
        let body = plain_body(&meta.request("77")).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            json!({"applNo": "77", "semesterSubId": "AP2026272", "classId": "AP2026272000055",
                   "attendanceSlot": "B2+TB2", "patternId": 12, "courseId": "AM_CSE4007_00100",
                   "courseType": "ETH", "classGrpId": "G"})
        );
    }

    #[test]
    fn status_fields() {
        let read = |answer: Value| {
            decode::<SemesterListResponse>(200, &sealed(answer)).map(|r| r.semester_list.len())
        };
        for fine in [
            json!({}),
            json!({"semesterList": null, "expireFlag": null, "result": null}),
            json!({"expireFlag": false, "serviceIssue": "", "service_issue": 0, "result": 1}),
            json!({"expireFlag": "N", "result": "success"}),
        ] {
            assert_eq!(read(fine), Ok(0));
        }
        for expired in [json!(true), json!(1), json!("Y"), json!("true")] {
            assert_eq!(
                read(json!({"expireFlag": expired, "serviceIssue": true})),
                Err(VitianError::SessionExpired)
            );
        }
        for down in [
            json!({"service_issue": "Try later"}),
            json!({"serviceIssue": true}),
            json!({"result": "Service unavailable. Please try later"}),
        ] {
            assert_eq!(read(down), Err(VitianError::ServiceUnavailable));
        }
        assert_eq!(
            read(json!({"result": "Invalid Parameter"})),
            Err(VitianError::Rejected("Invalid Parameter".into()))
        );
        assert_eq!(
            decode::<SemesterListResponse>(502, "").unwrap_err(),
            VitianError::Status(502)
        );
        assert_eq!(
            decode::<SemesterListResponse>(200, "<html>").unwrap_err(),
            VitianError::Decrypt
        );
    }

    /// Errors reach the log, so they name a missing key but never a value.
    #[test]
    fn parse_errors_hold_no_values() {
        let read = |row: Value| {
            decode::<SemesterListResponse>(200, &sealed(json!({"semesterList": row})))
                .unwrap_err()
                .to_string()
        };
        assert!(read(json!([{"semesterSubId": "S"}])).contains("`semesterDescription`"));
        assert!(!read(json!("private")).contains("private"));
    }

    #[test]
    fn signing_in() {
        let login = LoginResponse::decode(
            200,
            &sealed(json!({"result": "1", "regNo": "23BCE0000", "message": null,
                           "studentApplicationNumber": 2023000001, "otpMsg": "Sent"})),
        )
        .unwrap();
        assert_eq!(&*login.reg_no, "23BCE0000");
        assert_eq!(&*login.student_application_number, "2023000001");
        assert_eq!(
            LoginResponse::decode(200, &sealed(json!({"result": "Invalid credentials"})))
                .unwrap_err(),
            VitianError::Rejected("Invalid credentials".into())
        );

        let signed_in = SubmitOtpResponse::decode(
            200,
            &sealed(json!({"result": "1", "regNo": "23BCE0000", "data": "key", "urlPath": null})),
        )
        .unwrap();
        assert_eq!(&*signed_in.api_key, "key");
        assert_eq!(&*signed_in.url_path, DEFAULT_URL_PATH);
        assert!(!format!("{signed_in:?}{login:?}").contains("key"));
        // A wrong OTP.
        assert_eq!(
            SubmitOtpResponse::decode(200, &sealed(json!({"result": ""}))).unwrap_err(),
            VitianError::Rejected(String::new())
        );
        assert_eq!(
            decode_ack(200, &sealed(json!({"result": "0", "message": "Too many"}))),
            Err(VitianError::Rejected("Too many".into()))
        );
        assert_eq!(decode_ack(200, &sealed(json!({"result": "1"}))), Ok(()));
    }

    #[test]
    fn groups_keep_order_and_skip_status_fields() {
        let exams: Groups<Text> =
            serde_json::from_str(r#"{"FAT": ["a"], "result": "1", "CAT1": [1, null]}"#).unwrap();
        assert_eq!(
            exams.0,
            [
                ("FAT".into(), vec![Text("a".into())]),
                ("CAT1".into(), vec![Text("1".into()), Text::default()])
            ]
        );
    }
}
