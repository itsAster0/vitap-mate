# Community projects: app design

Design only. Read together with `2026-12-12-community-projects-server.md`. File and line references are to the working copy at 3.2.9 (3002903). Nothing here was built or run. Section 11 lists what could not be checked.

## Summary
- **Live while on screen, with the last good page kept.** A change on the server tells the screen to read again (`LiveTopic`, as Feedback does). Rust reads `community:page`, checks it, keeps it in one file, and hands Kotlin rows that are ready to draw. Nothing new in the app-wide state.
- **Icons are fetched by name, once.** The name changes with the picture, so a kept icon is never asked for again.
- **One new module, `features/community`**, with the page and the More card. Sheets, buttons, badges, theme colours and the kept-copy-first loader already exist.
- **The contract works as it is.** Both changes the server half made (`community:preview`, icon address) fit. Three small additions to its rules are in section 10.
- **Two things differ from the drawing:** a picture card left alone in its row becomes a wide card, and the bar turns plain once the big project has scrolled away.

## What is reused
| Need | Existing code |
|---|---|
| Public call without sign-in, 15 s limit | `Core::public_call` (`rust/vmate-core/src/remote/backend/rpc.rs:199`, `:21`) |
| One kept file with the server's answer and what the student has seen | the shape of `client_config.json` (`remote/config.rs:37-50`), `write_plain` (`store.rs:203`) |
| Capped download to a file, written atomically | `refresh_guide` (`rust/vmate-core/src/guides.rs`), 2 MiB cap |
| Parsing one part at a time so a bad one is dropped | `forwarding` in the same file |
| Safe https links | `sanitize_https_url` (`rust/vmate-domain/src/client_config.rs:881`) |
| Kept copy first, then the new one; problem only when there is nothing to show | `rememberGuide` (`design/src/vitapmate/ui/Guide.kt`) |
| Errors "can't reach" and "app too old" | `GuideError` (`rust/vmate-domain/src/guides.rs`) |
| Sheets, buttons, empty and problem views, loading shapes | `AppSheet`, `Button`, `EmptyView`, `ProblemView`, `Skeleton` in `design/src/vitapmate/ui/` |
| Icon shape that follows the theme | `ThemeBadge`, `badgeShape` (`HeroCookie.kt:35`, `system/ThemePack.kt:87`) |
| Colours from one colour | `seededColorScheme` (`design/src/vitapmate/ui/system/SeedColor.kt:19`) |
| Discord link check | `safeDiscordUrl` (`design/src/vitapmate/ui/DiscordIcon.kt:19`) |
| Card on More drawn from kept data | `shell/src/vitapmate/WrappedCard.kt` |

## 1. Rust

### Which existing way
| | `guides.rs` way | `config.rs` way | Chosen mix |
|---|---|---|---|
| Asks | When opened | Live while on screen, plus in the background | When opened, then live while on screen |
| Over | HTTP file with ETag | Convex | Convex, as the contract says |
| Reaches Kotlin by | Return value | App-wide state push | Return value |
| Kept in | `cacheDir` | `filesDir` | `filesDir` |
| Size | Small | About 590 lines: generations, timers, watch | About 120 lines |

**Live changes** use `Core::live_watch` (`remote/backend.rs:213`) and `rememberLive` (`core/src/vitapmate/data/Live.kt`), which say "it changed, read it again":
- New `LiveTopic::Community` for `community:page` with `{}`, the same arguments as the read. The read that follows is answered from the watch, with no second request.
- It is the first public topic. It skips the feature flags and `ensure_identity`, so it works signed out, without an invite and in the demo. It also doesn't hold the sign-in renewal (`Renewal::watch`), which exists for private topics.
- Rust already stops watches when the app leaves the screen and starts them again on return.
- If the watch can't start or drops, the page still reads once on open, on a pull down and on coming back. No banner shows, since the kept page is still there.
- A project's `until` passing is not a server change, so an open page drops it at its next read.

Cost: the whole page comes each time, about 3 to 5 KB for 10 projects and 25 KB at 60 (estimates).

### Files
- `rust/vmate-domain/src/community.rs`: parsing and view types. Pure, `now` is passed in.
- `rust/vmate-core/src/community.rs`: asking, keeping, icons, first opens.

