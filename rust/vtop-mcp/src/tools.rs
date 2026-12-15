//! The MCP tools: read-only VTOP pages for the caller's account.

use std::future::Future;
use std::sync::Arc;

use axum::http::request::Parts;
use rmcp::handler::server::router::prompt::PromptRouter;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, ResourceContents, ServerCapabilities, ServerConfig,
};
use rmcp::{ServerHandler, prompt_handler, schemars, tool, tool_handler, tool_router};
use serde::{Deserialize, Serialize};
use vtop_analytics::biometric::{validate_range, vtop_date};
use vtop_analytics::outing::OutingKind;
use vtop_analytics::profile::is_secret as is_secret_profile_label;
use vtop_analytics::records::Semester;
use vtop_client::client::CourseFile;
use vtop_client::course_pages::plain_id;
use vtop_client::http::cookie_pairs;
use vtop_client::inputs::{BiometricDate, CourseFilePath, CourseId, CourseType, SemesterId};
use vtop_client::spec::{self, PageSpec, Query};
use vtop_client::types::StudentProfile;
use vtop_client::{VTOP_HOST, VTOP_ORIGIN, VtopClient, VtopError, VtopResult, now_unix};

use crate::analytics;
use crate::bridge::SessionSource;

/// Who calls a tool, put on the request by the auth layer: the access key, and the address its
/// `/mcp` call came from (Convex's `x-forwarded-for`, which only it can set: the engine is
/// reachable only from Convex), shown on the phone's approve sheet.
#[derive(Clone)]
pub struct Caller {
    pub key: String,
    pub ip: Option<String>,
}

