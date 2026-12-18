//! Local, offline 7-day bandwidth simulation over the real `Core`, `VtopClient`, `Routed`,
//! `Core::sync`, `PageWatch`, `Sweep`, `AcademicCalendar`, and `CourseView`.
//!
//! Zero production servers or real devices are contacted. Every HTTP hop passes through an
//! instrumented `MockVtopTransport` that serves real `vtop-proto` HTML fixtures (scaled with
//! realistic VTOP HTML wrapper padding) and records exact request counts, uplink bytes, and
//! downlink bytes.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures_lite::future::block_on;
use vtop_client::client::{Hop, HopFuture, HopResponse, Transport};
use vtop_client::types::{
    CoursePageCourse, CoursePageCourses, PersistedVtopSession, WeekendOutingData,
    WeekendOutingRecord,
};

use crate::PageListener;
use crate::runtime::{Clock, ManualClock, Runtime};
use crate::store::fs::InMemoryFs;
use crate::{Account, Core, PAGES, SEMESTERS, SESSION, Session, Shared};
use vmate_domain::activity::SyncKind;
use vmate_domain::policy::page_state::{PageId, PageSnapshot};
use vmate_domain::policy::route_plan::Route;
use vmate_domain::policy::settings_rows::SettingChange;

const FIX_SEMESTERS: &str = include_str!("../../../../vtop-proto/tests/fixtures/semesters.html");
const FIX_ATTENDANCE: &str = include_str!("../../../../vtop-proto/tests/fixtures/attendance.html");
const FIX_TIMETABLE: &str = include_str!("../../../../vtop-proto/tests/fixtures/timetable.html");
const FIX_MARKS: &str = include_str!("../../../../vtop-proto/tests/fixtures/marks.html");
const FIX_EXAMS: &str = include_str!("../../../../vtop-proto/tests/fixtures/exam_schedule.html");
const FIX_CAL_MONTHS: &str =
    include_str!("../../../../vtop-proto/tests/fixtures/calendar_months.html");
const FIX_CAL_MONTH: &str =
    include_str!("../../../../vtop-proto/tests/fixtures/calendar_month.html");
const FIX_GRADES: &str = include_str!("../../../../vtop-proto/tests/fixtures/grade_view.html");
const FIX_GRADE_HISTORY: &str =
    include_str!("../../../../vtop-proto/tests/fixtures/grade_history.html");
const FIX_BIOMETRIC: &str = include_str!("../../../../vtop-proto/tests/fixtures/biometric.html");

const FIX_COURSE_CLASSES: &str = r#"<html><body><table>
<thead><tr><th>Sl.No</th><th>Class Group</th><th>Course Code</th><th>Course Title</th><th>Course Type</th><th>Class ID</th><th>Slot</th><th>Faculty</th><th>Action</th></tr></thead>
<tbody>
<tr><td>1</td><td>ALL</td><td>CSE2001</td><td>Data Structures</td><td>ETH</td><td>AP2026271000123</td><td>A1+TA1</td><td>Dr. Test Faculty - SCOPE</td><td><button onclick="javascript:processViewStudentCourseDetail('AP2026271','AP2026271000123','10001');">View</button></td></tr>
</tbody></table></body></html>"#;

const FIX_COURSE_DETAIL: &str = r#"<html><body>
<table><thead><tr><th>Sl.No</th><th>Lecture Date</th><th>Lecture Day</th><th>Lecture Topic</th><th>Reference Material</th></tr></thead>
<tbody>
<tr><td>1</td><td>01-Nov-2026</td><td>SUN</td><td>Trees and Graphs</td><td><a onclick="vtopDownload('course/mat1.pdf')">Slides</a></td></tr>
</tbody></table></body></html>"#;

const FIX_OUTING: &str = r#"<html><body><table>
<thead><tr><th>Booking Id</th><th>Date</th><th>Time Slot</th><th>Place</th><th>Purpose</th><th>Status</th></tr></thead>
<tbody><tr><td>W100</td><td>08-Nov-2026</td><td>10:00 AM - 06:00 PM</td><td>Vijayawada</td><td>Personal</td><td>Waiting for Mentor Approval</td></tr></tbody>
</table></body></html>"#;

/// Realistic uncompressed VTOP HTML payload sizes (bytes) for a typical 6-course student,
/// padded with realistic Bootstrap/CSS/comment wrapper markup that VTOP actually emits.
fn realistic_target_bytes(path: &str) -> usize {
    match path {
        "/vtop/academics/common/StudentTimeTable" => 18_000,
        "/vtop/processViewStudentAttendance" => 24_000,
        "/vtop/processViewAttendanceDetail" => 22_000,
        "/vtop/processViewTimeTable" => 52_000,
        "/vtop/examinations/doStudentMarkView" => 38_000,
        "/vtop/examinations/doSearchExamScheduleForStudent" => 24_000,
        "/vtop/getDateForSemesterPreview" => 14_000,
        "/vtop/processViewCalendar" => 28_000,
        "/vtop/examinations/examGradeView/doStudentGradeView" => 26_000,
        "/vtop/examinations/examGradeView/StudentGradeHistory" => 68_000,
        "/vtop/getStudBioHistory" => 15_000,
        "/vtop/getSlotIdForCoursePage" => 26_000,
        "/vtop/processViewStudentCourseDetail" => 44_000,
        "/vtop/hostel/StudentGeneralOuting"
        | "/vtop/hostel/StudentWeekendOuting"
        | "/vtop/hostel/StudentVacationRequest" => 30_000,
        _ => 16_000,
    }
}

