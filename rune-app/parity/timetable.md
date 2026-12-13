# Timetable

Files: Rune `screens/timetable.rs`, header in `lib.rs`; Kotlin `features/timetable/`.
Shots: `shots/timetable.png`, `shots/week.png`, `shots/bell.png`.

## Header
- Kotlin: `Sun, 13 Dec` · week/day toggle icon · bell · round username-initial avatar. Rune: same icons but profile-initials avatar and `Syncing…` replacing the date while syncing (`behaviour.md` B7, `global.md` G7).
- Bell opens the Activity sheet in Kotlin (`behaviour.md` B4).

## Daily view
- Rune adds a row `This week · 7 Dec – 13 Dec · 🕘12h · ‹ ›` above the day chips. **Kotlin has no such row**; remove it (the 12h/24h switch and week arrows aren't on Kotlin's daily view).
- Day chips match closely (dots under each day = number of classes); selected chip is a black pill.
- `Today` / `Sunday, 13 December` match.
- Holiday card: Kotlin icon is a **party popper** on a dark green scalloped badge; Rune uses a sparkle. Subtitle fits on one line in Kotlin (G3).
- Week ahead rows: Kotlin rows are slightly tighter (≈70px pitch vs ≈73px).
- Weekday view (`day_fri`): Kotlin shows `Friday` + `Today` chip, the colour bar, `Classes done` card with 4 status pills (`…`, `…`, ✓, ✓) and `2 present · 2 not posted yet`, then `Schedule · 4 classes` with time rail. Check Rune against the same day (capture missed it: Rune stayed in week view).

## Week view
- Rune adds `Next week · 14 Dec – 20 Dec · 🕘12h` above the grid. Kotlin starts the grid right under the header.
- Kotlin's grid sits on a card background with the day header (`Tue 15 / Wed 16 / Thu 17`) inside the card; Rune's rows are taller (hour rows ≈78px vs ≈77px, and cells taller).
- Lab cells: both cyan with flask icon; Kotlin's text is smaller.
- Kotlin's header icon in week view is a list icon (switch back to day view); same in Rune.
