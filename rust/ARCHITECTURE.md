# VTOP code architecture

```
rust/                    15-crate Cargo workspace
├── vtop-proto/          sans-I/O VTOP HTML parsers, page machines, PageSpec, frozen cache/wire types, VITAP_INTERMEDIATE_CA_PEM (assets/sectigo_dv_r36.pem), canonical dates (MONTHS, Weekday, iso_date, IST math), VTOP_HOST/VTOP_ORIGIN/VTOP_OTP_SENDER, gmail parser locked to vmate-shared/vectors/otp_mail.json
├── vtop-analytics/      pure VIT-AP academic calculations & view models (attendance 75% buffers/outlook, timetable/next-class, GPA/grade planner, marks weights, exams, calendar, outings, biometric, course page, profile, wrapped, changes diff); depends only on vtop-proto, optional ffi feature, #![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))], clippy.toml banning I/O/clock; shared by phone and vtop-mcp
├── vtop-client/         VTOP HTTP/session/auth/OTP client + unified transport-agnostic gmail::GmailClient over Transport, async_lock::RwLock in sync.rs, #![forbid(unsafe_code)], optional reqwest feature
├── vtop-tlsn/           TLSNotary proofs of VTOP's /vtop/content (using vtop_proto::http::cookie_pairs and VITAP_INTERMEDIATE_CA_PEM): prover for the app, verifier for vtop-verifier
├── vtop-mcp/            MCP tools served by vtop-engine behind the backend's /mcp, enriched with vtop-analytics (precomputed attendance buffers, GPA, merged timetable slots, outings, etc.)
├── vtop-engine/         the Engine binary: axum service over vmate-server, vtop-client, vtop-mcp and vmate-shared (compress feature), on hawk
├── vtop-verifier/       stateless TLSNotary verifier binary (uses vmate-server; hawk + standby on nest)
├── vmate-server/        server-only shared boilerplate: init_tracing, EnvConfig, bind_dual_stack, shutdown_signal, optional http (healthz, bearer_token); #![forbid(unsafe_code)]; never compiled for Android
├── vmate-shared/        formats shared by app, engine and backend (device_sig, mail_seal, tokens, account, engine, mailbox, wire_page), page_dictionary (optional compress feature for brotli pack/unpack) + golden vectors (device_sig, mail_seal, tokens, engine, server_codes, otp_mail)
├── vm1/                 UDP mode's transport (Noise IK, Reed-Solomon, filesystem-free via StateStore trait, 0 workspace deps), used by the app and vm1-gateway
├── vm1-gateway/         UDP-to-HTTPS relay: vm1 in, vtop-engine's /engine/fetch out; uses vmate-server (no axum); weekly keys (on a Linode in Chennai)
├── convex-client/       standalone typed Convex WebSocket/JSON sync client (0 workspace deps, #![forbid(unsafe_code)], pruned of unused optimistic-update machinery)
├── vmate-domain/        pure app domain (0 I/O/async/clock, clippy.toml-enforced, #![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))], optional ffi feature): modularized into account, activity, biometric_job, dev, forwarding (MailboxState/Progress reducers), gmail, guides, host, now, server, shell, foundations/, pages/, policy/ (including pure ConsentMachine)
├── vmate-core/          OS-neutral app runtime & orchestration (#![forbid(unsafe_code)], 0 FFI, 0 target_os cfg): Core, cache, session, routes, UDP (DirStore over sole store::write_atomic), cohesive otp/ and sync/ behind PageFetcher, ShellHub pushing ShellView (including docs/gmail/forwarding), delta-aware PageWatch pushing PageSnapshot { status, content: Option<PageContent> }, WsHub, teardown, obs.rs; optional proof & udp plugins
└── vmate-ffi/           thin BoltFFI 0.32.1 staticlib split by domain (lib.rs, pages.rs, account.rs, remote.rs, tools.rs, host.rs, android_log.rs): 174 exports with typed action enums, VmateFfi.kt (~1.0 MiB), lauxlib rule, Android LogSink / Perfetto ATrace
packages/edge-kit/       @vmate/edge-kit: zero-dep Web-Standard TypeScript shared by backend/, mail/, proxy/, extension/ (errors.ts, http.ts, mailbox.ts, vtop.ts)
backend/                 self-hosted Convex in front of the Engine (TypeScript, at the repo root; backend/README.md)
mail/ proxy/             the Cloudflare Email Worker and the Proxy route's Worker
deploy/                  alchemy.run.ts: deploys the Engine, the gateway, the verifier and the Workers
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
  Android) — shared server bootstrap and helpers (`init_tracing`, `EnvConfig`,
  `bind_dual_stack`, `shutdown_signal`) plus an optional `http` feature
  (`healthz`, `bearer_token`). Used by `vtop-engine`, `vtop-verifier`, `vtop-mcp`
  (with `http`) and `vm1-gateway` (without `http`, so the gateway stays free of `axum`).
- **`convex-client`** (0 workspace deps, `#![forbid(unsafe_code)]`) — standalone
  runtime-agnostic typed Convex WebSocket/JSON sync client (`wire.rs`, `value.rs`,
  `socket.rs`, `base_client/`, `client.rs`), pruned of unused optimistic-update
  machinery and driven over a caller-supplied socket (`WsHub` in `vmate-core`).

