//! VTOP pages on screen, the way Kotlin's `rememberPage` (`core/src/vitapmate/data/Page.kt`) has
//! them: one `Core::page_watch` per page the visible screen shows. Rust's watch decides when to
//! fetch (cache first, then the open rules) and pushes snapshots; the open-app sweep and
//! "Refresh all" run in the core too, so the shell never walks the pages itself.

use std::sync::{Arc, OnceLock};

use rune::AppHandle;
use vmate_core::{PageListener, PageWatch};
use vmate_domain::policy::page_state::{
    PageActivity, PageContent, PageId, PageSnapshot, PageStatus,
};
use vtop_analytics::outing::OutingKind;

use crate::state::{AppState, AuthPhase, SemesterTarget, SubScreen};

/// What one watch is for: the page and its item (`PageId` docs say what the item is).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchSpec {
    pub page: PageId,
    pub item: String,
}

impl WatchSpec {
    fn new(page: PageId, item: impl Into<String>) -> Self {
        Self {
            page,
            item: item.into(),
        }
    }

    pub fn key(&self) -> String {
        format!("{}/{}", self.page.name(), self.item)
    }
}

/// The `page_loading` / `page_error` / `page_updated_ms` key screens read for `page`.
pub fn ui_key(page: &PageId) -> &'static str {
    match page {
        PageId::Attendance => "attendance",
        PageId::AttendanceDetail => "attendance_detail",
        PageId::Timetable => "timetable",
        PageId::Calendar => "calendar",
        PageId::Marks => "marks",
        PageId::Exams => "exams",
        PageId::Grades => "grades",
        PageId::GradeHistory => "grade_history",
        PageId::Profile => "profile",
        PageId::GeneralOuting | PageId::WeekendOuting | PageId::VacationOuting => "outing",
        PageId::Biometric => "biometric",
        PageId::CoursePage | PageId::CoursePageCourse { .. } => "course_page",
    }
}

struct Listener {
    spec: WatchSpec,
    handle: Arc<OnceLock<AppHandle<AppState>>>,
}

impl PageListener for Listener {
    fn on_snapshot(&self, snapshot: PageSnapshot) {
        let Some(h) = self.handle.get() else {
            return;
        };
        let spec = self.spec.clone();
        h.update(move |s, _| s.apply_page_snapshot(&spec, snapshot));
    }
}

impl AppState {
    /// The item for a per-semester page: empty for the picked semester (`PageId` docs).
    fn sem_item(&self, picked: &Option<String>) -> String {
        if !self.settings.semester_picker {
            return String::new();
        }
        picked
            .clone()
            .filter(|p| Some(p) != self.global_semester_id().as_ref())
            .unwrap_or_default()
    }

    /// Grades' semester (`GradesScreen.kt`'s `defaultGradesSemester`): the pick, else the
    /// second newest, as VTOP grades the last finished semester.
    pub fn grades_watch_semester(&self) -> String {
        self.active_semester_id(SemesterTarget::Grades)
            .unwrap_or_default()
    }

