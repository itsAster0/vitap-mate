# VTOP code architecture

```
rust/                    13-crate Cargo workspace
├── vtop-proto/          #![forbid(unsafe_code)], sans-I/O VTOP HTML parsers (zero wall-clock reads, vtop-proto/clippy.toml), page machines, PageSpec, frozen cache/wire types, VITAP_INTERMEDIATE_CA_PEM (assets/sectigo_dv_r36.pem), canonical dates (MONTHS, Weekday, iso_date, IST math), VTOP_HOST/VTOP_ORIGIN/VTOP_OTP_SENDER, gmail parser locked to vmate-shared/vectors/otp_mail.json
├── vtop-analytics/      pure VIT-AP academic calculations & view models (attendance 75% buffers/outlook, timetable/next-class, GPA/grade planner, marks weights, exams, calendar, outings, biometric, course page, profile, wrapped, changes diff); depends only on vtop-proto, optional ffi feature, #![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))], clippy.toml banning I/O/clock; shared by phone and vtop-mcp
├── vtop-client/         #![forbid(unsafe_code)], VTOP HTTP/session/auth/OTP client (including logout + confirm_logged_out), injectable VtopClock (clock.rs), unified transport-agnostic gmail::GmailClient over Transport, async_lock::RwLock in sync.rs, optional reqwest feature
├── vtop-proof/          #![forbid(unsafe_code)], Burn-After-Proving TLS 1.2 (P-256 + TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256 + mandatory RFC 7627 Extended Master Secret) account proof of /vtop/content?n=<binding> (using vtop_proto::http::cookie_pairs and VITAP_INTERMEDIATE_CA_PEM): prover for the app, <1ms verifier with Statement::check_plain for vtop-verifier (optional mozilla-roots feature for webpki-roots)
├── vtop-mcp/            #![forbid(unsafe_code)], MCP tools served by vtop-engine behind the backend's /mcp, enriched with vtop-analytics (precomputed attendance buffers, GPA, merged timetable slots, outings, etc.)
├── vtop-engine/         #![forbid(unsafe_code)], the Engine binary for MCP /mcp & Connected Apps / Server vault only: axum service over vmate-server, vtop-client, vtop-mcp and vmate-shared, on Railway
├── vtop-verifier/       #![forbid(unsafe_code)], stateless <1ms Burn-After-Proving verifier binary on Railway (DEFAULT_MAX_CONCURRENT = 64; uses vmate-server and vtop-proof with mozilla-roots)
├── vmate-server/        server-only shared boilerplate: init_tracing/TelemetryGuard (OTLP HTTP/protobuf + W3C propagation), EnvConfig, bind_dual_stack, shutdown_signal, optional http (healthz, bearer_token, otel_middleware, send_traced); #![forbid(unsafe_code)]; never compiled for Android
├── vmate-shared/        #![forbid(unsafe_code)], formats shared by app, engine and backend (device_sig, mail_seal, tokens, account, engine, mailbox) + golden vectors (device_sig, mail_seal, tokens, engine, server_codes, otp_mail)
├── convex-client/       standalone typed Convex WebSocket/JSON sync client (0 workspace deps, #![forbid(unsafe_code)], pruned of unused optimistic-update machinery)
├── vmate-domain/        pure app domain (0 I/O/async/clock, clippy.toml-enforced, #![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))], optional ffi feature): modularized into account, activity, biometric_job, community, dev, forwarding (MailboxState/Progress reducers), gmail, guides, host, now, server, shell, foundations/, pages/, policy/ (including pure ConsentMachine)
├── vmate-core/          OS-neutral app runtime & orchestration (#![forbid(unsafe_code)], 0 FFI, 0 target_os cfg, clippy.toml banning SystemTime::now & ungated session exports): Core, cache + FileSystem/InMemoryFs (store/fs.rs), Runtime::simulated, session, Direct/Proxy routes, cohesive otp/ and sync/ behind PageFetcher, ShellHub pushing ShellView (including docs/gmail/forwarding), delta-aware PageWatch pushing PageSnapshot { status, content: Option<PageContent> }, WsHub, teardown, obs.rs; optional proof plugin
└── vmate-ffi/           thin BoltFFI 0.32.1 staticlib split by domain (lib.rs, pages.rs, account.rs, remote.rs, tools.rs, host.rs, android_log.rs): 180 exports with typed action enums, VmateFfi.kt (~1.0 MiB), lauxlib rule, Android LogSink / Perfetto ATrace
packages/edge-kit/       @vmate/edge-kit: zero-dep Web-Standard TypeScript shared by backend/, mail/, proxy/, extension/ (errors.ts, http.ts, mailbox.ts, vtop.ts)
backend/                 self-hosted Convex in front of the Engine (TypeScript, at the repo root; backend/README.md)
mail/ proxy/             the Cloudflare Email Worker and the Proxy route's Worker
deploy/railway/          Railway configs (caddy, convex); engine & verifier build via rust/railpack.*.json
```

## vtop-analytics

`#![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))]`; depends only on
`vtop-proto`, with `vtop-analytics/clippy.toml` banning filesystem I/O,
networking and wall-clock reads. Holds pure VIT-AP academic calculations and
view models shared by both the phone (`vmate-domain`/`vmate-core`/`vmate-ffi`,
with optional `ffi` feature for BoltFFI) and the server (`vtop-mcp/src/analytics.rs`):
`records/` (attendance 75% buffers/outlook and merged timetable/next-class),
`grades_plan/` (GPA and grade planner), `marks/` (mark weights), `exams.rs`,
`calendar.rs` + `calendar_diff/`, `changes_diff.rs`, `outing/` (forms, time and
views), `biometric.rs`, `course_page/`, `profile/`, and `wrapped/`.

## vmate-server & convex-client

- **`vmate-server`** (server-only, `#![forbid(unsafe_code)]`, never compiled for
  Android) — shared server bootstrap and helpers (`init_tracing` /
  `TelemetryGuard` with OTLP HTTP/protobuf trace export and W3C propagation,
  `EnvConfig`, `bind_dual_stack`, `shutdown_signal`) plus an optional `http`
  feature (`healthz`, `bearer_token`, `otel_middleware`, `send_traced`). Used by
  `vtop-engine`, `vtop-verifier`, and `vtop-mcp` (with `http`).
- **`convex-client`** (0 workspace deps, `#![forbid(unsafe_code)]`) — standalone
  runtime-agnostic typed Convex WebSocket/JSON sync client (`wire.rs`, `value.rs`,
  `socket.rs`, `base_client/`, `client.rs`), pruned of unused optimistic-update
  machinery and driven over a caller-supplied socket (`WsHub` in `vmate-core`).

## vtop-client

`#![forbid(unsafe_code)]`.