## vtop-client

`#![forbid(unsafe_code)]`.

| Module | Holds |
| --- | --- |
| `client/mod.rs` | `VtopClient`, its builder, `fetch(spec, query)` for every read page, shared response handling, session import/export |
| `client/auth.rs` | password + CAPTCHA login, session validation and restore |
| `client/otp.rs` | security OTP submit, redirect follow-up, resend |
| `client/email_otp.rs` | login that answers the OTP itself, from a code source or Gmail |
| `client/hostel.rs` | outing apply and cancel, and the pass |
| `client/course_page.rs` | the course page's files and the course plan |
| `client/transport.rs` | the `Transport` trait: one hop, no redirects, no cookies |
| `client/http.rs` | the optional `reqwest` client: headers, `vtop_proto::VITAP_INTERMEDIATE_CA_PEM`, timeouts, pool |
| `session.rs` | auth state, CSRF, registration number, resettable cookie jar, `SessionState` |
| `gmail.rs` | unified transport-agnostic `GmailClient` over `Transport` (shared by phone and engine; parser re-exported from `vtop-proto`, locked to `vmate-shared/vectors/otp_mail.json`) |
| `sync.rs` | `async_lock::RwLock` and a timer wheel, with no runtime |

The parsers, page machines, page registry, inputs, types, canonical `dates`
(`MONTHS`, `Weekday`, `iso_date`, IST math), `VTOP_HOST`/`VTOP_ORIGIN`/`VTOP_OTP_SENDER`,
`VITAP_INTERMEDIATE_CA_PEM` (`vtop-proto/assets/sectigo_dv_r36.pem`) and
`VtopError` are `vtop-proto`'s, re-exported here at their paths. `vtop_proto::spec`
lists every read page once as a `PageSpec`: its name and arguments (what the app
sends the engine), its cache file and its machine. `VtopClient::fetch` runs any
of them, and `vtop-engine` serves everything in `spec::each`, so a new read page
is a parser, a machine and a spec.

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
  `account.rs`, `activity.rs`, `biometric_job.rs`, `dev.rs`, `forwarding.rs`
  (pure `MailboxState`/`Progress` reducers), `gmail.rs`, `guides.rs`,
  `host.rs`, `now.rs`, `server.rs`, `shell.rs` (`ShellView`, `shell_boot`),
  `foundations/` (redacting secret newtypes in `secret.rs`, `docs.rs`,
  `session_phase.rs`), `pages/` (`app_files.rs`, `mess_menu.rs`, `nav_tabs.rs`,
  `vtop_assets.rs`), and `policy/` (`route_plan.rs`, pure `ConsentMachine` in
  `consent.rs`, `handover_board.rs`, `otp_autofill.rs`, `page_state.rs` with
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
| `host.rs` | the 4 coarse host ports (`NetPort`, `CookiePort`, `SecretPort`, `SystemPort`) and `WsHub` (routing `u64` WebSocket handles to `convex-client`) |
| `runtime.rs` | instance-owned `smol` executor and `Clock` (`ManualClock` in tests) |
| `session.rs`, `teardown.rs` | sign-in, OTP prompt, re-login, sign-out, `AppPhase` and student teardown |
| `shell.rs` | `ShellHub`, pushing coalesced `ShellView` snapshots (including `docs`, `gmail`, `forwarding`) in version order via `Core::watch_shell` |
| `otp/` | cohesive OTP subsystem: `mod.rs` (shell prompt), `entry.rs` (OTP entry state), `autofill.rs` (Rust auto-fill solver) |
| `sync/` | cohesive scheduling & sync subsystem behind `PageFetcher`: `mod.rs`, delta-aware `watch.rs` (`PageWatch`, `ROWS`, pushing `PageSnapshot { status, content: Option<PageContent> }`), `flight.rs` (fetch queue), `sweep.rs` (open-app sweep), `freshness.rs`, `activity.rs`, `health.rs`, `tries.rs` |
| `pages/` | one file per feature (`attendance.rs`, `timetable.rs`, `marks.rs`, `exams.rs`, `outing.rs`, ...) plus `changes.rs`, `gmail.rs`, `biometric_job.rs`, `wrapped.rs` |
| `remote/` | `backend.rs` (+ `backend/{rpc,auth,identity,live}.rs` over `convex-client`), `edge.rs`, `route.rs` (+ `route/batch.rs`), `udp.rs`, `plugins.rs` (`IdentityProver` under feature `proof`, `UdpRoute` + `DirStore` over sole `store::write_atomic` under feature `udp`), `consent.rs`, `regno.rs`, `account_proof.rs`, `keys.rs`, `handover.rs`, `forwarding.rs`, `server.rs` |
| `store.rs` (+ `store/`) | sole crash-safe atomic write (`store::write_atomic`), JSON file I/O, `account.rs`, `decoded.rs` (4 MB LRU decoded copies) and `cookies.rs` (shared cookie store) |
| top level | `transport.rs`, `device.rs`, `dev.rs`, `demo.rs`, `docs.rs`, `gmail.rs`, `guides.rs`, `mess_menu.rs`, `now.rs`, `settings.rs`, `semester_choice.rs`, `assistant.rs`, `inspector.rs`, `events.rs`, `obs.rs` (OS-neutral `tracing` + `LogSink`), `vtop_recent.rs`, `web.rs`, `macros.rs` (`signed_in!`) |

- **`vmate-ffi`** — thin BoltFFI 0.32.1 `staticlib` (`crate-type = ["staticlib"]`,
  `rust/boltffi.toml` + `rust/boltffi.dev.toml`, JNI via NDK clang
  `jni_glue.c`, zero JNA, Swift-ready, ProGuard JNI keep rules in
  `app/proguard-rules.pro`). Follows the `lauxlib` rule: calls only
  `vmate-core`'s public API. Split by domain (`lib.rs`, `pages.rs`,
  `account.rs`, `remote.rs`, `tools.rs`, `host.rs`, `android_log.rs`): 174
  exports (flow id first, async exports wrapped in `catch_unwind`) with typed
  action enums (`DocAction`, `DownloadAction`, `DevAction`, `ForwardingAction`,
  `KeyAction`, `ServerAction`, `OutingAction`, `ChangesAction`), `VmateFfi.kt`
  (~1.0 MiB), bridges for the 4 host ports and listeners (`host.rs`), and
  Android logcat + Perfetto `ATrace` via `LogSink` (`android_log.rs`).

