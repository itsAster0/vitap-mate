//! One phone on a simulated runtime and disk, with a VTOP and a VITian in memory.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;
use vitian_proto::crypto::{aes_decrypt, aes_encrypt};
use vtop_client::client::{HopFuture, HopResponse, Transport};

use super::*;
use crate::runtime::{ManualClock, Runtime};
use crate::store::fs::{FileSystem, Fs, InMemoryFs};
use crate::{
    ATTENDANCE, Account, SELECTED, SecretBox, SecretError, SecretOpen, SecretPort, Session,
    TIMETABLE, host,
};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::source_plan::VTOP_OUTAGE_SKIP_S;

const DIR: &str = "/sim/vitian";
const USER: &str = "RAHULK";
const REGNO: &str = "23BCE0001";
const SEM: &str = "AP2026271";
const PAST: &str = "AP2025264";
const COURSE: &str = "AM_CSE4007_00100";
const NOW: i64 = 1_780_000_000;

#[derive(Default, Clone, Copy, PartialEq)]
enum Vtop {
    #[default]
    Live,
    Expired,
    Down,
}

#[derive(Default)]
struct State {
    vtop: Vtop,
    /// VTOP's next sign-in wants a code.
    vtop_otp: bool,
    /// What VTOP names the student who signs in.
    regno: String,
    /// VTOP's paths asked, and how many of those were sign-ins.
    vtop_asked: Vec<String>,
    logins: usize,
    vitian_down: bool,
    vitian_expired: bool,
    /// VITian's requests: the operation, its JSON and its `S-API-KEY`.
    vitian: Vec<(String, Value, String)>,
    /// `submitOtp` waits for this.
    hold: Option<async_channel::Receiver<()>>,
}

#[derive(Default)]
struct Net(Mutex<State>);

impl fmt::Debug for Net {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Net")
    }
}

impl Net {
    fn set(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.0.lock().unwrap());
    }

    fn logins(&self) -> usize {
        self.0.lock().unwrap().logins
    }

    /// The VITian operations asked since the last call.
    fn vitian(&self) -> Vec<String> {
        let asked = std::mem::take(&mut self.0.lock().unwrap().vitian);
        asked.into_iter().map(|(name, ..)| name).collect()
    }

    fn vtop(&self, hop: Hop) -> Result<HopResponse, TransportError> {
        let state = &mut *self.0.lock().unwrap();
        let path = hop.url.strip_prefix("https://vtop.vitap.ac.in").unwrap();
        let path = path.split('?').next().unwrap().to_owned();
        state.vtop_asked.push(path.clone());
        if state.vtop == Vtop::Down {
            return Err(TransportError::Connect("down".into()));
        }
        let cookie: Vec<(String, String)> =
            vec![("set-cookie".into(), "JSESSIONID=S1; Path=/".into())];
        let home = format!(
            r#"<html><input name="_csrf" value="c"><input type="hidden" name="authorizedIDX" value="{}"></html>"#,
            state.regno
        );
        let page = |body: &str| {
            let body = body.as_bytes().to_vec();
            Ok(HopResponse::whole(
                200,
                cookie.clone(),
                hop.url.clone(),
                body,
            ))
        };
        match path.as_str() {
            "/vtop/open/page" => page(r#"<html><input name="_csrf" value="c"></html>"#),
            "/vtop/prelogin/setup" => page(crate::vopr_tests::captcha_prelogin_html()),
            "/vtop/login" if hop.method == "POST" => {
                state.logins += 1;
                if state.vtop_otp {
                    let url = "https://vtop.vitap.ac.in/vtop/login/error".into();
                    let body = br#"<html><input name="_csrf" value="c">OTP sent to your registered email.</html>"#;
                    return Ok(HopResponse::whole(200, cookie.clone(), url, body.to_vec()));
                }
                state.vtop = Vtop::Live;
                page(&home)
            }
            _ if state.vtop == Vtop::Expired => Ok(HopResponse::whole(
                302,
                vec![(
                    "location".into(),
                    "https://vtop.vitap.ac.in/vtop/login".into(),
                )],
                hop.url,
                Vec::new(),
            )),
            "/vtop/content" => page(&home),
            "/vtop/processViewStudentAttendance" => page(include_str!(
                "../../../../vtop-proto/tests/fixtures/attendance.html"
            )),
            "/vtop/processViewTimeTable" => page(include_str!(
                "../../../../vtop-proto/tests/fixtures/timetable.html"
            )),
            "/vtop/examinations/doStudentMarkView" => page(include_str!(
                "../../../../vtop-proto/tests/fixtures/marks.html"
            )),
            _ => page("<html></html>"),
        }
    }

    async fn college(&self, hop: Hop) -> Result<HopResponse, TransportError> {
        assert_eq!(hop.method, "POST");
        let key = hop.headers.iter().find(|(name, _)| name == "S-API-KEY");
        let key = key.unwrap().1.clone();
        let mut body: Value = serde_json::from_slice(&hop.body).unwrap();
        if let Some(sealed) = body.get("encData") {
            body = serde_json::from_str(&aes_decrypt(sealed.as_str().unwrap()).unwrap()).unwrap();
        }
        let mut name = hop.url.rsplit('/').next().unwrap().to_owned();
        if name == "appLogin" {
            name = body["encryption"].as_str().unwrap().to_owned();
        } else {
            assert!(hop.url.starts_with(&format!("{VITIAN_ORIGIN}api/vitian/")));
            assert_eq!((key.as_str(), &body["applNo"]), ("api-key-1", &json!("77")));
        }
        let (down, expired, hold) = {
            let mut state = self.0.lock().unwrap();
            state.vitian.push((name.clone(), body.clone(), key));
            (state.vitian_down, state.vitian_expired, state.hold.clone())
        };
        if name == "submitOtp"
            && let Some(hold) = hold
        {
            let _ = hold.recv().await;
        }
        if down && !hop.url.ends_with("appLogin") {
            return Err(TransportError::Connect("vitian down".into()));
        }
        let answer = if expired && !hop.url.ends_with("appLogin") {
            json!({"expireFlag": true})
        } else {
            vitian_answer(&name, &body)
        };
        let body = aes_encrypt(&answer.to_string()).unwrap().into_bytes();
        Ok(HopResponse::whole(200, Vec::new(), hop.url, body))
    }
}

