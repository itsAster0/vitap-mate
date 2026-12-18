//! A single worker owns all non-Send Luau state. Even reentrant listener calls only
//! enqueue work, so a frame and its effects finish before the next event runs.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use vmate_domain::policy::page_state::{PageActivity, PageId, PageSnapshot, PageStatus};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::queue::RunKey;
use vmate_domain::ui_ir::{
    HostEffect, Kv as Param, ScreenMeta, ScriptPagePhase, ScriptPageStatus, ScriptUiError, UiEvent,
    UiFrame,
};
use vmate_script::ui::{self, ScreenCtx, ScreenHost, ScriptKvStore};
use vmate_script::{Capabilities, TracingSink, Vm, VmProfile};
use vtop_client::spec::{self, PageSpec};

use crate::obs::mint_flow_id;
use crate::pack::LoadedPack;
use crate::script::{Engine, UiClock, error};
use crate::{Core, PAGES, PageListener, PageWatch};

/// [`ScriptKvStore`]'s own limit, for reading its file.
const MAX_STORE_BYTES: usize = 256 * 1024;
const NOT_SAVED: &str = "This couldn't be loaded. Pull down to try again.";

pub trait UiListener: Send + Sync {
    fn on_frame(&self, frame: UiFrame);
    fn on_effect(&self, effect: HostEffect);
    fn on_error(&self, mount_id: u64, error: ScriptUiError);
}

/// Where a page's saved copy is.
#[derive(Clone, Copy)]
enum Kept {
    /// `pages/<semester>/<file>`, of the picked semester.
    PerSemester,
    /// `pages/<file>`, whichever semester is picked.
    Once,
    /// `pages/<folder>/<day>.json`, of today.
    PerDay,
}

/// A page a screen can name in its `pages`.
#[derive(Clone)]
struct ScriptPage {
    /// The app's name ([`PageId::name`]), the [`PageSpec`]'s, then any other a script may use.
    names: &'static [&'static str],
    page: PageId,
    legacy: Option<LegacyCache>,
}

#[derive(Clone, Copy)]
struct LegacyCache {
    spec: &'static str,
    file: &'static str,
    kept: Kept,
    read: fn(&Core, &str) -> Option<Value>,
}

const fn script_page<T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static>(
    names: &'static [&'static str],
    page: PageId,
    spec: &PageSpec<T>,
    kept: Kept,
) -> ScriptPage {
    ScriptPage {
        names,
        page,
        legacy: Some(LegacyCache {
            spec: spec.name,
            file: spec.file,
            kept,
            read: read_raw::<T>,
        }),
    }
}

/// Legacy pages with typed caches. The three outing lists are a page each, as in the app. The mentor
/// has no watch of its own: the profile's fetches and saves it.
#[rustfmt::skip]
static SCRIPT_PAGES: [ScriptPage; 15] = [
    script_page(&["marks"], PageId::Marks, &spec::MARKS, Kept::PerSemester),
    script_page(&["attendance"], PageId::Attendance, &spec::ATTENDANCE, Kept::PerSemester),
    script_page(&["timetable"], PageId::Timetable, &spec::TIMETABLE, Kept::PerSemester),
    script_page(&["calendar", "academic_calendar"], PageId::Calendar, &spec::ACADEMIC_CALENDAR, Kept::PerSemester),
    script_page(&["exams", "exam_schedule"], PageId::Exams, &spec::EXAM_SCHEDULE, Kept::PerSemester),
    script_page(&["grades", "grade_view"], PageId::Grades, &spec::GRADES, Kept::PerSemester),
    script_page(&["grade_history"], PageId::GradeHistory, &spec::GRADE_HISTORY, Kept::Once),
    script_page(&["coursepage", "course_page_courses", "course_page"], PageId::CoursePage, &spec::COURSE_PAGE_COURSES, Kept::PerSemester),
    script_page(&["faculty", "faculty_directory"], PageId::Faculty, &spec::FACULTY_DIRECTORY, Kept::Once),
    script_page(&["profile"], PageId::Profile, &spec::PROFILE, Kept::Once),
    script_page(&["mentor"], PageId::Profile, &spec::MENTOR, Kept::Once),
    script_page(&["general_outing"], PageId::GeneralOuting, &spec::GENERAL_OUTING, Kept::Once),
    script_page(&["weekend_outing"], PageId::WeekendOuting, &spec::WEEKEND_OUTING, Kept::Once),
    script_page(&["vacation_outing"], PageId::VacationOuting, &spec::VACATION_OUTING, Kept::Once),
    script_page(&["biometric"], PageId::Biometric, &spec::BIOMETRIC, Kept::PerDay),
];

/// The saved record at `path`, as VTOP's parser made it. Read as its type first: a damaged file is
/// none, and a field an older app did not save has its default.
fn read_raw<T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static>(
    core: &Core,
    path: &str,
) -> Option<Value> {
    serde_json::to_value(&*core.read_kept_arc::<T>(path)?).ok()
}

/// Every name a script may use.
#[cfg(test)]
pub(crate) fn page_names() -> impl Iterator<Item = &'static str> {
    SCRIPT_PAGES.iter().flat_map(|page| page.names).copied()
}

impl ScriptPage {
    fn named(name: &str) -> Option<&'static Self> {
        SCRIPT_PAGES.iter().find(|page| page.names.contains(&name))
    }

    fn resolve(mount: &Mount, name: &str, mut args: Vec<Param>) -> Option<Self> {
        if let Some(row) = Self::named(name) {
            return args.is_empty().then(|| row.clone());
        }
        crate::script::page::page_entry(&mount.pack, name)?;
        args.sort();
        if args.array_windows().any(|[a, b]| a.key == b.key) {
            return None;
        }
        Some(Self {
            names: &[],
            page: PageId::Script {
                name: name.into(),
                semester: mount.semester(),
                args,
            },
            legacy: None,
        })
    }

    /// What the page's watch takes as its item ([`PageId`]), so that it fetches the copy
    /// [`Self::record`] reads.
    fn item(&self, ctx: &ScreenCtx) -> String {
        match self.page {
            // Without one, the watch takes the semester before the newest, not the picked one.
            PageId::Grades => ctx.semester.clone().unwrap_or_default(),
            PageId::Biometric => ctx.today.to_string(),
            _ => String::new(),
        }
    }

    fn record(&self, core: &Core, ctx: &ScreenCtx) -> Option<(Value, Option<Value>)> {
        let Some(LegacyCache {
            file, kept, read, ..
        }) = self.legacy
        else {
            let saved = core.cached_script_page(&self.page)?;
            return Some((saved.data, Some(Value::from(saved.updated_at))));
        };
        let path = match kept {
            Kept::PerSemester => format!("{PAGES}/{}/{file}", ctx.semester.as_deref()?),
            Kept::Once => format!("{PAGES}/{file}"),
            Kept::PerDay => format!("{PAGES}/{file}/{}.json", ctx.today),
        };
        let data = read(core, &path)?;
        let updated = data.get("update_time").cloned();
        Some((data, updated))
    }

    /// The script's `PageView`.
    fn view(&self, core: &Core, ctx: &ScreenCtx, status: Option<PageStatus>) -> Value {
        let failed = |message: &str| json!({"status": "failed", "message": message});
        // `missing`: what to say without a saved copy. Nothing more comes once the watch is done,
        // as when the profile loaded and its mentor did not, so that is no endless Loading.
        let stale = match &status {
            Some(PageStatus::Ready {
                activity: PageActivity::Stale { problem },
                ..
            }) => Some(problem.message.clone()),
            _ => None,
        };
        let (refreshing, missing) = match status {
            Some(PageStatus::Loading { .. }) => return json!({"status": "loading"}),
            Some(PageStatus::Failed { problem }) => return failed(&problem.message),
            Some(PageStatus::Ready { activity, .. }) => match activity {
                PageActivity::Refreshing { .. } => (true, None),
                PageActivity::Stale { problem } => (false, Some(problem.message)),
                PageActivity::Idle => (false, Some(NOT_SAVED.to_owned())),
            },
            None => (false, None),
        };
        let Some((data, updated_at)) = self.record(core, ctx) else {
            return missing.map_or_else(|| json!({"status": "loading"}), |why| failed(&why));
        };
        json!({"status": "ready", "message": stale, "updated_at": updated_at, "refreshing": refreshing, "data": data})
    }
}

