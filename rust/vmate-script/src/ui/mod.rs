//! Luau UI constructors, strict lowering, keyed patches and mounted screens.
mod diff;
mod lower;
mod runtime;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mlua::{Error, Lua, LuaSerdeExt, Result, Table, Value};
use serde_json::Value as Json;
use vmate_domain::ui_ir::{DrawAnim, is_known_icon};

pub use diff::{apply_frame, diff_frames};
pub use lower::{lower_effects, lower_frame, lower_theme};
pub use runtime::{ScreenCtx, ScreenHost, build_theme, list_screen_meta, list_theme_meta};

const STORE_LIMIT: usize = 256 * 1024;

/// One script's namespace. The host owns persistence of the entire snapshot.
#[derive(Default)]
pub struct ScriptKvStore {
    entries: BTreeMap<String, Json>,
}

impl ScriptKvStore {
    pub fn load(snapshot: &str) -> Result<Self> {
        if snapshot.len() > STORE_LIMIT {
            return Err(Error::runtime("store exceeds 256 KiB"));
        }
        let entries = serde_json::from_str(snapshot).map_err(Error::external)?;
        let store = Self { entries };
        store.snapshot()?;
        Ok(store)
    }

    pub fn snapshot(&self) -> Result<String> {
        let json = serde_json::to_string(&self.entries).map_err(Error::external)?;
        if json.len() > STORE_LIMIT {
            return Err(Error::runtime("store exceeds 256 KiB"));
        }
        Ok(json)
    }

    fn set(&mut self, key: String, value: Option<Json>) -> Result<()> {
        let Some(value) = value else {
            self.entries.remove(&key);
            return Ok(());
        };
        let old = self.entries.insert(key.clone(), value);
        if let Err(error) = self.snapshot() {
            if let Some(old) = old {
                self.entries.insert(key, old);
            } else {
                self.entries.remove(&key);
            }
            return Err(error);
        }
        Ok(())
    }
}

fn store_library(lua: &Lua, store: Rc<RefCell<ScriptKvStore>>) -> Result<Table> {
    let lib = lua.create_table()?;
    let reader = store.clone();
    lib.set(
        "get",
        lua.create_function(move |lua, key: String| {
            let store = reader.try_borrow().map_err(Error::external)?;
            match store.entries.get(&key) {
                Some(value) => lua.to_value_with(
                    value,
                    mlua::SerializeOptions::new()
                        .serialize_none_to_null(false)
                        .set_array_metatable(false),
                ),
                None => Ok(Value::Nil),
            }
        })?,
    )?;
    let writer = store.clone();
    lib.set(
        "set",
        lua.create_function(move |lua, (key, value): (String, Value)| {
            let value = if value.is_nil() {
                None
            } else {
                Some(lower::plain_data(lua, value)?)
            };
            writer
                .try_borrow_mut()
                .map_err(Error::external)?
                .set(key, value)
        })?,
    )?;
    lib.set(
        "keys",
        lua.create_function(move |lua, ()| {
            let store = store.try_borrow().map_err(Error::external)?;
            lua.create_sequence_from(store.entries.keys().cloned())
        })?,
    )?;
    Ok(lib)
}

const CONTAINERS: &[&str] = &[
    "page",
    "lazy_list",
    "column",
    "row",
    "section_card",
    "list_group",
    "pager",
    "reveal",
    "hero",
    "timeline_row",
    "fact_grid",
    "panel",
    "sheet",
];
const LEAVES: &[&str] = &[
    "section_header",
    "text",
    "icon",
    "badge",
    "kind_chip",
    "stat_tile",
    "tile",
    "group_item",
    "info_row",
    "callout",
    "empty_state",
    "updated_line",
    "button",
    "icon_button",
    "choice_chip",
    "connected_choice",
    "toggle",
    "slider",
    "stepper",
    "text_field",
    "day_picker",
    "native_slot",
    "progress_bar",
    "pips",
    "span_bar",
    "month_grid",
    "week_strip",
    "countdown",
    "spacer",
    "divider",
    "ring",
    "day_grid",
    "chart",
    "metric_strip",
    "time_grid",
    "timeline_gap",
    "medallion",
    "ring_label",
    "draw",
];
const SHAPES: &[&str] = &[
    "line",
    "rect",
    "circle",
    "path",
    "dot_grid",
    "lines",
    "gradient",
    "particles",
    "text_mark",
];
/// Prop sets already checked, so a screen pays for a check once per shape of call, not per render.
const CHECKED_LIMIT: usize = 4_096;

