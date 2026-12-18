use std::collections::BTreeSet;

use mlua::{Error, Lua, LuaSerdeExt, Result, Table, Value};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value as Json};
use sha2::{Digest, Sha256};
use vmate_domain::ui_ir::{
    DrawLayer, DrawRecipe, HostEffect, MAX_UI_DEPTH, MAX_UI_NODES, ThemeRecipe, UiBox, UiFrame,
    UiNode, UiNodeKind, UiOp, UiPad, UiSlot, is_known_icon, validate_draw_recipe, validate_frame,
};

use super::CONTAINERS;

pub(super) type Object = Map<String, Json>;
pub(super) const DATA_LIMIT: usize = 8 << 20;

// A Lua table can be both a map and a sequence. Reject mixed or sparse data
// instead of silently losing keys, and charge shared values on each visit.
pub(super) fn plain_data(lua: &Lua, value: Value) -> Result<Json> {
    fn read(value: Value, array_mt: &Table, depth: usize, left: &mut usize) -> Result<Json> {
        let cost = value.as_string().map_or(16, |s| s.as_bytes().len() + 2);
        if depth > 64 || cost > *left {
            return Err(Error::runtime("UI data exceeds size or depth limit"));
        }
        *left -= cost;
        match value {
            v if v.is_nil() || v == Value::NULL => Ok(Json::Null),
            Value::Boolean(v) => Ok(v.into()),
            Value::String(s) => Ok(s.to_str()?.to_string().into()),
            Value::Integer(i) => Ok(i.into()),
            Value::Number(n) if n.is_finite() => {
                // Luau numbers include integral timestamps beyond i32.
                if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 {
                    Ok((n as i64).into())
                } else {
                    Ok(n.into())
                }
            }
            Value::Table(table) => {
                let len = table.raw_len();
                if len > 0 || table.metatable().as_ref() == Some(array_mt) {
                    let mut count = 0;
                    table.for_each(|key: Value, _: Value| {
                        if !matches!(key, Value::Integer(i) if i > 0 && i as usize <= len) {
                            return Err(Error::runtime(
                                "expected a dense list without extra fields",
                            ));
                        }
                        count += 1;
                        Ok(())
                    })?;
                    if count != len || len > *left {
                        return Err(Error::runtime("sparse or oversized list"));
                    }
                    let mut items = Vec::new();
                    for i in 1..=len {
                        items.push(read(table.raw_get(i)?, array_mt, depth + 1, left)?);
                    }
                    Ok(Json::Array(items))
                } else {
                    let mut object = Object::new();
                    table.for_each(|key: Value, item: Value| {
                        let Value::String(key) = key else {
                            return Err(Error::runtime("expected string keys"));
                        };
                        let cost = key.as_bytes().len() + 2;
                        *left = left
                            .checked_sub(cost)
                            .ok_or_else(|| Error::runtime("UI data too large"))?;
                        object.insert(
                            key.to_str()?.to_string(),
                            read(item, array_mt, depth + 1, left)?,
                        );
                        Ok(())
                    })?;
                    Ok(Json::Object(object))
                }
            }
            _ => Err(Error::runtime("expected finite, plain JSON data")),
        }
    }
    read(value, &lua.array_metatable(), 0, &mut { DATA_LIMIT })
}

pub(super) fn object(value: Json) -> Result<Object> {
    match value {
        Json::Object(map) => Ok(map),
        _ => Err(Error::runtime("expected a record")),
    }
}

fn list(value: &mut Json) -> Result<&mut Vec<Json>> {
    if value.as_object().is_some_and(Object::is_empty) {
        *value = Json::Array(Vec::new());
    }
    value
        .as_array_mut()
        .ok_or_else(|| Error::runtime("expected a list"))
}

fn lists(map: &mut Object, names: &[&str]) -> Result<()> {
    for name in names {
        if let Some(value) = map.get_mut(*name) {
            list(value)?;
        }
    }
    Ok(())
}

/// `on_x = "name"` is short for `on_x = {name = "name"}`.
fn actions(map: &mut Object) {
    for (key, value) in map {
        if key.starts_with("on_") && value.is_string() {
            let mut action = Object::new();
            action.insert("name".into(), value.take());
            *value = action.into();
        }
    }
}

