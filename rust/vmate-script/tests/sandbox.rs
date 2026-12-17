use mlua::Result;
use vmate_script::{Capabilities, FixedClock, PackSource, Vm, VmProfile};

fn vm(profile: VmProfile, pack: PackSource) -> Result<Vm> {
    Vm::new(profile, FixedClock(0), Capabilities::default(), pack)
}

#[test]
fn sandbox_protects_globals_and_builtin_metatables() -> Result<()> {
    let vm = vm(VmProfile::Worker, PackSource::default())?;
    for name in [
        "require",
        "loadstring",
        "debug",
        "os",
        "io",
        "getfenv",
        "setfenv",
        "newproxy",
        "collectgarbage",
        "gcinfo",
        "print",
        "load",
        "loadfile",
        "dofile",
        "package",
    ] {
        assert!(
            vm.eval_source::<bool>(format!("return {name} == nil and _G.{name} == nil"))?,
            "{name}"
        );
    }
    for script in [
        "_G.bad = 1",
        "rawset(_G, 'bad', 1)",
        "setmetatable(_G, {})",
        "getmetatable('').__index = {}",
        "string.rep = nil",
        "time.now_ms = nil",
        "import = nil",
    ] {
        assert!(vm.eval_source::<()>(script).is_err(), "{script}");
    }
    vm.eval_source("assert(time.now_ms() == 0 and _G.bad == nil)")
}

#[test]
fn runtime_errors_unwind_and_vm_recovers() -> Result<()> {
    let vm = vm(VmProfile::Worker, PackSource::default())?;
    for source in ["error('boom')", "return (", "import('missing')"] {
        assert!(vm.eval_source::<()>(source).is_err());
        assert_eq!(vm.eval_source::<i32>("return 7")?, 7);
    }
    Ok(())
}

#[test]
fn runaway_scripts_exhaust_each_profile_and_the_next_call_gets_a_fresh_budget() -> Result<()> {
    for profile in [VmProfile::Ui, VmProfile::SmokeTest, VmProfile::Worker] {
        let vm = vm(profile, PackSource::default())?;
        let error = vm.eval_source::<()>("while true do end").unwrap_err();
        assert!(
            error.to_string().contains("budget exceeded"),
            "{profile:?}: {error}"
        );
        vm.eval_source::<()>("for i=1,20 do assert(i > 0) end")?;
    }
    Ok(())
}

#[test]
fn allocation_failure_returns_to_rust() -> Result<()> {
    let vm = vm(VmProfile::Worker, PackSource::default())?;
    let error = vm
        .eval_source::<()>(r#"local t = {}; while true do t[#t+1] = string.rep("a", 65536) end"#)
        .unwrap_err();
    assert!(matches!(error, mlua::Error::MemoryError(_)), "{error}");
    Ok(())
}

#[test]
fn modules_share_identity_and_freeze_tables() -> Result<()> {
    let mut pack = PackSource::default();
    pack.insert("shared/value.luau", "return 42")?;
    pack.insert(
        "shared/add.luau",
        "return function(n) return n + import('shared/value') end",
    )?;
    pack.insert("main.luau", "return {answer = import('shared/add')(1)}")?;
    let vm = vm(VmProfile::Worker, pack)?;
    vm.eval_source::<()>(
        r#"
        local m = import("main")
        assert(m.answer == 43 and table.isfrozen(m))
        assert(m == import("main.luau"))
        assert(import("shared/add") == import("shared/add.luau"))
        assert(not pcall(function() m.answer = 1 end))
        assert(not pcall(rawset, m, "answer", 1))
    "#,
    )?;
    assert_eq!(vm.eval_source::<i32>("return import('main').answer")?, 43);
    Ok(())
}

#[test]
fn errors_clear_the_import_stack_and_identify_cycles() -> Result<()> {
    let mut pack = PackSource::default();
    pack.insert("a.luau", "return import('b')")?;
    pack.insert("b.luau", "return import('a.luau')")?;
    pack.insert("bad.luau", "return (")?;
    let vm = vm(VmProfile::Worker, pack)?;
    for _ in 0..2 {
        let err = vm.eval_source::<()>("import('a')").unwrap_err().to_string();
        assert!(err.contains("a.luau -> b.luau -> a.luau"), "{err}");
        let err = vm
            .eval_source::<()>("import('bad')")
            .unwrap_err()
            .to_string();
        assert!(!err.contains("circular"), "{err}");
    }
    let err = vm.eval_source::<()>("import('../foo')").unwrap_err();
    assert!(err.to_string().contains("invalid pack module path"));
    Ok(())
}

#[test]
fn source_and_archive_limits_are_inclusive() -> Result<()> {
    let mut pack = PackSource::default();
    for path in [
        "../x.luau",
        "/x.luau",
        "a/../x.luau",
        "a//x.luau",
        "a/./x.luau",
        "a\\x.luau",
        "x\0.luau",
        "C:/x.luau",
        "x",
        ".luau",
    ] {
        assert!(pack.insert(path, "").is_err(), "{path}");
    }
    for bytes in [&[255][..], b"\x06\x03", b"\x1bLua", b"return 1\0"] {
        assert!(pack.insert("bad.luau", bytes).is_err());
    }
    let source = " ".repeat(256 * 1024);
    let oversized = format!("{source} ");
    assert!(pack.insert("big.luau", &oversized).is_err());
    for i in 0..16 {
        pack.insert(&format!("{i}.luau"), &source)?;
    }
    assert!(pack.insert("extra.luau", " ").is_err());
    let mut pack = PackSource::default();
    for i in 0..256 {
        pack.insert(&format!("{i}.luau"), "")?;
    }
    assert!(pack.insert("extra.luau", "").is_err());
    let vm = vm(VmProfile::Worker, pack)?;
    vm.eval_source::<()>(source)?;
    assert!(vm.eval_source::<()>(oversized).is_err());
    Ok(())
}