/// `file:line` of the script that called the running Rust function.
fn caller(lua: &Lua) -> String {
    lua.inspect_stack(1, |debug| {
        let source = debug.source();
        let file = source.short_src.as_deref().unwrap_or("?").to_owned();
        match debug.current_line() {
            Some(line) => format!("{file}:{line}"),
            None => file,
        }
    })
    .unwrap_or_else(|| "?".into())
}

fn tagged(lua: &Lua, name: &str, props: Table, children: Option<Table>) -> Result<Table> {
    let node = lua.create_table()?;
    node.raw_set("_kind", name)?;
    node.raw_set("props", props)?;
    node.raw_set("children", children)?;
    node.set_readonly(true);
    Ok(node)
}

/// What a constructor checks of its props, `tag` (`type` or `shape`) added to them.
type Check = fn(lower::Object) -> Result<()>;

fn check_node(mut props: lower::Object) -> Result<()> {
    let kind = props
        .get("type")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    if let Some(pad) = props.remove("pad") {
        lower::pad(pad)?;
    }
    if let Some(frame) = props.remove("frame") {
        lower::frame(frame)?;
    }
    for name in ["key", "grow", "share"]
        .into_iter()
        .chain(lower::slots(&kind).iter().map(|(name, _)| *name))
    {
        props.remove(name);
    }
    lower::lower_kind(props).map(drop)
}

/// A library of constructors that check their props when called, so a misspelt or mistyped one
/// fails at the script's own line. Each set of prop names that passed is remembered; lowering checks
/// every value again.
fn constructors(
    lua: &Lua,
    library: &str,
    tag: &'static str,
    names: impl IntoIterator<Item = &'static str>,
    check: Check,
) -> Result<Table> {
    let table = lua.create_table()?;
    let checked: Rc<RefCell<BTreeSet<String>>> = Rc::default();
    for name in names {
        let checked = checked.clone();
        let library = library.to_owned();
        table.set(
            name,
            lua.create_function(move |lua, (props, children): (Table, Option<Table>)| {
                let fail = |why: &dyn std::fmt::Display| {
                    Error::runtime(format!("{}: {library}.{name}: {why}", caller(lua)))
                };
                if children.is_some() && !CONTAINERS.contains(&name) {
                    return Err(fail(&"cannot have children"));
                }
                let mut keys = Vec::new();
                props.for_each(|key: Value, _: Value| {
                    keys.push(match key {
                        Value::String(key) => key.to_str()?.to_owned(),
                        _ => return Err(fail(&"props take only names")),
                    });
                    Ok(())
                })?;
                keys.sort_unstable();
                let seen = format!("{name}\0{}", keys.join("\0"));
                if !checked.borrow().contains(&seen) {
                    let mut data = lower::plain_data(lua, Value::Table(props.clone()))
                        .and_then(lower::object)
                        .map_err(|e| fail(&message(&e)))?;
                    if data.insert(tag.into(), name.into()).is_some() {
                        return Err(fail(&format!("reserved field '{tag}'")));
                    }
                    check(data).map_err(|e| fail(&message(&e)))?;
                    let mut checked = checked.borrow_mut();
                    if checked.len() >= CHECKED_LIMIT {
                        checked.clear();
                    }
                    checked.insert(seen);
                }
                tagged(lua, name, props, children)
            })?,
        )?;
    }
    Ok(table)
}