/// Pads `html` to `target_bytes` using realistic VTOP `<style>` and HTML comment boilerplate
/// (preserving 100% valid parsing).
fn pad_vtop_html(html: &str, target_bytes: usize) -> String {
    if html.len() >= target_bytes {
        return html.to_owned();
    }
    let mut out = String::with_capacity(target_bytes + 64);
    out.push_str(html);
    let pad_unit = "\n<style>.vtop-cell-pad{border:1px solid #ddd;padding:6px 10px;font-size:13px;color:#333;background:#fff;}</style><!-- vtop layout spacer -->";
    while out.len() < target_bytes {
        out.push_str(pad_unit);
    }
    out
}

#[derive(Default, Debug, Clone)]
struct EndpointStats {
    requests: usize,
    not_modified: usize,
    up_bytes: u64,
    down_bytes: u64,
}

#[derive(Default, Debug)]
struct TrafficLog {
    by_path: BTreeMap<String, EndpointStats>,
    origins: Vec<String>,
    total_requests: usize,
    total_304: usize,
    total_up_bytes: u64,
    total_down_bytes: u64,
    /// Dynamic attendance revision (bumped when simulated attendance changes).
    attendance_rev: u32,
}

#[derive(Debug)]
struct MockVtopTransport {
    log: Mutex<TrafficLog>,
    /// When true, simulates `vmate-proxy` compression + optional trimming/ETag.
    proxy_mode: ProxySimMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProxySimMode {
    /// Direct to VTOP (uncompressed HTML).
    Direct,
    /// Current vmate-proxy: raw HTML compressed with Brotli (~82% reduction on VTOP HTML).
    ProxyBrotliOnly,
    /// Upgraded vmate-proxy: HTML trim + Brotli + stateless ETag/304 on `If-None-Match`.
    ProxyTrimEtagBrotli,
}

impl MockVtopTransport {
    fn new(proxy_mode: ProxySimMode) -> Arc<Self> {
        Arc::new(Self {
            log: Mutex::new(TrafficLog::default()),
            proxy_mode,
        })
    }

    fn bump_attendance(&self) {
        self.log.lock().unwrap().attendance_rev += 1;
    }

    fn snapshot(&self) -> (usize, usize, u64, u64, BTreeMap<String, EndpointStats>) {
        let g = self.log.lock().unwrap();
        (
            g.total_requests,
            g.total_304,
            g.total_up_bytes,
            g.total_down_bytes,
            g.by_path.clone(),
        )
    }

