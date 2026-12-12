# Community Projects: App Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Community projects page in the app, reached from a card on More, that shows the published page, opens projects in one tap and keeps working without internet.

**Architecture:** `vmate-domain` parses the server's answer into rows ready to draw. `vmate-core` reads `community:page`, keeps the last good answer in `community.json`, keeps icons by name, and tells the screen when the page changes through the existing `LiveTopic` watch. A new `features/community` module draws it; shared pieces go in `design`.

**Tech Stack:** Rust (BoltFFI 0.32.1), Kotlin Compose Multiplatform (Kotlin Toolchain, no Gradle), Material 3 Expressive.

**Spec:** `docs/superpowers/specs/2026-12-12-community-projects-design.md` (wins on conflict), details in `docs/superpowers/specs/2026-12-12-community-projects-app.md`. Section numbers (§) point to the second file. The look is in the approved mockups: `community-combo.html` and `community-states.html`.

**Needs:** Task 1 of `2026-12-12-community-projects-server.md`, for the shared example file only.

## Global Constraints

- Rust decides, Kotlin draws. No parsing, sorting or date checks in Kotlin.
- `vmate-domain`: no I/O, no async, no clock; `now` is passed in. `vmate-core`: `#![forbid(unsafe_code)]`, time from `Clock`.
- New Rust follows the crate's lints; no `let _ =` on a fallible call without a why-comment.
- Reading limits: 100 projects, 20 sections, 60 characters for names and titles, 600 for descriptions, 500 for links, 256 KB for an answer.
- Theme colours only, plus a project's own `tint` through a readable pair (contrast at least 4.5).
- Every touch target at least 48 dp.
- Student-facing text is exactly the table in §8, plus "Be the first" and "Add your project". None of: cache, fetch, server, sync, offline, payload.
- Works in light, dark, all eight theme packs, and compiles for iOS.
- Never touch the connected real phone. Debug runs on the emulator only when the owner asks.
- VCS is `jj --no-pager`. Commit only if the owner has said commits are fine; otherwise skip every Commit step.
- No deploys, tags or release lanes.

## Review Focus

1. **One broken project in the answer:** it is dropped and the rest of the page shows. (Task 1)
2. **No internet, and a project's end date has passed since the page was saved:** it is gone, also from the top spot and the More card. (Task 1)
3. **A project's link moves to another site after the student agreed to open it:** the question comes back once. (Task 2)
4. **A long one-word name in the big spot at the largest text size:** it shrinks, then ends in "…", and never leaves its half. (Task 6)
5. **Open is tapped twice quickly, or the project leaves the page while its sheet is open:** one browser page opens; the sheet closes. (Task 5)
6. **The owner publishes while a student is scrolled halfway down:** the list changes in place, the scroll position holds, and no loading shapes flash. (Task 5)

## File Structure

| File | Responsibility |
|---|---|
| `rust/vmate-domain/src/community.rs` (new) | View types and `read` |
| `rust/vmate-core/src/community.rs`, `community/tests.rs` (new) | Asking, keeping, icons, first opens |
| `rust/vmate-ffi/src/tools.rs` | Six exports |
| `design/src/vitapmate/ui/ProjectPictures.kt`, `ReadableColors.kt`, `OpenLink.kt`, `StatusBarIcons.kt` (new) | Shared pieces |
| `features/community/` (new): `module.yaml`, `CommunityScreen.kt`, `TopProject.kt`, `ProjectCards.kt`, `ProjectSheet.kt`, `CommunityMoreCard.kt` | The page and the More card |
| `shell/` (`Shell.kt`, `MoreScreen.kt`, `module.yaml`), `project.yaml`, `design/.../ShellNav.kt` | Route and registration |

---

### Task 1: Reading the page

**Files:**
- Create: `rust/vmate-domain/src/community.rs`
- Modify: `rust/vmate-domain/src/lib.rs`, `rust/vmate-domain/src/client_config.rs`

**Interfaces:**
- Consumes: `rust/vmate-shared/vectors/community_page.json` (`page`, `now`), `GuideError`.
- Produces (data types carry `#[cfg_attr(feature = "ffi", boltffi::data)]` like `guides.rs`):