impl Transport for Net {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        Box::pin(async move {
            if hop.url.starts_with(VITIAN_ORIGIN) {
                self.college(hop).await
            } else {
                self.vtop(hop)
            }
        })
    }
}

fn vitian_answer(name: &str, body: &Value) -> Value {
    let class = format!("{SEM}000055");
    match name {
        "login" => json!({"result": "1", "regNo": REGNO, "studentApplicationNumber": 77,
                          "otpMsg": "OTP sent"}),
        "submitOtp" if body["otpText"] == "123456" && body["userName"] == REGNO => {
            json!({"result": "1", "regNo": REGNO, "data": "api-key-1", "urlPath": "api/vitian/"})
        }
        "submitOtp" => json!({"result": ""}),
        "getSemesterList" => json!({"semesterList": [
            {"semesterSubId": "AP2026272", "semesterDescription": "Winter Semester 2026-27"},
            {"semesterSubId": SEM, "semesterDescription": "Fall"}]}),
        "attendanceView" => json!({"viewAttendanceCal": [{
            "semesterSubId": SEM, "classGroupId": "ALL03", "courseId": COURSE,
            "courseCode": "CSE4007", "courseTitle": "Image Processing", "courseType": "ETH",
            "classId": class, "slotName": "B2+TB2", "attendanceSlot": "B2+TB2", "patternId": 11,
            "totalStudentUnits": 24, "totalUnits": 39, "attendancePercentage": 62}]}),
        "studentRegisteredCourse" => json!({"coursePage": [{
            "semesterSubId": SEM, "classId": class, "courseCode": "CSE4007",
            "courseTitle": "Image Processing", "courseType": "ETH", "roomNumber": "CB - 315",
            "empName": "Asha K Rao"}]}),
        "acadAttendanceCalculator" => {
            assert_eq!(
                (&body["classId"], &body["patternId"]),
                (&json!(class), &json!(11))
            );
            json!({"attendanceDetail": [{"attendanceDate": "10-11-2026", "attendanceDay": "TUE",
                "attendanceSlot": "B2", "classTime": "04:00 PM - 04:50 PM",
                "attendanceStatus": "A"}]})
        }
        "allDayTimetable" => json!({"timeTable": {"TUE": [{
            "semesterSubId": SEM, "classId": class, "courseTitle": "Image Processing",
            "courseType": "ETH", "classStartTime": "04:00 PM", "classEndTime": "04:50 PM",
            "roomNumber": "CB - 316", "slotName": "B2+TB2"}]}}),
        "activeSemMarkView" => json!({"Fall": [{
            "semesterSubId": SEM, "courseCode": "CSE4007", "courseTitle": "Image Processing",
            "courseType": "ETH", "slotName": "B2+TB2", "studentMarkList": []}]}),
        "examScheduleView" => json!({"FAT": [{
            "courseCode": "CSE4007", "courseTitle": "Image Processing", "courseType": "ETH",
            "classId": class, "slot": "B2+TB2", "examDate": "19-Nov-2026", "examSession": "FN1",
            "examTime": "10:00 AM - 01:00 PM", "venue": "CB-504", "seatNo": "30/R1C6/09:30 AM"}]}),
        "proctorDetail" => json!({"employeeId": 10001, "firstName": "A Mentor"}),
        "proctorMessage" => json!({"proctorMessage": null}),
        "resendOtp" | "logOut" => json!({"result": "1"}),
        other => panic!("unexpected VITian call {other}"),
    }
}

/// Seals by flipping every byte and counts `vitian_session` Keystore opens.
#[derive(Default)]
struct Keystore {
    vitian_opens: AtomicUsize,
}

impl Keystore {
    fn vitian_opens(&self) -> usize {
        self.vitian_opens.load(Ordering::SeqCst)
    }
}

