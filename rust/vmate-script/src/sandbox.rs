use std::cell::Cell;
use std::rc::Rc;

use mlua::{ChunkMode, Compiler, Error, FromLuaMulti, Lua, Result, Value, VmState};

use crate::{PackSource, ScriptLogSink, TracingSink, host, loader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmProfile {
    Worker,
    Ui,
    SmokeTest,
}

impl VmProfile {
    pub const fn memory_limit(self) -> usize {
        match self {
            Self::Worker | Self::SmokeTest => 8 << 20,
            Self::Ui => 12 << 20,
        }
    }

    // Luau interrupts at calls and loop backedges, not every bytecode instruction.
    pub const fn interrupt_budget(self) -> u32 {
        match self {
            Self::Worker => 5_000_000,
            Self::Ui => 500_000,
            Self::SmokeTest => 2_000_000,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Capabilities {
    pub allow_captcha: bool,
}

pub trait ScriptClock {
    fn now_ms(&self) -> i64;
}

#[derive(Debug, Clone, Copy)]
pub struct FixedClock(pub i64);

impl ScriptClock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.0
    }
}

pub(crate) fn check_source(bytes: &[u8]) -> Result<&str> {
    if bytes.len() > 256 * 1024 {
        return Err(Error::runtime("module exceeds 256 KiB"));
    }
    if bytes.first().is_some_and(|&b| b < b'\t' || b == 0x1b) || bytes.contains(&0) {
        return Err(Error::runtime("bytecode rejected: expected Luau source"));
    }
    std::str::from_utf8(bytes).map_err(|_| Error::runtime("expected UTF-8 source, not bytecode"))
}

/// Only the local compiler can produce this token. No constructor from pack bytes.
pub struct LocalBytecode(Vec<u8>);

impl LocalBytecode {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

pub struct Vm {
    lua: Lua,
    profile: VmProfile,
    remaining: Rc<Cell<u32>>,
}

impl Vm {
    pub fn new(
        profile: VmProfile,
        clock: impl ScriptClock + 'static,
        capabilities: Capabilities,
        pack: PackSource,
    ) -> Result<Self> {
        Self::with_log_sink(profile, clock, capabilities, pack, TracingSink::default())
    }

    pub fn with_log_sink(
        profile: VmProfile,
        clock: impl ScriptClock + 'static,
        capabilities: Capabilities,
        pack: PackSource,
        sink: impl ScriptLogSink + 'static,
    ) -> Result<Self> {
        Self::with_setup(profile, clock, capabilities, pack, sink, |_| Ok(()))
    }

    pub fn with_setup(
        profile: VmProfile,
        clock: impl ScriptClock + 'static,
        capabilities: Capabilities,
        pack: PackSource,
        sink: impl ScriptLogSink + 'static,
        setup: impl FnOnce(&Lua) -> Result<()>,
    ) -> Result<Self> {
        let lua = Lua::new();
        // mlua's toggle is infallible. Its loader checks codegen support
        // and Luau keeps the interpreter entry point if compilation fails.
        #[cfg(luau_jit)]
        lua.enable_jit(profile == VmProfile::Ui);
        lua.set_memory_limit(profile.memory_limit())?;
        let remaining = Rc::new(Cell::new(profile.interrupt_budget()));
        let budget = remaining.clone();
        lua.set_interrupt(move |_| {
            let next = budget
                .get()
                .checked_sub(1)
                .ok_or_else(|| Error::runtime("Luau instruction budget exceeded"))?;
            budget.set(next);
            Ok(VmState::Continue)
        });

        let globals = lua.globals();
        for name in [
            "loadstring",
            "require",
            "debug",
            "os",
            "io",
            "getfenv",
            "setfenv",
            "newproxy",
            "collectgarbage",
            "gcinfo",
            "print",
        ] {
            globals.raw_set(name, Value::Nil)?;
        }
        host::install(&lua, Rc::new(clock), capabilities, Rc::new(sink))?;
        loader::install(&lua, pack)?;
        setup(&lua)?;
        lua.sandbox(true)?;
        // Also protect the per-thread proxy against shadowing host libraries.
        lua.globals().set_readonly(true);
        Ok(Self {
            lua,
            profile,
            remaining,
        })
    }

    pub fn reset_budget(&self) {
        self.remaining.set(self.profile.interrupt_budget());
    }

    pub(crate) fn lua(&self) -> &Lua {
        &self.lua
    }

    pub fn eval_source<T: FromLuaMulti>(&self, source: impl AsRef<[u8]>) -> Result<T> {
        let source = check_source(source.as_ref())?;
        self.reset_budget();
        self.lua
            .load(source)
            .set_name("=script")
            .set_mode(ChunkMode::Text)
            .call(())
    }

    pub fn compile_to_bytecode(source: impl AsRef<[u8]>) -> Result<LocalBytecode> {
        Compiler::new()
            .compile(check_source(source.as_ref())?)
            .map(LocalBytecode)
    }

    pub fn eval_local<T: FromLuaMulti>(&self, bytecode: &LocalBytecode) -> Result<T> {
        self.reset_budget();
        self.lua
            .load(&bytecode.0)
            .set_name("=local")
            .set_mode(ChunkMode::Binary)
            .call(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_locally_compiled_chunks_use_binary_mode() -> Result<()> {
        let vm = Vm::new(
            VmProfile::SmokeTest,
            FixedClock(0),
            Capabilities::default(),
            PackSource::default(),
        )?;
        let compiled = Vm::compile_to_bytecode("return 40 + 2")?;
        assert_eq!(vm.eval_local::<i32>(&compiled)?, 42);
        assert!(
            vm.eval_source::<()>(&compiled.0)
                .unwrap_err()
                .to_string()
                .contains("bytecode")
        );
        assert!(Vm::compile_to_bytecode(&compiled.0).is_err());
        assert!(Vm::compile_to_bytecode("return (").is_err());
        Ok(())
    }
}
