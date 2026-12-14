//! Browser console log sink for `wasm32` (writes redacted log lines to JS `console`).

#![forbid(unsafe_code)]

use wasm_bindgen::{JsCast, JsValue};

use vmate_core::obs::LogSink;

pub(crate) struct WebSink;

impl LogSink for WebSink {
    fn log(&self, level: &str, line: &str) {
        let method = match level {
            "error" => "error",
            "warn" => "warn",
            _ => "log",
        };
        let global = js_sys::global();
        if let Ok(console) = js_sys::Reflect::get(&global, &JsValue::from_str("console"))
            && let Ok(func) = js_sys::Reflect::get(&console, &JsValue::from_str(method))
            && let Some(func) = func.dyn_ref::<js_sys::Function>()
        {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "console logging is best-effort and must never fail a core call"
            )]
            let _ = func.call1(&console, &JsValue::from_str(&format!("[vitapmate] {line}")));
        }
    }

    fn trace_begin(&self, _name: &str) {}

    fn trace_end(&self) {}
}
