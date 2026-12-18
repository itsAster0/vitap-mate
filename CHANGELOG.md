# Changelog

All notable user-facing changes to Vitap Mate live here.
Append user-facing bullets under `[Unreleased]`; run `mise run release-prep` (auto `YY.M.N` / `YYMMDDbb`, or `--bump` to bump only the build code) to update `app/module.yaml`, iOS project, Play changelogs, `backend/guides/updates.json`, `guideFiles.ts`, and `fastlane/priorities.json`.

## [Unreleased]

### New

### Improved

### Fixed

## [26.12.8] - 2026-12-18
<!-- release: code=26121804 priority=2 -->

> 26.12.8 lets you manually switch between installed Slot A and Slot B script packs in Settings and fixes active Slot A labeling when both slots hold OTA packs.

### New
- You can now manually switch between installed Slot A and Slot B script packs from Settings → Advanced → Script packs.

### Fixed
- Fixed an issue in Settings → Advanced → Script packs where active Slot A could be mislabeled as Slot B when both slots held downloaded packs.

## [26.12.7] - 2026-12-18
<!-- release: code=26121803 priority=2 -->

> 26.12.7 fixes Marks card spacing and local semester switching, and ensures app upgrades reseed the built-in script pack cleanly without entering Safe Mode.

### Improved
- Marks now lets you browse another semester locally without changing the app-wide semester, with cleaner card spacing.

### Fixed
- Fixed an app upgrade issue where updating to a newer built-in script pack at the same pack version could trigger Safe Mode instead of cleanly reseeding Slot A.

## [26.12.6] - 2026-12-18
<!-- release: code=26121802 priority=2 -->

> 26.12.6 switches built-in screens to dynamic script-pack routing with automatic native fallback in Safe Mode or when a pack omits a screen.

### Improved
- Built-in screens now activate dynamically from the active script pack without needing an app update, and fall back cleanly to the built-in native screens in Safe Mode or when omitted from a pack.

## [26.12.5] - 2026-12-18
<!-- release: code=26121801 priority=2 -->

> 26.12.5 adds signed over-the-air script packs with A/B slots and rollback, an Advanced Script packs screen with channel switching, and clears resolved urgent alerts from Needs a look.

### New
- Signed over-the-air script packs with A/B slots and instant rollback so VTOP fixes, screens, and themes can update without waiting for a store release.
- Settings → Advanced → Script packs to inspect active A/B slots, pack health, and switch allowed channels (Stable, Preview, Dev).

### Improved
- Updated academic screens and scriptable themes to run on the sandboxed script engine with smoother backgrounds.

### Fixed
- Cleared resolved urgent alerts from Needs a look once fixed.

## [26.12.4] - 2026-12-17
<!-- release: code=26121702 priority=2 -->

> 26.12.4 adds zoom to outing passes, upgrades Faculty search with fuzzy matching and highlights, fixes general and vacation outings after VTOP's UI update, fixes the CGPA Planner, and stops false room/venue change alerts.

### Improved
- Outing passes opened from Outing now support pinch-to-zoom, double-tap zoom, panning, and a re-centre button, with smoother vertical panning across Outing and Docs.
- Faculty search now supports fuzzy matching (typos, initials, and any word order), ranks closer matches first, and highlights matched text like Community projects.

### Fixed
- Fixed general and vacation outing dates, times, and form limits after VTOP redesigned the hostel leave pages.
- Fixed the CGPA Planner so you can delete all courses (including the last one), start with an empty list, and toggle current-semester courses with one tap.
- Scoped the Grades semester picker to the Semester tab so History and Planner no longer show a mismatched semester header.
- Fixed false timetable room and exam venue change alerts caused by spacing or block-name formatting differences.

### Play
• Outing passes opened from Outing can now be pinched, double-tapped, panned, and re-centred, with smoother zooming in Docs too.
• Faculty search now handles typos, initials, and any word order, with Community-style match highlights.
• Fixed general and vacation outing dates, times, and form limits after VTOP's UI update.
• Fixed the CGPA Planner, scoped the Grades semester picker, and stopped false room/venue change alerts.

## [26.12.3] - 2026-12-15
<!-- release: code=26121503 priority=2 -->

> 26.12.3 adds a searchable Faculty directory with cabin, email, research and open hours linked from Timetable, and lets you mark absent classes as OD pending in Attendance.