    fn html_for(&self, path: &str, body_str: &str, rev: u32) -> String {
        let base = match path {
            "/vtop/academics/common/StudentTimeTable" => FIX_SEMESTERS.to_owned(),
            "/vtop/processViewStudentAttendance" => {
                if rev == 0 {
                    FIX_ATTENDANCE.to_owned()
                } else {
                    FIX_ATTENDANCE
                        .replace("<td>28</td>", &format!("<td>{}</td>", 28 + rev))
                        .replace("<td>31</td>", &format!("<td>{}</td>", 31 + rev))
                }
            }
            "/vtop/processViewAttendanceDetail" => {
                // Generate matching class-by-class rows for whichever course was requested so
                // history_in_sync() becomes true after fetching (realistic VTOP behavior).
                let (attended, total) = if body_str.contains("AP2026271000123") {
                    (28 + rev, 31 + rev)
                } else if body_str.contains("AP2026271000124") {
                    (11, 14)
                } else {
                    (9, 10)
                };
                let mut rows = String::from(
                    "<table><thead><tr><th>Sl.No.</th><th>Date</th><th>Slot</th><th>Day / Time</th><th>Status</th><th>Remark</th></tr></thead><tbody>",
                );
                for i in 0..total {
                    let status = if i < attended { "Present" } else { "Absent" };
                    rows.push_str(&format!(
                        "<tr><td>{}</td><td>{:02}-Oct-2026</td><td>A1</td><td>MON,09:00-09:50</td><td>{status}</td><td>-</td></tr>",
                        i + 1,
                        (i % 28) + 1
                    ));
                }
                rows.push_str("</tbody></table>");
                rows
            }
            "/vtop/processViewTimeTable" => FIX_TIMETABLE.to_owned(),
            "/vtop/examinations/doStudentMarkView" => FIX_MARKS.to_owned(),
            "/vtop/examinations/doSearchExamScheduleForStudent" => FIX_EXAMS.to_owned(),
            "/vtop/getDateForSemesterPreview" => FIX_CAL_MONTHS.to_owned(),
            "/vtop/processViewCalendar" => FIX_CAL_MONTH.to_owned(),
            "/vtop/examinations/examGradeView/doStudentGradeView" => FIX_GRADES.to_owned(),
            "/vtop/examinations/examGradeView/StudentGradeHistory" => FIX_GRADE_HISTORY.to_owned(),
            "/vtop/getStudBioHistory" => FIX_BIOMETRIC.to_owned(),
            "/vtop/getSlotIdForCoursePage" => FIX_COURSE_CLASSES.to_owned(),
            "/vtop/processViewStudentCourseDetail" => FIX_COURSE_DETAIL.to_owned(),
            "/vtop/hostel/StudentGeneralOuting"
            | "/vtop/hostel/StudentWeekendOuting"
            | "/vtop/hostel/StudentVacationRequest" => FIX_OUTING.to_owned(),
            _ => "<html><body>ok</body></html>".to_owned(),
        };
        pad_vtop_html(&base, realistic_target_bytes(path))
    }
}

fn simple_hash_hex(bytes: &[u8]) -> String {
    // Deterministic FNV-1a 64-bit hash for test ETag simulation.
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("\"w/{h:016x}\"")
}

impl Transport for MockVtopTransport {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        let path = hop
            .url
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|i| &rest[i..]))
            .unwrap_or("/")
            .split('?')
            .next()
            .unwrap_or("/")
            .to_owned();
        if path == "/vtop/assignments/redirect" {
            return Box::pin(async move {
                Ok(HopResponse::whole(
                    302,
                    vec![("location".into(), "https://external.invalid/file".into())],
                    hop.url,
                    Vec::new(),
                ))
            });
        }
        if path == "/vtop/assignments/handout" {
            assert!(
                hop.headers
                    .iter()
                    .any(|(key, _)| key.eq_ignore_ascii_case("cookie"))
            );
            assert!(hop.url.contains("_csrf="));
            return Box::pin(async move {
                Ok(HopResponse::whole(
                    200,
                    vec![("content-type".into(), "application/pdf".into())],
                    hop.url,
                    b"%PDF-test".to_vec(),
                ))
            });
        }
        let req_header_bytes: u64 = hop.method.len() as u64
            + path.len() as u64
            + 12
            + hop
                .headers
                .iter()
                .map(|(k, v)| k.len() as u64 + v.len() as u64 + 4)
                .sum::<u64>();
        let up_bytes = req_header_bytes + hop.body.len() as u64;
        let if_none_match = hop
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("if-none-match"))
            .map(|(_, v)| v.clone());
        let body_str = String::from_utf8_lossy(&hop.body);
        let rev = self.log.lock().unwrap().attendance_rev;
        let raw_html = self.html_for(&path, &body_str, rev);
        let raw_bytes = raw_html.as_bytes();
        let etag = simple_hash_hex(raw_bytes);

        let (status, resp_headers, body_returned, wire_down_bytes, is_304) = match self.proxy_mode {
            ProxySimMode::Direct => {
                let hdrs = vec![("content-type".into(), "text/html;charset=UTF-8".into())];
                let wire = 260 + raw_bytes.len() as u64;
                (200u16, hdrs, raw_bytes.to_vec(), wire, false)
            }
            ProxySimMode::ProxyBrotliOnly => {
                // Empirical Brotli ratio on realistic VTOP HTML measured on fixtures: ~0.16x raw.
                let hdrs = vec![("content-type".into(), "text/html;charset=UTF-8".into())];
                let compressed = ((raw_bytes.len() as f64) * 0.16).round() as u64;
                let wire = 260 + compressed.max(180);
                (200u16, hdrs, raw_bytes.to_vec(), wire, false)
            }
            ProxySimMode::ProxyTrimEtagBrotli => {
                if if_none_match.as_deref() == Some(etag.as_str()) {
                    let hdrs = vec![("etag".into(), etag.clone())];
                    (304u16, hdrs, Vec::new(), 180u64, true)
                } else {
                    // Empirical Trim+Brotli ratio on realistic VTOP HTML: ~0.09x raw.
                    let hdrs = vec![
                        ("content-type".into(), "text/html;charset=UTF-8".into()),
                        ("etag".into(), etag.clone()),
                    ];
                    let compressed = ((raw_bytes.len() as f64) * 0.09).round() as u64;
                    let wire = 280 + compressed.max(140);
                    (200u16, hdrs, raw_bytes.to_vec(), wire, false)
                }
            }
        };

        {
            let mut g = self.log.lock().unwrap();
            g.origins.push(hop.url.clone());
            g.total_requests += 1;
            if is_304 {
                g.total_304 += 1;
            }
            g.total_up_bytes += up_bytes;
            g.total_down_bytes += wire_down_bytes;
            let entry = g.by_path.entry(path).or_default();
            entry.requests += 1;
            if is_304 {
                entry.not_modified += 1;
            }
            entry.up_bytes += up_bytes;
            entry.down_bytes += wire_down_bytes;
        }

        Box::pin(async move {
            Ok(HopResponse::whole(
                status,
                resp_headers,
                hop.url,
                body_returned,
            ))
        })
    }
}

