# Community projects: server and Discord design

Design only. Paths are under `backend/` unless they start with another folder. "Docs" means docs.discord.com or docs.convex.dev, read on 2026-12-12. Nothing here was run. Section 10 lists what could not be checked.

## Summary
- **The whole page is one document, kept twice: `draft` and `live`.** Order is the order of the arrays. Moving a project swaps two entries, and Publish copies the draft over the live page.
- **Icons are stored as bytes in a small table**, named by their hash, and served from `/community/icons/<icon>` with a permanent cache header. No file storage and no resizing: the bot refuses pictures that are too big.
- **Students use one form with 5 parts.** An optional second form takes the source code link, the name to show and a replacement icon.
- **The owner uses one posted panel.** Everything opened from it is a private reply only the owner sees.
- **No new service, package or env value.**

## What is reused
| Need | Existing code |
|---|---|
| Signature, guild and admin checks | `handleDiscordInteraction` (`convex/discord.ts:1695`), `isAllowedGuild`, `isDiscordAdmin` (`convex/lib/discordVerify.ts:83`, `:75`) |
| Private replies, edits in place, escaping | `ephemeral`, `updateMessage`, `escapeDiscordMarkdown` (`discordVerify.ts:115`, `:136`, `:97`); `escaped`, `clip` (`convex/lib/discordFeedback.ts:55`, `:49`; `escaped` needs exporting) |
| Posting, editing, direct messages | `postChannelMessage`, `editChannelMessage`, `sendDm` (`convex/lib/discordApi.ts:44`, `:89`, `:124`) |
| A posted panel that redraws after changes | `setControlPanel`, `refreshControlPanels` (`convex/discord.ts:906`, `:946`) |
| A card posted once, then edited, reposted on a 404 | `syncToDiscord` (`convex/feedback.ts:335`) |
| Deciding a request once | `decideRequest` (`convex/discord.ts:506`) |
| Public query with no args | `config:status` (`convex/config.ts:38`) |
| Text and https link checks | `requireText`, `cleanText`, `cleanHttpsUrl` (`convex/lib/clientConfig.ts:154`, `:146`, `:119`) |
| Serving files with an ETag | the `/guides/` route (`convex/http.ts:524`) |
| Capped download | `readStreamCapped` (`packages/edge-kit/src/http.ts`) |
| Short ids | `SHORT_ID_ALPHABET` (`discordFeedback.ts:14`), `freshShortId` (`feedback.ts:206`) |
| Clean-up of rows that are due | `convex/sweeps.ts`, `convex/crons.ts` |

New files: `convex/community.ts` (queries, mutations, actions), `convex/lib/community.ts` (page rules with no I/O: limits, moves, public view, unpublished changes), `convex/lib/discordCommunity.ts` (panel, cards, forms, button ids) and `convex/lib/image.ts` (picture checks). Click routing stays in `convex/discord.ts`, as it does for feedback.

## 1. Data
### `communityPages`: two rows, `draft` and `live`, index `by_key`
```ts
{
  key: "draft" | "live", revision: number,   // +1 on every change to this row
  title: string, showOnMore: boolean,
  apply: { open: boolean, title: string, body: string },
  topId: string | null,          // the big project; it keeps its place in its section
  sections: [{
    id: string, title: string | null,
    projects: [{
      id, name, maker, description, kind, url, sourceUrl | null,
      size: "wide" | "card", color: "theme" | "icon",
      icon: string | null, tint: string | null, until: number | null,
      hidden: boolean,
      makerDiscordId: string     // never sent to phones
    }]
  }],
  preview?: { code: string, expiresAt: number },   // draft row only
  updatedAt: number
}
```

Why one document and not tables for projects and sections:
- There are no position numbers to keep in step. Moving, changing section and publishing are array edits inside one transaction.
- The two copies can't end up half different. Publish is a single write.
- `community:page` reads only the `live` row, so draft edits never reach phones or re-run their query.
- It fits. 60 projects at the longest allowed lengths are about 150 KB, and a Convex document may be 1 MiB (docs, limits).

`topId` is a pointer, so there can't be two big projects. Choosing another size returns the project to its old place.