fn notify(call: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(call)).is_err() {
        tracing::warn!("script UI listener failed");
    }
}

pub(crate) struct ScreenRuntime {
    next: AtomicU64,
    tx: mpsc::Sender<Command>,
}

struct Mount {
    clock_24h: bool,
    id: u64,
    screen: String,
    path: String,
    item: Option<String>,
    semester: Option<String>,
    listener: Arc<dyn UiListener>,
    core: Arc<Core>,
    engine: Arc<Engine>,
    pack: Arc<LoadedPack>,
}

impl Mount {
    fn semester(&self) -> Option<String> {
        self.semester
            .clone()
            .or_else(|| self.core.selected_semester())
    }

    /// A withdrawn entry retires the mount and all its watches immediately.
    fn adopt(&mut self) -> Result<bool, ()> {
        let pack = self.engine.screen_pack(&self.screen);
        if Arc::ptr_eq(&pack, &self.pack) {
            return Ok(false);
        }
        let Ok(path) = pack.entry(&format!("screen_{}", self.screen)) else {
            self.failed("Screen withdrawn from the running pack".into());
            return Err(());
        };
        self.path = path.to_owned();
        self.pack = pack;
        Ok(true)
    }

    fn fault(&self, phase: vmate_domain::pack_state::PackErrorPhase, trace: String) -> bool {
        self.engine
            .entry_failed(&self.core, &self.pack, &self.path, phase, &trace)
    }

    fn failed(&self, trace: String) {
        let error = ScriptUiError {
            mount_id: self.id,
            screen: self.screen.clone(),
            message: "This screen couldn't be displayed.".into(),
            trace: Some(trace),
        };
        notify(|| self.listener.on_error(self.id, error));
    }
}

enum Command {
    Mount(Mount, String),
    Update(u64, Update),
    Unmount(u64),
    Semester(String),
    ScopesChanged,
    /// Another pack runs now: every screen moves to it with its state.
    Swap,
    Trim,
}

enum Update {
    Event(String, UiEvent),
    Visible(bool),
    Resync,
    Page {
        key: Arc<RunKey>,
        status: PageStatus,
    },
    Fetched(Arc<ItemPage>, bool),
    Histories(String),
}

/// A mounted screen: drawing, or what it needs to draw once a pack that can arrives.
enum Slot {
    Up(Box<Screen>),
    Down(Resume),
}

/// What a screen keeps from one pack to the next.
struct Resume {
    history: Option<String>,
    state: Option<String>,
    kv: Rc<Kv>,
    visible: bool,
    offset: u32,
}

impl Slot {
    /// Draws a screen that is down with its mount's pack.
    fn open(&mut self, mount: &Mount, flow: String) {
        let Self::Down(resume) = self else { return };
        // Retry a failed mount once with a clean VM before replacing its entry.
        for attempt in 0..2 {
            match Screen::open(mount, resume, flow.clone()) {
                Ok(screen) => {
                    screen.kv.save(&mount.core);
                    *self = Self::Up(Box::new(screen));
                    mount.engine.entry_ok(&mount.pack, &mount.path);
                    mount.engine.confirm_run(&mount.core, &mount.pack);
                    return;
                }
                Err(trace) => {
                    // What a failing pack stored must not trip the one that takes over.
                    resume.kv.revert();
                    if mount.fault(
                        vmate_domain::pack_state::PackErrorPhase::Init,
                        trace.clone(),
                    ) {
                        return;
                    }
                    if attempt == 1 || mount.pack.is_factory {
                        mount.failed(trace);
                        return;
                    }
                }
            }
        }
    }

    /// Runs `work` on a screen that is up.
    fn run(&mut self, mount: &Mount, work: impl FnOnce(&mut Screen) -> Result<(), String>) {
        if let Self::Up(screen) = self {
            let done = work(screen);
            screen.kv.save(&mount.core);
            if let Err(trace) = done {
                if !mount.fault(
                    vmate_domain::pack_state::PackErrorPhase::Update,
                    trace.clone(),
                ) {
                    mount.failed(trace);
                }
            } else {
                mount.engine.entry_ok(&mount.pack, &mount.path);
            }
        }
    }
}

type Screens = BTreeMap<u64, (Mount, Slot)>;

#[cfg(not(any(test, feature = "dev-override")))]
fn next_command(commands: &mpsc::Receiver<Command>, _: &Screens) -> Option<Command> {
    commands.recv().ok()
}

/// With a screen up and nothing to do, looks for another `packs/dev_override` now and then.
#[cfg(any(test, feature = "dev-override"))]
fn next_command(commands: &mpsc::Receiver<Command>, screens: &Screens) -> Option<Command> {
    const LOOK: std::time::Duration = std::time::Duration::from_millis(300);
    loop {
        let Some((mount, _)) = screens.values().next() else {
            return commands.recv().ok();
        };
        match commands.recv_timeout(LOOK) {
            Ok(command) => return Some(command),
            Err(mpsc::RecvTimeoutError::Timeout) => mount.engine.follow_dev_override(&mount.core),
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

fn work(commands: mpsc::Receiver<Command>) {
    let mut screens = Screens::new();
    while let Some(command) = next_command(&commands, &screens) {
        match command {
            Command::Mount(mut mount, flow) => {
                // Packs may have switched since the call.
                if mount.adopt().is_err() {
                    continue;
                }
                // Two mounts of one screen share its store, or each would undo the other's.
                let shared = screens.values().find_map(|(other, slot)| {
                    (other.screen == mount.screen).then(|| match slot {
                        Slot::Up(screen) => screen.kv.clone(),
                        Slot::Down(resume) => resume.kv.clone(),
                    })
                });
                let mut slot = Slot::Down(Resume {
                    history: None,
                    state: None,
                    kv: shared.unwrap_or_else(|| Rc::new(Kv::open(&mount.core, &mount.screen))),
                    visible: true,
                    offset: 0,
                });
                slot.open(&mount, flow);
                screens.insert(mount.id, (mount, slot));
            }
            Command::Update(id, update) => match (screens.get_mut(&id), update) {
                (Some((_, Slot::Down(resume))), Update::Visible(on)) => resume.visible = on,
                (Some((mount, slot)), update) => {
                    slot.run(mount, |screen| screen.update(mount, update));
                }
                (None, _) => {}
            },
            Command::Unmount(id) => {
                screens.remove(&id);
            }
            Command::ScopesChanged => {
                for (mount, slot) in screens.values_mut() {
                    // A pack switch also changes belowPack rules. Its new VM sends the full frame.
                    if Arc::ptr_eq(&mount.pack, &mount.engine.active()) {
                        slot.run(mount, |screen| screen.redraw_if_visible(mount));
                    }
                }
            }
            Command::Semester(flow) => {
                for (mount, slot) in screens.values_mut() {
                    if mount.semester.is_some() {
                        continue;
                    }
                    slot.run(mount, |screen| {
                        screen.subscribe(mount, &flow);
                        if mount.screen == "attendance"
                            && let Some(key) = &mount.item
                            && key != "guide"
                        {
                            screen.watch_item(
                                mount,
                                &flow,
                                "attendance_detail".into(),
                                ItemPage::History(key.clone()),
                                false,
                            );
                            screen.redraw(mount, false)?;
                        }
                        screen.redraw_if_visible(mount)
                    });
                }
            }
            Command::Swap => {
                let flow = mint_flow_id("script.swap");
                screens.retain(|_, (mount, slot)| {
                    match mount.adopt() {
                        Ok(false) => return true,
                        Err(()) => return false,
                        Ok(true) => {}
                    }
                    if let Slot::Up(screen) = slot {
                        *slot = Slot::Down(screen.resume());
                    }
                    slot.open(mount, flow.clone());
                    true
                });
            }
            Command::Trim => {
                for (mount, slot) in screens.values_mut() {
                    slot.run(mount, Screen::trim);
                }
            }
        }
    }
}

impl ScreenRuntime {
    pub(crate) fn start() -> io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("vmate-screens".into())
            .spawn(move || work(rx))?;
        Ok(Self {
            next: AtomicU64::new(1),
            tx,
        })
    }

    /// Moves every mounted screen to the running pack.
    pub(crate) fn swap(&self) {
        self.post(Command::Swap);
    }

    fn post(&self, command: Command) {
        if self.tx.send(command).is_err() {
            tracing::warn!("script UI worker stopped");
        }
    }
}

impl Core {
    pub fn mount_screen(
        self: &Arc<Self>,
        flow: String,
        screen_id: String,
        params: Vec<Param>,
        listener: Arc<dyn UiListener>,
    ) -> Result<u64, CoreError> {
        let engine = self.script_engine()?;
        let pack = engine.screen_pack(&screen_id);
        let path = pack.entry(&format!("screen_{screen_id}"))?.to_owned();
        let id = engine
            .screens
            .next
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| error("Screen IDs exhausted"))?;
        let mount = Mount {
            clock_24h: params
                .iter()
                .any(|p| p.key == "clock_24h" && p.value == "true"),
            id,
            screen: screen_id,
            path,
            semester: params
                .iter()
                .find(|p| p.key == "semester" && !p.value.is_empty())
                .map(|p| self.semester_of(&p.value))
                .transpose()?,
            item: params
                .into_iter()
                .find(|p| p.key == "item")
                .map(|p| p.value),
            listener,
            core: self.clone(),
            engine: engine.clone(),
            pack,
        };
        engine
            .screens
            .tx
            .send(Command::Mount(mount, flow))
            .map_err(error)?;
        Ok(id)
    }

    // A memory warning, semester pick or stale event must never start the engine.
    fn post(&self, command: Command) {
        if let Some(engine) = self.opened_scripts() {
            engine.screens.post(command);
        }
    }

    pub fn send_ui_event(&self, flow: String, mount_id: u64, event: UiEvent) {
        self.post(Command::Update(mount_id, Update::Event(flow, event)));
    }

    pub fn resync_screen(&self, mount_id: u64) {
        self.post(Command::Update(mount_id, Update::Resync));
    }

    pub fn set_screen_visible(&self, mount_id: u64, visible: bool) {
        self.post(Command::Update(mount_id, Update::Visible(visible)));
    }

    pub fn unmount_screen(&self, mount_id: u64) {
        self.post(Command::Unmount(mount_id));
    }

    pub(crate) fn trim_scripts(&self) {
        self.post(Command::Trim);
    }

    pub(crate) fn script_scopes_changed(&self) {
        self.post(Command::ScopesChanged);
    }

    pub(crate) fn script_semester_changed(&self, flow: &str) {
        self.post(Command::Semester(flow.into()));
    }
}

/// Parameterized reads without a dedicated PageId use Core's same typed cache
/// and coalescing fetch queue. One current item per ctx.pages[name] per mount.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ItemPage {
    History(String),
    Biometric(i32),
    Faculty(String),
    Classes(String),
    Detail { erp: String, class: String },
    Semester(PageId, String),
}