`mise run rust-android` runs `boltffi pack android --release --deny-skipped`
(with `-Zbuild-std`, `-Zfmt-debug=shallow`, `export_c_symbols = false`,
`-landroid -Wl,--icf=all -Wl,-s -Wl,-z,max-page-size=16384`) to build
`libvmate_ffi.so` for `arm64-v8a` and `armeabi-v7a` into `app/jniLibs/` and
copies the generated Kotlin bindings to `core/src/vitapmate/core/VmateFfi.kt`.
`mise run rust-android-dev` builds `arm64-v8a` only via `rust/boltffi.dev.toml`
without full LTO or `-Zbuild-std`.

- **Pages.** A feature's `fetch_x` calls `Core::fetch(&spec::X, ...)`,
  which fetches the page for the picked semester and saves it at
  `pages/<semester>/<spec file>`; `Core::page` fetches one without saving.
  Both ask the route first (the server or UDP) and fall back to
  `VtopClient::fetch` on the phone. `cached_x` reads the saved copy with
  `read_page`.
- **Decoded copies** (`vmate-core/src/store/decoded.rs`). The semester list, the pick and every
  page stay decoded in memory after the first read, keyed by path and
  type, so screens that read the same page many times parse it once. A
  copy is used only while the file's length, modified time and inode are
  what they were when it was read; a write drops it, and sign-out,
  another student, Developer's clears and a forgotten pick drop what they
  remove. At most 4 MB of JSON is kept per core (on `Shared`, so a core's
  budget and clears are its own), the least recently used going first.