### The kept file: `filesDir/community.json`
```rust
struct StoredCommunity {
    server: String,                    // a copy from another server is not shown
    page: Option<Value>,               // as it came, so a newer app can read fields an older one ignored
    opened: BTreeMap<String, String>,  // project id -> host of the link the student agreed to open
}
```
- Guarded by one new lock in `store::Locks`. Writes happen only when something changed.
- Not in `STUDENT_FILES`: the page is public and `opened` belongs to the phone. It survives sign-out.
- A damaged file reads as empty, and the page is asked for again.
- Entries in `opened` whose project has left the page are removed when a new page is saved.

### Reading the page
`community::read(raw: &Value, now: i64) -> Result<CommunityPage, GuideError>` is used for the kept copy, a new page and a draft, so all three follow the same rules.

| Input | Result |
|---|---|
| `schema` is not 1 | `NeedsUpdate`. The kept page stays and is still shown |
| Not an object, or no `sections` list | `Unreachable`. The kept page stays |
| A project that can't be read, or has no id, name or usable `url` | That project is dropped, the rest stay |
| Same project id twice, `top` included | The first one stays. Two equal keys would crash the list in Compose |
| Link not `https`, with a user name in it, a `\`, or a host that isn't plain ASCII | Project dropped. For `sourceUrl`, only that row is dropped |
| Unknown `kind` | Label "Project", button "Open" |
| Unknown `size` | Normal card |
| Unknown `color`, or `icon` with a missing or bad `tint` | Theme colours |
| `icon` not matching `[0-9A-Za-z_-]{1,64}` | No icon, so the letter shows. It also can't leave the icon folder |
| `until` at or before now | Project dropped. A dropped `top` leaves no big project |
| A section with nothing left | Dropped |
| `showOnMore` missing | Shown. Missing `apply` means closed |
| Control characters, direction overrides, repeated spaces | Removed. Descriptions keep single line breaks |

Limits, set above the server's so it can raise its own without an app update: 100 projects, 20 sections, 60 characters for names and titles, 600 for descriptions, 500 for links. Extra projects are dropped and long text is cut with "…". An answer over 256 KB is not kept.

`until` is checked on every read, so an ended project disappears without internet. A phone with a wrong clock gets it wrong. That is acceptable here. A page left open past the time keeps showing the project until it is read again.

Two changes to `sanitize_https_url`: make it `pub(crate)`, and refuse `@` in the host part, which it accepts today (`https://google.com@evil.example`). Its other callers gain from that too.

### Asking
`fetch_community` calls `public_call(flow, Kind::Query, "community:page", {})`, reads the answer, keeps it if good, then deletes kept icons that the page no longer names. Any failure leaves the kept page alone. With no server set, or a server without this query, it returns `Unreachable`.

## 2. Icons
**Address:** `{server}/community/icons/<icon>`, from the server half.

**Keeping:** `cacheDir/community/<icon>`. If the file exists, its path is returned with no request. Otherwise it is downloaded with the body of `refresh_guide`, changed to take a web path and a file instead of assuming `guides/`. Android may clear this folder when storage is low. Icons then download again, and the page itself is safe in `filesDir`.

**When:** each icon loads when its card comes into view (`LazyColumn`). With 50 projects a student who doesn't scroll downloads about 6. A failed one is tried again the next time its card appears.

**Removing:** only after a new page was saved, by listing the folder (`fs.list_dir`, `fs.remove_file`). No dates or counters.

**Memory:** a 1024 px picture takes 4 MB once decoded. `decodeImageFile` (`AvatarPhoto.kt:63`) always decodes at full size today, so:
- Give it an optional longest side. Android uses `inSampleSize`, halving until the long side is 768 px or less, so a picture takes at most 2.3 MB. iOS scales after decoding.
- `ProjectPictures` in `design`, next to `AvatarPhoto` and built like it (a lock and a map), holds the 12 used last: at most 28 MB, usually much less. `VitapmateApp.onTrimMemory` clears it with `AvatarPhoto`.
- It lives in `design` because `decodeImageFile` is internal there.

