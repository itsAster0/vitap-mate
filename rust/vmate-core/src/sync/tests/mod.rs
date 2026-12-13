//! Port of Kotlin's `VtopSyncTest`, and runs over a fake source on a manual clock.

mod activity;
mod bandwidth;
mod flight;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use futures::FutureExt;
use futures::future::BoxFuture;
use futures_lite::future::block_on;

use super::{
    BIOMETRIC_RETRY_MS, HISTORY_RETRY_MS, PageFetcher, Schedule, SyncPage, SyncSource,
    biometric_days, histories_refresh_on, next_after,
};
use crate::Core;
use crate::events::Events;
use crate::runtime::{Clock, ManualClock, Runtime};
use vmate_domain::activity::SyncKind;
use vmate_domain::activity::SyncOutcome;
use vmate_domain::activity::SyncResult;
use vmate_domain::policy::page_state::{PageData, PageId};
use vmate_domain::policy::problem::{CoreError, Problem};
use vmate_domain::policy::queue::RunKey;
use vmate_domain::policy::settings_rows::{SettingChange, Settings, TunableKey};
use vmate_domain::policy::sync_health::{PauseReason, SyncHealth};

fn page_key(page: PageId, semester: Option<&str>) -> RunKey {
    RunKey::Page {
        page,
        item: String::new(),
        semester: semester.map(str::to_owned),
    }
}

fn ap1(page: PageId) -> RunKey {
    page_key(page, Some("AP1"))
}

fn ap2(page: PageId) -> RunKey {
    page_key(page, Some("AP2"))
}

#[test]
fn biometric_days_picks_the_newest_incomplete_days_with_today() {
    let set = |days: &[i32]| days.iter().copied().collect::<HashSet<_>>();
    assert_eq!(vec![100, 98, 96], biometric_days(100, &set(&[99, 97]), 3));
    let mut all: Vec<i32> = (87..=99).collect();
    all.push(100);
    assert_eq!(vec![100], biometric_days(100, &set(&all), 3));
    assert_eq!(
        vec![100, 99, 98, 97, 96, 95, 94],
        biometric_days(100, &HashSet::new(), 7)
    );
    let mut most: Vec<i32> = (88..=99).collect();
    most.push(86);
    assert_eq!(vec![100, 87], biometric_days(100, &set(&most), 3));
    assert_eq!(Vec::<i32>::new(), biometric_days(100, &HashSet::new(), 0));
}

#[test]
fn next_after_takes_courses_in_turn() {
    let ids: Vec<String> = ["a", "b", "c"].map(String::from).into();
    assert_eq!(Some("a".into()), next_after(&ids, None));
    assert_eq!(Some("b".into()), next_after(&ids, Some("a")));
    assert_eq!(Some("a".into()), next_after(&ids, Some("c")));
    assert_eq!(Some("a".into()), next_after(&ids, Some("gone")));
    assert_eq!(None, next_after(&[], Some("a")));
}

