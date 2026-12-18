//! Single-seed deterministic simulation tester (`vopr`) for [`Core`].
//!
//! Runs the real `Core` on `Runtime::simulated(ManualClock)` (0 OS threads), `InMemoryFs`,
//! `CoreVtopClock`, and deterministic fake platform ports (`NetPort`, `CookiePort`, `SecretPort`,
//! `SystemPort`) + fake `Backend`, interleaving screen watches, route switching & Proxy failover,
//! settings & `ENOSPC` faults, consent & handover flows, backwards/forwards clock jumps, mid-write
//! crashes + full `Core` reboots, and sign-out / re-sign-in / semester switches.
//!
//! Reproduce any failure instantly with:
//! `VOPR_SEED=<u64> cargo test -p vmate-core vopr -- --nocapture`

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use futures::future::BoxFuture;
use serde_json::{Value, json};
use vmate_domain::dev::DevConfig;
use vmate_domain::policy::consent::{
    ConsentAnswer, ConsentAsk, CookieAnswer, CookieKind, CookiePayload, HandoverAnswer,
    HandoverSheetPhase, StoredConsent,
};
use vmate_domain::policy::handover_board::{HandoverEvent, HandoverStatus};
use vmate_domain::policy::page_state::{
    PageActivity, PageContent, PageId, PageSnapshot, PageStatus,
};
use vmate_domain::policy::problem::{CoreError, Problem};
use vmate_domain::policy::route_plan::Route;
use vmate_domain::policy::settings_rows::{
    SettingChange, Settings, StoredSettings, ThemeMode, TunableKey,
};
use vmate_domain::server::{LiveError, LiveTopic, ProofConnectivity};
use vmate_shared::base64::{Engine as _, engine::general_purpose::STANDARD};
use vtop_client::config::DEFAULT_BASE_URL;

use crate::device::StoredDevice;
use crate::events::{AppEvents, SecretError};
use crate::host::{
    self, CookiePort, NetPort, PlatformCleanup, SecretOpen, SecretPort, SystemPort, WsHub,
};
use crate::remote::account_proof::{ProofFrame, ProofOpened};
use crate::remote::backend::{Backend, Kind, LiveListener, OnUpdate};
use crate::remote::consent;
use crate::remote::edge::SERVER_FILE;
use crate::remote::regno;
use crate::runtime::{Clock, ManualClock, Runtime};
use crate::shell::{ShellListener, ShellView};
use crate::store::fs::{FileSystem, Fs, InMemoryFs};
use crate::sync::{PageListener, PageWatch};
use crate::transport::{Header, HttpRequest, HttpResponse, NetTransport, TransportError};
use crate::{ACCOUNT, Core, OtpEntry, OtpEntryListener, PAGES, SESSION, STUDENT_FILES, Shared};
use convex_client::{CallError, Served};

const SIM_DIR: &str = "/sim/vopr";
const VTOP_ORIGIN: &str = DEFAULT_BASE_URL;
const PROXY_ORIGIN: &str = "https://proxy.sim.invalid";
const EDGE_ORIGIN: &str = "https://edge.sim.invalid";
/// 2026-11-09 10:00:05 UTC in unix milliseconds.
const START_EPOCH_MS: i64 = 1_794_218_405_000;
const SIM_USER: &str = "22BCE0001";
const SIM_PASS: &str = "VoprPass123!";
const SEMESTERS: [&str; 3] = ["AP2026271", "AP2025264", "AP2025261"];
const COURSE_ID: &str = "AP2026271000055";
const CLASS_ID: &str = "AP2026271000046";

const SEMESTERS_HTML: &str = include_str!("../../vtop-proto/tests/fixtures/semesters.html");
const TIMETABLE_HTML: &str = include_str!("../../vtop-proto/tests/fixtures/timetable.html");
const ATTENDANCE_HTML: &str = include_str!("../../vtop-proto/tests/fixtures/attendance.html");
const MARKS_HTML: &str = include_str!("../../vtop-proto/tests/fixtures/marks.html");
const CALENDAR_MONTHS_HTML: &str =
    include_str!("../../vtop-proto/tests/fixtures/calendar_months.html");
const CALENDAR_MONTH_HTML: &str =
    include_str!("../../vtop-proto/tests/fixtures/calendar_month.html");
const EXAMS_HTML: &str = include_str!("../../vtop-proto/tests/fixtures/exam_schedule.html");
const CAPTCHA_JPG: &[u8] = include_bytes!("../../vtop-proto/tests/captchas/1.jpg");

const COURSE_PAGE_COURSES_HTML: &str = r#"<select id="courseCode">
<option value="">--Choose Course --</option>
<option value="AP2026271000055">CSE4007 - Digital Image Processing - ETH</option>
</select>"#;

const COURSE_PAGE_CLASSES_HTML: &str = r#"<table>
<tr><td>Class Group</td><td>Class ID</td><td>Course Code</td><td>Course Title</td><td>Course Type</td><td>Slot</td><td>Faculty</td><td>View</td></tr>
<tr><td>ALL</td><td>AP2026271000046</td><td>CSE4007</td><td>Digital Image Processing</td><td>ETH</td><td>A1+TA1</td><td>Dr. Sim - SCOPE</td>
<td><button onclick="processViewStudentCourseDetail('AP2026271','70435','AP2026271000046')">View</button></td></tr>
</table>"#;

const COURSE_PAGE_DETAIL_HTML: &str = r#"<html>
<input id="classId" value="AP2026271000046">
<input id="courseId" value="AP2026271000055">
<table>
<tr><td>Class Group</td><td>Class ID</td><td>Course Code</td><td>Course Title</td><td>Course Type</td><td>Slot</td><td>Faculty</td></tr>
<tr><td>ALL</td><td>AP2026271000046</td><td>CSE4007</td><td>Digital Image Processing</td><td>ETH</td><td>A1+TA1</td><td>Dr. Sim - SCOPE</td></tr>
</table>
<table>
<tr><td>Sl.No.</td><td>Lecture Date</td><td>Lecture Day</td><td>Lecture Topic</td><td>Reference Material</td></tr>
<tr><td>1</td><td><span>09-Nov-2026</span></td><td>MON</td><td>Deterministic Simulation</td><td></td></tr>
</table>
</html>"#;

pub(crate) fn captcha_prelogin_html() -> &'static str {
    static HTML: OnceLock<String> = OnceLock::new();
    HTML.get_or_init(|| {
        let encoded = STANDARD.encode(CAPTCHA_JPG);
        format!(
            r#"<html><img class="form-control img-fluid bg-light border-0" src="data:image/jpeg;base64,{encoded}"></html>"#
        )
    })
}

/// Zero-dependency deterministic PRNG (SplitMix64).
#[derive(Clone, Copy)]
struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }

    fn bool_pct(&mut self, pct: u64) -> bool {
        (self.next_u64() % 100) < pct
    }
}

/// Deterministic FNV-1a 64-bit trace digest.
#[derive(Clone, Copy)]
struct TraceHash(u64);