**While loading, or with no icon:** the project's first letter, large, in `badgeShape(BadgeRole.Hero, variant)` over the project's colour. Rust picks `initial` (the first whole character, so an emoji survives) and a steady `variant` from the id. The picture fades in over it. There is no separate loading look, so nothing jumps and a missing icon looks intended.

Pictures are drawn with `ContentScale.Crop` over the same colour, so see-through icons and slightly uneven sides work.

## 3. What Kotlin gets
Methods on the existing `Core` export in `rust/vmate-ffi/src/tools.rs`, next to the guides (`:305-343`):

```rust
pub fn cached_community(&self) -> Option<CommunityPage>;
pub async fn fetch_community(&self, flow: String) -> Result<CommunityPage, GuideError>;
pub fn cached_community_icon(&self, icon: String) -> Option<String>;                     // file path
pub async fn fetch_community_icon(&self, flow: String, icon: String) -> Result<String, GuideError>;
pub fn open_community(&self, flow: String, id: String, url: String, agreed: bool) -> bool;
pub async fn fetch_community_draft(&self, flow: String, code: String) -> Result<Option<CommunityPage>, GuideError>;
```

`open_community` returns true when the link may open now. The first call for a project returns false and the sheet shows. "Open" in the sheet calls it with `agreed = true`, which records the host and returns true. If a project's link later moves to another host, the sheet shows once more.

```rust
pub struct CommunityPage {
    pub title: String,                      // "Community projects" when empty
    pub top: Option<CommunityProject>,
    pub sections: Vec<CommunitySection>,
    pub apply: Option<CommunityApply>,      // None when closed
    pub more: Vec<CommunityProject>,        // for the More card: big project first, at most 5; empty = no card
}
pub struct CommunitySection { pub title: Option<String>, pub rows: Vec<CommunityRow> }
pub struct CommunityRow { pub projects: Vec<CommunityProject> }   // 1 = wide card, 2 = picture cards
pub struct CommunityApply { pub title: String, pub body: String }
pub struct CommunityProject {
    pub id: String, pub name: String, pub maker: String, pub description: String,
    pub kind_label: String,                 // "App", "Website", "Tool", "Project"
    pub open_label: String,                 // "Open app", "Open website", "Open"
    pub url: String, pub host: String, pub source_url: Option<String>,
    pub icon: Option<String>, pub initial: String, pub variant: i32,
    pub tint: Option<u32>,                  // 0xRRGGBB; None = theme colours
}
```

**Rows are made in Rust.** Cards pair up in order. A wide project ends the current row. A card left alone (last in its section, or just before a wide one) gets its own row and is drawn wide. This avoids a hole beside it and keeps the owner's order.

`more` is empty when `showOnMore` is false or there are no projects.

## 4. Screens

### Module and route
- `features/community/`, with `module.yaml` copied from `features/wrapped/module.yaml`. It exposes `CommunityScreen()` and `CommunityMoreCard()`.
- `const val COMMUNITY = "community"` next to `FEEDBACK` (`design/src/vitapmate/ui/ShellNav.kt:25`), one line in `Entry` (`shell/src/vitapmate/Shell.kt:464`) and the id in the check at `Shell.kt:146`.
- **Not a `Feature`.** A `Feature` can be picked as a tab and gets the semester and account buttons. Feedback is done the same way.

### Composables
| Composable | Draws | Uses |
|---|---|---|
| `CommunityScreen` | Loads the page, picks the state, holds the sheet's project id | `rememberGuide`, `PullToRefreshBox` as in `PageScaffold.kt:106` |
| `TopProject` | Coloured area under the bar, shape, name, Open | `badgeShape`, `Button` |
| `PictureCard` | 120 dp picture, name on 1 line, description on 2, Open | `Surface`, `Button` Tonal |
| `WideCard` | Picture on the left, text and Open on the right | same |
| `ProjectPicture` | Picture or letter | `rememberProjectPicture` (new, in `design`), `ThemeBadge` |
| `ProjectSheet` | Details, or the first-open text, in one sheet | `AppSheet`, `Button` |
| `AddProjectBox` | The box at the end | `Surface`, `DiscordIcon` |
| `CommunityMoreCard` | The card on More | `Surface`, `ProjectPicture` |

Sizes from the drawing: 14 dp at the sides, 10 dp between cards, radius 26, wide card at least 132 dp high, 48 dp buttons, section titles 20 sp bold. Corners come from `AppTheme.shapes`, so packs with square corners keep them.