impl ItemPage {
    fn parse(page: &str, args: &[Param]) -> Option<Self> {
        let arg = |key: &str| args.iter().find(|p| p.key == key).map(|p| p.value.as_str());
        let id = |key: &str| {
            vtop_client::course_pages::plain_id(arg(key)?, key)
                .ok()
                .map(str::to_owned)
        };
        match (page, args.len()) {
            ("biometric", 1) => {
                let date = arg("date")?;
                let mut parts = date.split('/');
                let (d, m, y) = (parts.next()?, parts.next()?, parts.next()?);
                if parts.next().is_some() {
                    return None;
                }
                let day = vtop_client::dates::parse_iso_date(&format!("{y}-{m}-{d}"))?;
                Some(Self::Biometric(day.try_into().ok()?))
            }
            ("attendance_detail", 1) => Some(Self::History(arg("course_key")?.to_owned())),
            ("faculty_detail", 1) => Some(Self::Faculty(id("emp_id")?)),
            ("course_page_classes", 1) => Some(Self::Classes(id("course_id")?)),
            ("course_page_detail", 2) => Some(Self::Detail {
                erp: id("erp_id")?,
                class: id("class_id")?,
            }),
            _ => None,
        }
    }

    fn cached(&self, core: &Core, semester: Option<&str>) -> Option<Value> {
        use vtop_client::types::{CoursePageClasses, CoursePageDetail, FacultyDetailData};
        match self {
            Self::History(key) => {
                let detail =
                    core.cached_attendance_detail(mint_flow_id("script.history"), key.clone())?;
                Some(
                    json!({"key":key,"update_time":detail.updated_at,"classes":detail.classes,
                    "present":detail.present,"absent":detail.absent,"on_duty":detail.on_duty,
                    "streak":detail.streak,"last_missed":detail.last_missed,"plans":detail.plans}),
                )
            }
            Self::Biometric(day) => serde_json::to_value(core.cached_day(*day)?).ok(),
            Self::Faculty(id) => read_raw::<FacultyDetailData>(
                core,
                &format!("{PAGES}/{}/{id}.json", spec::FACULTY_DETAIL.file),
            ),
            Self::Classes(id) => read_raw::<CoursePageClasses>(
                core,
                &format!(
                    "{PAGES}/{}/{}/{id}.json",
                    semester?,
                    spec::COURSE_PAGE_CLASSES.file
                ),
            ),
            Self::Detail { class, .. } => read_raw::<CoursePageDetail>(
                core,
                &format!(
                    "{PAGES}/{}/{}/{class}.json",
                    semester?,
                    spec::COURSE_PAGE_DETAIL.file
                ),
            ),
            Self::Semester(page, sem) => {
                let row = SCRIPT_PAGES.iter().find(|row| &row.page == page)?;
                let cache = row.legacy?;
                (cache.read)(core, &format!("{PAGES}/{sem}/{}", cache.file))
            }
        }
    }

    async fn fetch(
        &self,
        core: &Core,
        flow: &str,
        semester: Option<&str>,
    ) -> Result<(), CoreError> {
        crate::traced("script.page", flow, async {
            match self {
                Self::History(key) => core
                    .fetch_attendance_detail(flow.into(), key.clone())
                    .await
                    .map(drop),
                Self::Biometric(day) => core.fetch_day(*day).await.map(drop),
                Self::Faculty(id) => core
                    .fetch_faculty_detail(flow.into(), id.clone())
                    .await
                    .map(drop),
                Self::Classes(id) => {
                    let sem = semester.ok_or(CoreError::SemesterNeeded)?;
                    let spec = &spec::COURSE_PAGE_CLASSES;
                    core.saved(
                        spec,
                        Some(sem),
                        &[("course_id", id)],
                        Some(format!("{PAGES}/{sem}/{}/{id}.json", spec.file)),
                    )
                    .await
                    .map(drop)
                }
                Self::Detail { erp, class } => {
                    let sem = semester.ok_or(CoreError::SemesterNeeded)?;
                    let spec = &spec::COURSE_PAGE_DETAIL;
                    core.saved(
                        spec,
                        Some(sem),
                        &[("erp_id", erp), ("class_id", class)],
                        Some(format!("{PAGES}/{sem}/{}/{class}.json", spec.file)),
                    )
                    .await
                    .map(drop)
                }
                Self::Semester(page, sem) => match page {
                    PageId::Attendance => core
                        .fetch_in(page.clone(), &spec::ATTENDANCE, sem)
                        .await
                        .map(drop),
                    PageId::Timetable => core
                        .fetch_in(page.clone(), &spec::TIMETABLE, sem)
                        .await
                        .map(drop),
                    PageId::CoursePage => core
                        .fetch_in(page.clone(), &spec::COURSE_PAGE_COURSES, sem)
                        .await
                        .map(drop),
                    _ => Err(CoreError::SemesterNeeded),
                },
            }
        })
        .await
    }
}