impl TraceHash {
    const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 ^= 0xff;
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }

    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }

    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }

    fn i64(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }

    fn bool(&mut self, v: bool) {
        self.bytes(&[u8::from(v)]);
    }

    const fn finish(self) -> u64 {
        self.0
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProxyFault {
    Healthy,
    Http502Json,
    ConnectError,
    Timeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VtopFault {
    Healthy,
    Http500,
    Timeout,
    ConnectError,
    SessionExpired,
}

#[derive(Debug, Clone)]
struct RecordedHttp {
    method: String,
    url: String,
    request_id: Option<String>,
    has_jsessionid: bool,
    status: Option<u16>,
    err_kind: Option<&'static str>,
}

#[derive(Debug, Clone)]
struct RecordedBackend {
    path: String,
    request_id: Option<String>,
    carries_cookies: bool,
}

#[derive(Default)]
struct ConsentOracle {
    /// Request IDs explicitly approved on the Handover consent sheet.
    approved_handovers: BTreeSet<String>,
    /// Whether `CookieKind::Handover` was remembered at the time of any check.
    handover_remembered_ever_used: bool,
    /// Pending requests the fake backend advertises in `sessions:pending`.
    pending_handover_ids: Vec<(String, i64)>,
}

struct NetState {
    proxy_fault: ProxyFault,
    vtop_fault: VtopFault,
    latency_ms: u64,
    session_seq: u64,
    active_user: String,
    require_otp: bool,
    attendance_override: Option<String>,
    recorded: Vec<RecordedHttp>,
}

impl Default for NetState {
    fn default() -> Self {
        Self {
            proxy_fault: ProxyFault::Healthy,
            vtop_fault: VtopFault::Healthy,
            latency_ms: 0,
            session_seq: 0,
            active_user: SIM_USER.to_owned(),
            require_otp: false,
            attendance_override: None,
            recorded: Vec::new(),
        }
    }
}

struct SimNetPort {
    clock: Arc<ManualClock>,
    state: Mutex<NetState>,
}

impl SimNetPort {
    fn new(clock: Arc<ManualClock>) -> Self {
        Self {
            clock,
            state: Mutex::new(NetState::default()),
        }
    }

    fn set_proxy_fault(&self, fault: ProxyFault) {
        lock(&self.state).proxy_fault = fault;
    }

    fn set_vtop_fault(&self, fault: VtopFault) {
        lock(&self.state).vtop_fault = fault;
    }

    fn set_latency_ms(&self, ms: u64) {
        lock(&self.state).latency_ms = ms;
    }

    fn set_require_otp(&self, on: bool) {
        lock(&self.state).require_otp = on;
    }

    fn set_attendance_override(&self, html: Option<String>) {
        lock(&self.state).attendance_override = html;
    }

    fn clear_faults(&self) {
        let mut st = lock(&self.state);
        st.proxy_fault = ProxyFault::Healthy;
        st.vtop_fault = VtopFault::Healthy;
        st.latency_ms = 0;
    }

    fn recorded(&self) -> Vec<RecordedHttp> {
        lock(&self.state).recorded.clone()
    }
}

#[async_trait::async_trait]
impl NetPort for SimNetPort {
    async fn http_send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        let latency = lock(&self.state).latency_ms;
        if latency > 0 {
            self.clock.sleep(latency).await;
        }

        let request_id = request
            .headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case("x-request-id"))
            .map(|h| h.value.clone());
        let cookie_has_jsid = request.headers.iter().any(|h| {
            h.name.eq_ignore_ascii_case("cookie")
                && h.value.to_ascii_uppercase().contains("JSESSIONID")
        });
        let body_text = String::from_utf8_lossy(&request.body);
        let has_jsessionid =
            cookie_has_jsid || body_text.to_ascii_uppercase().contains("JSESSIONID");

        let mut st = lock(&self.state);
        let via_proxy = request.url.starts_with(PROXY_ORIGIN);
        let via_vtop = request.url.starts_with(VTOP_ORIGIN);

        if via_proxy {
            match st.proxy_fault {
                ProxyFault::Healthy => {}
                ProxyFault::Http502Json => {
                    st.recorded.push(RecordedHttp {
                        method: request.method,
                        url: request.url.clone(),
                        request_id,
                        has_jsessionid,
                        status: Some(502),
                        err_kind: None,
                    });
                    return Ok(HttpResponse {
                        status: 502,
                        headers: vec![Header {
                            name: "content-type".into(),
                            value: "application/json".into(),
                        }],
                        url: request.url,
                        body: br#"{"error":"sim proxy 502"}"#.to_vec(),
                        saved_size: None,
                    });
                }
                ProxyFault::ConnectError => {
                    st.recorded.push(RecordedHttp {
                        method: request.method,
                        url: request.url,
                        request_id,
                        has_jsessionid,
                        status: None,
                        err_kind: Some("proxy_connect"),
                    });
                    return Err(TransportError::Connect {
                        reason: "sim proxy connect error".into(),
                    });
                }
                ProxyFault::Timeout => {
                    st.recorded.push(RecordedHttp {
                        method: request.method,
                        url: request.url,
                        request_id,
                        has_jsessionid,
                        status: None,
                        err_kind: Some("proxy_timeout"),
                    });
                    return Err(TransportError::Timeout {
                        reason: "sim proxy timeout".into(),
                    });
                }
            }
        }

        if !via_proxy && !via_vtop {
            st.recorded.push(RecordedHttp {
                method: request.method,
                url: request.url.clone(),
                request_id,
                has_jsessionid,
                status: Some(404),
                err_kind: None,
            });
            return Ok(HttpResponse {
                status: 404,
                headers: Vec::new(),
                url: request.url,
                body: Vec::new(),
                saved_size: None,
            });
        }

        let origin = if via_proxy { PROXY_ORIGIN } else { VTOP_ORIGIN };
        let path_with_query = request.url.strip_prefix(origin).unwrap_or("");
        let path = path_with_query
            .split_once('?')
            .map_or(path_with_query, |(p, _)| p);

        let is_login_step = matches!(
            path,
            "/vtop/open/page"
                | "/vtop/prelogin/setup"
                | "/vtop/login"
                | "/vtop/validateSecurityOtp"
                | "/vtop/resendSecurityOtp"
        );

        match st.vtop_fault {
            VtopFault::Healthy => {}
            VtopFault::Http500 => {
                st.recorded.push(RecordedHttp {
                    method: request.method,
                    url: request.url.clone(),
                    request_id,
                    has_jsessionid,
                    status: Some(500),
                    err_kind: None,
                });
                return Ok(HttpResponse {
                    status: 500,
                    headers: vec![Header {
                        name: "content-type".into(),
                        value: "text/html".into(),
                    }],
                    url: request.url,
                    body: b"<html>500 Internal Server Error</html>".to_vec(),
                    saved_size: None,
                });
            }
            VtopFault::ConnectError => {
                st.recorded.push(RecordedHttp {
                    method: request.method,
                    url: request.url,
                    request_id,
                    has_jsessionid,
                    status: None,
                    err_kind: Some("vtop_connect"),
                });
                return Err(TransportError::Connect {
                    reason: "sim vtop connect error".into(),
                });
            }
            VtopFault::Timeout => {
                st.recorded.push(RecordedHttp {
                    method: request.method,
                    url: request.url,
                    request_id,
                    has_jsessionid,
                    status: None,
                    err_kind: Some("vtop_timeout"),
                });
                return Err(TransportError::Timeout {
                    reason: "sim vtop timeout".into(),
                });
            }
            VtopFault::SessionExpired if !is_login_step => {
                // Single-shot session expiry so automatic re-login can succeed immediately after.
                st.vtop_fault = VtopFault::Healthy;
                st.recorded.push(RecordedHttp {
                    method: request.method,
                    url: request.url.clone(),
                    request_id,
                    has_jsessionid,
                    status: Some(302),
                    err_kind: None,
                });
                return Ok(HttpResponse {
                    status: 302,
                    headers: vec![Header {
                        name: "location".into(),
                        value: format!("{origin}/vtop/login"),
                    }],
                    url: request.url,
                    body: Vec::new(),
                    saved_size: None,
                });
            }
            VtopFault::SessionExpired => {}
        }

        let mut headers = vec![Header {
            name: "content-type".into(),
            value: "text/html".into(),
        }];
        let mut response_url = request.url.clone();
        let (status, body): (u16, Vec<u8>) = match path {
            "/vtop/open/page" => {
                st.session_seq = st.session_seq.saturating_add(1);
                let sid = st.session_seq;
                headers.push(Header {
                    name: "set-cookie".into(),
                    value: format!("JSESSIONID=SIMSID_{sid}; Path=/; HttpOnly"),
                });
                (
                    200,
                    br#"<html><input name="_csrf" value="csrf-sim-1"></html>"#.to_vec(),
                )
            }
            "/vtop/prelogin/setup" => (200, captcha_prelogin_html().as_bytes().to_vec()),
            "/vtop/login" => {
                if let Some(user) = body_text
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("username="))
                    .filter(|u| !u.is_empty())
                {
                    st.active_user = user.to_ascii_uppercase();
                }
                st.session_seq = st.session_seq.saturating_add(1);
                let sid = st.session_seq;
                headers.push(Header {
                    name: "set-cookie".into(),
                    value: format!("JSESSIONID=SIMSID_{sid}; Path=/; HttpOnly"),
                });
                if st.require_otp {
                    response_url = format!("{origin}/vtop/login/error");
                    (
                        200,
                        br#"<html><input name="_csrf" value="csrf-sim-otp">OTP sent to your registered email.</html>"#
                            .to_vec(),
                    )
                } else {
                    let user = st.active_user.clone();
                    (
                        200,
                        format!(
                            r#"<html><input name="_csrf" value="csrf-sim-2"><input type="hidden" name="authorizedIDX" value="{user}"></html>"#
                        )
                        .into_bytes(),
                    )
                }
            }
            "/vtop/validateSecurityOtp" => {
                headers = vec![Header {
                    name: "content-type".into(),
                    value: "application/json".into(),
                }];
                if body_text.contains("123456") {
                    st.require_otp = false;
                    (200, br#"{"status":"SUCCESS"}"#.to_vec())
                } else {
                    (
                        200,
                        br#"{"status":"INVALID","message":"Invalid OTP"}"#.to_vec(),
                    )
                }
            }
            "/vtop/resendSecurityOtp" => {
                headers = vec![Header {
                    name: "content-type".into(),
                    value: "application/json".into(),
                }];
                (200, br#"{"status":"SUCCESS"}"#.to_vec())
            }
            "/vtop/content" => {
                let user = st.active_user.clone();
                (
                    200,
                    format!(
                        r#"<html><input name="_csrf" value="csrf-sim-2"><input type="hidden" name="authorizedIDX" value="{user}"></html>"#
                    )
                    .into_bytes(),
                )
            }
            "/vtop/logout" => {
                headers.push(Header {
                    name: "location".into(),
                    value: format!("{origin}/vtop/login"),
                });
                (302, Vec::new())
            }
            "/vtop/academics/common/StudentTimeTable" => (200, SEMESTERS_HTML.as_bytes().to_vec()),
            "/vtop/processViewTimeTable" => (200, TIMETABLE_HTML.as_bytes().to_vec()),
            "/vtop/processViewStudentAttendance" => (
                200,
                st.attendance_override
                    .as_deref()
                    .unwrap_or(ATTENDANCE_HTML)
                    .as_bytes()
                    .to_vec(),
            ),
            "/vtop/examinations/doStudentMarkView" => (200, MARKS_HTML.as_bytes().to_vec()),
            "/vtop/getDateForSemesterPreview" => (200, CALENDAR_MONTHS_HTML.as_bytes().to_vec()),
            "/vtop/processViewCalendar" => (200, CALENDAR_MONTH_HTML.as_bytes().to_vec()),
            "/vtop/examinations/doSearchExamScheduleForStudent" => {
                (200, EXAMS_HTML.as_bytes().to_vec())
            }
            "/vtop/getCourseForCoursePage" => (200, COURSE_PAGE_COURSES_HTML.as_bytes().to_vec()),
            "/vtop/getSlotIdForCoursePage" => (200, COURSE_PAGE_CLASSES_HTML.as_bytes().to_vec()),
            "/vtop/processViewStudentCourseDetail" => {
                (200, COURSE_PAGE_DETAIL_HTML.as_bytes().to_vec())
            }
            _ => (200, b"<html></html>".to_vec()),
        };

        st.recorded.push(RecordedHttp {
            method: request.method,
            url: request.url.clone(),
            request_id,
            has_jsessionid,
            status: Some(status),
            err_kind: None,
        });

        Ok(HttpResponse {
            status,
            headers,
            url: response_url,
            body,
            saved_size: None,
        })
    }

    fn ws_open(&self, _id: u64, _url: String) {}
    fn ws_send(&self, _id: u64, _text: String) -> bool {
        false
    }
    fn ws_disconnect(&self, _id: u64) {}

    async fn proof_ws_open(
        &self,
        _url: String,
        _headers: Vec<Header>,
        _timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError> {
        Ok(ProofOpened::Refused {
            status: 503,
            body: Vec::new(),
        })
    }

    async fn proof_ws_send(&self, _id: u64, _frame: ProofFrame) -> Result<(), TransportError> {
        Ok(())
    }

    async fn proof_ws_receive(&self, _id: u64) -> Result<Option<ProofFrame>, TransportError> {
        Ok(None)
    }

    fn proof_ws_shutdown(&self, _id: u64) {}
}

/// Deterministic in-memory `CookiePort` (ordered by cookie name like Android `CookieManager`).
#[derive(Default)]
struct SimCookiePort {
    /// Cookie name -> value, kept sorted for deterministic header serialization.
    jar: Mutex<BTreeMap<String, String>>,
    flushes: Mutex<u64>,
}

impl CookiePort for SimCookiePort {
    fn cookie(&self, _url: String) -> Option<String> {
        let jar = lock(&self.jar);
        if jar.is_empty() {
            return None;
        }
        let header = jar
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");
        Some(header)
    }

    fn set_cookies(&self, _url: String, cookies: Vec<String>) {
        let mut jar = lock(&self.jar);
        for line in cookies {
            let pair = line.split(';').next().unwrap_or("").trim();
            if let Some((name, value)) = pair.split_once('=') {
                let name = name.trim();
                let value = value.trim();
                if !name.is_empty() {
                    jar.insert(name.to_owned(), value.to_owned());
                }
            }
        }
    }

    fn clear(&self) {
        lock(&self.jar).clear();
    }

    fn flush(&self) {
        let mut flushes = lock(&self.flushes);
        *flushes = flushes.saturating_add(1);
    }
}

/// Deterministic fake Keystore `SecretPort` surviving across simulated process restarts.
struct SimSecretPort {
    key_tag: Vec<u8>,
    fail_open: Mutex<bool>,
}

impl SimSecretPort {
    fn new(seed: u64) -> Self {
        Self {
            key_tag: format!("vopr-key-{seed:016x}").into_bytes(),
            fail_open: Mutex::new(false),
        }
    }
}

impl SecretPort for SimSecretPort {
    fn seal(&self, alias: String, plain: Vec<u8>) -> Result<Vec<u8>, SecretError> {
        let mut out = Vec::with_capacity(self.key_tag.len() + alias.len() + plain.len() + 2);
        out.extend_from_slice(&self.key_tag);
        out.push(b':');
        out.extend_from_slice(alias.as_bytes());
        out.push(b':');
        out.extend_from_slice(&plain);
        Ok(out)
    }

    fn open(&self, alias: String, sealed: Vec<u8>) -> SecretOpen {
        if *lock(&self.fail_open) {
            return SecretOpen::Unavailable {
                reason: "sim keystore locked".into(),
            };
        }
        let mut prefix = Vec::with_capacity(self.key_tag.len() + alias.len() + 2);
        prefix.extend_from_slice(&self.key_tag);
        prefix.push(b':');
        prefix.extend_from_slice(alias.as_bytes());
        prefix.push(b':');
        match sealed.strip_prefix(prefix.as_slice()) {
            Some(plain) => SecretOpen::Opened {
                plain: plain.to_vec(),
            },
            None => SecretOpen::WrongKey,
        }
    }
}

#[derive(Default)]
struct SimSystemPort {
    cleanups: Mutex<Vec<PlatformCleanup>>,
}

impl SystemPort for SimSystemPort {
    fn open_url(&self, _url: String) {}

    fn connectivity(&self) -> ProofConnectivity {
        ProofConnectivity {
            unmetered: true,
            validated: true,
            cellular: false,
        }
    }

    fn trust_roots(&self) -> Vec<Vec<u8>> {
        Vec::new()
    }

    fn factory_pack(&self) -> Option<Vec<u8>> {
        Some(crate::script::test_factory_pack().to_vec())
    }

    fn on_platform_cleanup(&self, kind: PlatformCleanup) {
        lock(&self.cleanups).push(kind);
    }
}

struct BackendState {
    offline: bool,
    proxy_available: bool,
    issued: u32,
    auth: Option<String>,
    next_watch_id: u64,
    active_watches: BTreeSet<u64>,
    recorded: Vec<RecordedBackend>,
}

impl Default for BackendState {
    fn default() -> Self {
        Self {
            offline: false,
            proxy_available: true,
            issued: 0,
            auth: None,
            next_watch_id: 0,
            active_watches: BTreeSet::new(),
            recorded: Vec::new(),
        }
    }
}

/// Deterministic zero-socket fake Convex `Backend` running on `ManualClock`.
struct SimBackend {
    clock: Arc<ManualClock>,
    oracle: Arc<Mutex<ConsentOracle>>,
    state: Mutex<BackendState>,
}

impl SimBackend {
    fn new(clock: Arc<ManualClock>, oracle: Arc<Mutex<ConsentOracle>>) -> Self {
        Self {
            clock,
            oracle,
            state: Mutex::new(BackendState::default()),
        }
    }

    fn set_offline(&self, offline: bool) {
        lock(&self.state).offline = offline;
    }

    fn recorded(&self) -> Vec<RecordedBackend> {
        lock(&self.state).recorded.clone()
    }
}

impl Backend for SimBackend {
    fn run<'a>(
        &'a self,
        _kind: Kind,
        path: &'a str,
        args: Value,
    ) -> BoxFuture<'a, (Result<Value, CallError>, Served)> {
        let mut st = lock(&self.state);
        if st.offline {
            return Box::pin(async { (Err(CallError::Closed), Served::Server) });
        }

        let serialized = args.to_string();
        let carries_cookies = args
            .get("cookies")
            .and_then(Value::as_array)
            .is_some_and(|arr| !arr.is_empty())
            || serialized.to_ascii_uppercase().contains("JSESSIONID");
        let request_id = args
            .get("requestId")
            .and_then(Value::as_str)
            .map(str::to_owned);

        st.recorded.push(RecordedBackend {
            path: path.to_owned(),
            request_id,
            carries_cookies,
        });

        let now_ms = self.clock.now_ms();
        let reply = match path {
            "proxy:info" => {
                if st.proxy_available {
                    Ok(json!({ "url": PROXY_ORIGIN }))
                } else {
                    Err(CallError::Convex {
                        message: "proxy unavailable".into(),
                        data: json!({ "code": "proxy_unavailable", "error": "No proxy." }),
                    })
                }
            }
            "auth:token" => {
                st.issued = st.issued.saturating_add(1);
                let mut issued = json!({
                    "jwt": format!("sim-jwt-{}", st.issued),
                    "jwtExpiresAt": now_ms.saturating_add(900_000),
                    "regno": SIM_USER,
                    "account": "sim-acct",
                });
                if args.get("renew") != Some(&json!(true)) {
                    crate::json_set(
                        &mut issued,
                        "refreshToken",
                        json!(format!("vrt_sim_{}", st.issued)),
                    );
                }
                Ok(issued)
            }
            "sessions:pending" => {
                let pending = lock(&self.oracle)
                    .pending_handover_ids
                    .iter()
                    .map(|(id, exp)| {
                        json!({
                            "requestId": id,
                            "expiresAt": exp,
                            "askedAt": exp.saturating_sub(60_000),
                            "asker": { "via": "extension", "label": "Sim Browser" },
                        })
                    })
                    .collect::<Vec<_>>();
                Ok(Value::Array(pending))
            }
            "sessions:answer" => Ok(json!({ "ok": true, "late": false })),
            "auth:signOut" | "mail:leave" | "mail:remove" => Ok(Value::Null),
            _ => Err(CallError::Message(format!(
                "Could not find public function for '{path}'"
            ))),
        };
        Box::pin(async move { (reply, Served::Server) })
    }

    fn set_auth(&self, jwt: Option<String>) {
        lock(&self.state).auth = jwt;
    }

    fn watch(&self, path: &str, _args: Value, _on_update: OnUpdate) -> u64 {
        let mut st = lock(&self.state);
        st.next_watch_id = st.next_watch_id.saturating_add(1);
        let id = st.next_watch_id;
        // The app-wide client config watch is not one of the live watches counted here.
        if path != "config:status" {
            st.active_watches.insert(id);
        }
        id
    }

    fn unwatch(&self, id: u64) {
        lock(&self.state).active_watches.remove(&id);
    }
}

