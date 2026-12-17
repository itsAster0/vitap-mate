//! Luau script engine integration for `vmate-core`.

use vmate_domain::policy::problem::CoreError;
use vmate_script::{Capabilities, FixedClock, PackSource, Vm, VmProfile};

pub const SCRIPT_ENGINE_API: u32 = 0;
pub const SCRIPT_ENGINE_VERSION: u32 = 1;

/// Smoke-tests that the embedded Luau VM boots, enforces its sandbox, compiles local bytecode,
/// and unwinds runtime errors cleanly across FFI boundaries.
pub fn script_engine_probe() -> Result<String, CoreError> {
    let vm = Vm::new(
        VmProfile::SmokeTest,
        FixedClock(0),
        Capabilities::default(),
        PackSource::default(),
    )
    .map_err(|err| CoreError::Other {
        reason: format!("script vm init failed: {err}"),
    })?;
    let sum: i32 = vm
        .eval_source("return 20 + 22")
        .map_err(|err| CoreError::Other {
            reason: format!("script eval failed: {err}"),
        })?;
    let bytecode =
        Vm::compile_to_bytecode("return html.word_text('<b>ok</b>')").map_err(|err| {
            CoreError::Other {
                reason: format!("script compile failed: {err}"),
            }
        })?;
    let text: String = vm.eval_local(&bytecode).map_err(|err| CoreError::Other {
        reason: format!("script bytecode eval failed: {err}"),
    })?;
    let unwound = vm.eval_source::<()>("error('probe')").is_err();
    if sum != 42 || text != "ok" || !unwound {
        return Err(CoreError::Other {
            reason: "script probe invariant failed".into(),
        });
    }
    Ok(format!(
        "luau:api={SCRIPT_ENGINE_API}:engine={SCRIPT_ENGINE_VERSION}"
    ))
}
