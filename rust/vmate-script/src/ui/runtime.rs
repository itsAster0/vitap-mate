use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use mlua::{Error, Function, Lua, LuaSerdeExt, Result, SerializeOptions, Table, Value};
use serde::Serialize;
use serde_json::Value as Json;
use vmate_domain::ui_ir::{
    HostEffect, ScreenMeta, ThemeEnv, ThemeMeta, ThemeParamVal, ThemeRecipe, UiEvent, UiFrame,
    is_known_icon,
};

use super::lower::{DATA_LIMIT, plain_data, strict};
use super::{
    ScriptKvStore, diff_frames, install_ui_globals, lower_effects, lower_frame, lower_theme,
};
use crate::{Capabilities, PackSource, ScriptClock, TracingSink, Vm, VmProfile};

#[derive(Clone, Default, Serialize)]
pub struct ScreenCtx {
    pub item: Option<String>,
    pub semester: Option<String>,
    pub now_ms: i64,
    pub today: i32,
    pub pages: BTreeMap<String, Json>,
    pub settings: BTreeMap<String, Json>,
    pub analytics: BTreeMap<String, Json>,
    pub insights: bool,
    pub demo: bool,
}

fn script_value(lua: &Lua, value: &impl Serialize) -> Result<Value> {
    lua.to_value_with(
        value,
        SerializeOptions::new()
            .serialize_none_to_null(false)
            .set_array_metatable(false),
    )
}

fn import(vm: &Vm, path: &str) -> Result<Table> {
    vm.reset_budget();
    vm.lua().globals().get::<Function>("import")?.call(path)
}

fn metadata(lua: &Lua, spec: &Table, skip: &[&str]) -> Result<Json> {
    let data = lua.create_table()?;
    spec.for_each(|key: mlua::String, value: Value| {
        if !skip.contains(&key.to_str()?.as_ref()) {
            data.raw_set(key, value)?;
        }
        Ok(())
    })?;
    plain_data(lua, Value::Table(data))
}

fn screen_meta(lua: &Lua, spec: &Table) -> Result<ScreenMeta> {
    let meta: ScreenMeta = strict(metadata(
        lua,
        spec,
        &["init", "view", "render", "update", "reduce", "pages"],
    )?)?;
    if !is_known_icon(&meta.icon) {
        let (id, icon) = (&meta.id, &meta.icon);
        return Err(Error::runtime(format!(
            "screen {id}: unknown icon '{icon}'"
        )));
    }
    Ok(meta)
}

fn theme_meta(lua: &Lua, spec: &Table) -> Result<ThemeMeta> {
    let mut data = metadata(lua, spec, &["recipe"])?;
    if let Some(params) = data.get_mut("params")
        && params.as_object().is_some_and(|map| map.is_empty())
    {
        *params = Json::Array(Vec::new());
    }
    strict(data)
}

/// Paths are supplied by the pack manifest, in display order.
pub fn list_screen_meta(
    vm: &Vm,
    paths: impl IntoIterator<Item = impl AsRef<str>>,
) -> Result<Vec<ScreenMeta>> {
    paths
        .into_iter()
        .map(|path| screen_meta(vm.lua(), &import(vm, path.as_ref())?))
        .collect()
}

pub fn list_theme_meta(
    vm: &Vm,
    paths: impl IntoIterator<Item = impl AsRef<str>>,
) -> Result<Vec<ThemeMeta>> {
    paths
        .into_iter()
        .map(|path| theme_meta(vm.lua(), &import(vm, path.as_ref())?))
        .collect()
}