`rememberGuide` needs one more value, `loading`, for the pull-down indicator. The other callers ignore it.

### Page with a big project
- Own layout: a `LazyColumn` whose first item is the coloured area, running under the status bar, with the back button and title drawn over it. Once it has scrolled past, the bar gets the normal background and text colour.
- **The name** takes the left half. It uses the largest of 44, 36, 30 and 24 sp at which the longest word fits the width and the whole name fits 3 lines. Below that it ends with "…". The full name is in the details sheet.
- **The picture** is cut to the theme's hero shape and runs off the right edge over a larger, darker copy of the shape.
- Tapping the area opens details. The button opens the link.
- **The status bar's icons** follow the theme only (`app/src/vitapmate/MainActivity.kt:98`). A small `StatusBarIcons(dark: Boolean)` (Android `isAppearanceLightStatusBars`, nothing on iOS at first) sets them while the colour is behind them and puts them back when the page closes or the bar turns plain.

### Page without a big project
The normal `Page(title, COMMUNITY)` with the same list.

### Colours stay readable
I tried every hue and strength through `seededColorScheme` with a script:

| Pair | Lowest contrast, light | Lowest contrast, dark |
|---|---|---|
| `primary` / `onPrimary` | **1.98** (yellow-green) | 6.91 |
| `primaryContainer` / `onPrimaryContainer` | 7.96 | 4.59 |

So:
- **Cards** with icon colours use the container pair for the letter and the Open button. It always passes 4.5.
- **The big area** uses `primary` with `onPrimary` if that reaches 4.5, otherwise pure black or white, whichever is stronger. One of the two always reaches 4.58. One function, `readableOn(fill)`, does this, and it also covers the theme's own accent.
- Text is never drawn over a picture.
- The scheme for a tint is remembered, not worked out on each draw.

The Open button in the big area is the normal `Button` inside a local `MaterialTheme` whose `primary` and `onPrimary` are the area's text and fill, so it keeps each pack's shape.

### Sheets
One `AppSheet`, holding the project's id in `rememberSaveable`. It closes if the project leaves the page.
- **Details:** picture, name, type, "Made by …", full description (scrolls), source code row when there is one, the link's host, Open.
- **First open:** picture, name, three short lines, the host, "Open" and "Not now". From the details sheet the content changes in place, so two sheets never stack. Closing it records nothing.
- Source code opens directly. The first-open question is about the project's own site.

### Opening links
`runCatching { uri.openUri(url) }` with an error toast is written twice already (`ContactLinks.kt` and `UpdatesScreen.kt`). This is the third use, so move it to `rememberOpenLink()` in `design` and use it in all three.

### Add your project
Shown when `page.apply` is present **and** `safeDiscordUrl(AppStore.view.discordUrl)` gives a link. It opens the Discord server. The note below it always shows.

### The More card
- The big project's picture and name, up to four more icons, and "See all". The whole card is one button.
- Placed **after the feature groups and before "App"** (`MoreScreen.kt:106-136`), so it doesn't push the daily tiles down when it first appears.
- Reads the kept page first, then follows `LiveTopic.COMMUNITY` while More is the page on screen. The tab stays in memory while hidden, so it follows only while `LocalPageVisible` is true (`core/src/vitapmate/data/Page.kt:36`).
- Nothing kept, or `more` is empty: no card and no empty space. A failed read means no card, as in `WrappedCard.kt`.

## 5. States
| Situation | What shows |
|---|---|
| First open | Loading shapes: one tall, then four cards |
| First open, no internet | `ProblemView` "Couldn't load page" with "Try again" |
| Kept page, no internet | The kept page, no message. Kept icons show, others show the letter. Open hands over to the browser, which says there is no internet |
| Nothing listed | Applications open: the big area with "Be the first" and "Add your project". Closed: `EmptyView` "Nothing here yet" |
| Hidden by the owner (`showOnMore: false`) | The card goes at once on phones showing More, and on others when they next show it. More is the only way in, so this hides the page |
| Page newer than the app understands | The kept page. Without one, "Update the app" |
| A draft code that is wrong or too old | "This code doesn't work any more" |
| Demo account | The same public page. It holds nothing personal, so `demo.json` doesn't change |
| Student without an invite | With `server_invite_only` they reach More and see it. With full `invite_only` the whole app waits behind the invite screen, as today |
| No server set | No card |

