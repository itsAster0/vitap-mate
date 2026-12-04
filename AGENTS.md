# AGENTS.md

vitapmate is an unofficial Android app for VIT-AP's VTOP portal. It shows the
timetable, attendance, marks, grades, exams, outings, course pages and more, and
caches them on the phone. The UI is Compose Multiplatform, built with the Kotlin
Toolchain (no Gradle), over a Rust core through BoltFFI (JNI, no JNA). It runs
on Android only.

**Rust is the app; Kotlin is a shell.** Pure domain models, calculations and
state machines live in `rust/vmate-domain`; OS-neutral runtime orchestration,
cache, page state, fetch queue, open-app sweep, sync, settings, consent, OTP
auto-fill, teardown, Gmail and docs live in `rust/vmate-core`; `rust/vmate-ffi`
exposes them over BoltFFI (`libvmate_ffi.so`, `VmateFfi.kt`, Swift-ready).
Kotlin draws screens, holds temporary UI state, and supplies 4 coarse host ports
(`NetPort`, `CookiePort`, `SecretPort`, `SystemPort`) plus platform listeners.

Read `rust/ARCHITECTURE.md` (the crates, the routes from the phone, UDP mode,
deploys) and `backend/README.md` (the Convex functions) before you change the
Rust core or the server. `backend/API.md` is the HTTP contract the extension,
MCP clients and the engine use.

## Ways to break things

- The connected real phone holds the user's own cache and accounts: never
  clear its data, uninstall, sign out or roll pages back on it. Use the emulator.
- Deploying prod (`bun run deploy`, hawk, the Workers) without an explicit OK
  for that step.
- Renaming a spec's name, args or file (`rust/vtop-proto/tests/spec_contract.txt`
  only grows at its end).
- Sending the VTOP session to our servers without `consent::allowed`.
- Release lanes: pushing a `v*` tag, `fastlane android upload_internal`,
  `upload_testing`, `upload_all`, `promote_testing`, `promote_production` or `widen_rollout` upload to Play
  (`status` only reads).

Agents never open PRs or issues, push, or deploy unless asked.

## Repo map

```
project.yaml          Kotlin Toolchain project: one module per layer and feature
kotlin kotlin.bat     toolchain wrapper (./kotlin build, run, test)
app/                  shell: feature registry (Features.kt), nav, More, Settings, Connection,
                      Account, Connected apps, About, Developer, Inspector, MainActivity;
                      res/, jniLibs/ (built, gitignored)
core/                 vitapmate.core: generated BoltFFI bindings (VmateFfi.kt, do not edit)
                      vitapmate.host: Android implementations of the 4 host ports
                      (AndroidNetPort, AndroidHttp, AndroidHttpEngine, AndroidUdp,
                      AndroidSecretPort, AndroidSystemPort)
                      vitapmate.data: mirrors and I/O helpers: AppCore, AppStore
                      (Rust's ShellView push), AppEventsBridge, rememberPage (over
                      Rust's page watch), VtopCookies (CookiePort), Downloads and Docs
                      (file I/O only)
                      vitapmate.observability: Log, flow(), activity history, state dump
design/               vitapmate.ui: theme, shared components, PageScaffold, Feature type
features/<name>/      one feature per module (module.yaml + src/vitapmate/features/<name>/)
rust/                 12-crate Cargo workspace
  vtop-proto/         sans-I/O parsers, types, VITAP_INTERMEDIATE_CA_PEM (sectigo_dv_r36.pem)
                      and HTTP shapes as page machines
  vtop-client/        VTOP client that runs vtop-proto's machines over a Transport
                      (#![forbid(unsafe_code)], async_lock::RwLock, optional reqwest feature)
  vmate-shared/       formats the app, engine and backend share (device_sig, mail_seal,
                      tokens, page_dictionary) and golden vectors
  vtop-tlsn/          TLSNotary account proof of /vtop/content (prover in app, verifier in vtop-verifier)
  vm1/                Noise IK + Reed-Solomon UDP transport for slow, lossy links (0 VTOP logic)
  vm1-gateway/        UDP-to-HTTPS relay on the Linode fedora-in-maa
  vtop-engine/        the engine binary: sign-in, CAPTCHA, fetch and parse; on hawk (deploy/hawk)
  vtop-verifier/      stateless TLSNotary verifier binary
  vtop-mcp/           MCP tools the engine serves behind the backend's /mcp
  vmate-domain/       pure app domain (0 I/O, 0 async, 0 SystemTime, clippy.toml-enforced,
                      #![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))]): redacting
                      secret newtypes (foundations/secret.rs), page models, calculators,
                      wrapped, policy, settings, docs, session_phase, otp_autofill, consent,
                      contract; optional ffi feature for BoltFFI
  vmate-core/         OS-neutral app runtime and orchestration (0 FFI, 0 target_os cfg,
                      #![forbid(unsafe_code)]): Core, cache, session, routes (remote/route.rs),
                      UDP (remote/udp.rs), server account (remote/server.rs), Convex wire codec
                      (convex/wire.rs), ShellHub (shell.rs), PageWatch (page_watch.rs), WsHub
                      (host.rs), otp_autofill.rs, teardown.rs, schedule/, obs.rs, optional
                      proof and udp features
  vmate-ffi/          thin BoltFFI 0.32.1 staticlib (libvmate_ffi.so, VmateFfi.kt,
                      rust/boltffi.toml + rust/boltffi.dev.toml), calling only vmate-core's
                      public API (lauxlib rule), async catch_unwind wrappers, Android LogSink /
                      Perfetto ATrace (android_log.rs)
backend/              self-hosted Convex (TypeScript, bun): all server state; the phone's one socket
mail/                 Cloudflare Email Worker: hands forwarded mail to the backend, keeps nothing
proxy/                Cloudflare Worker vmate-proxy: VTOP behind a compressing proxy (the Proxy route)
deploy/               alchemy.run.ts: hawk's compose (hawk/), Workers, then Convex
extension/            Chrome and Firefox extension (Svelte, bun)
fastlane/             Play Store lanes and release notes
keystore/             release keystore (gitignored; never read or print it)
```