### New
- Added a searchable Faculty directory in More (filter by name, school, or cached cabin) with cabin, email, research, and weekly open hours, plus direct lookup and copy/email actions inside Timetable class sheets.
- With Calculated insights on, mark absent classes as OD pending in Attendance and see your percentage with the OD beside VTOP's, until VTOP posts it.

## [26.12.2] - 2026-12-15
<!-- release: code=26121501 priority=2 -->

> 26.12.2 adds search, filter and sort chips, and match highlights to Community projects, improves how project links open, and lets Community sections highlight popular and top-upvoted student projects.

### New
- Added a search bar, category filter and sort chips, and matched-text highlights to Community projects.
- Added support for general announcement push notifications.

### Improved
- Community sections can now highlight the most popular and most upvoted student projects automatically.
- Improved Community project link opening while continuing to display the destination site before leaving the app.

### Fixed
- Verified live internet connectivity on VTOP timeouts and connection errors so local Wi-Fi or captive-portal drops are reported as offline instead of blaming VTOP.

### Play
• Added search, category filter & sort chips, and matched-text highlights in Community projects.
• Community sections can now highlight popular and top-upvoted projects automatically, with smoother link opening.
• Added support for general announcement push notifications.
• Fixed VTOP timeout/connection errors to check live internet first so Wi-Fi drops report offline accurately.

## [26.12.1] - 2026-12-13
<!-- release: code=26121303 priority=2 -->

> 26.12.1 redesigns More into a cleaner launcher with a top-bar Changes bell, adds Community projects with student upvotes and an in-app Feedback channel, and fixes background sync retry loops, theme switching crashes, Data saver issues, and VTOP outage detection.

### New
- Added Community projects in More so you can discover apps, websites, and tools made by VIT-AP students, view details, open them straight from the app, and upvote your favourites with your linked account.
- Added an in-app Feedback channel in More and Settings so you can report bugs or share ideas linked to your account, optionally attach app logs, and follow replies live.

### Improved
- Decluttered the More screen: pinned tabs no longer repeat in the grid, Academics and Campus tiles auto-balance without orphan rows, Tools sit as compact rows, and long-pressing any tile pins it straight to the bar.
- Moved Changes to a bell button in the top bar (with an unread count badge), Refresh all into the Activity sheet, and About into Settings plus a minimal footer at the end of More.
- Tapping your profile card in Settings now opens your VTOP Profile and Mentor details, and new installs start with a 4-tab bar (Timetable, Attendance, Mess or exams, More).
- Community and Changes can now be pinned directly in Tabs in the bar.
- Changed the default background sync interval to 12 hours.

### Fixed
- Fixed background sync getting stuck in rapid retry loops on unstable networks.
- Fixed crashes when switching between themes (including Liquid Glass, Theme Studio layers, and light/dark modes).
- Fixed outing date limits and VTOP's own messages going missing with Data saver on.
- Outing requests are never sent twice when the connection drops midway; the app now asks you to check your requests list instead.
- Fixed names and messages occasionally losing spaces or words with Data saver on.
- Fixed VTOP outages being misreported as "No internet connection" when your phone is online and VTOP refuses connections, resets sockets, or times out mid-response, keeping the Offline badge accurate.
- Preserved VTOP outage errors when Data saver falls back to Direct while VTOP is down, instead of blaming Data saver or reporting no internet.
- Updated the in-app VTOP browser to distinguish VTOP outages and timeouts from offline connection errors.

### Play
• Cleaner More screen: pinned tabs stay out of the grid, balanced tiles, compact Tools rows, and long-press to pin.
• Moved Changes to a top-bar bell, Refresh all to Activity, and About to Settings (tap your profile card for VTOP Profile & Mentor).
• Added Community projects with upvotes and an in-app Feedback channel.
• Fixed background sync retry loops (12 h default), theme crashes, Data saver issues, and VTOP outage detection.

## [3.2.8] - 2026-12-11
<!-- release: code=3002805 priority=2 -->

> 3.2.8 keeps OTP prompts out of your way with an actionable dock pill that collapses into a compact pill instead of blocking your screen, adds a redesigned half-sheet with Open Mail and one-tap paste, and keeps cached invite access intact across updates and offline launches.