impl SecretPort for Keystore {
    fn seal(&self, _alias: String, plain: Vec<u8>) -> Result<Vec<u8>, SecretError> {
        Ok(plain.into_iter().map(|b| !b).collect())
    }

    fn open(&self, alias: String, sealed: Vec<u8>) -> SecretOpen {
        if alias == SECRET_NAME {
            self.vitian_opens.fetch_add(1, Ordering::SeqCst);
        }
        SecretOpen::Opened {
            plain: sealed.into_iter().map(|b| !b).collect(),
        }
    }
}

struct Phone {
    core: Arc<Core>,
    runtime: Arc<Runtime>,
    clock: Arc<ManualClock>,
    fs: Arc<InMemoryFs>,
    net: Arc<Net>,
    keystore: Arc<Keystore>,
}

impl Phone {
    /// `fs` as the last run of the app left it, before background warmup runs.
    fn boot_unwarmed(fs: Arc<InMemoryFs>, net: Arc<Net>) -> Self {
        let clock = Arc::new(ManualClock::at(NOW * 1000));
        let runtime = Arc::new(Runtime::simulated(clock.clone()));
        let disk: Arc<dyn FileSystem> = fs.clone();
        let mut shared = Shared::for_sim(disk.clone(), runtime.clone());
        let keystore = Arc::new(Keystore::default());
        let secrets: Arc<dyn SecretPort> = keystore.clone();
        shared.http = Some(net.clone());
        shared.cipher = Some(host::password_cipher(secrets.clone()));
        shared.secrets = Some(host::secret_box_with_fs(
            secrets,
            DIR.into(),
            Fs::new(disk.clone()),
        ));
        let core = Core::open_with_fs_and_runtime(DIR, DIR, disk, runtime.clone(), shared).unwrap();
        core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
        Self {
            core,
            runtime,
            clock,
            fs,
            net,
            keystore,
        }
    }

    /// `fs` as the last run of the app left it, with deferred warmup completed.
    fn boot(fs: Arc<InMemoryFs>, net: Arc<Net>) -> Self {
        let phone = Self::boot_unwarmed(fs, net);
        phone.core.warm_vitian();
        phone
    }

    /// Signed in to VTOP as `username`, whose regno is `regno`, with [`SEM`] picked.
    fn signed_in(username: &'static str, regno: &str) -> Self {
        let phone = Self::boot(Arc::new(InMemoryFs::new()), Arc::default());
        phone.net.set(|net| net.regno = regno.into());
        phone.sign_in(username);
        let semesters: SemesterData = serde_json::from_str(include_str!(
            "../../../../vtop-proto/tests/fixtures/semesters.expected.json"
        ))
        .unwrap();
        phone.core.write(SEMESTERS, &semesters);
        phone.core.write(SELECTED, &SEM.to_owned());
        phone.net.set(|net| net.logins = 0);
        phone
    }

    /// [`Phone::signed_in`] and linked to VITian.
    fn linked() -> Self {
        let phone = Self::signed_in(USER, REGNO);
        phone.run(|core| async move { core.vitian_connect("f".into()).await.unwrap() });
        phone.submit("123456").unwrap();
        phone.net.vitian();
        phone
    }

    fn sign_in(&self, username: &'static str) {
        self.run(move |core| async move {
            core.sign_in("f".into(), username.into(), "pw".into())
                .await
                .unwrap()
        });
    }

    fn submit(&self, code: &'static str) -> Result<(), CoreError> {
        self.run(move |core| async move { core.vitian_submit_otp("f".into(), code.into()).await })
    }

    /// Runs `work` to its end, moving the clock along for what sleeps.
    fn run<T: Send + 'static, F: Future<Output = T> + Send + 'static>(
        &self,
        work: impl FnOnce(Arc<Core>) -> F,
    ) -> T {
        let done = Arc::new(Mutex::new(None));
        let (out, work) = (done.clone(), work(self.core.clone()));
        let _task = self.runtime.spawn("test", async move {
            let value = work.await;
            *out.lock().unwrap() = Some(value);
        });
        self.runtime.step_all();
        for _ in 0..2000 {
            let value = done.lock().unwrap().take();
            if let Some(value) = value {
                return value;
            }
            self.runtime.advance_and_step(50);
        }
        panic!("not done");
    }

    fn attendance(&self) -> AttendanceData {
        self.run(|core| async move { core.fetch(&spec::ATTENDANCE, None, &[]).await })
            .unwrap()
    }

    fn marks(&self, semester: &'static str) -> Result<MarksData, CoreError> {
        self.run(
            move |core| async move { core.fetch_in(PageId::Marks, &spec::MARKS, semester).await },
        )
    }

    /// As the shell shows it, which is as it is.
    fn backup(&self) -> VitianBackup {
        let shown = self.core.events.shell.view().vitian.clone();
        assert_eq!(shown, self.core.vitian_backup());
        shown
    }

    fn has(&self, file: &str) -> bool {
        self.fs.exists(&Path::new(DIR).join(file))
    }
}