struct NoopPageListener;
impl PageListener for NoopPageListener {
    fn on_snapshot(&self, _snapshot: PageSnapshot) {}
}

/// Boots a signed-in `Core` backed by `fs` and `clock`, connected to `transport`.
/// Re-calling this on the same `fs` simulates an Android cold process restart!
fn boot_core(
    fs: &Arc<InMemoryFs>,
    clock: &Arc<ManualClock>,
    transport: &Arc<MockVtopTransport>,
    route: Route,
    auto_refresh: bool,
) -> Arc<Core> {
    let dir = PathBuf::from("/sim");
    let runtime = Arc::new(Runtime::new(clock.clone()));
    let fs_dyn: Arc<dyn crate::store::fs::FileSystem> = fs.clone();
    let mut shared = Shared::for_sim(fs_dyn.clone(), runtime.clone());
    shared.http = Some(transport.clone());
    let core = Core::open_with_fs_and_runtime(dir.clone(), dir, fs_dyn, runtime, shared).unwrap();
    core.settings.set(SettingChange::AutoRefresh {
        value: auto_refresh,
    });
    if route == Route::Proxy {
        core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
        core.shared
            .set_proxy_for_test("https://proxy.sim", clock.now_ms() / 1000);
    }
    let account = Account {
        username: "22BCE0001".into(),
        password: "pw".into(),
        registration_number: Some("22BCE0001".into()),
    };
    let session = Session::new(account, &core.shared).unwrap();
    let persisted = PersistedVtopSession {
        username: "22BCE0001".into(),
        saved_at_epoch_ms: clock.now_ms() as u64,
        cookies: Some("JSESSIONID=0123456789ABCDEF0123456789ABCDEF".into()),
        csrf_token: Some("csrf-sim-token".into()),
        registration_number: Some("22BCE0001".into()),
        logged_in_at: Some((clock.now_ms() / 1000) as u64),
    };
    session
        .client
        .restore_persisted_session(&persisted)
        .unwrap();
    core.install(session);
    core
}

/// Seeds initial semester pick, cached course page, and a pending weekend outing on day 1.
fn seed_initial_cache(core: &Core, now_s: u64) {
    let semesters = vtop_client::types::SemesterData {
        semesters: vec![
            vtop_client::types::SemesterInfo {
                id: "AP2026271".into(),
                name: "Fall Semester 2026-27".into(),
            },
            vtop_client::types::SemesterInfo {
                id: "AP2025264".into(),
                name: "Winter Semester 2025-26".into(),
            },
        ],
        update_time: now_s,
    };
    core.write_plain(SEMESTERS, &semesters);
    core.select_semester("seed".into(), "AP2026271".into())
        .unwrap();

    // Seed 4 courses in course page so background sync rotates through course_files.
    let courses = CoursePageCourses {
        courses: vec![
            CoursePageCourse {
                id: "C1".into(),
                code: "CSE2001".into(),
                title: "Data Structures".into(),
                course_type: "ETH".into(),
            },
            CoursePageCourse {
                id: "C2".into(),
                code: "CSE2002".into(),
                title: "Algorithms".into(),
                course_type: "ETH".into(),
            },
            CoursePageCourse {
                id: "C3".into(),
                code: "MAT2001".into(),
                title: "Discrete Math".into(),
                course_type: "TH".into(),
            },
            CoursePageCourse {
                id: "C4".into(),
                code: "ECE2001".into(),
                title: "Digital Logic".into(),
                course_type: "ETH".into(),
            },
        ],
        semester_id: "AP2026271".into(),
        update_time: now_s,
    };
    let cp_path = format!("{PAGES}/AP2026271/course_page.json");
    core.make_folder_of(&cp_path);
    core.write_plain(&cp_path, &courses);

    // Seed 1 pending weekend outing (so pending_outing() is true!).
    let weekend = WeekendOutingData {
        records: vec![WeekendOutingRecord {
            serial: "1".into(),
            hostel_block: "MH1".into(),
            room_number: "101".into(),
            place: "Vijayawada".into(),
            purpose: "Personal".into(),
            time_slot: "10:00 AM - 06:00 PM".into(),
            date: "2026-11-08".into(),
            status: "Waiting for Mentor Approval".into(),
            pass_id: String::new(),
            cancel_id: "W100".into(),
        }],
        student: None,
        places: Vec::new(),
        time_slots: Vec::new(),
        weekdays: Vec::new(),
        max_days_ahead: 0,
        purpose_max_length: 0,
        notice: String::new(),
        update_time: now_s,
    };
    let wk_path = format!("{PAGES}/outing_weekend.json");
    core.make_folder_of(&wk_path);
    core.write_plain(&wk_path, &weekend);
    // Keep session.json persisted on disk.
    let _ = SESSION;
}

