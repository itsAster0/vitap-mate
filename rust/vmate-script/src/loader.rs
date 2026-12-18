use std::cell::RefCell;
use std::collections::HashMap;

use crate::{LocalBytecode, Vm};
use mlua::{ChunkMode, Error, Lua, Result, Value};
use std::sync::{Arc, OnceLock};

use crate::sandbox::check_source;

#[derive(Default, Clone)]
pub struct PackSource {
    modules: Arc<HashMap<String, Module>>,
    bytes: usize,
}

#[derive(Clone)]
struct Module {
    text: String,
    compiled: OnceLock<std::result::Result<Arc<LocalBytecode>, String>>,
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
        Arc::make_mut(&mut self.modules).insert(
            path.to_owned(),
            Module {
                text: source.to_owned(),
                compiled: OnceLock::new(),
            },
        );
        Ok(())
    }

    /// Replace only the requested modules, discarding their compiled bytecode.
    pub fn with_overrides<'a>(
        &self,
        overrides: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Self> {
        let mut source = self.clone();
        for (path, text) in overrides {
            if let Some(old) = Arc::make_mut(&mut source.modules).remove(path) {
                source.bytes -= old.text.len();
            }
            source.insert(path, text)?;
        }
        Ok(source)
    }

    pub fn get(&self, path: &str) -> Option<&str> {
        self.modules.get(path).map(|module| module.text.as_str())
    }

    /// Only locally compiled bytecode crosses VM boundaries. Lua values stay VM-local.
    pub fn bytecode(&self, path: &str) -> Result<Arc<LocalBytecode>> {
        let module = self
            .modules
            .get(path)
            .ok_or_else(|| Error::runtime(format!("module not found: {path}")))?;
        module
            .compiled
            .get_or_init(|| {
                Vm::compile_to_bytecode(&module.text)
                    .map(Arc::new)
                    .map_err(|err| err.to_string())
            })
            .clone()
            .map_err(Error::runtime)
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
        let bytecode = pack.bytecode(&path)?;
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
            .load(bytecode.as_bytes())
            .set_name(format!("@{path}"))
            .set_mode(ChunkMode::Binary)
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

#[test]
fn pack_clones_share_code_and_isolate_new_modules() {
    let mut pack = PackSource::default();
    pack.insert("a.luau", "return 1").unwrap();
    let mut copy = pack.clone();
    assert!(Arc::ptr_eq(&copy.modules, &pack.modules));
    assert!(Arc::ptr_eq(
        &copy.bytecode("a.luau").unwrap(),
        &pack.bytecode("a.luau").unwrap()
    ));
    copy.insert("b.luau", "return 2").unwrap();
    assert!(pack.get("b.luau").is_none());
}
