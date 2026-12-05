# vtop-mcp

The MCP tools for VTOP, as a library: the engine (`vtop-engine`) mounts them at
`/mcp` (and `/mcp/<key>`), and the Convex backend (`backend/convex/http.ts`)
forwards `/mcp` to it. Every tool is read-only except `get_session`, which hands
a signed-in session to a browser, and the outing tools that apply for or cancel
a request. It runs `vtop-client` against a session it gets from the backend with
the caller's own access key (never seeing a password), and attaches precomputed
`vtop-analytics` objects (75% attendance buffers, exact vs VTOP percentages,
merged lab timetable slots, semester/session GPA, weighted mark totals, exam,
calendar, biometric and outing analytics) computed by the same pure calculator
the phone app uses.

## Connecting

MCP clients with OAuth 2.1 support (Claude and others) connect to
`https://vmate.aster0.dev/mcp` and pair via QR code or pairing code in
**VITAP Mate → Settings → Connected apps → Pair a browser**.

You can also create an access key in **VITAP Mate → Settings → Connected apps**
and pass it in the `Authorization` header:

```
URL:    https://vmate.aster0.dev/mcp
Header: Authorization: Bearer vtm_…
```

An agent that only takes a URL can carry the key in the path instead:

```
https://vmate.aster0.dev/mcp/vtm_…
```

For Claude Code:

```sh
claude mcp add --transport http vtop https://vmate.aster0.dev/mcp \
  --header "Authorization: Bearer vtm_…"
```

**Auth precedence:** both the Convex `/mcp` proxy (`backend/convex/http.ts`) and
`vtop-mcp` (`src/lib.rs`) prefer `Authorization: Bearer` over the path key
(`/mcp/<key>`) when both are sent. A URL with the key in it is as secret as the
key: it can show up in the agent's config and in request logs.

Transport is streamable HTTP (`rmcp`), stateless, JSON responses. Key checks
(`/v1/whoami`) and VTOP sessions are cached in RAM for 5 minutes and evicted
immediately via `vtop-engine`'s `POST /engine/mcp/evict` when keys are revoked
or storage settings change. When VTOP rejects a session, the server calls
`/v1/session/expire` and retries once.

## Tools

