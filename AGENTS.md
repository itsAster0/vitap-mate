# AGENTS.md

vitapmate is an unofficial Android and iOS app for VIT-AP's VTOP portal. Compose Multiplatform UI built with the Kotlin Toolchain (no Gradle) over a Rust core via BoltFFI 0.32.1 (JNI on Android, C ABI / cinterop via `VmateFfi.xcframework` on iOS).

**Rust is the app; Kotlin is a shell.** Pure VIT-AP academic math and view models live in `rust/vtop-analytics` (shared with `vtop-mcp`); pure app domain models/state machines in `rust/vmate-domain`; OS-neutral runtime orchestration, cache, delta-aware page watches, fetch queue, open-app sweep, sync, settings, consent, OTP auto-fill, teardown, Gmail and docs in `rust/vmate-core`; BoltFFI exports in `rust/vmate-ffi` (`libvmate_ffi.so`, `VmateFfi.xcframework`, `VmateFfi*.kt`). Kotlin draws screens, holds temporary UI state, and implements 4 coarse host ports (`NetPort`, `CookiePort`, `SecretPort`, `SystemPort`) plus platform listeners.

Read `rust/ARCHITECTURE.md` (full 13-crate details, routes, account proof, deploys) and `backend/README.md` (Convex functions) before changing the Rust core or server. `backend/API.md` is the HTTP contract for the extension, MCP clients and the engine.

## Ways to break things

- The connected real phone holds the user's real cache and accounts: never clear its data, uninstall, sign out or roll pages back on it. Use the emulator.
- Deploying prod (Railway, Cloudflare Workers, `convex deploy`) without an explicit OK for that step.
- Renaming/removing a `PageSpec` name, args or cache file (`rust/vtop-proto/tests/spec_contract.txt` only grows at its end) or renaming/removing a field in `rust/vtop-proto/src/types.rs`.
- Sending the VTOP session to our servers without `consent::allowed`.
- Release lanes: pushing a `v*` tag or running `fastlane android upload_internal`, `upload_testing`, `upload_all`, `promote_testing`, `promote_production`, or `widen_rollout` (`status` only reads).
- Printing or committing secrets: `.env*` (except tracked `extension/.env`), `keystore/`, `app/keystore.properties`, `fastlane/key.json`.

Agents never open PRs or issues, push, or deploy unless asked.

## Repo map

```
project.yaml, kotlin  Kotlin Toolchain project and wrapper (./kotlin build, run, test)
app/                  Android app entry point (MainActivity.kt, sync/push/live updates, proguard-rules.pro; jniLibs/ gitignored)
iosApp/               iOS app entry point (iosApp.swift, ViewController.kt, Xcode project)
shell/                Shared KMP composition root (App.kt, Features.kt, Nav.kt, Shell.kt, MoreScreen.kt)
widgets/              Android home-screen widgets (Attendance, Exams, Mess, Timetable)
core/                 vitapmate.core (VmateFfi*.kt gitignored), vitapmate.host (4 host ports, src@android + src@ios),
                      vitapmate.data (AppCore, AppStore, rememberPage, Consent, VtopCookies, SAF I/O),
                      vitapmate.observability (Log, flow(), Inspector, StateDump, StateRegistry)
design/               vitapmate.ui: theme, shared Compose widgets (one per file), PageScaffold, Feature
themes/<name>/        Optional KMP visual themes
features/<name>/      KMP feature modules (depends on //design only; never imports another feature)
rust/                 13-crate workspace (full details in rust/ARCHITECTURE.md):
  phone/shared:       vtop-proto, vtop-analytics, vtop-client, vtop-proof, vmate-shared,
                      convex-client, vmate-domain, vmate-core, vmate-ffi
  server-only:        vmate-server, vtop-mcp, vtop-engine, vtop-verifier
packages/edge-kit/    @vmate/edge-kit: zero-dep Web-Standard TS shared by backend, mail, proxy, extension
backend/              Self-hosted Convex (bun): all server state; phone's one WebSocket
mail/, proxy/         Cloudflare Email Worker (forwards mail) and Proxy Worker (VTOP Proxy route)
deploy/railway/       Railway service Dockerfiles/Caddyfile (caddy, convex); engine & verifier use rust/railpack.*.json
admin/                Admin Web Dashboard (Svelte 5, ui-sdk, bun; see admin/AGENTS.md)
extension/            Chrome & Firefox extension (Svelte, bun; see extension/AGENTS.md)
fastlane/, keystore/  Play Store lanes/changelogs; gitignored release keystore
```