#[test]
fn offered_only_when_the_username_is_not_the_regno() {
    let same = Phone::signed_in(REGNO, REGNO);
    assert_eq!(same.backup(), VitianBackup::default());
    let refused = same.run(|core| async move { core.vitian_connect("f".into()).await });
    assert!(matches!(refused, Err(CoreError::Other { .. })));

    let other = Phone::signed_in(USER, REGNO);
    assert!(other.backup().available);

    // The demo account, over the same saved student.
    let demo = Account {
        username: demo::USERNAME.into(),
        password: "pw".into(),
        registration_number: Some(REGNO.into()),
    };
    other
        .core
        .install(Session::new(demo, &other.core.shared).unwrap());
    assert!(!other.backup().available);
    let refused = other.run(|core| async move { core.vitian_connect("f".into()).await });
    assert_eq!(refused, Err(demo::unavailable()));
    assert!(same.net.vitian().is_empty() && other.net.vitian().is_empty());
}

#[test]
fn off_until_linked_and_when_turned_off() {
    let phone = Phone::signed_in(USER, REGNO);
    let backup = phone.backup();
    assert!(!backup.enabled && backup.status == VitianStatus::Disconnected);
    phone.net.set(|net| net.vtop = Vtop::Expired);
    phone.attendance();
    assert_eq!((phone.net.logins(), phone.net.vitian()), (1, vec![]));

    let phone = Phone::linked();
    for enabled in [false, true] {
        phone
            .run(move |core| async move { core.vitian_set_enabled("f".into(), enabled).await })
            .unwrap();
        let backup = phone.backup();
        assert_eq!(backup.enabled, enabled);
        assert_eq!(backup.status, VitianStatus::Connected { linked_at: NOW });
        // The choice outlives a restart.
        let again = Phone::boot(phone.fs.clone(), phone.net.clone());
        assert_eq!(again.backup().enabled, enabled);
        phone.net.set(|net| net.vtop = Vtop::Expired);
        phone.attendance();
        assert_eq!(phone.net.logins(), 1, "enabled: {enabled}");
        assert_eq!(phone.net.vitian().is_empty(), !enabled);
    }
}