struct ItemWatch {
    page: Arc<ItemPage>,
    // Dropped on unwatch, replacement or unmount. A queued reply also checks Arc identity.
    _task: Option<async_executor::Task<()>>,
}

/// A page the screen declares.
struct Followed {
    /// As the script names it, in `ctx.pages` too.
    name: String,
    page: ScriptPage,
    /// The watch, and the key that tells its snapshots from those of one it replaced.
    watch: Option<(Arc<RunKey>, Arc<PageWatch>)>,
}

impl Followed {
    fn stop(&mut self) {
        if let Some((_, watch)) = self.watch.take() {
            watch.stop();
        }
    }
}

struct Listener {
    tx: mpsc::Sender<Command>,
    id: u64,
    key: Arc<RunKey>,
}

impl PageListener for Listener {
    fn on_snapshot(&self, snapshot: PageSnapshot) {
        // PageContent is an analytics view. Scripts consume the original cached wire record.
        let update = Update::Page {
            key: self.key.clone(),
            status: snapshot.status,
        };
        if self.tx.send(Command::Update(self.id, update)).is_err() {
            tracing::warn!("script UI worker stopped");
        }
    }
}

/// A script's `store.*`, kept in `packs/kv/<screen id>.json`. Only the worker thread touches it,
/// so no lock is held across the disk write.
struct Kv {
    store: Rc<RefCell<ScriptKvStore>>,
    /// The snapshot last read or saved.
    saved: RefCell<String>,
    /// None keeps it in memory: the demo preview writes nothing, and a file that could not be read
    /// must not be replaced by an empty store.
    file: Option<PathBuf>,
}

impl Kv {
    fn open(core: &Core, screen: &str) -> Self {
        let path = core.dir.join("packs/kv").join(format!("{screen}.json"));
        let (text, file) = if core.is_demo_preview() {
            (None, None)
        } else {
            match core
                .shared
                .fs
                .read_capped_with_stamp(&path, MAX_STORE_BYTES)
            {
                Ok((bytes, _)) => (String::from_utf8(bytes).ok(), Some(path)),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                    ) =>
                {
                    (None, Some(path))
                }
                Err(error) => {
                    tracing::warn!(%error, screen, "script store not read");
                    (None, None)
                }
            }
        };
        let store = text
            .and_then(|text| ScriptKvStore::load(&text).ok())
            .unwrap_or_default();
        Self {
            saved: RefCell::new(store.snapshot().unwrap_or_default()),
            store: Rc::new(RefCell::new(store)),
            file,
        }
    }

    /// Saves what changed. A failed write is tried again after the screen's next command.
    fn save(&self, core: &Core) {
        let Ok(now) = self.store.borrow().snapshot() else {
            return;
        };
        if now == *self.saved.borrow() {
            return;
        }
        if let Some(file) = &self.file {
            let fs = &core.shared.fs;
            let written = file
                .parent()
                .map_or(Ok(()), |dir| fs.create_dir_all(dir))
                .and_then(|()| fs.write_atomic(file, now.as_bytes()));
            if let Err(error) = written {
                tracing::warn!(%error, "script store not saved");
                return;
            }
        }
        self.saved.replace(now);
    }

    /// Back to what was last saved.
    fn revert(&self) {
        let saved = ScriptKvStore::load(&self.saved.borrow()).unwrap_or_default();
        self.store.replace(saved);
    }
}

enum VmState {
    Running(Box<ScreenHost>),
    Saved(String),
}

struct Screen {
    vm: VmState,
    kv: Rc<Kv>,
    ctx: ScreenCtx,
    visible: bool,
    pages: Vec<Followed>,
    items: BTreeMap<String, ItemWatch>,
    sent: Vec<ScriptPageStatus>,
    // A new ScreenHost starts at rev 1. Keep revisions monotonic across evictions.
    offset: u32,
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.pages.iter_mut().for_each(Followed::stop);
    }
}

fn analytics(mount: &Mount, ctx: &mut ScreenCtx) {
    ctx.analytics.clear();
    if !ctx.insights || mount.semester.is_some() {
        return;
    }
    let core = &mount.core;
    match mount.screen.as_str() {
        "attendance" => {
            let flow = mint_flow_id("script.outlook");
            for entry in core.attendance_outlook(flow.clone()) {
                ctx.analytics
                    .insert(format!("plan.{}", entry.key), json!(entry.plan));
            }
            for pending in core.od_pending(flow) {
                ctx.analytics.insert(
                    format!("od.{}", pending.key),
                    json!({"count":pending.count,"label":pending.label}),
                );
            }
            ctx.analytics
                .insert("pending".into(), json!(core.settings().od_marks));
        }
        "timetable" => {
            let monday = ctx.today - (ctx.today + 3).rem_euclid(7);
            for day in core.timetable_days(mint_flow_id("script.days"), monday, 28) {
                ctx.analytics.insert(
                    format!("day.{}", day.day),
                    json!({
                        "last_class_day": day.last_class_day,
                        "holds_theory": day.holds_theory,
                        "class_days_left": day.class_days_left,
                        "upcoming_exam": day.upcoming_exam.map(|e| json!({"name": e.name, "day": e.day})),
                    }),
                );
                for class in day.classes {
                    let s = class.slot;
                    ctx.analytics.insert(
                        format!("{}.{}.{}", day.day, s.start, s.code),
                        json!({"last":class.last_class,"posted":class.posted,"state":class.state}),
                    );
                }
            }
        }
        _ => {}
    }
}

fn context(core: &Core, ctx: &mut ScreenCtx) {
    ctx.now_ms = core.schedule.runtime.now_ms();
    ctx.today = vtop_analytics::records::ist_day(ctx.now_ms);
    ctx.demo = core.is_demo();
    let settings = core.settings();
    ctx.insights = settings.calculated_insights;
    ctx.settings.insert(
        "weekly".into(),
        matches!(
            settings.timetable_view,
            vmate_domain::policy::settings_rows::TimetableViewMode::Weekly
        )
        .into(),
    );
    ctx.settings
        .insert("semester_picker".into(), settings.semester_picker.into());
    ctx.settings
        .insert("calculated_insights".into(), ctx.insights.into());
    ctx.settings.insert(
        "show_skip_advice".into(),
        settings.effective_skip_advice().into(),
    );
}

fn open_vm(mount: &Mount, kv: &Kv) -> Result<Vm, String> {
    Vm::with_setup(
        VmProfile::Ui,
        UiClock(mount.core.schedule.runtime.clock().clone()),
        Capabilities::default(),
        mount.pack.source.clone(),
        TracingSink::default(),
        |lua| ui::install_ui_globals(lua, Some(kv.store.clone())),
    )
    .map_err(|e| e.to_string())
}

/// The pages the screen at `path` declares, known before it runs `init`, which may store what they
/// show.
fn declared(vm: &Vm, mount: &Mount) -> Result<Vec<Followed>, String> {
    let path = &mount.path;
    // `pack.toml` allows no quote or backslash in a path.
    let names: Option<Vec<String>> = vm
        .eval_source(format!("return import(\"{path}\").pages"))
        .map_err(|e| e.to_string())?;
    names
        .unwrap_or_default()
        .into_iter()
        .map(|name| {
            let page = ScriptPage::resolve(mount, &name, vec![])
                .ok_or_else(|| format!("Unsupported script page: {name}"))?;
            Ok(Followed {
                name,
                page,
                watch: None,
            })
        })
        .collect()
}

/// The screen in the new `vm`: from `state`, without `init` and its side effects, or from the start
/// when there is none or this pack can't read it.
fn boot(
    mount: &Mount,
    kv: &Kv,
    vm: Vm,
    state: Option<&str>,
    ctx: &ScreenCtx,
) -> Result<(ScreenHost, ScreenMeta), String> {
    let mut host = ScreenHost::new(vm);
    if let Some(state) = state {
        match host.mount_with_state(mount.id, &mount.path, state, ctx) {
            Ok((meta, _)) => return Ok((host, meta)),
            Err(_) => tracing::warn!(screen = mount.screen, "script state not restored"),
        }
        host = ScreenHost::new(open_vm(mount, kv)?);
    }
    let (meta, _) = host
        .mount(mount.id, &mount.path, ctx)
        .map_err(|e| e.to_string())?;
    Ok((host, meta))
}

