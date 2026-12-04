# Deep Modular Architecture & Pre-Push Migration Plan (`vitap-mate`)

Date: 2026-12-03  
Workspace: `/Users/aster0/projects/college/vitap-mate-refactor` (separate `jj` workspace branched from `main`; all phases land locally before push)

## Goals

1. **Deep modules with a single simple interface** — collapse ~250 `Core` FFI methods and 20 `with_foreign` traits into a 4-verb `Core` (`watch_shell`, `watch_page`, `send`, `read`) + `BootSettings` + 4 coarse `Host` ports + ~12 pure stateless calculators.
2. **Maximum cross-platform portability** — move all remaining non-UI logic out of Kotlin (`AppSession`, `OtpAutofill` solver, `AccountTeardown`, `BackgroundSync` eligibility/filtering, `Docs` state/sort/reconciliation, flow minting, state-dump assembly) into OS-neutral Rust crates, so porting to iOS (SwiftUI) or Desktop only requires native UI screens + 4 thin `Host` ports.
3. **Data-Oriented Programming (DOP) + Lua-inspired code quality**:
   - Data separated from behavior: immutable value snapshots (`ShellView`, `PageSnapshot`, `PageContent`, `Command`, `Query`, `Prompt`) transformed by pure functions `(State, Event) -> (State, Effects)`.
   - Table-driven dispatch over branching hierarchies (`spec::each`, `page_watch::ROWS`, `settings::rows`, `TunableKey`, `Features.kt`).
   - Instance-owned state (`lua_State` model): zero hidden global mutable statics in `vmate-domain` or `vmate-core` so parallel tests spin up isolated `Core` instances with zero interference.
   - `lauxlib` rule: `vmate-ffi`, widgets, `AssistantFunctions`, `BackgroundSync`, and `PushService` talk to `vmate-core` strictly through its public 4-verb API + `BootSettings`.
   - Mechanisms, not one-off policies: one `ShellView` push for app state, one `PageSpec` + `rememberPage` path for pages, typed exports for actions.
   - 100% OS-neutral `vmate-domain` and `vmate-core`: zero `#[cfg(target_os = ...)]` in either crate (Android `android_log-sys` / Perfetto `ATrace` lives behind `LogSink` in `vmate-ffi`).
   - Panic-free release builds (`deny(unwrap_used, expect_used, indexing_slicing, string_slice, panic)`) with `debug_assert!` invariant checks and compile-time redacting secret newtypes.
4. **Minimal external dependencies & relevant naming**:
   - Drop `convex_sync_types = "=0.10.2"` + `anyhow` (-58 transitive crates + duplicate `base64 0.13`) in favor of a local typed Convex JSON/WS wire codec.
   - Gate `vtop-tlsn` (225 crates) behind `IdentityProver` + `proof` feature and `vm1` behind `UdpRoute` + `udp` feature (both enabled by default for release; disableable for fast dev builds).
   - Remove `vtop-tlsn`'s hidden relative `include_str!` into `vtop-core/assets/sectigo_dv_r36.pem`.
   - Keep `vtop-*` only where VIT-AP's VTOP portal is directly modeled; use `vmate-*` for app/shared crates and `vm1-*` for VTOP-agnostic UDP crates.
   - Keep the existing crash-safe JSON storage (`store.rs` — no SQLite migration), `tracing` (spans + Perfetto), `async-trait` (UniFFI 0.32, then BoltFFI), and `scraper`/`html5ever`.

---

## Target Workspace Topology & Naming

```text
rust/
├── vtop-proto/        (keep)              Sans-I/O VTOP HTML parsers, page machines, PageSpec, frozen cache/wire types, VITAP_INTERMEDIATE_CA_PEM
├── vtop-client/       (from vtop-core)    VTOP HTTP/session/auth/OTP client; Transport trait; no FFI
├── vtop-tlsn/         (keep)              TLSNotary proof of VTOP /vtop/content
├── vtop-mcp/          (keep)              VTOP MCP tools
├── vtop-engine/       (from vtop-bridge)  Server engine binary (axum + vtop-client + vtop-mcp)
├── vtop-verifier/     (keep)              Stateless TLSNotary verifier binary
│
├── vmate-shared/      (from vtop-shared)  Shared app↔backend crypto/envelopes, vectors, page dictionary
├── vm1/               (from vtop-wire)    Noise IK + Reed-Solomon UDP transport (0 VTOP logic)
├── vm1-gateway/       (from vtop-gateway) UDP-to-HTTPS relay binary (0 VTOP logic)
│
├── vmate-domain/      (NEW)               Pure app domain: 0 I/O, 0 async, 0 SystemTime, 0 std::fs; optional `uniffi` feature
├── vmate-core/        (NEW)               App runtime & orchestration: 0 UniFFI, 0 target_os cfg; `proof` & `udp` features
└── vmate-ffi/         (from vtop-ffi)     <600 LOC UniFFI cdylib (`libvmate_ffi.so`, `vmate_ffi.kt`) + Android LogSink
```

