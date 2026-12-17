use mlua::{
    Error, Function, IntoLuaMulti, LuaSerdeExt, Result, Table, Thread, ThreadStatus, Value,
};
use serde_json::Value as Json;

use super::secret::{Vault, resolve_form, sequence, string};
use super::{
    Args, AuthStep, HttpResponse, PageStep, PublicStep, RawPayload, ScriptAuthOutcome,
    ScriptChangeDraft, ScriptHttpRequest, VitianStep, VtopPageMeta, from_script, validate,
};
use crate::Vm;

#[derive(PartialEq, Eq)]
enum Waiting {
    Start,
    Http,
    Otp,
    Vitian,
    Closed,
}

struct Run {
    vm: Vm,
    spec: Table,
    ctx: Table,
    thread: Thread,
    waiting: Waiting,
    vault: Vault,
}

enum Output {
    Yield(Table),
    Return(Value),
}

impl Run {
    fn new(vm: Vm, source: &str, kind: &str) -> Result<Self> {
        let spec: Table = vm.eval_source(source)?;
        let lua = vm.lua();
        validate(lua, kind, &spec)?;
        let ctx = lua.create_table()?;
        let now: Function = lua.globals().get::<Table>("time")?.get("now_secs")?;
        ctx.set("now_secs", now.call::<i64>(())?)?;
        let entry = if kind == "auth_flow" { "run" } else { "fetch" };
        let thread = lua.create_thread(spec.raw_get(entry)?)?;
        Ok(Self {
            vm,
            spec,
            ctx,
            thread,
            waiting: Waiting::Start,
            vault: Vault::default(),
        })
    }

    fn method(&self, name: &str, source: &str) -> Result<()> {
        self.ctx
            .set(name, self.vm.lua().load(source).eval::<Function>()?)
    }

    fn http(&self, first: (&str, String), second: (&str, String)) -> Result<()> {
        self.ctx.set(first.0, self.vault.seal(first.1)?)?;
        self.ctx.set(second.0, self.vault.seal(second.1)?)?;
        self.method(
            "get",
            "return function(_, path) return coroutine.yield({op='get', path=path}) end",
        )?;
        self.method("post", "return function(_, path, form, options) return coroutine.yield({op='post', path=path, form=form, options=options}) end")
    }

    fn args(&self, args: &Args, semester: Option<&str>) -> Result<()> {
        self.ctx.set("args", self.vm.lua().to_value(args)?)?;
        self.ctx.set("semester", semester)
    }

    fn start(&mut self) -> Result<Output> {
        self.advance(Waiting::Start, self.ctx.clone())
    }

    fn resume(&mut self, response: HttpResponse) -> Result<Output> {
        self.advance(Waiting::Http, self.vm.lua().to_value(&response)?)
    }

    fn advance(&mut self, expected: Waiting, input: impl IntoLuaMulti) -> Result<Output> {
        if self.waiting != expected {
            return Err(Error::runtime("unexpected protocol input"));
        }
        // A failed resume or invalid yield is terminal. Only a validated
        // operation may reopen the coroutine for its corresponding reply.
        self.waiting = Waiting::Closed;
        self.vm.reset_budget();
        let value = self.thread.resume::<Value>(input)?;
        match (self.thread.status(), value) {
            (ThreadStatus::Finished, value) => Ok(Output::Return(value)),
            (ThreadStatus::Resumable, Value::Table(token)) => Ok(Output::Yield(token)),
            _ => Err(Error::runtime("invalid protocol yield")),
        }
    }

    fn request(&mut self, token: Table) -> Result<ScriptHttpRequest> {
        let path = string(token.raw_get("path")?)?;
        if !path.starts_with("/vtop/")
            || path.contains(['\\', '\r', '\n', '\0'])
            || path.split(['?', '#']).next().is_some_and(|p| {
                p.split('/').any(|segment| {
                    matches!(
                        segment.to_ascii_lowercase().replace("%2e", ".").as_str(),
                        "." | ".."
                    )
                })
            })
        {
            return Err(Error::runtime("expected a /vtop/ path"));
        }
        let lua = self.vm.lua();
        let request = match string(token.raw_get("op")?)?.as_str() {
            "get" => ScriptHttpRequest::Get { path },
            "post" => {
                let multipart = match token.raw_get::<Option<Table>>("options")? {
                    Some(t) => {
                        from_script::<Option<bool>>(lua, t.raw_get("multipart")?)?.unwrap_or(false)
                    }
                    None => false,
                };
                let form = resolve_form(lua, token.raw_get("form")?, &self.vault)?;
                ScriptHttpRequest::Post {
                    path,
                    form,
                    multipart,
                }
            }
            _ => return Err(Error::runtime("invalid HTTP operation")),
        };
        self.waiting = Waiting::Http;
        Ok(request)
    }