Before anything is published there is no `live` row. `community:page` then answers with an empty page: the default title, `showOnMore: false`, `apply.open: false`, no top and no sections. Opening applications before the first Publish creates the `live` row with no projects in it.
### `communityApplications`
```ts
{
  discordUserId, discordUsername,
  projectId?: string,            // set when this changes an existing project
  fields: { name?, maker?, description?, kind?, url?, sourceUrl? },   // a change holds only what differs
  icon?: string, tint?: string, iconNote?: string,   // iconNote: why the picture was not used
  status: "pending" | "approved" | "declined",
  reason?: string, notified?: boolean, decidedAt?: number,
  channelId?: string, messageId?: string,            // its review card
  createdAt, updatedAt
}
```
Indexes: `by_user_status` and `by_status_createdAt`, as on `inviteRequests` (`convex/schema.ts:458`).
### `communityIcons` and `discordConfig`
- `communityIcons`: `{ hash, type, bytes: v.bytes(), checkAt, createdAt }`, indexes `by_hash` and `by_checkAt`.
- `discordConfig` (`convex/schema.ts:342`) gets two optional fields, `communityChannelId` and `communityMessageId`. Review cards go to the panel's channel, so there is one private channel to set up.
### Limits
| What | Limit | Reason |
|---|---|---|
| Projects / sections | 60 / 10 | The section menu holds 25; 60 keeps the page small |
| Project name, maker, section title, page title, apply title | 40 characters | Card space; modal titles hold 45 |
| Description | 300 | Fits a Discord field after escaping |
| Apply line | 120 | One or two lines on a phone |
| Links | 300, after normalising | Well inside Discord's field limit |
| Decline reason | 300 | |
| Waiting applications per student | 2 | Same as `MAX_PENDING_PER_USER` (`discord.ts:77`) |

Text is trimmed, runs of spaces and line breaks become one space (descriptions keep single line breaks), and control characters and text-direction overrides are removed. Joiners inside emoji are kept.
### Public view
One function, `publicPage(row)`, builds the contract's shape for both `community:page` and `community:preview`. It drops `makerDiscordId` and `hidden`, leaves out hidden and ended projects and empty sections, and lifts the top project out of its section so it appears once.

Ended projects are filtered when the query runs, and `until` is still sent because a kept copy outlives it. `config:status` does the same (`convex/lib/clientConfig.ts:215`).

## 2. Applying
### Ways in
- **The post.** `/community post [channel]` (owner only) posts a message with an "Add your project" button, id `prj:open`.
- **`/project`**, for everyone, with no options. It does the same as the button.

The owner's commands need their own name, `/community`. A Discord command that has subcommands can't be used bare (docs, application commands), and the admin lock is set per command.

Both ways work in any channel of the server, because every reply is private to the student.
### What the student sees first
| Situation | Reply |
|---|---|
| Nothing sent before, applications open | The form, at once |
| Has a project, or an application from the last 30 days | A private message with the status of each ("Waiting", "Accepted", "Not accepted: reason") and a menu: "Add another project", "Change Block Finder", … |
| Applications closed | "We're not taking new projects right now." Changing your own project still works |

The menu shows at most 24 projects plus "Add another project".
### The form
The docs say a form holds **between 1 and 5 components**, so the belief is right. Each part is a Label (type 18): label up to 45 characters, description up to 100.

| # | Part | Details |
|---|---|---|
| 1 | Name | Text, required, 40 |
| 2 | What does it do? | Paragraph, required, 300 |
| 3 | Link | Text, required, 300, "https://…" |
| 4 | Type | String Select: App, Website, Tool |
| 5 | Icon (optional) | File Upload (type 19), `required: false`, `min_values: 0`, `max_values: 1`, `file_types: [".png", ".jpg", ".jpeg", ".webp"]`; description "PNG, JPG or WebP. Square, 128 to 1024 px, up to 512 KB." |

**Second form.** The confirmation has an "Add more" button that opens: name to show, source code link, icon. All are optional. It is needed because the app shows source code and the first form has no room for it. It also lets a student fix a refused icon without typing everything again. It works only while the application is waiting.

The maker name defaults to the Discord display name (`global_name`, else `username`). The confirmation shows it, so it is no surprise.