## Where a change goes

| Change | Place |
|---|---|
| New VTOP read page | Follow `.agents/skills/add-vtop-page/SKILL.md`: parser in `vtop-proto/src/parser/`, machine in `pages.rs`, `PageSpec` in `spec.rs` (`spec::each`); analytics/view models in `vtop-analytics/src/` (or app-only in `vmate-domain/src/pages/`); `cached_x`/`fetch_x` in `vmate-core/src/pages/<feature>.rs` (`Core::fetch`/`Core::page`/`read_page`); typed `#[boltffi::export]` forwarders in `vmate-ffi/src/pages.rs`. No changes needed in `vtop-client`/`vtop-engine` for read pages (writes/downloads go in `vtop-client/src/client/`). Then run `mise run rust-android-dev` (plus `mise run rust-ios-dev` on macOS so `./kotlin test`'s iOS simulator suite links the new exports, or `mise run bindings` for compile checks only). |
| Use a page in a screen | `rememberPage<T>(PageId.X)` + `PageScaffold` (`core/src/vitapmate/data/Page.kt`). Add `PageId`/`PageContent` in `vmate-domain/src/policy/page_state.rs` and row in `vmate-core/src/sync/watch.rs`. |
| New screen | `features/<name>/` (`module.yaml` depends on `//design` only; exposes `<name>Feature: Feature`). Register in `project.yaml`, `shell/module.yaml`, and `shell/src/vitapmate/Features.kt` (or `Shell.kt` for non-tab routes). Shared UI → `design/`; shared data → `core/`. |
| Pure math / domain rules | Academic calculations/views → `rust/vtop-analytics/src/` (only depends on `vtop-proto`). App domain rules/state machines → `rust/vmate-domain/src/`. Both enforce 0 I/O, 0 async, 0 `SystemTime` via `clippy.toml`. |
| Runtime, timers, cache, sync | `rust/vmate-core/src/` (OS-neutral, `#![forbid(unsafe_code)]`, 0 FFI, 0 `target_os` cfg). Async work runs on `Runtime` (never `tokio`) using `Clock` (`ManualClock` / `Runtime::simulated` in tests). App state pushes via `ShellHub` → `ShellView` → `AppStore`; non-coalescable events use `AppEvents`. |
| Platform services (I/O only) | One of the 4 `Host` ports (`NetPort`, `CookiePort`, `SecretPort`, `SystemPort`) in `vmate-core/src/host.rs` → `vmate-ffi/src/host.rs` → `core/src@android/vitapmate/host/` & `VtopCookies.kt`, and `core/src@ios/vitapmate/host/`. Zero decisions in Kotlin. |
| VTOP routes | `vmate-core/src/remote/route.rs` (`Direct`, `Proxy`); pure 5-minute skip/fallback policy in `vmate-domain/src/policy/route_plan.rs`. |
| Logging | Kotlin: `core/src/vitapmate/observability/` (`Log`, `flow()`). Rust: `tracing` via `vmate-core/src/obs.rs` and Android `LogSink` / Perfetto `ATrace` in `vmate-ffi/src/android_log.rs`. |
| Server state & shared TS | Convex in `backend/convex/` (live queries take no `flow` arg so reads share subscriptions; list in `backend/README.md`). Shared server Rust → `vmate-server`; shared TS → `packages/edge-kit`. |

### Touch every surface

When changing a page, route, or server contract, check: `Direct` and `Proxy` routes; empty-cache (`cached_x`) and fresh (`fetch_x`) paths; `rust/vtop-mcp/src/tools.rs`; `extension/` (`extension/AGENTS.md`); `"since": <versionCode>` in `backend/guides/updates.json`; demo fixtures in `backend/guides/demo.json`.

## Seams

A change that crosses a seam updates its guard in the same change:

| Seam | Contract | Guard |
|---|---|---|
| Kotlin ↔ Rust | BoltFFI types in `vtop-analytics`/`vmate-domain` (feature `ffi`), typed exports in `vmate-ffi` (`VmateFfi*.kt` via `scripts/gen-kmp-ffi.py`), JNI keep rules in `app/proguard-rules.pro`; never `vtop-proto` types | `mise run rust-android-dev` (+ `mise run rust-ios-dev` on macOS for simulator tests, or `mise run bindings`), `./kotlin build` |
| App ↔ engine / cache / demo | `PageSpec` names & args; `rust/vtop-proto/src/types.rs` (additive `Option`/`#[serde(default)]` only) | `rust/vtop-proto/tests/spec_contract.txt`, parser snapshots, `rust/vmate-core/src/demo/tests.rs` |
| Proxy Worker's trimming ↔ parsers | `proxy/src/trim.ts` trims only listed read pages; `route.rs` lists the same | `rust/vmate-shared/vectors/proxy_trim.json`, `proxy/src/trim.test.ts`, `trimmed_pages_parse_like_the_originals` |
| App/engine ↔ backend formats | `rust/vmate-shared` & `packages/edge-kit` | `rust/vmate-shared/vectors`, `backend/convex/lib/*.test.ts`, `mail/src/parse.test.ts`, `mise run check-edge-kit` |
| Community page | `community:page` shape | `rust/vmate-shared/vectors/community_page.json` (backend and `vmate-domain` tests) |
| Extension / MCP / engine ↔ backend | `backend/API.md` | `cd backend && bunx vitest run` |

## Rules

- **UI:** Keep the same UI and feel unless asked; Material 3 Expressive and theme colours only. Call Rust off the main thread, once per screen state.
- **State ownership:** Server state lives in Convex (watched live). Domain state and calculations live in Rust. Kotlin holds only temporary UI state and platform-only state (`AppStore` and `PageHandle` only mirror Rust pushes and hop to the main thread before touching Compose state).
- **Simplicity & primitives:** Write the fewest lines that do the job; delete dead code. Reuse deep primitives (`PageSpec` + `Core::fetch`, `rememberPage` + `PageScaffold`, `flow()`, `Clock`); introduce a new primitive only at the third real use. Put uniform cases in tables (`spec::each`, `ROWS` in `watch.rs`, `TunableKey`, `Features.kt`, `spec_contract.txt`, `updates.json`, `demo.json`) and test tables with a loop. Keep BoltFFI exports typed and greppable (no macro-hidden generic page calls). Give each concept one owner (time in `vtop-proto/src/dates.rs`). Don't split a function solely for length.
- **Types & safety:** Make invalid states unrepresentable (Rust enums / Kotlin sealed classes, not parallel booleans or string sentinels). Parse untrusted input once at the boundary; keep explicit Wire/Stored types with roundtrip tests (never `#[serde(untagged)]`). Keep multi-step flows pure (`next(state, event) -> (state, Effect)`).
- **Rust style & lints:** Google Rust style guide; new crates use edition 2024. Ten crates forbid `unsafe` unconditionally; `vtop-analytics`/`vmate-domain` forbid it without `ffi`; `vmate-ffi` calls only `vmate-core`'s public API (`lauxlib` rule). Domain/core code reads time from `Clock` (never `SystemTime::now`, except network timeouts/log timestamps). No `let _ =` on fallible calls without a why-comment; prefer `#[expect(lint, reason = "...")]` over `#[allow]`; `// SAFETY:` on every `unsafe`. Comments say why, not what, with no session history; mark deferred limits as `// shortcut: <limit>, <when to upgrade>`.
- **Privacy, flows & consent:** Every user/background action is a `flow()` (id first in every `Core` call; every log carries flow id + `regno`, written to `cache/logs/app.jsonl` and logcat tag `vitapmate`). Never log cookies, passwords, OTPs, CSRF tokens or keys (use redacting newtypes in `vmate-domain/src/foundations/secret.rs`). Every VTOP session send to our servers must go through `consent::allowed` (`CookieKind::Account` or `CookieKind::Handover`, both requiring the student on screen; background flows use `unattended = true` and never send cookies). Background work uses short timeouts (open-app sweep stops at >5s per page) and `TunableKey` in `settings_rows.rs`. Outing writes show results only after VTOP confirms.
- **Agent workflow:** Keep delegated subagents small and single-scope (≤1 crate/feature, explicit file lists) and commit between waves so quota hits don't discard large phases. Use worktree isolation for any concurrent coding threads. When something could be done better, ask and state your default, then proceed.

## Commands

Toolchains come from `mise.toml` (Java, Kotlin Toolchain, bun, Ruby).

```sh
# Fast day-to-day dev loop (defaults)
mise run rust-android-dev    # arm64-only .so (no full LTO / -Zbuild-std) + VmateFfi*.kt
mise run rust-ios-dev        # Apple-silicon simulator VmateFfi.xcframework (no full LTO) + VmateFfi*.kt
mise run bindings            # regenerate VmateFfi*.kt only (no native library compile)
./kotlin build               # or ./kotlin test (includes iosSimulatorArm64 on macOS) / ./kotlin run -d emulator-5554
mise run check-changed       # run only checks for changed files (default before finishing)

# Release / 32-bit / iOS / full CI checks (only when needed)
mise run rust-android        # full arm64 + armv7 with LTO + -Zbuild-std (releases & 32-bit)
mise run rust-ios            # full VmateFfi.xcframework (simulator + iPhone arm64; --device-only for CI/IPA)
mise run check               # full 7-target CI matrix (or check-rust, check-kotlin, check-backend, ...)
mise run distribute          # signed arm64 test APK -> Firebase App Distribution
mise run release             # signed release APK (--both for 32-bit)
mise run release-ios         # unsigned Release iOS IPA (build/vitapmate-release.ipa)
mise run setup               # fresh checkout bootstrap (boltffi_cli, dev libs, local configs)
mise run detekt              # Kotlin lint (excludes **/VmateFfi*.kt)
mise run logs                # also logs-pull, state, ui-dump, trace (uses ANDROID_HOME/ANDROID_SERIAL)
```

- **Default verification:** Run `mise run check-changed` before saying you're done. Reserve full `mise run check` for workspace-wide changes or releases.
- **VCS:** `jj`, colocated with git. Use `jj` for history changes (no mutating `git` commands) and **always pass `--no-pager`** (e.g. `jj --no-pager status`, `jj --no-pager diff`) so non-interactive shells never hang. Conventional Commits (≤72-char subject). Commit only when asked; never push unless asked.
- **Setup & deploys:** `main` is this app (`flutter` bookmark is legacy). `.env.json` → `mise run firebase` → `app/res/values/firebase.xml`. Default server is `DEFAULT_SERVER` in `vmate-core/src/remote/edge.rs` (prod: `vmate.aster0.dev`; point debug builds at local Convex via Settings → Developer → Server). Railway (`caddy`, `convex`, `engine`, `verifier`) and Cloudflare Workers Builds (`mail/`, `proxy/`) auto-deploy on push to `main` via scoped watch paths; Convex functions deploy via `.github/workflows/convex-deploy.yml` or `cd backend && bunx convex deploy`. Deploy only when asked. For Play Store releases, read `.agents/skills/release/SKILL.md`.

## Testing

Test on the emulator (`test-on-emulator` skill), not only with a build. Logic tests live in Rust (`vtop-proto/tests`, `vtop-analytics`, `vmate-domain` incl. `arch_tests.rs`, `vmate-core` incl. `sync/tests/`, `store/corruption_tests.rs`, and `vopr_tests.rs` reproducible via `VOPR_SEED=<u64>`, `vtop-client`, `vtop-proof`, `vtop-verifier`, `convex-client`, `vmate-server`); TS tests in `packages/edge-kit/test/`, `backend/convex/*.test.ts`; KMP shell tests in `core/test*/`, `design/test*/`, `features/*/test*/`. On macOS, `./kotlin test` also compiles and runs `iosSimulatorArm64` tests (both common `test/` and iOS-specific `test@ios/` suites), which statically link `rust/apple/VmateFfi.xcframework` — rebuild it with `mise run rust-ios-dev` whenever Rust FFI exports change.

- Extend existing tests first and test at the lowest layer that reproduces the bug.
- Regenerate parser snapshots with `UPDATE_SNAPSHOTS=1 cargo test -p vtop-proto --test parsers`; never hand-edit.
- No sleeps or wall-clock reads in tests (inject time). Never assume a failure is pre-existing: check on the parent change first.
- Demo account: `DEMO2026` / `vitapmate-demo` (`vmate-core/src/demo.rs`, reads `/guides/demo.json`; writes/downloads/webview/forwarding return unavailable).
- Debug broadcasts: `adb shell am broadcast -p com.vitap_pal.app -a vitapmate.DUMP` (`mise run state`) and `-a vitapmate.SYNC_NOW` (`--ez simulate true` rolls pages back on emulator only).