    fn raw(&self, value: Value) -> Result<RawPayload> {
        if value.is_string() {
            return string(value).map(RawPayload::Single);
        }
        sequence(value.clone())?;
        from_script(self.vm.lua(), value).map(RawPayload::Multi)
    }

    fn parse(&self, raw: &RawPayload, args: &Args) -> Result<Json> {
        self.vm.reset_budget();
        let lua = self.vm.lua();
        let raw = match raw {
            RawPayload::Single(s) => Value::String(lua.create_string(s)?),
            RawPayload::Multi(v) => lua.to_value(v)?,
        };
        let parse = self.spec.raw_get::<Function>("parse")?;
        from_script(lua, parse.call((raw, lua.to_value(args)?))?)
    }
}

pub struct VtopPageMachine {
    run: Run,
    pub meta: VtopPageMeta,
    semester: Option<String>,
}

impl VtopPageMachine {
    pub fn new(
        vm: Vm,
        source: &str,
        semester: Option<&str>,
        args: &Args,
        csrf: String,
        regno: String,
    ) -> Result<Self> {
        let run = Run::new(vm, source, "vtop_page")?;
        let meta = VtopPageMeta::read(run.vm.lua(), &run.spec)?;
        run.args(args, semester)?;
        run.http(("csrf", csrf), ("regno", regno))?;
        Ok(Self {
            run,
            meta,
            semester: semester.map(str::to_owned),
        })
    }

    pub fn start(&mut self) -> Result<PageStep> {
        let output = self.run.start()?;
        self.step(output)
    }

    pub fn resume(&mut self, response: HttpResponse) -> Result<PageStep> {
        let output = self.run.resume(response)?;
        self.step(output)
    }

    fn step(&mut self, output: Output) -> Result<PageStep> {
        match output {
            Output::Yield(t) => self.run.request(t).map(PageStep::Request),
            Output::Return(v) => self.run.raw(v).map(PageStep::Done),
        }
    }

    /// Parsing also runs on cached HTML, without starting the fetch coroutine.
    /// Pass the semester alongside page arguments without changing cache keys.
    pub fn parse_raw(&self, raw: &RawPayload, args: &Args) -> Result<Json> {
        let mut args = args.clone();
        if let Some(semester) = &self.semester {
            args.insert("semester".into(), semester.clone());
        }
        self.run.parse(raw, &args)
    }

    pub fn is_empty(&self, data: &Json) -> Result<bool> {
        self.run.vm.reset_budget();
        let Some(f) = self.run.spec.raw_get::<Option<Function>>("is_empty")? else {
            return Ok(false);
        };
        let lua = self.run.vm.lua();
        from_script(lua, f.call(lua.to_value(data)?)?)
    }

    pub fn diff(&self, before: &Json, after: &Json) -> Result<Vec<ScriptChangeDraft>> {
        self.run.vm.reset_budget();
        let Some(f) = self.run.spec.raw_get::<Option<Function>>("diff")? else {
            return Ok(Vec::new());
        };
        let lua = self.run.vm.lua();
        let value: Value = f.call((lua.to_value(before)?, lua.to_value(after)?))?;
        sequence(value.clone())?;
        from_script(lua, value)
    }
}

pub struct AuthMachine(Run);

impl AuthMachine {
    pub fn new(vm: Vm, source: &str, username: String, password: String) -> Result<Self> {
        let run = Run::new(vm, source, "auth_flow")?;
        run.http(("username", username), ("password", password))?;
        let vault = run.vault.clone();
        run.ctx.set(
            "seal",
            run.vm
                .lua()
                .create_function(move |_, (_, value): (Table, Value)| vault.seal(string(value)?))?,
        )?;
        run.method(
            "ask_otp",
            "return function(_, prompt) return coroutine.yield({op='otp', prompt=prompt}) end",
        )?;
        Ok(Self(run))
    }

    pub fn start(&mut self) -> Result<AuthStep> {
        let output = self.0.start()?;
        self.step(output)
    }

    pub fn resume(&mut self, response: HttpResponse) -> Result<AuthStep> {
        let output = self.0.resume(response)?;
        self.step(output)
    }

    pub fn resume_otp(&mut self, code: Option<String>) -> Result<AuthStep> {
        if self.0.waiting != Waiting::Otp {
            return Err(Error::runtime("no OTP requested"));
        }
        let handle = code.map(|s| self.0.vault.seal(s)).transpose()?;
        let output = self.0.advance(Waiting::Otp, handle)?;
        self.step(output)
    }

