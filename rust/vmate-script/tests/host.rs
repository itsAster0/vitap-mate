use std::cell::RefCell;
use std::rc::Rc;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use mlua::Result;
use serde_json::{Value, json};
use tracing::Level;
use vmate_script::{Capabilities, FixedClock, PackSource, ScriptLogSink, Vm, VmProfile};

fn worker(allow_captcha: bool) -> Result<Vm> {
    Vm::new(
        VmProfile::Worker,
        FixedClock(66_600_123),
        Capabilities { allow_captcha },
        PackSource::default(),
    )
}

#[test]
fn html_scanner_preserves_markup_and_decodes_attributes() -> Result<()> {
    worker(false)?.eval_source(
        r#"
        local page = [[<table ID="a&amp;b"><tr><th>Sl.No.</th><th>Course:</th></tr>
            <tr class="data"><td>1<td><b>CS</b>&amp;Math</tr></table>]]
        local tables = html.tables(page)
        assert(#tables == 1 and tables[1].attrs.id == "a&b")
        local rows = html.rows(tables[1].inner)
        assert(#rows == 1 and rows[1].attrs.class == "data")
        assert(rows[1].cells[1] == "1" and rows[1].cells[2] == "<b>CS</b>&amp;Math")
        local all = html.rows_all(page)
        assert(#all == 2 and all[1].is_th_only and not all[2].is_th_only)
        assert(html.find_first(page, "B").inner == "CS")
        assert(html.find_first(page, "a") == nil)
        assert(#html.find_all(page, "th") == 2)
        assert(html.word_text("<b>A</b>  <i>B</i>") == "A B")
        assert(html.compact_text(" A\tB ") == "AB")
        assert(html.first_text("<b>1&amp;2</b>3") == "1&2")
        assert(html.decode_entities("&#x41;&lt;") == "A<")
        local header = html.normalize_header(all[1].cells[2])
        assert(header == "course")
        assert(html.find_header({"sl.no", header}, {"course"}, {"sl"}) == 2)
        assert(html.find_header({"sl.no", header}, {}, {"sl"}) == 1)
        assert(html.find_header({header}, {"id"}) == nil)
        local args = html.js_call_args("show('X,Y', &quot;Z&quot;)", "show")
        assert(args[1] == "X,Y" and args[2] == "Z")
        assert(html.js_var("let identity='skip'; const id='abc'", "id") == "abc")
    "#,
    )
}

#[test]
fn clock_and_calendar_share_ist_boundaries_and_iso_weekdays() -> Result<()> {
    worker(false)?.eval_source(
        r#"
        assert(time.now_ms() == 66600123 and time.now_secs() == 66600)
        assert(time.ist_today() == 1)
        local day, minute = time.ist_day_and_minute()
        assert(day == 1 and minute == 0)
        day, minute = time.ist_day_and_minute(66599999)
        assert(day == 0 and minute == 1439)
        assert(time.ist_unix_ms(1, 0) == 66600000)
        assert(time.day_number(29, 2, 2024) == 19782)
        local y, m, d = time.civil_date(19782)
        assert(y == 2024 and m == 2 and d == 29)
        assert(time.iso_date(19782) == "2024-02-29")
        assert(time.parse_iso("2024-02-29 12:34") == 19782)
        assert(time.parse_iso("2023-02-29") == nil)
        assert(time.weekday(3) == 7 and time.weekday(4) == 1)
        assert(time.days_in_month(2024, 2) == 29)
        assert(time.parse_month("february") == 2)
        assert(time.http_date(0) == "Thu, 01 Jan 1970 00:00:00 GMT")
        assert(not pcall(time.day_number, 30, 2, 2024))
        assert(not pcall(time.civil_date, 1e30))
    "#,
    )
}

#[test]
fn text_and_json_round_trip_binary_null_and_empty_arrays() -> Result<()> {
    worker(false)?.eval_source(r#"
        assert(text.url_encode("a &~") == "a%20%26~")
        assert(text.form_encode({{"x","a b"}, {"x","&~"}}) == "x=a+b&x=%26%7E")
        assert(text.base64_decode("AP8=") == string.char(0, 255))
        assert(text.base64_decode("YQ") == "a")
        assert(not pcall(text.base64_decode, "?"))
        assert(text.sha256_hex("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        assert(text.collapse_ws("  a\n  b\t") == "a b")
        local decoded = json.decode('{"a":[1,null,true,[]]}')
        assert(decoded.a[1] == 1 and decoded.a[3])
        assert(json.encode(decoded) == '{"a":[1,null,true,[]]}')
        assert(not pcall(json.decode, "{"))
        local cycle = {}
        cycle.self = cycle
        assert(not pcall(json.encode, cycle))
        local repeated = table.create(256, string.rep("a", 65536))
        assert(not pcall(json.encode, repeated))
        assert(not pcall(html.find_header, repeated, {"course"}))
        assert(not pcall(text.form_encode, table.create(256, {"k", repeated[1]})))
    "#)
}

#[derive(Clone, Default)]
struct Capture(Rc<RefCell<Vec<(Level, String, Value)>>>);

impl ScriptLogSink for Capture {
    fn log(&self, level: Level, message: &str, fields: &Value) {
        self.0
            .borrow_mut()
            .push((level, message.to_owned(), fields.clone()));
    }
}

#[test]
fn logs_are_structured_and_modules_execute_once() -> Result<()> {
    let capture = Capture::default();
    let mut pack = PackSource::default();
    pack.insert("once.luau", "log.debug('loaded', {count=1}); return false")?;
    let vm = Vm::with_log_sink(
        VmProfile::Worker,
        FixedClock(0),
        Capabilities::default(),
        pack,
        capture.clone(),
    )?;
    vm.eval_source::<()>(
        r#"
        assert(import("once") == false and import("once.luau") == false)
        log.info("ready")
        log.warn("empty", {rows = 0})
    "#,
    )?;
    assert_eq!(
        *capture.0.borrow(),
        vec![
            (Level::DEBUG, "loaded".into(), json!({"count":1})),
            (Level::INFO, "ready".into(), Value::Null),
            (Level::WARN, "empty".into(), json!({"rows":0})),
        ]
    );
    Ok(())
}

#[test]
fn captcha_requires_explicit_capability_and_returns_two_values() -> Result<()> {
    worker(false)?.eval_source::<()>("assert(captcha == nil)")?;
    let vm = worker(true)?;
    let sample = include_bytes!("../../vtop-proto/tests/captchas/1.jpg");
    let data = BASE64_STANDARD.encode(sample);
    let answer: (String, Option<String>) = vm.eval_source(format!(
        "return captcha.solve('data:image/jpeg;base64,{data}')"
    ))?;
    assert_eq!(answer, ("LLGJQR".into(), None));
    let (solution, error): (Option<String>, String) =
        vm.eval_source("return captcha.solve('invalid')")?;
    assert!(solution.is_none() && error.contains("Unsupported"));
    Ok(())
}

#[test]
fn page_helpers_preserve_shapes_and_parse_vtop_fields() -> Result<()> {
    worker(false)?.eval_source(r#"
        assert(json.encode(json.array()) == "[]" and json.encode(json.object()) == "{}")
        local a = json.array()
        table.insert(a, json.null)
        assert(json.encode(a) == "[null]")
        local c = html.columns({"<b>Course Code</b>", "Marks"}, {course={"code","Course Code"}, score={"marks"}})
        assert(c.course == 1 and c.score == 2)
        assert(html.has_class({class="a b"}, "a") and not html.has_class({class="ab"}, "a"))
        assert(html.input_value('<input name="x" value="&amp;">', "x") == "&")
        local opts = html.select_options('<select id="s"><option value="1" selected>One</option></select>', "s")
        assert(opts[1].value == "1" and opts[1].label == "One" and opts[1].selected)
        assert(text.trim(" a ") == "a" and text.decimal(" 2.50 ") == 2.5 and text.decimal("NaN") == nil)
        assert(text.natural_key("C2") < text.natural_key("c10") and text.truncate_utf8("A₹",3) == "A")
        assert(time.parse_clock("12:30 am") == 30 and time.parse_clock("1:05 PM") == 785)
        assert(time.parse_clock("24:00") == nil and time.format_clock(785) == "13:05")
        assert(time.parse_vtop_date("29-Feb-2024") == time.parse_iso("2024-02-29"))
        assert(time.parse_vtop_date("29/02/2023") == nil)
    "#)
}