**Reading the answer.** `modalValues` (`discord.ts:985`) reads only old-style rows (`components`). Labels arrive with a single `component`, menus send `values`, and uploads are ids found in `data.resolved.attachments`. Extend that one function to read both shapes. Existing forms keep working.
### Sending
1. `community:apply` checks the rate limit, the pending cap, the text and the link, then stores the application. A link without a scheme gets `https://`; an `http://` link is refused.
2. The reply is private: "Got it! We'll look at Block Finder and message you." It has the "Add more" button.
3. The picture and the review card follow as scheduled work (section 3).

If the text or link is refused, the reply gives the reason and repeats what they typed in a code block to copy. Discord does not allow a form as the answer to a form (docs: not available for `MODAL_SUBMIT`), so the form can't simply reopen.

**Rate limits**, added to `convex/lib/rateLimits.ts`: `communityApplyUser`, 5 an hour by Discord user, like `discordRequestUser`; and `communityApply`, 60 an hour for everyone, so a raid can't fill the table or the icon store.
### Changing an approved project
- The form opens filled in, from the live version. An empty icon part keeps the current icon.
- Only the parts that differ are stored, so approving can't undo edits the owner made elsewhere. If nothing differs, the reply says so.
- A second change to the same project replaces the first while it waits.
- The server checks that the Discord user is the project's maker when the form opens and again when it is sent.
- The live version stays as it is until the change is approved and published.

## 3. Icons
### Getting the picture in time
Discord wants an answer within 3 seconds (docs). The submission already carries each upload's size, type, width and height, so obvious problems are reported in the first reply, without a download. The download runs afterwards as a scheduled action, `community:saveIcon`.

**Do Discord's links expire? Yes.** Attachment links are signed and carry an expiry time. The example in the docs lasts 24 hours, and uploads from a form are "ephemeral" and removed after an unstated period. So the bot copies the picture at once and never keeps Discord's link.

**Steps of `saveIcon`:**
1. Accept only `https://cdn.discordapp.com/…` and `https://media.discordapp.net/…`.
2. Download with an 8 second limit, stopping at 512 KB with `readStreamCapped`.
3. Check the bytes, not the name or stated type. `lib/image.ts` recognises PNG, JPEG and WebP by their first bytes and reads width and height from the header. No SVG or GIF. Sides must be 128 to 1024 px, and the long side at most 1.25 times the short one. The pixel limit also protects phones from a small file that unpacks into a huge picture.
4. `icon` = the first 32 hex characters of the SHA-256 of the bytes. The same picture is stored once, and a changed picture always gets a new name.
5. Store the row, then point the application or draft project at it, then post or update the card.

If Discord fails, it retries after 1 minute and after 10 minutes. The card is posted after the first try either way. If the picture can't be used, `iconNote` says why on the card and in `/project`, and the application goes on without it.

**No resizing.** Convex's standard runtime has no image library. The alternatives are a native package in the Node runtime, or Discord's media proxy, whose resizing options I did not find in the docs pages I read. Asking for a picture of at most 512 KB and 1024 px is simpler, and it covers the 512 px the app shows.

**Colour.** `tint` comes from the small preview hash Discord sends with each upload (`placeholder`, a thumbhash; docs, attachment object). Its first bytes hold the average colour (`thumbHashToAverageRGBA` in the published thumbhash code, about 15 lines). It is stored as `#RRGGBB`. When Discord sends none it is null, and the app should use theme colours.
### Where the bytes live
| | Table (chosen) | Convex file storage |
|---|---|---|
| Works on this setup | Yes, same as every table | Should: the image keeps files in `/convex/data/storage`, and Caddy sends `/api/*` to Convex |
| In the data volume | Yes, in the SQLite file | Yes, the volume is `/convex/data` (`deploy/hawk/compose.yaml:22`) |
| In `convex export` | Always | Only with `--include-file-storage` |
| Size limit | 1 MiB a row; our cap is 512 KB | None that matters |
| Parts | One row, saved and deleted in one step | A row plus a file that must be kept in step |
| Cost | Bytes pass through the database on a phone's first load | Lighter for large files |

With at most about 60 small pictures the table is the simpler choice. Move to file storage if icons ever need to be larger than 1 MiB.

