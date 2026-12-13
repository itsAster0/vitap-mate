# Login, OTP and semester picker

Files: Rune `screens/login.rs`; Kotlin `features/login/` (`LoginScreen`, `OtpField.kt`, `OtpSheet`), semester picker in the shell.
Shot: `shots/login.png`.

## Sign in screen
- Status bar icons white (see `global.md` G1).
- Logo group (scalloped cap badge + green check + calendar chip) is **smaller and higher** in Rune. Kotlin's cap badge ≈112px wide at y≈250–365; Rune ≈108px at y≈225–335.
- Subtitle wraps to **3 lines** in Rune and 2 in Kotlin (extra side padding + G3 text width).
- Fields: Kotlin shows dark `Username` / `Password` labels that **float above the value once typed** (small label + value, see video at 0:33). Rune shows grey placeholder text that disappears.
- Eye icon is a different size and weight.
- Rune has an extra `Try demo account · Open VTOP` row (`behaviour.md` B9).
- "Trouble signing in?" callout: same text; Rune's sits lower because of the extra row.

## OTP sheet (Kotlin reference: video 0:33–0:37)
- Sheet: drag handle; mail icon in a tinted circle; `Enter your VTOP code` / `Additional verification is required.`; collapse icon at the top right.
- One wide field `Code from email` (see `behaviour.md` B1; **no 6 boxes**).
- `⏱ Code expires in 2:59` on the left, `Resend code` (disabled while the timer runs) on the right, full-width primary progress bar underneath.
- Buttons: outlined `Cancel` (narrow) + filled black `↗ Open Mail` (wide).
- Behind the sheet, the sign-in form stays visible under a grey scrim.

## Choose your semester (Kotlin reference: video 0:56)
- Scalloped dark badge with a calendar icon, title `Choose your semester`, body `The app shows this semester's timetable, attendance and marks. You can change it later in Settings.`
- Groups by academic year (`2026-27`, `2025-26`, `2024-25`), each with Winter (snowflake) and Fall (leaf) rows; `Freshers` second line where it applies.
- Selected row: outlined primary border, filled primary icon circle, primary text, check on the right.
- Black `Continue` button at the bottom.
- Rune doesn't show this screen at all (`behaviour.md` B2).