```rust
pub fn read(raw: &serde_json::Value, now: i64) -> Result<CommunityPage, GuideError>;
pub fn host_of(url: &str) -> Option<&str>;

pub struct CommunityPage {
    pub title: String,
    pub top: Option<CommunityProject>,
    pub sections: Vec<CommunitySection>,
    pub apply: Option<CommunityApply>,
    pub show_on_more: bool,
    pub more: Vec<CommunityProject>,   // top first, then page order, at most 5
}
pub struct CommunitySection { pub title: Option<String>, pub rows: Vec<CommunityRow> }
pub struct CommunityRow { pub projects: Vec<CommunityProject> }   // 1 = wide, 2 = picture cards
pub struct CommunityApply { pub title: String, pub body: String }
pub struct CommunityProject {
    pub id: String, pub name: String, pub maker: String, pub description: String,
    pub kind_label: String, pub open_label: String,
    pub url: String, pub host: String, pub source_url: Option<String>,
    pub icon: Option<String>, pub initial: String, pub variant: i32, pub tint: Option<u32>,
}
```

- [ ] **Step 1: Write failing tests** in the same file:
  - `the_shared_example_reads`: `read(&vector["page"], now)` gives the top project with `tint == Some(0x1F7A5C)`, section "Study help", and no project from the hidden or ended ones.
  - `bad_parts_are_dropped_and_the_rest_stays`: a table with one input change each and the expected project ids, covering every row of the reading table in §1. Include: no `url`, `http://`, `https://a@b.example`, a host with `ä`, a repeated id (first stays, `top` counts), unknown `kind` (labels "Project" and "Open"), unknown `size`, `color: "icon"` with `tint: null`, `icon: "../x"`.
  - `schema_2_needs_an_update` → `Err(NeedsUpdate)`; `null`, `[]` and a page with no `sections` → `Err(Unreachable)`.
  - `ended_projects_go_at_the_second`: `until` 1 s before, at and after `now`, in a section, as `top`, and in `more`.
  - `cards_pair_up`: for sizes written as `c` and `w`, rows are `""→[]`, `c→[1]`, `cc→[2]`, `ccc→[2,1]`, `cwc→[1,1,1]`, `ccw→[2,1]`, `cccc→[2,2]`.
  - `limits`: the 101st project is dropped; a 61-character name is cut to 60 ending in "…".
  - `initials`: "Block Finder"→"B", "éclair"→"É", a joined emoji stays whole, "తెలుగు" gives its first whole character.
  - `variant` is the same for the same id on every run.
  - In `client_config.rs`: `https://google.com@evil.example` is refused.
- [ ] **Step 2: Run** `cd rust && cargo test -p vmate-domain community`. Expected: FAIL to compile.
- [ ] **Step 3: Implement.** Parse each project from its own `Value` so one bad one can't fail the page. `open_label` is "Open app", "Open website" or "Open". `variant` is a sum over the id's bytes, not `DefaultHasher`. Make `sanitize_https_url` `pub(crate)` and refuse `@` in the host part. If whole characters need a crate that the workspace doesn't already have, stop and ask.
- [ ] **Step 4: Run** `cargo test -p vmate-domain`, `cargo check -p vmate-domain` and `cargo clippy -p vmate-domain --all-targets -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(domain): read the community projects page`

### Task 2: Asking, keeping, icons and first opens

**Files:**
- Create: `rust/vmate-core/src/community.rs`, `rust/vmate-core/src/community/tests.rs`
- Modify: `rust/vmate-core/src/lib.rs`, `store.rs` (lock `community: Mutex<()>`), `store/corruption_tests.rs`, `guides.rs`, `rust/vmate-ffi/src/tools.rs`, `rust/ARCHITECTURE.md`

**Interfaces:**
- Consumes: `community::read`, `host_of`, `Core::public_call(flow, Kind::Query, path, args)`.
- Produces, on `Core` and exported with the same names:

```rust
pub fn cached_community(&self) -> Option<CommunityPage>;
pub async fn fetch_community(&self, flow: String) -> Result<CommunityPage, GuideError>;
pub fn cached_community_icon(&self, icon: String) -> Option<String>;
pub async fn fetch_community_icon(&self, flow: String, icon: String) -> Result<String, GuideError>;
pub fn open_community(&self, flow: String, id: String, url: String, agreed: bool) -> bool;
pub async fn fetch_community_draft(&self, flow: String, code: String) -> Result<Option<CommunityPage>, GuideError>;
```

- `community.json`: `{ server, page: Option<Value>, opened: BTreeMap<String, String> }`, in the data folder, not in `STUDENT_FILES`.