impl Screen {
    fn open(mount: &Mount, resume: &Resume, flow: String) -> Result<Self, String> {
        let mut ctx = ScreenCtx {
            item: mount.item.clone(),
            semester: mount.semester(),
            ..ScreenCtx::default()
        };
        context(&mount.core, &mut ctx);
        ctx.settings
            .insert("clock_24h".into(), json!(mount.clock_24h));
        let vm = open_vm(mount, &resume.kv)?;
        let pages = declared(&vm, mount)?;
        for followed in &pages {
            let view = followed.page.view(&mount.core, &ctx, None);
            ctx.pages.insert(followed.name.clone(), view);
        }
        analytics(mount, &mut ctx);
        let (host, meta) = boot(mount, &resume.kv, vm, resume.state.as_deref(), &ctx)?;
        if meta.id != mount.screen {
            return Err("Screen metadata does not match the pack entry".into());
        }
        let frame = host.resync();
        let mut screen = Self {
            vm: VmState::Running(Box::new(host)),
            kv: resume.kv.clone(),
            ctx,
            visible: resume.visible,
            pages,
            items: BTreeMap::new(),
            sent: Vec::new(),
            offset: resume.offset,
        };
        screen.frame(mount, frame)?;
        screen.subscribe(mount, &flow);
        if mount.screen == "attendance"
            && let Some(key) = mount.item.as_ref().or(resume.history.as_ref())
            && key != "guide"
        {
            screen.watch_item(
                mount,
                &flow,
                "attendance_detail".into(),
                ItemPage::History(key.clone()),
                false,
            );
            screen.redraw(mount, false)?;
        }
        Ok(screen)
    }

    /// What carries over to another pack's VM.
    fn resume(&self) -> Resume {
        let (state, drawn) = match &self.vm {
            VmState::Running(host) => (host.export_state_json().ok(), host.resync().rev),
            VmState::Saved(state) => (Some(state.clone()), 0),
        };
        Resume {
            history: self.items.get("attendance_detail").and_then(|item| {
                match item.page.as_ref() {
                    ItemPage::History(key) => Some(key.clone()),
                    _ => None,
                }
            }),
            state,
            kv: self.kv.clone(),
            visible: self.visible,
            offset: self.offset.saturating_add(drawn),
        }
    }

    /// The context as of now. Left open overnight, a page kept per day is another one.
    fn refresh_ctx(&mut self, mount: &Mount) {
        context(&mount.core, &mut self.ctx);
        let moved = self.pages.iter().any(|followed| {
            followed.watch.as_ref().is_some_and(|(key, _)| matches!(&**key, RunKey::Page { item, .. } if followed.page.page == PageId::Biometric && *item != followed.page.item(&self.ctx)))
        });
        if moved {
            self.subscribe(mount, &mint_flow_id("script.day"));
        }
    }

    /// Follows the pages anew, for the picked semester.
    fn subscribe(&mut self, mount: &Mount, flow: &str) {
        let semester = mount.semester();
        if self.ctx.semester != semester {
            self.items.retain(|name, watch| {
                let keep = matches!(*watch.page, ItemPage::Biometric(_) | ItemPage::Faculty(_));
                if !keep {
                    self.ctx.pages.remove(name);
                }
                keep
            });
        }
        self.ctx.semester = semester;
        let mut scoped = Vec::new();
        for followed in &mut self.pages {
            followed.stop();
            if let PageId::Script { semester, .. } = &mut followed.page.page {
                *semester = self.ctx.semester.clone();
            }
            if !self.items.contains_key(&followed.name) {
                let view = followed.page.view(&mount.core, &self.ctx, None);
                self.ctx.pages.insert(followed.name.clone(), view);
            }
            // Without a picked semester the watch answers Failed, not an endless Loading.
            let page = followed.page.page.clone();
            let item = match (&mount.semester, &page) {
                (Some(sem), PageId::Attendance | PageId::Timetable | PageId::CoursePage) => {
                    scoped.push((followed.name.clone(), ItemPage::Semester(page, sem.clone())));
                    continue;
                }
                (Some(sem), PageId::Calendar | PageId::Marks | PageId::Exams) => sem.clone(),
                _ => followed.page.item(&self.ctx),
            };
            let key = Arc::new(RunKey::Page {
                page: page.clone(),
                item: item.clone(),
                semester: self.ctx.semester.clone(),
            });
            let listener = Listener {
                tx: mount.engine.screens.tx.clone(),
                id: mount.id,
                key: key.clone(),
            };
            let watch =
                mount
                    .core
                    .clone()
                    .page_watch(flow.to_owned(), page, item, Arc::new(listener));
            watch.shown(self.visible);
            followed.watch = Some((key, watch));
        }
        for (name, page) in scoped {
            self.watch_item(mount, flow, name, page, false);
        }
    }

    fn item_view(&self, mount: &Mount, page: &ItemPage, failed: bool, refreshing: bool) -> Value {
        match page.cached(&mount.core, self.ctx.semester.as_deref()) {
            Some(data) => {
                json!({"status": "ready", "updated_at": data.get("update_time"), "refreshing": refreshing, "data": data})
            }
            None if failed => json!({"status": "failed", "message": NOT_SAVED}),
            None => json!({"status": "loading"}),
        }
    }

    fn watch_item(
        &mut self,
        mount: &Mount,
        flow: &str,
        name: String,
        page: ItemPage,
        refresh: bool,
    ) {
        let page = Arc::new(page);
        let view = self.item_view(mount, &page, false, refresh);
        let task = (refresh || view.get("data").is_none()).then(|| {
            let (core, tx, id) = (
                mount.core.clone(),
                mount.engine.screens.tx.clone(),
                mount.id,
            );
            let (request, sem, flow) = (page.clone(), self.ctx.semester.clone(), flow.to_owned());
            mount
                .core
                .schedule
                .runtime
                .spawn(&flow.clone(), async move {
                    let failed = request.fetch(&core, &flow, sem.as_deref()).await.is_err();
                    // The worker can be gone when the last mount was released.
                    drop(tx.send(Command::Update(id, Update::Fetched(request, failed))));
                })
        });
        self.ctx.pages.insert(name.clone(), view);
        self.items.insert(name, ItemWatch { page, _task: task });
    }

    fn statuses(&self, mount: &Mount) -> Vec<ScriptPageStatus> {
        use vmate_domain::client_config::{ScopeMode, page_scope};
        self.ctx
            .pages
            .iter()
            .map(|(name, view)| {
                let spec = ScriptPage::named(name)
                    .and_then(|row| row.legacy)
                    .map_or(name.as_str(), |cache| cache.spec);
                let scope = page_scope(spec);
                let mode = if mount.core.is_demo() || mount.core.is_demo_preview() {
                    None
                } else {
                    mount.core.scope_mode(&scope)
                };
                let phase = match mode {
                    Some(ScopeMode::Paused) => ScriptPagePhase::Paused,
                    Some(ScopeMode::CacheOnly) => ScriptPagePhase::CacheOnly,
                    _ => match view["status"].as_str() {
                        Some("ready") => ScriptPagePhase::Ready,
                        Some("failed") => ScriptPagePhase::Failed,
                        _ => ScriptPagePhase::Loading,
                    },
                };
                ScriptPageStatus {
                    page: name.clone(),
                    phase,
                    updated_at_ms: view["updated_at"]
                        .as_i64()
                        .and_then(|t| t.checked_mul(1000)),
                    refreshing: phase == ScriptPagePhase::Ready && view["refreshing"] == true,
                    error: view["message"].as_str().map(str::to_owned),
                    notice: match phase {
                        ScriptPagePhase::Paused => mount.core.paused_for(&scope).map(|p| p.message),
                        ScriptPagePhase::CacheOnly => Some("Only saved data is available.".into()),
                        _ => None,
                    },
                }
            })
            .collect()
    }