## Where a change goes

| Change | Place |
|---|---|
| New VTOP page | Parser in `rust/vtop-proto/src/parser/`, its machine in `rust/vtop-proto/src/pages.rs`, and a `PageSpec` (name, args, cache file, machine) in `rust/vtop-proto/src/spec.rs`, listed in `spec::each`. `vtop-client` runs it with `VtopClient::fetch(&spec, &query)` and `vtop-engine` serves everything in `spec::each`, so a read page needs nothing in `vtop-client` or `vtop-engine` (writes and downloads keep a method in `rust/vtop-client/src/client/`). Pure view records and calculations go in `rust/vmate-domain/src/pages/` (`#[cfg_attr(feature = "ffi", boltffi::data)]`); `cached_x` and `fetch_x` go in `rust/vmate-core/src/pages/<feature>.rs` (`fetch_x` calls `Core::fetch(&spec::X, ...)` to cache under the picked semester, `Core::page` for uncached, `cached_x` reads with `read_page`); typed `#[boltffi::export]` forwarders on `Core` (flow id first) go in `rust/vmate-ffi/src/lib.rs`. Both go by the chosen route, so the server routes fetch it too. Never rename a spec's name, args or file: old apps and the deployed engine use them. Then run `mise run rust-android`. |
| Use a VTOP page in a feature | `rememberPage(PageId.X, { c, f -> c.cachedX(f) })` in the screen, drawn with `PageScaffold` (see `core/src/vitapmate/data/Page.kt`). Rust's page watch decides when to fetch; a new page adds its `PageId` variant in `rust/vmate-domain/src/policy/page_state.rs` and its fetch and cached time row in `rust/vmate-core/src/page_watch.rs`. |
| New screen | `features/<name>/` with a `module.yaml` that depends on `//design` only, and `src/vitapmate/features/<name>/` exposing `val <name>Feature: Feature`. Add one line each to `project.yaml`, `app/module.yaml` (`- //features/<name>` under `dependencies`) and `app/src/vitapmate/Features.kt`. A feature never imports another; code two features share moves to `design` (UI) or `core` (data). |
| Shared widget | `design/src/vitapmate/ui/`, one widget per file. |
| Shell, nav, Settings, Developer, Inspector UI | `app/src/vitapmate/`. |
| Pure rules, view models, state machines, calculations | `rust/vmate-domain/src/` (0 I/O, 0 async, 0 `SystemTime`, enforced by `rust/vmate-domain/clippy.toml`). |
| Runtime orchestration, timers, background work, storage, settings | `rust/vmate-core/src/` (OS-neutral, `#![forbid(unsafe_code)]`). Work that outlives its caller runs on `Runtime` (`smol`; never `tokio`), with time from its `Clock` so tests use `ManualClock`. App-wide state reaches Kotlin as one `ShellView` push (`ShellHub` → `Core::watch_shell` → `AppStore`, plus synchronous `shellBoot(settings)`); non-coalescable events (`on_background_problem`, handover statuses) use `AppEvents`. |
| A platform service (HTTP, sockets, Keystore, files, URLs, jobs, notifications) | One of the 4 coarse `Host` ports (`NetPort`, `CookiePort`, `SecretPort`, `SystemPort` in `rust/vmate-core/src/host.rs`, bridged through `rust/vmate-ffi/src/host.rs`), implemented in `core/src/vitapmate/host/` and `core/src/vitapmate/data/VtopCookies.kt`. Keep it I/O only: no decisions in the Kotlin side. |
| How the app reaches VTOP | `rust/vmate-core/src/remote/route.rs` (Direct, Proxy, Server, Udp); the policy (which route to try, the 5-minute skip after a failure, a server fetch's steps) is pure, in `rust/vmate-domain/src/policy/route_plan.rs`. |
| Logging | Kotlin: `core/src/vitapmate/observability/` (`Log`, `flow()`). Rust: `tracing`, with the OS-neutral pipeline in `rust/vmate-core/src/obs.rs` and Android `LogSink` / Perfetto `ATrace` in `rust/vmate-ffi/src/android_log.rs`. |
| Server-side state | Convex in `backend/convex/`, never the engine or the gateway. A read the app shows is a query it can watch live (`LiveTopic`); queries take no `flow` argument, so the same read shares the watch's subscription. List new functions in `backend/README.md`. |

### Touch every surface

A page or route change reaches more than one place. Check each:

- The four routes: Direct, Proxy, Server and Udp (`rust/vmate-core/src/remote/route.rs`).
- Cached and fresh data: `cached_x` with no cache yet, and `fetch_x` over it.
- The vtop-mcp tools (`rust/vtop-mcp/src/tools.rs`) for a read page.
- The extension, when a session or server route changes (`extension/AGENTS.md`).
- `"since": <versionCode>` in `backend/guides/updates.json` for a new feature.
- The demo data in `backend/guides/demo.json`, so the demo account shows it.

### Glossary

- flow: one user action or background run (`flow()`); its id goes first in every `Core` call.
- route: how the phone reaches VTOP: Direct, Proxy (the same requests through the
  `proxy/` Worker, whose URL Convex gives out as `proxy:info`), Server (the engine
  fetches) or Udp (Server over vm1).
- spec: a `PageSpec` in `rust/vtop-proto/src/spec.rs`: name, args, cache file, machine.
- page: one VTOP page, fetched by its spec and cached on the phone per semester.
- backend: the self-hosted Convex the phone talks to over one WebSocket (`backend/`);
  the app and the mail Worker use vmate.aster0.dev (prod; there is no test
  deployment, so point a debug build at a local Convex from Settings → Developer → Server).
- engine: `rust/vtop-engine`, on hawk: signs in and fetches for the server routes.
- gateway: `rust/vm1-gateway`, the UDP end of vm1 on the Linode.
- vm1: Noise IK over UDP for slow, lossy links (`rust/vm1`).
- consent kinds: `CookieKind::Route` (a server route fetching), `Account` (the server
  checking who the student is) and `Handover` (a connected app asking for a session).

## Seams

Each seam joins parts that change on their own schedules. A change that
crosses a seam updates its guard in the same change.

| Seam | Contract | Guard |
|---|---|---|
| Kotlin ↔ Rust | BoltFFI records and enums in `rust/vmate-domain` (feature `ffi`) and typed `Core` exports in `rust/vmate-ffi`, never `vtop-proto` types | `mise run rust-android`, `./kotlin build` |
| App ↔ engine, the phone's cache, demo data | `PageSpec` names and args, and the page types in `rust/vtop-proto/src/types.rs` | `rust/vtop-proto/tests/spec_contract.txt`, parser snapshots, `rust/vmate-core/src/demo/tests.rs` |
| App, engine ↔ backend formats | `rust/vmate-shared` (`device_sig`, `mail_seal`, `tokens`) | `rust/vmate-shared/vectors`, `backend/convex/lib/vectors.test.ts` |
| Extension, MCP clients, engine ↔ backend | `backend/API.md` | `cd backend && bunx vitest run` |

## Rules

- Keep the same UI and feel. Change visuals only when asked. Use Material 3
  Expressive and theme colours only.
- Reuse and move working code, in small diffs. Rust may be refactored for
  better traces, logs and errors.
- Write the fewest lines that do the job: no pass-through layers that add
  nothing (Wire/Stored types and a flow's local driver are fine), and stubs
  for parts not built yet. Before you add code, check in this order: does it
  need to exist, does a primitive below already do it, then the standard
  library, then a dependency the project already has.
- Delete beats add. Remove dead code when you find it. A plan step that
  deletes a file is done only when the file is gone.
- Build on a few deep primitives. A primitive is deep when a small interface
  hides a lot of work, as `Core::fetch(&spec)` hides the routes, the queue,
  the cache and consent. The primitives are `PageSpec` with `Core::fetch`,
  `rememberPage` with `PageScaffold`, `flow()`, and the runtime's `Clock`.
- A module hides more than it exposes. Don't write a one-method forwarder.
  Don't add a flag for one caller. Add a spec field or a small separate
  function instead.
- Make a new primitive at the third real use, not before.
- When cases share one shape, put them in a table and write one loop over it,
  so a new case is a new row, not a new branch. The repo's tables are
  `spec::each`, `ROWS` in `rust/vmate-core/src/page_watch.rs`, `TunableKey`,
  `app/src/vitapmate/Features.kt`, `spec_contract.txt`,
  `backend/guides/updates.json` and `backend/guides/demo.json`. Keep a rule's
  numbers (the 75% line, grade points, mark weights) in one Rust table and send
  them to Kotlin in records. Test a table with one loop over it, not a test
  per row. Screens and flows differ in shape, so they stay code. Don't hide
  BoltFFI exports behind a macro or a generic call that returns any page:
  Kotlin needs the typed functions, and `rg` needs to find them.
- Give each concept one owner: one time module, and one page format per
  boundary.
- Don't split a function only because it is long.
- The page types in `rust/vtop-proto/src/types.rs` are also a disk and wire
  format. The phone's cache, the engine's answers to older apps, and
  `backend/guides/demo.json` all use them. Make a new field an `Option` or
  give it `#[serde(default)]`. Never rename or remove a field.
- Never expose a `vtop-proto` type over BoltFFI. Map it to a record in
  `rust/vmate-domain`, as the `From` impls in `rust/vmate-domain/src/pages/` do.
- Domain logic reads the time from the runtime's `Clock`. Don't call
  `SystemTime::now` there (`rust/vmate-domain/clippy.toml` forbids it). Network
  timeouts and log timestamps may call it.
- When something could be done better, ask and say what you will do by
  default, then carry on.
- Call Rust off the main thread, once per screen state.
- Every user action or background run is a `flow()`. Its id is the first
  argument of every `Core` call, so Rust's log lines carry it too, and every
  line carries `regno`. Kotlin logs go through Rust into one file
  (`cache/logs/app.jsonl`) and logcat (tag `vitapmate`). Logs stay on the phone
  until the user shares them from Developer. Never log cookies, passwords,
  OTPs, CSRF tokens or keys (use the redacting newtypes in
  `rust/vmate-domain/src/foundations/secret.rs`).
- Background work uses short timeouts (the open-app sweep stops at a page that
  takes over 5 s), never blocks or interrupts the user, and is tunable in
  Settings → Developer (`TunableKey` in
  `rust/vmate-domain/src/policy/settings_rows.rs`).
- VTOP writes (outing apply and cancel) show a result only after VTOP confirms
  it.
- A send of the VTOP session to our servers goes through `consent::allowed`
  (`rust/vmate-core/src/remote/consent.rs`, enforced by `disallowed-methods` in
  `rust/vmate-core/clippy.toml`); background flows are
  `flow(name, unattended = true)` and send it only over the chosen route
  with its "Don't ask again" ticked (else they fetch Direct).
- Rust follows the Google Rust style guide. New crates use edition 2024.
  `vtop-client`, `vmate-core` and `vmate-domain` (without `ffi`) enforce
  `#![forbid(unsafe_code)]`; `vmate-ffi` follows the `lauxlib` rule (calling
  only `vmate-core`'s public API).
- No `let _ =` on a fallible call without a comment saying why the error
  doesn't matter. `#[expect(lint, reason = "...")]` over `#[allow]`. A
  `// SAFETY:` comment on every `unsafe` block.
- Comments say why, not what, and carry no session history ("now", "changed to").
- Mark a known limit in the code as `// shortcut: <the limit>, <when to
  upgrade>`, so deferred work stays searchable.
- State has one owner. Server state lives in Convex and is watched live.
  Domain state (session, identity, pages, forwarding, consent, routes) and
  every calculation on it (attendance, grades, plans) live in Rust and cross
  BoltFFI as enums and records. Kotlin keeps only temporary UI state (input
  being typed, a picked day, an open sheet, scroll) and Android-only state
  (permissions, Keystore, the password manager). A Kotlin screen never copies
  or recomputes domain state. New rules, timers, retries, queues, persistence
  formats and calculations go in Rust, even when a Kotlin version would be
  shorter. Kotlin's state holders
  (`AppStore`, which `Settings`, `Activity` and `SemesterChoice` read, and
  `PageHandle`) only mirror what Rust pushes and send changes back; they decide
  nothing. Docs, Gmail and forwarding are still read by Kotlin.
- Rust calls Kotlin listeners (`ShellListener`, `AppEvents`, `PageListener`, ...)
  on its own threads: hop to the main thread before touching Compose state
  (`AppEventsBridge` and `AppStore` both hop to main). A listener that throws
  is caught and logged in Rust; it never stops a Rust task.
- Make invalid states unrepresentable: model mutually exclusive phases as Rust
  enums with data (Kotlin sealed classes through BoltFFI) and Kotlin sealed
  interfaces, not parallel booleans, nullable pairs, empty-string sentinels or
  string-matched codes. Parse untrusted input (VTOP HTML, server JSON, disk
  files, user input) once at the boundary into domain types; keep wire and
  disk formats compatible with explicit Wire/Stored types and roundtrip tests,
  never `#[serde(untagged)]`. Multi-step flows keep transitions pure
  (`next(state, event)` returning the next state and a small closed Effect
  type) with a thin local driver, not a shared framework.

## Setup

The repo is `github.com/itsAster0/vitap-mate`. The `main` branch is this app.
The local `flutter` bookmark keeps the old Flutter app for reference; its server
(`vmate-api.aster0.dev`) still runs for old installs.

`.env.json` is gitignored and holds the Firebase app values (keys listed in
`.env.example.json`). `mise run firebase` turns it into
`app/res/values/firebase.xml`, which the app reads at start. CI writes
`.env.json` from the `ENV_JSON` secret. The server URL is `DEFAULT_SERVER` in
`rust/vmate-core/src/remote/edge.rs`. A phone proves the account once (TLSNotary),
then holds a short JWT and a refresh token signed by its own device key, so the
app ships no server secret.

## Commands

mise installs the toolchains in `mise.toml`: Java, the Kotlin Toolchain and
bun. The backend, the Workers, the deploy and the extension use bun.

```sh
mise run rust-android        # after changing vmate-domain/vmate-core/vmate-ffi: boltffi pack android (arm64 + armv7) -> app/jniLibs & VmateFfi.kt
mise run rust-android-dev    # the same, arm64 only and without full LTO / -Zbuild-std (boltffi.dev.toml), for quick runs
./kotlin build
./kotlin test                # every module's tests (core, design, features)
./kotlin run -d emulator-5554
mise run release             # signed 64-bit APK at build/vitapmate-release.apk (--both: also -32bit.apk)
mise run logs                # also logs-pull, state, ui-dump and trace for the running app over adb
mise run detekt              # Kotlin lint (brew install detekt; excludes **/VmateFfi.kt); CI runs the same
mise run notes [since]       # draft the release notes from the commits since the last release

cd rust && cargo fmt && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cd backend && bunx tsc -p . --noEmit && bunx vitest run
cd backend && bunx convex deploy -y && bun run smoke   # prod: needs an OK
cd extension && bun run test && bun run build
mise run check               # all of what CI runs; or check-rust, check-kotlin, check-backend, check-workers, check-deploy, check-ext
```

Run `mise run check` (or the part you touched) before saying you're done.
`ANDROID_HOME` and `ANDROID_SERIAL` pick the SDK and the device for the adb tasks.

Deploy only when asked, and only from a laptop: CI builds the app and the
extension but deploys nothing. `bun run deploy` in `deploy/` deploys, from
`alchemy.run.ts`: hawk's one compose, `deploy/hawk/compose.yaml` (Convex, the engine, the
proof verifier and the UDP gateway, in `/opt/vmate`; their images are built on nest and
pushed to GHCR), the verifier's standby on nest (hawk's Caddy falls back to it for
`/proof`), and the mail and proxy Workers; then the Convex functions
(`bunx convex deploy` in `backend/`). The v3 secrets come from the Convex
deployment's env, the rest from `deploy/.env` (`.env.example` lists them). The images need `GHCR_TOKEN`
(a GitHub token with `write:packages`); hawk logs in with it only for the pull. Caddy and DNS are in the infra repo. The README lists the CI workflows.

Never print or commit `.env*` files (`extension/.env` is the one tracked
exception, and it holds only the server URL), `keystore/`,
`app/keystore.properties`, `fastlane/key.json` or other secrets.

## Release

Google Play has the app as `com.vitap_pal.app`, the Flutter app's id, and takes
the AAB. To release:

1. Raise `versionCode` and `versionName` in `app/module.yaml`. Codes follow
   `M mmm p bb` from 3000000 (3.0.0 is 3000000, 3.0.4 is 3000410, 3.1.0 is 3001000); Play refuses a code it has seen.
2. Write `fastlane/metadata/android/en-GB/changelogs/<versionCode>.txt` (at most
   500 characters) and add the version with its `code` to `releases` (newest
   first) in `backend/guides/updates.json`; give features it adds
   `"since": <versionCode>`, so older apps leave them out. Then `bun
   dev/gen-guides.ts` and `bunx convex deploy` in `backend/`.
3. Push the tag `v<versionName>`. `android-release.yml` builds the signed AAB
   (64-bit and 32-bit) and uploads it to the internal track.
4. Promote in the Play Console, or with `bundle exec fastlane android
   promote_testing` (friends, alpha, beta). Production is its own lane:
   `promote_production` sends the beta build to production as a staged rollout
   (`rollout:0.2` by default) and `widen_rollout rollout:0.5` (or `1`) widens it.
   `status` shows the release on each track.

How hard the app asks to update is the release's in-app update priority, set
per versionCode in `UPDATE_PRIORITIES` in `fastlane/Fastfile` (add a line in the
release commit), `DEFAULT_UPDATE_PRIORITY` (2) when not listed: 0–1 nothing, 2 a pill above the nav bar, 3 Play's flexible
dialog on start, 4 Play's full-screen update (can be closed), 5 the app's own
blocking screen (`app/src/vitapmate/PlayUpdate.kt`). Promotions reuse it.

From a laptop, with the keystore and `keystore/play-service-account.json` in
place: `bundle install`, then `bundle exec fastlane android upload_internal`
(or `upload_testing`: upload to internal, then promote to friends, alpha and beta;
`upload_all`: the same, then production as a staged rollout).

## Version control

jj, colocated with git. Use `jj` for anything that changes history and no
mutating `git` commands. Commit only when asked and never push unless asked.
Use Conventional Commits with a subject under 72 characters.

## Testing

Test on the emulator or a connected phone, not only with a build. Parser tests
are in `rust/vtop-proto/tests`, client tests in
`rust/vtop-client/src/client/tests.rs`, pure domain tests in
`rust/vmate-domain/src/`, core tests in
`rust/vmate-core/src/tests.rs` and next to each module (including
`rust/vmate-core/src/store/upgrade_tests.rs`), `vm1` tests in
`rust/vm1/src/tests.rs`, the backend's in `backend/convex/*.test.ts`,
and Kotlin's in `core/test/` and `features/<name>/test/`. Logic is tested in
Rust (pure domain rules in `vmate-domain`; page watch, queue, sweep, settings,
consent, teardown, OTP auto-fill and sync next to their modules in `vmate-core`);
Kotlin tests cover only the shell.

- Extend an existing test before adding one, and test at the lowest layer that
  shows the bug (a parser or domain test over a client test over a core test).
- Parser snapshots (`fixtures/<name>.expected.json`) are regenerated with
  `UPDATE_SNAPSHOTS=1 cargo test -p vtop-proto --test parsers`, never edited by hand.
- No sleeps or wall-clock time in tests: pass the time in.
- Never assume a failure was already there: check it on the parent change first.
- `mise run check-changed` runs only the checks for what you changed.

Without a VTOP account, sign in as the demo account (`DEMO2026`, password
`vitapmate-demo`, `rust/vmate-core/src/demo.rs`): it asks VTOP nothing, reads
every page from the backend's `/guides/demo.json`, and answers outing writes,
downloads, the web view and forwarding as unavailable. Debuggable builds take
`adb shell am broadcast -p com.vitap_pal.app -a vitapmate.DUMP` (the state dump
`mise run state` prints) and `-a vitapmate.SYNC_NOW` (a background sync now;
`--ez simulate true` rolls the saved pages back first).