### Improved
- In-app refreshes (both Auto refresh and manual refresh) now start VTOP OTP verification in a non-blocking dock pill above the navigation bar instead of popping up a full-screen sheet; tapping close collapses it to a small centered pill without cancelling sign-in.
- Redesigned the OTP prompt as a compact half-sheet with Open Mail, one-tap clipboard paste on return, a Not now option that folds back to the compact pill, and a quick link to set up OTP auto-fill.

### Fixed
- Preserved cached invite access across app updates and offline/network or Keystore hiccups so already-admitted students are only gated on an explicit server revocation.
- Fixed Open Mail opening inside Vitap Mate's window instead of launching the mail app in its own window so you can switch right back to paste the OTP.

### Play
In-app refreshes now show VTOP OTP verification in a collapsible dock pill instead of a full-screen sheet, with a compact half-sheet for Open Mail (opening in its own app window), one-tap clipboard paste, and quick auto-fill setup. Fixed cached invite access being lost after updates or transient network/Keystore errors.

## [3.2.7] - 2026-12-09
<!-- release: code=3002700 priority=2 -->

> 3.2.7 cuts mobile data usage by 65–78%+ with smarter sync and caching, redesigns VTOP maintenance notices, status sheets and a unified bottom dock, and makes Gmail OTP publishing optional when Google blocks it.

### Improved
- Cut mobile data usage by 65–78%+ with incremental academic calendar refreshes, tiered background sync cadences, per-kind outing checks, cached course sections, cold-restart cache freshness, and conditional Data saver caching.
- Redesigned maintenance notices, paused-page strips, status sheets, login/update gates, and outing write-pause alerts with live expected-back ETAs and a priority bottom dock so OTP prompts, toasts, and update pills never overlap.
- Updated Gmail OTP auto-fill instructions to mark publishing the Google Cloud project (step 6) as optional, with troubleshooting for blocked publishing and clearer reconnect guidance while in Testing.

### Play
Cut mobile data use by 65–78%+ with incremental calendar refreshes, smarter tiered background sync, cached course sections, and conditional Data saver caching. Redesigned VTOP notices, paused-page cards, status sheets, and a unified bottom dock so OTP prompts, toasts, and update pills never overlap. Updated Gmail OTP setup to make publishing optional when Google blocks it, with clearer reconnect and troubleshooting guidance.

## [3.2.6]
<!-- release: code=3002600 priority=2 -->

> 3.2.6 introduces Theme Studio with six full theme packs, adds optional VITian backup session fallback with expiry prompts, brings pure-black dark styling to all home-screen widgets, speeds up cold startup and refreshes, and fixes timetable credits, live countdowns, and Android 15/16 OEM crashes.

### New
- Theme Studio & six complete theme packs in Settings → Appearance: Liquid Glass, Retro Pixel, Holiday (Xmas & NY), Notebook (Campus Paper & Chalkboard), Nothing (Dot-Matrix), and Cyberpunk (Neon HUD)—each with custom icons, shapes, atmospheres, Light & Dark palettes, tuning sliders, saved mixes, and JSON export/import.
- Optional VITian backup session fallback (in Settings above Notifications and during setup) keeps attendance, timetable, marks, exams, semesters, and mentor refreshing when VTOP is down, with renewal prompts when the session expires and fallback badges in Activity and Inspector.
- Pure-black dark theme setting now applies to all four home-screen widgets (Timetable, Attendance, Exams, and Mess).
- Invite-only access gate for Play Store installs with an instant in-memory Demo preview.
- Live VTOP status notices, collapsible parser-pause banners that keep saved data readable during VTOP changes, and update prompts for both Google Play and sideloaded builds. <!-- since: 3002608 -->

### Improved
- Faster cold startup when VITian backup is enabled by deferring Keystore decryption until after the app opens, plus lighter page refreshes with cached account and access reads and 60-second VITian course caching.
- Eliminated redundant VTOP retries when both VTOP and VITian backup are unreachable.
- Cleaner invite gate and Credits screens with a live Discord invite link, Website, Instagram, and GitHub links, TalkBack accessibility labels, and clearer credential recovery.

### Fixed
- Fixed VTOP timetable parsing for the new Select column and mixed tbody markup, fixed timetable slot credits for embedded project courses, and made live class countdowns and clocks refresh immediately when returning to the app.
- Guarded In class mode and Live updates against missing Android 15 and 16 OEM platform APIs so affected devices no longer crash.
- Fixed invite verification rejecting saved VTOP credentials cleanly with a Sign in again path and auto-recovering after offline verification errors.

