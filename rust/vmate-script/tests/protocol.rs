use std::fs;
use std::path::Path;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use mlua::Result;
use serde_json::json;
use vmate_script::protocol::*;
use vmate_script::{Capabilities, FixedClock, PackSource, ScriptLogSink, Vm, VmProfile};
use vtop_proto::{parser::marks::parse_marks, types::MarksData};

const SEM: &str = "AP2026271";
const NOW: u64 = 1_700_000_000;
const MARKS: &str = include_str!("../../../scripts/vtop/marks.luau");
const LOGIN: &str = include_str!("../../../scripts/vtop/login.luau");
const OTP: &str = include_str!("../../../scripts/vtop/otp.luau");

struct NoLogs;
impl ScriptLogSink for NoLogs {
    fn log(&self, _: tracing::Level, _: &str, _: &serde_json::Value) {
        panic!("unexpected log from protocol script");
    }
}

fn vm(auth: bool) -> Result<Vm> {
    let mut pack = PackSource::default();
    pack.insert("vtop/otp.luau", OTP)?;
    Vm::with_setup(
        VmProfile::Worker,
        FixedClock(NOW as i64 * 1000),
        Capabilities {
            allow_captcha: auth,
        },
        pack,
        NoLogs,
        |lua| install_protocol_globals(lua, auth),
    )
}

fn response(url: &str, body: &str) -> HttpResponse {
    HttpResponse {
        status: 200,
        url: url.into(),
        location: None,
        body: body.into(),
    }
}

fn page(source: &str) -> Result<VtopPageMachine> {
    VtopPageMachine::new(
        vm(false)?,
        source,
        Some(SEM),
        &Args::new(),
        "token".into(),
        "student".into(),
    )
}

fn post(path: &str, pairs: &[(&str, &str)], multipart: bool) -> ScriptHttpRequest {
    ScriptHttpRequest::Post {
        path: path.into(),
        form: pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        multipart,
    }
}

#[test]
fn marks_request_and_cached_parse() -> Result<()> {
    let mut machine = page(MARKS)?;
    assert_eq!(
        machine.meta,
        VtopPageMeta {
            name: "marks".into(),
            title: "Marks".into(),
            args: vec![],
            any_semester: false,
            version: 1,
        }
    );
    assert_eq!(
        machine.start()?,
        PageStep::Request(post(
            "/vtop/examinations/doStudentMarkView",
            &[
                ("authorizedID", "student"),
                ("semesterSubId", SEM),
                ("_csrf", "token")
            ],
            true
        ))
    );
    assert!(machine.start().is_err());
    let html = include_str!("../../vtop-proto/tests/fixtures/marks.html");
    let raw = RawPayload::Single(html.into());
    assert_eq!(
        machine.resume(response("", html))?,
        PageStep::Done(RawPayload::Single(html.into()))
    );
    assert!(machine.resume(response("", "")).is_err());
    let data = machine.parse_raw(&raw, &Args::new())?;
    assert!(!machine.is_empty(&data)?);
    assert!(machine.diff(&data, &data)?.is_empty());
    Ok(())
}

