<p align="center">
  <img src="assets/icon/icon.png" width="140" alt="vitapmate app icon">
</p>

# vitapmate

vitapmate is an unofficial Android app for VIT-AP students. It reads your timetable, attendance, marks and other pages from VTOP and saves them on the phone, so they open without a network and refresh in the background.

vitapmate is independent of VIT-AP University.

## Install

Install vitapmate from Google Play (`com.vitap_pal.app`), or download `vitapmate.apk` from the [nightly release](https://github.com/itsAster0/vitap-mate/releases/tag/nightly) and open it on the phone (`vitapmate-32bit.apk` on phones running 32-bit Android). A push to `main` rebuilds the nightly. It runs on ARM phones with Android 9 or newer.

## Features

- Timetable by day and week, with a countdown to each class, Lab FAT days and the week ahead
- Attendance by course with a calendar, classes VTOP hasn't posted yet, and a calculator for how many classes you can miss or must attend, with pending OD and a day planner
- Marks, grade history, a GPA and CGPA planner, and the exam schedule with venues and seats
- The academic calendar, your profile and mentor, and your biometric entry history
- Course pages with their files and course plans, and general and weekend outings with the outing pass
- A change inbox, and background sync every 3, 6, 12 or 24 hours that sends a notification when something changes on VTOP
- OTP auto-fill from Gmail with your own Google key, or from a forwarding address
- Docs, with the files in your download folder and the mess menu
- A home-screen widget with the next class and today's timetable, and launcher shortcuts
- Live updates on the lock screen for the class on now and your outing requests, on Android 16 and later
- In class mode, which turns on Do Not Disturb during classes and exams
- Timetable and attendance for assistants through Android's app functions, on Android 16 and later
- The timetable and grade history as a PDF to share or print
- VTOP inside the app, already signed in
- A choice of connection: direct to VTOP or through a compressing proxy. If the proxy fails, the app falls back to VTOP directly.
- Connected apps: the browser extension, paired by QR code, and keys for AI apps over MCP

### Browser extension

The vitapmate extension for Chrome and Firefox signs you in to VTOP in the browser with your phone's session, so you skip the CAPTCHA and the OTP. Pair it from **Settings → Connected apps → Pair a browser**. The latest build is on the [extension-latest release](https://github.com/itsAster0/vitap-mate/releases/tag/extension-latest).

## First run

1. Open the app and enter your VTOP username and password.
2. Pick a semester.
3. Wait for the first refresh to finish.
4. In **Settings**, set up background sync, OTP auto-fill, the connection and connected apps if you want them.

The app keeps your VTOP password and the cached pages on the phone. By default it talks to VTOP directly. It uses the vitapmate server (`vmate.aster0.dev`) only for the proxy connection, mail forwarding, push messages, help guides and connected apps. **Settings → Account** (under **Server**) and **Settings → Connected apps** show what the server keeps and let you delete it.

## Development

The UI is Kotlin with Compose Multiplatform, built with the Kotlin Toolchain (`./kotlin`, no Gradle). Rust (a 13-crate workspace under `rust/`, exposed to Kotlin through BoltFFI in `rust/vmate-ffi`) handles VTOP sign-in, CAPTCHA, parsing, analytics, domain rules and the local cache. The server is self-hosted Convex (`backend/`), two Cloudflare Workers (`mail/`, `proxy/`), the engine (`rust/vtop-engine`) and the Burn-After-Proving verifier (`rust/vtop-verifier`), sharing `packages/edge-kit`; `rust/ARCHITECTURE.md` describes them.

You need:

- [mise](https://mise.jdx.dev), which installs Java, the Kotlin Toolchain, bun and Ruby at the versions in `mise.toml`
- Rust (rustup installs the pinned nightly and `rust-src` in `rust/rust-toolchain.toml`) with the `aarch64-linux-android` and `armv7-linux-androideabi` targets, and `boltffi_cli` (`cargo install boltffi_cli --version 0.32.1 --locked`)
- The Android SDK and NDK

Build the Rust library and its Kotlin bindings, then build the app and run the tests:

```bash
mise install
mise run rust-android
./kotlin build
./kotlin test
```

Run `mise run rust-android` again after you change `rust/vtop-analytics`, `rust/vmate-domain`, `rust/vmate-core` or `rust/vmate-ffi` (`mise run rust-android-dev` builds arm64 only, faster, for an arm64 emulator or phone). `mise run check` runs what CI runs (`check-rust`, `check-kotlin`, `check-edge-kit`, `check-backend`, `check-workers`, `check-deploy`, `check-ext`); `mise tasks` lists the rest. To run the app on an emulator or a connected phone:

```bash
./kotlin run -d emulator-5554
```

The debug key signs debug builds, so you need no keys to build and run the app.

### CI

| Workflow | Runs on | Does |
|---|---|---|
| App Build | push to `main`, PRs | runs detekt, builds and tests the app (`./kotlin test`), then replaces the `nightly` release |
| Rust Check | push to `main`, PRs touching `rust/` | runs `cargo fmt --check`, feature-isolation `cargo check --no-default-features` checks, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (including `vopr` deterministic simulation, corruption matrix, property, and architecture guardrail tests), `cargo deny check`, and builds the parser fuzzer |
| Server Check | push to `main`, PRs touching `packages/edge-kit/`, `backend/`, `mail/`, `proxy/`, `deploy/` or `rust/vmate-shared/vectors/` | runs type checks and tests for `edge-kit`, the backend, the Workers and the deploy |
| Extension Build | push to `main`, PRs touching `packages/edge-kit/` or `extension/` | checks, tests and builds the Chrome zip and Firefox `.xpi`; signs and replaces `extension-latest` on `main` |
| Actions Check | push to `main`, PRs touching `.github/workflows/` | audits workflows with `zizmor` |
| App Release | `v*` tag or manual dispatch | builds the signed AAB (64-bit and 32-bit) and uploads it to the Google Play internal track |

## Troubleshooting

### Android won't install the APK

Allow installs from your browser or file manager when Android asks. If Android reports a conflict with an installed copy, that copy is signed with another key, which can happen with a Play Store copy. Uninstalling it fixes this, but also deletes that copy's saved data.

### Gmail stops filling in the OTP

A Google OAuth project in Testing status issues refresh tokens that expire after seven days. Connect Gmail again from **Settings → OTP auto-fill**.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for how to contribute and [SECURITY.md](SECURITY.md) to report a vulnerability privately.

## License

See [LICENSE](LICENSE).
