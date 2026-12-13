# Behaviour differences and hardcoded assumptions

Rule: Rune must not guess. Where Kotlin asks Rust core (`vmate-core` / `vmate-domain`) for a rule, a limit or a default, Rune asks the same function. Where Kotlin follows a user setting, Rune follows it too.

## B1. OTP is assumed to be 6 characters
- Rune: the sign-in OTP sheet draws **6 fixed digit boxes** (`screens/login.rs` ≈line 616, `for i in 0..6`) and caps input at `OTP_MAX_LEN = 16` (`screens/login.rs:19`).
- Kotlin: one free text field (`features/login/.../OtpField.kt`), printable ASCII `0x21..0x7E`, length from core `otpCodeMaxLen()` (= `vtop_proto::inputs::OTP_MAX_LEN` = **64**, min `OTP_MIN_LEN` = 4), validity from `otp_code_is_valid`, text switches to `titleMedium` with 1sp spacing once it passes 12 characters, monospace, centred, "Code from email" placeholder, clear button.
- Fix: delete the digit boxes; use `vmate_core::otp::entry::otp_code_max_len()` / `otp_code_is_valid()`; copy `OtpField.kt` exactly.
- VITian backup OTP (`screens/account.rs` ≈line 3083, `max_len(6)`/`take(6)`) **matches** Kotlin (`VitianBackupScreen.kt`, `OTP_LENGTH = 6`). Leave it.

## B2. "Choose your semester" is skipped
- Kotlin: after sign in, core moves the account to `PickingSemester` and the app shows **Choose your semester** (grouped by year, Winter/Fall, `Freshers` rows, Continue). Log: `core.follow_account app phase … phase=PickingSemester`.
- Rune: went straight to the timetable and picked a semester by itself (`state.rs` `sync_real_pages` fetches semesters and picks one).
- Fix: follow the account phase from core like Kotlin (`follow_account`) and show the picker screen.

## B3. Rune forces settings on at first launch
`state.rs` ≈line 947: on first launch Rune turns on **Calculated insights** and **Skip advice** (`SettingChange::CalculatedInsights`, `ShowSkipAdvice`). The comment says "demo", but it runs for real accounts too. That's why Rune's Attendance shows `Don't skip` / `Can skip 2` and a `to spare` box while Kotlin (with *Classes you can skip* off) doesn't.
Fix: remove it; use core defaults.

## B4. The bell opens a different thing
- Kotlin: the bell (`bar.activity`) opens the **Activity bottom sheet**: `Activity · See all`, a `Refresh all — Update all your VTOP pages now` row, running work ("Prove in background", per-page progress), and `Just now` runs. See all → the Activity screen with filters (`All 10`, `Needs a look`, `Yours`, `Background`).
- Rune: the bell (`lib.rs` ≈line 400, `header-changes`) opens the **Changes** screen.
Shot: `shots/bell.png`.

## B5. The third tab is decided by core, not hardcoded
- Kotlin default tabs: `timetable, attendance, mess_or_exams, more` (`shell/.../Nav.kt`). `mess_or_exams` comes from core `Core::now_tab(at)` (`vmate-core/src/now.rs`): **Exams** around a paper today, the **meal name** at meal times when a mess menu is set, else Mess. With no exams and no menu, Kotlin showed **3 tabs** and listed Exams in More.
- Rune: `third_tab_mess` boolean + always an Exams tab (`lib.rs` ≈line 147, `state.rs:448`).
- Fix: use `now_tab` and Kotlin's `available()` filter; re-check it on start, on resume and every minute like `MessOrExams.refresh()`.

## B6. VTOP opens a different screen
- Kotlin: More → VTOP opens the **in-app VTOP browser** (top bar `VTOP · vtop.vitap.ac.in`, search, home, menu).
- Rune: opens a "VTOP Portal" launcher page with Quick links and a Sign-in helper; the More row is labelled "VTOP website" instead of "VTOP".
Shot: `shots/vtop.png`. If Rune can't host a WebView yet, record it as a known gap rather than inventing a different screen.

## B7. Header shows "Syncing…" instead of the date
Rune replaces the date in the top bar with `⟳ Syncing…` (`lib.rs` ≈line 350). Kotlin keeps `Sun, 13 Dec` and shows progress elsewhere.

## B8. OTP auto-fill status isn't read
Settings → OTP auto-fill: Kotlin `Mail forwarding · last OTP 16 min ago` (from `forwarding_status` / `gmail_account`, both called right after sign in). Rune: `Not set up · tap to enable mail forwarding`. Rune isn't loading the forwarding state.

## B9. Login screen extras
Rune shows a `Try demo account · Open VTOP` row under Sign in. The Kotlin release doesn't. Check whether Kotlin gates it (debug only / hidden) and match that.

## B10. Layout scale
Both apps use the same rule: a phone lays out as 412dp wide, within ±15% of its own density, times the Display size setting (`MainActivity.kt` ≈line 116, `lib.rs` ≈line 41). This matches. One difference to check: Kotlin's `Density(fitted, own.fontScale)` keeps the user's font scale, while Rune scales text by `system_text_scale()` on top of zoom. Verify with a large font size on a 360dp phone.

## B11. Things to verify next (not yet compared)
- Back gesture / predictive back on every screen and sheet.
- Pull to refresh and what it refreshes.
- Day chip tap, swipe between days, "Today" button.
- Whether Rune remembers per-page semester choices like Kotlin (Kotlin Grades showed `Fall 2026-27` in primary colour = a per-page override).
- Toasts/snackbars and their wording.
