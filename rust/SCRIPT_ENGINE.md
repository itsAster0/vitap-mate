# vitap-mate Luau Script Engine & A/B OTA Architecture (`api = 0`)

This document is the working blueprint for turning `vitap-mate` into a sandboxed Luau-scriptable engine with crash-proof A/B OTA script packs.

## 1. Hard Boundaries & System Topology

```text
Script Pack (Bundled Factory Archive + Signed A/B OTA Packs)
  ├── pack.toml (capabilities, entrypoints)
  ├── vtop/*, vitian/*, auth/* (.luau)
  ├── shared/*, screens/*, settings.luau, wrapped/*
  └── themes/* (.luau)
        │
        ▼
Native Rust Engine (vmate-core + rust/vmate-script)
  ├── PackManager      (Ed25519 verify, A/B slots, 2-crash auto-rollback, bytecode cache)
  ├── Worker VM Pool   (parsers, diff, widgets; 8 MiB cap, JIT off, interrupt budget)
  ├── UI VM            (screens, themes; <4 ms render budget, JIT on arm64/host)
  ├── Host Primitives  (html.*, time.*, text.*, json.*, log.*, captcha.solve, SecretHandle, store.*)
  ├── UiFrame Differ   (keyed diff + node/depth/byte validation)
  └── Core Services    (Flight queue, PageWatch, PageId::Script, Cache, Consent, Proof)
        │
        ├── BoltFFI UiFrame patches ──▶ Thin Native Shell (Compose / future SwiftUI)
        │                                 ├── ScreenStore (~42 M3 Expressive primitives)
        └── ThemeRecipe + DrawRecipe ───▶ └── 120fps drawWithCache Theme Runner
```

### Native-Only Surfaces (Never Scripted)
- **`settings.json` cold-start read** (`SettingsStore`) — synchronous pre-frame-1 load so theme mode, pure black, and display size never flash and cold start never boots Luau.
- **Recovery & safety** — Sign Out, Clear Session, Developer Server, **Safe Mode / Reset Script Pack**.
- **Login 2-field UI form** — raw password keystrokes stay out of Luau UI state (`vtop/login.luau` handles network/HTML parsing via opaque `SecretHandle`s).
- **Security, crypto, ML** — `vtop-proof`, `consent::allowed`, `vtop-proto::captcha`, `vitian-proto::crypto`.
- **Platform I/O & OS pickers** — `NetPort`, `CookiePort`, `SecretPort`, `SystemPort`, DND/SAF/OAuth/Biometric/Glance host.

## 2. Engine Decisions

- **Luau JIT:** Enabled on `aarch64-linux-android` and 64-bit host (`luau-jit`) from Phase 1, with automatic bytecode-interpreter fallback if `PROT_EXEC` is blocked (e.g. hardened Android). Disabled on `armv7` and iOS (App Store W^X rules) and disabled on Worker / Smoke-Test VMs.
- **Pack signing:** Offline Ed25519 signing key alongside `keystore/` (gitignored), with an embedded public key ring (`keyId -> [u8; 32]`) in `vmate-core` for seamless key rotation. Debug builds (`#[cfg(debug_assertions)]`) allow unsigned local `packs/dev_override/` hot-reload only.
- **Versioning rule:** `api = 0` stays internal while migrating first-party features; `engine.d.luau` freezes to `api = 1` only after real screens prove every primitive. BoltFFI `UiFrame` / `ThemeRecipe` IR is private to the binary.

## 3. Sandbox & Host Primitives (`rust/vmate-script`)

- `#![forbid(unsafe_code)]`, `edition = "2024"`, `[lints] workspace = true`.
- Strip globals **before** `lua.sandbox(true)`: `loadstring`, `require`, `debug`, `os`, `getfenv`, `setfenv`, `newproxy`, `collectgarbage`, `gcinfo`, `print`.
- Always compile `.luau` source with `ChunkMode::Text` on-device (never accept remote bytecode); cache compiled bytecode locally under `<cache>/bytecode/<archive_sha256>_e<engine_abi>/`.
- Inject `import("shared/attendance")` resolving only normalized relative `.luau` paths within the active pack, compiling once, catching cycles, and caching `table.freeze()` exports.
- Enforce per-VM memory limits (Worker: 8 MiB, UI: 12 MiB, Smoke-Test: 8 MiB) and Luau interrupt instruction budgets (Worker: 5M ops, UI: 500k ops, Smoke-Test: 2M ops).
- Host libraries:
  - `html.*` — wraps `vtop-proto::parser::html` zero-DOM scanner.
  - `time.*` — wraps `vtop-proto::dates` + injected `Clock` (deterministic in VOPR / tests).
  - `text.*` — URL encode, form encode, base64 decode, SHA-256 hex, whitespace collapse.
  - `json.*` — `encode` / `decode` via `serde_json`.
  - `log.*` — structured tracing (`debug`, `info`, `warn`) carrying flow id + `regno`.
  - `captcha.solve` — Tier 0 only, delegates to `vtop-proto::captcha::solve_data_url`.
  - `store.*` — namespaced atomic JSON KV (256 KiB cap per script).

