//! Adapt a Luau coroutine to VtopClient's signed page machine. The VM is
//! thread-affine. Only native requests and validated replies cross the channel.
use super::*;
use serde::de::DeserializeOwned;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::sync::mpsc;
use vmate_domain::client_config::{ScopeMode, page_scope};
use vmate_domain::pack_state::PackErrorPhase;
use vmate_domain::policy::page_state::{PageContent, PageData, PageId};
use vmate_script::protocol::{
    Args, HttpResponse, PageStep, ScriptHttpRequest, VtopPageMachine, install_protocol_globals,
};
use vtop_client::{
    VtopClient, VtopError, VtopResult,
    http::{Request, Response},
    machine::{Machine, Signed, Step, signed_page},
    spec::{PageSpec, Query, Start},
};

struct Page {
    source: PackSource,
    entry: String,
    name: String,
    clock: Arc<dyn crate::runtime::Clock>,
}

thread_local! {
    // PageSpec::build is a function pointer. Scope its input to this fetch's
    // polls, so concurrent clients never share a pack, session or VM.
    static PAGE: RefCell<Option<Page>> = const {RefCell::new(None)};
}

fn build(query: &Query<'_>) -> VtopResult<Start<Value>> {
    let page = PAGE.take().ok_or(VtopError::InvalidResponse)?;
    let semester = query
        .semester
        .map(vtop_client::inputs::SemesterId::parse)
        .transpose()?;
    let args = query
        .args
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Ok(Box::new(move |signed, _| {
        let (answers, rx) = mpsc::channel();
        let (tx, steps) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("vmate-page".into())
            .spawn(move || {
                let result = page.drive(
                    signed,
                    semester.as_ref().map(|s| s.as_str()),
                    args,
                    &rx,
                    &tx,
                );
                // The fetch can be cancelled while the script is running.
                drop(tx.send(Step::Done(result)));
            });
        if worker.is_err() {
            warn!("page worker unavailable");
        }
        Box::new(Bridge { answers, steps })
    }))
}

struct Bridge {
    answers: mpsc::Sender<HttpResponse>,
    steps: mpsc::Receiver<Step<Value>>,
}

impl Machine for Bridge {
    type Output = Value;
    fn start(&mut self) -> Step<Value> {
        self.steps
            .recv()
            .unwrap_or(Step::Done(Err(VtopError::InvalidResponse)))
    }
    fn feed(&mut self, response: Response) -> Step<Value> {
        let body = match signed_page(&response) {
            Ok(body) => body,
            Err(err) => return Step::Done(Err(err)),
        };
        let answer = HttpResponse {
            status: response.status,
            url: response.url,
            location: None,
            body,
        };
        if self.answers.send(answer).is_err() {
            return Step::Done(Err(VtopError::InvalidResponse));
        }
        self.start()
    }
}

fn parse_error(err: impl ToString) -> VtopError {
    VtopError::ParseError(telemetry::scrub(&err.to_string()))
}

impl Page {
    fn drive(
        self,
        signed: Signed,
        semester: Option<&str>,
        args: Args,
        rx: &mpsc::Receiver<HttpResponse>,
        tx: &mpsc::Sender<Step<Value>>,
    ) -> VtopResult<Value> {
        let vm = Vm::with_setup(
            VmProfile::Worker,
            UiClock(self.clock),
            Capabilities::default(),
            self.source,
            TracingSink::default(),
            |lua| install_protocol_globals(lua, false),
        )
        .map_err(parse_error)?;
        let source = format!(
            "local m = import({}) return if m.name then m else m[{}]",
            Value::String(self.entry),
            Value::String(self.name.clone())
        );
        let mut machine = VtopPageMachine::new(
            vm,
            &source,
            semester,
            &args,
            signed.csrf,
            signed.registration_number,
        )
        .map_err(parse_error)?;
        if machine.meta.name != self.name {
            return Err(parse_error(
                "Page metadata does not match the requested page",
            ));
        }
        let mut step = machine.start().map_err(parse_error)?;
        for _ in 0..=16 {
            let request = match step {
                PageStep::Done(raw) => return machine.parse_raw(&raw, &args).map_err(parse_error),
                PageStep::Request(ScriptHttpRequest::Get { path }) => {
                    Request::get(format!("{}{path}", signed.base_url))
                }
                PageStep::Request(ScriptHttpRequest::Post {
                    path,
                    form,
                    multipart,
                }) => {
                    let url = format!("{}{path}", signed.base_url);
                    let pairs = form
                        .iter()
                        .map(|(k, v)| (k.as_str(), v.as_str()))
                        .collect::<Vec<_>>();
                    if multipart {
                        Request::multipart(url, &pairs)
                    } else {
                        Request::form(url, &pairs)
                    }
                }
            };
            tx.send(Step::Send(request))
                .map_err(|_| VtopError::InvalidResponse)?;
            let response = rx.recv().map_err(|_| VtopError::InvalidResponse)?;
            step = machine.resume(response).map_err(parse_error)?;
        }
        Err(parse_error("page request budget exceeded"))
    }
}