- [ ] **Step 1: Write failing tests** with the fakes from `remote/config/tests.rs` and `guides/tests.rs`:
  - The page is kept and shown with no internet; a failed call, a bad answer, schema 2 and an answer over 256 KB leave the kept page alone.
  - A copy from another server isn't shown. With no server set the answer is `Unreachable`.
  - An icon is downloaded once from `{server}/community/icons/<icon>` and never asked for again; one over 2 MiB is refused and nothing is written; icons the page no longer names are deleted after a good page and kept after a failed one.
  - `open_community`: false the first time; true with `agreed`; true after that; false again once the link's host changes; entries of removed projects go when a new page is saved.
  - A draft is returned and nothing on disk changes; a wrong code gives `Ok(None)`.
  - Sign-out (`forget(STUDENT_FILES)`) keeps `community.json`.
  - `community.json` is one more row in `corruption_tests.rs`.
- [ ] **Step 2: Run** `cargo test -p vmate-core community`. Expected: FAIL.
- [ ] **Step 3: Implement.** Split the download body of `refresh_guide` into a function taking a web path and a file, used by both. Icons go in `cache/community/`.
- [ ] **Step 4: Export** next to the guides in `vmate-ffi/src/tools.rs`, with `catch_async_result_with` as they do. Update the export count, storage table and module lists in `ARCHITECTURE.md`.
- [ ] **Step 5: Run** `cargo test -p vmate-core`, `cargo clippy -p vmate-core -p vmate-ffi --all-targets -- -D warnings`, then `mise run bindings` and `./kotlin build`. Expected: PASS, and `VmateFfi*.kt` has `fetchCommunity`.
- [ ] **Step 6: Commit** `feat(core): keep the community projects page and its icons`

### Task 3: Live changes

**Files:**
- Modify: `rust/vmate-domain/src/server.rs`, `rust/vmate-core/src/remote/backend.rs`, `remote/backend/live.rs`, `remote/backend/tests.rs`, `community/tests.rs`

**Interfaces:**
- Consumes: `fetch_community` from Task 2.
- Produces: `LiveTopic::Community` (Kotlin `LiveTopic.COMMUNITY`) and `LiveTopic::is_public(self) -> bool`, true only for it. `rememberLive(LiveTopic.COMMUNITY, loaded)` then works with no Kotlin change.

- [ ] **Step 1: Write failing tests** beside `live_watches_follow_as_the_student` and `live_followed_only_while_shown`:
  - With no account, no token and every feature flag off, `live_watch(Community)` succeeds, the listener hears "change", and the only path sent is `community:page` (no `auth:*`).
  - It stops when the app leaves the screen and hears a change again on return.
  - While only `Community` is watched, no sign-in renewal is started. `LiveTopic::Account` still starts one.
  - An `unauthenticated` error on it is `Transient` and asks for no renewal.
  - In `community/tests.rs`: after a change, `fetch_community` returns and keeps the new page.
- [ ] **Step 2: Run** `cargo test -p vmate-core live`. Expected: FAIL to compile.
- [ ] **Step 3: Implement.** In `Core::live_watch`, a public topic skips the flag check and `ensure_identity`, and uses the current JWT epoch. `ActiveWatch.held` becomes an `Option`, `None` for public topics, so `Renewal` never sees them.
- [ ] **Step 4: Run** `cargo test -p vmate-core`, `cargo clippy -p vmate-domain -p vmate-core -p vmate-ffi --all-targets -- -D warnings`, `mise run bindings`, `./kotlin build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): follow the community projects page live`

### Task 4: Shared pieces in `design`

**Files:**
- Create: `ProjectPictures.kt`, `ReadableColors.kt`, `OpenLink.kt` in `design/src/vitapmate/ui/`; `design/test/vitapmate/ui/ReadableColorsTest.kt`
- Modify: `AvatarPhoto.kt`, `AvatarAndroid.kt`, `AvatarIos.kt`, `Guide.kt`, `ContactLinks.kt`, `shell/src/vitapmate/UpdatesScreen.kt`, `app/src/vitapmate/VitapmateApp.kt`

**Interfaces:**
- Produces:

```kotlin
internal expect fun decodeImageFile(path: String, longestSide: Int? = null): ImageBitmap?
object ProjectPictures { fun peek(icon: String): ImageBitmap?; suspend fun load(icon: String): ImageBitmap?; fun clearCache() }
@Composable fun rememberProjectPicture(icon: String?): ImageBitmap?
fun readableOn(fill: Color, preferred: Color): Color      // preferred at 4.5 or more, else the stronger of black and white
@Composable fun rememberOpenLink(): (String) -> Unit       // with the "Couldn't open the link" toast
class LoadedGuide<T>(val value: T?, val problem: Problem?, val loading: Boolean, val retry: () -> Unit)
```