/// Runs a 7-day student week with Background Sync (every 3h = 56 runs) + Foreground opens (4x/day,
/// 50% cold restarts after Android process kill).
fn simulate_week_bg_plus_fg(
    proxy_mode: ProxySimMode,
    route: Route,
) -> (usize, usize, u64, u64, BTreeMap<String, EndpointStats>) {
    // 2026-11-01 08:00:00 IST (month 5 of 6 in the Jul-Dec 2026 semester!)
    let start_ms: i64 = 1_793_500_200_000;
    let clock = Arc::new(ManualClock::at(start_ms));
    let fs = Arc::new(InMemoryFs::new());
    let transport = MockVtopTransport::new(proxy_mode);

    let mut core = boot_core(&fs, &clock, &transport, route, true);
    seed_initial_cache(&core, (start_ms / 1000) as u64);

    // 7 days = 168 hours, stepping every 1 hour.
    for hour in 0..168 {
        if hour > 0 {
            clock.advance(3_600_000);
        }

        // Attendance updates twice a day on weekdays (at 11:00 and 16:00).
        if (hour % 24 == 3 || hour % 24 == 8) && (hour / 24) < 5 {
            transport.bump_attendance();
        }

        // Background sync every 3 hours (56 runs/week).
        if hour % 3 == 0 {
            let res = block_on(core.clone().sync(
                format!("bg_{hour}"),
                SyncKind::Background,
                Some(20_000),
            ));
            assert_eq!(res.outcome, vmate_domain::activity::SyncOutcome::Done);
        }

        // Foreground app opens 4x/day (09:00, 12:00, 15:00, 20:00 -> hour%24 == 1,4,7,12).
        let h_day = hour % 24;
        if matches!(h_day, 1 | 4 | 7 | 12) {
            // Every other open is a cold process restart (Android killed app in background).
            let cold = matches!(h_day, 1 | 7);
            if cold {
                core = boot_core(&fs, &clock, &transport, route, true);
            }
            core.app_shown(format!("show_{hour}"), true);
            let listener: Arc<dyn PageListener> = Arc::new(NoopPageListener);
            let w_att = core.clone().page_watch(
                format!("fg_att_{hour}"),
                PageId::Attendance,
                String::new(),
                listener.clone(),
            );
            block_on(w_att.wait_opened());
            w_att.stop();

            let w_tt = core.clone().page_watch(
                format!("fg_tt_{hour}"),
                PageId::Timetable,
                String::new(),
                listener.clone(),
            );
            block_on(w_tt.wait_opened());
            w_tt.stop();

            // Once a day, student also opens Marks and CoursePage C1.
            if h_day == 7 {
                let w_marks = core.clone().page_watch(
                    format!("fg_marks_{hour}"),
                    PageId::Marks,
                    String::new(),
                    listener.clone(),
                );
                block_on(w_marks.wait_opened());
                w_marks.stop();

                let _ = block_on(core.fetch_course_view(
                    format!("fg_cp_{hour}"),
                    "C1".into(),
                    None,
                    false,
                ));
            }
            core.app_shown(format!("hide_{hour}"), false);
        }
    }

    transport.snapshot()
}

/// Runs a 7-day student week with Foreground ONLY (Auto Refresh ON, Background Sync OFF):
/// 6 opens/day (42 opens/week), 50% cold process restarts.
fn simulate_week_fg_only(
    proxy_mode: ProxySimMode,
    route: Route,
) -> (usize, usize, u64, u64, BTreeMap<String, EndpointStats>) {
    let start_ms: i64 = 1_793_500_200_000;
    let clock = Arc::new(ManualClock::at(start_ms));
    let fs = Arc::new(InMemoryFs::new());
    let transport = MockVtopTransport::new(proxy_mode);

    let mut core = boot_core(&fs, &clock, &transport, route, true);
    seed_initial_cache(&core, (start_ms / 1000) as u64);

    // 7 days, 6 opens per day (every 2-3h during waking hours: hours 0,2,5,7,10,13 of each day).
    let mut last_ms = start_ms;
    for day in 0..7 {
        for (idx, h) in [0, 2, 5, 7, 10, 13].iter().enumerate() {
            let now_ms = start_ms + (day as i64) * 86_400_000 + (*h as i64) * 3_600_000;
            if now_ms > last_ms {
                clock.advance((now_ms - last_ms) as u64);
                last_ms = now_ms;
            }
            if idx == 1 || idx == 3 {
                transport.bump_attendance();
            }
            // 50% of opens are cold process restarts.
            if idx % 2 == 0 {
                core = boot_core(&fs, &clock, &transport, route, true);
            }
            core.app_shown(format!("show_{day}_{idx}"), true);
            let listener: Arc<dyn PageListener> = Arc::new(NoopPageListener);
            let w_att = core.clone().page_watch(
                format!("fg_att_{day}_{idx}"),
                PageId::Attendance,
                String::new(),
                listener.clone(),
            );
            block_on(w_att.wait_opened());
            w_att.stop();

            let w_tt = core.clone().page_watch(
                format!("fg_tt_{day}_{idx}"),
                PageId::Timetable,
                String::new(),
                listener.clone(),
            );
            block_on(w_tt.wait_opened());
            w_tt.stop();

            if idx == 2 {
                let w_cal = core.clone().page_watch(
                    format!("fg_cal_{day}"),
                    PageId::Calendar,
                    String::new(),
                    listener.clone(),
                );
                block_on(w_cal.wait_opened());
                w_cal.stop();

                let w_marks = core.clone().page_watch(
                    format!("fg_marks_{day}"),
                    PageId::Marks,
                    String::new(),
                    listener.clone(),
                );
                block_on(w_marks.wait_opened());
                w_marks.stop();
            }
            if idx == 4 {
                let _ = block_on(core.fetch_course_view(
                    format!("fg_cp_{day}"),
                    "C1".into(),
                    None,
                    false,
                ));
            }
            core.app_shown(format!("hide_{day}_{idx}"), false);
        }
    }

    transport.snapshot()
}

