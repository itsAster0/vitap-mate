//! Adapt a Luau coroutine to VtopClient's signed page machine. The VM is
//! thread-affine. Only native requests and validated replies cross the channel.
use super::*;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::cell::RefCell;
use std::sync::mpsc;
use vmate_domain::pack_state::PackErrorPhase;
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
        let source = format!("return import({})", Value::String(self.entry));
        let mut machine = VtopPageMachine::new(
            vm,
            &source,
            semester,
            &args,
            signed.csrf,
            signed.registration_number,
        )
        .map_err(parse_error)?;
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

impl Core {
    pub(crate) async fn fetch_live<T: DeserializeOwned>(
        &self,
        client: &VtopClient,
        spec: &PageSpec<T>,
        query: &Query<'_>,
    ) -> VtopResult<T> {
        if spec.name == vtop_client::spec::MARKS.name {
            return Box::pin(self.run_vtop_page_script(client, spec, query)).await;
        }
        client.fetch(spec, query).await
    }

    async fn run_vtop_page_script<T: DeserializeOwned>(
        &self,
        client: &VtopClient,
        spec: &PageSpec<T>,
        query: &Query<'_>,
    ) -> VtopResult<T> {
        let engine = self.script_engine().map_err(parse_error)?;
        let scripted = PageSpec {
            name: spec.name,
            args: spec.args,
            file: spec.file,
            build,
            is_empty: |_| false,
        };
        let key = format!("page_{}", spec.name);
        loop {
            let mut pack = engine.active();
            // Older signed packs may predate this entry.
            if !pack.toml.entries.contains_key(&key) {
                pack = engine.packs.embedded();
            }
            let entry = pack.entry(&key).map_err(parse_error)?;
            let page = Page {
                source: pack.source.clone(),
                entry: entry.into(),
                clock: self.shared.runtime.clock().clone(),
            };
            let value = crate::runtime::scoped(&PAGE, page, client.fetch(&scripted, query)).await;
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
