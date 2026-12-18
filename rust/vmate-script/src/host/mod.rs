mod html;
mod time;

use std::rc::Rc;

use base64::prelude::{BASE64_STANDARD, BASE64_STANDARD_NO_PAD, Engine as _};
use mlua::{Error, Function, Lua, LuaSerdeExt, Result, Table, Value};
use serde::de::DeserializeOwned;
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use tracing::Level;
use vtop_proto::{captcha, http, parser};

use crate::{Capabilities, ScriptClock};

pub trait ScriptLogSink {
    fn log(&self, level: Level, message: &str, fields: &Json);
}

/// Flow and account are host-provided, never taken from the script's fields.
#[derive(Default)]
pub struct TracingSink {
    pub flow: String,
    pub regno: String,
}

impl ScriptLogSink for TracingSink {
    fn log(&self, level: Level, message: &str, fields: &Json) {
        let Self { flow, regno } = self;
        match level {
            Level::WARN => tracing::warn!(flow, regno, %fields, message),
            Level::INFO => tracing::info!(flow, regno, %fields, message),
            _ => tracing::debug!(flow, regno, %fields, message),
        }
    }
}

fn text(lua: &Lua) -> Result<Table> {
    let text = lua.create_table()?;
    text.set(
        "url_encode",
        Function::wrap_raw(|s: String| http::url_encode(&s)),
    )?;
    text.set(
        "form_encode",
        lua.create_function(|lua, value| {
            let pairs: Vec<[String; 2]> = from_script(lua, value)?;
            let pairs: Vec<_> = pairs
                .iter()
                .map(|[k, v]| (k.as_str(), v.as_str()))
                .collect();
            Ok(http::form_encode(&pairs))
        })?,
    )?;
    text.set(
        "base64_decode",
        lua.create_function(|lua, s: String| {
            let engine = if s.ends_with('=') {
                BASE64_STANDARD
            } else {
                BASE64_STANDARD_NO_PAD
            };
            lua.create_string(engine.decode(s).map_err(Error::external)?)
        })?,
    )?;
    text.set(
        "sha256_hex",
        Function::wrap_raw(|s: mlua::String| hex::encode(Sha256::digest(s.as_bytes()))),
    )?;
    text.set(
        "collapse_ws",
        Function::wrap_raw(|s: String| parser::html::collapse_whitespace(&s)),
    )?;
    text.set("trim", Function::wrap_raw(|s: String| s.trim().to_owned()))?;
    text.set(
        "decimal",
        Function::wrap_raw(|s: String| s.trim().parse::<f64>().ok().filter(|n| n.is_finite())),
    )?;
    text.set(
        "truncate_utf8",
        Function::wrap_raw(|mut s: String, max: usize| {
            s.truncate(s.floor_char_boundary(max));
            s
        }),
    )?;
    text.set(
        "natural_key",
        Function::wrap(|s: String| {
            use std::fmt::Write;
            let mut key = String::new();
            for part in s
                .as_bytes()
                .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
            {
                let part = std::str::from_utf8(part).map_err(Error::external)?;
                if part.starts_with(|c: char| c.is_ascii_digit()) {
                    let digits = part.trim_start_matches('0');
                    write!(&mut key, "0{:08}{digits}", digits.len()).map_err(Error::external)?;
                } else {
                    key.push_str(&part.to_lowercase());
                }
            }
            Ok(key)
        }),
    )?;
    Ok(text)
}

// Lua's allocator limit doesn't cover serde's Rust allocations. Bound the
// expanded value too, since tables and long strings can be shared repeatedly.
fn check_size(value: &Value, depth: usize, left: &mut usize) -> Result<()> {
    let cost = value.as_string().map_or(16, |s| s.as_bytes().len() + 2);
    if depth > 64 || cost > *left {
        return Err(Error::runtime("script value exceeds size or depth limit"));
    }
    *left -= cost;
    if let Value::Table(table) = value {
        table.for_each(|key: Value, item: Value| {
            if key.is_table() {
                return Err(Error::runtime("invalid table key"));
            }
            check_size(&key, depth + 1, left)?;
            check_size(&item, depth + 1, left)
        })?;
    }
    Ok(())
}

pub(crate) fn from_script<T: DeserializeOwned>(lua: &Lua, value: Value) -> Result<T> {
    let mut left = 8 << 20;
    check_size(&value, 0, &mut left)?;
    lua.from_value(value)
}

pub(crate) fn install(
    lua: &Lua,
    clock: Rc<dyn ScriptClock>,
    capabilities: Capabilities,
    sink: Rc<dyn ScriptLogSink>,
) -> Result<()> {
    let globals = lua.globals();
    globals.set("html", html::library(lua)?)?;
    globals.set("time", time::library(lua, clock)?)?;
    globals.set("text", text(lua)?)?;

    let json = lua.create_table()?;
    json.set("null", lua.null())?;
    json.set(
        "array",
        lua.create_function(|lua, ()| lua.to_value(&Json::Array(Vec::new())))?,
    )?;
    json.set("object", lua.create_function(|lua, ()| lua.create_table())?)?;
    json.set(
        "encode",
        lua.create_function(|lua, value| {
            serde_json::to_string(&from_script::<Json>(lua, value)?).map_err(Error::external)
        })?,
    )?;
    json.set(
        "decode",
        lua.create_function(|lua, s: String| {
            lua.to_value(&serde_json::from_str::<Json>(&s).map_err(Error::external)?)
        })?,
    )?;
    globals.set("json", json)?;

    let log = lua.create_table()?;
    for (name, level) in [
        ("debug", Level::DEBUG),
        ("info", Level::INFO),
        ("warn", Level::WARN),
    ] {
        let sink = sink.clone();
        log.set(
            name,
            lua.create_function(move |lua, (message, fields): (String, Value)| {
                sink.log(level, &message, &from_script(lua, fields)?);
                Ok(())
            })?,
        )?;
    }
    globals.set("log", log)?;
    if capabilities.allow_captcha {
        let lib = lua.create_table()?;
        lib.set(
            "solve",
            Function::wrap_raw(
                |data_url: String| match captcha::solve_data_url(&data_url) {
                    Ok(solution) => (Some(solution), None),
                    Err(message) => (None, Some(message)),
                },
            ),
        )?;
        globals.set("captcha", lib)?;
    }
    Ok(())
}