## [3.2.5]
<!-- release: code=3002500 priority=2 -->

> 3.2.5 adds Vacation outings, redesigns Activity, Changes, Tabs in the bar and Inspector, updates OTP entry and auto-fill for VTOP's new codes, sharpens change detection, cuts memory use and battery drain, and speeds up VTOP loading.

### New
- Vacation tab in Outing: apply for VTOP's vacation requests up to 30 days ahead with no 24 h notice, cancel pending requests, and open the pass. <!-- since: 3002501 -->

### Improved
- Redesigned Activity screen and sheet with a pinned live card, inline Enter code action while waiting for an OTP, filter chips, folded quiet runs, and a step-by-step waterfall.
- Redesigned Changes screen with a Needs a look spotlight for urgent alerts, category filter chips, structured before-and-after delta pills, and confirmation before clearing.
- Redesigned Tabs in the bar with a live floating navigation bar preview, drag-to-reorder, smart Mess or exams highlight, and Undo on remove or reset.
- Redesigned Inspector and Flow Log with outcome and Kotlin/Rust source filters, duration bars, event timelines, and tap-to-copy log lines.
- OTP auto-fill now lists Gmail first with a Recommended badge.
- Lower RAM usage across the app: VTOP cookies, background sync, and push services initialize only when needed, and caches trim in the background.
- Faster VTOP page parsing and loading, with Timetable opening straight to your classes instead of flashing a loading screen.
- Smoother tab switching and navigation bar scrubbing, while letting LTPO screens step down refresh rate at rest to save battery.
- Account, semester, and OTP controls now sit directly on the main Settings page, with faster account verification and clearer wording across screens.

### Fixed
- Updated OTP entry, submission, Gmail auto-fill, and mail forwarding for VTOP's new alphanumeric and symbol OTP emails (including quoted-printable and HTML entity decoding so codes with =, +, or * stay intact, while keeping 6-digit codes working).
- Fixed marks and outing change detection cross-matching scores or statuses when VTOP inserts new rows, reorders items, or shifts row numbers, and fixed pending warden approvals and declined outings showing the right status.
- Fixed Fetch all live progress showing which page is currently updating.
- Eliminated false change alerts from blank VTOP responses, exam schedule rollovers, and spacing differences.
- Fixed background sync runs attributing change counts to the wrong run in Activity history.
- Hardened VTOP parsers for timetable, course pages, biometric logs, outing times, and hostel passes, and fixed server sign-in timeout handling.
- Restored touch and scroll on screens opened on top of tabs.
- Hardened Firebase startup and timer handling.

## [3.2.4]
<!-- release: code=3002400 priority=2 -->

> 3.2.4 lets you add the mess menu from any app and shows the whole day, groups Settings into six pages, lets Exams, Marks, Grades and Calendar show another semester, and starts a new semester on its first class day.

### New
- Mess is in More: share the menu file to the app from any app, check the preview and pick your mess. The Mess tab shows the whole day, and a card tells you when the month's menu ends.
- Exams, Marks, Grades and Calendar show another semester from the line under the title, without changing the app's semester. Turn it off in Settings → Account & semester.

### Improved
- Settings is grouped into six pages, and Check for changes keeps how often and what to tell you on one page.
- The timetable's date pill follows your swipe between days.

### Fixed
- A new semester starts on its first class day: days before classes begin show no classes.
- Exam times stay right on phones set to another time zone.
- The outing list no longer shuffles when it opens.

## [3.2.3]
<!-- release: code=3002300 priority=2 -->

> 3.2.3 rebuilds Semester Wrapped with new slides, a receipt summary and private sharing, fits it to every screen, shows it whatever your Calculated insights setting, and points to that setting from Attendance, Marks and Grades while it's off.

### New
- Semester Wrapped is rebuilt: a day-by-day attendance grid, your attendance through the semester, whether showing up paid off, your GPA across semesters, a semester mixtape, your FFCS verdict, absences VTOP put down to a missing face scan, and a title you unseal.
- Guess your attendance before the reveal, flip the summary into a receipt, and share a story or wallpaper with grades, your name or hostel and outings hidden.