| Module | Holds |
| --- | --- |
| `client/mod.rs` | `VtopClient`, its builder, `fetch(spec, query)` for every read page, shared response handling, session import/export |
| `client/auth.rs` | password + CAPTCHA login, session validation and restore, `logout` / `logout_session` and `confirm_logged_out` / `confirm_logged_out_session` (used by Burn-After-Proving) |
| `client/otp.rs` | security OTP submit, redirect follow-up, resend |
| `client/email_otp.rs` | login that answers the OTP itself, from a code source or Gmail |
| `client/hostel.rs` | outing apply and cancel, and the pass |
| `client/course_page.rs` | the course page's files and the course plan |
| `client/transport.rs` | the `Transport` trait: one hop, no redirects, no cookies |
| `client/http.rs` | the optional `reqwest` client: headers, `vtop_proto::VITAP_INTERMEDIATE_CA_PEM`, timeouts, pool |
| `session.rs` | auth state, CSRF, registration number, resettable cookie jar, `SessionState` |
| `gmail.rs` | unified transport-agnostic `GmailClient` over `Transport` (shared by phone and engine; parser re-exported from `vtop-proto`, locked to `vmate-shared/vectors/otp_mail.json`) |
| `clock.rs` | injectable `VtopClock` (wall time and sleeps) used by `VtopClient` and `GmailClient`, with `SystemClock` default and `CoreVtopClock` bridge in `vmate-core` |
| `sync.rs` | `async_lock::RwLock` and a timer wheel, with no runtime |

The parsers, page machines, page registry, inputs, types, canonical `dates`
(`MONTHS`, `Weekday`, `iso_date`, IST math), `VTOP_HOST`/`VTOP_ORIGIN`/`VTOP_OTP_SENDER`,
`VITAP_INTERMEDIATE_CA_PEM` (`vtop-proto/assets/sectigo_dv_r36.pem`) and
`VtopError` are `vtop-proto`'s, re-exported here at their paths. `vtop_proto::spec`
lists every read page once as a `PageSpec`: its name and arguments, its cache file
and its machine. `VtopClient::fetch` runs any of them (used by the phone and
`vtop-mcp`), so a new read page is a parser, a machine and a spec.

A few design points:

- **Fetchers take `&self`.** Mutable session data sits behind a mutex that is
  never held across an `.await`, so several fetches can run on one client.
  Login and OTP take `&mut self`. Restored-cookie validation is serialised by
  an `async_lock::RwLock`, so concurrent first fetches cost one `/vtop/content` hit.
- **One HTTP client per `VtopClient`, for its whole life.** Resetting a
  session empties the cookie jar in place instead of rebuilding the client, so
  keep-alive connections and TLS sessions survive re-logins.
- **`SessionState`** (cookies, CSRF token, registration number, pending OTP)
  is the portable form of a session. With all fields present a client resumes
  without asking VTOP; with only the cookie it validates once.
- **Logging** goes through the `log` facade (`rust.auth`, `rust.network`).
  Cookie values, passwords, OTPs, CSRF tokens and API keys are never logged,
  only cookie names and URLs.

## App crates (`vmate-domain`, `vmate-core`, `vmate-ffi`)

App logic is split into three layered crates:

- **`vmate-domain`** — pure app domain: 0 I/O, 0 async, 0 `SystemTime`, 0
  `std::fs`, 0 `std::net` (enforced by `vmate-domain/clippy.toml`),
  `#![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))]`. Modularized into
  `account.rs`, `activity.rs`, `biometric_job.rs`, `community.rs`, `dev.rs`, `feedback.rs`, `forwarding.rs`
  (pure `MailboxState`/`Progress` reducers), `gmail.rs`, `guides.rs`,
  `host.rs`, `now.rs`, `server.rs`, `shell.rs` (`ShellView`, `shell_boot`),
  `foundations/` (redacting secret newtypes in `secret.rs`, `docs.rs`,
  `session_phase.rs`), `pages/` (`mess_menu.rs`, `nav_tabs.rs`,
  `vtop_assets.rs`), and `policy/` (`route_plan.rs`, pure `ConsentMachine` in
  `consent.rs`, `handover_board.rs`, `od_marks.rs`, `otp_autofill.rs`, `page_state.rs` with
  `PageSnapshot`/`PageContent`, `problem.rs`, `queue.rs`, `settings_rows.rs`,
  `sync_health.rs`, `inspector_runs.rs`, `server_code.rs`, `tries.rs`). Its
  optional `ffi` feature enables BoltFFI `#[data]`/`#[error]`/`#[data(impl)]`
  (forwarding `vtop-analytics/ffi`) and `boltffi::scaffolding!()`.
- **`vmate-core`** — OS-neutral app runtime and orchestration: 0 FFI, 0
  `#[cfg(target_os = ...)]`, `#![forbid(unsafe_code)]`. Its `src/` is grouped
  by domain:

| Place | Holds |
| --- | --- |
| `lib.rs` | `Core`, `Shared`, the session slot and generic `fetch`/`page`/`read_page` |
| `script.rs`, `pack/` | [Luau factory archive and A/B OTA packs](SCRIPT_ENGINE.md). `SystemPort::factory_pack` reads `factory_pack.tgz` from Android assets or the iOS bundle. Rust validates it and seeds slot A on first use. |
| `host.rs` | the 4 coarse host ports (`NetPort`, `CookiePort`, `SecretPort`, `SystemPort`) and `WsHub` (routing `u64` WebSocket handles to `convex-client`) |
| `runtime.rs` | instance-owned `async_executor::Executor` (over `async-channel`, `async-executor`, `async-lock`, `futures-lite`, and a lazy condvar-backed `SystemTimer` — no `async-io` or `blocking`), `Clock` (`ManualClock` in tests, `CoreVtopClock` bridging `vtop_client::VtopClock`), and 0-thread `Runtime::simulated` for deterministic simulation |
| `session.rs`, `teardown.rs` | sign-in, OTP prompt, re-login, sign-out, `AppPhase` and student teardown |
| `shell.rs` | `ShellHub`, pushing coalesced `ShellView` snapshots (including `docs`, `gmail`, `forwarding`) in version order via `Core::watch_shell` |
| `otp/` | cohesive OTP subsystem: `mod.rs` (shell prompt), `entry.rs` (OTP entry state), `autofill.rs` (Rust auto-fill solver) |
| `sync/` | cohesive scheduling & sync subsystem behind `PageFetcher`: `mod.rs`, delta-aware `watch.rs` (`PageWatch`, `ROWS`, pushing `PageSnapshot { status, content: Option<PageContent> }`), `flight.rs` (fetch queue), `sweep.rs` (open-app sweep), `freshness.rs`, `activity.rs`, `health.rs`, `tries.rs` |
| `pages/` | one file per feature (`attendance.rs`, `timetable.rs`, `marks.rs`, `exams.rs`, `outing.rs`, ...) plus `changes.rs`, `gmail.rs`, `biometric_job.rs`, `wrapped.rs` |
| `remote/` | `access.rs` (invite-only gate, `access.json` cache/exemption, live `access:check` watch & mandatory Burn-After-Proving), `backend.rs` (+ `backend/{rpc,auth,identity,live}.rs` over `convex-client`), `edge.rs`, `route.rs`, `plugins.rs` (`IdentityProver` / `BurnProver` under feature `proof`), `consent.rs`, `regno.rs`, `account_proof.rs`, `keys.rs`, `handover.rs`, `forwarding.rs`, `feedback.rs` (`feedback:*`; the unread peek never asks or proves), `server.rs` |
| `store.rs` (+ `store/`) | `fs.rs` (`FileSystem` port: `RealFs` in production, `InMemoryFs` with power-loss crash and `ENOSPC` fault injection in tests), sole crash-safe atomic write (`write_atomic`), JSON file I/O, `account.rs`, `decoded.rs` (1 MiB LRU decoded copies, cleared on `Core::trim_memory`) and `cookies.rs` (shared cookie store) |
| top level | `transport.rs`, `community.rs`, `device.rs`, `dev.rs`, `demo.rs`, `docs.rs`, `gmail.rs`, `guides.rs`, `mess_menu.rs`, `now.rs`, `settings.rs`, `semester_choice.rs`, `assistant.rs`, `inspector.rs`, `events.rs`, `obs.rs` (OS-neutral `tracing` + `LogSink`), `vtop_recent.rs`, `web.rs`, `macros.rs` (`signed_in!`) |