- **Route policy** (`vmate-domain/src/policy/route_plan.rs`). Which route to try, the 5-minute
  skips and the steps of a server fetch (consent, the fetch, one sign-in
  again) are pure: no I/O and no clock, the caller passes `now`.
  `vmate-core/src/remote/route.rs` runs its steps on the core's plan.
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
  with Android 14+'s `HttpEngine`, which speaks HTTP/3 to the edge), Convex and proof
  WebSockets, and UDP (`AndroidUdp.kt`), passing sockets across FFI as opaque `u64`
  handle IDs (`WsHub` receives Convex events through `Core::ws_on_open`, `ws_on_text`,
  `ws_on_closed`). The server builds `vtop-client` with its `reqwest` feature. The app
  build has no `tokio`: BoltFFI's async calls run on Kotlin's polling, `vmate-core`
  runs background tasks on `smol`, and `vtop_client::sync` provides `async_lock::RwLock`
  and the timer wheel the client needs. Downloads go straight to a file.
- **Cookies.** Rust's `CookieStore` reads and writes Android's `CookieManager`
  through `CookiePort` (`VtopCookies.kt`), so the web view and Rust share one session.
- **Routes** (`vmate-core/src/remote/route.rs`, Settings → Connection). Direct sends to
  VTOP. Proxy swaps VTOP's origin for the edge's `/vtop/` on each hop
  (`Routed`), so cookies, redirects and the parsers never see the edge. Server
  sends read pages to the edge's `/v1/vtop/fetch` with the phone's session and,
  when it expired, signs in through `/v1/vtop/login`; writes, downloads and the
  web view stay on the phone. Udp sends the same request to the gateway first
  (`vmate-core/src/remote/udp.rs`, gated by feature `udp` behind `UdpRoute` in
  `remote/plugins.rs`, over `NetPort`'s `AndroidUdp.kt`). A route that fails is
  skipped for 5 minutes and the request goes on to Direct. The log line
  `route used` names the route each call took. The open-app sweep sends its
  pages as one batch (`Core::fetch_pages`, `vmate-core/src/remote/route/batch.rs`,
  `/v1/vtop/fetch-batch`), asked about once; on Direct, or a server without
  batches, they are fetched a few at a time on the phone.
- **Cookie consent** (`vmate-core/src/remote/consent.rs`, guarded by
  `vmate-core/clippy.toml` `disallowed-methods`). Every path that sends the
  VTOP session (or the saved password) to our servers calls `consent::allowed`
  first: Proxy, Server and Udp, the server OTP, Connected apps, saving the password,
  mail forwarding and a connected app's session request. Rust owns pending
  prompts, coalescing, timeouts (`TunableKey::CookieAsk`) and background
  cancellation via the pure `ConsentMachine` (`vmate-domain/src/policy/consent.rs`),
  pushing the active prompt in `ShellView::consent` (`ConsentAsk`) for Kotlin
  (`CookieConsentDialog`, `RegnoSheet`, `HandoverSheet` in `features/account/`,
  answering through `Consent.answer` → `Core::consent_answer`): Send, Cancel and
  "Don't ask again" per kind (route, account, handover; kept in `consent.json`,
  dropped on sign-out or another student). Each kind's tick is a switch:
  Connection's "Ask before sending your VTOP cookie" (route) and Connected apps'
  "Ask before handing over your cookie" (handover), through
  `Core::set_cookie_consent` (`remember_cookie_consent` / `forget_cookie_consent`).
  It fails closed: no shell watching, an empty flow, the app not shown or a
  background flow (`flow(name, unattended = true)`: the open-app sweep and
  background sync) is a no, except a route send with the route's tick, so
  background runs follow the chosen route. A no on a route fetches Direct
  without the 5-minute skip; elsewhere it is `ConsentDenied`. Calls nobody
  started (the semester push) never ask and send only with the tick. A session
  request while the app is away only posts a notification; tapping it opens the
  app and asks. Each request's lifecycle (notified, answering, done) is pure
  Rust (`vmate-domain/src/policy/handover_board.rs`); `vmate-core/src/remote/handover.rs`
  drives it, emitting handover status events on `AppEvents`, Kotlin's
  `Push.handover` posts or cancels the notification as its effects say, and
  `Core::answer_handover` sends one answer within the deadline.
- **Registration number** (`vmate-core/src/remote/regno.rs`). A server identity names
  the student, so none is taken until they said Share on the "Share your registration
  number?" sheet (Kotlin's `RegnoSheet` rendering `ShellView::consent`). The answer
  (Unasked, Shared, Declined) is kept per student in `regno_sharing.json`; a sign-out or
  another student empties it but keeps the file, and an install with no file (from before
  the question) counts each student it holds a refresh token or forwarding
  address for as Shared. `take_identity` checks it first (`Core::regno_allowed`): until
  Shared there is no proof, no refresh, no push token sent and no server route
  (`ServerFetch::start` goes Direct, nothing skipped), and calls fail `RegnoNotShared`.
  A flow with the student on screen that needs the identity (`ask` true) shows the sheet;
  "Not now" holds for the rest of that flow. Background runs never ask. After a sign-in
  the app asks once (`RegnoAsk::FirstTime`), picking Server or UDP asks again
  (`ForFeature`), and Account's "Share registration number" switches it; turning it off drops the JWT
  and refresh token here, goes back to Direct and signs this install out of the server
  (`auth:signOut` with the refresh token, so its chain is revoked and it leaves the
  forwarding address, kept here to rejoin). Offline, the token waits in
  `server_last_student.json` (`KeptSignOut`, as a switch or an offline Server sign-out
  does) and goes at the next call that reaches the server, before any new identity. The
  account, its address and keys stay (Account's "Delete server account" deletes those,
  and sets the answer to Declined and the route to Direct, so no new account is made
  unasked). The demo account is always Shared.
- **Background proof** (`Core::prove_in_background`, Kotlin's
  `AppCore.proveInBackground`, an unattended flow). An install with no
  refresh token gets its identity from the account proof below, so the
  session never goes and no consent is asked; any other call nobody started
  (`ask` false) never proves and stays `ConsentDenied`. After a sign-in and
  at each open signed in, while the install has no refresh token, it proves
  so the identity is there before Connected apps, forwarding or a server
  route needs it. It runs only on an unmetered network or a validated one
  that isn't mobile data (Developer's "Background proof on mobile data"
  allows that), gives up after "Background proof timeout" (90 s) and tries
  again at the next open, and holds the identity's turn, so a call started
  meanwhile waits for its JWT instead of proving again. Saving the password:
  asked, Connected apps' "Save your password on the server?" dialog is the
  consent; unasked, it needs a remembered `Account` yes.