### Improved
- Semester Wrapped is shorter, with thin slides merged, fits small phones, large screens and bigger text, and shows whatever your Calculated insights setting.
- With Calculated insights off, Attendance, Marks and Grades show a small link to turn them on in Settings.

## [3.2.2]
<!-- release: code=3002291 priority=2 -->

> 3.2.2 shows verbatim VTOP data by default with opt-in Calculated insights, makes mail forwarding setup more dependable end to end, surfaces forwarding warnings in Settings, refreshes the About screen, and fixes a hang when restoring an account.

### New
- Calculated insights (off by default, in Settings → Insights and during setup): VTOP pages show verbatim VTOP data unless you opt in to derived totals, GPAs, projections, cross-page views and calculators after a timed disclaimer. Classes you can skip now sits under Calculated insights.
- Reopen Gmail's confirmation link from step 2 if you left Gmail before tapping Confirm.
- New Gmail confirmations that arrive while forwarding is already on now show in the sheet, where you can confirm or dismiss them.
- Wrong-Gmail confirmations can be ignored so they no longer hold setup back, and Open college Gmail uses Google's account picker when your college address isn't cached yet.
- Settings warns you when you had to type an OTP by hand or when a new Gmail confirmation is waiting.
- Redesigned About screen with links moved out of the More footer.

### Improved
- Gmail links open in Chrome or your default browser instead of the Gmail app, and step 1 notes to turn on Chrome's Desktop site on a phone.
- Copy notes, errors and check feedback now appear inside the mail forwarding sheet instead of behind it, and taps on local actions are never dropped while a check runs.
- Returning from Chrome checks for Gmail's confirmation or filter right away, and the Show me guide keeps its header, caption and zoom bounds tidy on smaller screens.

### Fixed
- A phone joining an address more than 24 hours after confirmation no longer gets stuck on step 1 waiting for an OTP.
- A phone removed from a forwarding address stays removed instead of rejoining on its next check.
- Restoring a saved registration number no longer hangs on start, and sharing stays off until your registration number is known.
- Toggling registration number sharing, deleting the server account or switching accounts refreshes forwarding right away.
- Reconnecting phones show a reconnecting note instead of three ticks and no longer forget the address while waiting to sign in.

## [3.2.1]
<!-- release: code=3002100 priority=3 -->

> 3.2.1 puts the server settings where you use them and shows you which app is asking for your VTOP session, and from where, before you approve it. It also asks before sharing your registration number, seals your saved password with the Android Keystore, and makes OTP sign-in, forwarding and connected apps more dependable.

### New
- Setting up mail forwarding is one list of three steps, each with Gmail's own screens under Show me. Gmail opens in Chrome on your college account, Gmail's confirmation is one tap, and the app warns you if you confirm it from a Gmail that isn't your college one. Turning forwarding off shows how to remove it from Gmail too.
- The Server page is gone: its settings are where you use them. Account has sharing your registration number, linked phones, signing out everywhere and deleting the server account; Connected apps has session handover and storage; Connection asks before the cookie leaves for server routes.
- When a connected app asks for your session, opening the app shows an approve sheet with the key's name and the IP it asked from (new IPs are marked), and a notification follows while your phone signs it in. The extension tells you to open the app instead of waiting for the notification.
- Name a key when you make it or pair a browser or AI app, and rename it any time from the key in Connected apps.
- Store on server, in Connected apps, lets connected apps keep working while your phone is off. It's your choice, and turning it off deletes what the server holds at once.
- Swipe the week strip on the timetable to see next week, or the weeks after.
- The app asks before it shares your registration number with the server, and says what it is used for.
- Your saved VTOP password is sealed with the Android Keystore. If the Keystore fails, the app keeps the password instead of losing it, and tells you when a locked password signs you out.
- Stopping sharing signs the phone out of the server.
- OTP auto-fill shows the phones on your forwarding address, and can delete the address everywhere.
- Forwarding setup is marked done as soon as Gmail's confirmation arrives.
- Connected apps shows a banner while its live connection is failing.
- The browser extension signs you in live and follows each step as it happens, with a redesigned popup, a badge on VTOP, and sign-in again after VTOP signs you out.

