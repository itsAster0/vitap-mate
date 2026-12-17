//! A single worker owns all non-Send Luau state. Even reentrant listener calls only
//! enqueue work, so a frame and its effects finish before the next event runs.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use serde_json::{Value, json};
use vmate_domain::policy::page_state::{PageActivity, PageId, PageSnapshot, PageStatus};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::ui_ir::{HostEffect, Kv, ScriptUiError, UiEvent, UiFrame};
use vmate_script::ui::{ScreenCtx, ScreenHost, ScriptKvStore};
use vtop_client::types::MarksData;

use crate::pack::LoadedPack;
use crate::script::{UiClock, error};
use crate::{Core, PageListener, PageWatch};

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
    pack: Arc<LoadedPack>,
}

impl Mount {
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

impl ScreenRuntime {
    pub(crate) fn start() -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("vmate-screens".into())
            .spawn(move || {
                let mut screens = BTreeMap::new();
                for command in rx {
                    match command {
                        Command::Mount(mount, flow) => match Screen::open(&mount, flow) {
                            Ok(screen) => {
                                screens.insert(mount.id, (mount, screen));
                            }
                            Err(trace) => mount.failed(trace),
                        },
                        Command::Update(id, update) => {
                            if let Some((mount, screen)) = screens.get_mut(&id)
                                && let Err(trace) = screen.update(mount, update)
                            {
                                mount.failed(trace);
                            }
                        }
                        Command::Unmount(id) => {
                            screens.remove(&id);
                        }
                        Command::Semester(flow) => {
                            for (mount, screen) in screens.values_mut() {
                                screen.subscribe(mount, flow.clone());
                                if let Err(trace) = screen.redraw_if_visible(mount) {
                                    mount.failed(trace);
                                }
                            }
                        }
                        Command::Trim => {
                            for (mount, screen) in screens.values_mut() {
                                if let Err(trace) = screen.trim() {
                                    mount.failed(trace);
                                }
                            }
                        }
                    }
                }
            })?;
        Ok(Self {
            next: AtomicU64::new(1),
            tx,
        })
    }
}

impl Core {
    pub fn mount_screen(
        self: &Arc<Self>,
        flow: String,
        screen_id: String,
        params: Vec<Kv>,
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
        if let Some(Ok(engine)) = self.scripts.get()
            && engine.screens.tx.send(command).is_err()
        {
            tracing::warn!("script UI worker stopped");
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

enum VmState {
    Running(ScreenHost),
    Saved(String),
}

struct Screen {
    vm: VmState,
    store: Rc<RefCell<ScriptKvStore>>,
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

fn host(mount: &Mount, store: &Rc<RefCell<ScriptKvStore>>) -> Result<ScreenHost, String> {
    ScreenHost::from_pack(
        mount.pack.source.clone(),
        UiClock(mount.core.schedule.runtime.clock().clone()),
        Some(store.clone()),
    )
    .map_err(|e| e.to_string())
}

impl Screen {
    fn open(mount: &Mount, flow: String) -> Result<Self, String> {
        let store = Rc::default();
        let mut host = host(mount, &store)?;
        let mut ctx = ScreenCtx {
            item: mount.item.clone(),
            semester: mount.core.selected_semester(),
            ..ScreenCtx::default()
        };
        context(&mount.core, &mut ctx);
        let (meta, _) = host
            .mount(mount.id, &mount.path, &ctx)
            .map_err(|e| e.to_string())?;
        if meta.id != mount.screen {
            return Err("Screen metadata does not match the pack entry".into());
        }
        let pages = host.pages().map_err(|e| e.to_string())?;
        for page in pages {
            if page != "marks" {
                return Err(format!("Unsupported script page: {page}"));
            }
            ctx.pages.insert(
                page.clone(),
                marks_page(&mount.core, ctx.semester.as_deref(), None),
            );
        }
        if !ctx.pages.is_empty() {
            host.update_ctx(&ctx).map_err(|e| e.to_string())?;
        }
        let frame = host.resync();
        let mut screen = Self {
            vm: VmState::Running(host),
            store,
            ctx,
            visible: true,
            marks: None,
            offset: 0,
        };
        screen.subscribe(mount, flow);
        screen.frame(mount, frame)?;
        // A full disk must not take down a screen that just rendered: the next mount tries again.
        if let Some(Ok(engine)) = mount.core.scripts.get()
            && Arc::ptr_eq(&engine.packs.active(), &mount.pack)
            && let Err(error) = engine.packs.mark_healthy()
        {
            tracing::warn!(%error, "script pack health not saved");
        }
        Ok(screen)
    }

    fn subscribe(&mut self, mount: &Mount, flow: String) {
        if let Some(watch) = self.marks.take() {
            watch.stop();
        }
        self.ctx.semester = mount.core.selected_semester();
        if let Some(page) = self.ctx.pages.get_mut("marks") {
            *page = marks_page(&mount.core, self.ctx.semester.as_deref(), None);
            // Without a picked semester the watch answers Failed, not an endless Loading.
            if let Some(Ok(engine)) = mount.core.scripts.get() {
                let listener = MarksListener {
                    tx: engine.screens.tx.clone(),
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
            let mut host = host(mount, &self.store)?;
            // remount_with_state requires a live mount. Its fresh-VM counterpart
            // restores without calling init (and replaying its side effects).
            host.mount_with_state(mount.id, &mount.path, state, &self.ctx)
                .map_err(|e| e.to_string())?;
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
mod tests {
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
        assert!(core.scripts.get().is_none());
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

    fn seed(core: &Core) {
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

    fn save_marks(core: &Core, semester: &str, course: &str) {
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

    fn shows(frame: &UiFrame, key: &str) -> bool {
        frame
            .ops
            .iter()
            .any(|op| matches!(op, UiOp::Put {node, ..} if node.key == key))
    }

    /// Opens Marks; its frames, checked as they arrive.
    fn open_marks(core: &Arc<Core>) -> (u64, mpsc::Receiver<Result<UiFrame, ScriptUiError>>) {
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

    fn next(rx: &mpsc::Receiver<Result<UiFrame, ScriptUiError>>, id: u64) -> UiFrame {
        let frame = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap()
            .unwrap();
        validate_frame(&frame).unwrap();
        assert_eq!(frame.mount_id, id);
        frame
    }

    fn expanded(frame: &UiFrame) -> bool {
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
