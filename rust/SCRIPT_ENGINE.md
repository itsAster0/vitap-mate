# vitap-mate Luau Script Engine & A/B OTA Architecture (`api = 0`)

This document is the working blueprint for turning `vitap-mate` into a sandboxed Luau-scriptable engine with crash-proof A/B OTA script packs.

## 1. Hard Boundaries & System Topology

```text
Script Pack (Bundled Factory Archive + Signed A/B OTA Packs)
  ├── pack.toml (capabilities, entrypoints)
  ├── vtop/*, vitian/*, auth/* (.luau)
  ├── shared/*, screens/*, settings.luau, wrapped/*
  └── themes/* (.luau)
        │
        ▼
Native Rust Engine (vmate-core + rust/vmate-script)
  ├── PackManager      (Ed25519 verify, A/B slots, 2-crash auto-rollback, bytecode cache)
  ├── Worker VM Pool   (parsers, diff, widgets; 8 MiB cap, JIT off, interrupt budget)
  ├── UI VM            (screens, themes; <4 ms render budget, JIT on arm64/host)
  ├── Host Primitives  (html.*, time.*, text.*, json.*, log.*, captcha.solve, SecretHandle, store.*)
  ├── UiFrame Differ   (keyed diff + node/depth/byte validation)
  └── Core Services    (Flight queue, PageWatch, PageId::Script, Cache, Consent, Proof)
        │
        ├── BoltFFI UiFrame patches ──▶ Thin Native Shell (Compose / future SwiftUI)
        │                                 ├── ScreenStore (~42 M3 Expressive primitives)
        └── ThemeRecipe + DrawRecipe ───▶ └── 120fps drawWithCache Theme Runner
```

### Native-Only Surfaces (Never Scripted)
- **`settings.json` cold-start read** (`SettingsStore`) — synchronous pre-frame-1 load so theme mode, pure black, and display size never flash and cold start never boots Luau.
- **Recovery & safety** — Sign Out, Clear Session, Developer Server, **Safe Mode / Reset Script Pack**.
- **Login 2-field UI form** — raw password keystrokes stay out of Luau UI state (`vtop/login.luau` handles network/HTML parsing via opaque `SecretHandle`s).
- **Security, crypto, ML** — `vtop-proof`, `consent::allowed`, `vtop-proto::captcha`, `vitian-proto::crypto`.
- **Platform I/O & OS pickers** — `NetPort`, `CookiePort`, `SecretPort`, `SystemPort`, DND/SAF/OAuth/Biometric/Glance host.

## 2. Engine Decisions

- **Luau JIT:** Enabled on `aarch64-linux-android` and 64-bit host (`luau-jit`) from Phase 1, with automatic bytecode-interpreter fallback if `PROT_EXEC` is blocked (e.g. hardened Android). Disabled on `armv7` and iOS (App Store W^X rules) and disabled on Worker / Smoke-Test VMs.
- **Pack signing:** Offline Ed25519 signing key alongside `keystore/` (gitignored), with an embedded public key ring (`keyId -> [u8; 32]`) in `vmate-core` for seamless key rotation. Debug builds (`#[cfg(debug_assertions)]`) allow unsigned local `packs/dev_override/` hot-reload only.
- **Versioning rule:** `api = 0` stays internal while migrating first-party features; `engine.d.luau` freezes to `api = 1` only after real screens prove every primitive. BoltFFI `UiFrame` / `ThemeRecipe` IR is private to the binary.

## 3. Sandbox & Host Primitives (`rust/vmate-script`)

- `#![forbid(unsafe_code)]`, `edition = "2024"`, `[lints] workspace = true`.
- Strip globals **before** `lua.sandbox(true)`: `loadstring`, `require`, `debug`, `os`, `getfenv`, `setfenv`, `newproxy`, `collectgarbage`, `gcinfo`, `print`.
- Always compile `.luau` source with `ChunkMode::Text` on-device (never accept remote bytecode); cache compiled bytecode locally under `<cache>/bytecode/<archive_sha256>_e<engine_abi>/`.
- Inject `import("shared/attendance")` resolving only normalized relative `.luau` paths within the active pack, compiling once, catching cycles, and caching `table.freeze()` exports.
- Enforce per-VM memory limits (Worker: 8 MiB, UI: 12 MiB, Smoke-Test: 8 MiB) and Luau interrupt instruction budgets (Worker: 5M ops, UI: 500k ops, Smoke-Test: 2M ops).
- Host libraries:
  - `html.*` — wraps `vtop-proto::parser::html` zero-DOM scanner.
  - `time.*` — wraps `vtop-proto::dates` + injected `Clock` (deterministic in VOPR / tests).
  - `text.*` — URL encode, form encode, base64 decode, SHA-256 hex, whitespace collapse.
  - `json.*` — `encode` / `decode` via `serde_json`.
  - `log.*` — structured tracing (`debug`, `info`, `warn`) carrying flow id + `regno`.
  - `captcha.solve` — Tier 0 only, delegates to `vtop-proto::captcha::solve_data_url`.
  - `store.*` — namespaced atomic JSON KV (256 KiB cap per script).