### Improved
- Proving who you are runs in the background and takes less time.
- On a weak network, a sign-in to the server that drops halfway no longer makes you prove who you are again.
- Pages that need an OTP wait for the code instead of failing.
- Saved files and settings are written safely, so a crash or a full phone no longer leaves a half-written page, and old leftovers are cleaned up.
- The server keeps you signed in for longer, without proving again.
- Sleeping timers share one thread, which saves a little battery.
- Every screen uses India's date for today.
- Logs leave out secret values.
- Reinstalling no longer brings back an old sign-in; sign in again.
- Account opens without unlocking; the fingerprint or PIN is asked only to show the saved password.
- Each kind of cookie question (server routes, connected apps) can be turned on or off on its own.
- When your phone doesn't answer a connected app in time, the app or extension says so and how to fix it, instead of waiting.

### Fixed
- Moving keys to this phone no longer signs your other phone out.
- A resent OTP shows its own time on the open prompt, and the app looks for mail that arrived after it.
- Submitting or resending an OTP on a server sign-in could hang.
- An expired OTP is recognised, and when VTOP drops an OTP sign-in the app signs in again by itself.
- A wrong saved password no longer asks VTOP again, and signing out while a save was running no longer signs you in again after a restart.
- Switching to another student clears the last student's saved things from the app.
- A request from a connected app is answered once and expires cleanly.
- Connected AI apps like Gemini connect without hitting redirect limits.
- Connection reloads each time you open it.
- A refresh you cancel no longer leaves pages behind, and a page forgotten while it loads isn't saved.
- Docs waits for its list of files instead of showing none, and quick sort picks are saved.
- The Google sign-in is kept when Gmail setup is interrupted.
- Big numbers in Semester Wrapped shrink to fit beside their heading.
- Technical live-update errors stay out of the screen.
- A very large session no longer breaks the slow-connection (UDP) mode.
- Deleting the server account no longer makes a new one on the next start.

## [3.2.0]
<!-- release: code=3002000 priority=5 -->

> 3.2 moves the app to a new server: live updates, OTP forwarding and server fetches share one connection, and the server checks who you are without your VTOP cookie leaving the phone.

### New
- A new server. Live updates, forwarded OTPs and server fetches come over one connection, so they arrive faster and use less battery.
- The server checks which student you are with a signed proof from VTOP, so your VTOP cookie no longer has to leave the phone for it.
- Exact percentages in the attendance calculator.
- A Mess or Exams tab, and picking several files at once in Docs.

### Improved
- Sharper PDFs and a smaller app.
- OTP forwarding picks up the code faster.

### Fixed
- Downloads, links that open the app, the docs viewer and OTP resend.

## [3.1.0]
<!-- release: code=3001010 priority=2 -->

> 3.1 adds Semester Wrapped, calendar sync, new widgets on the home and lock screen, exam live updates and a Quick Settings tile, asks before your VTOP cookie leaves the phone, gives clearer change alerts and loads VTOP pages faster.

### New
- Calendar sync, in Settings: your classes for the next two weeks, your exams with venue and seat, and the academic calendar's holidays and exam days go into a Vitap Mate calendar on your phone, so they show in Google Calendar, on your watch and in At a Glance. Turning it off removes that calendar.
- New widgets: Attendance lists the courses closest to 75% with how many classes you can miss, Exams counts down to your next paper, and Mess menu shows the meal on now or next. They and the timetable widget also work on the lock screen.
- Exam live update: on an exam day, from an hour before, the lock screen counts down to your paper with the venue, seat and reporting time, then to its end.
- On Android 17, a class live update turns red when you can't skip it and amber when you can miss only one or two more.
- A Quick Settings tile turns In class on or off and shows the class on now or next.
- Assistants like Gemini can now read your exams, marks, grades, outing requests, the academic calendar, the mess menu and how many classes you can miss before the next exam, as well as your classes and attendance.
- Semester Wrapped: once a semester's classes are over, the top of More opens a story of that semester. Tap through attendance, your longest streak, the courses you never missed, your room and faculty, marks, GPA and CGPA, outings and campus times, then share any slide or the summary card as an image.
- Close call: the course that came nearest to 75%, with how many classes you had to spare.
- On Duty: how many of your classes were on OD, on how many days, and the course with the most.
- Morning or afternoon person, from when your classes started.
- Full marks and Assessments: the tests you scored full marks in, and every test you took, by kind. Hide grades leaves full marks out of the shared image.
- Exam crunch: your busiest exam week and the most exams in one day.
- Hostel life and On the move, from your biometric punches: time out of the hostel, trips back between classes, floors climbed and rooms. These are worked out from punches, so they can be a little off.
- Hide grades leaves your marks and grades out of the shared image. The story on your phone still shows them.
- Campus times for Wrapped come from VTOP only when you tap Fetch. They load in the background with a notification you can stop.
- Before your VTOP cookie goes to the vitapmate server, the app asks first and says where it goes and what it is used for. Tick Don't ask again for each kind, or turn it back on in Settings.
- Checking your server account no longer sends your VTOP cookie every time. Once VTOP confirms it, this phone stays confirmed for two weeks.
- Connected apps has a button to copy the MCP link, and Make a key by hand for AI apps that take a key instead of signing in.
- After the day's last class, the timetable card shows the day as a track of the classes you had.
- How strongly the app asks you to update now depends on the release: a small pill, Play's update dialog or a full-screen prompt for important fixes.