**What keeps working**
| Down | Works | Doesn't |
|---|---|---|
| Convex | Kept page and icons, Open, ended projects disappearing | New changes, icons not seen before, first open |
| Discord | Everything in the app | The add box opens a page that may not load |
| Network | Kept page and icons | Everything else |
| VTOP | Everything. This never touches VTOP | |

## 6. Themes, sizes and reading aloud
- **Light and dark:** only theme colours and the pairs above. No fixed colours from the drawing.
- **Theme packs:** all eight define `badgeShape`, so icons become a stamp, star, octagon and so on. Liquid Glass, Holiday and Retro Pixel buttons read `MaterialTheme.colorScheme`, so the big area's button follows. Cyberpunk, Notebook and Nothing need a look in step 5. If one ignores it, use its own Primary button there.
- **Large text:** above 1.3 every project is drawn as a wide card, and heights are minimums, so cards grow. The big name may shrink through its sizes, but never below 24 sp times the student's setting.
- **Small phones (320 dp):** two cards of about 141 dp still fit "Open". Wide pictures shrink to 104 dp.
- **Wide screens:** content at most 640 dp wide, centred. The coloured area fills the width.
- **TalkBack:** a card is one stop, "Block Finder, website, made by …, description", with the action "See details". Open is a second stop, "Open Block Finder". Section titles are headings. Pictures and shapes are silent. The first-open sheet reads its title first.
- **Touch:** every target is at least 48 dp, Open buttons included. The smaller ones in the first drawing grow to that.
- **Less motion:** the fade is the only movement added.
- **iOS:** everything is common code except decoding (already has both sides) and `StatusBarIcons`.

## 7. Preview of the draft
There are no links that open the app: the manifest has no `https` or custom link, and `OpenRequest` is for our own notifications. Adding one is more work than a code.

**Cheapest version, in Developer options:**
1. A row "Community draft" in `rust/vmate-domain/src/policy/settings_rows/rows.rs`, next to "Preview an update" (`:817`), with a new `SettingAction::PreviewCommunity`.
2. It opens `TextDialog` for the 8-character code from Discord.
3. "Show" opens the same screen on `fetch_community_draft(code)` with "Draft" in the title. Pull down to see changes made in Discord since.

The draft is never kept, never reaches the More card, and its Open buttons always ask and record nothing. The code travels in the route, so the page survives rotation.

About 60 lines of Kotlin and 30 of Rust. It is the last step and can be left out. The other choice is to publish and look, with Hide for mistakes. I would build it: the owner arranges pictures and colours that Discord can't show.

## 8. Every text students see
From the server: page title, section titles, names, descriptions, makers, and the add box's title and line.

| Where | Text |
|---|---|
| More card | "Community projects" / "Made by VIT-AP students" / "See all" |
| Card and big area | "Open", "Open app", "Open website" |
| Details | "Made by {maker}" / "App", "Website", "Tool", "Project" / "Source code" / "Opens {host}" |
| First open, title | "Open {name}?" |
| First open, lines | "Made by a student, not by Vitap Mate." / "It opens outside this app, at {host}." / "Never enter your VTOP password there." |
| First open, buttons | "Open" / "Not now" |
| Add box button | "Add" |
| Note at the end | "Made by students, not by Vitap Mate. Never enter your VTOP password on other sites." |
| Nothing listed | "Nothing here yet" / "Projects made by students will show up here." |
| Couldn't load (existing) | "Couldn't load page" / "Check your internet connection and try again." / "Try again" |
| App too old (existing) | "Update the app" / "This page needs a newer version of the app." |
| Link didn't open (existing) | "Couldn't open the link" / "No app on this phone can open it." |
| What's new | "See apps and websites made by VIT-AP students, in More" |
| Reading aloud only | "See details", "Open {name}", "Add your project on Discord" |
| Developer only | "Community draft" / "See the page before students do" / "Code from Discord" / "Show" / "This code doesn't work any more" |

## 9. Tests and everything touched