#[test]
fn marks_match_rust_for_all_fixtures_and_parser_edge_cases() -> Result<()> {
    let machine = page(MARKS)?;
    let check = |html: &str| -> Result<()> {
        let actual = machine.parse_raw(&RawPayload::Single(html.into()), &Args::new())?;
        let expected = parse_marks(html, SEM, NOW);
        assert_eq!(actual, serde_json::to_value(&expected).unwrap(), "{html}");
        let parsed: MarksData = serde_json::from_value(actual.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(parsed).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
        assert_eq!(machine.is_empty(&actual)?, expected.records.is_empty());
        Ok(())
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vtop-proto/tests/fixtures");
    let mut count = 0;
    for file in fs::read_dir(dir)? {
        let file = file?;
        let name = file.file_name();
        let name = name.to_string_lossy();
        if name.contains("marks") && name.ends_with(".html") {
            check(&fs::read_to_string(file.path())?)?;
            count += 1;
        }
    }
    assert!(count >= 2);
    // Reuse the reference parser's inline fixtures verbatim, including its
    // orphan table and column reordering, without keeping a second copy.
    let source = include_str!("../../vtop-proto/src/parser/marks.rs");
    let cases: Vec<_> = source
        .split("= r#\"")
        .skip(1)
        .filter_map(|tail| tail.split_once("\"#;").map(|(html, _)| html))
        .filter(|html| html.contains("<table"))
        .collect();
    assert!(cases.len() >= 4);
    for html in cases {
        check(html)?;
    }
    for bad in ["", "<table", "<tr><td><table", "<tr><td>1</td><td"] {
        check(bad)?;
    }
    check(
        "<table><tr><td><table><tr><td>1</td><td>Quiz 10</td><td>1</td></tr>
        <tr><td>2</td><td>quiz 2</td><td>2</td></tr></table></td></tr>
        <tr><td><table><tr><td>3</td><td>Quiz 1</td><td>3</td></tr></table></td></tr></table>",
    )?;
    Ok(())
}

#[test]
fn multi_request_diff_and_form_types() -> Result<()> {
    let mut machine = page(
        r#"
        return vtop_page({name="test", title="Test", args={"key"}, version=2,
            fetch=function(ctx)
                local a = ctx:get("/vtop/a")
                assert(a.location == nil and ctx.now_secs == 1700000000)
                local b = ctx:post("/vtop/b", {{"n", 3.0}, {"n", 2.25}, {"b", true}, {"s", ctx.csrf}})
                return {a.body, b.body}
            end,
            parse=function(raw, args) return {raw[1], raw[2], args.key} end,
            diff=function(a,b) return {{kind="marks",title="Quiz",body=b,delta={before=a,after=b,tone="positive"}}} end
        })
    "#,
    )?;
    assert!(matches!(
        machine.start()?,
        PageStep::Request(ScriptHttpRequest::Get { .. })
    ));
    assert_eq!(
        machine.resume(response("", "first"))?,
        PageStep::Request(post(
            "/vtop/b",
            &[("n", "3"), ("n", "2.25"), ("b", "true"), ("s", "token")],
            false
        ))
    );
    let PageStep::Done(raw) = machine.resume(response("", "second"))? else {
        panic!()
    };
    let data = machine.parse_raw(&raw, &Args::from([("key".into(), "third".into())]))?;
    assert_eq!(data, json!(["first", "second", "third"]));
    assert!(!machine.is_empty(&data)?);
    let changes = machine.diff(&json!("1"), &json!("2"))?;
    assert_eq!(
        changes[0].delta.as_ref().unwrap().tone,
        ScriptChangeTone::Positive
    );
    Ok(())
}

const LANDING: &str = r#"<input name="_csrf" value="csrf-1">"#;
const CONTENT: &str = r#"<input name="_csrf" value="csrf-2"><input type="hidden" name="authorizedIDX" value="22BCE0001">"#;
const CHALLENGE: &str = r#"<script>var csrfValue='otp-token';</script><div id="otpContent"><input name="otpCode"></div>"#;

fn auth(source: &str) -> Result<AuthMachine> {
    AuthMachine::new(
        vm(true)?,
        source,
        "unique-username".into(),
        "unique-password".into(),
    )
}

fn setup() -> AuthStep {
    AuthStep::Request(post(
        "/vtop/prelogin/setup",
        &[("_csrf", "csrf-1"), ("flag", "VTOP")],
        false,
    ))
}

fn captcha() -> HttpResponse {
    let data = BASE64_STANDARD.encode(include_bytes!("../../vtop-proto/tests/captchas/1.jpg"));
    response(
        "/vtop/prelogin/setup",
        &format!(r#"<img src="data:image/jpeg;base64,{data}">"#),
    )
}

fn login() -> Result<AuthMachine> {
    let mut machine = auth(LOGIN)?;
    assert_eq!(
        machine.start()?,
        AuthStep::Request(ScriptHttpRequest::Get {
            path: "/vtop/open/page".into()
        })
    );
    assert_eq!(machine.resume(response("", LANDING))?, setup());
    assert_eq!(machine.resume(response("", "loading"))?, setup());
    assert_eq!(
        machine.resume(captcha())?,
        AuthStep::Request(post(
            "/vtop/login",
            &[
                ("_csrf", "csrf-1"),
                ("username", "unique-username"),
                ("password", "unique-password"),
                ("captchaStr", "LLGJQR")
            ],
            false
        ))
    );
    Ok(machine)
}

fn signed_in() -> AuthStep {
    AuthStep::Done(ScriptAuthOutcome::SignedIn {
        csrf: "csrf-2".into(),
        regno: "22BCE0001".into(),
    })
}

#[test]
fn login_redirect_password_and_captcha_retries() -> Result<()> {
    let mut machine = login()?;
    let redirect = HttpResponse {
        status: 302,
        location: Some("https://example.org/vtop/content".into()),
        ..response("", "")
    };
    assert_eq!(
        machine.resume(redirect)?,
        AuthStep::Request(ScriptHttpRequest::Get {
            path: "/vtop/content".into()
        })
    );
    assert_eq!(
        machine.resume(response("/vtop/content", CONTENT))?,
        signed_in()
    );
    let bad = r#"<!-- SECURITY OTP --><script>var x='SECURITY OTP'</script><span role="alert" class="text-danger text-center">Invalid LoginId/Password</span>"#;
    assert!(matches!(
        login()?.resume(response("/vtop/login/error", bad))?,
        AuthStep::Done(ScriptAuthOutcome::BadPassword { .. })
    ));
    let mut machine = login()?;
    for _ in 1..vtop_proto::login::MAX_CAPTCHA_ATTEMPTS {
        assert_eq!(
            machine.resume(response("/vtop/login/error", "Invalid Captcha"))?,
            setup()
        );
        assert!(matches!(
            machine.resume(captcha())?,
            AuthStep::Request(ScriptHttpRequest::Post { .. })
        ));
    }
    assert_eq!(
        machine.resume(response("/vtop/login/error", "Invalid Captcha"))?,
        AuthStep::Done(ScriptAuthOutcome::CaptchaRefused)
    );
    Ok(())
}

#[test]
fn otp_submit_confirm_cancel_and_resend() -> Result<()> {
    let mut machine = login()?;
    assert!(matches!(
        machine.resume(response("/vtop/login/error", CHALLENGE))?,
        AuthStep::AskOtp { issued_at: NOW, .. }
    ));
    assert!(machine.resume(response("", "")).is_err());
    assert_eq!(
        machine.resume_otp(Some("123456".into()))?,
        AuthStep::Request(post(
            "/vtop/validateSecurityOtp",
            &[("otpCode", "123456"), ("_csrf", "otp-token")],
            true
        ))
    );
    assert_eq!(
        machine.resume(response("", r#"{"status":"SUCCESS"}"#))?,
        AuthStep::Request(ScriptHttpRequest::Get {
            path: "/vtop/content".into()
        })
    );
    assert_eq!(
        machine.resume(response("/vtop/content", CONTENT))?,
        signed_in()
    );
    let mut machine = login()?;
    machine.resume(response("", "OTP sent to your registered email"))?;
    assert_eq!(
        machine.resume_otp(None)?,
        AuthStep::Done(ScriptAuthOutcome::Cancelled)
    );
    let mut machine = auth(
        r#"
        local otp = import("vtop/otp")
        return auth_flow({name="resend",run=function(ctx)
            assert(not otp.security_otp("<!-- SECURITY OTP --><script>var s='SECURITY OTP'</script>"))
            assert(otp.resend(ctx,ctx:seal("otp-token")) == ctx.now_secs)
            return {type="cancelled"}
        end})
    "#,
    )?;
    let resend = |path| AuthStep::Request(post(path, &[("_csrf", "otp-token")], true));
    assert_eq!(machine.start()?, resend("/vtop/resendSecurityOtp"));
    assert_eq!(
        machine.resume(HttpResponse {
            status: 404,
            ..response("", "")
        })?,
        resend("/vtop/resendSecurityOTP")
    );
    assert_eq!(
        machine.resume(response("", r#"{"status":"SENT"}"#))?,
        AuthStep::Done(ScriptAuthOutcome::Cancelled)
    );
    Ok(())
}

#[test]
fn secrets_are_opaque_including_logs_json_and_errors() -> Result<()> {
    let mut machine = auth(
        r#"
        return auth_flow({name="privacy",run=function(ctx)
            local code = ctx:ask_otp({message="Code",issued_at=ctx.now_secs})
            local csrf = ctx:seal("unique-token")
            for _, handle in {ctx.username,ctx.password,code,csrf} do
                assert(tostring(handle) == "<secret>")
                assert(not pcall(function() return handle.id end))
                assert(not pcall(function() return handle .. "x" end))
                assert(not pcall(function() return "x" .. handle end))
                assert(not pcall(json.encode, handle))
                assert(not pcall(json.encode, {nested={handle}}))
                for _, write in {log.info, log.debug, log.warn} do
                    assert(not pcall(write, handle))
                    assert(not pcall(write, "message", {nested={handle}}))
                end
            end
            ctx:post("/vtop/submit",{{"u",ctx.username},{"p",ctx.password},{"otp",code},{"token",csrf}})
            error(code)
        end})
    "#,
    )?;
    assert!(matches!(machine.start()?, AuthStep::AskOtp { .. }));
    let step = machine.resume_otp(Some("unique-otp".into()))?;
    assert_eq!(
        step,
        AuthStep::Request(post(
            "/vtop/submit",
            &[
                ("u", "unique-username"),
                ("p", "unique-password"),
                ("otp", "unique-otp"),
                ("token", "unique-token")
            ],
            false
        ))
    );
    let error = machine.resume(response("", "")).unwrap_err();
    let shown = format!("{step:?} {error:?} {error} {:?}", signed_in());
    for secret in [
        "unique-username",
        "unique-password",
        "unique-otp",
        "unique-token",
        "csrf-2",
        "22BCE0001",
    ] {
        assert!(!shown.contains(secret));
    }
    for secret in ["ctx.username", "ctx.password", "ctx:seal('unique-token')"] {
        let mut machine = auth(&format!(
            "return auth_flow({{name='x',run=function(ctx) error({secret}) end}})"
        ))?;
        let error = machine.start().unwrap_err();
        assert!(!format!("{error:?} {error}").contains("unique-"));
    }
    Ok(())
}

#[test]
fn invalid_operations_cannot_bypass_permissions() -> Result<()> {
    vm(false)?.eval_source::<()>("assert(auth_flow == nil and captcha == nil)")?;
    assert!(
        AuthMachine::new(
            vm(false)?,
            "return {name='bypass',run=function() end}",
            String::new(),
            String::new()
        )
        .is_err()
    );
    assert!(auth("return auth_flow({name='bad',run=function() return {type='signed_in',csrf='plain',regno='plain'} end})")?.start().is_err());
    for expr in [
        "ctx:get('https://other.example/vtop/')",
        "ctx:post('/other', {})",
        "ctx:get('/vtop/%2E./elsewhere')",
        "ctx:post('/vtop/a', {{'name', {}}})",
        "ctx:post('/vtop/a', {{ctx.password, 'value'}})",
        "ctx:post('/vtop/a', {{'n',1,'extra'}})",
        "ctx:post('/vtop/a', {[2]={'n',1}})",
        "coroutine.yield({op='get',path='/other'})",
        "coroutine.yield({op='call',endpoint='invalid'})",
    ] {
        let mut machine = auth(&format!(
            "return auth_flow({{name='bad',run=function(ctx) return {expr} end}})"
        ))?;
        assert!(machine.start().is_err(), "{expr}");
        assert!(machine.resume(response("", "")).is_err());
    }
    Ok(())
}

#[test]
fn public_get_checks_the_entire_authority_on_every_yield() -> Result<()> {
    let source = r#"
        return public_source({name="news",title="News",args={"url"},version=1,max_age_hours=2,
            fetch=function(ctx) return ctx:get(ctx.args.url).body end,
            parse=function(raw) return json.decode(raw) end})
    "#;
    let public = |url: &str| {
        PublicMachine::new(
            vm(false)?,
            source,
            &Args::from([("url".into(), url.into())]),
            vec!["example.org".into()],
        )
    };
    for url in [
        "http://example.org/a",
        "https://example.org.evil/a",
        "https://evil.example.org/a",
        "https://example.org@evil/a",
        "https://evil\\@example.org/a",
        "https://example.org:80/a",
        "https://example.org%2fevil/a",
        "https:///example.org/a",
    ] {
        assert!(public(url)?.start().is_err(), "{url}");
    }
    let url = "https://example.org/news?x=1";
    let mut machine = public(url)?;
    assert_eq!(machine.start()?, PublicStep::Get { url: url.into() });
    let PublicStep::Done(raw) = machine.resume(response(url, "[1]"))? else {
        panic!()
    };
    assert_eq!(machine.parse_raw(&raw, &Args::new())?, json!([1]));
    Ok(())
}

#[test]
fn vitian_calls_resume_with_json() -> Result<()> {
    let mut machine = VitianMachine::new(
        vm(false)?,
        r#"
        return vitian_source({page="marks",fetch=function(ctx)
            local answer = ctx:call("marks",{semester=ctx.semester})
            return answer.records
        end})
    "#,
        Some(SEM),
        &Args::new(),
    )?;
    assert_eq!(
        machine.start()?,
        VitianStep::Call {
            endpoint: "marks".into(),
            body: Some(json!({"semester":SEM}))
        }
    );
    assert_eq!(
        machine.resume(json!({"records":[42]}))?,
        VitianStep::Done(json!([42]))
    );
    Ok(())
}

#[test]
fn interrupt_budget_is_fresh_after_yield_and_still_bounded() -> Result<()> {
    let mut machine = page(
        r#"
        local function work(count)
            local n = 0
            while n < count do n += 1 end
            return n
        end
        return vtop_page({
            name="budget", title="Budget", version=1,
            fetch=function(ctx)
                work(3000000)
                ctx:get("/vtop/a")
                return tostring(work(3000000))
            end,
            parse=function() return work(6000000) end,
        })
    "#,
    )?;
    assert!(matches!(machine.start()?, PageStep::Request(_)));
    let PageStep::Done(raw) = machine.resume(response("", ""))? else {
        panic!()
    };
    assert_eq!(raw, RawPayload::Single("3000000".into()));
    let error = machine.parse_raw(&raw, &Args::new()).unwrap_err();
    assert!(error.to_string().contains("instruction budget"));
    Ok(())
}

#[test]
fn otp_rejections_and_redirect_confirmation() -> Result<()> {
    for body in [
        r#"{"status":"INVALID"}"#,
        r#"{"status":"EXPIRED"}"#,
        "Invalid OTP",
    ] {
        let mut machine = login()?;
        machine.resume(response("/vtop/login/error", CHALLENGE))?;
        machine.resume_otp(Some("123456".into()))?;
        assert!(matches!(
            machine.resume(response("", body))?,
            AuthStep::Done(ScriptAuthOutcome::Failed { .. })
        ));
    }
    let mut machine = login()?;
    machine.resume(response("/vtop/login/error", CHALLENGE))?;
    machine.resume_otp(Some("123456".into()))?;
    let reply = r#"{"status":"SUCCESS","redirectUrl":"vtop/confirm"}"#;
    assert_eq!(
        machine.resume(response("", reply))?,
        AuthStep::Request(ScriptHttpRequest::Get {
            path: "/vtop/confirm".into()
        })
    );
    assert_eq!(
        machine.resume(response("/vtop/confirm", CONTENT))?,
        AuthStep::Request(ScriptHttpRequest::Get {
            path: "/vtop/content".into()
        })
    );
    assert_eq!(
        machine.resume(response("/vtop/content", CONTENT))?,
        signed_in()
    );
    Ok(())
}