    /// The pages the screen on top shows (each `rememberPage` in its Kotlin screen).
    pub fn wanted_pages(&self) -> Vec<WatchSpec> {
        if self.is_demo() || self.core.is_none() || !matches!(self.auth, AuthPhase::SignedIn { .. })
        {
            return Vec::new();
        }
        let key = match self.top() {
            Some(SubScreen::Timetable) => "timetable",
            Some(SubScreen::Attendance) => "attendance",
            Some(SubScreen::Exams) => "exams",
            Some(SubScreen::Marks) => "marks",
            Some(SubScreen::Grades) => "grades",
            Some(SubScreen::Calendar) => "calendar",
            Some(SubScreen::CoursePage) => "coursepage",
            Some(SubScreen::Outing) => "outing",
            Some(SubScreen::Biometric) => "biometric",
            Some(SubScreen::Profile) => "profile",
            Some(_) => "",
            None => match self.active_tab_id.as_str() {
                "mess_or_exams" if !self.third_tab_mess => "exams",
                other => other,
            },
        };
        let mut out = match key {
            "timetable" => vec![WatchSpec::new(PageId::Timetable, "")],
            "attendance" => vec![WatchSpec::new(PageId::Attendance, "")],
            "exams" => vec![WatchSpec::new(
                PageId::Exams,
                self.sem_item(&self.page_sem_exams),
            )],
            "marks" => vec![WatchSpec::new(
                PageId::Marks,
                self.sem_item(&self.page_sem_marks),
            )],
            "calendar" => vec![WatchSpec::new(
                PageId::Calendar,
                self.sem_item(&self.page_sem_calendar),
            )],
            "grades" => vec![
                WatchSpec::new(PageId::GradeHistory, ""),
                WatchSpec::new(PageId::Grades, self.grades_watch_semester()),
            ],
            "coursepage" => vec![WatchSpec::new(PageId::CoursePage, "")],
            "outing" => vec![match self.outing_kind() {
                OutingKind::General => WatchSpec::new(PageId::GeneralOuting, "general"),
                OutingKind::Vacation => WatchSpec::new(PageId::VacationOuting, "vacation"),
                OutingKind::Weekend => WatchSpec::new(PageId::WeekendOuting, "weekend"),
            }],
            "biometric" => vec![WatchSpec::new(PageId::Biometric, self.bio_day.to_string())],
            "profile" => vec![WatchSpec::new(PageId::Profile, "")],
            _ => Vec::new(),
        };
        // `CourseDetail.kt` watches the course while its sheet is open, over any screen.
        if let Some(k) = &self.course_sheet_key {
            out.push(WatchSpec::new(PageId::AttendanceDetail, k.clone()));
        }
        out
    }

    pub fn outing_kind(&self) -> OutingKind {
        match self.outing_tab {
            2 => OutingKind::Weekend,
            1 => OutingKind::Vacation,
            _ => OutingKind::General,
        }
    }

    /// Opens the watches the screen wants and stops the rest (screens come and go). Cheap when
    /// nothing changed, so it runs every poll.
    pub fn reconcile_watches(&mut self) {
        let wanted = self.wanted_pages();
        if wanted.len() == self.watches.len()
            && wanted.iter().all(|w| self.watches.contains_key(&w.key()))
        {
            return;
        }
        let keep: Vec<String> = wanted.iter().map(WatchSpec::key).collect();
        self.watches.retain(|k, (_, w)| {
            let on = keep.contains(k);
            if !on {
                w.stop();
            }
            on
        });
        let Some(core) = self.core.clone() else {
            return;
        };
        for spec in wanted {
            let key = spec.key();
            if self.watches.contains_key(&key) {
                continue;
            }
            let listener = Arc::new(Listener {
                spec: spec.clone(),
                handle: self.handle.clone(),
            });
            // The watch reads the cache in place and pushes through the handle; it must be in
            // the map first so those pushes are taken.
            let page_name = spec.page.name();
            let watch = core.clone().page_watch(
                format!("{page_name}.open"),
                spec.page.clone(),
                spec.item.clone(),
                listener,
            );
            watch.shown(true);
            self.watches.insert(key, (spec, watch));
        }
    }

    pub fn stop_watches(&mut self) {
        for (_, (_, w)) in self.watches.drain() {
            w.stop();
        }
    }

    /// The watches behind `ui` (`"timetable"`, `"outing"`, ...).
    fn watches_for(&self, ui: &str) -> Vec<Arc<PageWatch>> {
        self.watches
            .values()
            .filter(|(spec, _)| ui_key(&spec.page) == ui)
            .map(|(_, w)| w.clone())
            .collect()
    }

