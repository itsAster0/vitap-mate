//! A signed-in core whose VTOP is the parser snapshots (`vtop-proto/tests/fixtures`), for tests
//! of what goes through [`Core::page`] and the fetch queue. Nothing leaves the process.

use std::sync::{Arc, Mutex};

use futures::FutureExt;
use serde_json::Value;

use crate::runtime::ManualClock;
use crate::{Account, Core, Session, Shared};
use vmate_domain::policy::problem::CoreError;

/// The semester the snapshots are of.
pub(crate) const SEMESTER: &str = "AP2026271";

/// A spec's snapshot, None for one without.
fn snapshot(name: &str) -> Option<&'static str> {
    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!(
                "../../vtop-proto/tests/fixtures/",
                $name,
                ".expected.json"
            ))
        };
    }
    Some(match name {
        "semesters" => fixture!("semesters"),
        "attendance" => fixture!("attendance"),
        "full_attendance" => fixture!("full_attendance"),
        "timetable" => fixture!("timetable"),
        "marks" => fixture!("marks"),
        "exam_schedule" => fixture!("exam_schedule"),
        "biometric" => fixture!("biometric"),
        "grade_details" => fixture!("grade_details"),
        "grade_history" => fixture!("grade_history"),
        "profile" => fixture!("profile"),
        "mentor" => fixture!("mentor"),
        _ => return None,
    })
}

#[derive(Default)]
struct State {
    /// Each request: the spec's name, then its argument values.
    asked: Vec<String>,
    /// Requests wait while this is open.
    hold: Option<async_channel::Receiver<()>>,
}

/// VTOP for [`signed_in`]'s core: it answers every spec with its snapshot (an error without
/// one) and tells `entered` of each request as it comes.
#[derive(Clone)]
pub(crate) struct Vtop {
    state: Arc<Mutex<State>>,
    pub(crate) entered: async_channel::Receiver<String>,
    tell: async_channel::Sender<String>,
}

impl Vtop {
    /// Requests wait until the returned sender is closed (or dropped).
    pub(crate) fn shut(&self) -> async_channel::Sender<()> {
        let (open, hold) = async_channel::bounded(1);
        self.state.lock().unwrap().hold = Some(hold);
        open
    }

    /// The requests so far, each as `name` or `name:arg,arg`.
    pub(crate) fn asked(&self) -> Vec<String> {
        self.state.lock().unwrap().asked.clone()
    }

    fn answer(
        &self,
        name: &'static str,
        args: Vec<String>,
    ) -> futures::future::BoxFuture<'static, Result<Value, CoreError>> {
        let asked = if args.is_empty() {
            name.to_owned()
        } else {
            format!("{name}:{}", args.join(","))
        };
        let hold = {
            let mut state = self.state.lock().unwrap();
            state.asked.push(asked.clone());
            state.hold.clone()
        };
        let _ = self.tell.try_send(asked);
        async move {
            if let Some(hold) = hold {
                let _ = hold.recv().await;
            }
            let text = snapshot(name).ok_or_else(|| CoreError::Other {
                reason: format!("no snapshot of {name}"),
            })?;
            serde_json::from_str(text).map_err(|error| CoreError::Other {
                reason: error.to_string(),
            })
        }
        .boxed()
    }
}

/// A core on `clock`, signed in with [`SEMESTER`] picked, over [`Vtop`].
pub(crate) fn signed_in(name: &str, clock: &ManualClock) -> (Arc<Core>, Vtop) {
    let dir = std::env::temp_dir().join(format!("vmate-core-vtop-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (tell, entered) = async_channel::unbounded();
    let vtop = Vtop {
        state: Arc::default(),
        entered,
        tell,
    };
    let answers = vtop.clone();
    let shared = Shared {
        test_pages: Some(Arc::new(move |name, args| answers.answer(name, args))),
        ..Shared::default()
    };
    let core = Core::for_test_with_clock(&dir, shared, Arc::new(clock.clone())).into_arc();
    std::fs::write(core.at(crate::SEMESTERS), snapshot("semesters").unwrap()).unwrap();
    core.select_semester("f".into(), SEMESTER.into()).unwrap();
    let account = Account {
        username: "22BCE0001".into(),
        password: "pw".into(),
        registration_number: None,
    };
    core.install(Session::new(account, &core.shared).unwrap());
    (core, vtop)
}
