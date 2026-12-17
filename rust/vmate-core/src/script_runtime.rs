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

use serde_json::{Value, json};
use vmate_domain::policy::page_state::{PageActivity, PageId, PageSnapshot, PageStatus};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::ui_ir::{HostEffect, Kv as Param, ScreenMeta, ScriptUiError, UiEvent, UiFrame};
use vmate_script::ui::{ScreenCtx, ScreenHost, ScriptKvStore};
use vtop_client::types::MarksData;

use crate::obs::mint_flow_id;
use crate::pack::LoadedPack;
use crate::script::{Engine, UiClock, error};
use crate::{Core, PageListener, PageWatch};

/// [`ScriptKvStore`]'s own limit, for reading its file.
const MAX_STORE_BYTES: usize = 256 * 1024;

pub trait UiListener: Send + Sync {
    fn on_frame(&self, frame: UiFrame);
    fn on_effect(&self, effect: HostEffect);
    fn on_error(&self, mount_id: u64, error: ScriptUiError);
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
    id: u64,
    screen: String,
    path: String,
    item: Option<String>,
    listener: Arc<dyn UiListener>,
    core: Arc<Core>,
    engine: Arc<Engine>,
    pack: Arc<LoadedPack>,
}

impl Mount {
    /// Takes the running pack; false when this mount is on it already, or it has no such screen
    /// (one on screen then stays on its old pack).
    fn adopt(&mut self) -> bool {
        let pack = self.engine.packs.active();
        if Arc::ptr_eq(&pack, &self.pack) {
            return false;
        }
        let Ok(path) = pack.entry(&format!("screen_{}", self.screen)) else {
            return false;
        };
        self.path = path.to_owned();
        self.pack = pack;
        true
    }

    /// The script failed. A pack on trial is left for the last good one, whose `Swap` draws this
    /// screen again; otherwise the student hears it.
    fn fault(&self, trace: String) {
        let next = self.engine.recover(&self.core, &self.pack);
        let redrawn =
            next.is_some_and(|pack| pack.entry(&format!("screen_{}", self.screen)).is_ok());
        if !redrawn {
            self.failed(trace);
        }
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
    /// Another pack runs now: every screen moves to it with its state.
    Swap,
    Trim,
}

enum Update {
    Event(String, UiEvent),
    Visible(bool),
    Resync,
    Page {
        semester: Option<String>,
        status: PageStatus,
    },
}

/// A mounted screen: drawing, or what it needs to draw once a pack that can arrives.
enum Slot {
    Up(Box<Screen>),
    Down(Resume),
}

/// What a screen keeps from one pack to the next.
struct Resume {
    state: Option<String>,
    kv: Rc<Kv>,
    visible: bool,
    offset: u32,
}

impl Slot {
    /// Draws a screen that is down with its mount's pack.
    fn open(&mut self, mount: &Mount, flow: String) {
        let Self::Down(resume) = self else { return };
        match Screen::open(mount, resume, flow) {
            Ok(screen) => {
                screen.kv.save(&mount.core);
                *self = Self::Up(Box::new(screen));
                mount.engine.rendered(&mount.pack);
            }
            Err(trace) => {
                // What a failing pack stored must not trip the one that takes over.
                resume.kv.revert();
                mount.fault(trace);
            }
        }
    }

