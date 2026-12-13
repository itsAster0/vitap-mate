# Campus and other screens

Files: Rune `screens/campus.rs`, `screens/coursepage.rs`, `screens/exams.rs`, `screens/marks.rs`, `screens/grades.rs`; Kotlin `features/outing`, `features/calendar`, `features/docs` (mess), `features/biometric`, `features/coursepage`, `features/exams`, `features/marks`, `features/grades`.

## Outing (`shots/outing.png`)
- Tab row: Kotlin `General | Vacation | Weekend` all labelled (G5).
- Rules card: Kotlin card is taller (more padding inside each `Apply / Stay / Leave / Back by` cell) and the `New request` button has more space above it.
- `Your requests 15`: Rune adds a round **refresh** button; Kotlin has only the count.
- Request cards match closely (check icon, place, purpose, OUT/BACK, `5 days away` chip, `APPROVED`, `Pass`).

## Calendar (`shots/calendar.png`)
- Summary: both have `63 class days left` + `Next holiday Mon 21 Dec · Winter Vacation`. Rune adds a pink **`CAT-I · Mon 25 Jan · In 43d`** strip under it; Kotlin doesn't have it.
- Month header: Kotlin `December` bold + `2026` regular weight; Rune both bold.
- Rune adds **dots under each day** and a **`Sun 13 Dec · Holiday · Today`** card under the grid. Kotlin has neither in this state; check if Kotlin shows a selected-day card only after tapping a day, and match.
- Legend chips match. Below: `December` list (`Wed 2 First Instructional Day · Event`, `Sun 6 2 days off · Holiday`); Rune shows `December 4` with a count.

## Mess (`shots/mess.png`)
- Kotlin badge icon: **utensils**; Rune: file-plus.
- Kotlin's three steps are **separate grey cards** (surfaceContainerHigh, inset 16dp); Rune puts them in one white card with dividers.
- Timings line: Kotlin regular weight `Mess timings 7:15 · 12:30 · 4:30 · 7:15`; Rune bold, and the times differ (`7:30 · 12:30 · 5:00 · 7:30`): Rune isn't reading the same mess windows setting (`settings().mess_windows()`).
- (The `Bion…` text over Kotlin's title is a mid-transition frame, ignore.)

## Biometric (`shots/biometric.png`)
Kotlin was still loading: `● Biometric` (a live dot before the title), date chips, then grey skeleton blocks. Check Rune's loading state shows the same dot + skeleton. Loaded content to compare later.

## Course page (`shots/coursepage.png`)
Close. Kotlin cards have more inner padding (code at +25px from card top vs +22px) and taller Theory/Lab buttons.

## VTOP (`shots/vtop.png`)
Different screen entirely (`behaviour.md` B6).

## Docs, Exams, Marks, Grades (`shots/docs.png`, `exams.png`, `marks.png`, `grades.png`)
- Empty states centred and grey in Kotlin (G6).
- Grades tab row fully labelled in Kotlin (G5). Kotlin's semester selector was `Fall 2026-27` in primary colour (a per-page override); check Rune keeps per-page overrides the same way.
- Docs: close; Kotlin's empty state is a bit lower.
