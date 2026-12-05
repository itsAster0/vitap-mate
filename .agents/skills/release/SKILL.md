---
name: release
description: Prepare an app release for Google Play (version, changelog, updates.json, update priority, tag). Use only when the user asks for a release; every step that uploads or deploys needs their explicit OK.
---

# Release

Google Play tracks the app as `com.vitap_pal.app` (the Flutter app's id) and takes the AAB. Nothing here runs without the user asking for a release. Each step marked **ask** uploads or deploys: say what it will do and wait for an explicit OK for that step.

## Version & priority scheme

- **`versionCode`** in `app/module.yaml`: `M mmm p bb` from `3000000` (`3.0.0` → `3000000`, `3.0.4` → `3000410`, `3.1.0` → `3001000`). Play refuses a code it has seen.
- **In-app update priority** (`UPDATE_PRIORITIES` in `fastlane/Fastfile`, `DEFAULT_UPDATE_PRIORITY = 2`):
  - `0–1`: nothing
  - `2`: pill above the nav bar
  - `3`: Play flexible dialog on start
  - `4`: Play full-screen update (closable)
  - `5`: blocking screen (`app/src/vitapmate/PlayUpdate.kt`)
  Promotions reuse the priority set for that `versionCode`.

## Order

1. Check the last release commit (`jj --no-pager log -r 'description(glob:"chore(release)*")' -n 1`, or the last `v*` tag).
2. Run `mise run notes` to draft release notes from commits since then and stub this `versionCode`'s Play changelog and `updates.json` entry. Edit the drafts.
3. In one change:
   - Raise `versionCode` and `versionName` in `app/module.yaml`.
   - Write `fastlane/metadata/android/en-GB/changelogs/<versionCode>.txt`, at most 500 characters (`wc -m` it).
   - Add the release (newest first) in `backend/guides/updates.json`, with `"since": <versionCode>` on features it adds.
   - Add a line in `UPDATE_PRIORITIES` in `fastlane/Fastfile` if the priority differs from `2`.
4. Check: `mise run check`, then verify on the emulator. Prefer `mise run distribute` (arm64 `rust-android-dev` test APK) for quick sanity checks, or `mise run release` + `adb install -r build/vitapmate-release.apk` when testing the minified release APK locally.
5. Commit only when asked (`chore(release): <versionName>`), with `jj --no-pager`.
6. **ask** `bun dev/gen-guides.ts` and `bunx convex deploy` in `backend/` (`updates.json` is bundled into Convex).
7. **ask** Push the tag `v<versionName>`. Prefer letting CI (`android-release.yml`) verify `versionName`, build the signed 64-bit + 32-bit AAB, and upload it to `internal` rather than tying up a local agent turn.
8. **ask** Promotion: Play Console, or `bundle exec fastlane android promote_testing` (friends, alpha, beta). Production is its own lane:
   - `promote_production` (default `rollout:0.2`), `widen_rollout rollout:0.5` (or `1`).
   - `status` only reads and shows each track's release.
   - From a laptop (with `keystore/` and `keystore/play-service-account.json`, `bundle install`): `upload_internal`, `upload_testing` (internal → friends/alpha/beta), or `upload_all` (adds production).

## Don't

- Run `fastlane android upload_internal`, `upload_testing`, `upload_all`, `promote_testing`, `promote_production`, `widen_rollout`, or push a `v*` tag without an explicit OK (never push a tag to "test").
- Reuse a `versionCode`, or change one that was uploaded.
- Read or print `keystore/`, `app/keystore.properties`, or `fastlane/key.json`.