## 4. UI IR & Semantic Primitives (`rust/vmate-domain/src/ui_ir.rs`, `scripts/engine.d.luau`)

- Semantic-only UI: no hex colors, no absolute positions, no per-frame Lua callbacks. Every dynamic sibling requires a unique non-empty `key`. Lengths a script gives are room (`pad`, `spacer`, `space`, a frame's `inset`, each 0 to 64 dp) and a frame's size (`width`, `height`, `min_height`, 0 to 480 dp), so a screen can keep the exact room and sizes a native screen keeps without placing anything absolutely.
- Hard Rust validation budgets per frame:
  - `MAX_NODES = 1_500`
  - `MAX_DEPTH = 24`
  - `MAX_TEXT_BYTES = 2_000` (UTF-8)
  - Unique dynamic sibling keys
- 52 primitives mapped 1:1 to `design/src/vitapmate/ui/` (M3 Expressive), plus `ThemeRecipe` + capped `DrawRecipe` (max 64 layers, 512 path points) executed natively in `drawWithCache` at 120fps.

## 5. Crash-Proof A/B OTA Architecture (`PackState` & `PackManager`)

### Factory archive

`scripts/pack.toml` sets the version for both bundled and published packs.
`mise run pack-publish-dev` writes `max(local version, live dev version) + 1` to that file
before each publish, so changed scripts get a new version even when the app is ahead of dev.
For other releases, bump it above previously shipped and published versions when changing the pack.
The bundled version is the minimum for every channel, including pinned rollbacks.

`mise run factory-pack` runs the same verified ustar/gzip builder as `mise run pack-build`.
The Android and iOS Rust build tasks and release tasks generate the gitignored
`app/assets/factory_pack.tgz`. Android reads the asset with `AssetManager`.
Xcode copies the same file into the app bundle for `NSBundle`.

On first use, `SystemPort::factory_pack` supplies the bytes. Rust validates and caches
the archive and its metadata per core. Reading metadata leaves pending boot attempts
untouched. The app signature protects the factory archive. If it is missing, corrupt
or incompatible, Rust logs the failure and reports scripts unavailable in safe mode,
leaving native recovery and the persisted slots intact.

### On-Disk Layout (`FileSystem::write_atomic`)
```text
<files>/packs/
├── state.json                  # single atomic source of truth (~400 bytes)
├── slot_a/
│   ├── manifest.json           # OTA only, canonical signed manifest bytes
│   ├── signature.b64           # OTA only, Ed25519 signature
│   └── pack.tar.gz             # verified compressed archive (<=4 MiB, <=256 files, <=256 KiB/file)
├── slot_b/
│   └── ...                     # inactive / staging or fallback slot
└── dev_override/               # DEBUG BUILDS ONLY

<cache>/bytecode/
└── <archive_sha256>_e<engine_abi>/
    ├── index.json
    └── *.luauc
```

### Boot Health Gate & Rollback Invariants
1. **Pre-frame-1 isolation:** Cold start reads `settings.json` only; Luau never boots before frame 1.
2. **Factory seeding and upgrades** use slot A on first boot. A newer factory version or a changed factory digest on a seeded slot triggers reseeding. `SlotId::Embedded` remains the persisted name for the bundled fallback. Safe mode uses it without overwriting suspended OTA slots.
3. **2-crash auto-rollback:** A newly activated slot starts in `SlotHealth::Pending { boot_attempts: 0, fallback }`. Each boot increments `boot_attempts` atomically before VM init. If `boot_attempts >= 2`, quarantine `active.sha256` (FIFO cap 16), switch to `fallback` (or `Embedded`), mark `Confirmed`, and emit `pack_rollback`.
4. **Health confirmation:** One clean UI render or parser run marks `Pending` -> `Confirmed`.
5. **Inactive-only staging:** OTA downloads and smoke-tests only into the inactive slot (`A` if active is `B`/`Embedded`, else `B`), keeping the active slot untouched through power loss or `ENOSPC`.
6. **Live swap:** `ArcSwap<LoadedPack>` lets in-flight fetches finish on their cloned `Arc`; mounted screens serialize state and re-render a fresh full `UiFrame` (`base_rev = 0`), with immediate in-process rollback on fatal VM error.
7. **Kill-switch auto-unpause:** Convex `config:status` extends kill-switches with `belowPack`; activating a pack with `version >= belowPack` immediately unpauses affected pages.

## 6. Phased Execution Plan

- **Phase 1:** `rust/vmate-script` foundation, host primitives, sandbox/OOM/interrupt/unwind tests, `ui_ir.rs` + `pack_state.rs` domain models, `scripts/engine.d.luau`, Android/iOS C++ linkage & `mise run script-check`.
- **Phase 2:** Coroutine `LuauMachine<T>` + `SecretHandle` in `vmate-script` / `vtop-client`, `PageId::Script` + `PageContent::Json`, `PackManager` A/B OTA runtime + Convex `config:status` pack payload, `vtop/marks.luau`, `vtop/login.luau`, `vtop/otp.luau`.
- **Phase 3:** `UiFrame` keyed differ, `ScreenRuntime` in `vmate-core`, BoltFFI `engine.rs`, Compose `ScreenStore.kt` + primitive renderer, `scripts/shared/marks.luau` + `scripts/screens/marks.luau` vertical slice + emulator verification.
- **Phase 4:** Bytecode cache, `script_prefs` + `store.*` KV + `scripts/settings.luau`, `mise run script-watch` hot-reload, inspector/StateDump telemetry, VOPR OTA crash/rollback fuzz scenarios.
- **Phase 5:** Full parser, analytics, screen, diff, widget & wrapped migration (Waves A–D).
- **Phase 6:** Scriptable themes & 120fps `DrawRecipe` runner.
- **Phase 7:** Freeze `api = 1` and unlock Tier 1 community plugins.

## Composing schedules and progress cards

Lua owns the layout, selection, sheets and event handlers. The renderer draws
the same controls for any screen. See `scripts/engine.d.luau` for the signatures.

```lua
local block = {
    start = 540, ["end"] = 590, title = "Workshop", subtitle = "Group A",
    value = "216", caption = "North", tone = "accent",
    on_press = { name = "open", arg = "workshop" },
}
local grid = ui.time_grid({ columns = {
    { day = ctx.today, label = "Today", blocks = { block } },
} })
local row = ui.timeline_row({
    block = block, phase = "next", first = true, last = true, muted = false,
}, {
    ui.ring_label({ value = 0.8, label = "80%", hint = "filled", tone = "success" }),
})
local summary = ui.panel({ gap = "md", on_press = "expand" }, {
    ui.medallion({ value = "216", caption = "North", large = true }),
    ui.metric_strip({ metrics = { { key = "Booked", value = "8" }, { key = "Free", value = "2" } } }),
})
```

### Room around nodes

By default the shell keeps a node 8 dp off the screen's sides and 4 dp below
the node above it, and a list keeps `gap` between its items. To lay a screen
out as a native one is laid out, give `pad` and `spacer` instead:

- `pad` on any node replaces that default room: a number for every side, or
  `{ x, y, start, top, ["end"], bottom }`, a named side over `x` or `y`. On a
  `lazy_list` it is the list's content padding (the bottom adds the nav bar).
- `ui.spacer({ size = 12 })` is empty room, as high in a column as it is wide
  in a row.

```lua
ui.lazy_list({ pad = { x = 8, top = 0, bottom = 16 }, gap = "none" }, {
    ui.column({ key = "heading", pad = { x = 4, bottom = 16 } }, {
        title, ui.spacer({ size = 12 }), ui.span_bar(bar),
    }),
    hero,
    ui.row({ key = "title", pad = { start = 4, top = 24, ["end"] = 4, bottom = 10 } }, { ... }),
})
```

Text uses tabular figures unless `nums = false`; turn them off for prose,
where the font's tabular spaces read wide. `alpha = 0.82` draws text at 82% of
its colour, as a second line on a tinted card; `deep = true` draws a toned text
in the tone's deep shade, as on its own tint. `weight`, `size` (sp), `tracking`
(sp) and `leading` (a multiple of `size`, 0.5 to 3) set its type over the style;
the theme scales `sp` but not the multiple, so give heights as `leading`. `runs`
writes one line in parts, each with its own weight, tone, size or tracking, as
a big figure with a smaller `%`.

### Frames, shares and joined groups

There are no page widgets: a card is a column or row with a `frame`, so a pack
update can change any layout. Kotlin keeps only the primitives.

- `frame` on any node draws a box behind it: `fill` (`card`, `low`, `container`,
  `high`, `highest`, `surface`, `veil` for the ink around it at 14%, `ink`,
  `accent`, `tonal`, `faded`), or a `tone` tint (`solid` for its full colour);
  a `shape` (`pill`, `small` … `extra_large_increased`, `tile`, `card`,
  `dialog`, `cookie`, `hero_badge`, `icon_badge`); an `inset` (room inside);
  `width`, `height`, `min_height`; `center` for its content; `border` (a tone);
  and `on_press` with a `label`. Text and icons inside take the frame's ink.
- `share` sizes a child of a row or column by weight, as `share = 1.35` beside
  `share = 1`. It implies `grow`.
- `space` on a row or column is an exact gap in dp, over `gap`. `joined =
  { outer = 22, inner = 8 }` gives the framed children of a row or column one
  connected shape: the ends round by `outer`, the seams by `inner`. A joined
  row also makes its children one height. `scrolls` on a row scrolls sideways.
- `ui.ring` is a progress ring (`value`, `tone`, `size`, `stroke`, `grey` for an
  unknown). `ui.day_grid` is a month of days from `first`: each cell has a tone,
  up to four `marks` or a `badge`, a `corner` text or `icon`, and an `on_press`
  with an arg; `pick` lays it out for choosing days, `square` with square cells.
- A `progress_bar` takes a `height`, a `veil` track for a tinted card, a
  `threshold_label` under its tick, and `from_ms`/`to_ms` for a live wavy line.
- Tone `quiet` is the grey of things not yet known, as a class not posted.

```lua
ui.column({ key = "summary", space = 12, frame = { fill = "low", shape = "extra_large", inset = 16 } }, {
    ui.text({ key = "title", text = "Today", style = "display_small", leading = 1.04 }),
    ui.row({ key = "marks", joined = { outer = 23, inner = 8 }, space = 2 }, {
        ui.icon({ key = "1", icon = "check", share = 1, frame = { tone = "success", height = 46, center = true } }),
        ui.icon({ key = "2", icon = "clock", share = 1, frame = { tone = "quiet", height = 46, center = true } }),
    }),
})
```

A medallion and a time block take `label`, read out in place of their values.
An icon button with `large = true` draws a 24 dp icon that turns in when it
changes, as a top bar's view toggle.

Insert `ui.timeline_gap({ icon = "coffee", label = "Break", hint = "15m" })`
between two rows to keep the icon on the time rail. Set `active` for an
accent label and `done` for an elapsed rail. Format times using
`ctx.settings.clock_24h`. A grid holds at most 31 columns.

For a sheet of facts, group labeled rows with a shared left edge. Use
`on_press` on a row for drill-down. The last two cells can share a line at
a 3:2 width ratio. Set a tone on a medallion for a smaller tinted background
and use `centered = true` on a ring label to put its value inside the ring.

```lua
local facts = ui.fact_grid({ split_last = true }, {
    ui.info_row({ icon = "clock", label = "When", text = "09:00 – 09:50" }),
    ui.info_row({ icon = "map-pin", label = "Where", text = "North" }),
    ui.info_row({ icon = "hash", label = "Room", text = "216" }),
})
```

Use epoch days and minute intervals with `0 <= start < end <= 1440`. The grid
aligns columns by time. The row accepts the current minute for live progress,
and the first and last flags end the connecting line. Give each row a stable
key in a lazy list. A panel takes a theme tone and optional solid fill. Set
`status = true` on a badge for an animated percentage shape. Week strips
send `on_previous` and `on_next` for swipes. Place the view toggle in the page's
`trailing` slot and persist the weekly choice with the boolean `weekly` setting.

With insights enabled for the current semester, read optional results from
`ctx.analytics`. Timetable indexes meetings by `day.start.code` for last-class
and posting status, and days by `day.<day>` for `last_class_day`, `holds_theory` (false when only
labs meet, as after a Lab FAT), `class_days_left` and `upcoming_exam`
(`{ name, day }` or nil). Attendance uses `plan.<course key>` for projections,
`od.<course key>` for pending counts and adjusted percentages, and `pending`
for individual marks. Treat missing entries as unavailable.

Watch `attendance_detail` with `args = { { key = "course_key", value = course.key } }`
when opening a course. Unwatch it on dismissal. A direct detail route already
watches its course. Send `{ type = "toggle_pending", day = day, index = i }`
for the one-based index in the watched classes, or omit the index for a day
selection. The host checks the absence against the current history.