#[test]
fn link_restart_and_disconnect() {
    let phone = Phone::signed_in(USER, REGNO);
    phone.run(|core| async move { core.vitian_connect("f".into()).await.unwrap() });
    let waiting = VitianStatus::AwaitingOtp {
        issued_at: NOW.unsigned_abs(),
        message: "OTP sent".into(),
    };
    assert_eq!(phone.backup().status, waiting);
    assert!(!phone.has(FILE));

    let wrong = phone.submit("000000");
    assert!(matches!(
        wrong,
        Err(CoreError::OtpRejected {
            kind: OtpRejection::Wrong,
            ..
        })
    ));
    assert_eq!(phone.backup().status, waiting);
    phone.clock.advance(60_000);
    phone.run(|core| async move { core.vitian_resend_otp("f".into()).await.unwrap() });
    assert!(matches!(
        phone.backup().status,
        VitianStatus::AwaitingOtp { issued_at, .. } if issued_at == NOW.unsigned_abs() + 60
    ));
    phone.submit("123456").unwrap();
    {
        let sent = phone.net.0.lock().unwrap();
        let [(_, login, _), (_, _, _), (_, resend, _), (_, submit, key)] = &sent.vitian[..] else {
            panic!("{:?}", sent.vitian)
        };
        assert_eq!((&submit["userName"], key.as_str()), (&json!(REGNO), ""));
        assert_eq!(resend["userName"], REGNO);
        let token = login["fcmToken"].as_str().unwrap();
        assert!(token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(submit["fcmToken"], token);
    }
    let linked = VitianStatus::Connected {
        linked_at: NOW + 60,
    };
    assert!(phone.backup().is_active() && phone.backup().status == linked);
    let sealed = phone.fs.read_bytes(&Path::new(DIR).join(FILE)).unwrap();
    assert!(!String::from_utf8_lossy(&sealed).contains("api-key-1"));

    // Linking again and giving up keeps the link.
    phone.run(|core| async move { core.vitian_connect("f".into()).await.unwrap() });
    assert!(!phone.backup().is_active());
    phone.core.vitian_cancel_otp("f".into());
    assert_eq!(phone.backup().status, linked);
    assert!(matches!(
        phone.submit("123456"),
        Err(CoreError::Other { .. })
    ));

    let phone = Phone::boot(phone.fs.clone(), phone.net.clone());
    assert!(phone.backup().is_active());
    phone.net.vitian();
    phone.run(|core| async move { core.vitian_disconnect("f".into()).await });
    assert_eq!(phone.net.vitian(), ["logOut"]);
    assert!(!phone.has(FILE));
    let backup = phone.backup();
    assert!(backup.available && !backup.enabled);
    assert_eq!(backup.status, VitianStatus::Disconnected);
}

#[test]
fn a_live_vtop_session_comes_first() {
    let phone = Phone::linked();
    phone.attendance();
    assert_eq!((phone.net.logins(), phone.net.vitian()), (0, vec![]));
    assert_eq!(phone.backup().last_used_at, None);
}

#[test]
fn an_expired_vtop_session_needs_no_sign_in() {
    let phone = Phone::linked();
    let core = &phone.core;
    let timetable = json!({"semester_id": SEM, "update_time": 1, "courses": [], "slots": [{
        "serial": "1", "day": "TUE", "slot": "B2", "course_code": "CSE4007", "course_type": "ETH",
        "room_no": "315", "block": "CB ALL", "start_time": "16:00", "end_time": "16:50",
        "name": "Image Processing", "kind": "Theory", "faculty": "Asha K Rao - SENSE"}]});
    core.make_folder_of(&format!("{PAGES}/{SEM}/{TIMETABLE}"));
    core.write(
        &format!("{PAGES}/{SEM}/{TIMETABLE}"),
        &serde_json::from_value::<TimetableData>(timetable).unwrap(),
    );
    phone.net.set(|net| {
        net.vtop = Vtop::Expired;
        net.vtop_otp = true;
    });

    // The class history first: it finds its ids by itself, then keeps them.
    for asked in [
        &["attendanceView", "acadAttendanceCalculator"][..],
        &["acadAttendanceCalculator"],
    ] {
        let history = phone.run(|core| async move {
            let args = [("course_id", COURSE), ("course_type", "ETH")];
            core.fetch(
                &spec::FULL_ATTENDANCE,
                Some("attendance_detail/x.json"),
                &args,
            )
            .await
        });
        assert_eq!(history.unwrap().records[0].status, "Absent");
        assert_eq!(phone.net.vitian(), asked);
    }
    phone.net.set(|net| net.vtop_asked.clear());
    assert!(phone.has(&format!("{PAGES}/{SEM}/{META}")));

    let attendance = phone.attendance();
    assert_eq!(attendance.records[0].faculty_detail, "Asha K Rao");
    assert!(phone.has(&format!("{PAGES}/{SEM}/{ATTENDANCE}")));
    assert_eq!(phone.marks(SEM).unwrap().records[0].faculity, "Asha K Rao");
    let (exams, timetable, mentor, semesters) = phone.run(|core| async move {
        let mentor = Some(format!("{PAGES}/{}", spec::MENTOR.file));
        (
            core.fetch(&spec::EXAM_SCHEDULE, None, &[]).await.unwrap(),
            core.fetch(&spec::TIMETABLE, None, &[]).await.unwrap(),
            core.saved(&spec::MENTOR, None, &[], mentor).await.unwrap(),
            core.fetch_semesters("f".into()).await.unwrap(),
        )
    });
    assert_eq!(exams.exams[0].records[0].seat_no, "30");
    // VTOP's label, VITian's new room.
    let slot = &timetable.slots[0];
    assert_eq!((&*slot.slot, &*slot.room_no), ("B2", "316"));
    assert_eq!(mentor.details[0].value, "10001");
    // The new semester first; those VITian leaves out, and the pick, stay.
    let ids: Vec<_> = semesters.items.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["AP2026272", SEM, PAST, "AP2025261"]);
    assert_eq!(semesters.selected.as_deref(), Some(SEM));

    assert_eq!(phone.net.logins(), 0);
    let shown = phone.core.events.shell.history();
    assert!(shown.iter().all(|view| view.otp.is_none()));
    assert!(phone.backup().last_used_at.is_some());
    // VTOP heard only the first request.
    assert!(phone.net.0.lock().unwrap().vtop_asked.is_empty());
}

#[test]
fn what_vitian_lacks_comes_from_vtop() {
    // Another semester's marks, and a timetable without a saved one to go by.
    let phone = Phone::linked();
    phone.net.set(|net| net.vtop = Vtop::Expired);
    phone.marks(PAST).unwrap();
    assert_eq!(phone.net.logins(), 1);
    assert_eq!(phone.net.vitian(), ["activeSemMarkView"]);
    // That sign-in puts VTOP first again.
    phone.attendance();
    assert_eq!((phone.net.logins(), phone.net.vitian()), (1, vec![]));

    phone.net.set(|net| net.vtop = Vtop::Expired);
    phone
        .run(|core| async move { core.fetch(&spec::TIMETABLE, None, &[]).await })
        .unwrap();
    assert_eq!((phone.net.logins(), phone.net.vitian()), (2, vec![]));
}

#[test]
fn wrapped_and_vtops_own_pages_never_ask_vitian() {
    let phone = Phone::linked();
    phone.net.set(|net| net.vtop = Vtop::Expired);
    phone
        .run(|core| async move { core.fetch_wrapped_previous("f".into()).await })
        .unwrap();
    assert_eq!((phone.net.logins(), phone.net.vitian()), (1, vec![]));

    for page in 0..4 {
        phone.net.set(|net| {
            net.vtop = Vtop::Expired;
            net.logins = 0;
        });
        // Their blank test pages may not parse; what was asked is the point.
        phone.run(move |core| async move {
            match page {
                0 => drop(
                    core.page(&spec::BIOMETRIC, None, &[("date", "10/11/2026")])
                        .await,
                ),
                1 => drop(core.page(&spec::PROFILE, None, &[]).await),
                2 => drop(core.page(&spec::GENERAL_OUTING, None, &[]).await),
                _ => drop(core.page(&spec::GRADES, Some(SEM), &[]).await),
            }
        });
        assert_eq!(
            (phone.net.logins(), phone.net.vitian()),
            (1, vec![]),
            "{page}"
        );
    }
}

