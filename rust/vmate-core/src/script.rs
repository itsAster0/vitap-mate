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

use std::sync::Arc;

use vmate_domain::pack_state::PackStatusView;
use vmate_domain::ui_ir::{ScreenMeta, ThemeMeta, ThemeParamVal, ThemeRecipe};
use vmate_script::{ScriptClock, TracingSink, ui};

use crate::Core;
use crate::pack::{KeyRing, LoadedPack, PackManager};
use crate::script_runtime::ScreenRuntime;

pub(crate) const EMBEDDED_PACK: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/embedded_pack.tar.gz"));

pub(crate) struct ScriptEngine {
    pub(crate) packs: Arc<PackManager>,
    pub(crate) screens: ScreenRuntime,
}

pub(crate) fn error(reason: impl ToString) -> CoreError {
    CoreError::Other {
        reason: reason.to_string(),
    }
}

pub(crate) struct UiClock(pub(crate) Arc<dyn crate::runtime::Clock>);

impl ScriptClock for UiClock {
    fn now_ms(&self) -> i64 {
        self.0.now_ms()
    }
}

impl LoadedPack {
    fn paths(&self, prefix: &'static str) -> impl Iterator<Item = &String> {
        self.toml
            .entries
            .iter()
            .filter_map(move |(key, path)| key.starts_with(prefix).then_some(path))
    }

    pub(crate) fn entry(&self, key: &str) -> Result<&str, CoreError> {
        self.toml
            .entries
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| error("Unknown script entry"))
    }
}

impl Core {
    // Like the other synchronous cache APIs, call these queries off the UI thread.
    // Even opening the pack consumes a pending OTA boot attempt, so defer it until first use.
    pub(crate) fn script_engine(&self) -> Result<&ScriptEngine, CoreError> {
        self.scripts
            .get_or_init(|| {
                let packs = PackManager::open(
                    self.shared.fs.clone(),
                    &self.dir,
                    &self.cache,
                    EMBEDDED_PACK,
                    // No OTA signing key is provisioned in the baseline build.
                    KeyRing::new(),
                    SCRIPT_ENGINE_API,
                    SCRIPT_ENGINE_VERSION,
                )
                .map_err(|e| e.to_string())?;
                Ok(ScriptEngine {
                    packs: Arc::new(packs),
                    screens: ScreenRuntime::start().map_err(|e| e.to_string())?,
                })
            })
            .as_ref()
            .map_err(error)
    }

    fn catalog_vm(&self, pack: &LoadedPack) -> Result<Vm, CoreError> {
        Vm::with_setup(
            VmProfile::Ui,
            UiClock(self.schedule.runtime.clock().clone()),
            Capabilities::default(),
            pack.source.clone(),
            TracingSink::default(),
            |lua| ui::install_ui_globals(lua, None),
        )
        .map_err(error)
    }

    pub fn list_script_screens(&self) -> Vec<ScreenMeta> {
        self.script_engine()
            .and_then(|engine| {
                let pack = engine.packs.active();
                ui::list_screen_meta(&self.catalog_vm(&pack)?, pack.paths("screen_")).map_err(error)
            })
            .unwrap_or_default()
    }

    pub fn list_script_themes(&self) -> Vec<ThemeMeta> {
        self.script_engine()
            .and_then(|engine| {
                let pack = engine.packs.active();
                ui::list_theme_meta(&self.catalog_vm(&pack)?, pack.paths("theme_")).map_err(error)
            })
            .unwrap_or_default()
    }

    pub fn build_script_theme(
        &self,
        theme_id: String,
        params: Vec<ThemeParamVal>,
    ) -> Result<ThemeRecipe, CoreError> {
        let pack = self.script_engine()?.packs.active();
        let path = pack.entry(&format!("theme_{theme_id}"))?;
        ui::build_theme(&self.catalog_vm(&pack)?, path, &params).map_err(error)
    }

    pub fn script_pack_status(&self) -> PackStatusView {
        match self.script_engine() {
            Ok(engine) => engine.packs.status(),
            Err(_) => PackStatusView {
                active_slot: "Unavailable".into(),
                version: 0,
                sha256_short: String::new(),
                health_label: "Unavailable".into(),
                quarantined_count: 0,
                safe_mode: true,
            },
        }
    }

    pub fn set_script_safe_mode(&self, enabled: bool) -> Result<PackStatusView, CoreError> {
        self.script_engine()?
            .packs
            .set_safe_mode(enabled)
            .map_err(error)
    }
}