### Tests, at the lowest layer
| Layer | Covers |
|---|---|
| `vmate-domain/src/community.rs`, tables in a loop | Every row of the reading table; limits; `until` one second before, at and after; rows for 0 to 5 cards with a wide one in each place; `more` with and without a big project; repeated ids; `initial` for emoji and other scripts |
| Same, shared example | `rust/vmate-shared/vectors/community_page.json`, which the backend test also checks against its own output |
| `vmate-domain/src/client_config.rs` | `@` in a link's host is refused |
| `vmate-core/src/community/tests.rs`, with the fakes used by `remote/config/tests.rs` and `guides/tests.rs` | Kept page survives a failure, a bad answer and schema 2; another server's copy isn't shown; a kept icon makes no request; unused icons go only after a good page; an icon over 2 MiB is refused; first open asks, then doesn't, then asks after a host change; the draft is never kept; sign-out keeps the file |
| `vmate-core/src/store/corruption_tests.rs` | `community.json` as one more row |
| `design/test` | `readableOn` reaches 4.5 over a grid of hues; picking the name's size |
| Emulator, with the owner's OK | Light, dark, each pack, largest text, 320 dp, TalkBack, airplane mode, 60 projects scrolled for memory |

### Seams, contracts and docs
| Item | Change |
|---|---|
| BoltFFI bindings | Regenerate with `mise run rust-android-dev`. 6 exports and 6 types |
| `rust/ARCHITECTURE.md` | Module lists, export count (174 to 180, `:17` and `:132`), a `community.json` row and the icon folder in the storage table (`:518`) |
| `project.yaml`, `shell/module.yaml` | The new module |
| `AGENTS.md` | Feature count; a Seams row for the page's shape (the server half adds the same row, so add it once). Its "New screen" row points to `app/` for files that are now in `shell/`, worth fixing then |
| `backend/guides/updates.json` | One line with `since` set to the release's version code |
| `backend/API.md`, `backend/README.md` | Server half |
| Old apps | Not affected. They never ask for the page |
| No change | `demo.json`, `proguard-rules.pro` (plain exports and data only), `spec_contract.txt`, `route.rs`, the proxy's trimming, the extension, `vtop-mcp`. None of them see this page |

Run `mise run check-changed` at the end of each step.

## 10. Contract
Accepted from the server half: `community:preview { code }`, `/community/icons/<icon>`, `tint` as `#RRGGBB` or null, `top` never repeated, the Discord link from `access:check`.

Asked of it, all small:
1. Project ids stay the same for a project's whole life and are never reused. The first-open record depends on it.
2. Links are sent with the host in plain ASCII (`xn--…`). The phone drops anything else. Section 4 of the server half suggests this is already so.
3. Both halves test the same `community_page.json`.

Phones showing the page or the More card see a change at once. The draft preview is the exception: it updates on a pull down or on coming back to the app, because a topic carries no code.

## 11. Build order and open points

### Steps
1. Domain: types, reading, rows, shared example, tests. No visible change.
2. Core and exports: ask, keep, icons, first opens. Regenerate bindings.
3. `design`: smaller decoding, `ProjectPictures`, `rememberProjectPicture`, `readableOn`, `rememberOpenLink`, `loading` in `rememberGuide`.
4. Module and route: page without a big project, cards, both sheets, add box, all states. Usable from here.
5. Big project area, bar change, status bar icons, a pass over the theme packs.
6. More card. This is the step that shows it to students, so it ships only after the backend is live.
7. Developer preview (optional).
8. `updates.json`, docs, emulator pass.

Steps 1 and 2 can be built against the shared example before the server half is done.

### Not verified
- Nothing was compiled. `Option<u32>` and the `Result<Option<…>>` export follow patterns already in `vmate-ffi` (`account.rs:52`).
- How fast `public_call` fails with no internet. Its limit is 15 s, so a first open without internet may show loading shapes that long.
- Whether the demo account's `public_call` reaches the server. The same call is used for the app's settings from the server, so it should.
- The button colours in Cyberpunk, Notebook and Nothing.
- Changing status bar icons for one page on iOS.
- Page sizes in KB and picture memory are worked out, not measured.

### Settled
1. Live changes are in the first version (owner).
2. The draft preview is in the first version, as the last step.