| Tool | Arguments | Returns |
| --- | --- | --- |
| `whoami` | — | registration number, key label, picked `semesterId`, `outings` and `session` flags (backend only, no VTOP call) |
| `get_semesters` | — | semester ids and names with `current_semester_id` marked; call first |
| `get_attendance` | `semester_id` | attendance summary per course + `vtop-analytics` (75% skip/attend buffers, exact vs VTOP %, debarment outlook) |
| `get_full_attendance` | `semester_id`, `course_id`, `course_type` | class-by-class attendance + analytics (present/OD/absent/unposted counts, streaks, last missed) |
| `get_timetable` | `semester_id` | weekly timetable + analytics (merged back-to-back lab slots, today's classes, next class, combined credits) |
| `get_marks` | `semester_id` | internal marks + analytics (weighted totals, remaining weightage, re-evaluation deduplication, score bands) |
| `get_exam_schedule` | `semester_id` | exam dates, slots, venues, seats + analytics (ordered groups, IST done status, next upcoming paper) |
| `get_grades` | `semester_id` | final grades + analytics (credit-weighted semester GPA, credits, pass/fail breakdown, grade counts) |
| `get_grade_details` | `semester_id`, `course_id` | mark breakdown behind a grade + normalized cutoffs and section weighted totals |
| `get_grade_history` | — | all grades and CGPA + per-session GPAs and pass/fail breakdowns |
| `get_biometric` | `date` (DD/MM/YYYY) | entry log for a day + entry/exit classification and counts |
| `get_biometric_range` | `from`, `to` (DD/MM/YYYY, ≤ 14 days) | enriched entry log for each day |
| `get_profile` | — | the student's profile (no photo, Aadhaar masked to last 4 digits) |
| `get_mentor` | — | mentor details and this week's messages |
| `get_academic_calendar` | `semester_id` | calendar entries sorted by date + analytics (today's status, remaining instructional days, upcoming exam/holiday) |
| `get_courses` | `semester_id` | course-page courses: id, code, title, type |
| `get_course_classes` | `semester_id`, `course_id` | classes: `class_id`, `erp_id`, slot, faculty |
| `get_course_detail` | `semester_id`, `erp_id`, `class_id` | lecture plan, syllabus, course plan availability |
| `get_course_file` | `path` (from `get_course_detail`) | the file, as an embedded resource (≤ 10 MB) |
| `get_course_plan` | `semester_id`, `class_id` | the course plan sheet, as an embedded resource |
| `get_general_outing` | — | general outing form and records + analytics (open status, allowed windows, standing) |
| `get_vacation_outing` | — | vacation request form and records + analytics (open status, allowed windows, stay limit, standing) |
| `get_weekend_outing` | — | weekend outing form and records + analytics (open status, offered dates with weekdays, standing) |
| `apply_general_outing` | `place`, `purpose`, `out_date`, `out_time`, `in_date`, `in_time`, `confirmation?` | preview + confirmation code, or VTOP's answer. Not read-only. |
| `apply_vacation_outing` | `place`, `purpose`, `out_date`, `out_time`, `in_date`, `in_time`, `confirmation?` | preview + confirmation code, or VTOP's answer. Not read-only. |
| `apply_weekend_outing` | `place`, `purpose`, `date`, `time_slot`, `contact_number`, `confirmation?` | preview + confirmation code, or VTOP's answer. Not read-only. |
| `cancel_outing` | `kind`, `cancel_id`, `confirmation?` | the request + confirmation code, or VTOP's answer. Destructive. |
| `get_outing_pass` | `kind`, `pass_id` | an accepted outing's PDF pass, as an embedded resource |
| `get_session` | — | live VTOP login for a browser: `url`, `cookies` (Playwright/Puppeteer shape), `cookie_header`. Not read-only. |

Every tool carries MCP annotations: read-only tools set `readOnlyHint`, so
clients can run them without asking; `get_session` and the outing write tools do
not.

## Prompts

Ready-made requests that clients offer as slash commands (in Claude Code,
`/mcp__vtop__weekly-briefing` and so on). They are text only: they tell the
agent which tools to use and call nothing themselves.

| Prompt | Arguments | Asks for |
| --- | --- | --- |
| `weekly-briefing` | — | classes each day, attendance at risk, exams, mentor messages, outings |
| `can-i-skip` | `day?` (default tomorrow) | whether missing that day keeps every course at 75% |
| `marks-needed` | `course?` | the FAT mark needed to pass and for each grade |
| `exam-prep` | `course?` | the next exam, what it covers, and a study plan |
| `apply-outing` | `kind?` | an outing application, step by step, confirmed before sending |

## Key permissions (`outings` and `session`)

- **Outing actions (`outings`):** `apply_general_outing`, `apply_vacation_outing`,
  `apply_weekend_outing` and `cancel_outing` work only when the student enabled outings on the key in
  **VITAP Mate → Settings → Connected apps** (Convex `keys:create` /
  `keys:setOutings`, off by default and always off for OAuth-created keys).
  Without it they return `outings_off` before touching VTOP; reading outings and
  `get_outing_pass` still work.
- **Browser session handover (`session`):** `get_session` works only when the
  student enabled "Let it sign in to VTOP as you" on the key (Convex
  `keys:setSession`, off by default). Without it `get_session` returns
  `session_off`.

The backend returns both flags from `/v1/whoami` (`keyOutings`, `keySession`),
and `vtop-mcp` queries `/v1/whoami` fresh on every outing write and every
`get_session` call rather than relying on the 5-minute key cache, so turning
either switch off takes effect immediately. `whoami` exposes them as `outings`
and `session`.

## Confirming outing changes

Applying for and cancelling an outing take two calls (`src/outings.rs`). Without
`confirmation`, the tool checks the request against a fresh copy of VTOP's form
(using the same `vtop-analytics` rules the app's date pickers enforce) and
returns the request as VTOP would receive it, with a confirmation code. Nothing
is sent. Called again with the same arguments and that code, it sends the
request.

The code is a SHA-256 hash of the caller's key, the action, the expiry (10
minutes) and the exact arguments, so a code only works for the request it was
given for. The server keeps no state between calls, so the code proves the agent
saw the preview, not that the student said yes: tool descriptions and server
instructions require asking the student first. Before sending, the tool re-reads
VTOP's list and refuses a duplicate request.

## Configuration

`vtop-mcp` has no env vars of its own: `vtop-engine` (`rust/vtop-engine/src/main.rs`)
always mounts it at `/mcp` and wires `BridgeClient` with `vtop-engine`'s
`CONVEX_URL` (backend HTTP actions origin) and `INTERNAL_TOKEN` (sent as
`x-vtop-internal` so Convex trusts `x-vtop-asker-ip` and allows read-only tool
fetches when `session` is off).

## Test

```sh
cd rust
cargo test -p vtop-mcp
```