fn print_report(label: &str, snap: &(usize, usize, u64, u64, BTreeMap<String, EndpointStats>)) {
    let (reqs, n304, up, down, by_path) = snap;
    let total = up + down;
    println!("\n=== {label} ===");
    println!(
        "Total: {reqs} reqs ({n304} 304s) | Up: {:.1} KB | Down: {:.1} KB | TOTAL: {:.2} MB ({total} B)",
        *up as f64 / 1024.0,
        *down as f64 / 1024.0,
        total as f64 / (1024.0 * 1024.0),
    );
    let mut rows: Vec<_> = by_path.iter().collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.1.up_bytes + a.1.down_bytes));
    for (path, s) in rows {
        let tot = s.up_bytes + s.down_bytes;
        let pct = if total > 0 {
            (tot as f64 / total as f64) * 100.0
        } else {
            0.0
        };
        println!(
            "  {:52} {:4} reqs ({:3} 304) | {:8.1} KB ({:5.1}%)",
            path,
            s.requests,
            s.not_modified,
            tot as f64 / 1024.0,
            pct,
        );
    }
}

#[test]
fn bandwidth_7day_measurement() {
    let w1_direct = simulate_week_bg_plus_fg(ProxySimMode::Direct, Route::Direct);
    print_report(
        "Workload 1: 7d BG Sync (3h) + FG Active [Direct]",
        &w1_direct,
    );

    let w2_direct = simulate_week_fg_only(ProxySimMode::Direct, Route::Direct);
    print_report(
        "Workload 2: 7d FG Only (6x/day, 50% cold) [Direct]",
        &w2_direct,
    );

    let w1_proxy_br = simulate_week_bg_plus_fg(ProxySimMode::ProxyBrotliOnly, Route::Proxy);
    print_report(
        "Workload 3: 7d BG Sync + FG Active [Proxy Brotli Only]",
        &w1_proxy_br,
    );

    let w4_proxy_opt = simulate_week_bg_plus_fg(ProxySimMode::ProxyTrimEtagBrotli, Route::Proxy);
    print_report(
        "Workload 4: 7d BG Sync + FG Active [Proxy Trim + ETag/304 + Brotli]",
        &w4_proxy_opt,
    );

    let w5_fg_proxy_opt = simulate_week_fg_only(ProxySimMode::ProxyTrimEtagBrotli, Route::Proxy);
    print_report(
        "Workload 5: 7d FG Only [Proxy Trim + ETag/304 + Brotli]",
        &w5_fg_proxy_opt,
    );

    assert!(w1_direct.0 > 0);
    assert!(w2_direct.0 > 0);
    assert!(w1_proxy_br.0 > 0);
    assert!(w4_proxy_opt.0 > 0);
    assert!(
        w4_proxy_opt.1 > 0,
        "expected 304 Not Modified hits on Proxy"
    );
    assert!(w5_fg_proxy_opt.0 > 0);
}