    fn step(&mut self, output: Output) -> Result<AuthStep> {
        match output {
            Output::Yield(t) if string(t.raw_get("op")?)? == "otp" => {
                let prompt = t.raw_get::<Table>("prompt")?;
                let message = string(prompt.raw_get("message")?)?;
                let issued_at = from_script(self.0.vm.lua(), prompt.raw_get("issued_at")?)?;
                self.0.waiting = Waiting::Otp;
                Ok(AuthStep::AskOtp { message, issued_at })
            }
            Output::Yield(t) => self.0.request(t).map(AuthStep::Request),
            Output::Return(Value::Table(t)) => {
                let outcome = match string(t.raw_get("type")?)?.as_str() {
                    "signed_in" => ScriptAuthOutcome::SignedIn {
                        csrf: self.0.vault.resolve(t.raw_get("csrf")?)?,
                        regno: self.0.vault.resolve(t.raw_get("regno")?)?,
                    },
                    "bad_password" => ScriptAuthOutcome::BadPassword {
                        message: string(t.raw_get("message")?)?,
                    },
                    "captcha_refused" => ScriptAuthOutcome::CaptchaRefused,
                    "cancelled" => ScriptAuthOutcome::Cancelled,
                    "failed" => ScriptAuthOutcome::Failed {
                        message: string(t.raw_get("message")?)?,
                    },
                    _ => return Err(Error::runtime("invalid auth outcome")),
                };
                Ok(AuthStep::Done(outcome))
            }
            _ => Err(Error::runtime("expected auth outcome")),
        }
    }
}

pub struct VitianMachine(Run);

impl VitianMachine {
    pub fn new(vm: Vm, source: &str, semester: Option<&str>, args: &Args) -> Result<Self> {
        let run = Run::new(vm, source, "vitian_source")?;
        run.args(args, semester)?;
        run.method("call", "return function(_, endpoint, body) return coroutine.yield({op='call', endpoint=endpoint, body=body}) end")?;
        Ok(Self(run))
    }

    pub fn start(&mut self) -> Result<VitianStep> {
        let output = self.0.start()?;
        self.step(output)
    }

    pub fn resume(&mut self, response: Json) -> Result<VitianStep> {
        let output = self
            .0
            .advance(Waiting::Vitian, self.0.vm.lua().to_value(&response)?)?;
        self.step(output)
    }

    fn step(&mut self, output: Output) -> Result<VitianStep> {
        let lua = self.0.vm.lua();
        match output {
            Output::Yield(t) if string(t.raw_get("op")?)? == "call" => {
                let endpoint = string(t.raw_get("endpoint")?)?;
                let body: Option<Json> = from_script(lua, t.raw_get("body")?)?;
                if body.as_ref().is_some_and(|v| !v.is_object()) {
                    return Err(Error::runtime("expected an object body"));
                }
                self.0.waiting = Waiting::Vitian;
                Ok(VitianStep::Call { endpoint, body })
            }
            Output::Return(v) => from_script(lua, v).map(VitianStep::Done),
            _ => Err(Error::runtime("invalid VITian operation")),
        }
    }
}

pub struct PublicMachine {
    run: Run,
    allowed_hosts: Vec<String>,
}

impl PublicMachine {
    pub fn new(vm: Vm, source: &str, args: &Args, allowed_hosts: Vec<String>) -> Result<Self> {
        let run = Run::new(vm, source, "public_source")?;
        run.args(args, None)?;
        run.method(
            "get",
            "return function(_, url) return coroutine.yield({op='get', url=url}) end",
        )?;
        Ok(Self { run, allowed_hosts })
    }

    pub fn start(&mut self) -> Result<PublicStep> {
        let output = self.run.start()?;
        self.step(output)
    }

    pub fn resume(&mut self, response: HttpResponse) -> Result<PublicStep> {
        let output = self.run.resume(response)?;
        self.step(output)
    }

    fn step(&mut self, output: Output) -> Result<PublicStep> {
        match output {
            Output::Yield(t) if string(t.raw_get("op")?)? == "get" => {
                let url = string(t.raw_get("url")?)?;
                // Restrict the entire authority to a literal DNS name. No
                // userinfo, encoded delimiters, ports or browser backslashes.
                let host = url
                    .strip_prefix("https://")
                    .and_then(|s| s.split(['/', '?', '#']).next());
                if url.contains(['\\', '\r', '\n', '\t', '\0'])
                    || !host.is_some_and(|host| {
                        !host.is_empty()
                            && host
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
                            && self
                                .allowed_hosts
                                .iter()
                                .any(|allowed| allowed.eq_ignore_ascii_case(host))
                    })
                {
                    return Err(Error::runtime("public host not allowed"));
                }
                self.run.waiting = Waiting::Http;
                Ok(PublicStep::Get { url })
            }
            Output::Return(v) => self.run.raw(v).map(PublicStep::Done),
            _ => Err(Error::runtime("invalid public operation")),
        }
    }

    pub fn parse_raw(&self, raw: &RawPayload, args: &Args) -> Result<Json> {
        self.run.parse(raw, args)
    }
}