#[test]
fn an_expired_link_shows_and_vtop_answers() {
    let phone = Phone::linked();
    phone.net.set(|net| {
        net.vtop = Vtop::Expired;
        net.vitian_expired = true;
    });
    phone.marks(SEM).unwrap();
    assert_eq!(phone.net.logins(), 1);
    assert_eq!(phone.net.vitian(), ["activeSemMarkView"]);
    let backup = phone.backup();
    assert_eq!(backup.status, VitianStatus::Expired { linked_at: NOW });
    assert!(backup.enabled);
    // Not asked again until linked again.
    phone.net.set(|net| net.vtop = Vtop::Expired);
    phone.marks(SEM).unwrap();
    assert_eq!((phone.net.logins(), phone.net.vitian()), (2, vec![]));

    // Expiry survives a restart so the shell can ask the student to renew without another 401.
    let restarted = Phone::boot(phone.fs.clone(), phone.net.clone());
    let after_restart = restarted.backup();
    assert_eq!(
        after_restart.status,
        VitianStatus::Expired { linked_at: NOW }
    );
    assert!(after_restart.enabled);
    assert!(!after_restart.is_active());
    restarted.net.set(|net| net.vtop = Vtop::Expired);
    restarted.marks(SEM).unwrap();
    assert_eq!(restarted.net.vitian(), Vec::<String>::new());

    // Disconnecting an already-expired link skips the redundant logOut call.
    restarted.run(|core| async move { core.vitian_disconnect("f".into()).await });
    assert_eq!(restarted.net.vitian(), Vec::<String>::new());
    assert_eq!(restarted.backup().status, VitianStatus::Disconnected);
}

#[test]
fn a_vtop_outage_skips_vtop_for_a_while() {
    let phone = Phone::linked();
    phone.net.set(|net| net.vtop = Vtop::Down);
    phone.attendance();
    let asked = |phone: &Phone| std::mem::take(&mut phone.net.0.lock().unwrap().vtop_asked);
    assert!(!asked(&phone).is_empty());
    phone.attendance();
    assert!(asked(&phone).is_empty());
    phone.net.vitian();

    phone.net.set(|net| net.vtop = Vtop::Live);
    phone
        .clock
        .advance(VTOP_OUTAGE_SKIP_S.unsigned_abs() * 1000);
    phone.attendance();
    assert_eq!((phone.net.logins(), phone.net.vitian()), (0, vec![]));
}

/// An open VTOP sign-in is left alone: a request would end it.
#[test]
fn an_open_vtop_otp_is_not_disturbed() {
    let phone = Phone::linked();
    let slot = phone.core.current().unwrap();
    slot.try_write().unwrap().begin_otp("Enter OTP".into(), 100);
    phone.net.set(|net| net.vtop_asked.clear());
    phone.attendance();
    assert!(phone.net.0.lock().unwrap().vtop_asked.is_empty());
    assert!(slot.try_read().unwrap().is_awaiting_otp());
}

#[test]
fn the_link_leaves_with_the_student() {
    let phone = Phone::linked();
    phone.net.set(|net| net.vtop = Vtop::Expired);
    phone.attendance();
    assert!(phone.has(FILE) && phone.has(&format!("{PAGES}/{SEM}/{META}")));
    phone.net.vitian();
    phone.run(|core| async move { core.sign_out("f".into(), false).await });
    assert_eq!(phone.net.vitian(), ["logOut"]);
    assert!(!phone.has(FILE) && !phone.has(PAGES));
    assert_eq!(phone.backup(), VitianBackup::default());
    assert_eq!(phone.core.shared.vitian().plan, SourcePlan::new());

    // Another student signs in over the linked one.
    let phone = Phone::linked();
    phone.net.set(|net| net.regno = "23BCE0002".into());
    phone.sign_in("MEERAP");
    phone
        .core
        .set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
    assert!(!phone.has(FILE));
    let backup = phone.backup();
    assert!(backup.available && !backup.enabled);
    assert_eq!(backup.status, VitianStatus::Disconnected);
    assert_eq!(phone.core.shared.vitian().plan.last_vitian_at(), None);
}

/// A code accepted after the student left links nobody.
#[test]
fn a_sign_out_while_linking_wins() {
    let phone = Phone::signed_in(USER, REGNO);
    phone.run(|core| async move { core.vitian_connect("f".into()).await.unwrap() });
    let (open, hold) = async_channel::bounded::<()>(1);
    phone.net.set(|net| net.hold = Some(hold));
    let core = phone.core.clone();
    let linking = phone.runtime.spawn("link", async move {
        core.vitian_submit_otp("f".into(), "123456".into()).await
    });
    phone.runtime.step_all();
    phone.core.sign_out_here("f");
    drop(open);
    assert_eq!(phone.run(|_| linking), Err(CoreError::NotSignedIn));
    assert!(!phone.has(FILE));
    assert!(phone.core.shared.vitian().link.is_none());
}

