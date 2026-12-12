# Community Projects: Server and Discord Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Students apply for a place on the Community projects page from Discord, the owner arranges and publishes the page from Discord, and phones read it from Convex.

**Architecture:** The page is one document stored twice in Convex, `draft` and `live`. Pure rules (moves, limits, public view) sit in `lib/community.ts`; queries, mutations and actions in `community.ts`; Discord messages and forms in `lib/discordCommunity.ts`. Clicks are routed by the existing `handleDiscordInteraction`.

**Tech Stack:** Convex 1.51 (self-hosted), TypeScript strict, vitest 5 with convex-test, Discord HTTP interactions.

**Spec:** `docs/superpowers/specs/2026-12-12-community-projects-design.md` (wins on conflict), details in `docs/superpowers/specs/2026-12-12-community-projects-server.md`. Section numbers below (§) point to the second file.

## Global Constraints

- Work in `backend/` unless a path starts elsewhere. No new package, service or env value.
- Local only. Never run `convex deploy`, `bun run deploy` or `bun run discord:register`.
- VCS is `jj --no-pager`. Commit only if the owner has said commits are fine; otherwise skip every Commit step.
- No `any` in non-test code; prefer `type` over `interface`.
- Limits: 60 projects, 10 sections; names, maker, section title, page title and apply title 40 characters; description 300; apply line 120; links 300; decline reason 300; 2 waiting applications per student.
- Icons: PNG, JPEG or WebP by content, at most 512 KB, sides 128 to 1024 px, long side at most 1.25 × short side.
- Links are `https:` only, no user name or password, stored in normalised form (host in plain ASCII).
- Every `cp:*` id and `/community` checks `isDiscordAdmin` before reading or changing anything.
- Student text is escaped in embeds and messages. Mentions are always off.
- Project ids never change and are never reused.
- Logs hold application, project and Discord user ids only.
- Public text has no technical words and no AI mentions.

## Review Focus

1. **Discord sends a click twice or the owner double-clicks Approve:** one project, one message to the student. (Task 4)
2. **The owner presses Publish on a panel drawn before another change:** nothing is published and the panel redraws. (Task 5)
3. **A student pastes a link with no scheme, with spaces around it, or `http://`:** the first two work, the third is refused with what they typed given back. (Task 3)
4. **A renamed text file or a huge picture is uploaded as the icon:** the application survives without it and says why. (Task 2)
5. **60 projects with the longest names, all made of characters Discord escapes:** every message stays inside Discord's limits. (Task 5)

## File Structure

| File | Responsibility |
|---|---|
| `convex/lib/community.ts` (new) | Types, limits, text cleaning, moves, public view, what is unpublished, dates. No I/O |
| `convex/lib/image.ts` (new) | Recognise a picture and read its size from bytes; average colour from a thumbhash |
| `convex/lib/discordCommunity.ts` (new) | Builds every message, form and button id, and reads ids back |
| `convex/community.ts` (new) | Public queries, internal mutations and actions |
| `convex/community.test.ts`, `convex/lib/image.test.ts` (new) | Tests |
| `convex/schema.ts`, `convex/sweeps.ts`, `convex/http.ts`, `convex/discord.ts`, `convex/lib/rateLimits.ts`, `dev/discord-register.ts` | Small additions |
| `rust/vmate-shared/vectors/community_page.json` (new) | The contract, tested by both sides |

---

### Task 1: The page: storage, rules, publish and the public query

**Files:**
- Create: `convex/lib/community.ts`, `convex/community.ts`, `convex/community.test.ts`, `rust/vmate-shared/vectors/community_page.json`
- Modify: `convex/schema.ts`

**Interfaces:**
- Produces, `lib/community.ts`:

```ts
export type Kind = "app" | "website" | "tool";
export type Project = {
  id: string; name: string; maker: string; description: string; kind: Kind;
  url: string; sourceUrl: string | null; size: "wide" | "card"; color: "theme" | "icon";
  icon: string | null; tint: string | null; until: number | null;
  hidden: boolean; makerDiscordId: string;
};
export type Section = { id: string; title: string | null; projects: Project[] };
export type Page = {
  title: string; showOnMore: boolean;
  apply: { open: boolean; title: string; body: string };
  topId: string | null; sections: Section[];
};
export type PublicProject = Omit<Project, "hidden" | "makerDiscordId">;
export type PublicPage = {
  schema: 1; revision: number; title: string; showOnMore: boolean;
  apply: Page["apply"]; top: PublicProject | null;
  sections: { id: string; title: string | null; projects: PublicProject[] }[];
};
export const MAX_PROJECTS = 60; export const MAX_SECTIONS = 10;
export function emptyPage(): Page;
export function publicPage(page: Page, revision: number, nowSecs: number): PublicPage;
export function findProject(page: Page, id: string): { section: number; index: number; project: Project } | null;
export function addProject(page: Page, project: Project): Page;               // end of the last section
export function patchProject(page: Page, id: string, patch: Partial<Omit<Project, "id">>): Page;
export function removeProject(page: Page, id: string): Page;                  // clears topId when it was the top
export function moveProject(page: Page, id: string, by: -1 | 1): Page;
export function moveToSection(page: Page, id: string, sectionId: string): Page;
export function setSize(page: Page, id: string, size: "big" | "wide" | "card"): Page;
export function addSection(page: Page, id: string, title: string | null): Page;
export function renameSection(page: Page, id: string, title: string | null): Page;
export function moveSection(page: Page, id: string, by: -1 | 1): Page;
export function removeSection(page: Page, id: string): Page;
export function unpublished(draft: Page, live: Page): string[];               // one short line per difference
export function cleanLine(raw: string, max: number, what: string): string;    // one line, required
export function cleanDescription(raw: string): string;                        // keeps single line breaks
export function cleanLink(raw: string): string;                               // adds https:// when there is no scheme
```

  All of these are pure: they return a new page and throw `badRequest` (from `lib/errors`) for an unknown id or a broken limit.
- Produces, `community.ts`: `page` (public query, `{}`), `adminView` (internal query → `{ draft: Page; draftRevision: number; live: Page; liveRevision: number }`), `edit` (internal mutation, `{ change }` as below), `publish` (internal mutation, `{ revision: number }` → `{ ok: boolean }`), and a helper `editBoth(ctx, fn: (page: Page) => Page)`.

```ts
// The one validator for owner changes; each op maps to one function above.
type Change =
  | { op: "patch"; id: string; patch: { name?; maker?; description?; kind?; url?; sourceUrl?; color?; until? } }
  | { op: "size"; id: string; size: "big" | "wide" | "card" }
  | { op: "move"; id: string; by: -1 | 1 }
  | { op: "section"; id: string; sectionId: string }
  | { op: "hide"; id: string; hidden: boolean }        // both copies
  | { op: "remove"; id: string }                       // both copies; only when hidden
  | { op: "addSection"; title: string | null }
  | { op: "renameSection"; sectionId: string; title: string | null }
  | { op: "moveSection"; sectionId: string; by: -1 | 1 }
  | { op: "removeSection"; sectionId: string }
  | { op: "words"; title: string; applyTitle: string; applyBody: string }
  | { op: "noTop" }
  | { op: "showOnMore"; on: boolean }
  | { op: "applyOpen"; open: boolean };                // both copies
```

- [ ] **Step 1: Write the shared example** `rust/vmate-shared/vectors/community_page.json` with keys `now` (1800000000), `stored` (a `Page`) and `page` (the exact `PublicPage` with revision 7). `stored` holds: a top project with `color: "icon"` and `tint: "#1F7A5C"`; section "Study help" with one wide and two card projects, one of them hidden; an untitled section whose only project has `until` 1799999999; a project with `until` 1800000001, `sourceUrl` set and no icon. Maker is always "Student name" and hosts end in `.example`.

- [ ] **Step 2: Write failing tests** in `convex/community.test.ts` (setup and helpers as in `convex/feedback.test.ts`):

