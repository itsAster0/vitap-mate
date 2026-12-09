---
name: release
description: Prepare an app release for Google Play (version, CHANGELOG.md, Play changelog, updates.json, update priority, tag, Play watcher). Use only when the user asks for a release; every step that uploads or deploys needs their explicit OK.
---

# Release

Google Play tracks the app as `com.vitap_pal.app` (the Flutter app's id) and takes the AAB. Nothing here runs without the user asking for a release. Each step marked **ask** uploads or deploys: say what it will do and wait for an explicit OK for that step.

## Version & priority scheme

- **`CHANGELOG.md`** (repo root) is the single source of truth for release notes, `versionCode`, Play changelog (`### Play`), `backend/guides/updates.json` (`releases`), `fastlane/priorities.json`, GitHub Release notes, and Discord `#◆・app-updates` announcements.
- **`versionCode`** in `app/module.yaml`: `M mmm p bb` from `3000000` (`3.0.0` → `3000000`, `3.0.4` → `3000410`, `3.1.0` → `3001000`, `3.2.7` → `3002700`). Play refuses a code it has seen.
- **In-app update priority** (`priority=2` default in `CHANGELOG.md` → `fastlane/priorities.json`):
  - `0–1`: nothing
  - `2`: pill above the nav bar
  - `3`: Play flexible dialog on start
  - `4`: Play full-screen update (closable)
  - `5`: blocking screen (`app/src/vitapmate/PlayUpdate.kt`)
  Promotions reuse the priority set for that `versionCode`.

## Order

1. Draft user-facing bullets into `CHANGELOG.md` under `## [Unreleased]`:
   - `mise run notes` prints app-facing commits since the last `v*` tag / `chore(release)` commit and lists any server/worker dirs (`backend/`, `proxy/`, `mail/`, `deploy/`) that changed. Pass `--append` to append draft bullets into `CHANGELOG.md`, then edit them into students' words.
2. Promote `[Unreleased]` in one command:
   - `mise run release-prep <version>` (optional `--code`, `--priority 0-5`, `--summary`).
   - Updates `CHANGELOG.md`, `app/module.yaml`, `fastlane/metadata/android/en-GB/changelogs/<code>.txt` (enforcing ≤500 chars), `backend/guides/updates.json`, `backend/convex/lib/guideFiles.ts`, and `fastlane/priorities.json`.
   - If you tweak `CHANGELOG.md` afterwards (e.g. `> summary` or `### Play`), run `mise run release-sync`.
   - If the release adds entries to `features` in `backend/guides/updates.json`, add `"since": <versionCode>` manually and re-run `bun dev/gen-guides.ts` in `backend/`.
3. Check: `mise run release-check` and `mise run check`, then verify on the emulator. Prefer `mise run distribute` (arm64 `rust-android-dev` test APK) for quick sanity checks, or `mise run release` + `adb install -r build/vitapmate-release.apk` when testing the minified release APK locally.
4. Commit only when asked (`chore(release): <versionName>`), with `jj --no-pager`.
5. **ask** Deploy Convex (`cd backend && bunx convex deploy`) and any server/worker changes flagged by `mise run notes` (plus `bun run discord:register` if `backend/dev/discord-register.ts` changed).
6. **ask** Push the tag `v<versionName>`. CI (`android-release.yml`) verifies `CHANGELOG.md` sync & `versionName`, builds the signed 64-bit + 32-bit AAB + APKs, uploads to `internal`, creates a **draft** GitHub Release with the APKs, and registers the pending release with Convex.
7. **ask** Promotion: Play Console, or `bundle exec fastlane android promote_testing` (friends, alpha, beta). Production is its own lane:
   - `promote_production` (default `rollout:0.2`), `widen_rollout rollout:0.5` (or `1`).
   - **Caution:** Never run `promote_testing`, `promote_production`, or `widen_rollout` while a production release is already `IN_REVIEW` on Play — Fastlane `supply` cancels and restarts in-flight reviews.
   - `status` only reads and shows each track's release.
   - Local `mise run bundle` requires `VMATE_SERVER_URL=https://vmate.aster0.dev` (unless `VMATE_LOCAL_ONLY=1`), refreshes production `app/res/values/firebase.xml`, and verifies both ABIs + signature.
8. **Go-live announcements (automatic):** Once Play finishes reviewing production and reports `PUBLISHED`, Convex's 10-minute `releases:pollPlay` cron automatically posts the Discord `#◆・app-updates` embed (and edits it if a staged rollout widens), un-drafts the GitHub Release, and updates `config:setVersionPolicy` (`latestBuild` / `latestVersion`). You can also trigger **Announce** / **Check Play** / **Skip** at any time from the Discord `/control` panel.

## Don't

- Run `fastlane android upload_internal`, `upload_testing`, `upload_all`, `promote_testing`, `promote_production`, `widen_rollout`, or push a `v*` tag without an explicit OK (never push a tag to "test").
- Reuse a `versionCode`, or change one that was uploaded.
- Read or print `keystore/`, `app/keystore.properties`, or `fastlane/key.json`.