/// An error's own words, without mlua's "runtime error: " before them.
fn message(error: &Error) -> String {
    match error {
        Error::RuntimeError(message) => message.clone(),
        other => other.to_string(),
    }
}

/// A function that hands back the record it is given once it reads as a `T`.
fn record<T: serde::de::DeserializeOwned + serde::Serialize>(
    lua: &Lua,
    name: &'static str,
) -> Result<mlua::Function> {
    lua.create_function(move |lua, spec: Table| {
        let data = lower::plain_data(lua, Value::Table(spec.clone()))?;
        lower::strict::<T>(data)
            .map_err(|e| Error::runtime(format!("{}: {name}: {}", caller(lua), message(&e))))?;
        Ok(spec)
    })
}

/// Install before sandboxing, via `Vm::with_setup`. Without a host store the VM
/// still has a private, ephemeral namespace.
pub fn install_ui_globals(lua: &Lua, store: Option<Rc<RefCell<ScriptKvStore>>>) -> Result<()> {
    let globals = lua.globals();
    let nodes = CONTAINERS.iter().chain(LEAVES).copied();
    globals.set("ui", constructors(lua, "ui", "type", nodes, check_node)?)?;
    let draw = constructors(
        lua,
        "draw",
        "shape",
        SHAPES.iter().copied(),
        lower::check_layer,
    )?;
    draw.set("anim", record::<DrawAnim>(lua, "draw.anim")?)?;
    for (name, field) in [
        ("time", Some("period_ms")),
        ("param", Some("key")),
        ("press", None),
        ("progress", None),
    ] {
        draw.set(
            name,
            lua.create_function(move |lua, value: Value| {
                let source = lua.create_table()?;
                source.set("type", name)?;
                if let Some(field) = field {
                    source.set(field, value)?;
                }
                Ok(source)
            })?,
        )?;
    }
    globals.set("draw", draw)?;
    // Settings do not pass through UiNodeKind, so check their props here.
    let setting = lua.create_table()?;
    for (name, extra) in [
        ("bool", &[][..]),
        ("number", &["min", "max", "step", "unit"]),
        ("choice", &["options"]),
        ("text", &["max_chars"]),
    ] {
        setting.set(
            name,
            lua.create_function(move |lua, props: Table| {
                let fail =
                    |why: String| Error::runtime(format!("{}: setting.{name}: {why}", caller(lua)));
                props.for_each(|key: mlua::String, value: Value| {
                    let key = key.to_str()?;
                    if key.as_ref() == "icon" {
                        let icon = value.as_string().map(|icon| icon.to_string_lossy());
                        return match icon {
                            Some(icon) if is_known_icon(&icon) => Ok(()),
                            _ => Err(fail(format!("unknown icon {value:?}"))),
                        };
                    }
                    if matches!(key.as_ref(), "key" | "title" | "note" | "default")
                        || extra.contains(&key.as_ref())
                    {
                        Ok(())
                    } else {
                        Err(fail(format!("unknown setting field '{key}'")))
                    }
                })?;
                tagged(lua, name, props, None)
            })?,
        )?;
    }
    globals.set("setting", setting)?;
    for name in ["watch_page", "refresh_page", "unwatch_page"] {
        globals.set(
            name,
            lua.create_function(move |lua, props: Table| {
                let effect = lua.create_table()?;
                effect.set("type", name)?;
                effect.set("page", props.raw_get::<String>("page")?)?;
                effect.set("args", props.raw_get::<Value>("args")?)?;
                Ok(effect)
            })?,
        )?;
    }
    for name in ["screen", "theme"] {
        globals.set(name, lua.create_function(|_, spec: Table| Ok(spec))?)?;
    }
    globals.set("store", store_library(lua, store.unwrap_or_default())?)
}