**Backups: I found no backup job** for Convex in this repo or in the local `infra` repo. Being in the volume protects against a container rebuild, not against losing the disk. See section 9.
### Serving
`GET /community/icons/<icon>` in `convex/http.ts`, next to `/guides/`:
- The name must match `^[0-9a-f]{32}$`, else the usual 404.
- Headers: the stored type, `cache-control: public, max-age=31536000, immutable`, an `etag`, `x-content-type-options: nosniff`. It answers 304 on a match.
- The address lasts because it depends only on the picture. The app builds it from its server address and `icon`.
### Cleaning up
Every row has a `checkAt`: one day after it is stored. The 15-minute sweep reads only rows that are due and looks for the icon in the draft, the live page (hidden projects included) and waiting applications. Used icons are checked again in 7 days; unused ones are deleted.

No other code has to remember to release an icon. Storing the same picture again resets `checkAt` to one day. Decided applications are deleted after 30 days, next to the invite requests in `convex/sweeps.ts`.

## 4. Reviewing
### The card
Posted in the panel's channel. It shows name, type, description, the link and its host name, source code, maker and Discord user, and the icon as the embed's thumbnail, loaded from our icon address. A link that uses look-alike letters shows as `xn--…`, so it stands out.

For a change, the card lists only the changed parts: the new value in full and the old one cut to 300 characters. One Discord field holds 1,024.

| Button | Result |
|---|---|
| Approve | New project: added to the **draft**, at the end of the last section, as a normal card in theme colours. Change: written into the draft. The card then offers "Open project" and "Publish" |
| Decline | A form with an optional reason, then a message to the student |
| Edit | A form with name, maker, description, link and source code. Type is changed later in the project's own screen, since a form holds 5 parts |

At 60 projects Approve refuses and the application stays waiting. If the project of a change was removed meanwhile, Approve says so and only Decline is left.
### Messages to the student
- Approved: "Good news! Block Finder was accepted and will show in the app soon."
- Approved change: "Your changes to Block Finder were accepted and will show in the app soon."
- Declined: "Block Finder wasn't accepted this time. Reason: … You can change it and send it again with /project."

**If their messages are closed**, Discord refuses (error 50007) and `sendDm` returns a failure without throwing. The result is saved as `notified: false`, and the card shows "Couldn't message them". Nothing is posted publicly. The student sees the same status and reason whenever they run `/project` or press the button.

Direct messages carry no buttons. A click in a direct message has no server id, and `isAllowedGuild` refuses it (`discord.ts:1716`).

## 5. The owner's panel
`/community panel [channel]` posts the panel and remembers it, like `/control panel`. It uses normal embeds and button rows, as all current messages do. Icons beside each row would need Discord's newer layout, which holds 40 parts a message and so about 13 projects with pictures. The list is therefore text, and each project's screen shows its icon.

Limits (docs): 5 rows a message, 5 buttons a row, 25 options a menu, embed description 4,096 characters, 6,000 for all embeds, button id 100, button label 80.
### Panel (posted)
Embed: "8 live, 1 hidden, 2 waiting", then the page in order, with section titles, names and Big, Wide or Card, plus "hidden" or "until 31 Jan". A field lists what is not published yet.

| Row | Contents |
|---|---|
| 1 | Menu "Choose a project to change" (left out when there are none, since a menu needs an option) |
| 2 | Previous, Next (only above 25 projects) |
| 3 | Sections, Page settings, Waiting (2), Preview, Publish |
| 4 | Refresh |

**More than 25 projects:** the list and the menu show the same 25, in page order, with "Page 1 of 3" in the footer. The page number is in the button id. 25 rows at their longest plus 10 section titles come to about 3,900 characters, inside 4,096. A redraw after a change returns to page 1.

**Publish is not in the drawing** but is needed. It is off when there is nothing to publish.
### One project (private reply)
| Row | Contents |
|---|---|
| 1 | Size: Big (top of the page), Wide card, Card |
| 2 | Section (at most 10) |
| 3 | Colour: Theme colours, Icon colours |
| 4 | Move up, Move down, Edit text, Edit links, Change icon |
| 5 | Show until…, Hide or Show, and Remove once hidden |

This uses all 5 rows, so anything more needs a second screen.

