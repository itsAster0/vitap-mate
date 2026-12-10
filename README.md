<p align="center">
  <img src="assets/icon/icon.png" width="140" alt="vitapmate app icon">
</p>

# vitapmate

vitapmate is an unofficial Android app for VIT-AP students. It pulls your timetable, attendance, marks, grades, exams, outings, course pages and more from VTOP and caches them on your phone, so everything opens straight away—even without a network—and refreshes quietly in the background.

vitapmate is built by students and is independent of VIT-AP University. More at [aster0.dev/vitapmate](https://aster0.dev/vitapmate).

## Install

- **APK (Android)**: download `vitapmate.apk` from the [nightly release](https://github.com/itsAster0/vitap-mate/releases/tag/nightly) (`vitapmate-32bit.apk` for phones running 32-bit Android) and open it on your phone. Every push to `main` rebuilds it.
- **IPA (iOS)**: download the unsigned `vitapmate.ipa` (iOS 16+) from the same [nightly release](https://github.com/itsAster0/vitap-mate/releases/tag/nightly) and sideload it via SideStore, AltStore, Sideloadly or TrollStore.
- **Google Play (invite-only)**: [Vitap Mate](https://play.google.com/store/apps/details?id=com.vitap_pal.app) (`com.vitap_pal.app`).

> [!NOTE]
> **About invite-only access**
> vitapmate is a small, independent student project and is not affiliated with VIT-AP University. To keep growth gradual, stay light on VTOP, and keep hosted server usage manageable, the Google Play release and hosted server features (`vmate.aster0.dev`) are invite-only and may remain limited over time.
>
> The source code is public under the MIT license if you want to inspect how it works, build from source, or self-host the backend (configurable in **Settings → Advanced → Server URL**). For Play Store or hosted server access, you can request an invite via the Discord server linked in the app.

Requires an ARM phone running Android 9 (API 28) or newer.

## What's in the app

### Classes & attendance

- **Timetable**: today's classes with room, faculty, attendance and a live countdown, a swipeable multi-week strip, a 2D weekly grid with a live time line, day-order overrides, Lab FAT markers and clash indicators.
- **Attendance**: per-course percentages, classes VTOP hasn't posted yet, a monthly class calendar with Present / OD / Absent / unposted markers, streaks and full class history.
- **Calculated insights (opt-in)**: VTOP pages show verbatim VTOP data by default. Turning on **Calculated insights** in **Settings → Numbers & insights** (or during setup) unlocks weighted totals, GPAs, projections, the 75% attendance calculator (with pending OD and exam/semester-end targets) and **Plan days**, which lets you pick days to skip or attend and see where every course lands.
- **Course pages**: enrolled section auto-selected with a section switcher, lecture plans (filterable to lectures with files), syllabus, Excel course plans and bulk material downloads saved directly to your chosen folder.

### Exams, marks & grades

- **Exams**: chronological exam schedule grouped by exam type (`CAT-I`, `CAT-II`, `FAT`) with countdowns, venues, seats, reporting times and study-gap rows.
- **Marks**: every assessment per course with weighted totals, remaining weightage and re-evaluation handling.
- **Grades**: semester grades with VTOP's official cut-off ranges and mark breakdowns, full grade history with CGPA trend and grade distribution, and a **CGPA planner** that works out the semester GPA you need for a target CGPA.
- **Other semesters on the spot**: Exams, Marks, Grades and Calendar let you peek at another semester from under the page title without changing the app's active semester.

### Campus, mess & docs

- **Academic calendar**: holidays, exam days, Lab FATs, changed day orders and remaining class days.
- **Outings**: apply for **General**, **Vacation** (up to 30 days ahead, no 24 h notice) and **Weekend** outings, cancel pending requests and open the official PDF pass. A write is shown as done only after VTOP confirms it.
- **Biometric**: day-by-day campus and hostel entry/exit timeline with a quick date bar and calendar picker.
- **Mess menu**: share or import your hostel's `.xlsx`, `.xls`, `.ods`, PDF or image menu from any app, preview it, pick your mess (Regular / Special / Veg), customize meal timings and get a heads-up when the month's menu is about to end.
- **Docs**: offline library for downloaded course files, outing passes, saved images and imported files, with built-in PDF, image, spreadsheet (with in-sheet search) and text viewers.
- **Profile, mentor & in-app VTOP**: your student profile and proctor details/messages, plus a full signed-in VTOP browser (with page search, dark mode, compact view and desktop mode) for pages the app doesn't cover natively.

### Widgets, notifications & Android features

- **Change inbox & background sync**: periodic background sync (`3 h`, `6 h`, `12 h` or `Daily`) with per-category Android notification channels, and a **Changes** inbox with urgent spotlights and before → after pills across attendance, marks, timetable, exams, grades, outings, course files and calendar.
- **OTP auto-fill**: reads VTOP's sign-in codes (both 6-digit and alphanumeric/symbol codes) either from your college Gmail using your own Google Cloud OAuth key (**Recommended**) or through a guided 3-step mail forwarding address.
- **Four home-screen & lock-screen widgets**: **Timetable**, **Attendance** (most at-risk courses first), **Exams** (next paper countdown) and **Mess menu** (meal on now or next), plus launcher shortcuts and five selectable app icons.
- **Live updates (Android 16+)**: ongoing lock-screen and status-bar progress for your current class, exam-day countdowns (with venue and seat) and outing request status, with red/amber attendance risk styling on Android 17.
- **In class mode & Quick Settings tile**: turns on Do Not Disturb automatically during classes and exams, toggleable from a Quick Settings tile that also shows your next class.
- **Phone calendar sync**: puts the next two weeks of classes, upcoming exams and academic calendar holidays into a local `Vitap Mate` calendar so they show up in Google Calendar, on watches and in At a Glance.
- **Assistant support (Android 16+)**: opt-in offline Android AppFunctions so assistants like Gemini can read your cached timetable, attendance plan, exams, marks, grades, outings, calendar and mess menu.
- **PDF export & print**: long-press your avatar button on Timetable or Grades to share or print a formatted PDF.
- **Semester Wrapped**: after a semester's classes end, **More** opens an interactive recap of the semester (attendance mosaic, streaks, GPA journey, outings, campus times, unsealable title and receipt view) that you can export as a story or wallpaper with switches to hide grades, your name or hostel/outings.
- **Customizable nav bar**: reorder up to 5 tabs, drag/scrub across the floating bar to switch, or add the smart **Mess or exams** tab that switches to Exams right before a paper.

## Browser extension & AI assistants

### Browser extension (Chrome & Firefox)

The vitapmate browser extension signs you into VTOP on desktop using your phone's session—no CAPTCHA, no typing OTPs, and the extension never sees your password. It also adds a sign-in button directly on VTOP's login page and can sign you back in when VTOP times out.

Pair it from **More → Connected apps → Pair an app** (or **Settings → Calendar & apps → Connected apps**). Using the hosted `vmate.aster0.dev` server requires an invite, or you can self-host via **Settings → Advanced → Server URL**. Download the latest Chrome `.zip` and signed Firefox `.xpi` from the [extension-latest release](https://github.com/itsAster0/vitap-mate/releases/tag/extension-latest).

### AI assistants (MCP)

Claude and other MCP-compatible assistants can connect to `https://vmate.aster0.dev/mcp` over OAuth 2.1 (with QR pairing in **Connected apps**) or with a manual access key. The MCP server exposes 29 tools covering your VTOP data with precomputed analytics (75% buffers, merged lab slots, weighted marks, GPA/CGPA, lecture plans, passes) plus 5 prompts (`weekly-briefing`, `can-i-skip`, `marks-needed`, `exam-prep`, `apply-outing`).

Permissions are per key: applying/cancelling outings (with mandatory two-step confirmation) and reading a raw VTOP session (`get_session`) are **off by default** until you enable them for a specific key.

## First run

1. Open the app and sign in with your VTOP username and password (Android's password manager is supported).
2. Pick your current semester and wait for the initial refresh.
3. Choose what you want in onboarding—or adjust **Calculated insights**, **OTP auto-fill**, **Notifications & updates** and **Connected apps** later in **Settings**.

Want to try the app without a VTOP login? Sign in with the built-in demo account: username `DEMO2026`, password `vitapmate-demo`. It loads sample data without talking to VTOP.

## Privacy & your data

By default, everything stays between your phone and VTOP:

- **Direct by default**: the app connects straight to `vtop.vitap.ac.in`, parses pages on your phone and caches them locally.
- **Sealed on-device secrets**: your VTOP password and Gmail OAuth credentials are sealed with the Android Keystore (`AES-GCM`), and cloud backups / device transfers only include `settings.xml`—never passwords, keys, cookies or cached pages.
- **Explicit opt-in for server features**: the vitapmate server (`vmate.aster0.dev`) is only used when you opt into Data saver (compressing proxy), mail forwarding, push notifications, help guides or Connected apps. The app asks before sharing your registration number or sending a VTOP cookie off the phone.
- **No live cookie for account verification**: proving which student you are to the server uses a Burn-After-Proving TLS 1.2 proof that logs out and burns the proven VTOP session before revealing the ephemeral key.
- **Server storage is off by default**: Connected apps ask your phone on demand unless you explicitly turn on offline session caching or the encrypted password vault. **Settings → Your account** and **Connected apps** show everything the server holds and let you clear or delete it immediately.
- **Local logs**: logs redact secret fields automatically and stay on your phone unless you export them from Developer options.

For the full threat model, cryptography details and reporting instructions, see [SECURITY.md](SECURITY.md).

## Architecture & development

The app follows a clear split: **Rust is the app; Kotlin is the shell.**

- **Android UI (`app/`, `core/`, `design/`, `widgets/`, `features/*`)**: Kotlin + Compose Multiplatform, built with the Kotlin Toolchain (`./kotlin`, no Gradle). Every screen is an isolated module under `features/<name>/`.
- **Rust core (`rust/`, 13 crates)**: VTOP HTML parsers and `PageSpec` (`vtop-proto`), pure academic analytics shared with MCP (`vtop-analytics`), VTOP/Gmail HTTP client (`vtop-client`), Burn-After-Proving TLS 1.2 prover & verifier (`vtop-proof`, `vtop-verifier`), pure domain state machines (`vmate-domain`), OS-neutral runtime/cache/sync/OTP/consent orchestration (`vmate-core`), and a thin BoltFFI 0.32.1 JNI bridge (`vmate-ffi`).
- **Server & companion pieces**: self-hosted Convex backend (`backend/`), server engine & MCP (`rust/vtop-engine`, `rust/vtop-mcp`), Cloudflare Email & Proxy Workers (`mail/`, `proxy/`), shared TypeScript helpers (`packages/edge-kit/`), Alchemy deploy stack (`deploy/`), and the Svelte browser extension (`extension/`).

Read [rust/ARCHITECTURE.md](rust/ARCHITECTURE.md), [backend/README.md](backend/README.md) and [backend/API.md](backend/API.md) for the full design.

### Prerequisites

- [mise](https://mise.jdx.dev) — installs Java, the Kotlin Toolchain, Bun and Ruby at the versions in `mise.toml`
- Rust via `rustup` — automatically picks up the pinned nightly and `rust-src` from `rust/rust-toolchain.toml`
- Android SDK and NDK (r28c in CI)

### Build & run

```bash
mise install
mise run setup          # installs boltffi_cli 0.32.1 if missing, builds arm64 libvmate_ffi.so + VmateFfi.kt
./kotlin build
./kotlin test
./kotlin run -d emulator-5554
```

Debug builds are signed with the default debug key and work without Firebase secrets or a release keystore.

- After changing Rust app crates (`vtop-analytics`, `vmate-domain`, `vmate-core`, `vmate-ffi`), run `mise run rust-android-dev` for fast arm64 iteration, or `mise run rust-android` for both `arm64-v8a` and `armeabi-v7a` with full LTO.
- Run `mise run check-changed` to run checks only for files you modified, or `mise run check` for the full CI suite (`check-rust`, `check-kotlin`, `check-edge-kit`, `check-backend`, `check-workers`, `check-deploy`, `check-ext`). Run `mise tasks` to list everything else.

### CI workflows

| Workflow | Trigger | What it does |
|---|---|---|
| **App Build** | push to `main`, PRs (app paths) | runs `detekt`, builds Rust + Android app and tests on Linux, builds Rust + iOS app and tests on `macos-26`; publishes signed 64-bit & 32-bit APKs and unsigned iOS IPA to `nightly` on `main` |
| **Rust Check** | push to `main`, PRs touching `rust/` | `cargo fmt --check`, `--no-default-features` isolation checks, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (unit, property, snapshot, corruption matrix, `vopr` deterministic simulation, architecture guardrails), `cargo deny check`, and parser fuzzer build |
| **Server Check** | push to `main`, PRs touching `packages/edge-kit/`, `backend/`, `mail/`, `proxy/`, `deploy/`, or shared vectors | type checks and tests `edge-kit`, Convex backend, mail/proxy Workers and deploy stack |
| **Extension Build** | push to `main`, PRs touching `extension/` or `packages/edge-kit/` | checks, tests and packages Chrome `.zip` and Firefox `.xpi`; signs and updates `extension-latest` on `main` |
| **Actions Check** | push to `main`, PRs touching `.github/workflows/` | audits GitHub Actions workflows with `zizmor` |
| **App Release** | `v*` tag or manual dispatch | clean (no-cache) build of signed 64-bit + 32-bit AAB and upload to Google Play's internal track |

## Troubleshooting

**Android refuses to install the nightly APK**  
Allow installs from your browser or file manager when prompted. If Android reports a package conflict with an existing copy, the installed app was signed with a different key (for example, switching between Google Play and another build). Uninstalling the existing copy resolves it, though it also clears local cached data.

**Gmail OTP auto-fill stops working after a week**  
A Google Cloud OAuth project left in *Testing* status issues refresh tokens that expire after 7 days. Reconnect Gmail in **Settings → OTP auto-fill** (or publish your personal OAuth app if you prefer not to reconnect weekly).

**VTOP feels slow or times out on campus/mobile data**  
Try **Settings → Advanced → How the app reaches VTOP** and switch between **Direct** and **Data saver** (which compresses VTOP's HTML ~6× via a stateless Worker and automatically falls back to Direct for 5 minutes if it fails).

## Contributing & security

- See [CONTRIBUTING.md](CONTRIBUTING.md) if you want to report a bug, fix a VTOP parser or open a pull request.
- See [SECURITY.md](SECURITY.md) to report a security issue privately or inspect the security model in detail.

## License

MIT — see [LICENSE](LICENSE).