```ts
it("matches the shared example", () => {
  expect(publicPage(vector.stored as Page, 7, vector.now)).toEqual(vector.page);
});
it("is an empty page before anything is published", async () => {
  expect(await t.query(api.community.page, {})).toEqual({
    schema: 1, revision: 0, title: "Community projects", showOnMore: false,
    apply: { open: false, title: "Made something?", body: "Add your project on our Discord" },
    top: null, sections: [],
  });
});
it("shows draft changes only after publishing", async () => {
  // seed a draft with project "a"; page has no sections; publish with the draft's revision; page has "a"
});
it("refuses to publish an older draft", async () => {
  // take revision r, edit, publish({ revision: r }) → { ok: false } and the page is unchanged
});
it("hides, shows, removes and closes applications at once on both copies", async () => {
  // rename "a" in the draft, then hide it: the page loses "a"; show it: the page has "a" with its OLD name
  // remove while not hidden throws; after hiding it is gone from draft and live
});
```

  And a table of pure cases for `lib/community.ts`: `moveProject` past the end of a section goes to the start of the next and past the first goes to the end of the previous; at the very ends the page is unchanged; `setSize(…, "big")` sets `topId` and leaves the place, and `"card"` on the top clears `topId`; only one top at a time; `removeSection` moves projects to the end of the section above (below for the first) and throws for the last one; the 61st project and the 11th section throw; `cleanLink(" example.com/a ")` is `https://example.com/a`, `cleanLink("http://example.com")` throws, `cleanLink("https://a@b.com")` throws, `cleanLink("https://exämple.com")` has an `xn--` host; `cleanLine` collapses line breaks, drops control and direction-override characters and keeps a joined emoji whole; `unpublished` is empty for equal pages and names a moved, an added and a renamed project.

- [ ] **Step 3: Run** `bunx vitest run convex/community.test.ts`. Expected: FAIL, modules missing.
- [ ] **Step 4: Add tables** to `convex/schema.ts`: `communityPages` (the `Page` fields plus `key`, `revision`, optional `preview: { code, expiresAt }`, `updatedAt`; index `by_key`).
- [ ] **Step 5: Implement `lib/community.ts`** to the signatures above. Reuse `cleanHttpsUrl` and `cleanText` from `lib/clientConfig.ts` (export what is missing).
- [ ] **Step 6: Implement `community.ts`**. Section and project ids are 8 characters from `SHORT_ID_ALPHABET` via `randomBytes`, checked against draft and live. `edit` adds 1 to the draft's revision; `publish` copies the draft's page fields to `live` and adds 1 to the live revision only if `revision` matches the draft's.
- [ ] **Step 7: Run** the test file, then `bun run check`. Expected: PASS, no type errors.
- [ ] **Step 8: Commit** `feat(backend): community projects page with draft and publish`

### Task 2: Icons

**Files:**
- Create: `convex/lib/image.ts`, `convex/lib/image.test.ts`
- Modify: `convex/schema.ts`, `convex/community.ts`, `convex/http.ts`, `convex/sweeps.ts`, `convex/community.test.ts`, `dev/smoke.ts`

**Interfaces:**
- Produces, `lib/image.ts`:

```ts
export type Picture = { type: "image/png" | "image/jpeg" | "image/webp"; width: number; height: number };
export function readPicture(bytes: Uint8Array): Picture | null;
export function iconProblem(p: { size: number; width: number | null; height: number | null }): string | null;
export function averageColor(thumbhash: string | null): string | null;   // "#RRGGBB"
```

- Produces, `community.ts`: `saveIcon` (internal action, `{ target, url: string, size: number, placeholder: string | null, attempt: number }` where `target = { application: Id<"communityApplications"> } | { project: string }`; in this task only `project` is wired), `putIcon` (internal mutation → icon name), `setIcon` (internal mutation), and `iconBytes` (internal query).

- [ ] **Step 1: Write failing tests** in `lib/image.test.ts`, one table per format built from hand-made headers: PNG (IHDR), JPEG (SOF0 and SOF2, with an APP1 block before it), WebP (VP8, VP8L, VP8X). Each gives its type and size. Cut-off files, `GIF89a`, `<svg` and plain text give null. `iconProblem` texts, exact:

| Case | Text |
|---|---|
| over 524,288 bytes | `The icon is over 512 KB.` |
| a side under 128 or over 1024 | `The icon must be between 128 and 1024 pixels on each side.` |
| long side over 1.25 × short | `The icon must be square, or close to it.` |
| not a picture | `The icon must be a PNG, JPG or WebP picture.` |