- **`vmate-ffi`** — thin BoltFFI 0.32.1 `staticlib` (`crate-type = ["staticlib"]`,
  `rust/boltffi.toml` + `rust/boltffi.dev.toml`, JNI via NDK clang
  `jni_glue.c`, zero JNA, Swift-ready, ProGuard JNI keep rules in
  `app/proguard-rules.pro`). Follows the `lauxlib` rule: calls only
  `vmate-core`'s public API. Split by domain (`lib.rs`, `pages.rs`,
  `account.rs`, `remote.rs`, `tools.rs`, `host.rs`, `android_log.rs`): 180
  exports (flow id first, async exports wrapped in `catch_unwind`) with typed
  action enums (`DocAction`, `DownloadAction`, `DevAction`, `ForwardingAction`,
  `KeyAction`, `ServerAction`, `OutingAction`, `ChangesAction`), `VmateFfi.kt`
  (~1.0 MiB), bridges for the 4 host ports and listeners (`host.rs`), and
  Android logcat + Perfetto `ATrace` via `LogSink` (`android_log.rs`).

`mise run rust-android` runs `boltffi pack android --release --deny-skipped`
(with `-Zbuild-std`, `-Zfmt-debug=shallow`, `export_c_symbols = false`,
`-landroid -Wl,--icf=all -Wl,-s -Wl,-z,max-page-size=16384`) to build
`libvmate_ffi.so` for `arm64-v8a` and `armeabi-v7a` into `app/jniLibs/` and
splits the generated Kotlin bindings (`scripts/gen-kmp-ffi.py`) into
`core/src*/vitapmate/core/VmateFfi*.kt`
(both gitignored). `mise run setup` bootstraps a fresh checkout (running
`mise run rust-android-dev` plus local Firebase/signing configs if secrets are
present), and `mise run bindings` regenerates `VmateFfi*.kt` without compiling
the Android `.so` libraries. `mise run rust-android-dev` builds `arm64-v8a` only
via `rust/boltffi.dev.toml` without full LTO or `-Zbuild-std`.

