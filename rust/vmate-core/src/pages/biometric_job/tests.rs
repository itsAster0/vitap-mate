use std::collections::VecDeque;
use std::fs;
use std::sync::{Arc, Mutex};

use vtop_client::SessionState;
use vtop_client::types::{AcademicCalendarData, BiometricData, CalendarEntry};

use super::*;
use crate::host::NetPort;
use crate::remote::account_proof::{ProofFrame, ProofOpened};
use crate::runtime::{Clock, ManualClock};
use crate::transport::{Header, HttpRequest, HttpResponse, NetTransport, TransportError};
use crate::{Account, Session, Shared};
use vmate_domain::policy::problem::ProblemKind;
use vmate_domain::policy::settings_rows::SettingChange;

const SEM: &str = "AP2024253";
/// 2026-07-10.
const DAY0: i32 = 20_644;

struct ScriptedHttp {
    replies: Mutex<VecDeque<Result<HttpResponse, TransportError>>>,
    calls: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl NetPort for ScriptedHttp {
    async fn http_send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        self.calls.lock().unwrap().push(request.url.clone());
        self.replies.lock().unwrap().pop_front().unwrap_or_else(|| {
            Err(TransportError::Connect {
                reason: "offline".into(),
            })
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
        Err(TransportError::Other {
            reason: "unused".into(),
        })
    }
    async fn proof_ws_send(&self, _id: u64, _frame: ProofFrame) -> Result<(), TransportError> {
        Err(TransportError::Other {
            reason: "unused".into(),
        })
    }
    async fn proof_ws_receive(&self, _id: u64) -> Result<Option<ProofFrame>, TransportError> {
        Ok(None)
    }
    fn proof_ws_shutdown(&self, _id: u64) {}
}

fn bio_html() -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: Vec::new(),
        url: "https://vtop.vitap.ac.in/vtop/processViewBiometricDetails".into(),
        body: br#"<table><tr><th>S.No</th><th>Date</th><th>In Time</th><th>Location</th></tr>
            <tr><td>1</td><td>10/07/2026</td><td>09:00:00</td><td>AB1-FACE-IN-1</td></tr></table>"#
            .to_vec(),
        saved_size: None,
    }
}