- [ ] **Step 2: Write failing tests** in `community.test.ts`. Extend the fake Discord so a `GET` to `cdn.discordapp.com` returns picture bytes: a good PNG is stored and served at `/community/icons/<32 hex>` with `cache-control: public, max-age=31536000, immutable`, `x-content-type-options: nosniff` and its type; the same request with `if-none-match` is 304; `/community/icons/nope`, `/community/icons/../x` and an unknown name are 404; a text file named `icon.png` is refused; `https://evil.example/x.png` is never requested; a 500 from Discord is retried after 60 s and 600 s, then given up; the same bytes twice make one row; after a day `sweeps.quarter` deletes an unused icon and keeps one used by the draft, by the live page or by a hidden project.
- [ ] **Step 3: Run** both files. Expected: FAIL.
- [ ] **Step 4: Implement.** Table `communityIcons` `{ hash, type, bytes: v.bytes(), checkAt, createdAt }` with `by_hash` and `by_checkAt`. Icon name is the first 32 hex characters of the SHA-256. Download with `readStreamCapped` and an 8 s limit from `cdn.discordapp.com` and `media.discordapp.net` only. The sweep reads rows with `checkAt` due, sets used ones 7 days ahead and deletes the rest.
- [ ] **Step 5: Add** an unknown-icon 404 check to `dev/smoke.ts`.
- [ ] **Step 6: Run** both files and `bun run check`. Expected: PASS.
- [ ] **Step 7: Commit** `feat(backend): store and serve community project icons`

### Task 3: Applying from Discord

**Files:**
- Create: `convex/lib/discordCommunity.ts`
- Modify: `convex/schema.ts`, `convex/community.ts`, `convex/discord.ts`, `convex/lib/rateLimits.ts`, `dev/discord-register.ts`, `convex/community.test.ts`, `convex/discord.test.ts`

**Interfaces:**
- Consumes: Task 1 cleaning functions, Task 2 `saveIcon`.
- Produces: table `communityApplications` as in §1 with `by_user_status` and `by_status_createdAt`; `community.ts`: `apply`, `addMore`, `mine` (internal); `lib/discordCommunity.ts`: `applyForm(values?, projectId?)`, `moreForm(applicationId)`, `statusMessage(mine)`, `addPost()`.
- Produces in `discord.ts`: `type FormValues = { text: Record<string, string>; files: Record<string, Upload[]> }` with `type Upload = { url: string; size: number; width: number | null; height: number | null; placeholder: string | null }`, from `modalValues(components, resolved?)`. Existing callers use `.text`.
- Ids: `prj:open`, `prj:pick` (menu), `prj:form`, `prj:form:<projectId>`, `prj:more:<applicationId>`.

- [ ] **Step 1: Write failing tests**, all through signed requests to `/discord/interactions`:
  - `/project` and `prj:open` answer with the form (`type: 9`) when applications are open and the student has nothing; its 5 parts are Labels (type 18) holding name, what it does, link, type, icon, with the limits from Global Constraints and `file_types: [".png", ".jpg", ".jpeg", ".webp"]`.
  - Closed: `We're not taking new projects right now.` A maker can still change their own project.
  - Sending the form stores an application; the answer is private (`flags: 64`), starts `Got it! We'll look at Block Finder and message you.`, names the maker shown (`global_name`, else `username`) and has an "Add more" button.
  - `blockfinder.example` is stored as `https://blockfinder.example/`. `http://…` is refused with the reason and everything they typed in a code block, and nothing is stored.
  - A bad icon by its stated size is reported in the first answer, and the application is stored without it.
  - "Add more" stores maker, source code and icon while waiting, and answers `This one has already been decided.` afterwards. Another user's id is refused.
  - The third waiting application is refused. The sixth in an hour from one user and the 61st from everyone are refused.
  - With a project on the page, `/project` shows each status and a menu; picking it opens a filled-in form; sending one changed field stores only that field; sending no change says `Nothing changed.`; a second change replaces the first; a project made by someone else is refused.
  - `discord.test.ts`: old-style forms (`inv:submit_modal`, `ctl:*`, `fb:*`) still read correctly, and the command list has `project` and `community`.