/// Runs `call` with a client for `caller`'s session. When VTOP says the
/// session expired, or answers with an HTTP error (it gives 404 for a
/// session it dropped, e.g. after use from another address), drops the
/// session (here and at the edge) and tries once more with a fresh one.
pub async fn with_retry<T, F, Fut>(
    source: &dyn SessionSource,
    caller: &Caller,
    call: F,
) -> Result<T, String>
where
    F: Fn(VtopClient) -> Fut,
    Fut: Future<Output = VtopResult<T>>,
{
    use tracing::Instrument as _;

    let span = tracing::info_span!(
        "mcp.vtop_call",
        mcp.retried = false,
        otel.status_code = tracing::field::Empty,
    );
    async move {
        let mut retried = false;
        loop {
            let session = match source.session(&caller.key, caller.ip.as_deref()).await {
                Ok(session) => session,
                Err(error) => {
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    return Err(error);
                }
            };
            let client = match VtopClient::builder().with_session(&session) {
                Ok(client) => client,
                Err(error) => {
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    return Err(error.to_string());
                }
            };
            match call(client).await {
                Err(VtopError::SessionExpired | VtopError::VtopServerError(_)) if !retried => {
                    retried = true;
                    tracing::Span::current().record("mcp.retried", true);
                    if let Err(error) = source.expire(&caller.key).await {
                        tracing::Span::current().record("otel.status_code", "ERROR");
                        return Err(error);
                    }
                }
                Ok(value) => return Ok(value),
                Err(error) => {
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    return Err(error.to_string());
                }
            }
        }
    }
    .instrument(span)
    .await
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct SemesterArgs {
    #[schemars(description = "VTOP semester id, e.g. AP2026271 (from get_semesters)")]
    pub semester_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct CourseArgs {
    #[schemars(description = "VTOP semester id (from get_semesters)")]
    pub semester_id: String,
    #[schemars(description = "Course id from the attendance or grades list")]
    pub course_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct FullAttendanceArgs {
    #[schemars(description = "VTOP semester id (from get_semesters)")]
    pub semester_id: String,
    #[schemars(description = "Course id from get_attendance")]
    pub course_id: String,
    #[schemars(description = "Course type from get_attendance, e.g. ETH or ELA")]
    pub course_type: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct DateArgs {
    #[schemars(description = "Date as DD/MM/YYYY")]
    pub date: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct CourseClassesArgs {
    #[schemars(description = "VTOP semester id (from get_semesters)")]
    pub semester_id: String,
    #[schemars(description = "Course id from get_courses")]
    pub course_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct CourseDetailArgs {
    #[schemars(description = "VTOP semester id (from get_semesters)")]
    pub semester_id: String,
    #[schemars(description = "Faculty ERP id of the class, from get_course_classes")]
    pub erp_id: String,
    #[schemars(description = "Class id from get_course_classes")]
    pub class_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct FacultySearchArgs {
    #[schemars(
        description = "Optional filter string matching faculty name, designation, school or emp_id (case-insensitive). Omit or pass empty to list all faculty."
    )]
    pub query: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct FacultyDetailArgs {
    #[schemars(
        description = "Faculty employee id (emp_id from search_faculty or get_course_classes)"
    )]
    pub emp_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct DateRangeArgs {
    #[schemars(description = "First day, DD/MM/YYYY")]
    pub from: String,
    #[schemars(description = "Last day, DD/MM/YYYY; at most 14 days after from")]
    pub to: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct CourseFileArgs {
    #[schemars(
        description = "A download path from get_course_detail: a lecture material's path, syllabus_path, all_materials_path or general_materials_path"
    )]
    pub path: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct CoursePlanArgs {
    #[schemars(description = "VTOP semester id (from get_semesters)")]
    pub semester_id: String,
    #[schemars(description = "Class id from get_course_classes")]
    pub class_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct NoArgs {}

/// The semester list with the current one marked: the semester picked in
/// the student's app, else the newest (VTOP lists newest first).
pub fn mark_current(
    data: vtop_client::types::SemesterData,
    picked: Option<&str>,
) -> serde_json::Value {
    let current = picked
        .filter(|id| data.semesters.iter().any(|semester| semester.id == *id))
        .map(str::to_string)
        .or_else(|| data.semesters.first().map(|semester| semester.id.clone()));
    let semesters: Vec<_> = data
        .semesters
        .iter()
        .map(|semester| {
            let parsed = Semester::new(semester.id.clone(), semester.name.clone());
            serde_json::json!({
                "id": semester.id,
                "name": semester.name,
                "season": parsed.season,
                "year": parsed.year,
                "note": parsed.note,
                "current": current.as_deref() == Some(semester.id.as_str()),
            })
        })
        .collect();
    serde_json::json!({ "current_semester_id": current, "semesters": semesters })
}

/// A session as browser cookies (Playwright and Puppeteer take this shape)
/// and as a Cookie header.
pub fn browser_session(cookie_header: &str) -> serde_json::Value {
    let pairs = cookie_pairs(cookie_header);
    let cookies: Vec<_> = pairs
        .iter()
        .map(|(name, value)| {
            serde_json::json!({
                "name": name,
                "value": value,
                "domain": VTOP_HOST,
                "path": "/",
                "secure": true,
                "httpOnly": true,
            })
        })
        .collect();
    let header = pairs
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ");
    serde_json::json!({
        "url": format!("{VTOP_ORIGIN}/vtop/content"),
        "cookie_header": header,
        "cookies": cookies,
    })
}

pub(crate) fn json_result(value: &impl Serialize) -> CallToolResult {
    match serde_json::to_string(value) {
        Ok(json) => CallToolResult::success(vec![ContentBlock::text(json)]),
        Err(error) => tool_error(format!("could not encode the result: {error}")),
    }
}

pub(crate) fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message.into())])
}

pub(crate) fn input<T>(parsed: VtopResult<T>) -> Result<T, CallToolResult> {
    parsed.map_err(|error| tool_error(format!("invalid input: {error}")))
}

/// Files larger than this are not sent to the agent: base64 makes them a
/// third bigger, and few agents read more.
const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;

/// Every day from `from` to `to`, both included; at most
/// [`vtop_analytics::biometric::MAX_RANGE_DAYS`].
pub fn biometric_days(from: &str, to: &str) -> VtopResult<Vec<BiometricDate>> {
    let (first, last) = (
        BiometricDate::parse(from)?.day_number() as i32,
        BiometricDate::parse(to)?.day_number() as i32,
    );
    validate_range(first, last)?
        .map(|day| BiometricDate::parse(&vtop_date(day)))
        .collect()
}

/// A file as the tool result: what it is, as text, then the file itself
/// as an embedded resource.
pub(crate) fn file_result(
    file_name: &str,
    content_type: &str,
    bytes: &[u8],
    uri: &str,
) -> CallToolResult {
    use base64::Engine;
    if bytes.len() > MAX_FILE_BYTES {
        return tool_error(format!(
            "{file_name} is {} MB, too large to hand over (limit {} MB); open it with get_session instead",
            bytes.len() / (1024 * 1024),
            MAX_FILE_BYTES / (1024 * 1024),
        ));
    }
    let about = serde_json::json!({
        "file_name": file_name,
        "content_type": content_type,
        "size_bytes": bytes.len(),
    });
    let blob = base64::engine::general_purpose::STANDARD.encode(bytes);
    CallToolResult::success(vec![
        ContentBlock::text(about.to_string()),
        ContentBlock::resource(ResourceContents::blob(blob, uri).with_mime_type(content_type)),
    ])
}

#[derive(Clone)]
pub struct VtopTools {
    pub(crate) source: Arc<dyn SessionSource>,
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

impl VtopTools {
    pub fn new(source: Arc<dyn SessionSource>) -> Self {
        Self {
            source,
            tool_router: Self::tool_router()
                + Self::more_tools_router()
                + Self::outing_tools_router(),
            prompt_router: Self::prompt_router(),
        }
    }

    /// Fetches with the caller's session and renders the result as JSON.
    pub(crate) async fn fetch<T, F, Fut>(&self, parts: &Parts, call: F) -> CallToolResult
    where
        T: Serialize,
        F: Fn(VtopClient) -> Fut,
        Fut: Future<Output = VtopResult<T>>,
    {
        let Some(caller) = parts.extensions.get::<Caller>().cloned() else {
            return tool_error("no caller on the request");
        };
        match with_retry(self.source.as_ref(), &caller, call).await {
            Ok(value) => match serde_json::to_string(&value) {
                Ok(json) => CallToolResult::success(vec![ContentBlock::text(json)]),
                Err(error) => tool_error(format!("could not encode the result: {error}")),
            },
            Err(message) => tool_error(message),
        }
    }

    /// [`Self::fetch`] for a page that takes only the semester.
    async fn fetch_semester<T>(
        &self,
        parts: &Parts,
        spec: &'static PageSpec<T>,
        semester_id: &str,
    ) -> CallToolResult
    where
        T: Serialize + Send + 'static,
    {
        self.fetch_semester_with(parts, spec, semester_id, |data| data)
            .await
    }

    /// [`Self::fetch`] for a semester page whose raw data is enriched before serialization.
    async fn fetch_semester_with<T, U, F>(
        &self,
        parts: &Parts,
        spec: &'static PageSpec<T>,
        semester_id: &str,
        enrich: F,
    ) -> CallToolResult
    where
        T: Send + 'static,
        U: Serialize,
        F: Fn(T) -> U,
    {
        let semester = match input(SemesterId::parse(semester_id)) {
            Ok(value) => value,
            Err(error) => return error,
        };
        let enrich = &enrich;
        let span_name = format!("mcp.page {}", spec.name);
        let span = tracing::info_span!("mcp.page", otel.name = %span_name, vtop.page = spec.name);
        use tracing::Instrument as _;
        self.fetch(parts, |client| {
            let semester = semester.clone();
            async move {
                client
                    .fetch(spec, &Query::for_semester(semester.as_str()))
                    .await
                    .map(enrich)
            }
        })
        .instrument(span)
        .await
    }

    /// [`Self::fetch`] for a download, handed over as an embedded resource.
    async fn fetch_file<F, Fut>(&self, parts: &Parts, uri: &str, call: F) -> CallToolResult
    where
        F: Fn(VtopClient) -> Fut,
        Fut: Future<Output = VtopResult<CourseFile>>,
    {
        let Some(caller) = parts.extensions.get::<Caller>().cloned() else {
            return tool_error("no caller on the request");
        };
        match with_retry(self.source.as_ref(), &caller, call).await {
            Ok(file) => file_result(&file.file_name, &file.content_type, &file.bytes, uri),
            Err(message) => tool_error(message),
        }
    }
}

#[tool_router]
impl VtopTools {
    #[tool(
        description = "List the student's VTOP semesters (ids and names). The one marked current (also current_semester_id) is the semester picked in the student's app; use it unless they name another. Call this first to get a semester_id.",
        annotations(read_only_hint = true)
    )]
    async fn get_semesters(
        &self,
        Parameters(_): Parameters<NoArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let Some(caller) = parts.extensions.get::<Caller>().cloned() else {
            return tool_error("no caller on the request");
        };
        let data = match with_retry(self.source.as_ref(), &caller, |client| async move {
            client.fetch(&spec::SEMESTERS, &Query::NONE).await
        })
        .await
        {
            Ok(data) => data,
            Err(message) => return tool_error(message),
        };
        // No VTOP request: the bridge has the app's pick.
        let picked = match self.source.whoami(&caller.key).await {
            Ok(Some(identity)) => identity.semester_id,
            _ => None,
        };
        json_result(&mark_current(data, picked.as_deref()))
    }

    #[tool(
        description = "Attendance summary for every course in a semester: raw VTOP records plus precomputed analytics (75% skip/attend buffers in sessions, VTOP vs exact percentage, advice, debarment summary, and skip-1/attend-1 projections), with the course_id and course_type that get_full_attendance takes.",
        annotations(read_only_hint = true)
    )]
    async fn get_attendance(
        &self,
        Parameters(args): Parameters<SemesterArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        self.fetch_semester_with(
            &parts,
            &spec::ATTENDANCE,
            &args.semester_id,
            analytics::enrich_attendance,
        )
        .await
    }

    #[tool(
        description = "Class-by-class attendance for one course: date, slot, day and time, status and remark of each class, plus precomputed analytics (present/OD/absent/unposted counts, current and longest streak, last missed date).",
        annotations(read_only_hint = true)
    )]
    async fn get_full_attendance(
        &self,
        Parameters(args): Parameters<FullAttendanceArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let parsed = (|| {
            Ok((
                SemesterId::parse(&args.semester_id)?,
                CourseId::parse(&args.course_id)?,
                CourseType::parse(&args.course_type)?,
            ))
        })();
        let (semester, course, kind) = match input(parsed) {
            Ok(value) => value,
            Err(error) => return error,
        };
        self.fetch(&parts, |client| {
            let (semester, course, kind) = (semester.clone(), course.clone(), kind.clone());
            async move {
                client
                    .fetch(
                        &spec::FULL_ATTENDANCE,
                        &Query {
                            semester: Some(semester.as_str()),
                            args: &[
                                ("course_id", course.as_str()),
                                ("course_type", kind.as_str()),
                            ],
                        },
                    )
                    .await
                    .map(analytics::enrich_full_attendance)
            }
        })
        .await
    }

    #[tool(
        description = "Weekly timetable for a semester: raw slots and courses plus precomputed analytics (ordered day schedule with back-to-back lab slots merged into single sessions, today's usual classes, next upcoming class per course, and combined course credits). It is the usual week only; holidays, exam days and other changes are in get_academic_calendar.",
        annotations(read_only_hint = true)
    )]
    async fn get_timetable(
        &self,
        Parameters(args): Parameters<SemesterArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let now = now_unix() as i64;
        self.fetch_semester_with(&parts, &spec::TIMETABLE, &args.semester_id, move |data| {
            analytics::enrich_timetable(data, now)
        })
        .await
    }

    #[tool(
        description = "Marks for every course in a semester: raw assessments plus precomputed analytics (weighted total scored, assessed and remaining weightage, re-evaluation deduplication keeping the higher score, percentage and score band per course and assessment).",
        annotations(read_only_hint = true)
    )]
    async fn get_marks(
        &self,
        Parameters(args): Parameters<SemesterArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        self.fetch_semester_with(
            &parts,
            &spec::MARKS,
            &args.semester_id,
            analytics::enrich_marks,
        )
        .await
    }

    #[tool(
        description = "Exam schedule of a semester, grouped by exam type (CAT-I, CAT-II, FAT): raw records plus precomputed analytics (chronologically ordered groups and papers, parsed dates/times, formatted seats, done status in IST, and next upcoming exam paper). Lab FATs are not listed; get_academic_calendar marks those days.",
        annotations(read_only_hint = true)
    )]
    async fn get_exam_schedule(
        &self,
        Parameters(args): Parameters<SemesterArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let now = now_unix() as i64;
        self.fetch_semester_with(
            &parts,
            &spec::EXAM_SCHEDULE,
            &args.semester_id,
            move |data| analytics::enrich_exam_schedule(data, now),
        )
        .await
    }

    #[tool(
        description = "Final grades for a semester: each course's grand total, grade and grading type (RG relative, AG absolute), plus precomputed analytics (exact credit-weighted semester GPA, total credits, pass/fail breakdown, grade counts and per-course grade points/credits), with the course_id that get_grade_details takes.",
        annotations(read_only_hint = true)
    )]
    async fn get_grades(
        &self,
        Parameters(args): Parameters<SemesterArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let semester = match input(SemesterId::parse(&args.semester_id)) {
            Ok(value) => value,
            Err(error) => return error,
        };
        self.fetch(&parts, |client| {
            let semester = semester.clone();
            async move {
                let grades = client
                    .fetch(&spec::GRADES, &Query::for_semester(semester.as_str()))
                    .await?;
                let history = if grades.courses.is_empty() {
                    None
                } else {
                    // Best-effort: semester GPA needs course credits from grade history, but
                    // grades themselves still return cleanly if history cannot be fetched.
                    client.fetch(&spec::GRADE_HISTORY, &Query::NONE).await.ok()
                };
                Ok(analytics::enrich_grades(grades, history))
            }
        })
        .await
    }

    #[tool(
        description = "Mark breakdown behind one course's grade, with normalized grade cutoffs, component section weighted totals (deduplicating re-evaluations) and score bands.",
        annotations(read_only_hint = true)
    )]
    async fn get_grade_details(
        &self,
        Parameters(args): Parameters<CourseArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let parsed = (|| {
            Ok((
                SemesterId::parse(&args.semester_id)?,
                CourseId::parse(&args.course_id)?,
            ))
        })();
        let (semester, course) = match input(parsed) {
            Ok(value) => value,
            Err(error) => return error,
        };
        self.fetch(&parts, |client| {
            let (semester, course) = (semester.clone(), course.clone());
            async move {
                client
                    .fetch(
                        &spec::GRADE_DETAILS,
                        &Query {
                            semester: Some(semester.as_str()),
                            args: &[("course_id", course.as_str())],
                        },
                    )
                    .await
                    .map(analytics::enrich_grade_details)
            }
        })
        .await
    }

    #[tool(
        description = "Full grade history across all semesters: every course with credits, grade, exam month and earlier attempts, plus CGPA, credits registered and earned, grade counts, and precomputed per-session GPAs and pass/fail breakdowns.",
        annotations(read_only_hint = true)
    )]
    async fn get_grade_history(
        &self,
        Parameters(_): Parameters<NoArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        self.fetch(&parts, |client| async move {
            client
                .fetch(&spec::GRADE_HISTORY, &Query::NONE)
                .await
                .map(analytics::enrich_grade_history)
        })
        .await
    }

    #[tool(
        description = "Biometric punches for one day: time and venue of each entry at classes and the hostel, plus precomputed analytics (sorted newest first, entry/exit classification and counts, place and completion status).",
        annotations(read_only_hint = true)
    )]
    async fn get_biometric(
        &self,
        Parameters(args): Parameters<DateArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let date = match input(BiometricDate::parse(&args.date)) {
            Ok(value) => value,
            Err(error) => return error,
        };
        self.fetch(&parts, |client| {
            let date = date.clone();
            async move {
                client
                    .fetch(
                        &spec::BIOMETRIC,
                        &Query {
                            semester: None,
                            args: &[("date", date.as_str())],
                        },
                    )
                    .await
                    .map(analytics::enrich_biometric)
            }
        })
        .await
    }

    #[tool(
        description = "The student's VTOP profile: name, register number, VIT email, program and school, then VTOP's sections in its own wording (PERSONAL INFORMATION with current and permanent address, EDUCATIONAL INFORMATION, FAMILY INFORMATION with parent details, PROCTOR INFORMATION, HOSTEL INFORMATION with block, room, bed type and mess). Each section is groups of label/value fields; empty, '-' or 'NA' means not filled in. The photo is left out and the Aadhaar number shows only its last four digits.",
        annotations(read_only_hint = true)
    )]
    async fn get_profile(
        &self,
        Parameters(_): Parameters<NoArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        self.fetch(&parts, |client| async move {
            client
                .fetch(&spec::PROFILE, &Query::NONE)
                .await
                .map(for_agent)
        })
        .await
    }

    #[tool(
        description = "The student's mentor (proctor, also called faculty adviser): faculty id, name, designation, school, department, cabin, email, intercom and mobile as label/value fields; and the messages the mentor sent in the last week (VTOP removes older ones), each as the message table's column/value pairs. An empty messages list means none.",
        annotations(read_only_hint = true)
    )]
    async fn get_mentor(
        &self,
        Parameters(_): Parameters<NoArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        self.fetch(&parts, |client| async move {
            client.fetch(&spec::MENTOR, &Query::NONE).await
        })
        .await
    }

    #[tool(
        description = "VIT-AP faculty directory (emp_id, name, designation, school). Pass an optional `query` to filter by name, school, designation or emp_id, then pass an entry's `emp_id` to `get_faculty_detail` for cabin, email, research area and open hours.",
        annotations(read_only_hint = true)
    )]
    async fn search_faculty(
        &self,
        Parameters(args): Parameters<FacultySearchArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let query = args.query.unwrap_or_default().trim().to_ascii_lowercase();
        self.fetch(&parts, move |client| {
            let query = query.clone();
            async move {
                let mut data = client.fetch(&spec::FACULTY_DIRECTORY, &Query::NONE).await?;
                if !query.is_empty() {
                    data.entries.retain(|e| {
                        e.name.to_ascii_lowercase().contains(&query)
                            || e.school.to_ascii_lowercase().contains(&query)
                            || e.designation.to_ascii_lowercase().contains(&query)
                            || e.emp_id.to_ascii_lowercase().contains(&query)
                    });
                }
                Ok(data)
            }
        })
        .await
    }

    #[tool(
        description = "Detailed faculty info from VTOP for one `emp_id` (from `search_faculty` or `get_course_classes`): cabin number, VIT email, designation, department, school, intercom, research specialization, and weekly open hours.",
        annotations(read_only_hint = true)
    )]
    async fn get_faculty_detail(
        &self,
        Parameters(args): Parameters<FacultyDetailArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let emp_id = match input(plain_id(&args.emp_id, "faculty id").map(str::to_owned)) {
            Ok(id) => id,
            Err(error) => return error,
        };
        self.fetch(&parts, move |client| {
            let emp_id = emp_id.clone();
            async move {
                let mut detail = client
                    .fetch(
                        &spec::FACULTY_DETAIL,
                        &Query {
                            semester: None,
                            args: &[("emp_id", &emp_id)],
                        },
                    )
                    .await?;
                detail.photo.clear();
                Ok(detail)
            }
        })
        .await
    }
}