### Acyclic Phone Build Dependency Graph

```text
vmate-ffi
 ├── vmate-core (default features = ["proof", "udp"])
 │    ├── vmate-domain (default: NO uniffi)
 │    │    └── vtop-proto
 │    ├── vtop-client (NO reqwest feature; resolver = "2")
 │    │    ├── vtop-proto
 │    │    └── vmate-shared
 │    ├── vmate-shared
 │    ├── vtop-tlsn (optional, feature = "proof")
 │    └── vm1 (default-features = false, optional, feature = "udp")
 └── vmate-domain (features = ["uniffi"])
```

---

## Core Interfaces & Low-Level Mechanics

### 1. Concurrency & Lock Hierarchy
- Instance-owned `Runtime` (`Arc<smol::Executor<'static>>`, `Arc<dyn Clock>`, shutdown wake, joined worker threads on drop).
- Strict lock order:
  1. `Core::session_slot: Mutex<Signed>` — never held across `.await` or foreign callbacks.
  2. `store::Locks` — per-file atomic RMW mutexes + 4 MB `DecodedCache` mutex.
  3. Leaf state mutexes (`ShellHub`, `Schedule`, `PageWatch`) — microsecond hold times.
- **Invariant:** Never call any `Host` trait or listener while holding any lock. Clone payload, drop guard, call inside `catch_unwind(AssertUnwindSafe(...))`.
- **Monotonic Coalesced Delivery (`ShellHub`):** `(version: u64, view: Arc<ShellView>)` delivered in strict monotonic order via a single-consumer coalescing task into Kotlin's `MutableStateFlow<ShellView>`.

### 2. The 4 Coarse `Host` Ports (Replacing 11 Platform I/O Traits)
- `NetPort`: `http_send`, `ws_open`, `udp_open`, `udp_resolve`
- `CookiePort`: `cookie_header`, `set_cookies`, `clear`, `flush` (VTOP WebView cookie sharing)
- `SecretPort`: `seal(alias, bytes)`, `open(alias)` (unifies `PasswordCipher` + `SecretBox`)
- `SystemPort`: `open_url`, `connectivity`, `trust_roots`, `on_platform_cleanup`

### 3. The 4-Verb `Core` + `BootSettings` (Replacing ~250 Methods + 9 Observer Traits)
- `BootSettings::open(data_dir)` — synchronous pre-frame-1 settings & legacy SharedPreferences import; passed into `Core::new`.
- `FlowCtx { id: String, unattended: bool }` — eliminates `AppEvents::is_flow_unattended` reverse callback.
- `Core::watch_shell(listener) -> WatchHandle` — pushes atomic `ShellView` (phase, account, settings, semesters, sync health + `background_sync_available`, fetch-all, activity, unseen changes, unified `Prompt`, docs, gmail, forwarding, live problems, background problem).
- `Core::watch_page(flow, PageRequest, listener) -> PageWatchHandle` — pushes delta-aware `PageSnapshot { status, content: Option<PageContent> }` (sends `content: Some(...)` only when `updated_at` changes; eliminates 2-step `PageStatus → cached_x` round-trip).
- `Core::send(flow, Command) -> Result<CommandReply, CoreError>` — single traced chokepoint for all mutations/flows.
- `Core::read(flow, Query) -> Result<QueryResult, CoreError>` — one-shot offline/cached/computed reads (widgets, AssistantFunctions, wrapped, logs, state dump, web session).
- `Core::set_app_shown(flow, shown)` — foreground/background signal.
- ~12 stateless pure calculator functions exported directly for synchronous Compose rendering.

### 4. Secret Newtypes (`vmate-domain/src/secret.rs`)
- `SecretString`, `CsrfToken`, `OtpCode`, `AuthToken`: `Debug`/`Display` print `"[REDACTED]"`, clear buffer on drop, `.expose()` only at transport/Keystore boundaries.

---

## Frozen Contracts (Never Break)

1. `rust/vtop-proto/tests/spec_contract.txt` (18 positional `PageSpec` rows).
2. `rust/vtop-proto/src/types.rs` & `tests/frozen/<versionCode>/` (8 release cache snapshots).
3. `rust/vmate-shared/vectors/*.json` (`device_sig`, `mail_seal`, `tokens`, `engine`, `server_codes`).
4. `backend/guides/demo.json` & `backend/API.md`.
5. Existing user on-disk files in `filesDir` & `cacheDir` (`account.json`, `session.json`, `settings.json`, `device.json`, `server_last_student.json`, `regno_sharing.json`, `route.json`, `proxy.json`, `udp-gateway.json`, `udp/*`, `gmail.sealed`, `live_outings.json`, `docs/*.json`, `semesters.json`, `semester.json`, `forwarding*.json`, `consent.json`, `vtop_recent.json`, `pages/**`, `changes.json`, `activity.jsonl`, `logs/app.jsonl`).