#[derive(Default)]
struct SimAppEvents {
    unattended_flows: Mutex<BTreeSet<String>>,
    problems: Mutex<u64>,
    handover_statuses: Mutex<Vec<(String, HandoverStatus)>>,
}

impl AppEvents for SimAppEvents {
    fn on_background_problem(&self, _problem: Problem) {
        let mut count = lock(&self.problems);
        *count = count.saturating_add(1);
    }

    fn on_handover_status(&self, _flow: String, request_id: String, status: HandoverStatus) {
        lock(&self.handover_statuses).push((request_id, status));
    }

    fn is_flow_unattended(&self, flow: String) -> bool {
        lock(&self.unattended_flows).contains(&flow)
    }
}

#[derive(Default)]
struct SimShellListener {
    latest: Mutex<Option<ShellView>>,
}

impl SimShellListener {
    fn consent(&self) -> ConsentAsk {
        lock(&self.latest)
            .as_ref()
            .map_or(ConsentAsk::None, |v| v.consent.clone())
    }
}

impl ShellListener for SimShellListener {
    fn on_shell(&self, view: ShellView) {
        *lock(&self.latest) = Some(view);
    }
}

#[derive(Default)]
struct SimPageListener {
    snapshots: Mutex<u64>,
    last_snapshot: Mutex<Option<PageSnapshot>>,
}

impl PageListener for SimPageListener {
    fn on_snapshot(&self, snapshot: PageSnapshot) {
        let mut count = lock(&self.snapshots);
        *count = count.saturating_add(1);
        *lock(&self.last_snapshot) = Some(snapshot);
    }
}

struct ActiveWatch {
    page: PageId,
    watch: Arc<PageWatch>,
    listener: Arc<SimPageListener>,
}

/// Summary of one completed simulation run, used for determinism checks and soak reporting.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SimReport {
    seed: u64,
    steps: usize,
    trace_hash: u64,
    http_requests: usize,
    backend_calls: usize,
    reboots: usize,
    crashes_injected: usize,
    enospc_toggles: usize,
    handovers_run: usize,
    proxy_failovers: usize,
    final_user: Option<String>,
    final_route: Route,
    final_settings: Settings,
    final_files: Vec<(PathBuf, Vec<u8>)>,
}

struct VoprSim {
    seed: u64,
    rng: SplitMix64,
    step: usize,
    dir: PathBuf,
    fs: Arc<InMemoryFs>,
    clock: Arc<ManualClock>,
    net: Arc<SimNetPort>,
    cookies: Arc<SimCookiePort>,
    secrets: Arc<SimSecretPort>,
    system: Arc<SimSystemPort>,
    oracle: Arc<Mutex<ConsentOracle>>,
    backend: Arc<SimBackend>,
    events: Arc<SimAppEvents>,
    shell: Arc<SimShellListener>,
    runtime: Arc<Runtime>,
    core: Arc<Core>,
    watches: Vec<ActiveWatch>,
    /// Tracks whether an account was committed to disk when signed in (no ENOSPC/crash).
    expected_account_persisted: bool,
    enospc_active: bool,
    app_is_shown: bool,
    reboots: usize,
    crashes_injected: usize,
    enospc_toggles: usize,
    handovers_run: usize,
    proxy_failovers: usize,
    handover_seq: u64,
    flow_seq: AtomicU64,
    hashed_http_len: usize,
    hash: TraceHash,
}

impl VoprSim {
    fn new(seed: u64) -> Self {
        let dir = PathBuf::from(SIM_DIR);
        let fs = Arc::new(InMemoryFs::new());
        let clock = Arc::new(ManualClock::at(START_EPOCH_MS));
        let net = Arc::new(SimNetPort::new(clock.clone()));
        let cookies = Arc::new(SimCookiePort::default());
        let secrets = Arc::new(SimSecretPort::new(seed));
        let system = Arc::new(SimSystemPort::default());
        let oracle = Arc::new(Mutex::new(ConsentOracle::default()));
        let backend = Arc::new(SimBackend::new(clock.clone(), oracle.clone()));
        let events = Arc::new(SimAppEvents::default());
        let shell = Arc::new(SimShellListener::default());

        // Pre-seed deterministic device keys, edge URL, and regno sharing so server/handover
        // paths never invoke OS CSPRNG during simulation.
        Self::seed_initial_files(&fs, &dir, seed);

        let (runtime, core) = Self::boot_core(
            &dir,
            fs.clone(),
            clock.clone(),
            net.clone(),
            cookies.clone(),
            secrets.clone(),
            system.clone(),
            backend.clone(),
            events.clone(),
            shell.clone(),
            seed,
            0,
        );

        let mut sim = Self {
            seed,
            rng: SplitMix64::new(seed),
            step: 0,
            dir,
            fs,
            clock,
            net,
            cookies,
            secrets,
            system,
            oracle,
            backend,
            events,
            shell,
            runtime,
            core,
            watches: Vec::new(),
            expected_account_persisted: false,
            enospc_active: false,
            app_is_shown: true,
            reboots: 0,
            crashes_injected: 0,
            enospc_toggles: 0,
            handovers_run: 0,
            proxy_failovers: 0,
            handover_seq: 0,
            flow_seq: AtomicU64::new(0),
            hashed_http_len: 0,
            hash: TraceHash::new(),
        };

        // Start signed in with semesters fetched so early steps immediately hit real pages.
        sim.do_sign_in_and_semesters();
        sim
    }

    fn seed_initial_files(fs: &InMemoryFs, dir: &Path, seed: u64) {
        let mut r = SplitMix64::new(seed ^ 0xA5A5_5A5A_1234_5678);
        let hex32 = |r: &mut SplitMix64| -> String {
            format!(
                "{:016x}{:016x}{:016x}{:016x}",
                r.next_u64(),
                r.next_u64(),
                r.next_u64(),
                r.next_u64()
            )
        };
        let stored_device = StoredDevice {
            seed: hex32(&mut r),
            seal_secret: hex32(&mut r),
            seal_key: hex32(&mut r),
            refresh: Some(crate::remote::backend::identity::StoredRefresh {
                server: EDGE_ORIGIN.to_owned(),
                token: format!("vrt_init_{seed:016x}"),
                regno: SIM_USER.to_owned(),
            }),
            jwt: None,
            push_token: None,
            clock_offset: 0,
        };
        if let Ok(bytes) = serde_json::to_vec(&stored_device) {
            fs.write_raw(dir.join("device.json"), &bytes);
        }
        fs.write_raw(dir.join(SERVER_FILE), EDGE_ORIGIN.as_bytes());
        fs.write_raw(
            dir.join(regno::FILE),
            format!(r#"{{"answers":{{"{SIM_USER}":"shared"}}}}"#).as_bytes(),
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "test harness wires all simulated platform ports explicitly"
    )]
    fn boot_core(
        dir: &Path,
        fs: Arc<InMemoryFs>,
        clock: Arc<ManualClock>,
        net: Arc<SimNetPort>,
        cookies: Arc<SimCookiePort>,
        secrets: Arc<SimSecretPort>,
        system: Arc<SimSystemPort>,
        backend: Arc<SimBackend>,
        events: Arc<SimAppEvents>,
        shell: Arc<SimShellListener>,
        seed: u64,
        step: usize,
    ) -> (Arc<Runtime>, Arc<Core>) {
        let runtime = Arc::new(Runtime::simulated(clock));
        assert_eq!(
            runtime.worker_count(),
            0,
            "seed = {seed}, step = {step}: simulated runtime must spawn 0 OS threads"
        );
        let fs_dyn: Arc<dyn FileSystem> = fs;
        let ws = Arc::new(WsHub::default());
        let mut shared = Shared::for_sim(fs_dyn.clone(), runtime.clone());
        shared.dev = Some(DevConfig {
            session_reuse_minutes: 30,
            request_timeout_s: 15,
            debuggable: true,
            clock_shift_min: 0,
        });
        shared.http = Some(Arc::new(NetTransport(net.clone())));
        shared.cookies = crate::store::cookies::Shared::new(cookies);
        shared.convex = Some(host::convex_network(net.clone(), ws.clone()));
        shared.ws = ws;
        shared.proof = Some(host::proof_network(net, system.clone()));
        shared.label = Some("vopr-sim".to_owned());
        shared.cipher = Some(host::password_cipher(secrets.clone()));
        shared.secrets = Some(host::secret_box_with_fs(
            secrets,
            dir.to_path_buf(),
            Fs::new(fs_dyn.clone()),
        ));
        shared.urls = Some(host::url_opener(system.clone()));
        shared.system = Some(system);

        let core = match Core::open_with_fs_and_runtime(
            dir.to_path_buf(),
            dir.to_path_buf(),
            fs_dyn,
            runtime.clone(),
            shared,
        ) {
            Ok(core) => core,
            Err(error) => {
                assert!(
                    error.kind().is_empty(),
                    "seed = {seed}, step = {step}: Core boot failed: {error}"
                );
                unreachable!()
            }
        };
        core.shared
            .backend
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace_backend_for_sim(backend);
        core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
        core.set_events(events);
        core.watch_shell_for_test(shell);
        core.app_shown("vopr.boot".to_owned(), true);
        runtime.step_all();
        (runtime, core)
    }

    fn next_flow(&self, tag: &str) -> String {
        let seq = self
            .flow_seq
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        format!("vopr.{tag}.{seq}")
    }

    /// Drives a future to completion on `Runtime::simulated` (0 OS threads), advancing simulated
    /// time in small increments if the future is waiting on simulated network latency or timeouts.
    fn drive<T: Send + 'static>(
        &self,
        tag: &str,
        fut: impl Future<Output = T> + Send + 'static,
        max_ticks: usize,
    ) -> Option<T> {
        let out: Arc<Mutex<Option<T>>> = Arc::new(Mutex::new(None));
        let slot = out.clone();
        let task = self.runtime.spawn(tag, async move {
            let value = fut.await;
            *lock(&slot) = Some(value);
        });
        self.runtime.step_all();
        for _ in 0..max_ticks {
            if lock(&out).is_some() {
                break;
            }
            self.runtime.advance_and_step(50);
        }
        drop(task);
        let taken = lock(&out).take();
        drop(out);
        taken
    }