#[test]
fn page_keys_match_page_watch_format() {
    let lab = lab("keys");
    let history = SyncPage::Page(PageId::AttendanceDetail, "CSE1001/TH".into());
    assert_eq!("history.CSE1001/TH", history.id());
    assert_eq!(
        "attendance_detail/CSE1001/TH/null",
        history.key(&lab.core).to_string()
    );
    assert_eq!(
        "biometric/20000/null",
        SyncPage::Page(PageId::Biometric, "20000".into())
            .key(&lab.core)
            .to_string()
    );
    assert_eq!(
        "attendance//null",
        SyncPage::of(PageId::Attendance).key(&lab.core).to_string()
    );
    assert_eq!(
        "grades/AP1/null",
        SyncPage::Page(PageId::Grades, "AP1".into())
            .key(&lab.core)
            .to_string()
    );
    assert_eq!(
        "coursepage//null",
        SyncPage::of(PageId::CoursePage).key(&lab.core).to_string()
    );
    assert_eq!(
        "coursepage_course/c1//0/null",
        SyncPage::course_files(&lab.core, "c1")
            .key(&lab.core)
            .to_string()
    );
    lab.core
        .settings
        .set(SettingChange::CalculatedInsights { value: true });
    assert_eq!(
        "coursepage_course/c1//1/null",
        SyncPage::course_files(&lab.core, "c1")
            .key(&lab.core)
            .to_string()
    );
    assert_eq!(
        "outing/general/null",
        SyncPage::Page(PageId::GeneralOuting, "general".into())
            .key(&lab.core)
            .to_string()
    );
    assert_eq!(
        "outing/weekend/null",
        SyncPage::Page(PageId::WeekendOuting, "weekend".into())
            .key(&lab.core)
            .to_string()
    );
    assert_eq!(
        "outing/vacation/null",
        SyncPage::Page(PageId::VacationOuting, "vacation".into())
            .key(&lab.core)
            .to_string()
    );
    assert_eq!(
        "semesters//null",
        SyncPage::Semesters.key(&lab.core).to_string()
    );

    // With a selected semester on disk, keys carry that semester.
    std::fs::write(
        lab.core.at(crate::SEMESTERS),
        r#"{"semesters":[{"id":"AP1","name":"Fall 2026"}],"update_time":1}"#,
    )
    .unwrap();
    lab.core.select_semester("f".into(), "AP1".into()).unwrap();
    assert_eq!(
        "attendance_detail/CSE1001/TH/AP1",
        history.key(&lab.core).to_string()
    );
    assert_eq!(
        "attendance//AP1",
        SyncPage::of(PageId::Attendance).key(&lab.core).to_string()
    );
    assert_eq!(
        "grades/AP1/AP1",
        SyncPage::Page(PageId::Grades, "AP1".into())
            .key(&lab.core)
            .to_string()
    );
}

/// What a fake page does when fetched.
#[derive(Clone)]
enum Answer {
    Fail(CoreError),
    /// Never answers.
    Hang,
    /// Signals `entered` and waits until `release` closes.
    Gate(async_channel::Sender<()>, async_channel::Receiver<()>),
}

#[derive(Default)]
struct FakeState {
    answers: HashMap<String, Answer>,
    /// Pages that want the OTP until one is accepted.
    otp_pages: HashSet<String>,
    fetched: Vec<String>,
    /// Whether each fetch's flow was unattended when it ran.
    unattended: Vec<bool>,
    cancelled_otp: u32,
    pending_outings: [bool; 3],
    cached_at: HashMap<String, i64>,
}

#[derive(Clone)]
struct Fake {
    state: Arc<Mutex<FakeState>>,
    accepted: Arc<AtomicBool>,
    events: Arc<Events>,
    /// OTP asks; each accepts the code when `gives`.
    asked: Arc<AtomicU32>,
    gives: bool,
}

impl Fake {
    fn answer(&self, page: &str, answer: Answer) {
        self.state
            .lock()
            .unwrap()
            .answers
            .insert(page.into(), answer);
    }

    fn fetched(&self) -> Vec<String> {
        self.state.lock().unwrap().fetched.clone()
    }
}