#[test]
fn live_luau_marks_respect_scope_and_keep_identical_cache_on_both_routes() {
    use crate::sync::PageFetcher;
    use serde_json::{Value, json};
    use vmate_domain::client_config::WireClientConfig;
    let clock = Arc::new(ManualClock::at(1_800_000_000_000));
    let fs = Arc::new(InMemoryFs::new());
    let transport = MockVtopTransport::new(ProxySimMode::Direct);
    let core = boot_core(&fs, &clock, &transport, Route::Proxy, false);
    seed_initial_cache(&core, clock.now_ms() as u64 / 1000);
    let set = |mode: &str| {
        core.set_client_config_for_test(
            WireClientConfig::parse_value(
                json!({"schema":1,"killSwitches":[{"scope":"page:marks","mode":mode}]}),
            )
            .unwrap(),
        );
        assert_eq!(core.is_scope_paused("page:marks"), mode == "paused");
    };
    let fetch = || block_on(core.fetch_marks("pull".into(), String::new()));
    let kept = || core.read::<Value>("pages/AP2026271/marks.json").unwrap();
    set("paused");
    assert!(fetch().is_err());
    set("cache_only");
    assert!(fetch().is_err());
    assert_eq!(transport.snapshot().0, 0);
    set("route_direct");
    fetch().unwrap();
    let direct = kept();
    assert!(!direct["records"].as_array().unwrap().is_empty());
    assert!(
        transport
            .log
            .lock()
            .unwrap()
            .origins
            .last()
            .unwrap()
            .starts_with("https://vtop.")
    );
    core.set_route("choose".into(), Route::Direct).unwrap();
    set("route_proxy");
    fetch().unwrap();
    assert!(
        transport
            .log
            .lock()
            .unwrap()
            .origins
            .last()
            .unwrap()
            .starts_with("https://proxy.sim/")
    );
    assert_eq!(direct, kept());
    set("cache_only");
    fetch().unwrap();
    assert_eq!(transport.snapshot().0, 2);
    set("background_off");
    assert!(core.skip_background(Some(&PageId::Marks)));
    assert!(!core.skip_background(Some(&PageId::Attendance)));
    fetch().unwrap();
    assert_eq!(transport.snapshot().0, 3);

    let mut files = crate::pack::decode_pack_archive(crate::script::test_factory_pack()).unwrap();
    let entry = files.get_mut("vtop/marks.luau").unwrap();
    *entry = String::from_utf8(entry.clone())
        .unwrap()
        .replace(
            "parse = parse,",
            "parse = function() error('broken parser') end,",
        )
        .into_bytes();
    fs.write_raw(
        "/sim/packs/dev_override/pack.tar.gz",
        &crate::pack::encode_pack_archive(&files).unwrap(),
    );
    assert!(fetch().is_err());
    assert_eq!(direct, kept());
    let details = block_on(core.script_pack_details("inspect".into())).unwrap();
    assert_eq!(details.recent_errors[0].entry, "vtop/marks.luau");
    assert_eq!(details.recent_errors[0].error_kind, "parse_error");
}

#[test]
fn script_download_is_authenticated_and_confined_to_vtop_and_docs() {
    let clock = Arc::new(ManualClock::at(1_800_000_000_000));
    let fs = Arc::new(InMemoryFs::new());
    let transport = MockVtopTransport::new(ProxySimMode::Direct);
    let core = boot_core(&fs, &clock, &transport, Route::Direct, false);
    let get = |url: &str, name: &str| {
        block_on(core.download_script_file("get".into(), url.into(), name.into()))
    };
    for url in [
        "//example.org/a",
        "http://vtop.vitap.ac.in/vtop/a",
        "https://vtop.vitap.ac.in.evil/a",
        "https://vtop.vitap.ac.in@evil/a",
        "https://evil/a",
        "/vtop/../a",
        "/vtop/%2e%2e/a",
        "\\evil/a",
    ] {
        assert!(get(url, "a.pdf").is_err(), "{url}");
    }
    assert!(get("assignments/handout", "../index.json").is_err());
    assert!(get("assignments/redirect", "a.pdf").is_err());
    assert!(core.docs("docs".into()).is_empty());
    assert_eq!(transport.snapshot().0, 0);
    for url in [
        "assignments/handout",
        "https://vtop.vitap.ac.in/vtop/assignments/handout?id=1",
    ] {
        let id = get(url, "Unit 1.pdf").unwrap();
        let doc = core
            .docs("docs".into())
            .into_iter()
            .find(|d| d.id == id)
            .unwrap();
        assert_eq!(
            fs.read_raw(format!("/sim/docs/{}", doc.file)).unwrap(),
            b"%PDF-test"
        );
    }
}