- **Account proof** (`vmate-core/src/remote/account_proof.rs`, gated by feature
  `proof` behind `IdentityProver` in `remote/plugins.rs`, `vtop-tlsn`,
  `vtop-verifier`, API.md "Account proof"). The phone proves its regno with TLSNotary in
  proxy mode: `POST /v1/account/prove/start` gives a single-use challenge
  (2 minutes, kept in the install's `Device` object), then the phone opens
  the signed WebSocket `GET /v1/account/prove?challenge=`. The edge uses
  the challenge up and relays binary messages to `vtop-verifier`'s
  `/engine/proof?device=&challenge=` (`VERIFIER_TOKEN`, at most 4 at once).
  The verifier dials VTOP itself and relays the phone's TLS to it; the phone
  sends one fixed `GET /vtop/content?n=<binding>`, binding =
  `hex(SHA-256("vitapmate-tlsn-v1:" + challenge + ":" + device))[..32]`,
  revealing all of it but the 32-hex-digit `JSESSIONID`, and reveals the
  response's head and the page the template covers, regno included (never a
  whole direction, and it reads to the end, capped at 1 MB). The verifier holds both to the template
  (`vtop-tlsn/assets/content.tmpl`, matched from body byte 0, strict
  framing, no `Set-Cookie`), checks the server name, the binding and the
  caps (16 MB prover I/O, 1 MB server I/O, reveal 4 KB sent, 16 KB
  received) and sends its verdict (regno, owner hash) as the last text
  message; the edge mints the token as after a cookie check and sends the
  phone `{ accountToken, expiresAt, registrationNumber }`. Kotlin carries
  the socket over `NetPort` (`proof_ws_*` handle IDs) and supplies system CAs
  through `SystemPort::trust_roots` alongside `vtop_proto::VITAP_INTERMEDIATE_CA_PEM`.
  `tlsn`'s sessions end on its mux's close handshake, not on EOF, and it does not
  always flush, so both ends' pipe sinks are channels drained by a writer
  loop (`vtop_tlsn::session::Pipe`); the phone's writer joins what the
  prover queued meanwhile into one message of at most 64 KiB, so a proof
  is a few hundred frames, not a thousand. The phone checks VTOP's session
  (`verify_session`, signing in again when it expired) while it gets the
  ticket and opens the socket. The verifier may queue a socket for up to a
  minute before it starts (pinging, sending nothing), so the prover's own
  limit is `PROVER_TIMEOUT` (150 s), the socket's idle timeout 90 s, and a
  proof someone started has 150 s from the ticket to the verdict. Each
  proof logs one "proof timings" line (ms per step: verify_session,
  prove_start, ws_open, tlsn_setup, tls, zk_prove, close; messages and
  bytes each way), and "server identity" has `auth:token`'s `token_ms`.
  The crypto crates (tlsn, mpz, aes, sha2, blake3, the curves) build at
  opt-level 3 in the release profile; the rest of the .so stays at "z".