impl SyncSource for Fake {
    fn fetch(&self, flow: String, page: SyncPage) -> BoxFuture<'static, Result<(), CoreError>> {
        let id = page.id();
        let mut state = self.state.lock().unwrap();
        state.unattended.push(self.events.is_flow_unattended(&flow));
        if state.otp_pages.contains(&id) && !self.accepted.load(Ordering::SeqCst) {
            return futures::future::ready(Err(CoreError::OtpRequired {
                reason: "otp".into(),
                issued_at: Some(1),
            }))
            .boxed();
        }
        let answer = state.answers.get(&id).cloned();
        state.fetched.push(id);
        match answer {
            None => futures::future::ready(Ok(())).boxed(),
            Some(Answer::Fail(error)) => futures::future::ready(Err(error)).boxed(),
            Some(Answer::Hang) => futures::future::pending().boxed(),
            Some(Answer::Gate(entered, release)) => async move {
                let _ = entered.send(()).await;
                let _ = release.recv().await;
                Ok(())
            }
            .boxed(),
        }
    }

    fn read_semesters(&self, _flow: &str) -> Option<String> {
        Some("AP1".into())
    }

    fn mismatched(&self, _flow: &str) -> Vec<String> {
        vec!["CSE1001".into()]
    }

    fn complete_days(&self, _flow: &str, _from: i32, _to: i32) -> HashSet<i32> {
        HashSet::new()
    }

    fn course_ids(&self, _flow: &str) -> Vec<String> {
        vec!["c1".into(), "c2".into()]
    }

    fn pending_outing(&self, _flow: &str) -> bool {
        self.state
            .lock()
            .unwrap()
            .pending_outings
            .into_iter()
            .any(|p| p)
    }

    fn pending_outings(&self, _flow: &str) -> [bool; 3] {
        self.state.lock().unwrap().pending_outings
    }

    fn cached_at(&self, _flow: &str, page: &SyncPage) -> Option<i64> {
        self.state
            .lock()
            .unwrap()
            .cached_at
            .get(&page.id())
            .copied()
    }

    fn cancel_otp(&self, _flow: String) -> BoxFuture<'static, ()> {
        self.state.lock().unwrap().cancelled_otp += 1;
        futures::future::ready(()).boxed()
    }

    fn otp(
        &self,
        _flow: String,
        _kind: SyncKind,
        _issued_at: Option<u64>,
    ) -> BoxFuture<'static, bool> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.gives {
            self.accepted.store(true, Ordering::SeqCst);
        }
        futures::future::ready(self.gives).boxed()
    }
}

struct Lab {
    core: Arc<Core>,
    clock: ManualClock,
    fake: Fake,
}