fn no_extra(map: &Object) -> Result<()> {
    if let Some(name) = map.keys().next() {
        return Err(Error::runtime(format!("unknown field '{name}'")));
    }
    Ok(())
}

// The IR denies unknown enum fields but some nested records are also used
// by tolerant readers. Check their keys against the typed representation.
pub(super) fn strict<T: DeserializeOwned + Serialize>(value: Json) -> Result<T> {
    fn check(input: &Json, typed: &Json) -> Result<()> {
        match (input, typed) {
            (Json::Object(a), Json::Object(b)) => {
                for (key, value) in a {
                    let field = b
                        .get(key)
                        .ok_or_else(|| Error::runtime(format!("unknown field '{key}'")))?;
                    check(value, field)?;
                }
            }
            (Json::Array(a), Json::Array(b)) => {
                for (value, field) in a.iter().zip(b) {
                    check(value, field)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    let result = T::deserialize(&value).map_err(Error::external)?;
    check(
        &value,
        &serde_json::to_value(&result).map_err(Error::external)?,
    )?;
    Ok(result)
}

pub(super) fn tagged(value: Json, tag: &str) -> Result<(Object, Option<Json>)> {
    let mut record = object(value)?;
    let Some(Json::String(name)) = record.remove("_kind") else {
        return Err(Error::runtime("expected a tagged constructor"));
    };
    let mut props = object(record.remove("props").unwrap_or_default())?;
    if props.insert(tag.into(), name.into()).is_some() {
        return Err(Error::runtime(format!("reserved field '{tag}'")));
    }
    let children = record.remove("children");
    no_extra(&record)?;
    Ok((props, children))
}

/// A `draw.*` shape, `shape` included, as a layer: its paint beside its op. Gradients bring their
/// own colours, so a `color` or `stroke` on one stays in the op, which refuses it.
pub(super) fn layer(mut shape: Object) -> Result<Json> {
    let mut paint = Object::new();
    let gradient = shape.get("shape").and_then(Json::as_str) == Some("gradient");
    for key in ["alpha", "anims", "color", "stroke", "dash", "unit"] {
        if gradient && matches!(key, "color" | "stroke" | "dash") {
            continue;
        }
        if let Some(v) = shape.remove(key) {
            paint.insert(key.into(), v);
        }
    }
    lists(&mut paint, &["anims"])?;
    lists(&mut shape, &["points", "stops"])?;
    paint.insert("op".into(), shape.into());
    Ok(paint.into())
}

/// Checks one shape as `draw.*` makes it, so a bad one fails where it is written.
pub(super) fn check_layer(shape: Object) -> Result<()> {
    let layer: DrawLayer = strict(layer(shape)?)?;
    let layers = vec![layer];
    validate_draw_recipe(&DrawRecipe { layers }).map_err(Error::external)
}

fn recipe(value: &mut Json) -> Result<()> {
    let layers = value
        .get_mut("layers")
        .ok_or_else(|| Error::runtime("expected draw layers"))?;
    for (index, item) in list(layers)?.iter_mut().enumerate() {
        let (shape, children) = tagged(item.take(), "shape")?;
        if children.is_some() {
            return Err(Error::runtime("draw layers cannot have children"));
        }
        *item = layer(shape).map_err(|e| context(&format!("layer {}", index + 1), &e))?;
    }
    Ok(())
}

pub fn lower_theme(lua: &Lua, id: &str, value: Table) -> Result<ThemeRecipe> {
    let mut theme = object(plain_data(lua, Value::Table(value))?)?;
    if theme.insert("id".into(), id.into()).is_some() {
        return Err(Error::runtime("theme id belongs on the spec"));
    }
    if let Some(surfaces) = theme.get_mut("surfaces") {
        for surface in list(surfaces)? {
            if let Some(draw) = surface.get_mut("recipe") {
                recipe(draw)?;
            }
        }
    }
    if let Some(draw) = theme.get_mut("atmosphere") {
        recipe(draw)?;
    }
    let result: ThemeRecipe = strict(theme.into())?;
    for draw in result
        .surfaces
        .iter()
        .map(|s| &s.recipe)
        .chain(&result.atmosphere)
    {
        validate_draw_recipe(draw).map_err(Error::external)?;
    }
    Ok(result)
}

pub fn lower_effects(lua: &Lua, value: Value) -> Result<Vec<HostEffect>> {
    if value.is_nil() {
        return Ok(Vec::new());
    }
    let mut effects = plain_data(lua, value)?;
    for effect in list(&mut effects)? {
        if let Some(map) = effect.as_object_mut() {
            lists(map, &["args", "summary", "fields"])?;
        }
    }
    strict(effects)
}

/// The props a kind takes as nodes of its own, besides its children, and the slot each fills.
pub(super) fn slots(kind: &str) -> &'static [(&'static str, UiSlot)] {
    match kind {
        "page" | "section_card" | "section_header" => &[("trailing", UiSlot::Trailing)],
        "group_item" => &[
            ("lead", UiSlot::Lead),
            ("trailing", UiSlot::Trailing),
            ("below", UiSlot::Below),
        ],
        "callout" | "empty_state" => &[("below", UiSlot::Below)],
        _ => &[],
    }
}

/// One node's own props, `type` included and `key`, `grow` and slots taken out, as its kind.
pub(super) fn lower_kind(mut props: Object) -> Result<UiNodeKind> {
    actions(&mut props);
    lists(
        &mut props,
        &[
            "options", "spans", "cells", "days", "points", "pages", "metrics", "runs",
        ],
    )?;
    if let Some(cells) = props.get_mut("cells") {
        for cell in list(cells)?.iter_mut().filter_map(Json::as_object_mut) {
            actions(cell);
            lists(cell, &["marks"])?;
        }
    }
    if let Some(columns) = props.get_mut("columns") {
        for column in list(columns)? {
            if let Some(blocks) = column.get_mut("blocks") {
                list(blocks)?;
            }
        }
    }
    if let Some(draw) = props.get_mut("recipe") {
        recipe(draw)?;
    }
    // UiNodeKind itself denies unknown fields. Only nested records need the additional key check.
    let nested = props.values().any(|v| v.is_object() || v.is_array());
    let mut kind: UiNodeKind = if nested {
        strict(props.into())?
    } else {
        serde_json::from_value(props.into()).map_err(Error::external)?
    };
    if let UiNodeKind::Page { page, pages, .. } = &mut kind {
        // The leading page goes first, so the shell and the watches read one list.
        match page {
            Some(lead) => {
                pages.retain(|p| p != lead);
                pages.insert(0, lead.clone());
            }
            None => page.clone_from(&pages.first().cloned()),
        }
    }
    if let UiNodeKind::Spacer { size } = kind
        && !(0.0..=UiPad::MAX).contains(&size)
    {
        return Err(Error::runtime(format!(
            "'size' must be from 0 to {}",
            UiPad::MAX
        )));
    }
    match &kind {
        UiNodeKind::Row { space, .. } | UiNodeKind::Column { space, .. } => {
            within("row", "space", *space, 0.0..=UiPad::MAX)?
        }
        UiNodeKind::Text {
            size,
            tracking,
            leading,
            runs,
            ..
        } => {
            within("text", "size", *size, 6.0..=96.0)?;
            within("text", "tracking", *tracking, -8.0..=8.0)?;
            within("text", "leading", *leading, 0.5..=3.0)?;
            for run in runs {
                within("run", "size", run.size, 6.0..=96.0)?;
                within("run", "tracking", run.tracking, -8.0..=8.0)?;
            }
        }
        UiNodeKind::Icon { size, .. } => within("icon", "size", *size, 8.0..=64.0)?,
        UiNodeKind::ProgressBar { height, .. } => {
            within("progress_bar", "height", *height, 2.0..=32.0)?
        }
        UiNodeKind::Ring { size, stroke, .. } => {
            within("ring", "size", *size, 8.0..=160.0)?;
            within("ring", "stroke", *stroke, 1.0..=24.0)?;
        }
        _ => {}
    }
    if let Some(icon) = kind.icons().into_iter().find(|icon| !is_known_icon(icon)) {
        return Err(Error::runtime(format!(
            "unknown icon '{icon}' (engine.d.luau's `Icon` lists them)"
        )));
    }
    Ok(kind)
}

/// `pad` as a number, the same on every side, or `{x, y, start, top, end, bottom}`, the sides
/// overriding `x` and `y`.
pub(super) fn pad(value: Json) -> Result<UiPad> {
    let side = |v: &Json| -> Result<f64> {
        match v.as_f64() {
            Some(n) if (0.0..=UiPad::MAX).contains(&n) => Ok(n),
            _ => Err(Error::runtime(format!(
                "'pad' sides must be numbers from 0 to {}",
                UiPad::MAX
            ))),
        }
    };
    match value {
        Json::Number(_) => {
            let n = side(&value)?;
            Ok(UiPad {
                start: n,
                top: n,
                end: n,
                bottom: n,
            })
        }
        Json::Object(map) => {
            let mut pad = UiPad::default();
            for (name, v) in &map {
                let n = side(v)?;
                match name.as_str() {
                    "x" => (pad.start, pad.end) = (n, n),
                    "y" => (pad.top, pad.bottom) = (n, n),
                    "start" | "top" | "end" | "bottom" => {}
                    other => return Err(Error::runtime(format!("'pad' has no side '{other}'"))),
                }
            }
            for (name, v) in &map {
                let n = side(v)?;
                match name.as_str() {
                    "start" => pad.start = n,
                    "top" => pad.top = n,
                    "end" => pad.end = n,
                    "bottom" => pad.bottom = n,
                    _ => {}
                }
            }
            Ok(pad)
        }
        _ => Err(Error::runtime("'pad' must be a number or a table of sides")),
    }
}

/// `frame`: the box a node is drawn in, its `inset` written like `pad`.
pub(super) fn frame(value: Json) -> Result<UiBox> {
    let Json::Object(mut map) = value else {
        return Err(Error::runtime("'frame' must be a table"));
    };
    actions(&mut map);
    if let Some(inset) = map.remove("inset") {
        map.insert(
            "inset".into(),
            serde_json::to_value(pad(inset)?).map_err(Error::external)?,
        );
    }
    for side in ["width", "height", "min_height"] {
        if let Some(n) = map.get(side)
            && !n.as_f64().is_some_and(|n| (0.0..=UiBox::MAX).contains(&n))
        {
            return Err(Error::runtime(format!(
                "'frame.{side}' must be from 0 to {}",
                UiBox::MAX
            )));
        }
    }
    strict(map.into()).map_err(|e| context("frame", &e))
}

/// A number prop of a kind, checked to lie in `range`.
fn within(
    kind: &str,
    name: &str,
    value: Option<f64>,
    range: std::ops::RangeInclusive<f64>,
) -> Result<()> {
    match value {
        Some(n) if !range.contains(&n) => Err(Error::runtime(format!(
            "{kind}'s '{name}' must be from {} to {}",
            range.start(),
            range.end()
        ))),
        _ => Ok(()),
    }
}

/// The props every node takes.
struct Common {
    key: String,
    grow: bool,
    pad: Option<UiPad>,
    share: Option<f64>,
    frame: Option<UiBox>,
}

fn common(props: &mut Object) -> Result<Common> {
    let key = match props.remove("key") {
        None => String::new(),
        Some(Json::String(key)) => key,
        Some(_) => return Err(Error::runtime("'key' must be a string")),
    };
    let grow = match props.remove("grow") {
        None => false,
        Some(Json::Bool(grow)) => grow,
        Some(_) => return Err(Error::runtime("'grow' must be a boolean")),
    };
    let pad = props.remove("pad").map(pad).transpose()?;
    let share = match props.remove("share") {
        None => None,
        Some(w) => match w.as_f64() {
            Some(w) if w > 0.0 && w <= 1e6 => Some(w),
            _ => return Err(Error::runtime("'share' must be a number above 0")),
        },
    };
    let frame = props.remove("frame").map(frame).transpose()?;
    Ok(Common {
        key,
        grow: grow || share.is_some(),
        pad,
        share,
        frame,
    })
}

/// `e` under `what`, without the "runtime error" each wrapping would add.
pub(super) fn context(what: &str, e: &Error) -> Error {
    match e {
        Error::RuntimeError(message) => Error::runtime(format!("{what}: {message}")),
        other => Error::runtime(format!("{what}: {other}")),
    }
}

/// How an error names the node: its kind, and its key or index under its parent.
fn step(kind: &str, key: &str, index: usize) -> String {
    if key.is_empty() {
        format!("{kind}[{}]", index + 1)
    } else {
        format!("{kind}({key:?})")
    }
}

#[derive(Default)]
struct Builder {
    ids: BTreeSet<u32>,
    ops: Vec<UiOp>,
}

impl Builder {
    fn id(&mut self, parent: u32, slot: UiSlot, index: usize, key: &str) -> u32 {
        let mut hash = Sha256::new();
        hash.update(parent.to_le_bytes());
        if key.is_empty() {
            hash.update([0, slot as u8]);
            hash.update((index as u32).to_le_bytes());
        } else {
            hash.update([1]);
            hash.update(key.as_bytes());
        }
        let bytes: [u8; 32] = hash.finalize().into();
        let [a, b, c, d, ..] = bytes;
        let mut id = u32::from_le_bytes([a, b, c, d]);
        // The short wire id is not a unique hash. Keep both nodes on collision.
        while !self.ids.insert(id) {
            id = id.wrapping_add(1);
        }
        id
    }

    fn node(
        &mut self,
        value: Json,
        parent: u32,
        slot: UiSlot,
        index: usize,
        depth: usize,
    ) -> Result<u32> {
        if depth > MAX_UI_DEPTH || self.ids.len() >= MAX_UI_NODES {
            return Err(Error::runtime("UI tree exceeds node or depth budget"));
        }
        let (mut props, children) = tagged(value, "type")?;
        let kind = props
            .get("type")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned();
        let Common {
            key,
            grow,
            pad,
            share,
            frame,
        } = common(&mut props)?;
        let here = step(&kind, &key, index);
        let at = |e: Error| context(&here, &e);
        if children.is_some() && !CONTAINERS.contains(&kind.as_str()) {
            return Err(at(Error::runtime("cannot have children")));
        }
        let page = kind == "page";
        let mut groups = Vec::new();
        if let Some(mut content) = children {
            groups.push((UiSlot::Content, std::mem::take(list(&mut content)?)));
        }
        for &(name, slot) in slots(&kind) {
            if let Some(mut child) = props.remove(name) {
                let group = if page {
                    std::mem::take(list(&mut child).map_err(at)?)
                } else {
                    if !child.is_object() {
                        return Err(at(Error::runtime(format!("expected a node for {name}"))));
                    }
                    vec![child]
                };
                groups.push((slot, group));
            }
        }
        let kind = lower_kind(props).map_err(at)?;
        let node = UiNode {
            key,
            slot,
            grow,
            pad,
            share,
            frame,
            kind,
        };
        let id = self.id(parent, slot, index, &node.key);
        self.ops.push(UiOp::Put { id, node });
        let mut ids = Vec::new();
        for (slot, group) in groups {
            for (index, child) in group.into_iter().enumerate() {
                if child != Json::Bool(false) {
                    // Errors below already name their node; prefix the way down to it.
                    let child =
                        self.node(child, id, slot, index, depth + 1)
                            .map_err(|e| match e {
                                Error::RuntimeError(m) => Error::runtime(format!("{here} > {m}")),
                                other => context(&here, &other),
                            })?;
                    ids.push(child);
                }
            }
        }
        if !ids.is_empty() {
            self.ops.push(UiOp::Children { id, ids });
        }
        Ok(id)
    }
}

pub fn lower_frame(lua: &Lua, root: Table, mount_id: u64, rev: u32) -> Result<UiFrame> {
    let mut builder = Builder::default();
    let value = plain_data(lua, Value::Table(root))?;
    let root = builder.node(value, 0, UiSlot::Content, 0, 1)?;
    // Canonical order also makes reference patch application directly comparable.
    builder.ops.sort_unstable_by_key(|op| match op {
        UiOp::Put { id, .. } => (0, *id),
        UiOp::Children { id, .. } => (1, *id),
        UiOp::Remove { id } => (2, *id),
    });
    let frame = UiFrame {
        mount_id,
        rev,
        base_rev: 0,
        root,
        ops: builder.ops,
        page_statuses: vec![],
    };
    validate_frame(&frame).map_err(Error::external)?;
    Ok(frame)
}