### Improved
- The timetable widget is rebuilt and follows your wallpaper's colours as before.
- In class uses Android 15's Modes, with its own icon and a description of when it turns on.
- The forwarding guide and these notes now load when you open them and stay saved on your phone, so they can be corrected without an app update.
- OTP auto-fill through a forwarding address matches codes by VTOP's clock and keeps waiting while a code is on its way.
- Outing no longer limits the longest trip to 15 days. VTOP decides what it allows.
- The source code link in About opens the right GitHub page.
- Exams are listed in the order they happen, so a CAT shows before the FAT.
- Background sync also saves the last few days of biometric entries.
- Silence during classes (Settings → In class) also covers exams, from reporting time until each one ends.
- VTOP saves the site's own files on your phone, so pages open faster. Clear saved files is in the VTOP menu.
- Pull to refresh in VTOP reopens the page you're on instead of going back to the start. If your session ran out, the app signs in again and reopens it.
- With OTP auto-fill on, the app asks VTOP for a new code once if the first one expires before it arrives.
- Changes in the bell name the course first and say what happened under it. It also lists outing decisions, new course files and academic calendar changes, and opening a page clears its changes.
- Background sync also checks a pending outing, so you hear when it's decided.
- Tap a class in Timetable to open that course's attendance.
- Course files that Docs can show open in its own viewer.
- The app is smaller and starts with less to load.

### Fixed
- The app could close by itself right after opening.
- The semester sheet and other sheets sometimes ignored every tap.
- Signing in with your device lock works on Android 9.
- Scanning the QR code in Connected apps uses Google's scanner directly.
- The slow-connection (UDP) mode handles a phone clock that's off and retries when needed.
- Downloads, links into the app and OTP resend are more reliable.
- An error inside the app fails only that action instead of closing the app.

## [3.0.0]
<!-- release: code=3000000 priority=2 -->

> vitapmate 3.0 is a new native Android app. It opens faster, scrolls more smoothly and is a smaller download than the old app. Everything the old app had is still here, and your data is still saved on your phone.

### New
- The change inbox, background sync and Fetch all, which refreshes every VTOP page at once.
- Change notifications have a channel for each kind, and a Mark as seen button.
- Attendance calculator with goals, Plan days and the attendance calendar.
- Home-screen widget and launcher shortcuts.
- Live updates, In class mode and app functions for assistants.
- PDFs of the timetable and grade history.
- OTP auto-fill from Gmail or a forwarding address. The app stays awake while you sign in to Google, so it finishes before you come back.
- Connection, in Settings, reaches VTOP directly, through a compressing proxy or through the vitapmate server. If the server is down, the app goes straight to VTOP.
- Connected apps for the browser extension and AI apps. Each key has its own switch for outings, and AI apps can ask for access and you approve it in the app.
- The Server page shows what the server keeps and which phones are linked, and lets you clear or delete it.
- Your VTOP password is saved in the phone's password manager, and your sign-in survives a reinstall.
- A new app icon in five colours, picked in Settings, and a new splash screen.
- Updates from Google Play install inside the app.

### Improved
- Timetable cards put the room and attendance on one line, with a countdown under the times. The timetable also marks Lab FAT days and shows the week ahead.
- Attendance shows classes VTOP hasn't posted yet and days without classes.
- Downloads go through Android's download manager into the folder you pick, under VTOP's file names. Docs lists what's in that folder.
- When a refresh fails, your data stays on screen with the reason and a retry button.
- Activity, in Settings, lists what the app fetched from VTOP.