fn lab(name: &str) -> Lab {
    let dir = std::env::temp_dir().join(format!("vmate-core-sync-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let clock = ManualClock::default();
    let core = Core::for_test(&dir);
    let runtime = Arc::new(Runtime::new(Arc::new(clock.clone())));
    let (events, schedule) = crate::events::wired_on(runtime, core.settings.clone());
    // One biometric day a run keeps the page lists short.
    core.settings.set(SettingChange::Tunable {
        key: TunableKey::SyncBiometricDays,
        value: Some(1),
    });
    let fake = Fake {
        state: Arc::default(),
        accepted: Arc::default(),
        events: events.clone(),
        asked: Arc::default(),
        gives: true,
    };
    Lab {
        core: Core {
            events,
            schedule,
            ..core
        }
        .into_arc(),
        clock,
        fake,
    }
}

impl Lab {
    /// The fake, with the OTP given or not.
    fn otp(&self, gives: bool) -> Fake {
        Fake {
            gives,
            ..self.fake.clone()
        }
    }

    fn sync(&self, kind: SyncKind, timeout: Option<u64>, otp: Fake) -> SyncResult {
        block_on(
            self.core
                .clone()
                .sync_with("f.sync".into(), kind, timeout, Arc::new(otp)),
        )
    }

    /// [`Lab::sync`] on its own thread, to act on it meanwhile.
    fn spawn(
        &self,
        kind: SyncKind,
        timeout: Option<u64>,
        otp: Fake,
    ) -> std::thread::JoinHandle<SyncResult> {
        let core = self.core.clone();
        std::thread::spawn(move || {
            block_on(core.sync_with("f.sync".into(), kind, timeout, Arc::new(otp)))
        })
    }

    /// Waits until `key` holds a lane.
    fn wait_running(&self, key: &RunKey) {
        let watch = self.core.schedule.flight.watch_running();
        while !self.core.schedule.flight.is_running(key) {
            let _ = block_on(watch.recv());
        }
    }
}

#[test]
fn background_runs_in_order_with_one_course() {
    let lab = lab("order");
    // Fetches start when a lane frees; with several lanes their order is a thread race.
    lab.core.settings.set(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    let result = lab.sync(SyncKind::Background, None, lab.otp(true));
    assert_eq!(SyncOutcome::Done, result.outcome);
    let fetched = lab.fake.fetched();
    assert_eq!(
        &fetched[..3],
        ["semesters", "attendance", "history.CSE1001"]
    );
    assert!(fetched.contains(&"grades".to_owned()), "{fetched:?}");
    assert!(fetched.contains(&"course_files".to_owned()), "{fetched:?}");
    assert!(!fetched.contains(&"profile".to_owned()), "{fetched:?}");
    assert!(
        !fetched.contains(&"general_outing".to_owned()),
        "{fetched:?}"
    );
    assert_eq!(result.fetched as usize, fetched.len());
    assert_eq!(Some("c1".into()), lab.core.settings().sync_course);
    lab.sync(SyncKind::Background, None, lab.otp(true));
    assert_eq!(Some("c2".into()), lab.core.settings().sync_course);
}

#[test]
fn fetch_all_adds_the_rest() {
    let lab = lab("all");
    let result = lab.sync(SyncKind::FetchAll, None, lab.otp(true));
    assert_eq!(SyncOutcome::Done, result.outcome);
    let fetched = lab.fake.fetched();
    for page in [
        "profile",
        "course_page",
        "general_outing",
        "weekend_outing",
        "vacation_outing",
    ] {
        assert!(fetched.contains(&page.to_owned()), "{page}: {fetched:?}");
    }
    assert!(!fetched.contains(&"course_files".to_owned()));
}

#[test]
fn otp_asked_once_for_many_pages() {
    let lab = lab("otp-once");
    {
        let mut state = lab.fake.state.lock().unwrap();
        for page in ["timetable", "marks", "exams", "calendar"] {
            state.otp_pages.insert(page.into());
        }
    }
    let result = lab.sync(SyncKind::FetchAll, None, lab.otp(true));
    assert_eq!(SyncOutcome::Done, result.outcome);
    assert_eq!(1, lab.fake.asked.load(Ordering::SeqCst));
    assert_eq!(0, result.failed);
    for page in ["timetable", "marks", "exams", "calendar"] {
        assert!(lab.fake.fetched().contains(&page.to_owned()), "{page}");
    }
}

#[test]
fn rejected_password_stops_whole_run() {
    let lab = lab("rejected");
    lab.fake
        .answer("attendance", Answer::Fail(CoreError::InvalidCredentials));
    let result = lab.sync(SyncKind::Background, None, lab.otp(true));
    assert_eq!(SyncOutcome::Rejected, result.outcome);
    assert_eq!(vec!["semesters", "attendance"], lab.fake.fetched());
    assert_eq!(
        SyncHealth::Paused {
            reason: PauseReason::PasswordRejected
        },
        lab.core.sync_health()
    );
}

#[test]
fn stop_at_otp_cancels_pending_otp() {
    let lab = lab("otp-stop");
    lab.fake
        .state
        .lock()
        .unwrap()
        .otp_pages
        .insert("semesters".into());
    let result = lab.sync(SyncKind::FetchAll, None, lab.otp(false));
    assert_eq!(SyncOutcome::StoppedAtOtp, result.outcome);
    assert_eq!(1, lab.fake.asked.load(Ordering::SeqCst));
    assert_eq!(1, lab.fake.state.lock().unwrap().cancelled_otp);
    assert!(lab.fake.fetched().is_empty());
}

#[test]
fn page_timeout_counts_failed_and_continues() {
    let lab = lab("timeout");
    lab.fake.answer("marks", Answer::Hang);
    let running = lab.spawn(SyncKind::Background, Some(20_000), lab.otp(true));
    lab.clock.wait_for_sleepers(1);
    lab.clock.advance(20_000);
    let result = running.join().unwrap();
    assert_eq!(SyncOutcome::Done, result.outcome);
    assert_eq!(1, result.failed);
    assert_eq!(lab.fake.fetched().len() as u32 - 1, result.fetched);
    assert!(lab.fake.fetched().contains(&"timetable".to_owned()));
}

#[test]
fn background_never_prompts() {
    let lab = lab("unattended");
    lab.sync(SyncKind::Background, None, lab.otp(true));
    let seen = std::mem::take(&mut lab.fake.state.lock().unwrap().unattended);
    assert!(!seen.is_empty() && seen.iter().all(|u| *u), "{seen:?}");
    assert!(!lab.core.events.is_flow_unattended("f.sync"));
    lab.sync(SyncKind::FetchAll, None, lab.otp(true));
    let seen = std::mem::take(&mut lab.fake.state.lock().unwrap().unattended);
    assert!(seen.iter().all(|u| !*u), "{seen:?}");
}

#[test]
fn sign_out_mid_sync_cancels() {
    let lab = lab("sign-out");
    lab.fake.answer("attendance", Answer::Hang);
    let running = lab.spawn(SyncKind::FetchAll, None, lab.otp(true));
    lab.wait_running(&lab.core.run_key(PageId::Attendance, ""));
    lab.core.schedule.cancel_all();
    let result = running.join().unwrap();
    assert_eq!(SyncOutcome::Cancelled, result.outcome);
    assert_eq!(1, result.fetched);
}

#[test]
fn sync_joins_in_flight_page_fetch_without_second_request() {
    let lab = lab("join-flight");
    let att_key = lab.core.run_key(PageId::Attendance, "");
    let (release, hold) = async_channel::bounded::<()>(1);
    let held = lab.core.schedule.flight.start(
        att_key.clone(),
        "f.watch",
        crate::sync::RunOpts::default(),
        async move {
            let _ = hold.recv().await;
            Ok(())
        },
    );
    let joined = lab.core.schedule.flight.watch_joined(&att_key);
    let running = lab.spawn(SyncKind::Background, None, lab.otp(true));
    block_on(joined.recv()).unwrap();
    release.close();
    block_on(held.result).unwrap();
    let result = running.join().unwrap();
    assert_eq!(SyncOutcome::Done, result.outcome);
    assert!(
        !lab.fake.fetched().contains(&"attendance".to_owned()),
        "sync should have joined the in-flight attendance fetch: {:?}",
        lab.fake.fetched()
    );
}

#[test]
fn fetch_all_second_caller_joins_running_one_and_shows_it() {
    let lab = lab("fetch-all-join");
    let running = || lab.core.events.shell.view().fetch_all_running;
    assert!(!running());
    // Works even with a single page-fetch lane: RunKey::FetchAll must not occupy a lane.
    lab.core.settings.set(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    let (entered_tx, entered_rx) = async_channel::bounded(1);
    let (release_tx, release_rx) = async_channel::bounded(1);
    lab.fake
        .answer("attendance", Answer::Gate(entered_tx, release_rx));
    let joined = lab.core.schedule.flight.watch_joined(&RunKey::FetchAll);
    let first = lab.spawn(SyncKind::FetchAll, None, lab.otp(true));
    block_on(entered_rx.recv()).unwrap();
    let second = lab.spawn(SyncKind::FetchAll, None, lab.otp(true));
    block_on(joined.recv()).unwrap();
    assert!(running());
    release_tx.close();

    let r1 = first.join().unwrap();
    let r2 = second.join().unwrap();
    assert_eq!(r1, r2);
    assert_eq!(r1.outcome, SyncOutcome::Done);
    assert_eq!(
        lab.fake
            .fetched()
            .iter()
            .filter(|p| p.as_str() == "attendance")
            .count(),
        1
    );
    assert!(!running());
}

#[test]
fn histories_respect_tries_window_and_forget_on_sign_out() {
    struct FakeHistoryFetcher {
        schedule: Schedule,
        calls: AtomicU32,
    }
    impl PageFetcher for FakeHistoryFetcher {
        fn schedule(&self) -> &Schedule {
            &self.schedule
        }
        fn settings(&self) -> Settings {
            Settings::default()
        }
        fn selected_semester(&self) -> Option<String> {
            None
        }
        fn on_screen(&self) -> bool {
            false
        }
        fn resumed(&self) -> async_channel::Receiver<()> {
            async_channel::bounded(1).1
        }
        fn mark_unattended(&self, _flow: &str, _on: bool) {}
        fn report_background_problem(&self, _problem: Problem) {}
        fn cached_page(&self, _page: &PageId, _item: &str, _flow: &str) -> Option<PageData> {
            None
        }
        fn fetch_page(
            self: Arc<Self>,
            _page: PageId,
            _item: &str,
            _flow: String,
        ) -> BoxFuture<'static, Result<PageData, CoreError>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            futures::future::ready(Ok(PageData {
                updated_at: 1,
                count: None,
            }))
            .boxed()
        }
    }

    let clock = ManualClock::default();
    let runtime = Arc::new(Runtime::new(Arc::new(clock.clone())));
    let fake = Arc::new(FakeHistoryFetcher {
        schedule: Schedule::with_settings(runtime, Arc::new(|_| {}), Arc::new(Settings::default)),
        calls: AtomicU32::new(0),
    });
    let fetcher: Arc<dyn PageFetcher> = fake.clone();
    let sem = Some("AP1".to_owned());
    let arrived = block_on(histories_refresh_on(
        &fetcher,
        "f1".into(),
        "attendance".into(),
        sem.clone(),
        vec!["CSE1001.theory".into()],
    ));
    assert_eq!(arrived, vec!["CSE1001.theory"]);
    assert_eq!(fake.calls.load(Ordering::SeqCst), 1);

    // Within 15 min: skipped by Tries.
    clock.advance((HISTORY_RETRY_MS - 1) as u64);
    let skipped = block_on(histories_refresh_on(
        &fetcher,
        "f2".into(),
        "attendance".into(),
        sem.clone(),
        vec!["CSE1001.theory".into()],
    ));
    assert!(skipped.is_empty());
    assert_eq!(fake.calls.load(Ordering::SeqCst), 1);

    // Past 15 min: runs again.
    clock.advance(1);
    let again = block_on(histories_refresh_on(
        &fetcher,
        "f3".into(),
        "attendance".into(),
        sem.clone(),
        vec!["CSE1001.theory".into()],
    ));
    assert_eq!(again, vec!["CSE1001.theory"]);
    assert_eq!(fake.calls.load(Ordering::SeqCst), 2);

    // Sign-out clears Tries, so an immediate call runs again.
    fake.schedule.cancel_all();
    let after_cancel = block_on(histories_refresh_on(
        &fetcher,
        "f4".into(),
        "attendance".into(),
        sem,
        vec!["CSE1001.theory".into()],
    ));
    assert_eq!(after_cancel, vec!["CSE1001.theory"]);
    assert_eq!(fake.calls.load(Ordering::SeqCst), 3);
}