- **Pages.** A feature's `fetch_x` calls `Core::fetch(&spec::X, ...)`,
  which fetches the page for the picked semester via `VtopClient::fetch` (over
  the phone's `Direct` or `Proxy` route) and saves it at
  `pages/<semester>/<spec file>`; `Core::page` fetches one without saving.
  `cached_x` reads the saved copy with `read_page`.
- **Decoded copies** (`vmate-core/src/store/decoded.rs`). The semester list, the pick and every
  page stay decoded in memory after the first read, keyed by path and
  type, so screens that read the same page many times parse it once. A
  copy is used only while the file's length, modified time and inode are
  what they were when it was read; a write drops it, and sign-out,
  another student, Developer's clears and a forgotten pick drop what they
  remove. At most 1 MiB of JSON is kept per core (on `Shared`, so a core's
  budget and clears are its own), the least recently used going first, and
  `Core::trim_memory` drops them under OS background memory trim.
- **Route policy** (`vmate-domain/src/policy/route_plan.rs`). Which phone route
  (`Direct` or `Proxy`) to try and the 5-minute skip after a failure are pure:
  no I/O and no clock, the caller passes `now`. `vmate-core/src/remote/route.rs`
  runs it on the core's plan.
- **Per-core state** (`Shared` in `vmate-core/src/lib.rs`). The route plan, cookie consent,
  the Developer config, `Runtime` and the app's pieces live on `Core`, and every VTOP
  client's transport (`Routed`) holds the same `Arc`. Kotlin hands `Core::new`
  a `PlatformConfig` and the 4 coarse host ports (`NetPort`, `CookiePort`,
  `SecretPort`, `SystemPort`), so leaving one out doesn't compile.
- **The saved password** (`vmate-core/src/store/account.rs`). `account.json` holds it sealed
  by `SecretPort` (Kotlin's `AndroidSecretPort`: an AES-GCM key in the
  Android Keystore under `"vitapmate.account.password"`); a plain-text file
  from an older version is sealed once, when the core opens, and kept as it is
  while the Keystore fails. A copy restored on another phone, or after a
  reinstall, doesn't open (`Opening::WrongKey`): the password is gone and the
  student signs in again. A Keystore that fails for a moment
  (`Opening::Unavailable`) leaves the student signed in: `Core::current` opens
  it again on the next call (`CoreError::PasswordLocked` until then). Beside
  the password the file keeps whether VTOP rejected it, on this phone's sign-in
  (`rejected`, the session's `SessionPhase::PasswordRejected` in memory) or the
  server's (`server_rejected`, from the `credentials_rejected` push, until the
  student signs in again). Kotlin hears who is signed in and where their
  account stands (`AccountStatus`: signed out, or the installed student's
  username once their account is saved, with a `Standing`: good, demo,
  password rejected by the phone or the server) from the shell's `account`
  (`Core::watch_shell` → `AppStore`, with synchronous `shellBoot(settings)`
  before `Core` starts) and keeps no copy of its own: Rust's `teardown.rs`
  drives `AppPhase` and requests platform cleanup via
  `SystemPort::on_platform_cleanup`. A sign-in still waiting for its first OTP
  changes nothing it reports. Kotlin gets the plain text only from
  `saved_password`, for the Account page. The log pipeline stays process-wide:
  `obs_init` runs before the core, so Kotlin's start-up lines (Gmail) reach the
  log file.

## VTOP from the phone

```
feature screen → rememberPage (core) → Core (BoltFFI, JNI) → vmate-core → vtop-client → Transport → VTOP
```

- **Transport.** `vtop-client` sends one hop at a time through its `Transport` trait;
  Rust follows redirects and decides retries. In the app, `NetPort` (`AndroidNetPort.kt`)
  carries HTTP hops (`AndroidHttp.kt` with `HttpURLConnection`, or `AndroidHttpEngine.kt`
  with Android 14+'s `HttpEngine`, which speaks HTTP/3 to the edge) and Convex / proof
  WebSockets, passing sockets across FFI as opaque `u64` handle IDs (`WsHub` receives
  Convex events through `Core::ws_on_open`, `ws_on_text`, `ws_on_closed`). The server
  builds `vtop-client` with its `reqwest` feature. The app build has no `tokio`: BoltFFI's
  async calls run on Kotlin's polling, `vmate-core` runs background tasks on its
  `async-executor`, `async-channel`, `async-lock`, `futures-lite`, and lazy `SystemTimer`
  runtime stack, and `vtop_client::sync` provides `async_lock::RwLock` and the timer wheel
  the client needs. Downloads go straight to a file.
- **Cookies.** Rust's `CookieStore` reads and writes a lightweight persisted cookie jar
  through `CookiePort` (`VtopCookies.kt`), syncing lazily to and from Android's
  `CookieManager` only when the in-app VTOP WebView opens so routine VTOP traffic never
  loads Chromium.
- **Routes** (`vmate-core/src/remote/route.rs`, Settings → Connection). Two routes exist
  on the phone: `Direct` sends straight to VTOP; `Proxy` swaps VTOP's origin for the
  `proxy/` Worker's URL (from Convex's `proxy:info`, cached in `proxy.json` for 6 hours)
  on each hop via `Routed`, so cookies, redirects and parsers never see the proxy
  (downloads always stay `Direct`). If `Proxy` fails, it is skipped for 5 minutes and the
  request goes on to `Direct`, unless it is a write sent once (`Hop::retry` false): VTOP may
  have acted on it, so it is never sent again and an outing says to check the list. The
  Worker trims only the read pages in `proxy/src/trim.ts` (the same list as `route.rs`, held to
  `vmate-shared/vectors/proxy_trim.json`), kept in `proxy_http.json` for `304`s. The log line
  `route used` names the route each call took.
- **Cookie consent** (`vmate-core/src/remote/consent.rs`, guarded by
  `vmate-core/clippy.toml` `disallowed-methods`). Every path that sends the
  VTOP session (or the saved password) to our servers calls `consent::allowed` /
  `consent::allowed_handover` first: Connected apps / saving the password
  (`CookieKind::Account`) and a connected app's session request
  (`CookieKind::Handover`). Rust owns pending prompts, coalescing, timeouts
  (`TunableKey::CookieAsk`) and background cancellation via the pure
  `ConsentMachine` (`vmate-domain/src/policy/consent.rs`), pushing the active
  prompt in `ShellView::consent` (`ConsentAsk`) for Kotlin (`CookieConsentDialog`,
  `RegnoSheet`, `HandoverSheet` in `features/account/`, answering through
  `Consent.answer` → `Core::consent_answer`): Send, Cancel and "Don't ask again"
  per kind (`Account`, `Handover`; kept in `consent.json`, dropped on sign-out or another student). Connected apps'
  "Ask before handing over your cookie" toggles `CookieKind::Handover` through
  `Core::set_cookie_consent` (`remember_cookie_consent` / `forget_cookie_consent`).
  It fails closed: no shell watching, an empty flow, the app not shown or a
  background flow (`flow(name, unattended = true)`) is always `ConsentDenied`.
  A session request while the app is away only posts a notification; tapping it
  opens the app and asks. Each request's lifecycle (notified, answering, done) is
  pure Rust (`vmate-domain/src/policy/handover_board.rs`);
  `vmate-core/src/remote/handover.rs` drives it, emitting handover status events
  on `AppEvents`, Kotlin's `Push.handover` posts or cancels the notification as
  its effects say, and `Core::answer_handover` sends one answer within the deadline.
- **Registration number** (`vmate-core/src/remote/regno.rs`). A server identity names
  the student, so none is taken until they said Share on the "Share your registration
  number?" sheet (Kotlin's `RegnoSheet` rendering `ShellView::consent`). The answer
  (Unasked, Shared, Declined) is kept per student in `regno_sharing.json`; a sign-out or
  another student empties it but keeps the file, and an install with no file (from before
  the question) counts each student it holds a refresh token or forwarding
  address for as Shared. `take_identity` checks it first (`Core::regno_allowed`): until
  Shared there is no proof, no refresh and no push token sent, and server calls fail
  `RegnoNotShared`. A flow with the student on screen that needs the identity (`ask` true)
  shows the sheet; "Not now" holds for the rest of that flow. Background runs never ask.
  After a sign-in the app asks once (`RegnoAsk::FirstTime`), features that need server
  identity (Server account, Connected apps, forwarding) ask again (`ForFeature`), and
  Account's "Share registration number" switches it; turning it off drops the JWT
  and refresh token here and signs this install out of the server
  (`auth:signOut` with the refresh token, so its chain is revoked and it leaves the
  forwarding address, kept here to rejoin). Offline, the token waits in
  `server_last_student.json` (`KeptSignOut`, as a switch or an offline Server sign-out
  does) and goes at the next call that reaches the server, before any new identity. The
  account, its address and keys stay (Account's "Delete server account" deletes those,
  and sets the answer to Declined, so no new account is made unasked). The demo account
  is always Shared.
- **Background proof** (`Core::prove_in_background`, Kotlin's
  `AppCore.proveInBackground`, an unattended flow). An install with no
  refresh token gets its identity from the account proof below, so a live
  session never goes to our servers and no consent is asked; any other call
  nobody started (`ask` false) never proves and stays `ConsentDenied`. After a
  sign-in and at each open signed in, while the install has no refresh token, it
  proves so the identity is there before Connected apps or forwarding needs it.
  It runs only on an unmetered network or a validated one that isn't mobile data
  (Developer's "Background proof on mobile data" allows that), gives up after
  "Background proof timeout" (90 s) and tries again at the next open, and holds
  the identity's turn, so a call started meanwhile waits for its JWT instead of
  proving again. Saving the password: asked, Connected apps' "Save your password
  on the server?" dialog is the consent; unasked, it needs a remembered `Account`
  yes.
- **Account proof — Burn-After-Proving** (`vmate-core/src/remote/account_proof.rs`,
  gated by feature `proof` behind `IdentityProver` / `BurnProver` in
  `vmate-core/src/remote/plugins.rs`, `vtop-proof` (`#![forbid(unsafe_code)]`),
  `vtop-verifier`). The phone proves its registration number over pinned TLS 1.2
  (`P-256` / `secp256r1` + `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` + mandatory
  RFC 7627 Extended Master Secret, resumption disabled) in 4 steps without ever
  exposing a live VTOP session:
  1. **Proxied fetch via `vtop-verifier` TCP relay.** Convex's `auth:proveStart` issues a
     single-use ticket while the phone verifies its VTOP session (`verify_session`,
     re-logging in if expired). The phone opens `wss://<host>/proof/v2?ticket=` to
     `vtop-verifier` (behind Railway's Caddy; `DEFAULT_MAX_CONCURRENT = 64`
     concurrent proofs, `MAX_QUEUE = 128`, `QUEUE_WAIT_SECS = 60`,
     `PER_ADDRESS = 20`/min). The verifier redeems the ticket at Convex's
     `/internal/proof-ticket` (`VERIFIER_TOKEN`) to learn the device id, builds
     the statement bound to `(ticket, device)` with `binding =
     hex(SHA-256("vitapmate-proof-v2:" + ticket + ":" + device))[..32]`, and dials
     VTOP (`vtop.vitap.ac.in:443`) to transparently relay raw TLS 1.2 bytes
     (`Message::Binary`) while recording both directions (capped at
     `MAX_CLIENT_BYTES = 8 KiB`, `MAX_SERVER_BYTES = 256 KiB`). The phone drives
     `vtop_proof::prover::fetch_over_relay` (`rustls::ClientConnection` with a
     P-256 key-exchange hook that captures its ephemeral 32-byte scalar `x`),
     sends one fixed `GET /vtop/content?n=<binding>` with its 32-hex `JSESSIONID`,
     and checks the plaintext locally against `Statement::check_plain` before
     touching its session. The verifier cannot decrypt anything during the relay.
  2. **Direct-first cookie burn (fail-closed).** Before revealing `x`, the phone burns
     the proven `JSESSIONID` with VTOP via `VtopClient::logout` followed by
     `VtopClient::confirm_logged_out`, and removes local `session.json` so the next
     VTOP fetch lazily re-logs in. When the raw Direct HTTP transport (`Shared::http`,
     bypassing `Routed`) is available, burn hops go **Direct** to VTOP first so the
     Cloudflare proxy Worker never sees the proven `JSESSIONID`; only if Direct cannot
     reach VTOP (or in host tests without `Shared::http`) does burn fall back to the
     student's chosen `Routed` transport (`Direct`/`Proxy`). If logout fails or VTOP
     does not affirmatively confirm the session is dead, the prover fails closed: it
     closes the socket and drops (zeroizes) `x` without ever sending a reveal frame.
  3. **Ephemeral scalar reveal.** Only after VTOP confirms logout does the phone
     send the 32-byte P-256 scalar `x` as `{"reveal":"<64-hex>"}`
     (`vtop_proof::protocol::RevealMessage`, `Message::Text`), consuming and
     zeroizing its local copy.
  4. **`<1ms` verification.** `vtop-verifier` replays the TLS 1.2 key schedule
     and AES-128-GCM record decryption (`vtop_proof::tls12::verify_with_anchors`),
     verifying VTOP's certificate chain (including `vtop_proto::VITAP_INTERMEDIATE_CA_PEM`),
     ServerKeyExchange signature, Finished MACs and `Statement::check_plain`
     (`vtop-proof/assets/content.tmpl`, strict HTTP framing, status 200, no
     `Set-Cookie`, matched from body byte 0) in `<1ms`, posts the verdict to
     Convex's `/internal/proof-done`, and replies with
     `{ ok: true, registrationNumber }` (or `{ code, error }`). The phone trades
     the proved ticket for its JWT via `auth:token`.
  Kotlin carries the WebSocket over `NetPort` (`proof_ws_*` handle IDs) and
  supplies system CAs through `SystemPort::trust_roots` alongside
  `vtop_proto::VITAP_INTERMEDIATE_CA_PEM`. Timeouts: `PROOF_BUDGET = 150 s`,
  `OPEN_TIMEOUT = 10 s` on the phone; `DIAL_TIMEOUT = 10 s`, `RELAY_TIMEOUT = 25 s`,
  `IDLE_TIMEOUT = 30 s`, `TOTAL_TIMEOUT = 60 s` on the verifier. Each proof logs
  one `"proof timings"` line (`verify_session_ms`, `prove_start_ms`, `ws_open_ms`,
  `relay_ms`, `burn_ms`, `reveal_ms`, message and byte counts), and `"server identity"`
  logs `auth:token`'s `token_ms`.

The app reads `account:view` over Convex into `ServerAccount` and `ServerStorage`
(`vmate-core/src/remote/server.rs`): storage for connected apps is off by default
(`settings.cacheSession`); on, the server keeps the sessions phones hand over
(`SessionOnly`), and with a saved password it signs in by itself (`OfflineSignIn`,
with its `VaultOptions`). Turning it off deletes both on the server. Account shows
the link and the phones, Connected apps the storage and `account:signIns`, the OTP
sheet `mail:devices` and Developer `devices:info`. `GET /healthz` reports
`service` and `version`.

MCP clients (Claude and others) connect to `/mcp` with OAuth (`backend/convex/oauth.ts`):
`/mcp` answers 401 with the metadata URL, the client registers and opens `/authorize`,
which shows a pairing code and QR. The student scans it in Connected apps → Pair a
browser; the app makes an access key with that `pairCode`, named after the client,
and `/token` hands the client that key.

## Engine, Verifier & Deploy

- **`vtop-engine`** (`rust/vtop-engine`) — serves MCP `/mcp` (`vtop-mcp`) and
  Connected Apps / Server vault only (`POST /engine/session`, `/engine/seal`,
  `/engine/login`, `/engine/mcp/evict`, `/internal/mail-otp/owner`, `/engine/owner-hash`).
  Internal calls between Convex and the engine carry
  `Authorization: Bearer $INTERNAL_TOKEN`. Phone VTOP fetches never go through the
  engine.
- **`vtop-verifier`** (`rust/vtop-verifier`) — stateless `<1ms` Burn-After-Proving
  verifier (`GET /proof/v2?ticket=`) running on Railway with
  `DEFAULT_MAX_CONCURRENT = 64` (~264 KiB max buffered per proof). Its one secret
  is `VERIFIER_TOKEN`, which opens only Convex's `/internal/proof-ticket` and
  `/internal/proof-done`.

Deploy: Railway (`caddy`, `convex`, `engine`, `verifier`) auto-deploys from `main`
using scoped watch patterns (`deploy/railway/` and `rust/railpack.*.json`). Caddy
terminates public traffic at `vmate.aster0.dev` and routes `/api/sync` + `/version`
to `convex:3210`, `/proof/v2` to `verifier:8080`, and all other paths to
`convex:3211`; Convex reaches the engine over Railway's private network
(`ENGINE_URL=http://engine.railway.internal:8080`). Cloudflare Workers Builds
auto-deploys `mail/` (`vmate-mail`) and `proxy/` (`vmate-proxy`) from `main`
(`bun run check && bun run test` → `bunx wrangler deploy`). Convex functions
(`backend/`) deploy via `.github/workflows/convex-deploy.yml` or
`cd backend && bunx convex deploy`.

## Invariants ("What Must Never Happen")

1. **Zero VTOP sessions leave the phone without consent.** Every path that sends
   the VTOP session (cookies, CSRF token) or saved password off the phone must
   pass `consent::allowed` or `consent::allowed_handover`
   (`rust/vmate-core/src/remote/consent.rs`). Enforced at lint time by
   `disallowed-methods` in `rust/vmate-core/clippy.toml`
   (`VtopClient::session_state`, `export_persisted_session`, `cookie_header`,
   `cookie_bytes`): every local call site requires an explicit
   `#[expect(clippy::disallowed_methods, reason = "...")]`. Unattended flows
   (`flow(name, unattended = true)`), missing shell watches, or backgrounded app
   states always fail closed (`ConsentDenied`).
2. **Zero ephemeral scalar `x` reveal before fail-closed VTOP logout.** In
   `rust/vmate-core/src/remote/account_proof.rs`, the prover must never send
   `{"reveal":"<64-hex>"}` until `burn_proven_session` completes fail-closed
   logout (`logout_session` + `confirm_logged_out_session`, returning
   `Ok(true)`) — trying raw Direct (`Shared::http`) first so `vmate-proxy` never
   sees the proven cookie, falling back to `Routed` (`Direct`/`Proxy`) only if
   Direct cannot reach VTOP — and removes local `session.json`. On any logout
   error, session mismatch, or unconfirmed logout, the proof socket is shut down
   and `CapturedReveal` is dropped (zeroizing `x` via `zeroize`).
3. **Zero `unsafe` outside the 3 Android NDK log/trace C calls.** Ten crates
   enforce unconditional `#![forbid(unsafe_code)]`: `convex-client`,
   `vmate-core`, `vmate-server`, `vmate-shared`, `vtop-client`, `vtop-engine`,
   `vtop-mcp`, `vtop-proof`, `vtop-proto`, and `vtop-verifier`. The two
   BoltFFI-exporting domain crates (`vtop-analytics` and `vmate-domain`) enforce
   `#![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))]`. The only `unsafe`
   code in the workspace is the 3 NDK calls (`__android_log_write`,
   `ATrace_beginSection`, `ATrace_endSection`) in
   `rust/vmate-ffi/src/android_log.rs`, each guarded by `// SAFETY:`
   (`undocumented_unsafe_blocks = "deny"`). All phone-shipping crates deny
   `unwrap_used`, `expect_used`, `indexing_slicing`, `string_slice`, and `panic`
   in non-test code; `vtop-proto` (`vtop-proto/clippy.toml`), `vtop-analytics`
   (`vtop-analytics/clippy.toml`), and `vmate-domain` (`vmate-domain/clippy.toml`)
   ban `SystemTime`, `Instant`, `std::fs`, and `std::net`, and `vmate-core`
   (`vmate-core/clippy.toml`) bans `std::time::SystemTime::now` so domain logic
   always reads time from `Runtime`'s `Clock`.
4. **Zero server runtimes, HTTP stacks, or root bundles in the Android `.so`.**
   `vmate-ffi`'s and `vmate-core`'s normal dependency graphs (`resolver = "2"`
   keeps dev-dependency features out; mechanically enforced by
   `rust/vmate-domain/tests/arch_tests.rs`) contain zero `tokio`, `reqwest`,
   `axum`, `vmate-server`, or `webpki-roots`. `vtop-proof`'s `webpki-roots`
   dependency is gated behind the optional `mozilla-roots` feature (enabled only
   by `vtop-verifier`, never by `vmate-core` or `vmate-ffi`), so the phone prover
   (`BurnProver` in `rust/vmate-core/src/remote/plugins.rs`) validates VTOP's
   chain strictly against Android's `SystemPort::trust_roots` plus
   `vtop_proto::VITAP_INTERMEDIATE_CA_PEM`.
5. **Frozen cache & wire compatibility.** `rust/vtop-proto/tests/spec_contract.txt`
   is append-only: never rename or remove a `PageSpec` name, argument, or cache
   file. Page types in `rust/vtop-proto/src/types.rs` double as the phone's disk
   cache, `backend/guides/demo.json`, and wire format: never rename or remove a
   field, and give any new field `Option` or `#[serde(default)]` (guarded by
   parser snapshots and `rust/vmate-core/src/demo/tests.rs`).
6. **Zero secret material in logs.** Cookies, passwords, OTPs, CSRF tokens,
   JWTs, refresh tokens, OAuth secrets, and proof tickets/scalars are never
   logged: enforced by redacting newtypes in
   `rust/vmate-domain/src/foundations/secret.rs`, omitting `Debug` on secret
   structs, key-based redaction in `rust/vmate-core/src/obs.rs`, and
   `-Zfmt-debug=shallow` in Android builds.

## Lock Hierarchy & Concurrency Protocol

All `vmate-core` concurrency separates async mutual exclusion from short
synchronous `std::sync::Mutex` critical sections:

- **Async locks (safe across `.await`):** `Slot` (`vtop_client::sync::RwLock<Session>`),
  `Shared::identity_turn`, `Shared::regno_ask`, `Shared::gmail_lock`,
  `store::Locks::vitian` (`futures::lock::Mutex`), and `sync::OtpRounds` (`async_lock::Mutex`).
  **No `std::sync::Mutex` is ever held across an `.await`.**
- **Synchronous lock hierarchy (acquire outer → inner only; never invert):**
  1. **Per-file RMW locks** (`store::Locks::{account, device, forwarding,
     forwarding_leave, changes, demo, regno}`, `SettingsStore::write_lock` →
     `SettingsStore::state`, `docs::State`, `inspector::history::LOCK`):
     - `locks.account` → `locks.forwarding` → `shared.consent` / `locks.regno` /
       `locks.changes` / `shared.decoded` / `shared.sealed`.
     - `locks.account` → `Core::slot` (for `is_current` checks in `save` and
       `write_account_of`). Callers **must drop `locks.account` before calling
       `account_changed()`** (`shared.account_watch`), preventing inversion with
       `account_watch` → `Core::slot`.
     - `SettingsStore` splits `write_lock` from `state` with persist-before-mutate:
       writers acquire `write_lock`, snapshot/compute under `state`, drop `state`
       before `write_atomic`/`fsync` of `settings.json`, and re-acquire `state`
       to commit in-memory settings and notify `ShellHub` only if persistence
       succeeded. Readers (`get`, `needs_import`) lock only `state` and never
       stall on disk I/O. Neither `SettingsStore` nor `docs::State` acquires
       `locks.account` or `Core::slot`.
  2. **Coordinator locks:**
     - `shared.account_watch` → `Core::slot` → `ShellHub`.
     - `teardown::Phase::now` → `ShellHub`.
     - `Core::slot` (`Mutex<Signed>`) is dropped before awaiting `Slot`
       (`RwLock<Session>`) or calling `account_changed()`.
     - `Shared::backend` (`backend_state`) and `LiveWatch::active` are never
       nested with each other or with `locks.account`.
  3. **Leaf locks (acquire nothing else):** `ShellHub`,
     `store::decoded::Decoded`, `store::cookies::Shared::active` →
     `SessionCookies`, `obs::{LOG, REGNO}`, `sync::flight`, `remote::route`,
     `remote::handover`, `otp::Board`.
- **No blocking disk I/O (`write_atomic`/`fsync`) under hot-path coordination
  locks:** `Core::slot`, `account_watch`, `ShellHub`, `SettingsStore::state`,
  `backend_state`, `LiveWatch::active`, `WatchState`, `SessionCookies`,
  `teardown::Phase`, and `sync::flight` never run `write_atomic`/`fsync` while
  held. Disk persistence runs only under single-file RMW locks
  (`store::Locks::*`, `SettingsStore::write_lock`, `docs::State`,
  `consent::State`, `inspector::history::LOCK`) to keep writes to each file
  strictly ordered.
- **No JNI / foreign callbacks under `std::sync::Mutex`:**
  - `ShellHub::update` only bumps `version` and pokes bounded(1) wake channels;
    each `watch_shell` task clones `Arc<ShellView>` outside the lock before
    calling `ShellListener::on_shell`.
  - `PageWatch` (`sync/watch.rs`) queues sequenced snapshots under
    `PageWatch::state` and pops them in `deliver_task` before calling
    `PageListener::on_snapshot` outside the lock, preserving strict snapshot
    order and suppressing delivery after `PageWatch::stop` without holding any
    mutex across JNI.
  - `ConsentMachine` (`remote/consent.rs`) extracts `PendingEffects` under
    `Shared::consent` and runs them lock-free.
  - `LiveWatch` (`remote/backend/live.rs`) drops `backend_state` and
    `LiveWatch::active` before `LiveListener::on_change`/`on_error`.
  - `SessionCookies` (`store/cookies.rs`) clones `Arc<dyn SharedCookies>` and
    drops its mutex before every `CookiePort` HTTP-hop call.
  - `teardown.rs` calls `SystemPort::on_platform_cleanup` outside `Phase::now`.
- **Poison recovery:** Every `std::sync::Mutex` in `vmate-core` recovers via
  `.unwrap_or_else(PoisonError::into_inner)` so an unwound panic at `vmate-ffi`
  cannot permanently brick the core.

## On-Disk Layout

All JSON writes go through `store::write_atomic` (`<file>.<pid>.<n>.tmp` →
`sync_all` → `rename` → parent dir `sync_all`); `Core::sweep_temporary` removes
orphaned `.tmp` files from crashed processes at startup. History files in
`cacheDir` (`changes.json`, `logs/`, `activity.jsonl`) share a 20 MB cap trimmed
proportionally to 10 MB by `Core::enforce_store_cap`.

| Root | Path | Owner | Format | Cleared on sign-out |
| --- | --- | --- | --- | --- |
| `filesDir` | `account.json` | `vmate-core/src/store/account.rs` | `Stored` JSON (username, regno, rejection flags, Keystore-sealed password) | Yes |
| `filesDir` | `session.json` | `vmate-core/src/session.rs` | `PersistedVtopSession` JSON (CSRF, regno, timestamps; cookies live in `CookieManager`) | Yes (also cleared by Burn-After-Proving) |
| `filesDir` | `semesters.json` | `vmate-core/src/lib.rs` | `SemesterData` JSON (`spec::SEMESTERS`) | Yes (`STUDENT_FILES`) |
| `filesDir` | `semester.json` | `vmate-core/src/semester_choice.rs` | Picked semester ID JSON | Yes (`STUDENT_FILES`) |
| `filesDir` | `pages/<sem>/<spec>.json`, `pages/<sem>/attendance_detail/<key>.json`, `pages/<sem>/grade_details/<key>.json`, `pages/<sem>/marks_seen.json`, `pages/<sem>/course_page/{classes,plan}/<key>.json`, `pages/biometric/<day>.json`, `pages/{profile,mentor,grade_history,outing_general,outing_vacation,outing_weekend}.json` | `vmate-core/src/store.rs`, `pages/*` | Frozen `vtop-proto` JSON (plus `marks_seen.json` first-seen map) | Yes (`remove_dir_all`) |
| `filesDir` | `route.json` | `vmate-core/src/remote/route.rs` | `{"route":"direct"\|"proxy"}` JSON | Yes |
| `filesDir` | `proxy.json` | `vmate-core/src/remote/route.rs` | Cached `proxy:info` Worker URL + fetched timestamp (6 h TTL) | No |
| `cacheDir` | `proxy_http.json` | `vmate-core/src/remote/route.rs` | `StoredProxyEntry` JSON list: trimmed read pages and their `ETag`s (max 64, 512 KiB) | Yes |
| `filesDir` | `consent.json` | `vmate-core/src/remote/consent.rs` | `StoredConsent` JSON (remembered `CookieKind` ticks) | Yes (`STUDENT_FILES`) |
| `filesDir` | `regno_sharing.json` | `vmate-core/src/remote/regno.rs` | Per-regno `shared`/`declined` map JSON | Emptied (empty file kept) |
| `filesDir` | `access.json` | `vmate-core/src/remote/access.rs` | `StoredAccess` JSON (`invite_exempt` install flag + cached `verified` student access) | `verified` cleared (`invite_exempt` kept) |
| `filesDir` | `forwarding.json` | `vmate-core/src/remote/forwarding.rs` | `StoredMailbox` JSON (server, mailbox id, address) | Yes (`STUDENT_FILES`; queued to leave) |
| `filesDir` | `forwarding_progress.json` | `vmate-core/src/remote/forwarding.rs` | Forwarding setup sheet progress JSON | Yes (`STUDENT_FILES`) |
| `filesDir` | `forwarding_leave.json` | `vmate-core/src/remote/forwarding.rs` | Queued mailbox addresses pending server leave JSON | No (cleared once server leaves) |
| `filesDir` | `device.json` | `vmate-core/src/device.rs` | Ed25519 seed, X25519 seal keypair, refresh token, cached JWT, FCM token, clock offset | No (refresh/JWT dropped on server sign-out) |
| `filesDir` | `server_last_student.json` | `vmate-core/src/remote/backend/identity.rs` | `KeptSignOut` refresh token awaiting offline `auth:signOut` | No (removed once revoked) |
| `filesDir` | `forwarding_server` | `vmate-core/src/remote/edge.rs`, `dev.rs` | Plain-text optional server URL override (Developer → Server) | No |
| `filesDir` | `settings.json` | `vmate-core/src/settings.rs` | `StoredSettings` JSON (theme, sync, tunables, sync health, last student) | No (student fields reset via `ForgetStudent`) |
| `filesDir` | `gmail.sealed` | `vmate-core/src/gmail.rs`, `host.rs` | Keystore-sealed `StoredGmailAccount` JSON (BYOK OAuth refresh token & client secret) | Yes (`forget_student`) |
| `filesDir` | `vitian_session.sealed` | `vmate-core/src/remote/vitian.rs`, `host.rs` | Keystore-sealed VITian-AP backup link JSON (API key, application number, random push token, on/off) | Yes (`STUDENT_FILES`, after a best-effort `logOut`) |
| `filesDir` | `pages/<sem>/vitian_attendance_meta.json` | `vmate-core/src/remote/vitian.rs` | `Vec<VitianAttendanceMeta>` JSON (ids VITian's class-by-class attendance is asked for with) | Yes (`remove_dir_all`) |
| `filesDir` | `docs/index.json` | `vmate-core/src/docs.rs` | `StoredDocIndex` JSON (Docs library metadata & sort) | No |
| `filesDir` | `docs/downloads.json` | `vmate-core/src/docs.rs` | `Vec<StoredSavedFile>` JSON (SAF folder tracking) | No |
| `filesDir` | `docs/pending.json` | `vmate-core/src/docs.rs` | `Vec<PendingDownload>` JSON (in-flight DownloadManager copies) | No |
| `filesDir` | `docs/mess.json` | `vmate-core/src/mess_menu.rs` | `StoredMess` JSON (parsed mess-menu sheets & snooze day) | No |
| `filesDir` | `live_outings.json` | `vmate-core/src/now.rs` | `SeenOutings` JSON (outing statuses for live updates) | No |
| `filesDir` | `vtop_recent.json` | `vmate-core/src/vtop_recent.rs` | `StoredRecent` JSON (last 6 in-app VTOP URLs per user) | Yes (`STUDENT_FILES`) |
| `filesDir` | `demo.json` | `vmate-core/src/demo.rs` | Downloaded demo account page bundle JSON | Yes (`STUDENT_FILES`) |
| `filesDir` | `demo_record.json` | `vmate-core/src/demo.rs` | Debuggable-only recorded pages bundle JSON | No |
| `filesDir` | `community.json` | `vmate-core/src/community.rs` | `StoredCommunity` JSON (server, raw published `community:page`, opened project hosts) | No |
| `filesDir` | `state.json` | `core/src/vitapmate/observability/StateDump.kt` | Debuggable-only `vitapmate.DUMP` snapshot JSON | No |
| `cacheDir` | `changes.json` | `vmate-core/src/pages/changes.rs` | `ChangeStore` JSON (change inbox & notification watermark) | Yes (`STUDENT_FILES`) |
| `cacheDir` | `logs/app.jsonl`, `logs/app.jsonl.1` | `vmate-core/src/obs.rs` | Structured JSON-lines log (rolls at 1 MB) | No |
| `cacheDir` | `activity.jsonl` | `vmate-core/src/inspector/history.rs` | Finished Activity runs JSON-lines | No |
| `cacheDir` | `guides/<path>`, `guides/<path>.etag` | `vmate-core/src/guides.rs` | Cached help JSON, WebP images & HTTP ETags | No |
| `cacheDir` | `community/<icon>` | `vmate-core/src/community.rs` | Cached community project icons (named by content hash) | No |

## Tests

- `vtop-proto/tests/parsers.rs`: fixture HTML → JSON snapshots and truncated
  pages that must not panic. Fixtures are synthetic or redacted.
- `vtop-analytics/src/` and `vtop-analytics/tests/proptests.rs`: pure academic calculation, planner, diff, wrapped unit tests and property tests (zero I/O, no runtime).
- `vtop-client/src/client/tests.rs`: session reuse against an in-process mock VTOP.
- `convex-client/src/`: wire codec, sync state machine and socket client unit tests.
- `vmate-server/src/`: config parsing and HTTP helper tests.
- `vtop-engine`: the engine routes (session, seal, sign-in with a forwarded or Gmail OTP, MCP cache eviction).
- `vtop-verifier/src/tests.rs`: stateless Burn-After-Proving verifier queue, rate gate, TCP relay, scalar reveal, and verdict recording.
- `vtop-proof/tests/e2e.rs`: pure `Statement::check_plain` / HTTP framing policy tests
  and end-to-end TLS 1.2 P-256 + EMS burn-after-proving tests against `fake::serve`
  (feature `fake-vtop`): wrong scalar, swapped device/challenge binding, non-200 /
  signed-out pages, smuggled headers, `Set-Cookie`, compressed responses, over-cap
  transcripts, and wrong server certificates.
- `vmate-shared/vectors`, `backend/convex/lib/vectors.test.ts`,
  `backend/convex/lib/serverCodes.test.ts`, `mail/src/parse.test.ts`: cross-language golden vectors.
- `vmate-domain/src/`, `vmate-domain/tests/proptests.rs`, and `vmate-domain/tests/arch_tests.rs`: pure domain unit tests (zero I/O, no runtime), property tests over reducers/policies, and mechanical workspace architecture guardrails (forbidding `tokio`/`reqwest`/`axum`/`vmate-server`/`webpki-roots` in `vmate-core`/`vmate-ffi` normal deps, keeping `vtop-analytics` workspace deps to `vtop-proto` only, and enforcing zero `#[cfg(target_os = ...)]` in `vmate-core/src`).
- `vmate-core/src/tests.rs`, `vmate-core/src/sync/tests/`, `vmate-core/src/store/upgrade_tests.rs`, `vmate-core/src/store/corruption_tests.rs` (table-driven corruption matrix across all 9 persisted file types, `InMemoryFs` power-loss crash, `ENOSPC` fault injection, and simulated restarts), `vmate-core/src/vopr_tests.rs` (single-seed deterministic simulation tester `vopr` over 0-thread `Runtime::simulated(ManualClock)`, `InMemoryFs`, `CoreVtopClock`, and fake ports/backend; reproducible via `VOPR_SEED=<u64>`), and `<module>/tests.rs` (`pages/outing/`, `remote/forwarding/`, `remote/account_proof/tests.rs`, ...): the app core; `test_edge.rs` and `test_vtop.rs` are the shared mock edge and mock VTOP.
- `packages/edge-kit/test/` (`bun test`), `backend/` (`bunx vitest run`): accounts,
  devices, mail OTP, account proofs' tickets and verdicts; `mail/` and `proxy/` (`bun run test`).
- `vtop-client/examples/parse_bench.rs`: parser timings on fixtures or raw pages.
