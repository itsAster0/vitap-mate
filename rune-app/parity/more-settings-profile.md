# More, Settings, Profile

Files: Rune `screens/more.rs`, `screens/settings.rs`, `screens/account.rs`; Kotlin `shell/src/vitapmate/MoreScreen.kt`, `features/settings/`, `features/profile/`.
Shots: `shots/more.png`, `shots/settings.png`, `shots/profile.png`.

## More
- Academics: Kotlin **3 + 2** tiles (`Course page`, `Exams`, `Marks` / `Grades`, `Calendar`). Rune 2 + 2 (Exams is a tab). Follows the tab rule in `behaviour.md` B5: whatever isn't a tab appears in More.
- Kotlin tiles are separate rounded cells with small gaps; Rune similar, but tile height differs slightly.
- Tools: Kotlin row label `VTOP`, Rune `VTOP website` (`behaviour.md` B6).
- Section spacing: Kotlin `Academics` header at y≈104, Rune y≈86 (G2).
- Bottom of More (Kotlin): `Community projects · See all` with a card carousel (`DSA Visual Studio`, `PyqVitAp` icon), `Connected apps`, `Feedback`, footer `Vitap Mate · v26.12.1 / About, what's new & credits ›`. Rune matches the structure; re-check spacing after G2/G3.

## Settings
- Header card: Kotlin round dark avatar with camera badge, username, `Winter 2026-27`, green `Signed in` chip. Rune: scalloped avatar, full name, `<regno> · Winter '26`.
- Semester row value: Kotlin `Winter 2026-27`, Rune `Winter '26`.
- OTP auto-fill: Kotlin icon is a forward arrow, subtitle `Mail forwarding · last OTP 16 min ago`; Rune envelope icon, `Not set up · tap to enable mail forwarding` (`behaviour.md` B8).
- VITian backup: Kotlin shield icon, `Off · keeps refreshing without VTOP OTP` (`VitianBackupSetting.kt:30`); Rune a different icon and `Backup route when VTOP is slow or unreachable`.
- Remaining rows (`Notifications & updates`, `Appearance`, `Numbers & insights`, …): same text; check icons and spacing after G2/G3.
- Rune's Settings scrolls to a red **Sign out** button and `Needs attention · 1` banner; compare with Kotlin's bottom of Settings (not captured).

## Profile
- Avatar: Kotlin **round** dark avatar with camera badge; Rune scalloped.
- ID chip: Kotlin **filled primary** (regno in white, copy icon); Rune grey chip with dark text.
- Hero card: Kotlin card ends after the school line, and the hostel/room/mess row is a **separate card** with a bold title; Rune joins the room row to the hero card.
- Contact rows match; spacing after G2.