fn setup(
    name: &str,
    class_days_dates: &[u32],
    replies: Vec<Result<HttpResponse, TransportError>>,
) -> (Core, ManualClock, Arc<ScriptedHttp>) {
    let dir = std::env::temp_dir().join(format!("vmate-core-biojob-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(PAGES).join(SEM)).unwrap();
    fs::create_dir_all(dir.join(PAGES).join(vtop_client::spec::BIOMETRIC.file)).unwrap();

    let clock = ManualClock::default();
    // Set clock to 2026-07-20 12:00 IST (well after July 10..15).
    let now_s = i64::from(DAY0 + 10) * 86_400;
    clock.advance((now_s * 1000) as u64);

    let http = Arc::new(ScriptedHttp {
        replies: Mutex::new(replies.into()),
        calls: Mutex::new(Vec::new()),
    });
    let shared = Shared {
        http: Some(Arc::new(NetTransport(http.clone()))),
        ..Shared::default()
    };
    let core = Core::for_test_with_clock(&dir, shared, Arc::new(clock.clone()));
    // Install a signed-in session logged in just now so ensure_fresh_session does not re-login.
    let account = Account {
        username: "22BCE0001".into(),
        password: "pw".into(),
        registration_number: Some("22BCE0001".into()),
    };
    let session = Session::new(account, &core.shared).unwrap();
    session
        .client
        .resume_session(&SessionState {
            cookies: "JSESSIONID=live".into(),
            csrf_token: Some("csrf".into()),
            registration_number: Some("22BCE0001".into()),
            otp_issued_at: None,
            logged_in_at: Some(core.shared.unix_now().unsigned_abs()),
        })
        .unwrap();
    core.install(session);

    // Set batch size = 1 and gap = 0 for deterministic per-day tests.
    core.settings.set(SettingChange::Tunable {
        key: TunableKey::CampusFetchAtOnce,
        value: Some(1),
    });
    core.settings.set(SettingChange::Tunable {
        key: TunableKey::CampusFetchGap,
        value: Some(0),
    });

    let calendar = AcademicCalendarData {
        semester_id: SEM.into(),
        entries: class_days_dates
            .iter()
            .map(|&d| CalendarEntry {
                date: format!("2026-07-{d:02}"),
                kind: "Instructional Day".into(),
                group: "General (Semester)".into(),
                note: String::new(),
            })
            .collect(),
        update_time: 1_700_000_000,
    };
    core.write(&format!("{PAGES}/{SEM}/{CALENDAR}"), &calendar);
    (core, clock, http)
}

#[test]
fn windows_cover_the_days_in_fourteen_day_ranges() {
    assert_eq!(windows(&[]), Vec::<(i32, i32)>::new());
    assert_eq!(windows(&[100]), vec![(100, 113)]);
    assert_eq!(
        windows(&[113, 100, 114, 127, 100]),
        vec![(100, 113), (114, 127)]
    );
    assert_eq!(windows(&[100, 105, 200]), vec![(100, 113), (200, 213)]);
    let many: Vec<i32> = (0..120).collect();
    assert_eq!(windows(&many).len(), 9);
}

#[test]
fn progress_resets_the_stalls_and_the_fifth_stall_gives_up() {
    assert_eq!(biometric_after_stall(3, 4), BiometricStallNext::Rerun);
    assert_eq!(biometric_after_stall(0, 0), BiometricStallNext::Retry);
    assert_eq!(biometric_after_stall(0, 3), BiometricStallNext::Retry);
    assert_eq!(biometric_after_stall(0, 4), BiometricStallNext::GiveUp);
}

#[tokio::test]
async fn skips_complete_days() {
    // July 10 (DAY0) and July 11 (DAY0 + 1). Mark July 10 as complete in cache.
    let (core, _clock, http) = setup("skips-complete", &[10, 11], vec![Ok(bio_html())]);
    let completed_at = (i64::from(DAY0 + 2) * 86_400) as u64;
    core.write(
        &format!("{PAGES}/{}/{DAY0}.json", vtop_client::spec::BIOMETRIC.file),
        &BiometricData {
            records: Vec::new(),
            requested_date: "10/07/2026".into(),
            update_time: completed_at,
        },
    );

    let step = core.biometric_step("f".into(), SEM.into(), 60_000).await;
    assert_eq!(step, BiometricStep::Done { fetched: 1 });
    assert_eq!(http.calls.lock().unwrap().len(), 1);
}

/// Polls `future` to completion, advancing `clock` by 500 ms whenever it suspends on a
/// `ManualClock` timer (such as `VtopClient`'s connect-retry backoff).
async fn drive<F: Future>(clock: &ManualClock, future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    loop {
        if let Some(output) = futures_lite::future::poll_once(&mut future).await {
            return output;
        }
        clock.advance(500);
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn more_after_partial_drop() {
    // July 10 succeeds, July 11 drops with Connect error -> More { fetched: 1 }.
    let (core, clock, _http) = setup(
        "partial-drop",
        &[10, 11],
        vec![
            Ok(bio_html()),
            Err(TransportError::Connect {
                reason: "reset".into(),
            }),
        ],
    );
    let before_ms = clock.now_ms();
    let step = drive(&clock, core.biometric_step("f".into(), SEM.into(), 60_000)).await;
    assert_eq!(step, BiometricStep::More { fetched: 1 });
    assert!(
        clock.now_ms() > before_ms,
        "VtopClient connect retry should sleep on ManualClock"
    );
}

#[tokio::test]
async fn failed_only_when_nothing_fetched() {
    // July 10 drops immediately -> Failed { fetched: 0, kind: Offline }.
    let (core, clock, _http) = setup(
        "nothing-fetched",
        &[10, 11],
        vec![Err(TransportError::Connect {
            reason: "offline".into(),
        })],
    );
    let step = drive(&clock, core.biometric_step("f".into(), SEM.into(), 60_000)).await;
    match step {
        BiometricStep::Failed { problem, fetched } => {
            assert_eq!(fetched, 0);
            assert_eq!(problem.kind, ProblemKind::Offline);
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

struct Seen(Mutex<Vec<(u32, u32)>>);

impl BiometricProgress for Seen {
    fn on_progress(&self, done: u32, total: u32) {
        self.0.lock().unwrap().push((done, total));
    }
}

#[tokio::test]
async fn a_run_hands_over_after_a_drop_and_retries_when_nothing_came() {
    let drop = Err(TransportError::Connect {
        reason: "reset".into(),
    });
    let (core, clock, _http) = setup("run-drop", &[10, 11], vec![Ok(bio_html()), drop]);
    let seen = Arc::new(Seen(Mutex::new(Vec::new())));
    let end = drive(
        &clock,
        core.biometric_run("f".into(), SEM.into(), 0, 0, seen.clone()),
    )
    .await;
    let rerun = BiometricRun::Rerun {
        delay_secs: BACKOFF_SECS,
    };
    assert_eq!((end.outcome, end.done, end.total), (rerun, 1, 2));
    assert_eq!(seen.0.lock().unwrap().last(), Some(&(1, 2)));

    let (core, clock, _http) = setup("run-stall", &[10, 11], Vec::new());
    let end = drive(
        &clock,
        core.biometric_run("f".into(), SEM.into(), 2, 0, seen),
    )
    .await;
    assert_eq!(end.outcome, BiometricRun::Retry);
}