/// The profile without what an agent does not need: the photo (a large
/// base64 image) and all but the last four digits of the Aadhaar number.
fn for_agent(mut profile: StudentProfile) -> StudentProfile {
    profile.photo.clear();
    for field in profile
        .sections
        .iter_mut()
        .flat_map(|section| &mut section.groups)
        .flat_map(|group| &mut group.fields)
    {
        if is_secret_profile_label(&field.label) {
            let digits = field.value.chars().filter(char::is_ascii_digit).count();
            if digits > 4 {
                let tail: String = field
                    .value
                    .chars()
                    .skip(field.value.chars().count() - 4)
                    .collect();
                field.value = format!("{}{tail}", "X".repeat(digits - 4));
            }
        }
    }
    profile
}

#[tool_router(router = more_tools_router)]
impl VtopTools {
    #[tool(
        description = "Academic calendar of a semester, sorted by date: raw entries plus precomputed analytics (today's class status and day-order override, remaining instructional days, upcoming exam, next holiday, exam spans and grouped notable events). A day can have several entries.",
        annotations(read_only_hint = true)
    )]
    async fn get_academic_calendar(
        &self,
        Parameters(args): Parameters<SemesterArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let now = now_unix() as i64;
        self.fetch_semester_with(
            &parts,
            &spec::ACADEMIC_CALENDAR,
            &args.semester_id,
            move |data| analytics::enrich_academic_calendar(data, now),
        )
        .await
    }

    #[tool(
        description = "Courses on the course page for a semester: id, code, title and type (ETH, ELA…). Use an id with get_course_classes.",
        annotations(read_only_hint = true)
    )]
    async fn get_courses(
        &self,
        Parameters(args): Parameters<SemesterArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        self.fetch_semester(&parts, &spec::COURSE_PAGE_COURSES, &args.semester_id)
            .await
    }

    #[tool(
        description = "Classes of one course: class_id, erp_id, slot, faculty and school. Use them with get_course_detail.",
        annotations(read_only_hint = true)
    )]
    async fn get_course_classes(
        &self,
        Parameters(args): Parameters<CourseClassesArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let parsed = (|| {
            Ok((
                SemesterId::parse(&args.semester_id)?,
                plain_id(&args.course_id, "course id")?.to_string(),
            ))
        })();
        let (semester, course) = match input(parsed) {
            Ok(value) => value,
            Err(error) => return error,
        };
        self.fetch(&parts, |client| {
            let (semester, course) = (semester.clone(), course.clone());
            async move {
                client
                    .fetch(
                        &spec::COURSE_PAGE_CLASSES,
                        &Query {
                            semester: Some(semester.as_str()),
                            args: &[("course_id", &course)],
                        },
                    )
                    .await
            }
        })
        .await
    }

    #[tool(
        description = "Course page of one class: the lecture plan (dates, topics and materials per lecture), syllabus and course plan availability.",
        annotations(read_only_hint = true)
    )]
    async fn get_course_detail(
        &self,
        Parameters(args): Parameters<CourseDetailArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let parsed = (|| {
            Ok((
                SemesterId::parse(&args.semester_id)?,
                plain_id(&args.erp_id, "faculty id")?.to_string(),
                plain_id(&args.class_id, "class id")?.to_string(),
            ))
        })();
        let (semester, erp, class) = match input(parsed) {
            Ok(value) => value,
            Err(error) => return error,
        };
        self.fetch(&parts, |client| {
            let (semester, erp, class) = (semester.clone(), erp.clone(), class.clone());
            async move {
                client
                    .fetch(
                        &spec::COURSE_PAGE_DETAIL,
                        &Query {
                            semester: Some(semester.as_str()),
                            args: &[("erp_id", &erp), ("class_id", &class)],
                        },
                    )
                    .await
            }
        })
        .await
    }

    #[tool(
        description = "Downloads a file from a class's course page: a lecture's material, the syllabus, or a bundle of all materials. Takes a path from get_course_detail. Returns its name, type and size, then the file itself (usually a PDF, slides or a zip) as an embedded resource. Files over 10 MB are refused.",
        annotations(read_only_hint = true)
    )]
    async fn get_course_file(
        &self,
        Parameters(args): Parameters<CourseFileArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let path = match input(CourseFilePath::parse(&args.path)) {
            Ok(value) => value,
            Err(error) => return error,
        };
        let uri = format!("vtop://course-page/{}", path.as_str());
        self.fetch_file(&parts, &uri, |client| {
            let path = path.clone();
            async move { client.course_page_file(&path).await }
        })
        .await
    }

    #[tool(
        description = "Downloads a class's course plan, an Excel sheet of what each lecture covers, when get_course_detail says has_course_plan. Returned as an embedded resource.",
        annotations(read_only_hint = true)
    )]
    async fn get_course_plan(
        &self,
        Parameters(args): Parameters<CoursePlanArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let parsed = (|| {
            Ok((
                SemesterId::parse(&args.semester_id)?,
                plain_id(&args.class_id, "class id")?.to_string(),
            ))
        })();
        let (semester, class) = match input(parsed) {
            Ok(value) => value,
            Err(error) => return error,
        };
        let uri = format!("vtop://course-plan/{}/{class}", semester.as_str());
        self.fetch_file(&parts, &uri, |client| {
            let (semester, class) = (semester.clone(), class.clone());
            async move { client.course_plan(&semester, &class).await }
        })
        .await
    }

    #[tool(
        description = "Biometric punches for each day from one date to another (at most 14 days), oldest first: each day's date and its entries, as get_biometric gives them.",
        annotations(read_only_hint = true)
    )]
    async fn get_biometric_range(
        &self,
        Parameters(args): Parameters<DateRangeArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let days = match input(biometric_days(&args.from, &args.to)) {
            Ok(value) => value,
            Err(error) => return error,
        };
        self.fetch(&parts, |client| {
            let days = days.clone();
            async move {
                let mut found = Vec::with_capacity(days.len());
                for date in &days {
                    let day = client
                        .fetch(
                            &spec::BIOMETRIC,
                            &Query {
                                semester: None,
                                args: &[("date", date.as_str())],
                            },
                        )
                        .await?;
                    found.push(analytics::enrich_biometric(day));
                }
                Ok(found)
            }
        })
        .await
    }

    #[tool(
        description = "General (day) outing: raw form state, student info and records, plus precomputed analytics (open status, allowed leaving/return windows, earliest valid leaving and default return times in IST, and requests with standing and upcoming highlights).",
        annotations(read_only_hint = true)
    )]
    async fn get_general_outing(
        &self,
        Parameters(_): Parameters<NoArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let now = now_unix() as i64;
        self.fetch(&parts, |client| async move {
            client
                .fetch(&spec::GENERAL_OUTING, &Query::NONE)
                .await
                .map(|data| analytics::enrich_general_outing(OutingKind::General, data, now))
        })
        .await
    }

    #[tool(
        description = "Vacation request (a longer leave, applied for any day ahead with no 24 h notice; the stay is capped at max_days_away days counting both ends): raw form state, student info and records, plus the same precomputed analytics as get_general_outing.",
        annotations(read_only_hint = true)
    )]
    async fn get_vacation_outing(
        &self,
        Parameters(_): Parameters<NoArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let now = now_unix() as i64;
        self.fetch(&parts, |client| async move {
            client
                .fetch(&spec::VACATION_OUTING, &Query::NONE)
                .await
                .map(|data| analytics::enrich_general_outing(OutingKind::Vacation, data, now))
        })
        .await
    }

    #[tool(
        description = "Weekend outing: raw form state, student info and records, plus precomputed analytics (open status, offered outing dates with weekdays, allowed days label, and requests with standing and upcoming highlights).",
        annotations(read_only_hint = true)
    )]
    async fn get_weekend_outing(
        &self,
        Parameters(_): Parameters<NoArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let now = now_unix() as i64;
        self.fetch(&parts, |client| async move {
            client
                .fetch(&spec::WEEKEND_OUTING, &Query::NONE)
                .await
                .map(|data| analytics::enrich_weekend_outing(data, now))
        })
        .await
    }

    #[tool(
        description = "A live, signed-in VTOP session for a browser, so you can open VTOP as the student (for pages no other tool covers). Returns `url`, `cookies` (Playwright `context.add_cookies(cookies)` / Puppeteer `page.setCookie(...cookies)` shape) and `cookie_header` (for curl or requests). To use it: add the cookies to the browser context, then open `url`; it lands on the signed-in VTOP home. If VTOP shows its login page, the session expired: call get_session again. Needs the student's permission on this access key (whoami: session); without it this answers session_off. This is the student's full account: anything done in the browser acts as them, so do only what they asked, never print or share the cookies, and confirm before submitting any form.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn get_session(
        &self,
        Parameters(_): Parameters<NoArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let Some(caller) = parts.extensions.get::<Caller>().cloned() else {
            return tool_error("no caller on the request");
        };
        // Asked fresh each time (no VTOP call), so turning it off takes effect at once.
        match self.source.whoami(&caller.key).await {
            Ok(Some(identity)) if identity.session => {}
            Ok(Some(_)) => return tool_error(SESSION_OFF),
            Ok(None) => return tool_error("key_unknown: Unknown or revoked access key."),
            Err(message) => return tool_error(message),
        }
        // The bridge checks the session with VTOP before handing it out.
        match self.source.session(&caller.key, caller.ip.as_deref()).await {
            Ok(session) => json_result(&browser_session(&session.cookies)),
            Err(message) => tool_error(message),
        }
    }

    #[tool(
        description = "Who this access key belongs to: registration number, key label, outings (whether the student allowed this key to apply for and cancel outings) and session (whether they allowed get_session). Does not contact VTOP.",
        annotations(read_only_hint = true)
    )]
    async fn whoami(
        &self,
        Parameters(_): Parameters<NoArgs>,
        Extension(parts): Extension<Parts>,
    ) -> CallToolResult {
        let Some(Caller { key, .. }) = parts.extensions.get::<Caller>().cloned() else {
            return tool_error("no caller on the request");
        };
        match self.source.whoami(&key).await {
            Ok(Some(identity)) => match serde_json::to_string(&identity) {
                Ok(json) => CallToolResult::success(vec![ContentBlock::text(json)]),
                Err(error) => tool_error(format!("could not encode the result: {error}")),
            },
            Ok(None) => tool_error("key_unknown: Unknown or revoked access key."),
            Err(message) => tool_error(message),
        }
    }
}