- [ ] **Step 1: Write failing tests:** over hues 0 to 345 in steps of 15, light and dark, `readableOn(scheme.primary, scheme.onPrimary)` from `seededColorScheme` has contrast at least 4.5, and so does `primaryContainer` with `onPrimaryContainer` (at least 4.5 each); `readableOn` returns `preferred` when it already passes.
- [ ] **Step 2: Run** `./kotlin test -m design`. Expected: FAIL.
- [ ] **Step 3: Implement.** Android decodes with `inSampleSize`, halving until the long side is at most 768; iOS scales after decoding. `ProjectPictures` keeps the 12 used last and is cleared where `AvatarPhoto` is in `onTrimMemory`. `loading` is true while a round runs.
- [ ] **Step 4: Replace** the two copies of `runCatching { uri.openUri(url) }` with `rememberOpenLink()`.
- [ ] **Step 5: Run** `./kotlin test -m design`, `./kotlin build`, `mise run detekt`. Expected: PASS.
- [ ] **Step 6: Commit** `refactor(design): share link opening, pictures and readable colours`

### Task 5: The page, without the big spot

**Files:**
- Create: `features/community/module.yaml` (copy of wrapped's with namespace `vitapmate.features.community`), `CommunityScreen.kt`, `ProjectCards.kt`, `ProjectSheet.kt`
- Modify: `project.yaml`, `shell/module.yaml`, `ShellNav.kt` (`const val COMMUNITY = "community"`), `Shell.kt` (entry, and the id check at line 146)

**Interfaces:**
- Consumes: Task 2 exports, `LiveTopic.COMMUNITY` from Task 3, Task 4 pieces, `AppSheet`, `Page`, `PullToRefreshBox` as in `PageScaffold.kt`.
- Produces:

```kotlin
@Composable fun CommunityScreen(draftCode: String? = null)
@Composable internal fun ProjectPicture(project: CommunityProject, modifier: Modifier, shape: Shape?)
@Composable internal fun PictureCard(project: CommunityProject, onDetails: () -> Unit, onOpen: () -> Unit, modifier: Modifier)
@Composable internal fun WideCard(project: CommunityProject, onDetails: () -> Unit, onOpen: () -> Unit, modifier: Modifier)
@Composable internal fun rememberProjectOpener(page: CommunityPage?, remember: Boolean = true): ProjectOpener
// ProjectOpener: open(project), details(project), and Sheet() drawing whichever is showing
```

- [ ] **Step 1: Build the cards** to the approved look: 14 dp sides, 10 dp gaps, radius 26 through `AppTheme.shapes`, 120 dp pictures, wide cards at least 132 dp, 48 dp Open buttons, section titles 20 sp bold as headings. Above text scale 1.3 every project is a wide card. Content is at most 640 dp wide, centred.
- [ ] **Step 2: Build `ProjectPicture`:** the initial in `badgeShape(BadgeRole.Hero, variant)` over the project's colour, with the picture fading in over it. `ContentScale.Crop`.
- [ ] **Step 3: Build the sheet:** details and first open in one `AppSheet`, project id in `rememberSaveable`, with the header and texts from `community-states.html` and §8. It closes when the id leaves the page. `open` ignores a second tap until the first has finished.
- [ ] **Step 4: Build the screen and its states** (§5): loading shapes, `ProblemView`, `EmptyView` "Nothing here yet" when applications are closed, the add box when `page.apply` and `safeDiscordUrl(AppStore.view.discordUrl)` are both present, then the note. It reads again when `rememberLive(LiveTopic.COMMUNITY, loaded)` counts up and on a pull down; a draft has no topic, so it reads again when `Foreground.resumes` changes. A later read replaces the page in place: rows are keyed by their project ids, the scroll position holds, and loading shapes show only while there is nothing to show.
- [ ] **Step 5: TalkBack:** a card reads "{name}, {kind}, made by {maker}, {description}" with the action "See details"; Open reads "Open {name}". Pictures are silent.
- [ ] **Step 6: Register** the module and route. It is not a `Feature`, so it can't become a tab.
- [ ] **Step 7: Run** `./kotlin build`, `./kotlin test`, `mise run detekt`. Expected: PASS.
- [ ] **Step 8: Commit** `feat(community): community projects page`

### Task 6: The big project

**Files:**
- Create: `features/community/src/vitapmate/features/community/TopProject.kt`, `features/community/test/vitapmate/features/community/TopNameTest.kt`, `design/.../StatusBarIcons.kt` with Android and iOS sides
- Modify: `CommunityScreen.kt`

**Interfaces:**
- Produces: `@Composable internal fun TopProject(...)`, `@Composable internal fun TopInvite(onAdd: () -> Unit)`, `internal fun topNameSize(longestWordFits: (Int) -> Boolean, lines: (Int) -> Int): Int`, `@Composable expect fun StatusBarIcons(dark: Boolean)`.

- [ ] **Step 1: Write failing tests** for `topNameSize`: sizes are tried in the order 44, 36, 30, 24; the first where the longest word fits and the name takes at most 3 lines wins; if none does, 24.
- [ ] **Step 2: Run** `./kotlin test -m community`. Expected: FAIL.
- [ ] **Step 3: Implement** as §4 "Page with a big project": fill is `primary` with `readableOn`, or the tint's scheme; picture cut to the theme's hero shape over a larger, darker copy; Open inside a local `MaterialTheme` with fill and text swapped; the bar turns plain once the area has scrolled away; status bar icons follow and are put back on leaving.
- [ ] **Step 4: Nothing listed and applications open:** `TopInvite` with "Be the first" and "Add your project".
- [ ] **Step 5: Run** `./kotlin test`, `./kotlin build`, `mise run detekt`. Expected: PASS.
- [ ] **Step 6: Commit** `feat(community): big project spot`

### Task 7: The card on More

**Files:** Create `CommunityMoreCard.kt`; modify `shell/src/vitapmate/MoreScreen.kt`

**Interfaces:** Produces `@Composable fun CommunityMoreCard(onSeeAll: () -> Unit)`. Consumes `rememberProjectOpener`.

- [ ] **Step 1: Build it** to the approved look: title "Community projects", "See all", the first of `page.more` with Open, then up to four icons. Open and each icon open that project through the opener; the rest of the card and "See all" open the page. Icons are 58 dp with the project's name read aloud.
- [ ] **Step 2: States:** no card when nothing is kept, `show_on_more` is false, or there is nothing to show; with no projects and `apply` present it says "Be the first" and opens the page.
- [ ] **Step 3: Place it** after the feature groups and before "App". It draws the kept page first, then reads again when `rememberLive(LiveTopic.COMMUNITY, …)` counts up, following only while `LocalPageVisible` is true.
- [ ] **Step 4: Run** `./kotlin build`, `./kotlin test`, `mise run detekt`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(community): card on the More page`

### Task 8: Seeing the draft

**Files:** Modify `rust/vmate-domain/src/policy/settings_rows/rows.rs` and its tests, `features/developer/src/vitapmate/features/developer/DeveloperScreen.kt`, `Shell.kt`, `ShellNav.kt`, `CommunityScreen.kt`

**Interfaces:** Produces `SettingAction::PreviewCommunity`, row id `dev.community_draft`, and `Route.CommunityDraft(code: String)` with its saver.

- [ ] **Step 1: Write a failing test** in the settings rows tests: the row "Community draft" / "See the page before students do" follows "Preview an update".
- [ ] **Step 2: Run** `cargo test -p vmate-domain settings_rows`. Expected: FAIL.
- [ ] **Step 3: Implement:** the row opens `TextDialog` ("Code from Discord", "Show"), then `CommunityScreen(draftCode = code)` with "Draft" in the title. A wrong code shows "This code doesn't work any more". In a draft, Open always asks and records nothing.
- [ ] **Step 4: Run** `cargo test -p vmate-domain`, `mise run bindings`, `./kotlin build`, `./kotlin test`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(community): see the draft page from Developer options`

### Task 9: Docs and a full check

**Files:** Modify `AGENTS.md` (feature count; its "New screen" row points to `app/` for files now in `shell/`), `CHANGELOG.md` if the repo's release notes are written as work lands

- [ ] **Step 1:** Update the docs above. Leave `backend/guides/updates.json` for the release, which knows the version code. The line is "See apps and websites made by VIT-AP students, in More".
- [ ] **Step 2: Run** `mise run check-changed`. Expected: every check passes.
- [ ] **Step 3: Search** the new strings for the forbidden words in Global Constraints. Expected: none.
- [ ] **Step 4: Commit** `docs: community projects`
- [ ] **Step 5: Emulator pass, only once the owner asks for it**, against a local Convex with sample projects: light, dark, each theme pack (look at the big spot's button in Cyberpunk, Notebook and Nothing), largest text, 320 dp, TalkBack, airplane mode with and without a saved page, publishing and hiding from the local server while the page and the More card are open, 60 projects scrolled while watching memory, and how long a first visit without internet takes to say so.

## Not in this plan (owner's OK needed)

Releasing the app. It goes out only after the server half is live.
