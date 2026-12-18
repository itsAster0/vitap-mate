use mlua::{Function, Lua, Result, Table, Value};

use super::from_script;
use vtop_proto::parser::html::{self, Attrs, Element, Row};

fn attrs(lua: &Lua, attrs: Attrs<'_>) -> Result<Table> {
    let fields = lua.create_table()?;
    for (name, raw) in attrs.iter() {
        let name = name.to_ascii_lowercase();
        if !fields.contains_key(name.as_str())? {
            fields.raw_set(name, html::decode_entities(raw).as_ref())?;
        }
    }
    Ok(fields)
}

fn element(lua: &Lua, item: Element<'_>) -> Result<Table> {
    let table = lua.create_table()?;
    table.set("attrs", attrs(lua, item.attrs)?)?;
    table.set("inner", item.inner)?;
    Ok(table)
}

fn row(lua: &Lua, item: Row<'_>) -> Result<Table> {
    let table = lua.create_table()?;
    table.set("attrs", attrs(lua, item.attrs)?)?;
    table.set("cells", item.cells)?;
    table.set("is_th_only", item.is_th_only)?;
    Ok(table)
}

// Push each result immediately so a large page cannot exhaust mlua's
// auxiliary stack by holding a Rust handle for every matching element.
fn sequence<T>(lua: &Lua, items: Vec<T>, convert: fn(&Lua, T) -> Result<Table>) -> Result<Table> {
    let table = lua.create_table_with_capacity(items.len(), 0)?;
    for item in items {
        table.raw_push(convert(lua, item)?)?;
    }
    Ok(table)
}

fn find_header(
    lua: &Lua,
    (headers, exact, contains): (Value, Value, Option<Value>),
) -> Result<Option<usize>> {
    let headers: Vec<String> = from_script(lua, headers)?;
    let exact: Vec<String> = from_script(lua, exact)?;
    let contains: Vec<String> = contains
        .map(|v| from_script(lua, v))
        .transpose()?
        .unwrap_or_default();
    let exact: Vec<_> = exact.iter().map(String::as_str).collect();
    let contains: Vec<_> = contains.iter().map(String::as_str).collect();
    Ok(html::find_header(&headers, &exact, &contains).map(|i| i + 1))
}

pub(super) fn library(lua: &Lua) -> Result<Table> {
    let lib = lua.create_table()?;
    lib.set(
        "columns",
        lua.create_function(|lua, (cells, schema): (Value, Value)| {
            let cells: Vec<String> = from_script(lua, cells)?;
            let headers: Vec<_> = cells.iter().map(|s| html::normalize_header(s)).collect();
            let schema: std::collections::BTreeMap<String, Vec<String>> = from_script(lua, schema)?;
            let result = lua.create_table()?;
            for (field, aliases) in schema {
                let aliases: Vec<_> = aliases.iter().map(|s| html::normalize_header(s)).collect();
                let exact: Vec<_> = aliases.iter().map(String::as_str).collect();
                if let Some(index) = html::find_header(&headers, &exact, &[]) {
                    result.set(field, index + 1)?;
                }
            }
            Ok(result)
        })?,
    )?;
    lib.set(
        "has_class",
        Function::wrap(|attrs: Table, name: String| {
            Ok(attrs
                .raw_get::<Option<String>>("class")?
                .is_some_and(|s| s.split_ascii_whitespace().any(|class| class == name)))
        }),
    )?;
    lib.set(
        "input_value",
        Function::wrap_raw(|src: String, id: String| {
            html::find_first(&src, |tag, a| {
                tag.eq_ignore_ascii_case("input")
                    && (a.eq_attr("name", &id) || a.eq_attr("id", &id))
            })
            .map(|e| e.attrs.get("value").unwrap_or_default().into_owned())
        }),
    )?;
    lib.set(
        "select_options",
        lua.create_function(|lua, (src, id): (String, String)| {
            let options = lua.create_table()?;
            if let Some(select) = html::find_first(&src, |tag, a| {
                tag.eq_ignore_ascii_case("select")
                    && (a.eq_attr("name", &id) || a.eq_attr("id", &id))
            }) {
                for option in
                    html::find_all(select.inner, |tag, _| tag.eq_ignore_ascii_case("option"))
                {
                    let row = lua.create_table()?;
                    let label = html::word_text(option.inner);
                    row.set(
                        "value",
                        option.attrs.get("value").as_deref().unwrap_or(&label),
                    )?;
                    row.set("label", label)?;
                    row.set("selected", option.attrs.has("selected"))?;
                    options.raw_push(row)?;
                }
            }
            Ok(options)
        })?,
    )?;
    lib.set(
        "tables",
        lua.create_function(|lua, src: String| sequence(lua, html::tables(&src), element))?,
    )?;
    for (name, scan) in [
        ("rows", html::rows as fn(&str) -> Vec<Row<'_>>),
        ("rows_all", html::rows_all),
    ] {
        lib.set(
            name,
            lua.create_function(move |lua, src: String| sequence(lua, scan(&src), row))?,
        )?;
    }
    lib.set(
        "find_first",
        lua.create_function(|lua, (src, tag): (String, String)| {
            html::find_first(&src, |name, _| name.eq_ignore_ascii_case(&tag))
                .map(|e| element(lua, e))
                .transpose()
        })?,
    )?;
    lib.set(
        "find_all",
        lua.create_function(|lua, (src, tag): (String, String)| {
            let matches = html::find_all(&src, |name, _| name.eq_ignore_ascii_case(&tag));
            sequence(lua, matches, element)
        })?,
    )?;
    for (name, extract) in [
        ("word_text", html::word_text as fn(&str) -> String),
        ("compact_text", html::compact_text),
        ("normalize_header", html::normalize_header),
        ("decode_entities", |s| html::decode_entities(s).into_owned()),
    ] {
        lib.set(name, Function::wrap_raw(move |s: String| extract(&s)))?;
    }
    lib.set(
        "first_text",
        Function::wrap_raw(|s: String| html::first_text(&s)),
    )?;
    lib.set("find_header", lua.create_function(find_header)?)?;
    lib.set(
        "js_call_args",
        Function::wrap_raw(|s: String, name: String| html::js_call_args(&s, &name)),
    )?;
    lib.set(
        "js_var",
        Function::wrap_raw(|s: String, name: String| html::js_var(&s, &name)),
    )?;
    Ok(lib)
}