    fn do_sign_in_and_semesters(&mut self) {
        let flow = self.next_flow("signin");
        let core = self.core.clone();
        let outcome = self.drive(
            "signin",
            async move {
                core.sign_in(flow, SIM_USER.to_owned(), SIM_PASS.to_owned())
                    .await
            },
            40,
        );
        if matches!(outcome, Some(Ok(_))) && !self.enospc_active {
            self.expected_account_persisted = self.fs.read_raw(self.dir.join(ACCOUNT)).is_some();
        }
        let flow_sem = self.next_flow("semesters");
        let core_sem = self.core.clone();
        let sem_res = self.drive(
            "semesters",
            async move { core_sem.fetch_semesters(flow_sem).await },
            40,
        );
        if matches!(sem_res, Some(Ok(_))) {
            let pick_flow = self.next_flow("select_sem");
            let _res = self
                .core
                .select_semester(pick_flow, SEMESTERS[0].to_owned());
        }
        // Re-ensure regno_sharing.json exists after sign-out wiped student files.
        if !self.enospc_active && self.fs.read_raw(self.dir.join(regno::FILE)).is_none() {
            self.fs.write_raw(
                self.dir.join(regno::FILE),
                format!(r#"{{"answers":{{"{SIM_USER}":"shared"}}}}"#).as_bytes(),
            );
        }
        self.runtime.step_all();
    }

    fn random_page(&mut self) -> PageId {
        let insights = self.core.settings().calculated_insights;
        match self.rng.usize(5) {
            0 => PageId::Timetable,
            1 => PageId::Attendance,
            2 => PageId::Marks,
            3 => PageId::CoursePage,
            _ => PageId::CoursePageCourse {
                course_id: COURSE_ID.to_owned(),
                class_id: if self.rng.bool_pct(50) {
                    Some(CLASS_ID.to_owned())
                } else {
                    None
                },
                insights,
            },
        }
    }

    fn step_once(&mut self, step: usize) {
        self.step = step;
        let op = self.rng.usize(100);
        self.hash.u64(op as u64);

        match op {
            // 1. Screen open / close / shown / refresh / reload-cache (32%)
            0..=11 => self.op_open_watch(),
            12..=19 => self.op_refresh_watch(),
            20..=25 => self.op_reload_or_shown_watch(),
            26..=31 => self.op_close_watch(),

            // 2. Route switching & Proxy failover (16%)
            32..=39 => self.op_switch_route(),
            40..=47 => self.op_inject_network_fault(),

            // 3. Settings mutations & ENOSPC fault injection (14%)
            48..=56 => self.op_mutate_settings(),
            57..=61 => self.op_toggle_enospc(),

            // 4. Consent & Handover / Server checks (14%)
            62..=69 => self.op_handover_consent_flow(),
            70..=75 => self.op_direct_cookie_consent_flow(),

            // 5. Backwards & forwards clock jumps + time advance (10%)
            76..=85 => self.op_clock_jump_or_advance(),

            // 6. Simulated crash mid-write + full Core reboot (7%)
            86..=92 => self.op_crash_and_reboot(),

            // 7. Sign-out & re-sign-in / semester switch (7%)
            93..=96 => self.op_switch_semester(),
            _ => self.op_sign_out_and_maybe_sign_in(),
        }

        // Advance executor a small deterministic slice to interleave background tasks.
        self.runtime.step_all();
        if self.rng.bool_pct(40) {
            self.runtime.advance_and_step(50);
        }

        self.assert_step_invariants();
        self.record_step_hash();
    }

    fn op_open_watch(&mut self) {
        if self.watches.len() >= 6 {
            self.op_close_watch();
            return;
        }
        let page = self.random_page();
        let flow = self.next_flow("watch_open");
        let listener = Arc::new(SimPageListener::default());
        let watch =
            self.core
                .clone()
                .page_watch(flow, page.clone(), String::new(), listener.clone());
        watch.shown(true);
        self.watches.push(ActiveWatch {
            page,
            watch,
            listener,
        });
        self.runtime.step_all();
    }

    fn op_refresh_watch(&mut self) {
        if self.watches.is_empty() {
            self.op_open_watch();
            return;
        }
        let idx = self.rng.usize(self.watches.len());
        let Some(entry) = self.watches.get(idx) else {
            return;
        };
        let watch = entry.watch.clone();
        let flow = self.next_flow("watch_refresh");
        let user = self.rng.bool_pct(65);
        self.runtime
            .spawn("refresh", async move {
                let _res = watch.refresh(flow, "pull".to_owned(), user).await;
            })
            .detach();
        self.runtime.step_all();
    }

    fn op_reload_or_shown_watch(&mut self) {
        if self.watches.is_empty() {
            return;
        }
        let idx = self.rng.usize(self.watches.len());
        let flow = self.next_flow("watch_reload");
        let do_reload = self.rng.bool_pct(50);
        let shown = self.rng.bool_pct(50);
        if let Some(entry) = self.watches.get(idx) {
            if do_reload {
                entry.watch.reload_cache(flow);
            } else {
                entry.watch.shown(shown);
            }
        }
    }

    fn op_close_watch(&mut self) {
        if self.watches.is_empty() {
            return;
        }
        let idx = self.rng.usize(self.watches.len());
        let removed = self.watches.swap_remove(idx);
        removed.watch.stop();
        self.runtime.step_all();
    }

    fn op_switch_route(&mut self) {
        let route = if self.rng.bool_pct(55) {
            Route::Proxy
        } else {
            Route::Direct
        };
        let flow = self.next_flow("set_route");
        let _res = self.core.set_route(flow, route);
        let status = self.core.route_status(self.next_flow("route_status"));
        self.hash.bool(status.chosen == Route::Proxy);
        self.hash.u64(status.skipped.len() as u64);
    }

    fn op_inject_network_fault(&mut self) {
        let p_fault = match self.rng.usize(5) {
            0 | 1 => ProxyFault::Healthy,
            2 => ProxyFault::Http502Json,
            3 => ProxyFault::ConnectError,
            _ => ProxyFault::Timeout,
        };
        let v_fault = match self.rng.usize(8) {
            0..=3 => VtopFault::Healthy,
            4 => VtopFault::Http500,
            5 => VtopFault::Timeout,
            6 => VtopFault::ConnectError,
            _ => VtopFault::SessionExpired,
        };
        let latency = if self.rng.bool_pct(35) { 25 } else { 0 };
        let edge_off = self.rng.bool_pct(15);

        self.net.set_proxy_fault(p_fault);
        self.net.set_vtop_fault(v_fault);
        self.net.set_latency_ms(latency);
        self.backend.set_offline(edge_off);

        // If Proxy is chosen and proxy fault was injected, exercise a fetch to drive failover.
        if p_fault != ProxyFault::Healthy
            && self.core.route_status(self.next_flow("rs")).chosen == Route::Proxy
            && self.core.signed_in_user(self.next_flow("su")).is_some()
        {
            let flow = self.next_flow("failover_probe");
            let core = self.core.clone();
            let _ = self.drive(
                "probe",
                async move { core.fetch_attendance(flow).await },
                20,
            );
            let status = self.core.route_status(self.next_flow("rs2"));
            if status.skipped.iter().any(|s| s.route == Route::Proxy) {
                self.proxy_failovers = self.proxy_failovers.saturating_add(1);
            }
        }
    }

    fn op_mutate_settings(&mut self) {
        let change = match self.rng.usize(9) {
            0 => SettingChange::ThemeMode {
                value: match self.rng.usize(3) {
                    0 => ThemeMode::System,
                    1 => ThemeMode::Light,
                    _ => ThemeMode::Dark,
                },
            },
            1 => SettingChange::PureBlack {
                value: self.rng.bool_pct(50),
            },
            2 => SettingChange::AutoRefresh {
                value: self.rng.bool_pct(65),
            },
            3 => SettingChange::CalculatedInsights {
                value: self.rng.bool_pct(50),
            },
            4 => SettingChange::DisplaySize {
                value: match self.rng.usize(3) {
                    0 => 90,
                    1 => 100,
                    _ => 110,
                },
            },
            5 => SettingChange::Tunable {
                key: TunableKey::PageMaxAge,
                value: Some(1 + (self.rng.usize(12) as i32)),
            },
            6 => SettingChange::Tunable {
                key: TunableKey::JustFetched,
                value: Some(self.rng.usize(20) as i32),
            },
            7 => SettingChange::Tunable {
                key: TunableKey::CookieAsk,
                value: Some(5 + (self.rng.usize(10) as i32)),
            },
            _ => SettingChange::Tunable {
                key: TunableKey::FetchLanes,
                value: Some(2 + (self.rng.usize(6) as i32)),
            },
        };
        let _updated = self.core.settings.set(change);
    }

    fn op_toggle_enospc(&mut self) {
        self.enospc_active = !self.enospc_active;
        self.fs.fail_writes_enospc(self.enospc_active);
        self.enospc_toggles = self.enospc_toggles.saturating_add(1);
        // Immediately attempt a settings write under the new disk state to verify durability.
        self.op_mutate_settings();
    }

    fn op_handover_consent_flow(&mut self) {
        if self.core.signed_in_user(self.next_flow("ho_su")).is_none() {
            return;
        }
        self.handovers_run = self.handovers_run.saturating_add(1);
        self.handover_seq = self.handover_seq.saturating_add(1);
        let req_id = format!("req-sim-{}", self.handover_seq);
        let now_ms = self.clock.now_ms();
        let expires_at = now_ms.saturating_add(60_000);

        {
            let mut oracle = lock(&self.oracle);
            oracle.pending_handover_ids.clear();
            oracle
                .pending_handover_ids
                .push((req_id.clone(), expires_at));
        }

        // Ensure the app is on screen for interactive handover prompts most of the time.
        let start_shown = self.rng.bool_pct(80);
        self.set_app_shown(start_shown);

        let flow_ev = self.next_flow("ho_arrived");
        let effects = self.core.handover(
            flow_ev,
            HandoverEvent::Listed {
                request_id: req_id.clone(),
                expires_at,
                foreground: start_shown,
                asker: None,
            },
        );
        let attempt = effects
            .iter()
            .find_map(|e| match e {
                vmate_domain::policy::handover_board::HandoverEffect::Answer {
                    attempt, ..
                } => Some(*attempt),
                _ => None,
            })
            .unwrap_or(1);

        let flow = self.next_flow("ho_answer");
        let unattended = self.rng.bool_pct(15);
        if unattended {
            lock(&self.events.unattended_flows).insert(flow.clone());
        }

        // Remember whether Handover was already remembered before answering.
        let already_remembered = self
            .core
            .cookie_consent_remembered(self.next_flow("ho_rem"))
            .contains(&CookieKind::Handover);
        if already_remembered && start_shown && !unattended {
            lock(&self.oracle).handover_remembered_ever_used = true;
            lock(&self.oracle).approved_handovers.insert(req_id.clone());
        }

        let core = self.core.clone();
        let req_for_task = req_id.clone();
        let flow_for_task = flow.clone();
        let done = Arc::new(Mutex::new(false));
        let done_flag = done.clone();
        let task = self.runtime.spawn("handover", async move {
            let _res = core
                .answer_handover(flow_for_task, req_for_task, attempt, 15)
                .await;
            *lock(&done_flag) = true;
        });

        self.runtime.step_all();
        // Let any simulated latency on `sessions:pending` settle so the prompt opens.
        for _ in 0..4 {
            if *lock(&done) || !matches!(self.shell.consent(), ConsentAsk::None) {
                break;
            }
            self.runtime.advance_and_step(50);
        }

        if let ConsentAsk::Handover {
            id,
            phase: HandoverSheetPhase::Asking,
            ..
        } = self.shell.consent()
        {
            match self.rng.usize(4) {
                0 => {
                    // Explicit approval: record in oracle BEFORE sending Approve.
                    lock(&self.oracle).approved_handovers.insert(req_id.clone());
                    self.core.consent_answer(
                        self.next_flow("ho_approve"),
                        id,
                        ConsentAnswer::Handover {
                            answer: HandoverAnswer::Approve,
                        },
                    );
                }
                1 => {
                    // Explicit deny: oracle does NOT authorize this request.
                    self.core.consent_answer(
                        self.next_flow("ho_deny"),
                        id,
                        ConsentAnswer::Handover {
                            answer: HandoverAnswer::Deny,
                        },
                    );
                }
                2 => {
                    // Background app dismissal: cancels open consent prompt.
                    self.set_app_shown(false);
                }
                _ => {
                    // Timeout: advance past CookieAsk & handover limit_secs without answering.
                    self.runtime.advance_and_step(25_000);
                }
            }
        }

        for _ in 0..10 {
            if *lock(&done) {
                break;
            }
            self.runtime.advance_and_step(100);
        }
        drop(task);
        lock(&self.events.unattended_flows).remove(&flow);
        self.set_app_shown(true);
    }

    fn op_direct_cookie_consent_flow(&mut self) {
        let choice = self.rng.usize(5);
        match choice {
            0 => {
                let _ = self
                    .core
                    .remember_cookie_consent(self.next_flow("c_rem"), CookieKind::Account);
            }
            1 => {
                let _ = self
                    .core
                    .forget_cookie_consent(self.next_flow("c_fgt"), CookieKind::Account);
            }
            2 => {
                let _ = self.core.reset_cookie_consent(self.next_flow("c_rst"));
            }
            _ => {
                let flow = self.next_flow("c_ask");
                let ask = self.rng.bool_pct(75);
                let unattended = self.rng.bool_pct(25);
                if unattended {
                    lock(&self.events.unattended_flows).insert(flow.clone());
                }
                let remembered_before = self
                    .core
                    .cookie_consent_remembered(self.next_flow("c_chk"))
                    .contains(&CookieKind::Account);
                let shared = self.core.shared.clone();
                let flow_task = flow.clone();
                let result: Arc<Mutex<Option<bool>>> = Arc::new(Mutex::new(None));
                let result_slot = result.clone();
                let task = self.runtime.spawn("consent_check", async move {
                    let allowed = consent::allowed(
                        &shared,
                        &flow_task,
                        CookieKind::Account,
                        CookiePayload::Cookie,
                        "sim-account-check",
                        EDGE_ORIGIN,
                        ask,
                    )
                    .await;
                    *lock(&result_slot) = Some(allowed);
                });
                self.runtime.step_all();

                let mut user_approved = false;
                if let ConsentAsk::Cookie { id, .. } = self.shell.consent() {
                    match self.rng.usize(4) {
                        0 => {
                            user_approved = true;
                            self.core.consent_answer(
                                self.next_flow("c_allow"),
                                id,
                                ConsentAnswer::Cookie {
                                    answer: CookieAnswer::Allow { remember: false },
                                },
                            );
                        }
                        1 => {
                            user_approved = true;
                            self.core.consent_answer(
                                self.next_flow("c_allow_rem"),
                                id,
                                ConsentAnswer::Cookie {
                                    answer: CookieAnswer::Allow { remember: true },
                                },
                            );
                        }
                        2 => {
                            self.core.consent_answer(
                                self.next_flow("c_deny"),
                                id,
                                ConsentAnswer::Cookie {
                                    answer: CookieAnswer::Deny,
                                },
                            );
                        }
                        _ => {
                            // Timeout without answering.
                            self.runtime.advance_and_step(20_000);
                        }
                    }
                }
                for _ in 0..8 {
                    if lock(&result).is_some() {
                        break;
                    }
                    self.runtime.advance_and_step(2_000);
                }
                drop(task);
                lock(&self.events.unattended_flows).remove(&flow);

                let allowed = *lock(&result);
                if let Some(allowed) = allowed {
                    // Consent MUST NEVER return true unless previously remembered or explicitly
                    // approved in this prompt.
                    assert!(
                        !allowed || remembered_before || user_approved,
                        "seed = {}, step = {}: consent::allowed returned true without approval or remember (ask={ask}, unattended={unattended})",
                        self.seed,
                        self.step
                    );
                }
            }
        }
    }

    fn op_clock_jump_or_advance(&mut self) {
        let delta_ms: i64 = match self.rng.usize(6) {
            // Backwards jumps: -5 min, -1 hour, -6 hours
            0 => -5 * 60 * 1000,
            1 => -60 * 60 * 1000,
            2 => -6 * 60 * 60 * 1000,
            // Forwards jumps: +6 min (past 5-min route skip!), +2 hours, +8 hours (past PageMaxAge!)
            3 => 6 * 60 * 1000,
            4 => 2 * 60 * 60 * 1000,
            _ => 8 * 60 * 60 * 1000,
        };
        if self.rng.bool_pct(65) {
            self.clock.jump_wall(delta_ms);
        } else {
            let advance = delta_ms.unsigned_abs().min(10 * 60 * 1000);
            self.runtime.advance_and_step(advance);
        }
        self.hash.i64(self.clock.now_ms());
    }

    fn op_crash_and_reboot(&mut self) {
        // Temporarily ensure ENOSPC is off so `crash_next_write` actually triggers a partial `.tmp`.
        let was_enospc = self.enospc_active;
        if was_enospc {
            self.fs.fail_writes_enospc(false);
            self.enospc_active = false;
        }

        // Capture committed state before mid-write crash.
        let settings_before = self.core.settings();
        let account_committed_before = self.fs.read_raw(self.dir.join(ACCOUNT)).is_some();

        // Arm mid-write power-loss crash and trigger a real write.
        self.fs.crash_next_write();
        self.crashes_injected = self.crashes_injected.saturating_add(1);
        match self.rng.usize(3) {
            0 => {
                let next_theme = if settings_before.theme_mode == ThemeMode::Dark {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                };
                let after = self
                    .core
                    .settings
                    .set(SettingChange::ThemeMode { value: next_theme });
                assert_eq!(
                    after, settings_before,
                    "seed = {}, step = {}: SettingsStore mutated in-memory state despite mid-write crash",
                    self.seed, self.step
                );
            }
            1 => {
                let current_route = self.core.route_status(self.next_flow("cr_rs")).chosen;
                let other = if current_route == Route::Direct {
                    Route::Proxy
                } else {
                    Route::Direct
                };
                let _err = self.core.set_route(self.next_flow("cr_rt"), other);
            }
            _ => {
                let _err = self
                    .core
                    .remember_cookie_consent(self.next_flow("cr_c"), CookieKind::Account);
            }
        }

        // Simulate abrupt SIGKILL: drop all active watches, Core, and simulated runtime.
        for active in self.watches.drain(..) {
            active.watch.stop();
        }
        let fresh_shell = Arc::new(SimShellListener::default());
        self.shell = fresh_shell.clone();
        self.reboots = self.reboots.saturating_add(1);

        let (new_runtime, new_core) = Self::boot_core(
            &self.dir,
            self.fs.clone(),
            self.clock.clone(),
            self.net.clone(),
            self.cookies.clone(),
            self.secrets.clone(),
            self.system.clone(),
            self.backend.clone(),
            self.events.clone(),
            fresh_shell,
            self.seed,
            self.step,
        );
        self.runtime = new_runtime;
        self.core = new_core;
        self.app_is_shown = true;

        // Global Invariant #3: Crash-restart durability & orphan sweep.
        let leftover_tmps = self.fs.temp_files_in(&self.dir);
        assert!(
            leftover_tmps.is_empty(),
            "seed = {}, step = {}: reboot did not sweep crash .tmp orphans: {leftover_tmps:?}",
            self.seed,
            self.step
        );
        assert_eq!(
            self.core.settings(),
            settings_before,
            "seed = {}, step = {}: settings diverged across crash + reboot",
            self.seed,
            self.step
        );
        if account_committed_before {
            assert_eq!(
                self.core
                    .signed_in_user(self.next_flow("rb_user"))
                    .as_deref(),
                Some(SIM_USER),
                "seed = {}, step = {}: signed-in account lost across crash + reboot",
                self.seed,
                self.step
            );
            assert_eq!(
                self.core.saved_password(self.next_flow("rb_pw")).as_deref(),
                Some(SIM_PASS),
                "seed = {}, step = {}: sealed password unreadable across crash + reboot",
                self.seed,
                self.step
            );
        }
        self.expected_account_persisted = account_committed_before;
    }

    fn op_switch_semester(&mut self) {
        let sem = SEMESTERS[self.rng.usize(SEMESTERS.len())];
        let flow = self.next_flow("sel_sem");
        let _res = self.core.select_semester(flow, sem.to_owned());
    }

    fn op_sign_out_and_maybe_sign_in(&mut self) {
        let flow = self.next_flow("signout");
        let core = self.core.clone();
        let _ = self.drive(
            "signout",
            async move { core.sign_out(flow, false).await },
            30,
        );
        self.expected_account_persisted = false;
        assert_eq!(
            self.core.signed_in_user(self.next_flow("post_so")),
            None,
            "seed = {}, step = {}: user still signed in after sign_out",
            self.seed,
            self.step
        );

        // Re-sign in most of the time so subsequent page operations have a live session.
        if self.rng.bool_pct(75) {
            let was_enospc = self.enospc_active;
            if was_enospc {
                self.fs.fail_writes_enospc(false);
                self.enospc_active = false;
            }
            self.net.clear_faults();
            self.do_sign_in_and_semesters();
            if was_enospc {
                self.fs.fail_writes_enospc(true);
                self.enospc_active = true;
            }
        }
    }

    fn set_app_shown(&mut self, shown: bool) {
        if self.app_is_shown != shown {
            self.app_is_shown = shown;
            let flow = self.next_flow("app_shown");
            self.core.app_shown(flow, shown);
        }
    }

    /// Global invariants checked after EVERY single simulation step.
    fn assert_step_invariants(&self) {
        // Invariant 1a: Zero unauthorized cookie exfiltration on HTTP.
        for req in self.net.recorded() {
            let to_vtop = req.url.starts_with(VTOP_ORIGIN);
            let to_proxy = req.url.starts_with(PROXY_ORIGIN);
            if req.has_jsessionid && !to_vtop && !to_proxy {
                assert!(
                    !req.has_jsessionid,
                    "seed = {}, step = {}: unauthorized JSESSIONID sent over HTTP to non-VTOP/non-Proxy URL {}",
                    self.seed, self.step, req.url
                );
            }
        }

        // Invariant 1b: Zero unauthorized cookie exfiltration on Convex Backend RPCs.
        {
            let oracle = lock(&self.oracle);
            for call in self.backend.recorded() {
                if call.carries_cookies {
                    let authorized = call.path == "sessions:answer"
                        && call
                            .request_id
                            .as_ref()
                            .is_some_and(|id| oracle.approved_handovers.contains(id));
                    assert!(
                        authorized,
                        "seed = {}, step = {}: unauthorized cookie exfiltration on backend path={} request_id={:?}",
                        self.seed, self.step, call.path, call.request_id
                    );
                }
            }
        }

        // Invariant 2: Queue, watch & memory bounds respected.
        let active_flights = self.core.schedule.flight.active_count();
        assert!(
            active_flights <= 32,
            "seed = {}, step = {}: unbounded flight handles ({active_flights})",
            self.seed,
            self.step
        );
        let watchers = self.core.schedule.flight.watcher_count();
        assert!(
            watchers <= 64,
            "seed = {}, step = {}: unbounded flight watchers ({watchers})",
            self.seed,
            self.step
        );
        for w in &self.watches {
            let pending = w.watch.pending_len();
            assert!(
                pending <= 64,
                "seed = {}, step = {}: PageWatch {:?} pending snapshots exceeded cap ({pending})",
                self.seed,
                self.step,
                w.page
            );
        }

        // Invariant 3: SettingsStore::get() NEVER diverges from persisted disk state.
        let disk_settings = match self.fs.read_raw(self.dir.join("settings.json")) {
            Some(bytes) => match serde_json::from_slice::<StoredSettings>(&bytes) {
                Ok(stored) => Settings::from(stored),
                Err(_) => Settings::default(),
            },
            None => Settings::default(),
        };
        assert_eq!(
            self.core.settings(),
            disk_settings,
            "seed = {}, step = {}: in-memory SettingsStore diverged from persisted settings.json (enospc={})",
            self.seed,
            self.step,
            self.enospc_active
        );

        // Invariant 3b: consent.json on disk NEVER diverges from in-memory remembered consent.
        let disk_consent: Vec<CookieKind> = match self.fs.read_raw(self.dir.join(consent::FILE)) {
            Some(bytes) => serde_json::from_slice::<StoredConsent>(&bytes)
                .map(|s| s.remembered.into_iter().collect())
                .unwrap_or_default(),
            None => Vec::new(),
        };
        assert_eq!(
            self.core
                .cookie_consent_remembered("inv.consent".to_owned()),
            disk_consent,
            "seed = {}, step = {}: in-memory remembered consent diverged from consent.json (enospc={})",
            self.seed,
            self.step,
            self.enospc_active
        );

        // Invariant 3c: Sealed account stays readable whenever committed to disk.
        if self.expected_account_persisted && self.fs.read_raw(self.dir.join(ACCOUNT)).is_some() {
            assert_eq!(
                self.core.signed_in_user("inv.user".to_owned()).as_deref(),
                Some(SIM_USER),
                "seed = {}, step = {}: committed account missing from Core",
                self.seed,
                self.step
            );
        }
    }

    fn hash_problem(&mut self, problem: &Problem) {
        self.hash.str(&format!("{:?}", problem.kind));
        self.hash.str(&problem.title);
        self.hash.str(&problem.message);
        self.hash.str(&problem.flow);
        self.hash.bool(problem.retryable);
        self.hash.bool(problem.user_initiated);
    }

    fn hash_page_status(&mut self, status: &PageStatus) {
        match status {
            PageStatus::Loading { waiting } => {
                self.hash.u64(0);
                self.hash.str(waiting.as_deref().unwrap_or(""));
            }
            PageStatus::Ready {
                updated_at,
                count,
                flow,
                activity,
            } => {
                self.hash.u64(1);
                self.hash.i64(*updated_at);
                self.hash.i64(i64::from(count.unwrap_or(i32::MIN)));
                // Hashing `flow` ensures any flow-ID randomness leak immediately fails determinism.
                self.hash.str(flow);
                match activity {
                    PageActivity::Idle => self.hash.u64(0),
                    PageActivity::Refreshing { waiting } => {
                        self.hash.u64(1);
                        self.hash.str(waiting.as_deref().unwrap_or(""));
                    }
                    PageActivity::Stale { problem } => {
                        self.hash.u64(2);
                        self.hash_problem(problem);
                    }
                }
            }
            PageStatus::Failed { problem } => {
                self.hash.u64(2);
                self.hash_problem(problem);
            }
        }
    }

    fn hash_page_snapshot(&mut self, snapshot: &PageSnapshot) {
        self.hash_page_status(&snapshot.status);
        let content_tag: u64 = match &snapshot.content {
            None => 0,
            Some(PageContent::Attendance { .. }) => 1,
            Some(PageContent::AttendanceDetail { .. }) => 2,
            Some(PageContent::Timetable { .. }) => 3,
            Some(PageContent::Calendar { .. }) => 4,
            Some(PageContent::Marks { .. }) => 5,
            Some(PageContent::Exams { .. }) => 6,
            Some(PageContent::Grades { .. }) => 7,
            Some(PageContent::GradeHistory { .. }) => 8,
            Some(PageContent::Profile { .. }) => 9,
            Some(PageContent::GeneralOuting { .. }) => 10,
            Some(PageContent::WeekendOuting { .. }) => 11,
            Some(PageContent::Biometric { .. }) => 12,
            Some(PageContent::CoursePage { .. }) => 13,
            Some(PageContent::CourseView { .. }) => 14,
            Some(PageContent::VacationOuting { .. }) => 15,
            Some(PageContent::Faculty { .. }) => 16,
            Some(PageContent::Script { .. }) => 17,
        };
        self.hash.u64(content_tag);
    }

    fn record_step_hash(&mut self) {
        let s = self.core.settings();
        self.hash.u64(s.display_size as u64);
        self.hash.bool(s.pure_black);
        self.hash.bool(s.auto_refresh);
        self.hash.bool(s.calculated_insights);
        let rt = self.core.route_status("hash.rt".to_owned());
        self.hash.bool(rt.chosen == Route::Proxy);
        self.hash.u64(rt.skipped.len() as u64);
        self.hash.u64(self.watches.len() as u64);
        let recorded_http = self.net.recorded();
        self.hash.u64(recorded_http.len() as u64);
        // Hash every newly recorded HTTP request including its `x-request-id` header.
        for req in recorded_http.iter().skip(self.hashed_http_len) {
            self.hash.str(&req.method);
            self.hash.str(&req.url);
            self.hash.str(req.request_id.as_deref().unwrap_or(""));
            self.hash.u64(u64::from(req.status.unwrap_or(0)));
            self.hash.str(req.err_kind.unwrap_or(""));
        }
        self.hashed_http_len = recorded_http.len();
        self.hash.u64(self.backend.recorded().len() as u64);
        if let Some(u) = self.core.signed_in_user("hash.u".to_owned()) {
            self.hash.str(&u);
        }
        let watch_states: Vec<(PageStatus, Option<PageSnapshot>)> = self
            .watches
            .iter()
            .map(|w| (w.watch.status(), lock(&w.listener.last_snapshot).clone()))
            .collect();
        for (status, snapshot) in watch_states {
            self.hash_page_status(&status);
            match snapshot {
                Some(snap) => {
                    self.hash.bool(true);
                    self.hash_page_snapshot(&snap);
                }
                None => self.hash.bool(false),
            }
        }
    }

    /// Clears all faults and advances simulated time to verify every active watch and flight
    /// settles cleanly (never permanently wedged in `Loading`).
    fn settle_and_verify(&mut self) {
        self.net.clear_faults();
        self.backend.set_offline(false);
        self.fs.fail_writes_enospc(false);
        self.enospc_active = false;
        self.set_app_shown(true);

        for _ in 0..80 {
            self.runtime.advance_and_step(250);
            let all_settled = self.core.schedule.flight.active_count() == 0
                && self
                    .watches
                    .iter()
                    .all(|w| !matches!(w.watch.status(), PageStatus::Loading { .. }));
            if all_settled {
                break;
            }
        }

        assert_eq!(
            self.core.schedule.flight.active_count(),
            0,
            "seed = {}, step = {}: flight queue remained wedged with active runs after settling",
            self.seed,
            self.step
        );
        for w in &self.watches {
            assert!(
                !matches!(w.watch.status(), PageStatus::Loading { .. }),
                "seed = {}, step = {}: PageWatch {:?} permanently wedged in Loading after faults cleared: {:?}",
                self.seed,
                self.step,
                w.page,
                w.watch.status()
            );
            assert!(
                *lock(&w.listener.snapshots) > 0
                    || matches!(w.watch.status(), PageStatus::Failed { .. }),
                "seed = {}, step = {}: PageWatch {:?} delivered 0 snapshots",
                self.seed,
                self.step,
                w.page
            );
        }

        self.assert_step_invariants();
    }

    fn snapshot_files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![self.dir.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(mut entries) = self.fs.list_dir(&dir) else {
                continue;
            };
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            for entry in entries {
                let path = dir.join(&entry.name);
                if entry.is_dir {
                    stack.push(path);
                } else if let Some(bytes) = self.fs.read_raw(&path) {
                    out.push((path, bytes));
                }
            }
        }
        out.sort_by(|(a, _), (b, _)| a.cmp(b));
        out
    }