/// A link left on disk by another student (a removal that failed) is not used.
#[test]
fn another_students_link_is_not_used() {
    let phone = Phone::signed_in(USER, REGNO);
    let link: HashMap<&str, Value> = HashMap::from([
        ("reg_no", json!("23BCE0002")),
        ("appl_no", json!("78")),
        ("url_path", json!("api/vitian/")),
        ("api_key", json!("k")),
        ("fcm_token", json!("t")),
        ("linked_at", json!(1)),
        ("enabled", json!(true)),
    ]);
    let secrets: Arc<dyn SecretBox> = phone.core.shared.secrets.clone().unwrap();
    let sealed = secrets.seal(SECRET_NAME.into(), serde_json::to_vec(&link).unwrap());
    assert!(sealed.is_ok());
    let phone = Phone::boot(phone.fs.clone(), phone.net.clone());
    assert_eq!(phone.backup().status, VitianStatus::Disconnected);
    assert!(phone.backup().available && !phone.backup().is_active());
}

#[test]
fn open_defers_vitian_keystore_decrypt_to_background_warmup() {
    let linked = Phone::linked();
    let restarted = Phone::boot_unwarmed(linked.fs.clone(), linked.net.clone());
    // Cold open must not decrypt `vitian_session.sealed` synchronously.
    assert_eq!(restarted.keystore.vitian_opens(), 0);
    let before = restarted.core.events.shell.view().vitian.clone();
    assert!(before.available && !before.enabled);
    assert_eq!(before.status, VitianStatus::Disconnected);

    // `follow_account` -> `admit_account` moves `AppPhase` to Ready first, then schedules warmup.
    restarted.core.clone().follow_account("boot".into());
    restarted.runtime.step_all();
    assert_eq!(restarted.keystore.vitian_opens(), 1);
    let after = restarted.backup();
    assert!(after.is_active());
    assert_eq!(after.status, VitianStatus::Connected { linked_at: NOW });
}

#[test]
fn re_sign_in_after_signed_out_boot_warms_existing_vitian_session() {
    let linked = Phone::linked();
    // Simulate a restored install where `account.json` has no usable password (so `Core::open`
    // starts signed out), while `vitian_session.sealed` for the same student remains on disk.
    let account_path = Path::new(DIR).join(crate::ACCOUNT);
    let mut stored: Value =
        serde_json::from_slice(&linked.fs.read_bytes(&account_path).unwrap()).unwrap();
    stored.as_object_mut().unwrap().remove("sealed");
    stored.as_object_mut().unwrap().remove("password");
    linked
        .fs
        .write_atomic(&account_path, &serde_json::to_vec(&stored).unwrap())
        .unwrap();

    let restarted = Phone::boot_unwarmed(linked.fs.clone(), linked.net.clone());
    assert_eq!(restarted.keystore.vitian_opens(), 0);
    // Signing back into the same student keeps `vitian_session.sealed` and schedules warmup via
    // `account_changed()`.
    restarted.sign_in(USER);
    restarted.runtime.step_all();
    assert_eq!(restarted.keystore.vitian_opens(), 1);
    let after = restarted.backup();
    assert!(after.is_active());
    assert_eq!(after.status, VitianStatus::Connected { linked_at: NOW });
}

#[test]
fn both_vtop_and_vitian_down_does_not_retry_vtop() {
    let phone = Phone::linked();
    phone.net.set(|net| {
        net.vtop = Vtop::Down;
        net.vitian_down = true;
        net.vtop_asked.clear();
    });
    let result = phone.run(|core| async move { core.fetch(&spec::ATTENDANCE, None, &[]).await });
    assert!(result.is_err());
    let vtop_asked = phone.net.0.lock().unwrap().vtop_asked.clone();
    // One `VtopClient::fetch` (initial + 1 transport retry = 2 hops); no second VTOP fetch after
    // VITian fails (which would make 4 hops).
    assert_eq!(
        vtop_asked.len(),
        2,
        "VTOP retried after VITian failed: {vtop_asked:?}"
    );
    assert!(!phone.net.vitian().is_empty());
}

#[test]
fn both_vtop_and_vitian_expired_skips_redundant_pre_relogin_vtop_request() {
    let phone = Phone::linked();
    phone.net.set(|net| {
        net.vtop = Vtop::Expired;
        net.vitian_expired = true;
        net.vtop_asked.clear();
    });
    phone.attendance();
    let vtop_asked = phone.net.0.lock().unwrap().vtop_asked.clone();
    let attendance_hits = vtop_asked
        .iter()
        .filter(|path| path.as_str() == "/vtop/processViewStudentAttendance")
        .count();
    // Once before VITian fallback (302) and once after relogin (200); no wasted pre-relogin probe.
    assert_eq!(attendance_hits, 2, "unexpected VTOP calls: {vtop_asked:?}");
    assert_eq!(phone.net.logins(), 1);
    assert_eq!(
        phone.backup().status,
        VitianStatus::Expired { linked_at: NOW }
    );
}

