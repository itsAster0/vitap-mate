---
name: add-vtop-page
description: Add a new VTOP read page end to end, from the parser in vtop-proto to a screen that draws it with rememberPage. Use when a feature needs data from a VTOP page the app doesn't fetch yet.
---

# Add a VTOP page

A read page needs code in `vtop-proto`, `vtop-analytics` (or `vmate-domain`),
`vmate-core`, `vmate-ffi` and the feature, and nothing in `vtop-client` or
`vtop-engine`: both run every spec in `spec::each`. Writes and downloads still
keep a method in `rust/vtop-client/src/client/`.

## Steps

1. **Parser.** `rust/vtop-proto/src/parser/<page>.rs` (add it to `parser/mod.rs`),
   returning a type from `vtop-proto`'s types. Parsers never panic: skip rows
   that don't fit and read missing cells as empty.
2. **Parser test.** Save a synthetic or redacted page as
   `rust/vtop-proto/tests/fixtures/<page>.html` (never a real student's page),
   add a case in `tests/parsers.rs`, then write its snapshot with
   `UPDATE_SNAPSHOTS=1 cargo test -p vtop-proto --test parsers`. Read the new
   `<page>.expected.json`; never edit it by hand.
3. **Machine.** The request(s) in `rust/vtop-proto/src/pages.rs`, next to the
   others (`pages::mentor_details` is a small one).
4. **Spec.** A `pub const X: PageSpec<T>` in `rust/vtop-proto/src/spec.rs`
   (name, args, cache file, build) and `visit.page(&X)` at the **end** of
   `spec::each`. Run `cargo test -p vtop-proto specs_keep_their_contract`: it
   prints the line to append to `rust/vtop-proto/tests/spec_contract.txt`.
   Append it in the same change. Never rename or reorder an existing spec's
   name, args or file: old apps and the deployed engine use them.
5. **View model & Core.**
   - Put pure academic calculations and `#[cfg_attr(feature = "ffi", boltffi::data)]`
     view records in `rust/vtop-analytics/src/` (or app-only models in
     `rust/vmate-domain/src/pages/`). Never expose a `vtop-proto` type over BoltFFI.
   - Add `cached_x(&self, flow)` and `fetch_x(&self, flow, ...)` in
     `rust/vmate-core/src/pages/<feature>.rs` (flow id first):
     - `fetch_x` calls `Core::fetch(&spec::X, ...)` (cached under the picked
       semester), `Core::saved` (for non-semester cached pages), or `Core::page`
       for a page that isn't cached.
     - `cached_x` reads it back with `read_page` (or `read_kept`).
     `profile.rs` is a short example.
   - Add the `PageId` and `PageContent` variants in
     `rust/vmate-domain/src/policy/page_state.rs` and its fetch/cache row in
     `rust/vmate-core/src/sync/watch.rs`.
   - Add tests next to the module or in `rust/vmate-core/src/tests.rs`.
6. **FFI.** Add typed `#[boltffi::export]` forwarders (`cached_x`, `fetch_x`) on
   `Core` in `rust/vmate-ffi/src/pages.rs` (wrapping async methods with
   `catch_async_result`).
7. **Bindings.** `mise run rust-android-dev` for a quick arm64 emulator build
   (or `mise run bindings` to regenerate only the Kotlin file; reserve
   `mise run rust-android` for releases and 32-bit testing).
   `core/src*/vitapmate/core/VmateFfi*.kt` is gitignored and regenerated on build;
   never edit it by hand.
8. **Screen.** In the feature, off the main thread and once per screen state:
   `rememberPage<T>(PageId.X)` drawn with `PageScaffold`
   (`core/src/vitapmate/data/Page.kt`).

## Touch every surface

- Routes: try it on Direct and Proxy (Settings → Connection).
- Cached and fresh: open the screen with no cache, then again offline.
- vtop-mcp: add a `get_x` tool in `rust/vtop-mcp/src/tools.rs` if agents should read it.
- Demo: add the page to `backend/guides/demo.json` under `pages`,
  keyed `name@semester?arg=value` like the others, so the demo account shows it.
- updates.json: give the feature `"since": <versionCode>` in
  `backend/guides/updates.json`.
- The backend needs nothing for a read page unless the spec's shape is new to it;
  check `backend/API.md`.

## Check

```sh
mise run check-changed
```

(Covers `cargo fmt`, feature-isolation checks, `clippy`, Rust tests, Kotlin tests,
and `detekt` for everything touched.)

Then run it on the emulator (see the `test-on-emulator` skill).