    fn frame(&mut self, mount: &Mount, mut frame: UiFrame) -> Result<(), String> {
        frame.rev = frame
            .rev
            .checked_add(self.offset)
            .ok_or("Screen revision exhausted")?;
        if frame.base_rev != 0 {
            frame.base_rev = frame
                .base_rev
                .checked_add(self.offset)
                .ok_or("Screen revision exhausted")?;
        }
        frame.page_statuses = self.statuses(mount);
        self.sent.clone_from(&frame.page_statuses);
        notify(|| mount.listener.on_frame(frame));
        Ok(())
    }

    fn trim(&mut self) -> Result<(), String> {
        if let VmState::Running(host) = &self.vm {
            let state = host.export_state_json().map_err(|e| e.to_string())?;
            self.offset = self
                .offset
                .checked_add(host.resync().rev)
                .ok_or("Screen revision exhausted")?;
            self.vm = VmState::Saved(state);
        }
        Ok(())
    }

    /// The running host, rebuilt from its saved state after a trim; whether it was rebuilt.
    fn running(&mut self, mount: &Mount) -> Result<(&mut ScreenHost, bool), String> {
        let mut restored = false;
        if let VmState::Saved(state) = &self.vm {
            let vm = open_vm(mount, &self.kv)?;
            let (host, _) = boot(mount, &self.kv, vm, Some(state), &self.ctx)?;
            self.vm = VmState::Running(Box::new(host));
            restored = true;
        }
        match &mut self.vm {
            VmState::Running(host) => Ok((host, restored)),
            VmState::Saved(_) => Err("Screen could not be restored".into()),
        }
    }

    /// Draws the current context: a patch, or a whole frame when `full` or just restored.
    fn redraw(&mut self, mount: &Mount, full: bool) -> Result<(), String> {
        self.refresh_ctx(mount);
        analytics(mount, &mut self.ctx);
        let ctx = self.ctx.clone();
        let status_changed = self.sent != self.statuses(mount);
        let (host, restored) = self.running(mount)?;
        let patch = host.update_ctx(&ctx).map_err(|e| e.to_string())?;
        let frame = if full || restored {
            Some(host.resync())
        } else if patch.is_none() && status_changed {
            Some(host.status_patch().map_err(|e| e.to_string())?)
        } else {
            patch
        };
        frame.map_or(Ok(()), |frame| self.frame(mount, frame))
    }

    /// A hidden screen keeps its new context for when it shows again. A trimmed one on screen is
    /// restored, or it would stay on old data until the next tap.
    fn redraw_if_visible(&mut self, mount: &Mount) -> Result<(), String> {
        if self.visible {
            self.redraw(mount, false)?;
        }
        Ok(())
    }

    fn update(&mut self, mount: &Mount, update: Update) -> Result<(), String> {
        match update {
            Update::Histories(semester) => {
                if self.ctx.semester.as_ref() == Some(&semester) {
                    if let Some(item) = self.items.get("attendance_detail") {
                        let view = self.item_view(mount, &item.page, false, false);
                        self.ctx.pages.insert("attendance_detail".into(), view);
                    }
                    self.redraw_if_visible(mount)?;
                }
                Ok(())
            }
            Update::Fetched(page, failed) => {
                if let Some((name, _)) = self
                    .items
                    .iter()
                    .find(|(_, watch)| Arc::ptr_eq(&watch.page, &page))
                {
                    self.ctx
                        .pages
                        .insert(name.clone(), self.item_view(mount, &page, failed, false));
                    self.redraw_if_visible(mount)?;
                }
                Ok(())
            }
            Update::Page { key, status } => {
                // A watch replaced by a semester pick may still have had a snapshot queued.
                let mut heard = false;
                for followed in &self.pages {
                    if matches!(&followed.watch, Some((current, _)) if Arc::ptr_eq(current, &key))
                        && !self.items.contains_key(&followed.name)
                    {
                        if followed.name == mount.screen
                            && matches!(
                                status,
                                PageStatus::Ready {
                                    activity: PageActivity::Idle,
                                    ..
                                }
                            )
                        {
                            self.refresh_histories(mount);
                        }
                        let view = followed
                            .page
                            .view(&mount.core, &self.ctx, Some(status.clone()));
                        self.ctx.pages.insert(followed.name.clone(), view);
                        heard = true;
                    }
                }
                if heard {
                    self.redraw_if_visible(mount)?;
                }
                Ok(())
            }
            Update::Visible(on) => {
                self.visible = on;
                for (_, watch) in self.pages.iter().filter_map(|page| page.watch.as_ref()) {
                    watch.shown(on);
                }
                self.redraw_if_visible(mount)
            }
            Update::Resync => self.redraw(mount, true),
            Update::Event(flow, event) => self.dispatch(mount, &flow, event),
        }
    }

    fn dispatch(&mut self, mount: &Mount, flow: &str, event: UiEvent) -> Result<(), String> {
        self.refresh_ctx(mount);
        let ctx = self.ctx.clone();
        let refresh = matches!(event, UiEvent::Refresh);
        let (host, restored) = self.running(mount)?;
        let (patch, mut effects) = host.dispatch(event, &ctx).map_err(|e| e.to_string())?;
        let frame = if restored { Some(host.resync()) } else { patch };
        if let Some(frame) = frame {
            self.frame(mount, frame)?;
        }
        // Pull to refresh works without the script asking for it.
        if refresh
            && !effects
                .iter()
                .any(|e| matches!(e, HostEffect::RefreshPage { .. }))
        {
            effects.extend(self.ctx.pages.keys().map(|page| HostEffect::RefreshPage {
                page: page.clone(),
                args: Vec::new(),
            }));
        }
        let mut changed = false;
        for effect in effects {
            match effect {
                HostEffect::WatchPage { ref page, ref args }
                | HostEffect::RefreshPage { ref page, ref args }
                    if ScriptPage::named(page).is_none()
                        && ItemPage::parse(page, args).is_none() =>
                {
                    let force = matches!(effect, HostEffect::RefreshPage { .. });
                    let current = self.pages.iter_mut().find(|p| p.name == *page);
                    if force && args.is_empty() && current.is_some() {
                        self.refresh(mount, flow, page);
                        continue;
                    }
                    let Some(row) = ScriptPage::resolve(mount, page, args.clone()) else {
                        continue;
                    };
                    if let Some(current) = current {
                        if current.page.page == row.page {
                            if force {
                                self.refresh(mount, flow, page);
                            }
                            continue;
                        }
                        current.stop();
                        current.page = row;
                    } else {
                        self.pages.push(Followed {
                            name: page.clone(),
                            page: row,
                            watch: None,
                        });
                    }
                    self.subscribe(mount, flow);
                    if force {
                        self.refresh(mount, flow, page);
                    }
                    changed = true;
                }
                HostEffect::WatchPage { page, args } => {
                    if let Some(item) = ItemPage::parse(&page, &args) {
                        self.watch_item(mount, flow, page, item, false);
                        changed = true;
                    } else if args.is_empty()
                        && let Some(row) = ScriptPage::named(&page)
                        && !self.pages.iter().any(|p| p.name == page)
                    {
                        self.pages.push(Followed {
                            name: page,
                            page: row.clone(),
                            watch: None,
                        });
                        self.subscribe(mount, flow);
                        changed = true;
                    }
                }
                HostEffect::UnwatchPage { page, args } => {
                    let mut args = args;
                    args.sort();
                    let matching = self.pages.iter().any(|p| {
                        let PageId::Script { args: active, .. } = &p.page.page else {
                            return false;
                        };
                        p.name == page && *active == args
                    });
                    if args.is_empty() || matching {
                        self.pages.retain_mut(|p| {
                            if p.name != page {
                                return true;
                            }
                            p.stop();
                            false
                        });
                    } else if !self.items.get(&page).is_some_and(|current| {
                        ItemPage::parse(&page, &args).as_ref() == Some(current.page.as_ref())
                    }) {
                        continue;
                    }
                    self.items.remove(&page);
                    self.ctx.pages.remove(&page);
                    if let Some(row) = self.pages.iter().find(|p| p.name == page) {
                        self.ctx
                            .pages
                            .insert(page, row.page.view(&mount.core, &self.ctx, None));
                    }
                    changed = true;
                }
                HostEffect::RefreshPage { page, args } => {
                    let request = if args.is_empty() {
                        self.items.get(&page).map(|w| (*w.page).clone())
                    } else {
                        ItemPage::parse(&page, &args)
                    };
                    if let Some(item) = request {
                        if matches!(item, ItemPage::Biometric(day) if day == self.ctx.today)
                            && !self.items.contains_key(&page)
                            && self.pages.iter().any(|p| p.name == page)
                        {
                            self.refresh(mount, flow, &page);
                            continue;
                        }
                        if self.items.get(&page).is_some_and(|w| *w.page != item) {
                            continue;
                        }
                        self.watch_item(mount, flow, page, item, true);
                        changed = true;
                    } else if args.is_empty() {
                        self.refresh(mount, flow, &page);
                    }
                }
                HostEffect::SetSetting {
                    key,
                    value: vmate_domain::ui_ir::SettingValue::Bool { on },
                } if key == "weekly" && mount.screen == "timetable" => {
                    use vmate_domain::policy::settings_rows::{SettingChange, TimetableViewMode};
                    mount.core.settings.set(SettingChange::TimetableView {
                        value: if on {
                            TimetableViewMode::Weekly
                        } else {
                            TimetableViewMode::Agenda
                        },
                    });
                }
                HostEffect::TogglePending { day, index } => {
                    use vmate_domain::policy::{od_marks::OdMark, settings_rows::SettingChange};
                    use vtop_analytics::records::ClassStatus;
                    if mount.screen != "attendance" || !self.ctx.insights {
                        continue;
                    }
                    let Some(ItemPage::History(key)) =
                        self.items.get("attendance_detail").map(|w| w.page.as_ref())
                    else {
                        continue;
                    };
                    let Some(detail) = mount
                        .core
                        .cached_attendance_detail(flow.into(), key.clone())
                    else {
                        continue;
                    };
                    let marks: Vec<_> = detail
                        .classes
                        .iter()
                        .enumerate()
                        .filter(|(i, c)| {
                            c.day == day
                                && c.status == Some(ClassStatus::Absent)
                                && index.is_none_or(|n| n as usize == i + 1)
                        })
                        .map(|(_, c)| OdMark {
                            course_key: key.clone(),
                            day,
                            slot: c.slot.clone(),
                            start: c.start,
                        })
                        .collect();
                    if !marks.is_empty() {
                        let current = mount.core.settings().od_marks;
                        let on = !marks.iter().any(|m| current.contains(m));
                        mount
                            .core
                            .settings
                            .set(SettingChange::OdMarked { marks, on });
                        changed = true;
                    }
                }
                effect => notify(|| mount.listener.on_effect(effect)),
            }
        }
        if changed {
            self.redraw_if_visible(mount)?;
        }
        Ok(())
    }