---

## 8-Phase Execution Sequence

- **Phase 0 — Baseline & Upgrade Fixtures:** Save this plan; add Rust on-disk upgrade compatibility tests locking all existing `filesDir`/`cacheDir` JSON formats; verify baseline `mise run check`.
- **Phase 1 — Extract Pure `rust/vmate-domain`:** Create `vmate-domain` (`clippy.toml` forbidding `SystemTime`/`std::fs`/`std::net`, optional `uniffi` feature, secret newtypes); move ~12.4k LOC pure modules + `AppSession`, `OtpAutofill` rules, `BackgroundSync.available()`, `Docs` reducer; re-export in `vtop-ffi`. Gate: `cargo test -p vmate-domain` (`<1s`) + `mise run check-rust`.
- **Phase 2 — Trim & Isolate Dependencies:** Replace `convex_sync_types` + `anyhow` with local `convex/wire.rs` + golden JSON vectors (-58 crates); gate `vtop-tlsn` (`proof`) & `vtop-wire` (`udp`) behind traits + Cargo features; move `sectigo_dv_r36.pem` to `vtop-proto`. Gate: `mise run check-rust` + `cargo deny check` + `--no-default-features` check.
- **Phase 3 — Collapse Platform Traits to 4 `Host` Ports + `FlowCtx`:** Unify 11 platform I/O traits into `NetPort`, `CookiePort`, `SecretPort`, `SystemPort`; replace `is_flow_unattended` with `FlowCtx`; consolidate Kotlin host adapters under `core/src/vitapmate/host/`. Gate: `mise run rust-android && ./kotlin test && ./kotlin build`.
- **Phase 4 — Build 4-Verb `Core`, `BootSettings`, Unified `PromptBoard` & Instance-Owned Runtime:** Implement `watch_shell`, `watch_page`, `send`, `read`, `ShellHub`, unified `PromptBoard` + internal background OTP solver (deleting `SyncOtp`), `AccountTeardown` in Rust, `StateDump`/`Flow` in Rust, zero global statics. Gate: `mise run check-rust`.
  - *Built instead (2026-12-04):* the typed `Core` exports stay; the generic `send(Command)` / `read(Query)` / `watch_page(PageRequest)` would have traded them for untyped replies, so they and their draft types were dropped. `ShellHub` (`vtop-ffi/src/shell.rs`) owns one `ShellView` (phase, account, settings with sync health, semesters, Fetch all, activity, unseen changes, consent and OTP prompts) and `Core::watch_shell` delivers it coalesced and in version order. `shell_boot(settings)` is the synchronous boot snapshot. Background problems and handover statuses stay events on `AppEvents`, since coalescing would drop some.
- **Phase 5 — Migrate Kotlin Shell & All 15 Features; Delete Legacy FFI:** Introduce `AppStore` (`ShellView`) + simplified `rememberPage(PageRequest)`. Switch all 15 `features/*`, `app/`, widgets, `AssistantFunctions`, `BackgroundSync`, `BiometricFetch`, `PushService`. Delete ~14 mirror files, `AppSession.kt`, `AccountTeardown.kt`, `OtpAutofill.kt`, legacy `impl Core` blocks & old observer traits. Gate: `mise run rust-android && mise run check` + emulator smoke check.
  - *Built instead (2026-12-04):* `AppStore` (`core/src/vitapmate/data/AppStore.kt`) takes the `ShellView` push; `AccountWatch`, `SessionPhase`, `UnseenChanges`, `SyncHealthState`, `FetchAllState` and the other mirrors' state went, with `AccountListener`, `SettingsListener`, `OtpListener` and seven `AppEvents` methods. Pages stay on `rememberPage` + `PageScaffold` over `page_watch`. Docs, Gmail and forwarding are still read by Kotlin, not pushed.