/// Calls the theme's `recipe(params, env)`; one that takes only `params` ignores `env`.
pub fn build_theme(
    vm: &Vm,
    module_path: &str,
    params: &[ThemeParamVal],
    env: ThemeEnv,
) -> Result<ThemeRecipe> {
    let spec = import(vm, module_path)?;
    let meta = theme_meta(vm.lua(), &spec)?;
    let values = vm.lua().create_table()?;
    for param in meta.params {
        values.set(param.key, param.default_value)?;
    }
    for param in params {
        if !param.value.is_finite() {
            return Err(Error::runtime("non-finite theme parameter"));
        }
        values.set(param.key.as_str(), param.value)?;
    }
    let env = script_value(vm.lua(), &env)?;
    let recipe = spec.raw_get::<Function>("recipe")?.call((values, env))?;
    lower_theme(vm.lua(), &meta.id, recipe)
}

fn method(spec: &Table, name: &str, alias: &str) -> Result<Function> {
    match spec.raw_get::<Option<Function>>(name)? {
        Some(f) => Ok(f),
        None => spec.raw_get(alias),
    }
}

struct Mounted {
    path: String,
    pages: Vec<String>,
    view: Function,
    update: Function,
    state: Json,
    frame: UiFrame,
}

fn state_value(lua: &Lua, state: &Json) -> Result<Value> {
    if state.is_null() {
        Ok(Value::Nil)
    } else {
        script_value(lua, state)
    }
}

/// One VM and one mounted screen. Keep state as plain data so even an
/// in-place mutation followed by a script error cannot corrupt a good mount.
pub struct ScreenHost {
    vm: Vm,
    mounted: Option<Mounted>,
}

impl ScreenHost {
    /// Accept a host-configured UI VM with its clock, logging and store.
    pub fn new(vm: Vm) -> Self {
        Self { vm, mounted: None }
    }

    pub fn from_pack(
        pack: PackSource,
        clock: impl ScriptClock + 'static,
        store: Option<Rc<RefCell<ScriptKvStore>>>,
    ) -> Result<Self> {
        let vm = Vm::with_setup(
            VmProfile::Ui,
            clock,
            Capabilities::default(),
            pack,
            TracingSink::default(),
            |lua| install_ui_globals(lua, store),
        )?;
        Ok(Self::new(vm))
    }

    pub fn mount(
        &mut self,
        mount_id: u64,
        module_path: &str,
        ctx: impl Serialize,
    ) -> Result<(ScreenMeta, UiFrame)> {
        self.start(mount_id, module_path, ctx, None, 1)
    }

    /// Restore into a fresh VM without running init or its side effects.
    pub fn mount_with_state(
        &mut self,
        mount_id: u64,
        module_path: &str,
        state_json: &str,
        ctx: impl Serialize,
    ) -> Result<(ScreenMeta, UiFrame)> {
        self.start(mount_id, module_path, ctx, Some(state_json), 1)
    }

    fn start(
        &mut self,
        mount_id: u64,
        module_path: &str,
        ctx: impl Serialize,
        saved: Option<&str>,
        rev: u32,
    ) -> Result<(ScreenMeta, UiFrame)> {
        let spec = import(&self.vm, module_path)?;
        let lua = self.vm.lua();
        let meta = screen_meta(lua, &spec)?;
        let pages = match spec.raw_get::<Option<Table>>("pages")? {
            None => Vec::new(),
            Some(t) => {
                let data = plain_data(lua, Value::Table(t))?;
                if data.as_object().is_some_and(|m| m.is_empty()) {
                    Vec::new()
                } else {
                    serde_json::from_value(data).map_err(Error::external)?
                }
            }
        };
        let view = method(&spec, "view", "render")?;
        let update = method(&spec, "update", "reduce")?;
        let ctx = script_value(lua, &ctx)?;
        let initial = if let Some(json) = saved {
            if json.len() > DATA_LIMIT {
                return Err(Error::runtime("screen state too large"));
            }
            state_value(lua, &serde_json::from_str(json).map_err(Error::external)?)?
        } else {
            spec.raw_get::<Function>("init")?.call(ctx.clone())?
        };
        let state = plain_data(lua, initial.clone())?;
        let root = view.call((initial, ctx))?;
        let frame = lower_frame(lua, root, mount_id, rev)?;
        self.mounted = Some(Mounted {
            path: module_path.into(),
            pages,
            view,
            update,
            state,
            frame: frame.clone(),
        });
        Ok((meta, frame))
    }