fn module(name: &str) -> &str {
    match name {
        "full_attendance" => "attendance_detail",
        "exam_schedule" => "exams",
        "academic_calendar" => "calendar",
        "faculty_directory" => "faculty",
        "general_outing" | "weekend_outing" | "vacation_outing" => "outings",
        "course_page_courses" | "course_page_classes" | "course_page_detail" => "coursepage",
        _ => name,
    }
}

fn valid_name(name: &str) -> bool {
    (1..=48).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

pub(crate) fn page_entry(pack: &LoadedPack, name: &str) -> Option<String> {
    if !valid_name(name) {
        return None;
    }
    let alias = module(name);
    pack.toml
        .entries
        .get(&format!("page_{name}"))
        .or_else(|| pack.toml.entries.get(&format!("page_{alias}")))
        .cloned()
        .or_else(|| {
            let path = format!("vtop/{name}.luau");
            pack.source.get(&path).map(|_| path)
        })
}

impl Core {
    pub(crate) async fn fetch_live<T: DeserializeOwned>(
        &self,
        client: &VtopClient,
        spec: &PageSpec<T>,
        query: &Query<'_>,
    ) -> VtopResult<T> {
        Box::pin(self.run_vtop_page_script(client, spec.name, spec.name, query)).await
    }

    async fn run_vtop_page_script<T: DeserializeOwned>(
        &self,
        client: &VtopClient,
        name: &str,
        context: &'static str,
        query: &Query<'_>,
    ) -> VtopResult<T> {
        let engine = self.script_engine().map_err(parse_error)?;
        let scripted = PageSpec {
            name: context,
            args: &[],
            file: "",
            build,
            is_empty: |_| false,
        };
        loop {
            let mut pack = engine.active();
            let path = page_entry(&pack, name)
                .or_else(|| {
                    if pack.slot == SlotId::Embedded {
                        return None;
                    }
                    pack = engine.packs.fallback(&engine.packs.snapshot());
                    page_entry(&pack, name)
                })
                .or_else(|| {
                    pack = engine.packs.embedded();
                    page_entry(&pack, name)
                })
                .ok_or_else(|| parse_error("Unknown script page"))?;
            let entry = path.as_str();
            let page = Page {
                source: pack.source.clone(),
                entry: entry.into(),
                name: name.to_owned(),
                clock: self.shared.runtime.clock().clone(),
            };
            let value = crate::runtime::scoped(
                &PAGE,
                page,
                crate::remote::route::vtop_only(client.fetch(&scripted, query)),
            )
            .await;
            match value.and_then(|value| serde_json::from_value(value).map_err(parse_error)) {
                Ok(data) => {
                    engine.entry_ok(&pack, entry);
                    if let Some(core) = self.me.get().and_then(std::sync::Weak::upgrade) {
                        engine.confirm_run(&core, &pack);
                    }
                    return Ok(data);
                }
                Err(VtopError::ParseError(message)) => {
                    if !engine.entry_failed(self, &pack, entry, PackErrorPhase::Parse, &message) {
                        return Err(parse_error("Unable to parse VTOP page"));
                    }
                }
                Err(error) => return Err(error),
            }
        }
    }
}

const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct SavedPage {
    pub updated_at: i64,
    pub data: Value,
}

impl SavedPage {
    pub(crate) fn content(self) -> Option<(PageData, PageContent)> {
        Some((
            PageData {
                updated_at: self.updated_at,
                count: None,
            },
            PageContent::Script {
                json: serde_json::to_string(&self.data).ok()?,
            },
        ))
    }
}

impl Core {
    fn script_path(&self, page: &PageId) -> Option<std::path::PathBuf> {
        let PageId::Script {
            name,
            semester,
            args,
        } = page
        else {
            return None;
        };
        if !valid_name(name) || self.is_demo() || self.is_demo_preview() {
            return None;
        }
        let key = hex::encode(Sha256::digest(serde_json::to_vec(&(semester, args)).ok()?));
        Some(
            self.cache
                .join("script_pages")
                .join(name)
                .join(format!("{key}.json")),
        )
    }

    pub(crate) fn cached_script_page(&self, page: &PageId) -> Option<SavedPage> {
        let path = self.script_path(page)?;
        let (bytes, _) = self
            .shared
            .fs
            .read_capped_with_stamp(&path, MAX_PAGE_BYTES)
            .ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    // Called by PageWatch under its flight lane and the original foreground/background context.
    pub(crate) async fn fetch_script_page(&self, page: &PageId) -> Result<SavedPage, CoreError> {
        let PageId::Script {
            name,
            semester,
            args,
        } = page
        else {
            return Err(error("Expected a script page"));
        };
        let path = self
            .script_path(page)
            .ok_or_else(|| error("Unavailable script page"))?;
        let owner = self.current()?;
        let scope = page_scope(name);
        let mode = self.page_mode(&scope).await;
        self.require_scope(&scope)?;
        if mode == Some(ScopeMode::CacheOnly)
            || (mode == Some(ScopeMode::BackgroundOff) && crate::sync::flight::background())
        {
            return self.cached_script_page(page).ok_or(CoreError::Offline);
        }
        let args: Vec<_> = args
            .iter()
            .map(|kv| (kv.key.as_str(), kv.value.as_str()))
            .collect();
        let query = Query {
            semester: semester.as_deref(),
            args: &args,
        };
        let data = crate::remote::route::with_mode(mode, async {
            self.ensure_proxy(&crate::transport::flow()).await;
            signed_in!(self, |client| Box::pin(
                self.run_vtop_page_script::<Value>(client, name, "script", &query)
            ))
        })
        .await?;
        let saved = SavedPage {
            updated_at: self.shared.unix_now(),
            data,
        };
        let bytes = serde_json::to_vec(&saved).map_err(error)?;
        if bytes.len() > MAX_PAGE_BYTES {
            return Err(error("Script page exceeds 2 MiB"));
        }
        let _account = self.lock_account();
        if !self.is_current(&owner) {
            return Err(CoreError::NotSignedIn);
        }
        self.shared.fs.create_dir_all(
            path.parent()
                .ok_or_else(|| error("Missing script page directory"))?,
        )?;
        self.shared.fs.write_atomic(&path, &bytes)?;
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::ManualClock;
    use crate::store::fs::InMemoryFs;

    #[test]
    fn script_cache_rejects_unsafe_names_and_oversized_files() {
        let fs = Arc::new(InMemoryFs::new());
        let core = Core::open_simulated("data", fs.clone(), Arc::new(ManualClock::at(0))).unwrap();
        let page = |name: &str| PageId::Script {
            name: name.into(),
            semester: Some("../semester".into()),
            args: vec![],
        };
        for name in [
            "",
            "..",
            "../da",
            "da/dir",
            "da\\dir",
            "DA",
            "a.b",
            &"a".repeat(49),
        ] {
            assert!(core.script_path(&page(name)).is_none());
        }
        let id = page("page_2");
        let path = core.script_path(&id).unwrap();
        assert_eq!(
            path.parent().unwrap(),
            core.cache.join("script_pages/page_2")
        );
        let mut bytes = br#"{"updated_at":123,"data":[]}"#.to_vec();
        bytes.resize(MAX_PAGE_BYTES, b' ');
        fs.write_raw(&path, &bytes);
        assert_eq!(core.cached_script_page(&id).unwrap().updated_at, 123);
        bytes.push(b' ');
        fs.write_raw(&path, &bytes);
        assert!(core.cached_script_page(&id).is_none());
    }
}