#[test]
fn background_done_clears_a_pause() {
    let lab = lab("health");
    lab.core.change_sync_health("f", |_| SyncHealth::Paused {
        reason: PauseReason::NoCode,
    });
    lab.sync(SyncKind::Background, None, lab.otp(true));
    assert_eq!(SyncHealth::OK, lab.core.sync_health());
}

#[test]
fn fetch_all_over_the_core_runs_on_one_lane() {
    let clock = ManualClock::default();
    let (core, vtop) = crate::test_vtop::signed_in("fetch-all-core", &clock);
    core.settings.set(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    // FetchAll (no lane) over page runs (the lane) over the requests in them (run in place).
    let result = block_on(core.clone().sync("f".into(), SyncKind::FetchAll, None));
    assert_eq!(result.outcome, SyncOutcome::Done);
    let asked = vtop.asked();
    for page in [
        "semesters",
        "attendance",
        "timetable",
        "marks",
        "exam_schedule",
    ] {
        assert_eq!(
            asked.iter().filter(|a| *a == page).count(),
            1,
            "{page}: {asked:?}"
        );
    }
    assert!(asked.iter().any(|a| a.starts_with("full_attendance:")));
    // Pages without a snapshot fail alone; the rest arrived.
    assert!(result.fetched >= 6 && result.failed > 0, "{result:?}");
}

#[test]
fn background_second_caller_joins_running_one() {
    let lab = lab("bg-join");
    lab.core.settings.set(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    let (entered_tx, entered_rx) = async_channel::bounded(1);
    let (release_tx, release_rx) = async_channel::bounded(1);
    lab.fake
        .answer("attendance", Answer::Gate(entered_tx, release_rx));
    let joined = lab
        .core
        .schedule
        .flight
        .watch_joined(&RunKey::BackgroundSync);
    let first = lab.spawn(SyncKind::Background, None, lab.otp(true));
    block_on(entered_rx.recv()).unwrap();
    let second = lab.spawn(SyncKind::Background, None, lab.otp(true));
    block_on(joined.recv()).unwrap();
    release_tx.close();

    let r1 = first.join().unwrap();
    let r2 = second.join().unwrap();
    assert_eq!(r1, r2);
    assert_eq!(r1.outcome, SyncOutcome::Done);
    assert_eq!(
        lab.fake
            .fetched()
            .iter()
            .filter(|p| p.as_str() == "attendance")
            .count(),
        1
    );
    // Single course rotation even though two callers entered.
    assert_eq!(Some("c1".into()), lab.core.settings().sync_course);
}

#[test]
fn background_pending_outing_respects_cadence_and_failed_biometric_cools_down() {
    let lab = lab("bg-cadence-bio");
    lab.clock.advance(10 * 3_600_000);
    let now_s = lab.clock.now_ms() / 1000;
    let today = vtop_analytics::records::ist_day(lab.clock.now_ms());
    let bio_id = format!("biometric.{today}");
    {
        let mut state = lab.fake.state.lock().unwrap();
        state.pending_outings = [false, false, true];
        // Vacation outing was fetched 30s ago -> must be skipped by bg_due (1h cadence).
        state.cached_at.insert("vacation_outing".into(), now_s - 30);
    }
    lab.fake.answer(
        &bio_id,
        Answer::Fail(CoreError::VtopUnavailable {
            reason: "aborted".into(),
        }),
    );

    let first = lab.sync(SyncKind::Background, None, lab.otp(true));
    assert_eq!(first.outcome, SyncOutcome::Done);
    let fetched1 = lab.fake.fetched();
    assert!(
        !fetched1.contains(&"vacation_outing".to_owned()),
        "fresh pending outing should not be refetched immediately: {fetched1:?}"
    );
    assert_eq!(
        fetched1.iter().filter(|p| p.as_str() == bio_id).count(),
        1,
        "biometric should be attempted once: {fetched1:?}"
    );

    // Within 15 min: failing biometric day is skipped by Tries cooldown.
    lab.clock.advance((BIOMETRIC_RETRY_MS - 1_000) as u64);
    lab.fake.state.lock().unwrap().fetched.clear();
    lab.sync(SyncKind::Background, None, lab.otp(true));
    let fetched2 = lab.fake.fetched();
    assert!(
        !fetched2.contains(&bio_id),
        "failing biometric should cool down for 15 min: {fetched2:?}"
    );

    // Past 1 hour: both biometric cooldown and pending outing cadence have expired.
    lab.clock.advance(3_600_000);
    lab.fake.state.lock().unwrap().fetched.clear();
    lab.sync(SyncKind::Background, None, lab.otp(true));
    let fetched3 = lab.fake.fetched();
    assert!(
        fetched3.contains(&bio_id),
        "biometric should retry after cooldown: {fetched3:?}"
    );
    assert!(
        fetched3.contains(&"vacation_outing".to_owned()),
        "pending outing should fetch once past cadence: {fetched3:?}"
    );
}