- [ ] **Step 2: Run** `bunx vitest run convex/community.test.ts convex/discord.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** Rate limits: `communityApplyUser` (5 an hour by Discord user id), `communityApply` (60 an hour). `/project` has no options. `/community` is registered with `default_member_permissions: "0"` and subcommands `panel [channel]` and `post [channel]`; `post` sends `addPost()` (title `Add your project`, line `Made an app, website or tool for VIT-AP students? Send it in and it could show up in Vitap Mate.`, one button `Add your project`).
- [ ] **Step 4: Run** both files and `bun run check`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(backend): apply for community projects from Discord`

### Task 4: Reviewing applications

**Files:** Modify `convex/community.ts`, `convex/lib/discordCommunity.ts`, `convex/discord.ts`, `convex/schema.ts`, `convex/sweeps.ts`, `convex/community.test.ts`

**Interfaces:**
- Produces: `decide` (internal mutation, `{ id, decision: "approved" | "declined", reason? }` → `{ ok: true } | { ok: false; reason: "decided" | "full" | "gone" | "not_found" }`), `editApplication`, `syncCard` and `tellStudent` (internal actions), `setCommunityPanel` (internal mutation, `{ guildId, channelId, messageId? }`, as `setControlPanel`), `reviewCard(view)`, `declineForm(id)`, `editApplicationForm(view)`. `discordConfig` gains optional `communityChannelId` and `communityMessageId`.
- Ids: `cp:ok:<id>`, `cp:no:<id>`, `cp:edit:<id>`.

- [ ] **Step 1: Write failing tests:**
  - A new application posts one card in the panel's channel with name, type, description, link, host, source code, maker, the Discord user and the icon as thumbnail. With no channel set it is kept and logged. Tests set the channel with `setCommunityPanel`; the command that posts the panel comes in Task 5.
  - Approve adds the project at the end of the draft's last section as a normal card in theme colours; `community:page` is unchanged until Publish. The student's message is `Good news! Block Finder was accepted and will show in the app soon.`
  - Approve on a change writes only the changed fields; an owner's edit to another field made meanwhile survives. Message: `Your changes to Block Finder were accepted and will show in the app soon.`
  - Decline with and without a reason. Message: `Block Finder wasn't accepted this time. Reason: … You can change it and send it again with /project.` (no reason: that sentence is left out).
  - **Approve clicked twice, and Approve then Decline:** one project, one message, and the second click redraws the decided card.
  - 60 projects: Approve says the page is full and the application stays waiting. The changed project was removed: only Decline is left.
  - A 403 when messaging sets `notified: false`, the card shows `Couldn't message them`, nothing is posted publicly, and `/project` shows the status and reason.
  - The card was deleted (404): it is posted again.
  - Every id above refuses a stranger and changes nothing.
  - Decided applications are deleted after 30 days by `sweeps.quarter`; waiting ones never are.
