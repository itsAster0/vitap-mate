# Rune ↔ Kotlin parity notes

Goal: nobody can tell the Rune app (`vitapmate.aster0.dev`) from the Kotlin app (`com.vitap_pal.app`) without the source. **Kotlin on `main` is the reference** for both looks and behaviour; where Rune differs, Rune changes.

Captured 2026-12-13 on `emulator-5554` (1080×2400, 420 dpi, Android 17), both apps signed in to the same real account. Kotlin build: `main` @ `6043ac88`, `26.12.1` (26121303). Every image in `shots/` is Kotlin on the left, Rune on the right.

| File | What it covers |
|---|---|
| [global.md](global.md) | Problems on every screen: status bar, insets, text width, bottom bar, tab rows, empty states, name/avatar |
| [behaviour.md](behaviour.md) | Places where Rune hardcodes something or does something different from Kotlin/core (OTP length, semester picker, settings it forces, bell, VTOP, tabs) |
| [login.md](login.md) | Sign in, OTP sheet, Choose your semester |
| [timetable.md](timetable.md) | Daily view, week view, header |
| [attendance.md](attendance.md) | Filter row, course cards |
| [more-settings-profile.md](more-settings-profile.md) | More, Settings, Profile |
| [campus.md](campus.md) | Outing, Calendar, Mess, Biometric, Course page, VTOP, empty screens |

## Order of work

1. Fix `global.md` first (status bar, insets, text width, tab rows, empty states), because every screen depends on them.
2. Fix `behaviour.md` next, because those are wrong behaviour, not just wrong looks.
3. Then fix the per-screen files in parallel, one owner per file (`screens/*.rs` are disjoint).
4. Re-capture both apps on the same screens and diff again.

## Not compared yet

- Rune: Community projects, Connected apps, Feedback, About (the taps landed elsewhere during capture).
- OTP sheet in Rune: VTOP didn't ask for an OTP on the Rune sign in, so the sheet wasn't shown.
- Dark theme, larger font sizes, a 360dp-wide phone.
- Motion: push/pop transitions, sheet open/close, tab switch, pull to refresh. Kotlin reference video: `kotlin-login.mp4` (not committed; re-record with `agent-device record start --scope device`).

## How to re-capture

```sh
AD=<agent-device path from device_open>
$AD open com.vitap_pal.app --relaunch      # Kotlin: tap by test tag, e.g. press 'id="tab.more"', 'id="more.outing"'
$AD open vitapmate.aster0.dev --relaunch   # Rune: tap by label, e.g. press 'label="More"', 'label="Outing"'
$AD screenshot <file>.png
magick \( k.png -resize 540x \) \( r.png -resize 540x \) +append pair.png
```

Kotlin test tags worth knowing: `tab.timetable|attendance|more`, `bar.activity` (bell), `header.account` (avatar), `timetable.toggle`, `timetable.day.N`, `more.<feature>` (`coursepage exams marks grades calendar outing biometric mess docs profile vtop connected_apps feedback about community.see_all`).