    fn refresh_histories(&self, mount: &Mount) {
        if !self.visible
            || !self.ctx.insights
            || mount.semester.is_some()
            || !matches!(mount.screen.as_str(), "attendance" | "timetable")
        {
            return;
        }
        let Some(semester) = self.ctx.semester.clone() else {
            return;
        };
        let src = mount.screen.clone();
        let core = mount.core.clone();
        let tx = mount.engine.screens.tx.clone();
        let id = mount.id;
        let monday = self.ctx.today - (self.ctx.today + 3).rem_euclid(7);
        let flow = mint_flow_id("script.histories");
        mount
            .core
            .schedule
            .runtime
            .spawn(&flow.clone(), async move {
                if core.selected_semester().as_ref() != Some(&semester) {
                    return;
                }
                let keys = if src == "timetable" {
                    core.stale_attendance_details(flow.clone(), monday, 7)
                } else {
                    core.mismatched_attendance_details(flow.clone())
                };
                if !keys.is_empty()
                    && !core
                        .histories_refresh(flow, src, Some(semester.clone()), keys)
                        .await
                        .is_empty()
                {
                    drop(tx.send(Command::Update(id, Update::Histories(semester))));
                }
            })
            .detach();
    }

    fn refresh(&self, mount: &Mount, flow: &str, page: &str) {
        let followed = self
            .pages
            .iter()
            .find(|followed| followed.name == page)
            .or_else(|| {
                self.pages
                    .iter()
                    .find(|followed| followed.page.names.contains(&page))
            });
        let Some((_, watch)) = followed.and_then(|followed| followed.watch.clone()) else {
            tracing::warn!(page, "script refreshed a page it does not watch");
            return;
        };
        let flow = flow.to_owned();
        mount
            .core
            .schedule
            .runtime
            .spawn("script.refresh", async move {
                // PageWatch delivers any failure through the same snapshot channel.
                drop(watch.refresh(flow, "pull".into(), true).await);
            })
            .detach();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::pack::{decode_pack_archive, encode_pack_archive};
    use crate::runtime::ManualClock;
    use crate::script::test_factory_pack;
    use crate::store::fs::InMemoryFs;
    use vmate_domain::ui_ir::{UiAction, UiNodeKind, UiOp, validate_frame};
    use vmate_script::ui::apply_frame;
    use vtop_client::types::{MarksData, MarksRecord, SemesterData, SemesterInfo};

    struct Listener(mpsc::Sender<Result<UiFrame, ScriptUiError>>);

    impl UiListener for Listener {
        fn on_frame(&self, frame: UiFrame) {
            self.0.send(Ok(frame)).unwrap();
        }
        fn on_effect(&self, _: HostEffect) {}
        fn on_error(&self, _: u64, error: ScriptUiError) {
            self.0.send(Err(error)).unwrap();
        }
    }

    fn core() -> Arc<Core> {
        Core::open_simulated(
            "/data",
            Arc::new(InMemoryFs::new()),
            Arc::new(ManualClock::at(100_000)),
        )
        .unwrap()
    }

    #[test]
    fn script_cold_start_and_factory_catalog() {
        let dir = std::env::temp_dir().join(format!("vmate-script-{}", std::process::id()));
        let path = dir.to_string_lossy().into_owned();
        let core = Core::open("test".into(), path.clone(), path, crate::Shared::default()).unwrap();
        core.trim_memory();
        assert!(core.opened_scripts().is_none());
        assert!(!dir.join("packs").exists());
        let files = decode_pack_archive(test_factory_pack()).unwrap();
        assert!(!files.keys().any(|key| key.ends_with(".d.luau")));
        assert_eq!(
            decode_pack_archive(&encode_pack_archive(&files).unwrap()).unwrap(),
            files
        );
        let screens = core.list_script_screens();
        for id in ["marks", "attendance", "timetable"] {
            assert!(screens.iter().any(|meta| meta.id == id), "missing {id}");
        }
        assert_eq!(core.script_pack_status().active_slot, "A");
        assert!(core.set_script_safe_mode(true).unwrap().safe_mode);
        assert!(!core.set_script_safe_mode(false).unwrap().safe_mode);
        drop(core);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn script_factory_theme_builds_with_defaults_and_overrides() {
        use vmate_domain::ui_ir::{ThemeEnv, ThemeParamVal, ThemeRecipe};

        let core = core();
        let env = ThemeEnv::default();
        let themes = core.list_script_themes();
        assert!(themes.iter().any(|theme| theme.id == "nothing"));
        for theme in themes {
            let recipe = core
                .build_script_theme(theme.id.clone(), vec![], env)
                .unwrap();
            assert_eq!(recipe.id, theme.id);
            let defaults = theme
                .params
                .iter()
                .map(|param| ThemeParamVal {
                    key: param.key.clone(),
                    value: param.default_value,
                })
                .collect();
            assert_eq!(
                core.build_script_theme(theme.id.clone(), defaults, env)
                    .unwrap(),
                recipe
            );
            // On a black screen an atmosphere lights as little as it can.
            let black = ThemeEnv {
                dark: true,
                pure_black: true,
                reduced_motion: false,
            };
            let lit =
                |recipe: &ThemeRecipe| recipe.atmosphere.as_ref().map_or(0, |a| a.layers.len());
            let amoled = core
                .build_script_theme(theme.id.clone(), vec![], black)
                .unwrap();
            assert!(lit(&amoled) < lit(&recipe).max(1), "{}", theme.id);
            if theme.id == "nothing" {
                let no_led = ThemeParamVal {
                    key: "nothing.red".into(),
                    value: 0.0,
                };
                let changed = core
                    .build_script_theme(theme.id, vec![no_led], env)
                    .unwrap();
                assert_ne!(recipe.atmosphere, changed.atmosphere);
            }
        }
        assert!(
            core.build_script_theme("missing".into(), vec![], env)
                .is_err()
        );
    }

    pub(crate) fn seed(core: &Core) {
        let semesters = SemesterData {
            semesters: ["A", "B"]
                .into_iter()
                .map(|id| SemesterInfo {
                    id: id.into(),
                    name: id.into(),
                })
                .collect(),
            update_time: 100,
        };
        core.try_write(crate::SEMESTERS, &semesters).unwrap();
        for sem in ["A", "B"] {
            save_marks(core, sem, sem);
        }
        core.select_semester("pick".into(), "A".into()).unwrap();
    }

    pub(crate) fn save_marks(core: &Core, semester: &str, course: &str) {
        let data = MarksData {
            records: vec![MarksRecord {
                serial: "1".into(),
                coursecode: course.into(),
                coursetitle: "Algorithms".into(),
                coursetype: "TH".into(),
                faculity: "Faculty".into(),
                slot: "G1".into(),
                marks: vec![],
            }],
            semester_id: semester.into(),
            update_time: 100,
        };
        let dir = format!("pages/{semester}");
        core.shared.fs.create_dir_all(&core.at(&dir)).unwrap();
        core.try_write(&format!("{dir}/{}", crate::pages::marks::MARKS), &data)
            .unwrap();
    }

    pub(crate) fn shows(frame: &UiFrame, key: &str) -> bool {
        frame
            .ops
            .iter()
            .any(|op| matches!(op, UiOp::Put {node, ..} if node.key == key))
    }

    /// Opens Marks; its frames, checked as they arrive.
    pub(crate) fn open_marks(
        core: &Arc<Core>,
    ) -> (u64, mpsc::Receiver<Result<UiFrame, ScriptUiError>>) {
        open_screen(core, "marks")
    }

    pub(crate) fn open_screen(
        core: &Arc<Core>,
        name: &str,
    ) -> (u64, mpsc::Receiver<Result<UiFrame, ScriptUiError>>) {
        let (tx, rx) = mpsc::channel();
        let id = core
            .mount_screen("open".into(), name.into(), vec![], Arc::new(Listener(tx)))
            .unwrap();
        (id, rx)
    }

    pub(crate) fn next(rx: &mpsc::Receiver<Result<UiFrame, ScriptUiError>>, id: u64) -> UiFrame {
        let frame = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap()
            .unwrap();
        validate_frame(&frame).unwrap();
        assert_eq!(frame.mount_id, id);
        frame
    }

    pub(crate) fn expanded(frame: &UiFrame) -> bool {
        frame.ops.iter().any(|op| matches!(op, UiOp::Put {node, ..} if matches!(node.kind, UiNodeKind::Reveal {open: true, ..})))
    }

    #[test]
    fn screen_semester_is_local_and_validated() {
        let core = core();
        seed(&core);
        let mount = |sem: &str| {
            let (tx, rx) = mpsc::channel();
            core.mount_screen(
                "mount".into(),
                "marks".into(),
                vec![Param {
                    key: "semester".into(),
                    value: sem.into(),
                }],
                Arc::new(Listener(tx)),
            )
            .map(|id| (id, rx))
        };
        assert!(mount("../B").is_err());
        let (id, rx) = mount("B").unwrap();
        assert!(shows(&next(&rx, id), "B.theory"));
        assert_eq!(core.selected_semester().as_deref(), Some("A"));
        core.script_semester_changed("pick");
        core.resync_screen(id);
        assert!(shows(&next(&rx, id), "B.theory"));
        core.unmount_screen(id);
    }

    #[test]
    fn script_marks_patch_eviction_semester_and_unmount() {
        let core = core();
        seed(&core);
        let (id, rx) = open_marks(&core);
        let next = || next(&rx, id);
        let first = next();
        assert_eq!(first.base_rev, 0);
        assert!(!expanded(&first));
        core.send_ui_event(
            "tap".into(),
            id,
            UiEvent::Action {
                action: UiAction {
                    name: "toggle".into(),
                    arg: Some("A.theory".into()),
                },
            },
        );
        let patch = next();
        assert_eq!(patch.base_rev, first.rev);
        assert!(expanded(&apply_frame(&first, &patch).unwrap()));
        core.trim_memory();
        core.resync_screen(id);
        let restored = next();
        assert!(restored.rev > patch.rev);
        assert_eq!(restored.base_rev, 0);
        assert!(expanded(&restored));
        core.semester_pick("switch".into(), "B".into()).unwrap();
        let changed = next();
        assert_eq!(changed.base_rev, restored.rev);
        let updated = apply_frame(&restored, &changed).unwrap();
        assert!(!expanded(&updated));
        assert!(shows(&updated, "B.theory"));
        core.unmount_screen(id);
        core.resync_screen(id);
        assert!(matches!(
            rx.recv_timeout(std::time::Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }
    #[test]
    fn script_marks_follows_its_page_watch() {
        let core = core();
        seed(&core);
        let (id, rx) = open_marks(&core);
        let next = || next(&rx, id);
        let first = next();
        // Let the watch's own opening snapshots through, so only the refresh is left to deliver.
        core.schedule.runtime.step_all();
        core.resync_screen(id);
        assert_eq!(next(), first);

        save_marks(&core, "A", "C");
        core.send_ui_event("pull".into(), id, UiEvent::Refresh);
        // Commands run in order: once this answers, the refresh was handed to the watch.
        core.resync_screen(id);
        assert!(shows(&next(), "A.theory"));
        assert!(core.schedule.runtime.step_all() > 0);
        let patch = next();
        assert_eq!(patch.base_rev, first.rev);
        let shown = apply_frame(&first, &patch).unwrap();
        assert!(shows(&shown, "C.theory") && !shows(&shown, "A.theory"));

        // Hidden, it draws nothing until it shows again.
        core.set_screen_visible(id, false);
        core.semester_pick("switch".into(), "B".into()).unwrap();
        core.set_screen_visible(id, true);
        let mut shown = shown;
        let back = loop {
            let update = next();
            if !update.ops.is_empty() {
                break update;
            }
            assert_eq!(update.page_statuses[0].page, "marks");
            shown = apply_frame(&shown, &update).unwrap();
        };
        assert_eq!(back.base_rev, shown.rev);
        assert!(shows(&apply_frame(&shown, &back).unwrap(), "B.theory"));

        // Trimmed while on screen, it still follows changes, as a whole frame.
        core.trim_memory();
        core.semester_pick("switch".into(), "A".into()).unwrap();
        let whole = next();
        assert!(whole.base_rev == 0 && whole.rev > back.rev);
        assert!(shows(&whole, "C.theory"));
        core.unmount_screen(id);
    }

    #[test]
    fn script_marks_opened_before_a_semester_is_picked_fills_in_after() {
        let core = core();
        let (id, rx) = open_marks(&core);
        let first = next(&rx, id);
        assert!(!shows(&first, "A.theory"));
        core.schedule.runtime.step_all();
        seed(&core);
        let mut frame = first;
        loop {
            let patch = next(&rx, id);
            frame = apply_frame(&frame, &patch).unwrap();
            if !patch.ops.is_empty() {
                break;
            }
            assert_eq!(frame.page_statuses[0].page, "marks");
        }
        assert!(shows(&frame, "A.theory"));
        core.unmount_screen(id);
    }
}
