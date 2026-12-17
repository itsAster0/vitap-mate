use std::cell::RefCell;
use std::collections::HashMap;

use mlua::{ChunkMode, Error, Lua, Result, Value};

use crate::sandbox::check_source;

#[derive(Default, Clone)]
pub struct PackSource {
    modules: HashMap<String, String>,
    bytes: usize,
}

fn validate_path(path: &str) -> Result<()> {
    if path.contains(['\\', '\0', ':'])
        || path.contains("..")
        || path
            .split('/')
            .any(|part| matches!(part, "" | "." | ".luau"))
    {
        return Err(Error::runtime("invalid pack module path"));
    }
    Ok(())
}

impl PackSource {
    pub fn insert(&mut self, path: &str, source: impl AsRef<[u8]>) -> Result<()> {
        validate_path(path)?;
        if !path.ends_with(".luau") || self.modules.contains_key(path) {
            return Err(Error::runtime("expected a unique .luau path"));
        }
        let source = check_source(source.as_ref())?;
        if self.modules.len() >= 256 || self.bytes + source.len() > 4 * 1024 * 1024 {
            return Err(Error::runtime("pack exceeds 256 files or 4 MiB"));
        }
        self.bytes += source.len();
        self.modules.insert(path.to_owned(), source.to_owned());
        Ok(())
    }

    pub fn get(&self, path: &str) -> Option<&str> {
        self.modules.get(path).map(String::as_str)
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.modules.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.modules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.modules.is_empty()
    }
}

pub(crate) fn install(lua: &Lua, pack: PackSource) -> Result<()> {
    let stack = RefCell::new(Vec::<String>::new());
    let cache = RefCell::new(HashMap::<String, Value>::new());
    let import = lua.create_function(move |lua, mut path: String| {
        validate_path(&path)?;
        if !path.ends_with(".luau") {
            path.push_str(".luau");
        }
        if let Some(value) = cache.borrow().get(&path) {
            return Ok(value.clone());
        }
        let source = pack
            .modules
            .get(&path)
            .ok_or_else(|| Error::runtime(format!("module not found: {path}")))?;
        {
            let mut stack = stack.borrow_mut();
            if stack.contains(&path) {
                return Err(Error::runtime(format!(
                    "circular import: {} -> {path}",
                    stack.join(" -> ")
                )));
            }
            stack.push(path.clone());
        }
        // Nested imports share the calling script's budget. Release the stack
        // borrow before running any script, and pop even on compile errors.
        let result = lua
            .load(source)
            .set_name(format!("@{path}"))
            .set_mode(ChunkMode::Text)
            .call::<Value>(());
        stack.borrow_mut().pop();
        let value = result?;
        if let Value::Table(table) = &value {
            table.set_readonly(true);
        }
        cache.borrow_mut().insert(path, value.clone());
        Ok(value)
    })?;
    lua.globals().raw_set("import", import)
}