    fn current(&self) -> Result<&Mounted> {
        self.mounted
            .as_ref()
            .ok_or_else(|| Error::runtime("no mounted screen"))
    }

    pub fn pages(&self) -> Result<&[String]> {
        Ok(&self.current()?.pages)
    }

    pub fn dispatch(
        &mut self,
        event: UiEvent,
        ctx: impl Serialize,
    ) -> Result<(Option<UiFrame>, Vec<HostEffect>)> {
        self.render(Some(event), ctx)
    }

    pub fn update_ctx(&mut self, ctx: impl Serialize) -> Result<Option<UiFrame>> {
        Ok(self.render(None, ctx)?.0)
    }

    fn render(
        &mut self,
        event: Option<UiEvent>,
        ctx: impl Serialize,
    ) -> Result<(Option<UiFrame>, Vec<HostEffect>)> {
        self.vm.reset_budget();
        let lua = self.vm.lua();
        let mounted = self
            .mounted
            .as_mut()
            .ok_or_else(|| Error::runtime("no mounted screen"))?;
        let ctx = script_value(lua, &ctx)?;
        let state = state_value(lua, &mounted.state)?;
        let (state, effects) = if let Some(event) = event {
            mounted
                .update
                .call((state, script_value(lua, &event)?, ctx.clone()))?
        } else {
            (state, Value::Nil)
        };
        let effects = lower_effects(lua, effects)?;
        let saved = plain_data(lua, state.clone())?;
        let root = mounted.view.call((state, ctx))?;
        let prev = &mounted.frame;
        let rev = next_rev(prev)?;
        let next = lower_frame(lua, root, prev.mount_id, rev)?;
        let patch = diff_frames(prev, &next, prev.mount_id, rev);
        mounted.state = saved;
        // A no-op still commits state and effects. The shell only advances
        // its revision when it receives a frame.
        if patch.ops.is_empty() {
            return Ok((None, effects));
        }
        mounted.frame = next;
        Ok((Some(patch), effects))
    }

    /// A native status update can change the scaffold even when the Luau tree is identical.
    pub fn status_patch(&mut self) -> Result<UiFrame> {
        let frame = &mut self
            .mounted
            .as_mut()
            .ok_or_else(|| Error::runtime("no mounted screen"))?
            .frame;
        let base_rev = frame.rev;
        frame.rev = next_rev(frame)?;
        Ok(UiFrame {
            mount_id: frame.mount_id,
            rev: frame.rev,
            base_rev,
            root: frame.root,
            ops: vec![],
            page_statuses: vec![],
        })
    }

    /// After mount this is always the last validated full frame. Revision
    /// zero denotes that this host has never successfully mounted.
    pub fn resync(&self) -> UiFrame {
        self.mounted
            .as_ref()
            .map(|m| m.frame.clone())
            .unwrap_or(UiFrame {
                mount_id: 0,
                rev: 0,
                base_rev: 0,
                root: 0,
                ops: Vec::new(),
                page_statuses: vec![],
            })
    }

    pub fn export_state_json(&self) -> Result<String> {
        serde_json::to_string(&self.current()?.state).map_err(Error::external)
    }

    pub fn remount_with_state(
        &mut self,
        state_json: &str,
        ctx: impl Serialize,
    ) -> Result<(ScreenMeta, UiFrame)> {
        let mounted = self.current()?;
        self.start(
            mounted.frame.mount_id,
            &mounted.path.clone(),
            ctx,
            Some(state_json),
            next_rev(&mounted.frame)?,
        )
    }
}

fn next_rev(frame: &UiFrame) -> Result<u32> {
    frame
        .rev
        .checked_add(1)
        .ok_or_else(|| Error::runtime("screen revision exhausted"))
}