#[test]
fn multi_page_vitian_sweep_caches_registered_courses_and_throttles_shell_pushes() {
    let phone = Phone::linked();
    let timetable = json!({"semester_id": SEM, "update_time": 1, "courses": [], "slots": [{
        "serial": "1", "day": "TUE", "slot": "B2", "course_code": "CSE4007", "course_type": "ETH",
        "room_no": "316", "block": "CB ALL", "start_time": "16:00", "end_time": "16:50",
        "name": "Image Processing", "kind": "Theory", "faculty": "Asha K Rao - SENSE"}]});
    phone
        .core
        .make_folder_of(&format!("{PAGES}/{SEM}/{TIMETABLE}"));
    phone.core.write(
        &format!("{PAGES}/{SEM}/{TIMETABLE}"),
        &serde_json::from_value::<TimetableData>(timetable).unwrap(),
    );
    phone.net.set(|net| net.vtop = Vtop::Expired);
    phone.net.vitian();

    let shell_before = phone.core.events.shell.history().len();
    let attendance = phone.attendance();
    assert_eq!(attendance.records[0].faculty_detail, "Asha K Rao");
    phone.clock.advance(2_000);
    let timetable = phone
        .run(|core| async move { core.fetch(&spec::TIMETABLE, None, &[]).await })
        .unwrap();
    assert_eq!(timetable.slots[0].room_no, "316");
    phone.clock.advance(2_000);
    let marks = phone.marks(SEM).unwrap();
    assert_eq!(marks.records[0].faculity, "Asha K Rao");

    let shell_pushes = phone.core.events.shell.history().len() - shell_before;
    assert_eq!(
        shell_pushes, 1,
        "expected 1 throttled ShellView push within 60s"
    );
    assert_eq!(phone.backup().last_used_at, Some(NOW));

    let vitian_calls = phone.net.vitian();
    let registered_calls = vitian_calls
        .iter()
        .filter(|name| name.as_str() == "studentRegisteredCourse")
        .count();
    assert_eq!(
        registered_calls, 1,
        "expected studentRegisteredCourse once across 3-page sweep: {vitian_calls:?}"
    );

    // Past the 60s window: both the course cache and ShellView throttle refresh.
    phone.clock.advance(60_000);
    let shell_before = phone.core.events.shell.history().len();
    phone.attendance();
    assert_eq!(phone.core.events.shell.history().len() - shell_before, 1);
    assert_eq!(phone.backup().last_used_at, Some(NOW + 64));
    let vitian_calls = phone.net.vitian();
    assert!(
        vitian_calls
            .iter()
            .any(|name| name.as_str() == "studentRegisteredCourse"),
        "expected studentRegisteredCourse refresh after 60s TTL: {vitian_calls:?}"
    );
}

/// A kill-switch pauses VTOP, not the backup: VITian still answers, without one VTOP request,
/// until the backup itself is paused too.
#[test]
fn a_paused_vtop_page_comes_from_vitian_until_the_backup_is_paused() {
    let phone = Phone::linked();
    let rules = |scopes: &[&str]| {
        let switches: Vec<Value> = scopes.iter().map(|s| json!({ "scope": s })).collect();
        vmate_domain::client_config::WireClientConfig::parse_value(
            json!({ "schema": 1, "killSwitches": switches }),
        )
        .unwrap()
    };
    phone
        .core
        .set_client_config_for_test(rules(&["page:attendance"]));
    phone.net.set(|net| net.vtop_asked.clear());
    phone.attendance();
    assert!(!phone.net.vitian().is_empty());
    assert!(phone.net.0.lock().unwrap().vtop_asked.is_empty());

    phone
        .core
        .set_client_config_for_test(rules(&["page:attendance", "vitian_backup"]));
    let refused = phone.run(|core| async move { core.fetch(&spec::ATTENDANCE, None, &[]).await });
    assert!(
        matches!(refused, Err(CoreError::FeaturePaused { ref scope, .. }) if scope == "page:attendance")
    );
    assert!(phone.net.vitian().is_empty());
    assert!(phone.net.0.lock().unwrap().vtop_asked.is_empty());
}

#[test]
fn backup_first_uses_a_link_even_with_a_healthy_vtop_session() {
    let phone = Phone::linked();
    phone.net.set(|net| net.vtop_asked.clear());
    phone.core.set_client_config_for_test(
        vmate_domain::client_config::WireClientConfig::parse_value(
            json!({"schema":1,"killSwitches":[{"scope":"page:attendance","mode":"backup_first"}]}),
        )
        .unwrap(),
    );
    phone.attendance();
    assert!(!phone.net.vitian().is_empty());
    assert!(phone.net.0.lock().unwrap().vtop_asked.is_empty());
}