- **Phase 6 — Split `rust/vmate-core` & Thin `rust/vmate-ffi` (`< 600 LOC`):** Move all runtime/orchestration into `rust/vmate-core` (0 UniFFI, 0 `target_os`); keep Android `LogSink` in `vmate-ffi`; verify `lauxlib` rule. Gate: `mise run check`.
  - *Built (2026-12-04):* split `rust/vmate-core` (OS-neutral, 0 FFI, 0 `target_os`, `#![forbid(unsafe_code)]`, `clippy.toml` session-export `disallowed-methods`, optional `proof` & `udp` plugins) from the FFI crate (`lauxlib` rule: calls only `vmate-core`'s public API, Android logcat + Perfetto `ATrace` in `android_log.rs`). Keeping typed `Core` exports (from Phase 4) puts `vmate-ffi/src/` at ~2,000 LOC of thin forwarding + async `catch_unwind` wrappers and port/listener bridges rather than `< 600 LOC`.
- **Phase 6b — Swap UniFFI for BoltFFI (0.32.1) on the 4-verb surface:** Once `vmate-ffi` holds only the 4 verbs, the 4 `Host` ports, the listeners and the pure calculators, regenerate it with BoltFFI: `#[export]` on `Core` and its `impl`, `#[data]` on records and enums (`cfg_attr(feature = "ffi", ...)` in `vmate-domain`, which calls `boltffi::scaffolding!()` under that feature), `#[error]` on `CoreError`, and `#[export]` above `#[async_trait]` on the ports (the docs show the opposite order; it fails to build). Drop the `net.java.dev.jna:jna` AAR from `core/module.yaml` (BoltFFI uses JNI) and `uniffi`/`uniffi-bindgen` from Cargo. `mise run rust-android` builds the Rust `.so` as today, then compiles BoltFFI's generated `jni_glue.c` with the NDK clang into the same `jniLibs/<abi>/`; Kotlin package `vitapmate.core` via `[targets.android.kotlin] package`. Why: no JNA, JNI calls, and BoltFFI's Swift generator for an iOS shell. Doing it after the surface shrinks means about 10 exports change, not 250. Spike (2026-12-04, JVM): a class with sync, async and `Result` methods, data enums as sealed classes, a sync listener called from Rust-owned threads, an async foreign port, and a record from a second workspace crate all worked through the generated Kotlin. Still unproven: the NDK build of `jni_glue.c` (including armeabi-v7a), `.so` size against UniFFI, cancelling an async call, and listener cost on Android (on the JVM each call from a Rust thread attaches a new Java thread). Gate: `mise run check` + emulator smoke check.
  - *Built (2026-12-04):* migrated the full typed `Core` surface, 4 flattened `Host` ports (`NetPort` with `u64` handle IDs + `Core::ws_on_open`/`ws_on_text`/`ws_on_closed`, `CookiePort`, `SecretPort`, `SystemPort`), listeners and `vmate-domain` (`feature = "ffi"`) to BoltFFI 0.32.1 (`crate-type = ["staticlib"]`, `rust/boltffi.toml` + `rust/boltffi.dev.toml`, JNI via NDK clang `jni_glue.c`, zero JNA in `core/module.yaml`, Swift-ready). `mise run rust-android` (`boltffi pack android --release --deny-skipped` with `-Zbuild-std`, `-Zfmt-debug=shallow`, `export_c_symbols = false`, `-landroid -Wl,--icf=all -Wl,-s -Wl,-z,max-page-size=16384`) produces `libvmate_ffi.so` at 9.2 MB (`arm64-v8a`) and 7.4 MB (`armeabi-v7a`) and `core/src/vitapmate/core/VmateFfi.kt` (excluded in `detekt`).
- **Phase 7 — Clean Workspace Renames (Mechanical Commit):** Rename `vtop-ffi`→`vmate-ffi` (`libvmate_ffi.so`, `vmate_ffi.kt`), `vtop-shared`→`vmate-shared`, `vtop-wire`→`vm1`, `vtop-gateway`→`vm1-gateway`, `vtop-core`→`vtop-client`, `vtop-bridge`→`vtop-engine`; update `mise.toml`, `scripts/check-changed.sh`, `.github/workflows/*`, `rust/Dockerfile.*`, `deploy/*`, `backend/convex/lib/{vectors,serverCodes}.test.ts`, `core/`, `detekt`. Gate: full `mise run check`.
  - *Built (2026-12-04):* completed all 6 workspace renames (12-crate workspace, `libvmate_ffi.so`, `VmateFfi.kt`) plus follow-up cleanup switching `vtop-client/src/sync.rs` to `async_lock::RwLock` and enforcing `#![forbid(unsafe_code)]` across `vtop-client`, `vmate-core` and `vmate-domain` (when `not(feature = "ffi")`).
- **Phase 8 — Rewrite `AGENTS.md` & `rust/ARCHITECTURE.md` + Full Emulator Verification:** Rewrite docs from scratch for the new architecture; run full `mise run check` + end-to-end Android emulator verification (demo login, all tabs/pages, refresh, settings, widgets, `vitapmate.SYNC_NOW`, `vitapmate.DUMP`, clean logcat).
  - *Built (2026-12-04):* updated `AGENTS.md` and `rust/ARCHITECTURE.md` to reflect the 12-crate workspace, `vmate-domain`/`vmate-core`/`vmate-ffi` layering, 4 coarse `Host` ports, `ShellView` push, BoltFFI 0.32.1 JNI packaging, `async_lock::RwLock` and `#![forbid(unsafe_code)]` guarantees.