The edge also serves `POST /v1/app/status` (signed by the phone, with the
registration number, no VTOP cookies): the sealed session's and password's ages,
when VTOP last rejected the password, the forwarding address, the phone count,
the last 10 sign-ins and each key's last 10 uses (extension or MCP, from the
`x-vtop-client` header), for older apps. The app reads `account:view` instead, once, into
`ServerAccount` and `ServerStorage` (`vmate-core/src/remote/server.rs`): storage for connected
apps is off by default (`settings.cacheSession`); on, the server keeps the sessions phones hand
over (`SessionOnly`), and with a saved password it signs in by itself (`OfflineSignIn`, with
its `VaultOptions`). Turning it off deletes both on the server. Account shows the link and
the phones, Connected apps the storage and `account:signIns`, the OTP sheet `mail:devices`
and Developer `devices:info`. `/healthz` reports
`version` and `colo`.

MCP clients (Claude and others) connect to `/mcp` with OAuth (`backend/convex/
oauth.ts`): `/mcp` answers 401 with the metadata URL, the client registers and
opens `/authorize`, which shows a pairing code and QR. The student scans it in
Connected apps → Pair a browser; the app makes an access key with that
`pairCode`, named after the client, and `/token` hands the client that key.

## UDP mode

```
phone ──UDP (vm1)──► vm1-gateway ──HTTP──► vtop-engine /engine/fetch ──► VTOP
             (hawk, Chennai: the same compose, over NetBird)
```