## 4. UI IR & Semantic Primitives (`rust/vmate-domain/src/ui_ir.rs`, `scripts/engine.d.luau`)

- Semantic-only UI: no raw `dp`, no hex colors, no manual offsets, no per-frame Lua callbacks. Every dynamic sibling requires a unique non-empty `key`.
- Hard Rust validation budgets per frame:
  - `MAX_NODES = 1_500`
  - `MAX_DEPTH = 24`
  - `MAX_TEXT_BYTES = 2_000` (UTF-8)
  - Unique dynamic sibling keys
- ~42 semantic primitives mapped 1:1 to `design/src/vitapmate/ui/` (M3 Expressive), plus `ThemeRecipe` + capped `DrawRecipe` (max 64 layers, 512 path points) executed natively in `drawWithCache` at 120fps.

## 5. Crash-Proof A/B OTA Architecture (`PackState` & `PackManager`)

### Factory archive

`mise run factory-pack` runs the same verified ustar/gzip builder as `mise run pack-build`.
The Android and iOS Rust build tasks and release tasks generate the gitignored
`app/assets/factory_pack.tgz`. Android reads the asset with `AssetManager`.
Xcode copies the same file into the app bundle for `NSBundle`.

On first use, `SystemPort::factory_pack` supplies the bytes. Rust validates and caches
the archive and its metadata per core. Reading metadata leaves pending boot attempts
untouched. The app signature protects the factory archive. If it is missing, corrupt
or incompatible, Rust logs the failure and reports scripts unavailable in safe mode,
leaving native recovery and the persisted slots intact.

### On-Disk Layout (`FileSystem::write_atomic`)
```text
<files>/packs/
├── state.json                  # single atomic source of truth (~400 bytes)
├── slot_a/
│   ├── manifest.json           # OTA only, canonical signed manifest bytes
│   ├── signature.b64           # OTA only, Ed25519 signature
│   └── pack.tar.gz             # verified compressed archive (<=4 MiB, <=256 files, <=256 KiB/file)
├── slot_b/
│   └── ...                     # inactive / staging or fallback slot
└── dev_override/               # DEBUG BUILDS ONLY

<cache>/bytecode/
└── <archive_sha256>_e<engine_abi>/
    ├── index.json
    └── *.luauc
```

### Boot Health Gate & Rollback Invariants
1. **Pre-frame-1 isolation:** Cold start reads `settings.json` only; Luau never boots before frame 1.
2. **Factory seeding and upgrades** use slot A on first boot. A newer factory version or a changed factory digest on a seeded slot triggers reseeding. `SlotId::Embedded` remains the persisted name for the bundled fallback. Safe mode uses it without overwriting suspended OTA slots.
3. **2-crash auto-rollback:** A newly activated slot starts in `SlotHealth::Pending { boot_attempts: 0, fallback }`. Each boot increments `boot_attempts` atomically before VM init. If `boot_attempts >= 2`, quarantine `active.sha256` (FIFO cap 16), switch to `fallback` (or `Embedded`), mark `Confirmed`, and emit `pack_rollback`.
4. **Health confirmation:** One clean UI render or parser run marks `Pending` -> `Confirmed`.
5. **Inactive-only staging:** OTA downloads and smoke-tests only into the inactive slot (`A` if active is `B`/`Embedded`, else `B`), keeping the active slot untouched through power loss or `ENOSPC`.
6. **Live swap:** `ArcSwap<LoadedPack>` lets in-flight fetches finish on their cloned `Arc`; mounted screens serialize state and re-render a fresh full `UiFrame` (`base_rev = 0`), with immediate in-process rollback on fatal VM error.
7. **Kill-switch auto-unpause:** Convex `config:status` extends kill-switches with `belowPack`; activating a pack with `version >= belowPack` immediately unpauses affected pages.

## 6. Phased Execution Plan

- **Phase 1:** `rust/vmate-script` foundation, host primitives, sandbox/OOM/interrupt/unwind tests, `ui_ir.rs` + `pack_state.rs` domain models, `scripts/engine.d.luau`, Android/iOS C++ linkage & `mise run script-check`.
- **Phase 2:** Coroutine `LuauMachine<T>` + `SecretHandle` in `vmate-script` / `vtop-client`, `PageId::Script` + `PageContent::Json`, `PackManager` A/B OTA runtime + Convex `config:status` pack payload, `vtop/marks.luau`, `vtop/login.luau`, `vtop/otp.luau`.
- **Phase 3:** `UiFrame` keyed differ, `ScreenRuntime` in `vmate-core`, BoltFFI `engine.rs`, Compose `ScreenStore.kt` + primitive renderer, `scripts/shared/marks.luau` + `scripts/screens/marks.luau` vertical slice + emulator verification.
- **Phase 4:** Bytecode cache, `script_prefs` + `store.*` KV + `scripts/settings.luau`, `mise run script-watch` hot-reload, inspector/StateDump telemetry, VOPR OTA crash/rollback fuzz scenarios.
- **Phase 5:** Full parser, analytics, screen, diff, widget & wrapped migration (Waves A–D).
- **Phase 6:** Scriptable themes & 120fps `DrawRecipe` runner.
- **Phase 7:** Freeze `api = 1` and unlock Tier 1 community plugins.