/// What an agent is told when the key may not take the student's live VTOP session.
pub const SESSION_OFF: &str = "session_off: The student has not allowed this access key to \
sign in to VTOP as them. They can turn it on in VITAP Mate → Settings → Connected apps → \
this key → Let it sign in to VTOP as you. The other tools still work.";

/// What an agent reads on connecting: how the tools fit together.
const INSTRUCTIONS: &str = "\
Access to one VIT-AP student's VTOP data. Every tool is read-only except get_session, \
which hands over a live login for a browser: use it only for pages the other tools do \
not cover, act only as the student asked, confirm before submitting anything, and never \
show the cookies. It needs the student's permission on this access key (whoami shows \
session); without it it answers session_off, and the student can turn it on in the app; and apply_general_outing, apply_vacation_outing, apply_weekend_outing and cancel_outing, \
which change the student's outing requests. Those take two calls: the first only checks \
the request and returns it with a confirmation code. Show the student that request and \
send the code back only after they say yes; never confirm on their behalf. They also need \
the student's permission on this access key (whoami shows outings); without it they \
answer outings_off, and the student can turn it on in the app.

- Call get_semesters first and use the semester marked current (current_semester_id) \
as semester_id unless the student names another. It is the semester picked in the \
student's app, or else the newest, as VTOP lists them newest first.
- Ids chain from one tool to the next: get_attendance gives course_id and course_type \
for get_full_attendance; get_courses gives course_id for get_course_classes, which \
gives erp_id and class_id for get_course_detail.
- Dates: get_biometric and get_biometric_range take DD/MM/YYYY. VTOP returns them in mixed forms: \
01-Jul-2026 in attendance and exams, 18/07/2026 in biometrics, 2026-10-01 in the \
academic calendar. Take \"today\" in India time (IST).
- Attendance is counted per course and type, theory and lab separately; a lab \
session counts once even when it spans two slots. Approved OD counts as present. \
It is checked before each CAT and before the FAT: below 75% in a course then means \
the student is debarred from that next exam; debarred from the FAT, they must \
re-register the course. VTOP usually rounds the percentage up, so 74.5% \
may show as 75%: work from the exact attended and total classes, and mention the \
rounding when a course is near 75%. When asked, work out from the attended and total classes how many \
more the student must attend, or can miss, to stay at 75%. OD is applied by a \
faculty or club coordinator and can show up days later. Attendance is usually posted \
the same day, sometimes right after class and sometimes at night.
- CAT-1 and CAT-2 are the mid-term exams, each covering about two modules of the \
syllabus; no classes run on CAT days. FAT is the final exam over the full syllabus.
- Saturday is usually a class day and Sunday a holiday. Before saying whether a day \
has classes, check get_academic_calendar for that date: it marks holidays, exam days \
and other changes to the usual timetable.
- Lab FATs are held in the lab slots of that day's timetable, so the student sits the \
lab exam in place of that lab class; theory classes that day happen as usual. Lab FAT \
days are marked only in get_academic_calendar, not in get_exam_schedule.
- Timetable slots: letter slots such as A1, B2 or TA1 are theory, 50 minutes each; \
L slots are lab, and a lab session is two back-to-back L slots (100 minutes).
- Slot times differ by day and slot: read them from get_timetable, never assume them.
- Course types: ETH, ELA and EPJ are the theory, lab and project parts of one \
embedded course; TH, LO and PJT are standalone theory, lab and project courses; SS \
is soft skills. Credits are typically theory 3, lab 1 and embedded 4; read the real \
value from get_timetable or get_grade_history.
- Before each semester, students register on VTOP (FFCS), picking their courses, \
slots and faculty.
- A year has a Fall and a Winter semester, plus a short summer semester.
- Theory marks are typically CAT-1 15, CAT-2 15, continuous assessment (quizzes, \
assignments) 30 and FAT 40, out of 100, but a course can change this, so read the \
weights from get_marks. Lab courses are typically continuous assessment 60 and lab \
FAT 40. Passing also needs at least 40% in the FAT itself.
- Grading is usually relative (S, A, B, C, D, E, F), with absolute grading for small \
classes. CGPA is credit-weighted, with grade points S=10, A=9, B=8, C=7, D=6, E=5 \
and F=0. A student who fails a course, or misses its FAT without an approved reason, \
must re-register it in a later semester; a passed course can also be re-registered to \
improve the grade. An approved medical or OD absence can get a re-CAT or re-FAT.
- Faculty names, emails and cabins from VTOP may be shown to the student.
- The mentor (proctor or faculty adviser) is the student's first contact for \
attendance, OD, leave and academic problems; get_mentor gives their cabin, email \
and mobile, and the messages they sent this week. get_profile has the student's \
own details, addresses, parents, school before VIT and hostel room; share only what \
the student asks for, and do not repeat personal details (date of birth, family, \
religion, caste, income) unless asked.
- Outings: a general outing is a short leave (up to 15 days, 24 h notice); a vacation request is a \
longer leave (up to 30 days, no 24 h notice); a weekend outing means going out in the morning and \
returning by night. There is no fixed limit on outings. Outing dates are DD-Mon-YYYY (11-Oct-2026) \
and general/vacation times 24-hour HH:MM. A weekend outing's place and time_slot are option values \
from get_weekend_outing. Once a request is accepted, its pass_id gives the PDF pass through \
get_outing_pass.
- Files: get_course_file takes a path from get_course_detail (a lecture's materials, \
syllabus_path, all_materials_path) and returns the file as an embedded resource; \
get_course_plan gives the course plan sheet.
- The biometric log records entries at both classes and the hostel. Hostellers must \
be back by 8:30 pm and may leave from 5 am (boys) or 6 am (girls); these times can \
change.
- Precomputed analytics: attendance, timetable, marks, exams, grades, grade history, \
academic calendar, biometric and outing tools attach an `analytics` object computed by the \
same calculator as the phone app alongside the raw VTOP fields. Prefer those exact numbers \
(75% skip/attend buffers, exact vs VTOP percentage, semester/session GPA, merged lab slots, \
weighted mark totals, offered outing dates) over manual arithmetic.
- Common questions:
  - Classes today or on a date: get_timetable for that weekday, then \
get_academic_calendar for that date.
  - Can I skip a class: the day's classes from get_timetable, each course's \
attended and total from get_attendance, then the 75% calculation.
  - Next exam: get_exam_schedule for CATs and theory FATs, get_academic_calendar \
for lab FATs.
  - Marks needed in the FAT: the weighted marks so far from get_marks, the FAT's \
weightage, the 40% FAT minimum, and the grade ranges from get_grade_details once \
grades exist.
- The first call can take up to a minute while the student's phone or the server \
signs in to VTOP; wait for it rather than retrying.
- Errors: key_unknown means the access key was revoked; phone_unreachable or \
phone_timeout means the student should open the VITAP Mate app; rate_limited means \
wait a minute.";

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for VtopTools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .build(),
        )
        .with_instructions(INSTRUCTIONS)
    }
}

#[cfg(test)]
mod tests {
    /// A read page with no tool is out of MCP clients' reach. The router macro collects the
    /// tools from methods, so this reads the source for each spec's constant.
    #[test]
    fn every_spec_has_a_tool() {
        let tools = include_str!("tools.rs");
        for name in super::spec::names() {
            let spec = format!("spec::{}", name.to_uppercase());
            assert!(tools.contains(&spec), "no MCP tool fetches {spec}");
        }
    }
}