    /// Pull to refresh / the retry button: `PageHandle.refresh` (`<id>.refresh`, `pull`).
    /// False when no watch shows `ui`.
    pub fn refresh_watched(&mut self, ui: &str, trigger: &'static str) -> bool {
        let ws = self.watches_for(ui);
        if ws.is_empty() {
            return false;
        }
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            for w in ws {
                let flow = format!("{}.refresh", w.key().split('/').next().unwrap_or("page"));
                // A failure is in the watch's status (Stale or Failed) and the log already.
                let _ = futures_lite::future::block_on(w.refresh(flow, trigger.into(), true));
            }
            if let Some(h) = handle.get() {
                h.update(|s, _| {
                    s.pull_refreshing = false;
                });
            }
        });
        true
    }

    /// One watch's push: the page's data when it changed, and always its status.
    pub fn apply_page_snapshot(&mut self, spec: &WatchSpec, snap: PageSnapshot) {
        if !self.watches.contains_key(&spec.key()) {
            return;
        }
        let ui = ui_key(&spec.page);
        let had_content = snap.content.is_some();
        if let Some(content) = snap.content {
            self.take_content(spec, content);
        }
        match snap.status {
            PageStatus::Loading { .. } => {
                self.page_loading.insert(ui);
            }
            PageStatus::Ready {
                updated_at,
                activity,
                ..
            } => {
                self.page_updated_ms.insert(ui, updated_at * 1000);
                match activity {
                    PageActivity::Idle => {
                        self.page_loading.remove(ui);
                        self.page_error.remove(ui);
                    }
                    PageActivity::Refreshing { .. } => {
                        self.page_loading.insert(ui);
                    }
                    PageActivity::Stale { problem } => {
                        self.page_loading.remove(ui);
                        self.page_error.insert(ui, problem.message);
                    }
                }
            }
            PageStatus::Failed { problem } => {
                self.page_loading.remove(ui);
                self.page_error.insert(ui, problem.message);
            }
        }
        if spec.page == PageId::AttendanceDetail {
            self.att_details_error = self.page_error.get("attendance_detail").cloned();
            self.att_details_loading = self.page_loading.contains("attendance_detail");
        }
        if self.pull_refreshing && !self.is_active_page_loading() {
            self.pull_refreshing = false;
        }
        if had_content && let Some(core) = self.core.clone() {
            self.refresh_derived(&core);
        }
    }

    fn take_content(&mut self, spec: &WatchSpec, content: PageContent) {
        match content {
            PageContent::Timetable { data } => self.timetable = Some(data),
            PageContent::Attendance { data } => self.attendance = Some(data),
            PageContent::AttendanceDetail { data } => {
                self.attendance_details.insert(spec.item.clone(), data);
            }
            PageContent::Calendar { data } => {
                let (ty, tm, _) = crate::design::civil(self.today);
                let target = format!("{ty:04}-{tm:02}");
                self.cal_month = data
                    .months
                    .iter()
                    .position(|m| m.month == target)
                    .unwrap_or_else(|| data.months.len().saturating_sub(1));
                self.calendar = Some(data);
            }
            PageContent::Marks { data } => self.marks = Some(data),
            PageContent::Exams { data } => {
                self.sync_exam_group_from(&data);
                self.exams = Some(data);
            }
            PageContent::Grades { data } => self.grades = Some(data),
            PageContent::GradeHistory { data } => self.grade_history = Some(data),
            PageContent::Profile { data } => {
                self.profile = Some(data);
                self.sync_profile_photo();
            }
            PageContent::GeneralOuting { data } => self.general_outing = Some(data),
            PageContent::VacationOuting { data } => self.vacation_outing = Some(data),
            PageContent::WeekendOuting { data } => self.weekend_outing = Some(data),
            PageContent::Biometric { data } => {
                if spec.item == self.bio_day.to_string() {
                    self.biometric = Some(data);
                }
            }
            PageContent::CoursePage { data } => self.course_page = Some(data),
            PageContent::CourseView { .. } => {}
        }
    }
}
