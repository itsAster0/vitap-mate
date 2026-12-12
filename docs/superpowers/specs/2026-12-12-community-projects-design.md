# Community projects

Status: waiting for approval. Details are in the two halves: [server and Discord](2026-12-12-community-projects-server.md), [app](2026-12-12-community-projects-app.md). Where they differ, this page wins.

## Why
Let VIT-AP students find apps, websites and tools made by other students, and give makers a way to be listed. The reason is our reading; the owner has not said it in those words.

## Goals
- Easy to look at, and one tap to open a project.
- Students apply through Discord only.
- The owner arranges everything from Discord, with no app update or deploy.
- A published change or a Hide shows at once on phones that have the page open.
- The page and its icons stay on the phone and work without internet.

## Not in this version
- Applying inside the app, or any web admin page.
- Ratings, counts, comments, search or filters.
- New card shapes without an app update. The three sizes are big, wide and card.

## Must not happen
- A student types their VTOP password into a project's site because the app sent them there.
- An approved link is swapped without review.
- Students see a half-arranged page.

## Approaches considered
| Choice | Options | Picked |
|---|---|---|
| Where people apply | A form in the app; Discord; a type in Feedback | **Discord** (owner). No app form. Students must join the server |
| Where the list lives | A file bundled at deploy; Convex | **Convex**. A bundled file needs a deploy for every change |
| When edits show | At once; draft, then Publish | **Draft, then Publish** (owner, for Approve). Hide and closing applications act at once |
| How phones hear of changes | A live connection; asking when needed | **Live** (owner), through the signal Feedback already uses, while the page or the More card is on screen. Opening, pulling down and coming back still work as before |
| Where icons are kept | Convex file storage; a table | **A table**: small pictures, saved and deleted in one step, always in an export |
| Look | Nine drawn | **5 and 7 combined** (owner): one big project, then picture and wide cards |

## How it works
**Student, in the app.** More shows a card with the top project, four icons and "See all". The page has one optional big project, then sections of cards. Open goes to the link. The first time for each project, a sheet says a student made it, shows the web address and warns about the VTOP password. Tapping the picture or text shows the details.

**Student, applying.** A button in Discord, or `/project`, opens a form: name, what it does, link, type, icon (optional). "Add more" takes a source code link and a different maker name. The bot messages the result, and `/project` always shows it. Changing an approved project is reviewed again, and the old version stays up until then.

**Owner.** One private channel holds the panel and the review cards. Approve adds to the draft. The panel sets size, section, order, colour, text, links, icon, an end date, hide and remove; sections; page title; top spot; the More card; and applications. Preview gives a code to see the draft on the owner's phone. Publish shows it to students.

**The More card** (this replaces the app half's version, where the whole card was one button). Open and each icon open that project straight away, with the first-open sheet when it is due. "See all" and the rest of the card open the page. With nothing listed and applications open, the card says "Be the first" and opens the page, since More is the only way there. The owner's switch for the card still hides it in every case.

## Rules
- Only the owner's Discord account can change anything, checked on every click.
- Links are https only. The first-open sheet returns if a project's link moves to another site.
- Icons: PNG, JPG or WebP, 128 to 1024 px, up to 512 KB, checked by content. No icon: the first letter in the theme's shape.
- 60 projects and 10 sections at most.
- Theme colours by default. The owner can let one project use its icon's colour, always with readable text.
- No registration numbers are collected.

## If something is down
| Down | Still works | Doesn't |
|---|---|---|
| Internet | The saved page and icons | Opening sites, a first visit |
| Our server | The saved page, icons, Open | Changes, applying, a first visit |
| Discord | The whole page | Applying, editing |

## Contract between the halves
`community:page` and `community:preview { code }` return the shape in `rust/vmate-shared/vectors/community_page.json`, tested on both sides. Icons are at `/community/icons/<icon>`. Project ids never change and are never reused. Link hosts are plain ASCII. The Discord link comes from `access:check`; without it the add box is hidden.

## Build order
1. Server: data, public page, icons, applying, reviewing, panel, tests. Tried on a local Convex.
2. App: Rust reading and keeping, exports, screens, big project area, More card, preview.
3. Check on the emulator with a local server, when the owner says so.
4. Owner's OK for each: deploy the server, register the Discord commands, choose channels, release the app.

The server ships first. Older apps never ask for this page.

## Left to the builder
File layout and names as the two halves suggest, exact spacing, and how the big area's button is handled in the theme packs that set their own colours.

## To check while building
- File uploads in forms on older Discord phone apps.
- How long a first visit without internet waits before it says so (the limit is 15 seconds).
- The big area's button in the Cyberpunk, Notebook and Nothing themes.