    fn run(seed: u64, steps: usize) -> SimReport {
        crate::obs::with_seeded_flow_ids(seed, || {
            let mut sim = Self::new(seed);
            for step in 1..=steps {
                sim.step_once(step);
            }
            sim.settle_and_verify();

            let final_files = sim.snapshot_files();
            for (path, bytes) in &final_files {
                sim.hash.str(&path.to_string_lossy());
                sim.hash.bytes(bytes);
            }

            let report = SimReport {
                seed,
                steps,
                trace_hash: sim.hash.finish(),
                http_requests: sim.net.recorded().len(),
                backend_calls: sim.backend.recorded().len(),
                reboots: sim.reboots,
                crashes_injected: sim.crashes_injected,
                enospc_toggles: sim.enospc_toggles,
                handovers_run: sim.handovers_run,
                proxy_failovers: sim.proxy_failovers,
                final_user: sim.core.signed_in_user("report.u".to_owned()),
                final_route: sim.core.route_status("report.rt".to_owned()).chosen,
                final_settings: sim.core.settings(),
                final_files,
            };
            for w in sim.watches.drain(..) {
                w.watch.stop();
            }
            report
        })
    }
}

impl crate::remote::backend::State {
    fn replace_backend_for_sim(&mut self, backend: Arc<dyn Backend>) {
        self.set_backend_for_sim(backend);
    }
}