#[test]
fn signed_pack_adds_a_watched_page_with_no_native_spec() {
    use crate::script_runtime::tests::{next, open_screen};
    use vmate_domain::pack_state::PackChannel;
    use vmate_domain::ui_ir::{ScriptPagePhase, UiEvent, UiNodeKind, UiOp};
    let clock = Arc::new(ManualClock::at(1_800_000_000_000));
    let fs = Arc::new(InMemoryFs::new());
    let transport = MockVtopTransport::new(ProxySimMode::Direct);
    let core = boot_core(&fs, &clock, &transport, Route::Direct, false);
    seed_initial_cache(&core, clock.now_ms() as u64 / 1000);
    let mut files = crate::pack::decode_pack_archive(crate::script::test_factory_pack()).unwrap();
    let toml = String::from_utf8(files["pack.toml"].clone())
        .unwrap()
        .replace("version = 1", "version = 2")
        + "\nscreen_assignments = \"screens/assignments.luau\"\n";
    files.insert("pack.toml".into(), toml.into_bytes());
    files.insert("vtop/da.luau".into(),br#"
        return page({name="da", title="Assignments", version=1,
            fetch=function(ctx) return ctx:post("/vtop/assignments", {{"_csrf",ctx.csrf}}).body end,
            parse=function(raw,args) return {label=html.word_text(raw), filter=args.filter or "all"} end})
    "#.to_vec());
    files.insert("screens/assignments.luau".into(),br#"
        return screen({id="assignments", title="Assignments", icon="chart-column", group="academics", pages={"da"},
            init=function() return {} end,
            update=function(state,event)
                if event.type=="action" then return state, {watch_page({page="da"})} end
                return state, {refresh_page({page="da", args={{key="filter",value="../course"}}})}
            end,
            view=function(_,ctx)
                local p=ctx.pages.da
                return ui.text({key="da",text=if p.status=="ready" then p.data.label .. ":" .. p.data.filter else p.status})
            end})
    "#.to_vec());
    let (ad, bytes) = crate::script::script_ota_tests::signed(2, PackChannel::Stable, &files);
    core.apply_staged_pack_bytes(&ad, &bytes).unwrap();
    let (id, rx) = open_screen(&core, "assignments");
    assert_eq!(
        next(&rx, id).page_statuses[0].phase,
        ScriptPagePhase::Loading
    );
    let expect = |want: &str| {
        loop {
            let frame = next(&rx, id);
            let status = &frame.page_statuses[0];
            assert_eq!(status.page, "da");
            assert_ne!(status.phase, ScriptPagePhase::Failed, "{status:?}");
            let rendered = frame.ops.iter().any(|op| {
                let UiOp::Put { node, .. } = op else {
                    return false;
                };
                matches!(&node.kind,UiNodeKind::Text{text,..} if text.ends_with(want))
            });
            if status.phase == ScriptPagePhase::Ready && rendered {
                assert_eq!(status.updated_at_ms, Some(clock.now_ms()));
                break;
            }
        }
    };
    expect("ok:all");
    core.send_ui_event("filter".into(), id, UiEvent::Refresh);
    expect("ok:../course");
    let requests = transport.snapshot().0;
    core.send_ui_event(
        "watch".into(),
        id,
        UiEvent::Action {
            action: vmate_domain::ui_ir::UiAction {
                name: "watch".into(),
                arg: None,
            },
        },
    );
    expect("ok:all");
    for (mode, phase) in [
        ("cache_only", ScriptPagePhase::CacheOnly),
        ("paused", ScriptPagePhase::Paused),
    ] {
        let config =
            serde_json::json!({"schema":1,"killSwitches":[{"scope":"page:da","mode":mode}]});
        core.set_client_config_for_test(
            vmate_domain::client_config::WireClientConfig::parse_value(config).unwrap(),
        );
        loop {
            let frame = next(&rx, id);
            if frame.page_statuses[0].phase == phase {
                assert!(frame.page_statuses[0].notice.is_some());
                assert!(frame.ops.is_empty());
                break;
            }
        }
    }
    assert_eq!(transport.snapshot().0, requests);
    let folder = core.cache.join("script_pages/da");
    let entries = core.shared.fs.list_dir(&folder).unwrap();
    assert_eq!(entries.len(), 2);
    for entry in entries {
        let key = entry.name.to_str().unwrap().strip_suffix(".json").unwrap();
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|c| c.is_ascii_hexdigit()));
    }
    core.unmount_screen(id);
    core.sign_out_here("out");
    assert!(!core.shared.fs.exists(&folder));
}

#[test]
fn every_live_read_uses_its_luau_machine_even_if_native_build_is_unusable() {
    use vtop_client::spec::{self, PageSpec, Query};
    let clock = Arc::new(ManualClock::at(1_800_000_000_000));
    let fs = Arc::new(InMemoryFs::new());
    let transport = MockVtopTransport::new(ProxySimMode::Direct);
    let core = boot_core(&fs, &clock, &transport, Route::Direct, false);
    struct Check<'a>(&'a Core);
    impl spec::Visit for Check<'_> {
        fn page<T: serde::Serialize + serde::de::DeserializeOwned + Send + 'static>(
            &mut self,
            spec: &'static PageSpec<T>,
        ) {
            let args: Vec<_> = spec
                .args
                .iter()
                .map(|&arg| {
                    (
                        arg,
                        match arg {
                            "date" => "01/01/2026",
                            "course_type" => "ETH",
                            _ => "AP2026271000123",
                        },
                    )
                })
                .collect();
            let query = Query {
                semester: Some("AP2026271"),
                args: &args,
            };
            let scripted = PageSpec::<T> {
                build: |_| panic!("native parser fallback"),
                ..*spec
            };
            let result = block_on(async {
                let slot = self.0.current().unwrap();
                let session = slot.read().await;
                self.0.fetch_live(&session.client, &scripted, &query).await
            });
            if let Err(error) = result {
                panic!("{}: {error:?}", spec.name);
            }
        }
    }
    spec::each(&mut Check(&core));
}