    /// Runs `work` on a screen that is up.
    fn run(&mut self, mount: &Mount, work: impl FnOnce(&mut Screen) -> Result<(), String>) {
        if let Self::Up(screen) = self {
            let done = work(screen);
            screen.kv.save(&mount.core);
            if let Err(trace) = done {
                mount.fault(trace);
            }
        }
    }
}

fn work(commands: mpsc::Receiver<Command>) {
    let mut screens = BTreeMap::<u64, (Mount, Slot)>::new();
    for command in commands {
        match command {
            Command::Mount(mut mount, flow) => {
                // Packs may have switched since the call.
                mount.adopt();
                // Two mounts of one screen share its store, or each would undo the other's.
                let shared = screens.values().find_map(|(other, slot)| {
                    (other.screen == mount.screen).then(|| match slot {
                        Slot::Up(screen) => screen.kv.clone(),
                        Slot::Down(resume) => resume.kv.clone(),
                    })
                });
                let mut slot = Slot::Down(Resume {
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
            Command::Semester(flow) => {
                for (mount, slot) in screens.values_mut() {
                    slot.run(mount, |screen| {
                        screen.subscribe(mount, flow.clone());
                        screen.redraw_if_visible(mount)
                    });
                }
            }
            Command::Swap => {
                let flow = mint_flow_id("script.swap");
                for (mount, slot) in screens.values_mut() {
                    if !mount.adopt() {
                        continue;
                    }
                    if let Slot::Up(screen) = slot {
                        *slot = Slot::Down(screen.resume());
                    }
                    slot.open(mount, flow.clone());
                }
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
        let pack = engine.packs.active();
        let path = pack.entry(&format!("screen_{screen_id}"))?.to_owned();
        let id = engine
            .screens
            .next
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| error("Screen IDs exhausted"))?;
        let mount = Mount {
            id,
            screen: screen_id,
            path,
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

    pub(crate) fn script_semester_changed(&self, flow: &str) {
        self.post(Command::Semester(flow.into()));
    }
}

struct MarksListener {
    tx: mpsc::Sender<Command>,
    id: u64,
    semester: Option<String>,
}

impl PageListener for MarksListener {
    fn on_snapshot(&self, snapshot: PageSnapshot) {
        // PageContent is an analytics view. Scripts consume the original cached wire record.
        let update = Update::Page {
            semester: self.semester.clone(),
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
    Running(ScreenHost),
    Saved(String),
}

struct Screen {
    vm: VmState,
    kv: Rc<Kv>,
    ctx: ScreenCtx,
    visible: bool,
    marks: Option<Arc<PageWatch>>,
    // A new ScreenHost starts at rev 1. Keep revisions monotonic across evictions.
    offset: u32,
}

impl Drop for Screen {
    fn drop(&mut self) {
        if let Some(watch) = self.marks.take() {
            watch.stop();
        }
    }
}

fn context(core: &Core, ctx: &mut ScreenCtx) {
    ctx.now_ms = core.schedule.runtime.now_ms();
    ctx.today = vtop_analytics::records::ist_day(ctx.now_ms);
    ctx.demo = core.is_demo();
    let settings = core.settings();
    ctx.insights = settings.calculated_insights;
    ctx.settings
        .insert("semester_picker".into(), settings.semester_picker.into());
    ctx.settings
        .insert("calculated_insights".into(), ctx.insights.into());
}

fn marks_page(core: &Core, semester: Option<&str>, status: Option<PageStatus>) -> Value {
    let refreshing = match status {
        Some(PageStatus::Loading { .. }) => return json!({"status": "loading"}),
        Some(PageStatus::Failed { problem }) => {
            return json!({"status": "failed", "message": problem.message});
        }
        Some(PageStatus::Ready {
            activity: PageActivity::Refreshing { .. },
            ..
        }) => true,
        _ => false,
    };
    let Some(data) =
        semester.and_then(|id| core.read_page_in::<MarksData>(id, crate::pages::marks::MARKS))
    else {
        return json!({"status": "loading"});
    };
    json!({"status": "ready", "updated_at": data.update_time, "refreshing": refreshing, "data": data})
}

/// The screen in a new VM: from `state`, without `init` and its side effects, or from the start
/// when there is none or this pack can't read it.
fn boot(
    mount: &Mount,
    kv: &Kv,
    state: Option<&str>,
    ctx: &ScreenCtx,
) -> Result<(ScreenHost, ScreenMeta), String> {
    let host = || {
        ScreenHost::from_pack(
            mount.pack.source.clone(),
            UiClock(mount.core.schedule.runtime.clock().clone()),
            Some(kv.store.clone()),
        )
        .map_err(|e| e.to_string())
    };
    if let Some(state) = state {
        let mut host = host()?;
        match host.mount_with_state(mount.id, &mount.path, state, ctx) {
            Ok((meta, _)) => return Ok((host, meta)),
            Err(_) => tracing::warn!(screen = mount.screen, "script state not restored"),
        }
    }
    let mut host = host()?;
    let (meta, _) = host
        .mount(mount.id, &mount.path, ctx)
        .map_err(|e| e.to_string())?;
    Ok((host, meta))
}

impl Screen {
    fn open(mount: &Mount, resume: &Resume, flow: String) -> Result<Self, String> {
        let mut ctx = ScreenCtx {
            item: mount.item.clone(),
            semester: mount.core.selected_semester(),
            ..ScreenCtx::default()
        };
        context(&mount.core, &mut ctx);
        // Before `init`, which may store what the page shows. Which pages a screen declares is
        // known only once it is mounted.
        let marks = marks_page(&mount.core, ctx.semester.as_deref(), None);
        ctx.pages.insert("marks".into(), marks);
        let (mut host, meta) = boot(mount, &resume.kv, resume.state.as_deref(), &ctx)?;
        if meta.id != mount.screen {
            return Err("Screen metadata does not match the pack entry".into());
        }
        let pages = host.pages().map_err(|e| e.to_string())?;
        if let Some(page) = pages.iter().find(|page| *page != "marks") {
            return Err(format!("Unsupported script page: {page}"));
        }
        if pages.is_empty() {
            ctx.pages.clear();
            host.update_ctx(&ctx).map_err(|e| e.to_string())?;
        }
        let frame = host.resync();
        let mut screen = Self {
            vm: VmState::Running(host),
            kv: resume.kv.clone(),
            ctx,
            visible: resume.visible,
            marks: None,
            offset: resume.offset,
        };
        screen.frame(mount, frame)?;
        screen.subscribe(mount, flow);
        Ok(screen)
    }

    /// What carries over to another pack's VM.
    fn resume(&self) -> Resume {
        let (state, drawn) = match &self.vm {
            VmState::Running(host) => (host.export_state_json().ok(), host.resync().rev),
            VmState::Saved(state) => (Some(state.clone()), 0),
        };
        Resume {
            state,
            kv: self.kv.clone(),
            visible: self.visible,
            offset: self.offset.saturating_add(drawn),
        }
    }

    fn subscribe(&mut self, mount: &Mount, flow: String) {
        if let Some(watch) = self.marks.take() {
            watch.stop();
        }
        self.ctx.semester = mount.core.selected_semester();
        if let Some(page) = self.ctx.pages.get_mut("marks") {
            *page = marks_page(&mount.core, self.ctx.semester.as_deref(), None);
            // Without a picked semester the watch answers Failed, not an endless Loading.
            let listener = MarksListener {
                tx: mount.engine.screens.tx.clone(),
                id: mount.id,
                semester: self.ctx.semester.clone(),
            };
            let watch = mount.core.clone().page_watch(
                flow,
                PageId::Marks,
                String::new(),
                Arc::new(listener),
            );
            watch.shown(self.visible);
            self.marks = Some(watch);
        }
    }

    fn frame(&self, mount: &Mount, mut frame: UiFrame) -> Result<(), String> {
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
            let (host, _) = boot(mount, &self.kv, Some(state), &self.ctx)?;
            self.vm = VmState::Running(host);
            restored = true;
        }
        match &mut self.vm {
            VmState::Running(host) => Ok((host, restored)),
            VmState::Saved(_) => Err("Screen could not be restored".into()),
        }
    }

    /// Draws the current context: a patch, or a whole frame when `full` or just restored.
    fn redraw(&mut self, mount: &Mount, full: bool) -> Result<(), String> {
        context(&mount.core, &mut self.ctx);
        let ctx = self.ctx.clone();
        let (host, restored) = self.running(mount)?;
        let patch = host.update_ctx(&ctx).map_err(|e| e.to_string())?;
        let frame = if full || restored {
            Some(host.resync())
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
            Update::Page { semester, status } => {
                // A watch replaced by a semester pick may still have had a snapshot queued.
                if semester != self.ctx.semester {
                    return Ok(());
                }
                let page = marks_page(&mount.core, semester.as_deref(), Some(status));
                self.ctx.pages.insert("marks".into(), page);
                self.redraw_if_visible(mount)
            }
            Update::Visible(on) => {
                self.visible = on;
                if let Some(watch) = &self.marks {
                    watch.shown(on);
                }
                self.redraw_if_visible(mount)
            }
            Update::Resync => self.redraw(mount, true),
            Update::Event(flow, event) => self.dispatch(mount, &flow, event),
        }
    }

    fn dispatch(&mut self, mount: &Mount, flow: &str, event: UiEvent) -> Result<(), String> {
        context(&mount.core, &mut self.ctx);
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
            && self.marks.is_some()
            && !effects
                .iter()
                .any(|e| matches!(e, HostEffect::RefreshPage { .. }))
        {
            effects.push(HostEffect::RefreshPage {
                page: "marks".into(),
                args: Vec::new(),
            });
        }
        for effect in effects {
            match effect {
                HostEffect::RefreshPage { page, .. } => self.refresh(mount, flow, &page),
                effect => notify(|| mount.listener.on_effect(effect)),
            }
        }
        Ok(())
    }

    fn refresh(&self, mount: &Mount, flow: &str, page: &str) {
        let Some(watch) = self.marks.clone().filter(|_| page == "marks") else {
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
    use crate::script::EMBEDDED_PACK;
    use crate::store::fs::InMemoryFs;
    use vmate_domain::ui_ir::{UiAction, UiNodeKind, UiOp, validate_frame};
    use vmate_script::ui::apply_frame;
    use vtop_client::types::{MarksRecord, SemesterData, SemesterInfo};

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
    fn script_cold_start_and_embedded_catalog() {
        let dir = std::env::temp_dir().join(format!("vmate-script-{}", std::process::id()));
        let path = dir.to_string_lossy().into_owned();
        let core = Core::open("test".into(), path.clone(), path, crate::Shared::default()).unwrap();
        core.trim_memory();
        assert!(core.opened_scripts().is_none());
        assert!(!dir.join("packs").exists());
        let files = decode_pack_archive(EMBEDDED_PACK).unwrap();
        assert!(!files.keys().any(|key| key.ends_with(".d.luau")));
        assert_eq!(encode_pack_archive(&files).unwrap(), EMBEDDED_PACK);
        assert!(
            core.list_script_screens()
                .iter()
                .any(|meta| meta.id == "marks")
        );
        assert_eq!(core.script_pack_status().active_slot, "Embedded");
        assert!(core.set_script_safe_mode(true).unwrap().safe_mode);
        assert!(!core.set_script_safe_mode(false).unwrap().safe_mode);
        drop(core);
        std::fs::remove_dir_all(dir).unwrap();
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
        let (tx, rx) = mpsc::channel();
        let id = core
            .mount_screen(
                "open".into(),
                "marks".into(),
                vec![],
                Arc::new(Listener(tx)),
            )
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
        let back = next();
        assert_eq!(back.base_rev, patch.rev);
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
        let patch = next(&rx, id);
        assert!(shows(&apply_frame(&first, &patch).unwrap(), "A.theory"));
    }
}