- **Move** at the edge of a section goes into the next one. The text says "2 of 3 in Study help". The buttons are off for the big project, which has no visible place.
- **Edit text:** name, maker, description, type. **Edit links:** link, source code.
- **Change icon:** a form with one File Upload, then the same `saveIcon`. The reply says the icon appears shortly. A failure is posted in the panel's channel.
- **Show until:** a text box, `31/01/2027` or `2027-01-31`, blank for always. It ends at 23:59:59 India time that day. Dates in the past or over a year ahead are refused.
- **Hide and Show** act on the draft and the live page together, at once. Show brings back exactly what was live.
- **Remove** is not in the drawing. Without it the 60 places would fill up. It appears only once a project is hidden, so it takes two steps, and it removes the project from both copies.
### Sections (private reply)
Row 1: menu of sections. Row 2: Add, Rename, Move up, Move down, Remove. A blank name means no title. Removing a section moves its projects to the end of the one above (or the one below, for the first). The last section can't be removed.
### Page settings (private reply)
| Control | When it takes effect |
|---|---|
| Edit words: page title, apply title, apply line (form) | On Publish |
| No big project | On Publish |
| Card on the More page: on or off | On Publish |
| Applications: open or closed | **At once**, on both copies, since closing is usually urgent |

The big project is chosen in the project's own screen.
### Publish
Copies the draft over the live page and adds 1 to the live revision. Phones with the page or the More card on screen update through their open connection. Others see it when they next open it. The button id carries the draft's revision. If the draft changed after the panel was drawn, nothing is published, the panel redraws and the reply says "The page changed. Check it and press Publish again."
### Preview
Preview replies privately with an 8-character code, valid for an hour. The owner types it in the app (a place such as Settings → Developer; the app half decides). The app then reads `community:preview` with `{ code }`, which returns the same shape built from the draft, or null.

Each change in Discord shows on the owner's phone after a pull down or on coming back to the app. It needs no link between the owner's Discord and their account. A new code replaces the old one. A leaked code shows only an unfinished page.
### On the unconfirmed proposals
Keep all of them. Draft and Publish costs little with two copies of one document, and it prevents half-arranged pages. A "discard the draft" button is left out: it would also drop approved projects that are not published yet, after their makers were told yes.

## 6. Who can do what
| Ids | Who | Check |
|---|---|---|
| `/community`, `cp:*` (panel, cards, all owner forms) | Owner only | `isDiscordAdmin` before anything is read or changed, on every click and every form, as for `fb:*` (`discord.ts:1767`) |
| `/project`, `prj:*` | Anyone in the server | Own applications and own projects only, checked in the mutation |
| `community:page`, `community:preview`, icons | Anyone | Read only |

- `/community` is also registered with `default_member_permissions: "0"`, so others don't see it. The check in code is what protects it.
- All changes are internal mutations, so phones can't call them.
- Links: https only, no user name or password in them, stored in normalised form.
- Student text is escaped in every embed and message. `safePayload` (`discordApi.ts:28`), `ephemeral` and `updateMessage` already block mentions. Menu and button labels are plain text.
- A maker can change what their link leads to after approval. The answer to that is Hide, which works at once.
- Logs: application id, project id and Discord user id. No registration numbers are involved anywhere.

## 7. Failures
| What happens | Result |
|---|---|
| Convex is down | Phones keep the last page and icons, and Open works. A phone that never loaded the page shows it empty. Discord says the app didn't respond, and nothing is saved |
| Discord is down | The app is unaffected. No applying or editing |
| A card can't be posted | The application is kept. It is still under Waiting, which lists the oldest 25 |
| The panel can't be redrawn | Logged, and tried once more after 5 seconds when Discord says "too many requests". Refresh redraws it any time |
| Our answer takes over 3 seconds | The change is saved but Discord shows an error. Repeating is harmless, except Move, which moves again |
| Two quick clicks | Changes run one after another. Menus and on/off buttons send the wanted value, not "switch", so a repeat changes nothing. Approve and Decline work once, and the second click redraws the decided card. Two Moves move twice, as meant |
| An old panel | Ids name the project, not its place, and each click reads the current page. A removed project answers "That project is no longer on the page". Publish checks the revision. Unknown ids answer "Run /community panel for a new one" |
| A half-finished change | It waits in the draft, and students see nothing until Publish |
| A form left open | Edits apply to the fields in that form; the last one sent wins |
| The picture never arrives | Three tries, then the card says so. The application is complete without it |
| Network down on a phone | As for Convex. The app also hides a project once `until` has passed |

Convex runs a scheduled action at most once, so a direct message can be lost in a restart. The status in `/project` covers that.