The app's Udp route sends read pages over UDP, for slow, lossy networks.
Sign-in and changes to VTOP stay on HTTPS. The client gives up after 5 s
without any answer from the gateway (longer on a slow link it has measured) and
after 30 s in all, and the route then falls back to HTTPS for five minutes.
Where the gateway is and its keys come from the edge (`GET /v1/udp`); the app
keeps them for 6 hours, or until the gateway says it has another key.

- **Why not QUIC or TLS.** At 1 kbit/s a TLS handshake (~5 KB of
  certificates) takes about 40 s, and QUIC pads its first packets to 1200
  bytes. Measured on netem (100 ms each way): a 300-byte page at 1 kbit/s
  took 40 s over TLS/TCP and about 4 s on a saved UDP session; a 2 KB page
  at 8 kbit/s with 30% loss took 18 s against about 3 s.
- **Transport** (`vm1`): Noise IK with the gateway's key from the
  edge, the request inside message 1 (one round trip). Later packets use
  the split keys with an explicit counter, so sessions survive restarts; the
  client saves the end of a 1024-counter block before using it. `vm1` itself
  touches no filesystem (0 workspace deps), delegating persistence and slot
  locks to its `StateStore` trait (`DirStore` in `vmate-core/src/remote/plugins.rs`
  writes keys through `store::write_atomic` and locks `session.N` files;
  `MemoryStore` in tests). Responses go out as Reed-Solomon
  symbols, paced at the client's measured rate; the client spots losses from
  expected arrival times and asks for fresh symbols. Rate, round trip and
  loss are kept per network.
- **Gateway** (`vm1-gateway`): no VTOP logic. It calls `/engine/fetch`
  (`/engine/fetch-batch` for a batch, and the `/engine/vtop-login*` routes) with `GATEWAY_TOKEN`, returning
  the answer byte for byte. It keeps each device's VTOP session for six
  hours so requests carry an 8-byte hash instead of the cookies
  (`vmate_shared::wire_page`).
- **Keys** (`vm1-gateway/src/keys.rs`): the gateway makes its own key pair
  every Monday 00:00 IST, keeps the one before for a week and deletes
  older ones, in `$GATEWAY_DATA_DIR/udp-keys.json` (owner-only). At start
  and after each rotation it posts
  `{ host, ports, keys: [{ id, publicKey, from, until }] }` (public halves
  only, base64url) to the edge's `POST /internal/udp-keys` with
  `GATEWAY_TOKEN`, retrying with backoff (5 s doubling to 10 min). A
  handshake under an unknown key gets a 5-byte "wrong key" answer, and the
  app asks the edge again.
- **Abuse limits** (no rate limits: a campus shares one IP): message 1
  must be fresh and its timestamp unseen for the device; unproven
  addresses get at most 3x the bytes they sent, and a reset is never
  larger than the packet behind it; at most 4 requests open per session,
  50,000 sessions (the longest idle makes room) and 256 engine calls at once
  (more get "busy" and use HTTPS); sending stops after 30 s of silence.

