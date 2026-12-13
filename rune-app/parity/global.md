# Global differences (every screen)

Measurements are from 540px-wide halves of a 1080px screen (1px ≈ 0.76dp).

## G1. Status bar icons are invisible
Rune draws the clock, signal and battery in **white on the light background**; Kotlin's are dark (`design/.../StatusBarIcons.kt`, `StatusBarIcons(dark)`). Same on the login screen. Rune needs to set light/dark system bar appearance from the theme (and flip it for dark mode and under scrims/sheets like Kotlin).
Shots: every file in `shots/`.

## G2. Content sits ~9dp higher, with tighter gaps
- Top bar row (back arrow, date, bell, avatar): Kotlin y≈54, Rune y≈42.
- Page title (`Settings`, `Outing`, …): Kotlin y≈104, Rune y≈86.
- Title → first control: Kotlin ≈55px, Rune ≈46px.
Kotlin's top padding comes from `shell/src/vitapmate/Page.kt` (`contentWindowInsets = statusBars ∪ displayCutout`) plus the scaffold's top bar height. Check Rune's `safe_top` use in `lib.rs` (≈line 63) and its top bar/title spacing against `Page.kt` / `PageScaffold`.
Shots: `settings.png`, `profile.png`, `outing.png`, `calendar.png`, `grades.png`.

## G3. Body and small text is ~5% wider
Large titles match (`Sun, 13 Dec` is 92px in both). Body/small text doesn't:
- `VTOP sign-in, account sync and linked` → Kotlin 236px, Rune 248px.
- `Foundations for Data Analytics` fits on one line in Kotlin and wraps in Rune.
- Holiday subtitle `…CAT-I starts Mon 25 Jan` fits in Kotlin and is cut to `…Mon 25…` in Rune.

Rune's `ty` scale (`design.rs`, `mod ty`) copies `Type.kt` sizes and the tracking curve, so look at:
- `style(.., nums: true)` turning on `'tnum'` for styles that Kotlin only uses `nums()` on in specific places (`TextNums.kt`).
- Optical size: Rune uses `OpticalSize::FontDefault`; check what Google Sans Flex gets on Android in Compose.
- Line heights and `LineHeightStyle(Center, Trim.None)`.
Shots: `attendance.png`, `timetable.png`, `settings.png`.

## G4. Bottom bar
- Kotlin: 3 tabs (Timetable, Attendance, More) in a **narrower centred pill**, ≈270/540px wide; lower on screen.
- Rune: always 4 tabs (Timetable, Attendance, **Exams**, More), full width.
The third tab is not "always Exams" in Kotlin: see `behaviour.md` B5.
Shots: `timetable.png`, `attendance.png`, `more.png`.

## G5. Tab rows show every label in Kotlin
Kotlin's segmented rows label every option: Attendance `All 8 | Theory 5 | Lab 3`, Outing `General | Vacation | Weekend`, Grades `Semester | History | Planner`, Profile `Profile | Mentor`. Rune labels only the selected option and shows icons for the rest (except Profile). Make the Rune segmented control match Kotlin's: equal-width cells, icon + label in each, selected cell filled black.
Shots: `attendance.png`, `outing.png`, `grades.png`.

## G6. Empty states
Kotlin centres the empty state in the page (`No marks yet`, `No grades for this semester`, `No exam schedule yet`) with a **grey** scalloped badge and grey icon. Rune puts it near the top with a **primary-tinted** badge.
Shots: `marks.png`, `grades.png`, `exams.png`.

## G7. Name and avatar
Kotlin: single-letter avatar (round, from the username), Settings header shows the username. Rune: 2-letter initials (from the profile name), Settings header shows the full profile name, scalloped avatar. Use the same source as Kotlin's `header.account` / `avatar.initial` and Settings account card. (Profile's big avatar uses profile initials in both, but round in Kotlin.)
Shots: `timetable.png`, `settings.png`, `profile.png`.