- [ ] **Step 2: Run** the file. Expected: FAIL.
- [ ] **Step 3: Implement**, following `decideRequest` and `syncToDiscord`. The icon sweep from Task 2 now also counts icons of waiting applications as used, with a test.
- [ ] **Step 4: Run** the file and `bun run check`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(backend): review community projects in Discord`

### Task 5: The owner's panel: projects and Publish

**Files:** Modify `convex/community.ts`, `convex/lib/discordCommunity.ts`, `convex/discord.ts`, `convex/community.test.ts`

**Interfaces:**
- Consumes: `adminView`, `edit`, `publish`, `saveIcon` with `{ project }`.
- Produces: `panelMessage(view, page: number)`, `projectMessage(view, id)`, `textForm`, `linksForm`, `iconForm`, `untilForm`, `refreshPanel` (internal action), `waiting` (internal query, oldest 25), and in `lib/community.ts` `endOfDayIndia(text: string, nowSecs: number): number | null` (blank → null; throws for a bad, past or more-than-a-year-ahead date).
- Ids, built and read by one pair `cpId(parts)` / `parseCpId(id)`: `cp:pick`, `cp:page:<n>`, `cp:refresh`, `cp:waiting`, `cp:publish:<revision>`, `cp:p:<id>:size|section|color` (menus), `cp:p:<id>:up|down|text|links|icon|until|hide|show|remove`.

- [ ] **Step 1: Write failing tests:**
  - `/community panel` posts the panel and stores its channel and message. The text starts `8 live, 1 hidden, 2 waiting` for a page like that, then lists the page in order with Big, Wide or Card.
  - Each project control sends the matching `Change` and answers by editing the private message (`type: 7`); the posted panel is redrawn. Menus send the wanted value, so repeating a click changes nothing.
  - Up and down are off for the big project. Remove shows only for a hidden project.
  - `endOfDayIndia("31/01/2027", …)` and `("2027-01-31", …)` both give 23:59:59 India time that day (1801420199).
  - **Publish with an old revision:** answer `The page changed. Check it and press Publish again.`, page unchanged, panel redrawn. Publish is off when `unpublished` is empty.
  - **Limits:** for 0, 25, 26 and 60 projects and 10 sections with 40-character names of `*`, every message has at most 5 rows, 5 buttons a row and 25 options, embed description at most 4,096, all embeds at most 6,000, button ids at most 100, labels at most 80. With 0 projects there is no project menu. With 26 there are Previous and Next.
  - `parseCpId(cpId(x))` equals `x` for every id; an unknown id answers `Run /community panel for a new one.`
  - Every id refuses a stranger and changes nothing, in a loop as at `feedback.test.ts:506`.
- [ ] **Step 2: Run** the file. Expected: FAIL.
- [ ] **Step 3: Implement** the rows as in §5. `refreshPanel` retries once after 5 s on a 429.
- [ ] **Step 4: Run** the file and `bun run check`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(backend): arrange and publish community projects from Discord`

### Task 6: Sections, page settings and preview

**Files:** Modify `convex/community.ts`, `convex/lib/discordCommunity.ts`, `convex/discord.ts`, `convex/community.test.ts`

**Interfaces:**
- Produces: `preview` (public query, `{ code: string }` → `PublicPage | null`), `startPreview` (internal mutation → `{ code: string }`, 8 characters, 1 hour), `sectionsMessage(view, selected?)`, `settingsMessage(view)`, `sectionForm`, `wordsForm`.
- Ids: `cp:sections`, `cp:s:pick`, `cp:s:add`, `cp:s:<id>:rename|up|down|remove`, `cp:settings`, `cp:g:words|notop|more:on|more:off|apply:open|apply:close`, `cp:preview`.

- [ ] **Step 1: Write failing tests:** each section control works and the last section can't be removed; words, no big project and the More card wait for Publish; opening and closing applications acts at once on both copies, and opening them before the first Publish creates a live page with no projects; `preview` returns the draft for the right code in any letter case, and null for a wrong, expired or replaced code; its answer has no Discord ids; the Task 5 limit and stranger loops now include these screens and ids.
- [ ] **Step 2: Run** the file. Expected: FAIL.
- [ ] **Step 3: Implement.** The Preview answer is `In the app: Settings, Developer options, Community draft. Code: XXXXXXXX. It works for an hour.`
- [ ] **Step 4: Run** the file and `bun run check`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(backend): sections, page settings and preview for community projects`

### Task 7: Docs and a full check

**Files:** Modify `backend/README.md`, `backend/API.md`, `AGENTS.md`

- [ ] **Step 1:** README: one layout line each for `community.ts`, `lib/community.ts`, `lib/discordCommunity.ts` and `lib/image.ts`; the two new commands; the first-time setup order from §9.
- [ ] **Step 2:** API.md: `GET /community/icons/<icon>`, `community:page`, `community:preview`, both commands, with the limits from Global Constraints.
- [ ] **Step 3:** AGENTS.md: one Seams row: "Community page | `community:page` shape | `rust/vmate-shared/vectors/community_page.json` (backend and `vmate-domain` tests)".
- [ ] **Step 4: Run** `mise run check-backend`. Expected: all tests and type checks pass. Then `jj --no-pager diff --stat` and confirm only the files in this plan changed.
- [ ] **Step 5: Commit** `docs(backend): community projects`

## Not in this plan (owner's OK needed for each)

Deploying the backend, registering the commands, choosing channels, and trying the file upload on a real Discord phone app. That last one needs the deployed or a tunnelled test bot.