Internal calls between the edge and the engine carry `Authorization: Bearer
$INTERNAL_TOKEN`. The gateway, on a public VPS, has its own `GATEWAY_TOKEN`:
the engine takes it only on the fetch and sign-in routes, the edge only on
`/internal/udp-keys`, so it can't ask whose a session is or wait for OTPs.

Deploy: `bun run deploy` in `deploy/` (`alchemy.run.ts`), from a laptop; CI deploys
nothing. Convex, the engine and the gateway run on hawk, the Linode `fedora-in-maa`
(172.232.115.40, 2 GB), from one compose, `deploy/hawk/compose.yaml` in `/opt/vmate`;
Convex is served at vmate.aster0.dev. The engine listens on hawk's NetBird address
(`ENGINE_URL` http://100.126.178.2:8090) for Convex and the gateway. Caddy sends `/proof`
to the verifier on hawk (`127.0.0.1:8091`), else to its standby on nest
(`100.126.222.47:8091`); the verifier's one secret is `VERIFIER_TOKEN`, which Convex
holds too (`bunx convex env set VERIFIER_TOKEN`) and the deploy reads from there. The engine and
gateway images are built for x86 on nest and pushed to GHCR. The gateway uses host
networking (UDP 3478-3481), `rust/vps/resolv.conf` as its resolvers and
`~/vitapmate-gateway/data` for the keys. The same deploy updates the mail and proxy
Workers and then the Convex functions.

## Tests

- `vtop-proto/tests/parsers.rs` and `vtop-proto/tests/frozen.rs`: fixture HTML → JSON
  snapshots, truncated pages that must not panic, and frozen release cache snapshots.
  Fixtures are synthetic or redacted.
- `vtop-analytics/src/`: pure academic calculation, planner, diff and wrapped unit tests (zero I/O, no runtime).
- `vtop-client/src/client/tests.rs`: session reuse against an in-process mock VTOP.
- `convex-client/src/`: wire codec, sync state machine and socket client unit tests.
- `vmate-server/src/`: config parsing and HTTP helper tests.
- `vtop-engine`: the engine routes (session, seal, sign-in with a forwarded or Gmail OTP).
- `vtop-verifier/src/tests.rs`: stateless TLSNotary proof verifier queue and relay.
- `vtop-tlsn/tests`: the content policy (`content.rs`) and real tlsn
  sessions against a fake VTOP (`e2e.rs`, feature `fake-vtop`): relays
  swapping the device or challenge, signed out, smuggled headers,
  `Set-Cookie`, planted copies, over-cap reveals, another server.
- `vm1` (`vm1/src/tests.rs`): framing, Reed-Solomon, the loss estimate, and client ↔
  gateway over localhost UDP (30% loss, restarts, replays, two processes).
- `vm1-gateway`: the client through the gateway to a mock engine.
- `vmate-shared/vectors`, `backend/convex/lib/vectors.test.ts`,
  `backend/convex/lib/serverCodes.test.ts`, `mail/src/parse.test.ts`: cross-language golden vectors.
- `vmate-domain/src/`: pure unit tests next to each module (zero I/O, no runtime).
- `vmate-core/src/tests.rs`, `vmate-core/src/sync/tests/`, `vmate-core/src/store/upgrade_tests.rs`, and
  `<module>/tests.rs` (`pages/outing/`, `remote/forwarding/`, ...): the app core;
  `test_edge.rs` and `test_vtop.rs` are the shared mock edge and mock VTOP.
- `packages/edge-kit/test/` (`bun test`), `backend/` (`bunx vitest run`): accounts,
  devices, mail OTP, account proofs' challenges and relay; `mail/` and `proxy/` (`bun run test`).
- `vtop-client/examples/parse_bench.rs`: parser timings on fixtures or raw pages.
