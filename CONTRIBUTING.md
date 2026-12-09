# Contributing to vitapmate

Thanks for taking the time to contribute. Bug reports, VTOP parser fixes, new features, tests and documentation improvements are all welcome.

If you've found a security issue, please report it privately following [SECURITY.md](SECURITY.md) instead of opening a public issue or PR.

For a deeper map of the codebase and its invariants, see [AGENTS.md](AGENTS.md), [rust/ARCHITECTURE.md](rust/ARCHITECTURE.md), [backend/README.md](backend/README.md) and [backend/API.md](backend/API.md).

## Development setup

### What you need

- [mise](https://mise.jdx.dev) — installs Java, the Kotlin Toolchain (`./kotlin`), Bun and Ruby at the pinned versions in [mise.toml](mise.toml)
- Rust via `rustup` — automatically installs the pinned nightly toolchain and `rust-src` listed in [rust/rust-toolchain.toml](rust/rust-toolchain.toml)
- Android SDK and NDK (CI uses NDK `r28c`)
- Optional for local linting: `detekt` (`brew install detekt`) and `cargo-deny` (`brew install cargo-deny`)

### Bootstrap a fresh checkout

```bash
mise install
mise run setup
./kotlin build
./kotlin test
```

`mise run setup` installs `boltffi_cli` (`0.32.1`, locked) if you don't have it yet, builds the `arm64-v8a` Rust library (`app/jniLibs/`) and generates the gitignored Kotlin bindings (`VmateFfi*.kt` in `core/src`, `core/src@android` and `core/src@ios`). You don't need Firebase secrets (`.env.json`) or a release keystore to build, test or run debug builds.

To launch the app on an emulator or connected phone:

```bash
./kotlin run -d emulator-5554
```

### Rebuilding Rust bindings

Whenever you change `rust/vtop-analytics`, `rust/vmate-domain`, `rust/vmate-core` or `rust/vmate-ffi`:

- `mise run rust-android-dev` — fast `arm64-v8a`-only build (skips full LTO and `-Zbuild-std`), great for day-to-day emulator/phone iteration.
- `mise run rust-android` — full release build for both `arm64-v8a` and `armeabi-v7a` with LTO and `-Zbuild-std`. Run this before testing on 32-bit Android.
- `mise run bindings` — regenerates `VmateFfi*.kt` without compiling Android `.so` binaries (useful if you only need Kotlin compilation/tests to pass).

### Testing without a VTOP account

You don't need a real VIT-AP student login to work on most screens:

- Sign in with username `DEMO2026` and password `vitapmate-demo`. The demo account skips VTOP and loads sample pages from `backend/guides/demo.json`.
- For debugging on a device or emulator:
  - `mise run logs` — streams filtered logcat (`vitapmate`, both Kotlin and Rust)
  - `mise run logs-pull` — prints the JSON-lines log file (`cache/logs/app.jsonl`)
  - `mise run state` — dumps the running debug app's route, settings, pages and recent flows
  - `mise run ui-dump` — dumps the on-screen UI hierarchy with test tags
  - Tap the version number 7 times in **More → About** to unlock **Settings → Advanced → Developer** (Inspector, flow log, tunables, custom server URL, simulate VTOP changes).

Never clear data, uninstall or run destructive experiments on a personal phone that holds real cached VTOP data—use an emulator.

## Where code goes

The core rule of this repo is simple: **Rust is the app; Kotlin is the shell.** Domain logic, state machines, caching, timers, retries, persistence formats and academic calculations live in Rust. Kotlin draws Compose screens, keeps temporary UI state (scroll position, typed text, open sheets) and implements 4 coarse Android host ports (`NetPort`, `CookiePort`, `SecretPort`, `SystemPort`).

| Layer | Path | What belongs there |
|---|---|---|
| Feature screens | `features/<name>/` | One module per screen; depends only on `design`. Features never import each other. |
| Shared UI | `design/` | Shared Compose components, Material 3 Expressive theme, `PageScaffold`, `Feature`. |
| Widgets | `widgets/` | Jetpack Glance home-screen and lock-screen widgets. |
| Core shell & host ports | `core/` | Generated `VmateFfi*.kt`, Android and iOS host ports (`vitapmate.host`), thin `AppStore`/`rememberPage` mirrors, observability. |
| Composition root | `app/` | Navigation, feature registry (`Features.kt`), background sync, Live Updates, DND, calendar sync, AppFunctions. |
| VTOP parsers & specs | `rust/vtop-proto/` | Sans-I/O HTML parsers, page state machines, `PageSpec` (`src/spec.rs`), frozen cache/wire types (`src/types.rs`), canonical IST dates. |
| Academic calculations | `rust/vtop-analytics/` | Pure VIT-AP calculations and view models (75% attendance buffers, merged timetable, GPA/CGPA planner, marks weights, Wrapped, diffs), shared by the phone and `vtop-mcp`. |
| App domain rules | `rust/vmate-domain/` | Pure app domain models and state machines (0 I/O, 0 async, 0 wall-clock reads). |
| App runtime | `rust/vmate-core/` | OS-neutral runtime (`Core`), cache, delta-aware `PageWatch`, fetch queue, open-app sweep, routes, consent, OTP auto-fill, Burn-After-Proving client, teardown. |
| BoltFFI bridge | `rust/vmate-ffi/` | Thin typed exports (`VmateFfi.kt`), calling only `vmate-core`'s public API. |
| Server & Workers | `backend/`, `mail/`, `proxy/`, `packages/edge-kit/`, `rust/vtop-engine/`, `rust/vtop-verifier/`, `rust/vtop-mcp/` | Self-hosted Convex state/HTTP API, Cloudflare Email & Proxy Workers, shared TS helpers, engine/MCP server and `<1 ms` proof verifier. |
| Browser extension | `extension/` | Chrome & Firefox Svelte extension. |

### Adding or updating a VTOP page

1. Add or update the parser in `rust/vtop-proto/src/parser/`, its machine in `rust/vtop-proto/src/pages.rs` and its `PageSpec` in `rust/vtop-proto/src/spec.rs` (listed in `spec::each`). `VtopClient::fetch` runs every read spec automatically, so read pages need nothing in `vtop-client` or `vtop-engine`.
2. Add pure calculations or view records in `rust/vtop-analytics/src/` (or app-only models in `rust/vmate-domain/src/pages/`). Never expose `vtop-proto` types directly over BoltFFI.
3. Add `cached_x` / `fetch_x` in `rust/vmate-core/src/pages/`, wire its `PageId`/`PageContent` row in `rust/vmate-domain/src/policy/page_state.rs` and `rust/vmate-core/src/sync/watch.rs`, and add typed BoltFFI exports in `rust/vmate-ffi/src/pages.rs`.
4. Run `mise run rust-android-dev` (or `mise run rust-android`), draw the screen with `rememberPage` + `PageScaffold`, and check whether `rust/vtop-mcp/src/tools.rs`, `backend/guides/demo.json` or `backend/guides/updates.json` should also know about it.

## Working on the backend, Workers or extension

All TypeScript packages use Bun (installed via `mise`):

```bash
# Shared helpers
mise run check-edge-kit

# Convex backend
cd backend && bun install && bun run check && bun run test

# Cloudflare mail & proxy Workers
mise run check-workers

# Browser extension (Chrome: dist/, Firefox: dist-firefox/)
cd extension && bun install && bun run check && bun run test && bun run build
```

To test app changes against a local Convex server, unlock Developer options and point **Settings → Advanced → Developer → Server** at your local instance.

## Important rules & guardrails

Several invariants are enforced by Clippy, architecture tests and CI—knowing them up front saves round-trips:

- **Keep cache & wire types backwards-compatible.** `rust/vtop-proto/tests/spec_contract.txt` is append-only (never rename or remove a spec name, arg or cache file). In `rust/vtop-proto/src/types.rs`, never rename or remove a field; make new fields `Option` or `#[serde(default)]`.
- **Keep `unsafe` and panics out.** Ten Rust crates enforce `#![forbid(unsafe_code)]`, and `vtop-analytics` / `vmate-domain` enforce it without the `ffi` feature. All phone-shipping crates deny `unwrap_used`, `expect_used`, `indexing_slicing`, `string_slice` and `panic` in non-test code.
- **No wall-clock reads in domain/core logic.** Read time from `Runtime`'s `Clock` so deterministic tests (`ManualClock`, `vopr`) stay deterministic (`clippy.toml` forbids `SystemTime::now` in `vtop-proto`, `vtop-analytics`, `vmate-domain` and `vmate-core`).
- **Never bypass cookie consent.** Any code that sends a VTOP session or password off the phone must go through `consent::allowed` / `consent::allowed_handover` (enforced by `disallowed-methods` in `rust/vmate-core/clippy.toml`).
- **Never log secrets.** No cookies, passwords, OTPs, CSRF tokens, JWTs or keys in logs. Wrap secrets in `SecretString` (`rust/vmate-domain/src/foundations/secret.rs`).
- **Keep the look consistent.** Use Material 3 Expressive components and theme colours from `design/`. Don't redesign screens in a bug-fix or logic PR.
- **Keep diffs focused.** Prefer deleting dead code over adding pass-through layers, and test at the lowest layer that reproduces the bug (parser or domain test before core test).

## Checks & testing

Before opening a PR, run the checks for what you changed:

```bash
mise run check-changed   # detects changed files and runs only relevant checks
mise run check           # full CI suite across Rust, Kotlin, edge-kit, backend, Workers, deploy, extension
```

Useful targeted commands:

- **Rust**: `mise run check-rust` (runs `cargo fmt --check`, `--no-default-features` isolation checks, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo deny check`).
- **Parser snapshots**: never edit `rust/vtop-proto/tests/fixtures/*.expected.json` by hand—regenerate them with:
  ```bash
  cd rust && UPDATE_SNAPSHOTS=1 cargo test -p vtop-proto --test parsers
  ```
- **Parser fuzzing**: `mise run fuzz` runs `cargo-fuzz` over all VTOP parsers for 60 seconds (no input may panic).
- **Deterministic simulation**: `rust/vmate-core/src/vopr_tests.rs` runs seeded simulation tests (`VOPR_SEED=<u64>` reproduces any failure).
- **Kotlin**: `mise run check-kotlin` (`./kotlin test` + `mise run detekt`).

## Reporting bugs

Use the [bug report template](.github/ISSUE_TEMPLATE/bug.yml) and include:

1. App version (from **More → About**), device model and Android version.
2. Connection route (**Settings → Advanced → How the app reaches VTOP**).
3. Clear steps to reproduce what you expected vs what happened.
4. Logs exported right after the issue occurs (**Settings → Advanced → Developer → Share logs**). Logs automatically redact passwords, cookies and OTPs, though you should still remove personal details like your registration number from the issue text itself.

## Pull requests

- Keep one logical change per PR with a small, reviewable diff.
- Use [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `refactor:`, `perf:`, `docs:`, `test:`, `chore:`) with a subject line under 72 characters.
- Test app changes on an emulator or phone, not only with a build—check both with a cached page and with no cache, and check both **Direct** and **Data saver** routes if your change touches networking or VTOP fetching.
- Fill out the PR checklist so reviewers can see what you ran and how you verified it.