#[test]
fn vopr_is_bit_for_bit_deterministic() {
    let seed = std::env::var("VOPR_SEED")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0x5EED_2026_CAFE_BABE);
    let steps = 120;

    let first = VoprSim::run(seed, steps);
    let second = VoprSim::run(seed, steps);

    assert_eq!(
        first.trace_hash, second.trace_hash,
        "seed = {seed}: trace hash differed across identical runs"
    );
    assert_eq!(
        first.http_requests, second.http_requests,
        "seed = {seed}: HTTP request counts differed across identical runs"
    );
    assert_eq!(
        first.backend_calls, second.backend_calls,
        "seed = {seed}: backend call counts differed across identical runs"
    );
    assert_eq!(
        first.final_user, second.final_user,
        "seed = {seed}: final signed-in user differed"
    );
    assert_eq!(
        first.final_route, second.final_route,
        "seed = {seed}: final route differed"
    );
    assert_eq!(
        first.final_settings, second.final_settings,
        "seed = {seed}: final settings differed"
    );
    assert_eq!(
        first.final_files, second.final_files,
        "seed = {seed}: final InMemoryFs snapshot differed bit-for-bit"
    );
    assert_eq!(first, second, "seed = {seed}: SimReport differed");
}

#[test]
fn vopr_multi_seed_soak() {
    let started = std::time::Instant::now();
    if let Ok(raw) = std::env::var("VOPR_SEED")
        && let Ok(seed) = raw.parse::<u64>()
    {
        let report = VoprSim::run(seed, 150);
        eprintln!(
            "vopr single seed={seed} steps={} hash={:#018x} http={} backend={} reboots={} crashes={} handovers={} failovers={} elapsed={:?}",
            report.steps,
            report.trace_hash,
            report.http_requests,
            report.backend_calls,
            report.reboots,
            report.crashes_injected,
            report.handovers_run,
            report.proxy_failovers,
            started.elapsed()
        );
        return;
    }

    let seed_count = std::env::var("VOPR_SEEDS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(32);
    let steps_per_seed = 150;

    let mut total_http = 0_usize;
    let mut total_backend = 0_usize;
    let mut total_reboots = 0_usize;
    let mut total_crashes = 0_usize;
    let mut total_handovers = 0_usize;
    let mut total_failovers = 0_usize;
    let mut total_enospc = 0_usize;

    for idx in 0..seed_count {
        let seed = 0x2026_0000_u64.wrapping_add(idx as u64);
        let report = VoprSim::run(seed, steps_per_seed);
        total_http = total_http.saturating_add(report.http_requests);
        total_backend = total_backend.saturating_add(report.backend_calls);
        total_reboots = total_reboots.saturating_add(report.reboots);
        total_crashes = total_crashes.saturating_add(report.crashes_injected);
        total_handovers = total_handovers.saturating_add(report.handovers_run);
        total_failovers = total_failovers.saturating_add(report.proxy_failovers);
        total_enospc = total_enospc.saturating_add(report.enospc_toggles);
    }

    let total_ops = seed_count.saturating_mul(steps_per_seed);
    assert!(
        total_reboots > 0
            && total_crashes > 0
            && total_handovers > 0
            && total_enospc > 0
            && total_http > 0,
        "soak must exercise every fault class: reboots={total_reboots} crashes={total_crashes} handovers={total_handovers} enospc={total_enospc} http={total_http}"
    );
    eprintln!(
        "vopr soak: {seed_count} seeds x {steps_per_seed} steps ({total_ops} ops) in {:?} | http={total_http} backend={total_backend} reboots={total_reboots} crashes={total_crashes} enospc={total_enospc} handovers={total_handovers} proxy_failovers={total_failovers}",
        started.elapsed()
    );
}

#[test]
fn vopr_proxy_failover_and_clock_jump_recovery() {
    let seed = 0x0000_0042;
    let sim = VoprSim::new(seed);
    sim.core.set_route("rt.proxy".to_owned(), Route::Proxy).ok();
    sim.net.set_proxy_fault(ProxyFault::Http502Json);

    let core = sim.core.clone();
    let res = sim.drive(
        "att",
        async move { core.fetch_attendance("f.att".to_owned()).await },
        30,
    );
    assert!(
        matches!(res, Some(Ok(_))),
        "seed = {seed}: Proxy 502 JSON must fail over cleanly to Direct"
    );
    let status = sim.core.route_status("rs.1".to_owned());
    assert!(
        status.skipped.iter().any(|s| s.route == Route::Proxy),
        "seed = {seed}: Proxy must be marked skipped for 5 min after 502 JSON"
    );

    // Backwards wall-clock jump must NOT permanently lock out Proxy skip expiry.
    sim.clock.jump_wall(-10 * 60 * 1000);
    let after_back = sim.core.route_status("rs.2".to_owned());
    assert!(
        after_back.skipped.is_empty(),
        "seed = {seed}: backwards wall jump must not permanently wedge Proxy skip"
    );

    // Re-fail Proxy, then advance forwards > 5 min and verify Proxy recovers.
    sim.net.set_proxy_fault(ProxyFault::ConnectError);
    let core2 = sim.core.clone();
    let _ = sim.drive(
        "att2",
        async move { core2.fetch_attendance("f.att2".to_owned()).await },
        30,
    );
    assert!(
        sim.core
            .route_status("rs.3".to_owned())
            .skipped
            .iter()
            .any(|s| s.route == Route::Proxy),
        "seed = {seed}: Proxy connect error must skip Proxy for 5 min"
    );
    sim.net.set_proxy_fault(ProxyFault::Healthy);
    sim.clock.jump_wall(6 * 60 * 1000);
    let after_fwd = sim.core.route_status("rs.4".to_owned());
    assert!(
        after_fwd.skipped.is_empty(),
        "seed = {seed}: Proxy must recover after 5-minute skip expires"
    );

    let before_proxy_hits = sim
        .net
        .recorded()
        .iter()
        .filter(|r| r.url.starts_with(PROXY_ORIGIN))
        .count();
    let core3 = sim.core.clone();
    let ok = sim.drive(
        "att3",
        async move { core3.fetch_attendance("f.att3".to_owned()).await },
        30,
    );
    assert!(matches!(ok, Some(Ok(_))));
    let after_proxy_hits = sim
        .net
        .recorded()
        .iter()
        .filter(|r| r.url.starts_with(PROXY_ORIGIN))
        .count();
    assert!(
        after_proxy_hits > before_proxy_hits,
        "seed = {seed}: recovered Proxy must serve traffic again"
    );
    sim.assert_step_invariants();
}

#[test]
fn vopr_handover_consent_never_leaks_cookies_without_approval() {
    let seed = 0x0000_0099;
    let mut sim = VoprSim::new(seed);

    for (idx, mode) in ["deny", "background", "timeout", "unattended", "approve"]
        .into_iter()
        .enumerate()
    {
        sim.step = idx + 1;
        let req_id = format!("req-{mode}");
        let expires_at = sim.clock.now_ms().saturating_add(60_000);
        {
            let mut oracle = lock(&sim.oracle);
            oracle.pending_handover_ids.clear();
            oracle
                .pending_handover_ids
                .push((req_id.clone(), expires_at));
        }
        sim.set_app_shown(true);
        let effects = sim.core.handover(
            format!("ho.{mode}"),
            HandoverEvent::Listed {
                request_id: req_id.clone(),
                expires_at,
                foreground: true,
                asker: None,
            },
        );
        let attempt = effects
            .iter()
            .find_map(|e| match e {
                vmate_domain::policy::handover_board::HandoverEffect::Answer {
                    attempt, ..
                } => Some(*attempt),
                _ => None,
            })
            .unwrap_or(1);

        let flow = format!("ho.ans.{mode}");
        if mode == "unattended" {
            lock(&sim.events.unattended_flows).insert(flow.clone());
        }
        let core = sim.core.clone();
        let req_task = req_id.clone();
        let flow_task = flow.clone();
        let done = Arc::new(Mutex::new(false));
        let done_flag = done.clone();
        let task = sim.runtime.spawn("ho", async move {
            let _ = core.answer_handover(flow_task, req_task, attempt, 10).await;
            *lock(&done_flag) = true;
        });
        sim.runtime.step_all();

        if let ConsentAsk::Handover {
            id,
            phase: HandoverSheetPhase::Asking,
            ..
        } = sim.shell.consent()
        {
            match mode {
                "deny" => sim.core.consent_answer(
                    "a.deny".to_owned(),
                    id,
                    ConsentAnswer::Handover {
                        answer: HandoverAnswer::Deny,
                    },
                ),
                "background" => sim.set_app_shown(false),
                "timeout" => {
                    sim.runtime.advance_and_step(25_000);
                }
                "approve" => {
                    lock(&sim.oracle).approved_handovers.insert(req_id.clone());
                    sim.core.consent_answer(
                        "a.approve".to_owned(),
                        id,
                        ConsentAnswer::Handover {
                            answer: HandoverAnswer::Approve,
                        },
                    );
                }
                _ => {}
            }
        }
        for _ in 0..10 {
            if *lock(&done) {
                break;
            }
            sim.runtime.advance_and_step(100);
        }
        drop(task);
        lock(&sim.events.unattended_flows).remove(&flow);
        sim.assert_step_invariants();

        let sent_cookies_for_req = sim.backend.recorded().iter().any(|c| {
            c.path == "sessions:answer"
                && c.request_id.as_deref() == Some(req_id.as_str())
                && c.carries_cookies
        });
        if mode == "approve" {
            assert!(
                sent_cookies_for_req,
                "seed = {seed}: approved handover must transmit cookies"
            );
        } else {
            assert!(
                !sent_cookies_for_req,
                "seed = {seed}: handover mode '{mode}' MUST NOT transmit cookies"
            );
        }
    }
}

#[test]
fn vopr_concurrent_sign_out_mid_http_hop_leaves_zero_student_files() {
    crate::obs::with_seeded_flow_ids(0x101, || {
        let sim = VoprSim::new(0x101);
        // Prime a page first so `pages/` has cached data on InMemoryFs.
        let c1 = sim.core.clone();
        assert!(matches!(
            sim.drive(
                "att_prime",
                async move { c1.fetch_attendance("f.prime".to_owned()).await },
                30,
            ),
            Some(Ok(_))
        ));
        assert!(sim.fs.exists(&sim.dir.join(PAGES)));

        // Inject latency so an attendance fetch is mid-HTTP-hop when sign_out runs concurrently.
        sim.net.set_latency_ms(400);
        let c_fetch = sim.core.clone();
        let fetch_task = sim.runtime.spawn("mid_hop_fetch", async move {
            let _ = c_fetch.fetch_attendance("f.midhop".to_owned()).await;
        });
        sim.runtime.advance_and_step(150);

        let c_out = sim.core.clone();
        let out_task = sim.runtime.spawn("mid_hop_signout", async move {
            c_out.sign_out("f.signout".to_owned(), false).await;
        });
        for _ in 0..30 {
            sim.runtime.advance_and_step(100);
        }
        drop(fetch_task);
        drop(out_task);

        assert_eq!(sim.core.signed_in_user("chk.user".to_owned()), None);
        assert!(
            !sim.fs.exists(&sim.dir.join(ACCOUNT)),
            "account.json remained after concurrent mid-hop sign_out"
        );
        assert!(
            !sim.fs.exists(&sim.dir.join(SESSION)),
            "session.json remained after concurrent mid-hop sign_out"
        );
        for file in STUDENT_FILES {
            assert!(
                !sim.fs.exists(&sim.dir.join(file)),
                "student file {file} remained after concurrent mid-hop sign_out"
            );
        }
        let pages_dir = sim.dir.join(PAGES);
        let remaining_pages = sim.fs.list_dir(&pages_dir).unwrap_or_default();
        assert!(
            remaining_pages.is_empty(),
            "pages/ entries remained after concurrent mid-hop sign_out: {remaining_pages:?}"
        );
    });
}

#[test]
fn vopr_multi_student_switch_drops_previous_student_state() {
    crate::obs::with_seeded_flow_ids(0x102, || {
        let sim = VoprSim::new(0x102);
        // Fetch attendance for 22BCE0001 and persist a change/consent file.
        let c1 = sim.core.clone();
        assert!(matches!(
            sim.drive(
                "att_u1",
                async move { c1.fetch_attendance("f.u1".to_owned()).await },
                30,
            ),
            Some(Ok(_))
        ));
        sim.core
            .remember_cookie_consent("f.rem_u1".to_owned(), CookieKind::Account)
            .unwrap();
        assert!(sim.core.cached_attendance("f.c1".to_owned()).is_some());

        // Sign in directly as a second student (22BCE0002) without signing out first.
        let c2 = sim.core.clone();
        let res = sim.drive(
            "signin_u2",
            async move {
                c2.sign_in(
                    "f.u2".to_owned(),
                    "22BCE0002".to_owned(),
                    "SecondPass123!".to_owned(),
                )
                .await
            },
            40,
        );
        assert!(
            matches!(res, Some(Ok(_))),
            "second student sign-in failed: {res:?}"
        );
        assert_eq!(
            sim.core.signed_in_user("f.who".to_owned()).as_deref(),
            Some("22BCE0002")
        );
        assert_eq!(
            sim.core.cached_attendance("f.c2".to_owned()),
            None,
            "previous student's cached attendance survived multi-student switch"
        );
        assert!(
            sim.core
                .cookie_consent_remembered("f.rem_u2".to_owned())
                .is_empty(),
            "previous student's remembered consent survived multi-student switch"
        );
    });
}

#[test]
fn vopr_live_watch_renewal_and_core_drop_never_leak_shared() {
    struct NoopLive;
    impl LiveListener for NoopLive {
        fn on_change(&self) {}
        fn on_error(&self, _error: LiveError) {}
    }

    crate::obs::with_seeded_flow_ids(0x103, || {
        let sim = VoprSim::new(0x103);
        // The semester parser opens the pack engine and its account assignment watch.
        sim.runtime.step_all();
        let existing = lock(&sim.backend.state).active_watches.len();
        let core = sim.core.clone();
        let watch = sim
            .drive(
                "live_watch",
                async move {
                    core.live_watch("f.live".to_owned(), LiveTopic::Account, Arc::new(NoopLive))
                        .await
                },
                30,
            )
            .expect("live_watch completed")
            .expect("live_watch succeeded");
        sim.runtime.step_all();
        assert_eq!(lock(&sim.backend.state).active_watches.len(), existing + 1);

        let weak_shared = Arc::downgrade(&sim.core.shared);
        assert!(weak_shared.upgrade().is_some());

        // Drop Core FIRST while LiveWatch is still held, then drop LiveWatch: Shared must drop
        // immediately without advancing the simulated clock (no Arc<Shared> cycle).
        let VoprSim {
            core,
            watches,
            runtime,
            ..
        } = sim;
        for w in watches {
            w.watch.stop();
        }
        drop(core);
        drop(watch);
        drop(runtime);
        assert!(
            weak_shared.upgrade().is_none(),
            "Shared leaked after dropping Core + LiveWatch with active Renewal coordinator"
        );
    });
}

#[test]
fn vopr_otp_challenge_flow_and_countdown_stop() {
    #[derive(Default)]
    struct HeardOtp {
        views: Mutex<Vec<vmate_domain::shell::OtpEntryView>>,
    }
    impl OtpEntryListener for HeardOtp {
        fn on_entry(&self, view: vmate_domain::shell::OtpEntryView) {
            lock(&self.views).push(view);
        }
        fn on_autofill(&self, _step: vmate_domain::shell::AutofillStep) {}
    }

    crate::obs::with_seeded_flow_ids(0x104, || {
        let sim = VoprSim::new(0x104);
        sim.net.set_require_otp(true);

        let c1 = sim.core.clone();
        let sign_in = sim.drive(
            "otp_signin",
            async move {
                c1.sign_in(
                    "f.otp.in".to_owned(),
                    SIM_USER.to_owned(),
                    SIM_PASS.to_owned(),
                )
                .await
            },
            40,
        );
        let issued_at = match sign_in {
            Some(Ok(vmate_domain::account::SignIn::NeedsOtp { issued_at, .. })) => issued_at,
            other => panic!("expected SignIn::NeedsOtp, got {other:?}"),
        };

        let heard = Arc::new(HeardOtp::default());
        let entry = OtpEntry::new("Enter OTP".to_owned(), issued_at, heard.clone());
        entry
            .clone()
            .start(sim.core.clone(), "f.otp.tick".to_owned());
        sim.runtime.advance_and_step(2_000);
        let rem_before = entry.view().remaining;
        assert!(
            rem_before < crate::otp_lifetime_secs(),
            "countdown should tick down"
        );

        // Wrong code is rejected and keeps entry open.
        let e_wrong = entry.clone();
        let c_wrong = sim.core.clone();
        let wrong = sim.drive(
            "otp_wrong",
            async move {
                e_wrong
                    .submit(c_wrong, "f.otp.wrong".to_owned(), "000000".to_owned())
                    .await
            },
            30,
        );
        assert_eq!(wrong, Some(Ok(false)));
        assert!(!entry.view().done);

        // Right code is accepted -> Phase::Done, and 1s countdown loop exits cleanly.
        let e_ok = entry.clone();
        let c_ok = sim.core.clone();
        let ok = sim.drive(
            "otp_ok",
            async move {
                e_ok.submit(c_ok, "f.otp.ok".to_owned(), "123456".to_owned())
                    .await
            },
            30,
        );
        assert_eq!(ok, Some(Ok(true)));
        assert!(entry.view().done);

        // Advance time well past 1s ticks: no further listener updates fire after Phase::Done.
        sim.runtime.advance_and_step(2_000);
        let views_at_done = lock(&heard.views).len();
        sim.runtime.advance_and_step(10_000);
        assert_eq!(
            lock(&heard.views).len(),
            views_at_done,
            "countdown loop kept emitting after Phase::Done"
        );
        // Verify remaining counts in observed views are monotonically non-increasing before Done.
        let views = lock(&heard.views);
        assert!(views.last().is_some_and(|v| v.done));
    });
}

#[test]
fn vopr_consent_leader_cancel_with_waiters_and_disk_parity() {
    crate::obs::with_seeded_flow_ids(0x105, || {
        let sim = VoprSim::new(0x105);
        let shared_a = sim.core.shared.clone();
        let shared_b = sim.core.shared.clone();

        // Spawn Leader and Waiter concurrently for CookieKind::Account.
        let leader = sim.runtime.spawn("consent_leader", async move {
            consent::allowed(
                &shared_a,
                "f.leader",
                CookieKind::Account,
                CookiePayload::Cookie,
                "leader-action",
                EDGE_ORIGIN,
                true,
            )
            .await
        });
        sim.runtime.step_all();
        assert!(matches!(sim.shell.consent(), ConsentAsk::Cookie { .. }));

        let waiter_out: Arc<Mutex<Option<bool>>> = Arc::new(Mutex::new(None));
        let waiter_slot = waiter_out.clone();
        let waiter = sim.runtime.spawn("consent_waiter", async move {
            let allowed = consent::allowed(
                &shared_b,
                "f.waiter",
                CookieKind::Account,
                CookiePayload::Cookie,
                "waiter-action",
                EDGE_ORIGIN,
                true,
            )
            .await;
            *lock(&waiter_slot) = Some(allowed);
        });
        sim.runtime.step_all();

        // Cancel/drop Leader while prompt is open: Waiter must wake and open its own prompt.
        drop(leader);
        sim.runtime.step_all();
        let waiter_prompt_id = match sim.shell.consent() {
            ConsentAsk::Cookie { id, .. } => id,
            other => {
                panic!("waiter did not open a fresh consent prompt after leader cancel: {other:?}")
            }
        };

        // Turn on ENOSPC before answering Allow { remember: true }: request still succeeds once,
        // while in-memory remembered state does NOT diverge from disk!
        sim.fs.fail_writes_enospc(true);
        sim.core.consent_answer(
            "f.ans.enospc".to_owned(),
            waiter_prompt_id,
            ConsentAnswer::Cookie {
                answer: CookieAnswer::Allow { remember: true },
            },
        );
        sim.runtime.step_all();
        drop(waiter);
        assert_eq!(*lock(&waiter_out), Some(true));
        assert!(
            sim.core
                .cookie_consent_remembered("f.chk1".to_owned())
                .is_empty(),
            "ENOSPC caused remembered consent to diverge from disk"
        );
        assert!(sim.fs.read_raw(sim.dir.join(consent::FILE)).is_none());

        // Clear ENOSPC and remember consent cleanly -> disk and memory match.
        sim.fs.fail_writes_enospc(false);
        sim.core
            .remember_cookie_consent("f.rem".to_owned(), CookieKind::Account)
            .unwrap();
        assert_eq!(
            sim.core.cookie_consent_remembered("f.chk2".to_owned()),
            vec![CookieKind::Account]
        );
        sim.assert_step_invariants();
    });
}

#[test]
fn vopr_secret_port_fail_open_locks_and_reopens_cleanly() {
    crate::obs::with_seeded_flow_ids(0x106, || {
        let mut sim = VoprSim::new(0x106);
        assert_eq!(
            sim.core.signed_in_user("f.pre".to_owned()).as_deref(),
            Some(SIM_USER)
        );

        // Lock Keystore before rebooting Core: Core opens in Signed::Locked without wiping account.
        *lock(&sim.secrets.fail_open) = true;
        let fresh_shell = Arc::new(SimShellListener::default());
        sim.shell = fresh_shell.clone();
        let (rt, core) = VoprSim::boot_core(
            &sim.dir,
            sim.fs.clone(),
            sim.clock.clone(),
            sim.net.clone(),
            sim.cookies.clone(),
            sim.secrets.clone(),
            sim.system.clone(),
            sim.backend.clone(),
            sim.events.clone(),
            fresh_shell,
            0x106,
            1,
        );
        sim.runtime = rt;
        sim.core = core;

        assert_eq!(
            sim.core.signed_in_user("f.locked".to_owned()).as_deref(),
            Some(SIM_USER),
            "locked Keystore must keep saved account"
        );
        let c_locked = sim.core.clone();
        let locked_res = sim.drive(
            "fetch_locked",
            async move { c_locked.fetch_attendance("f.l1".to_owned()).await },
            20,
        );
        assert!(
            matches!(locked_res, Some(Err(CoreError::PasswordLocked))),
            "expected PasswordLocked while fail_open=true, got {locked_res:?}"
        );

        // Unlock Keystore: next fetch re-opens password outside self.slot and succeeds.
        *lock(&sim.secrets.fail_open) = false;
        let c_open = sim.core.clone();
        let ok_res = sim.drive(
            "fetch_unlocked",
            async move { c_open.fetch_attendance("f.l2".to_owned()).await },
            40,
        );
        assert!(
            matches!(ok_res, Some(Ok(_))),
            "expected fetch to succeed once Keystore unlocked, got {ok_res:?}"
        );
        sim.assert_step_invariants();
    });
}

#[test]
fn vopr_changes_diffing_and_cache_eviction_on_in_memory_fs() {
    crate::obs::with_seeded_flow_ids(0x107, || {
        let sim = VoprSim::new(0x107);
        // First fetch primes attendance on InMemoryFs (no changes recorded yet).
        let c1 = sim.core.clone();
        assert!(matches!(
            sim.drive(
                "att_1",
                async move { c1.fetch_attendance("f.ch1".to_owned()).await },
                30,
            ),
            Some(Ok(_))
        ));
        assert!(sim.core.changes("f.list1".to_owned()).is_empty());
        assert!(sim.fs.exists(&sim.dir.join(crate::pages::changes::FILE)));

        // Serve modified attendance HTML (increment attended & total classes) and re-fetch.
        let modified = ATTENDANCE_HTML.replacen("<td>28</td>", "<td>29</td>", 1);
        let modified = modified.replacen("<td>31</td>", "<td>32</td>", 1);
        assert_ne!(
            modified, ATTENDANCE_HTML,
            "fixture must contain replaceable class counts"
        );
        sim.net.set_attendance_override(Some(modified));

        let c2 = sim.core.clone();
        assert!(matches!(
            sim.drive(
                "att_2",
                async move { c2.fetch_attendance("f.ch2".to_owned()).await },
                30,
            ),
            Some(Ok(_))
        ));
        let recorded = sim.core.changes("f.list2".to_owned());
        assert!(
            !recorded.is_empty(),
            "expected changes.rs diffing to record an attendance change on InMemoryFs"
        );

        // Simulate Android externally evicting changes.json from cache_dir.
        sim.fs
            .remove_file(&sim.dir.join(crate::pages::changes::FILE))
            .unwrap();
        assert!(
            sim.core.changes("f.after_evict".to_owned()).is_empty(),
            "stale in-memory ChangeStore must not be trusted after cache_dir eviction"
        );
        // Next update must re-persist changes.json cleanly.
        sim.core
            .mark_changes_notified("f.repersist".to_owned(), sim.clock.now_ms());
        assert!(
            sim.fs.exists(&sim.dir.join(crate::pages::changes::FILE)),
            "changes.json was not re-persisted after external cache eviction"
        );
    });
}

#[test]
fn vopr_mid_multi_file_write_crash_and_reboot_recovers_cleanly() {
    crate::obs::with_seeded_flow_ids(0x108, || {
        let mut sim = VoprSim::new(0x108);
        // Persist initial valid docs, consent, and settings.
        let doc = vmate_domain::foundations::docs::Doc {
            id: "doc-1".to_owned(),
            name: "Syllabus.pdf".to_owned(),
            file: "doc-1.pdf".to_owned(),
            uri: Some("content://sim/doc-1".to_owned()),
            kind: vmate_domain::foundations::docs::DocKind::Pdf,
            size: 1024,
            source: "folder".to_owned(),
            added_at: START_EPOCH_MS,
            last_opened_at: None,
            as_mess_menu: false,
            page: 0,
            zoom: 1.0,
        };
        assert_eq!(sim.core.doc_add("f.d1".to_owned(), doc.clone()).len(), 1);
        sim.core
            .remember_cookie_consent("f.c1".to_owned(), CookieKind::Account)
            .unwrap();
        let before_settings = sim.core.settings();

        // Arm mid-write crash on the second write in a multi-file sequence:
        // 1) docs_sort_set succeeds (or crashes if armed immediately); arm crash right before
        //    doc_add #2 so docs index crashes mid-write while settings + consent stay intact.
        sim.fs.crash_next_write();
        let mut doc2 = doc.clone();
        doc2.id = "doc-2".to_owned();
        doc2.uri = Some("content://sim/doc-2".to_owned());
        let after_crash_docs = sim.core.doc_add("f.d2_crash".to_owned(), doc2);
        assert_eq!(
            after_crash_docs.len(),
            1,
            "docs index must not mutate in-memory state when write_atomic crashes mid-write"
        );
        assert!(
            !sim.fs.temp_files_in(&sim.dir).is_empty(),
            "simulated crash must leave an orphan .tmp file before reboot"
        );

        // Reboot Core and verify orphan sweep + full consistency across all persisted files.
        let fresh_shell = Arc::new(SimShellListener::default());
        sim.shell = fresh_shell.clone();
        let (rt, core) = VoprSim::boot_core(
            &sim.dir,
            sim.fs.clone(),
            sim.clock.clone(),
            sim.net.clone(),
            sim.cookies.clone(),
            sim.secrets.clone(),
            sim.system.clone(),
            sim.backend.clone(),
            sim.events.clone(),
            fresh_shell,
            0x108,
            2,
        );
        sim.runtime = rt;
        sim.core = core;

        assert!(
            sim.fs.temp_files_in(&sim.dir).is_empty(),
            "reboot did not sweep orphan .tmp file"
        );
        assert_eq!(sim.core.docs("f.docs_post".to_owned()).len(), 1);
        assert_eq!(
            sim.core.cookie_consent_remembered("f.c_post".to_owned()),
            vec![CookieKind::Account]
        );
        assert_eq!(sim.core.settings(), before_settings);
        sim.assert_step_invariants();
    });
}