## 8. Tests and docs
### Tests
In the style of `convex/feedback.test.ts`: signed requests through `t.fetch`, a fake Discord, the clock from `test/kit.ts`. The fake Discord there parses JSON bodies and answers JSON, so it needs a case that returns picture bytes.

`convex/community.test.ts`:
1. The page is empty with nothing set. After Publish it has the contract's exact shape and no Discord ids.
2. Draft edits don't change `community:page`. Hide, Show and closing applications do, at once.
3. Moves inside and across sections, at both ends and with hidden projects; removing a section keeps its projects; only one big project.
4. `until`: end of day in India, ended projects left out, bad dates refused.
5. Applying through the real form shape (Labels, menu, upload), the second form, defaults for the maker, every refusal with the typed text repeated, pending cap, both rate limits, applications closed.
6. Changes: only the differing parts are stored, another user's project is refused, a newer change replaces the waiting one, the live page stays the same until Publish.
7. Icons: stored, served with its headers, 304, 404 for bad names; wrong type, a renamed text file, too big, too many pixels and a foreign host refused; retries; the sweep keeps used icons and deletes unused ones.
8. Deciding twice, closed direct messages (403), project limit, card reposted after a 404.
9. Every `cp:*` id and `/community` refuses everyone but the owner and changes nothing, in a loop like `feedback.test.ts:506`.
10. Panel with 0, 25, 26 and 60 projects at the longest, all-escaped text: inside every Discord limit. Old Publish buttons refused.
11. Preview: right code, wrong code, expired code, replaced code.
12. Button ids are read back as they were written.

Also: `convex/lib/image.test.ts` (a table of headers for each format, cut-off files, false sizes), `convex/discord.test.ts` (the command list, and old-style forms still read correctly) and `dev/smoke.ts` (an unknown icon answers 404). Run `mise run check-backend`.
### Docs and contracts
- `backend/README.md` (layout), `backend/API.md` (route table, both commands, both queries with their limits) and `dev/discord-register.ts` (the two commands).
- `AGENTS.md`: a row under Seams for the page's shape, guarded by one example JSON that both the backend test and the Rust test read. `rust/vmate-shared/vectors` is the place for it.
- No change to `.env.example`. `rust/ARCHITECTURE.md` and `backend/guides/updates.json` belong to the app half.

## 9. Steps only the owner can do
Each needs their OK at the time, in this order:

1. **Deploy the backend** (`bun run deploy` in `backend/`; the engine and Workers don't change). The schema change only adds tables and optional fields, so older apps are unaffected.
2. **Register the commands** (`bun run discord:register`). This replaces the server's whole command list, so run it from the released code.
3. **Pick or make a private channel** that only they and the bot can see, then run `/community panel` there. The bot needs View Channel, Send Messages, Embed Links and Read Message History.
4. **Pick the public channel**, run `/community post`, and open applications in Page settings. They start closed.
5. **Check that the server's invite link is set** (`/invite link`). The app's "add your project" box needs it.
6. **Arrange the page, preview it, and press Publish** once the app version that shows it is out.
7. **Decide on backups.** None was found. A daily `convex export` copied off the machine would cover this and everything else.

To undo: turn off the More page card and hide projects from the panel, with no deploy.

## 10. Contract changes and open points
### Changes to the contract
1. New query `community:preview { code: string }`, returning the same shape or null. The app must not keep its answer as the saved page.
2. Icon address: `/community/icons/<icon>`. `icon` is 32 hex characters; treat it as opaque.
3. `tint` is `#RRGGBB` or null. It can be null when `color` is `"icon"`, and then theme colours apply.
4. `top` is never repeated inside `sections`. Empty sections are not sent.
5. At most 60 projects and 10 sections, icons up to 512 KB each, so load icons as they come into view.
6. The Discord link is not in the page. It is `discordUrl` from `access:check` (`convex/access.ts:33`). When it is null, hide the box.
### Not verified
- File storage on the live server. The table above comes from the compose file, Convex's published start script and the local Caddy file. Nothing was run, and the live machine was not looked at.
- Whether the machine is backed up in some way outside the two repos.
- How long an uploaded form file stays available. The docs give no number.
- How File Upload behaves on older Discord phone apps. Try it on a phone before announcing.
### Decided by the owner
**Approve adds a project to the draft.** Students see it only after Publish.
