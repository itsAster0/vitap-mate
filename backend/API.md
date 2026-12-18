# vitapmate backend v3 API

Self-hosted Convex on Railway at `https://vmate.aster0.dev` (behind Railway Edge + Caddy).
Phones use Convex functions over the WebSocket (`/api/*`); this document covers
the HTTP actions (`backend/convex/http.ts`) used by the browser extension, MCP
clients, the mail Worker and the TLSNotary verifier, plus the
Convex → engine contract.

JSON in and out unless noted. Errors are `{ "code": "...", "error": "human text" }`
with the HTTP status (`code` is `snake_case` and stable; `error` is for people).
Unknown paths answer `404 not_found`, invalid JSON `400 bad_request`, unhandled
failures `500 internal_error`. Exceptions: `/mcp` forwards upstream engine
responses as-is, and OAuth's `/register` and `/token` return RFC 6749
`{ error, error_description }`. Times are unix seconds unless noted as ms or
RFC 3339.

## Auth

| Kind | How |
|---|---|
| **key** | Access key (extension, MCP): `Authorization: Bearer vtm_…` (or `/mcp/<key>`). |
| **internal** | Per-caller bearer token: `VERIFIER_TOKEN` (`/internal/proof-ticket`, `/internal/proof-done`), `MAIL_TOKEN` (`/internal/mail`). |
| **discord** | Discord Ed25519 signature (`X-Signature-Ed25519` + `X-Signature-Timestamp` verified with `DISCORD_PUBLIC_KEY`, ±300 s skew). |
| **none** | Public. |

Client IP for per-IP rate limits and `/mcp` forwarding is taken from
`X-Forwarded-For`, `PROXY_HOPS` entries from the end (matching
`rust/vtop-verifier`); `cf-connecting-ip` is ignored.

## HTTP routes

| Method | Path | Auth | Summary |
|---|---|---|---|
| `GET` | `/healthz` | none | `{ service: "vmate-convex", version }`. |
| `GET` | `/v1/config` | none | Public client config (version policy, kill-switches, notices) with `ETag` and `304`. |
| `GET` | `/community/icons/{icon}` | none | Community project icon (`icon`: 32 hex characters). `public, max-age=31536000, immutable`, `ETag`, `304`; `404` for any other name. |
| `GET` | `/v1/whoami` | key | Access key's account, phone link and cache status. |
| `POST` | `/v1/session` | key | VTOP session from cache (`200`), or a pending request (`202`). |
| `GET` | `/v1/session/requests/{id}` | key | Polls a pending session request (`no-store`). |
| `POST` | `/v1/session/expire` | key | Drops the account's cached VTOP session (`204`). |
| `POST` | `/v1/key/token` | key | Short ES256 key JWT for the extension's Convex socket (`no-store`). |
| `POST` | `/v1/pair` | none | Extension polls for the key approved for its pairing code (`no-store`). |
| `GET` | `/.well-known/oauth-protected-resource`, `…/mcp` | none | RFC 9728 protected resource metadata. |
| `GET` | `/.well-known/oauth-authorization-server`, `…/mcp` | none | RFC 8414 authorization server metadata. |
| `POST` | `/register` | none | Dynamic MCP client registration (RFC 7591). |
| `GET` | `/authorize` | none | HTML pairing page for an MCP client. |
| `POST` | `/authorize/poll` | none | Pairing page polls for app approval (`no-store`). |
| `POST` | `/token` | none | Swaps an authorization code + PKCE verifier for an access key (`no-store`). |
| `GET`/`POST`/`DELETE`/`OPTIONS`/`PUT`/`PATCH` | `/mcp`, `/mcp/{key}` | key | MCP JSON-RPC, forwarded to the engine. |
| `POST` | `/internal/proof-ticket` | `VERIFIER_TOKEN` | Verifier consumes an open account proof ticket. |
| `POST` | `/internal/proof-done` | `VERIFIER_TOKEN` | Verifier reports a proof verdict (`204`). |
| `POST` | `/internal/mail` | `MAIL_TOKEN` | Mail Worker delivers a forwarded OTP or Gmail confirmation. |
| `GET` | `/guides/{path}` | none | Bundled help JSON and WebP images, with `ETag` and `304`. |
| `POST` | `/discord/interactions` | discord | Serverless Discord Interactions webhook (`/request`, `/invite`, `/control`, `/feedback`, `/project`, `/community`, modals & buttons). |

Every other `GET`, `POST`, `DELETE`, `PUT` or `PATCH` answers `404 not_found`.

## Client config (`GET /v1/config`, `config:status`)

Public, no auth. The HTTP route and the zero-arg Convex query `config:status`
(called with `{}` so every phone shares one subscription) return the same JSON
(`convex/lib/clientConfig.ts`), with fixed key order:

```ts
type PackChannel = "stable" | "preview" | "dev";
type ScopeMode = "paused" | "cache_only" | "background_off" | "route_direct" | "route_proxy" | "backup_first";
type ScriptPackConfig = {
  channel: PackChannel;
  version: number;
  api: number;
  minEngine: number;
  archiveSha256: string;
  contentSha256?: string | null;
  archiveBytes: number;
  url: string;
  manifestJson: string; // preserve the exact signed UTF-8 bytes
  signatureB64: string;
  rolloutPct: number; // integer from 0 to 100
  autoFrozenAt?: number; // Unix seconds, present during an automatic freeze
  autoFreezeReason?: string;
  pinnedSha256?: string | null;
};

type ClientConfigPayload = {
  schema: 1;
  updatedAt: number; // newest change across the policy, switches and notices; 0 if none
  versionPolicy: {
    minBuild: number | null;
    latestBuild: number | null;
    latestVersion: string | null;
    allowOfflineRead: boolean; // default true
    playUrl: string; // default https://play.google.com/store/apps/details?id=com.vitap_pal.app
    sideloadUrl: string; // default https://github.com/itsAster0/vitap-mate/releases/latest
    noticeId: string | null;
    note: string | null;
  };
  scriptPacks?: Partial<Record<PackChannel, ScriptPackConfig>>; // omitted when empty
  scriptPack?: ScriptPackConfig; // mirrors scriptPacks.stable for older clients
  killSwitches: Array<{ // enabled and unexpired only, by scope asc
    scope: string; // vtop_all, vtop_login, vtop_writes, background_sync, vitian_backup, page:<name>, ...
    mode?: ScopeMode; // omitted for paused
    belowBuild: number | null; // null = every build, else builds < belowBuild
    belowPack?: number; // versions strictly below this pack
    channel?: PackChannel; // only this channel
    title: string | null;
    message: string | null;
    noticeId: string | null;
    expiresAt: number | null;
  }>;
  notices: Array<{ // active and unexpired only, by updatedAt desc then id asc
    id: string;
    revision: number; // bumps on every edit; a dismissed notice shows again
    severity: "info" | "warning" | "danger";
    title: string;
    shortMessage: string;
    body: string;
    belowBuild: number | null;
    minBuild: number | null;
    channels: Array<"play" | "sideload" | "debug"> | null; // null = all
    dismissible: boolean;
    actionLabel: string | null;
    actionUrl: string | null; // https only
    affectedScopes: string[];
    expiresAt: number | null;
    updatedAt: number;
  }>;
};
```

`GET /v1/config` answers `200` with a strong `ETag` (`"<sha256 hex of the
body>"`) and `cache-control: public, max-age=60, must-revalidate`, or `304`
with the same headers when `If-None-Match` matches. It applies CORS like the
key routes (and exposes `ETag`), so the extension and web tools can read it.
Clients should also honour `expiresAt` themselves, as a cached copy can
outlive it. Scopes and notice ids are `[a-z0-9_:.-]{1,64}`; builds are
positive integers.

A kill-switch applies when all specified conditions match. The default mode
`paused` keeps the legacy JSON shape. Other modes restrict reads to cached data
(`cache_only`), disable background work (`background_off`), select a route
(`route_direct` or `route_proxy`) or prefer backup data (`backup_first`).

`admin:setKillSwitch`, `admin:applyPlaybook` and Discord `/control switch`
retain an active rule's mode and pack conditions on partial edits. Pass
`mode: "paused"` to restore a full pause, or explicit null to remove a pack
condition in the dashboard API. In Discord, `paused: true` enables the selected
mode and `paused: false` clears the rule. Direct `config:setKillSwitch`
replaces the entire rule by default.

The signed manifest must name the advertised channel for schema 2. Schema 1
may omit the channel. Any supplied channel must match exactly. The dashboard
publishes through `admin:publishScriptPack`. If `PACK_PUBLIC_KEYS` is configured,
the server checks the Ed25519 signature and channel against the entry for the
manifest's `keyId`. Each entry has a base64 raw public key in `pubkeyB64` and
an array of allowed `channels`. Phones still verify the signed manifest.

Admins can also change config with internal mutations (`config:setScriptPack`,
`clearScriptPack` (defaults to stable), `setKillSwitch`,
`clearKillSwitch`, `upsertNotice`, `removeNotice`, `setVersionPolicy`), from
`bunx convex run` or the Discord Control Panel.

### Script pack uploads

The admin-only Convex action `admin:presignScriptPackUpload({ archiveSha256, archiveBytes })`
accepts a lowercase 64-digit hexadecimal SHA-256 and an integer size from 1
through 4,194,304 bytes. If any required setting below is blank or missing,
the action returns `{ configured: false }`. Otherwise it returns
`{ configured: true, uploadUrl, publicUrl, objectKey, expiresAt, headers }`.
Each issued URL records `script_pack.presign_upload` against the object key
in the admin audit log.

1. PUT the raw archive to `uploadUrl` within 300 seconds. `expiresAt` is in
   Unix seconds. Send both returned headers exactly as signed,
   `Content-Type: application/gzip` and `Cache-Control: public, max-age=60`.
   The URL grants write access until expiry. Keep it out of logs.
2. After a successful PUT, use `publicUrl` as the pack's `url` when publishing.
   This is the CDN base followed by `/packs/<archiveSha256>.tar.gz`. The action
   validates the declared size and hash format. The signed PUT uses
   `UNSIGNED-PAYLOAD`, so it does not enforce either on the uploaded bytes.

Set these variables in the Convex deployment or the uploader's shell. Keep
bucket credentials out of the dashboard.

| Variable | Value |
| --- | --- |
| `PACK_BUCKET_ENDPOINT` | S3 API origin from the provider, without the bucket name or a path |
| `PACK_BUCKET_NAME` | Actual S3 bucket name, including any provider suffix |
| `PACK_BUCKET_ACCESS_KEY_ID` | Access key ID with permission to PUT under `packs/` |
| `PACK_BUCKET_SECRET_ACCESS_KEY` | Corresponding secret access key |
| `PACK_CDN_URL` | Public HTTPS base, e.g. `https://packs.vmate.aster0.dev` |
| `PACK_BUCKET_REGION` | Optional signing region, defaults to `auto`. Use the bucket region for AWS S3 |
| `PACK_BUCKET_FORCE_PATH_STYLE` | Optional, defaults to `true` for `endpoint/bucket/key`. Set `false` for `bucket.endpoint/key` |

For [Railway buckets](https://docs.railway.com/storage-buckets), follow the URL
style in the bucket's Credentials tab. Configure the CDN origin to authenticate
reads from the private bucket and serve the original gzip bytes with the
stored cache policy. For dashboard uploads, allow the dashboard origin to PUT
with both signed headers in the [bucket CORS rules](https://docs.railway.com/storage-buckets/uploading-serving).

From the repository root, preview a build offline or upload a signed pair
with Python 3.10 or later.

```sh
python3 scripts/tools/pack_upload.py --dry-run
python3 scripts/tools/pack_upload.py --archive build/pack.tar.gz \
  --manifest build/manifest.json --signature-b64 "$SIGNATURE_B64" \
  --channel preview --rollout-pct 5
```

Omit both file flags to rebuild in memory with the same `--key-id`,
`--published-at` and `--max-engine` options used for signing. Supply the
Ed25519 signature over the exact manifest bytes for a real upload. The CLI
defaults to the manifest channel (otherwise `stable`) and 0% rollout.
Paste its JSON output into **Publish pack**. Dry runs allow a blank signature
and use a placeholder CDN URL when none is configured.

For `dev`-channel OTA packs, the internal action `admin:publishDevPack`
(`mise run pack-publish-dev`) signs the manifest server-side with
`PACK_DEV_SIGNING_KEY` (base64 PKCS#8 Ed25519, key id `PACK_DEV_KEY_ID`,
default `dev-k1`), checks it against `PACK_PUBLIC_KEYS`, uploads the archive to
the pack bucket, and publishes it to `dev`. Stable and preview packs stay signed
offline.

## Phone pack telemetry

Compute `installHash` locally as the 64 lowercase hexadecimal digits of
`SHA-256("vmate:install:v1\n" + REGNO_UPPER + "\n" + deviceId)`. Hash the UTF-8
bytes with two LF separators and no trailing newline. Use the trimmed uppercase
registration number and the device ID from the phone's signing key.

Before sharing a registration number, call the public Convex mutation
`devices:reportAnonymousPack({ flow, installHash, platform, pack })`. Send no
registration number, device ID or identifying text in the flow or rollback reason.
The hash is a stable pseudonym for this student on this device. Reports are
rate-limited per hash and refresh the unlinked install's 90-day lifetime.
The response is `{ assignedChannel, packPin }`, with null for each absent
assignment. Linked installs receive the account's assignments.

Authenticated phones call `devices:reportPack({ flow, pack, installHash? })`.
The server verifies the hash against the authenticated student and device,
links the install and prior anonymous rollbacks and errors, removes the install expiry,
and copies any channel or pin the account lacks. Older clients may omit the
hash. The mutation returns null.

Both mutations accept the same pack fields. The pack contains
`channel`, `version`, `api`, `engineVersion`, `sha256`, optional `contentSha256`,
`slot`, `health`, `pendingAttempts`, and optional `lastRollback` with
`fromVersion`, `fromSha256`, `reason` (up to 160 characters) and `at` (Unix seconds).
Optional `quarantined` lists up to 32 entry names, each 1–80 characters after trimming.
The server supplies `reportedAt`. Pack hashes are 64 hexadecimal digits or `embedded`.
Only newer rollback timestamps create events, retained for 30 days from receipt.

`account:view` includes `packChannel` (defaults to stable), `packPin` and
`activePack` (both default to null), and each linked phone's `pack` or null.
Each phone in `account:view` and the result of `devices:info` include
`installHash` or null.
Feedback diagnostics can include `packVersion`, `packSha256`, `packChannel`
and `packHealth`.

### Pack errors and quarantine

Send 1–20 errors per batch to `devices:reportAnonymousPackErrors` (required
`installHash`, rate-limited separately per hash) or `devices:reportPackErrors`
(authenticated, optional `installHash`). Both accept the following fields and
return null.

```ts
type PackErrorBatch = {
  flow: string;
  installHash?: string;
  channel: PackChannel;
  version: number;
  sha256: string;
  engineVersion: number;
  platform: string;
  errors: Array<{
    entry: string; // 1–80 characters after trimming
    phase: "compile" | "init" | "view" | "update" | "parse" | "diff" | "theme" | "lower" | "budget" | "oom";
    errorKind: "lua_error" | "prop_error" | "budget_exceeded" | "oom" | "parse_error" | "ir_limit" | "timeout";
    message: string; // up to 240 characters
    count: number; // integer from 1 to 10000
    quarantined: boolean;
    at: number; // Unix seconds of the error
  }>;
};
```

Keep messages and rollback reasons free of personal data, HTML, credentials
and tokens. The most common rollback reason can appear in public config.
Anonymous errors inherit an existing install link. Authenticated reports verify
the supplied or previously linked hash and record the account and device.
Errors expire 30 days after receipt. Account deletion removes linked errors.

### Fleet monitoring

The admin-only query `admin:scriptPackErrors({ channel?, entry?, sha256?, phase?, limit? })`
returns the newest matching `events` (default 100, range 1–500) and `groups`
computed over those events. Each event includes its `id`, nullable `regno` and
`installHash`, `deviceId`, pack and platform metadata and error fields. Groups
share channel, version, archive hash, entry, phase, error kind and message.
They include `uniqueInstalls`, summed `totalHits`, distinct `quarantinedCount`
and the latest `lastAt`.

`admin:scriptPacksOverview({})` adds `totalErrors24h` (sum of counts),
`quarantinedDevices` (latest pack status has quarantined entries), `autoFrozen`
(channel, version, sha256, reason and frozenAt) and `errorAlerts`. Each alert
groups a channel, entry and archive hash across at least three unique installs.
A `vtop_parse_spike` counts phase `parse` with kind `parse_error` in the last
15 minutes. A `script_crash_spike` counts other errors in the last hour. Alerts
include version, unique installs, total hits, the most frequent message by hit
count and the latest event time.

Each new rollback from the active archive triggers a check while rollout is
positive. The server counts distinct installs that rolled back on this channel
and archive in the last 24 hours. Exposure includes those installs and phones
still reporting that archive, counted once by install hash or device ID.
Five rollbacks freeze the rollout regardless of rate. Three or four freeze it
when at least five installs were exposed and the rate exceeds 5%. A freeze
sets rollout to zero in config and active history and records a
`script_pack.auto_freeze` audit event. Widening via `admin:setScriptPackRollout`
or publishing a new pack clears the active freeze.

## Access keys & pairing (extension, MCP)

Routes under `/v1/whoami`, `/v1/session*`, `/v1/key/token` and `/v1/pair` apply
CORS (`ALLOWED_ORIGINS`, empty allows `*`; methods `GET, POST, DELETE, OPTIONS`;
headers `Content-Type, Authorization`) and answer `OPTIONS` with `204`. Invalid
keys return `401 key_unknown`. `x-vtop-client: mcp` tags MCP key usage.

- **`GET /v1/whoami`** → `{ registrationNumber, keyLabel, keyCreatedAt, keyLastUsedAt, keyOutings, keySession, semesterId, settings: { cacheSession, alwaysUseVault, phoneWaitSecs, vaultTtlSecs }, phoneLinked, phone: { label, notifications } | null, savedCredentials, vaultSavedAt, credentialsRejectedAt, cachedSession }`.
- **`POST /v1/session`** (`cache-control: no-store`) →
  - `200 { status: "ready", session: { cookies }, cookies: [Cookie-Editor], source: { from, cached, madeAt }, cacheable }` when `settings.cacheSession` is on and the cached session still validates on VTOP (`cacheable: true`);
  - `202 { status: "pending", stage: "starting" | "phone" | "server", serverDueAt, pushSent, requestId, pollAfterMs, expiresAt }` with `retry-after: 2` when a new or in-flight request is opened/joined;
  - `403 session_off` for an AI app's key (kind `mcp`, the key list's `kind`) without `session` (`keys:setSession`, off by default) unless the call proves it comes from our engine with `x-vtop-internal: $INTERNAL_TOKEN` (the read tools' fetches; the engine's `get_session` checks `keySession` itself before asking). The extension's paired keys (kind `browser`) are never refused;
  - `429 rate_limited` (`retry-after: 60`) past 60 calls/min per account.

  The phone's approve sheet shows the key's name and the address it asked from: the caller's own, or for `x-vtop-client: mcp` the one our engine states in `x-vtop-asker-ip` (where the AI app's `/mcp` call came from), believed only with `x-vtop-internal: $INTERNAL_TOKEN`.
- **`GET /v1/session/requests/{id}`** (`cache-control: no-store`) →
  - `202 { status: "pending", stage, serverDueAt, pushSent }`,
  - `200 { status: "ready", session, cookies, source, cacheable }` (`cacheable` mirrors `settings.cacheSession`; when `false`, the request's cookies are scrubbed 30 s after completion and later polls return `410 request_expired`),
  - `200 { status: "error", code, error }`,
  - `403 session_off` on the same terms as `POST /v1/session`, `404 request_not_found`, or `410 request_expired`.
- **`POST /v1/session/expire`** → `204`.
- **`POST /v1/key/token`** (`cache-control: no-store`) → `200 { jwt, expiresAt }` (`expiresAt` in ms; 24 h ES256 JWT with `{ sub: keyHash, kind: "key" }` for the extension's Convex socket; does not record a key use; `429 rate_limited` with `retry-after: 60` past the per-account bucket).
- **`POST /v1/pair`** (`cache-control: no-store`, per-IP + global rate limit) → `{ code }` (10-char Crockford base32, dashes/spaces/case ignored) → `202 { status: "pending", pollAfterMs }` or `200 { status: "ready", key }` (handed out once); `400 bad_request`, `429 rate_limited`.

**Extension live queries.** With the key JWT from `/v1/key/token`, the extension
subscribes over Convex to `extension:key` (live account view including
`settings.cacheSession`, `null` when revoked), `extension:request({ requestId })`
(live progress including `pushSent` and server sign-in step, never cookies;
returns `not_found` after expiry or 30 s scrub), and
`extension:pairing({ codeHash })` (`{ ready }`, no auth). Cookies and paired
keys still transfer once over HTTPS.

## OAuth 2.1 for MCP clients

Public PKCE (`S256` only) authorization code flow with dynamic client
registration. Issued bearer tokens are normal `vtm_…` access keys (capped at 10
per account, outings forced off on OAuth approval, `session` off until the student turns it on). Metadata, `/register` and
`/token` send `access-control-allow-origin: *` and answer `OPTIONS` with `204`.
`/register`, `/authorize`, `/authorize/poll` and `/token` are rate-limited per
IP and globally.

- **`GET /.well-known/oauth-protected-resource`**, **`…/mcp`** — RFC 9728 metadata pointing at `<PUBLIC_URL>/mcp`.
- **`GET /.well-known/oauth-authorization-server`**, **`…/mcp`** — RFC 8414 metadata (`authorization_endpoint`, `token_endpoint`, `registration_endpoint`, `S256`, `none`).
- **`POST /register`** (`cache-control: no-store`) — RFC 7591 JSON (`redirect_uris`: 1–20 `https`, loopback `http`, or app-scheme URIs without fragments; optional `client_name`, `grant_types`). Answers `201`. Unused clients expire after 90 days.
- **`GET /authorize`** — `response_type=code`, `client_id`, `redirect_uri`, `code_challenge`, `code_challenge_method=S256`, optional `state` (≤ 4096 chars), optional `resource` (`<PUBLIC_URL>` or `<PUBLIC_URL>/mcp`). Returns the HTML pairing page with a 10-char code and QR (10 min TTL).
- **`POST /authorize/poll`** (`cache-control: no-store`) — `{ poll }` (64-hex) → `202 { status: "pending", pollAfterMs }`, `200 { status: "ready", redirect }`, or `410 request_expired`.
- **`POST /token`** (`cache-control: no-store`) — form-encoded `grant_type=authorization_code`, `code`, `client_id`, `redirect_uri`, `code_verifier`, optional `resource` → `200 { access_token: "vtm_…", token_type: "Bearer" }`. Codes live 60 s and are single-use.

## MCP (`/mcp`, `/mcp/{key}`)

Any method on `/mcp` or `/mcp/{key}`. `OPTIONS` preflights answer `204` directly
with CORS (`access-control-allow-origin: *`; methods `GET, POST, DELETE, OPTIONS`;
headers `Content-Type, Authorization, MCP-Protocol-Version`). Other calls must
present a valid `vtm_…` key in `Authorization: Bearer …` or the path; otherwise
Convex answers `401` with `WWW-Authenticate: Bearer resource_metadata="<PUBLIC_URL>/.well-known/oauth-protected-resource/mcp"`
and CORS headers. Valid requests (body ≤ 64 KiB, else `413 too_large` with CORS)
are forwarded to `ENGINE_URL` with `x-forwarded-for` set from `PROXY_HOPS`
(timeout 32 s → `504 vtop_timeout`; unreachable → `503 engine_unavailable`, both
with CORS). Forwarded engine responses carry CORS headers, and engine `401`
responses get `WWW-Authenticate` added if missing.

## Internal routes

Each internal route accepts only its own bearer token (`401 unauthorized`
otherwise):

| Route | Token | Request | Response |
|---|---|---|---|
| `POST /internal/proof-ticket` | `VERIFIER_TOKEN` | `{ ticket }` (32 lower-case hex) | `200 { device }`; `404 challenge_invalid`; `429 too_many_proofs` (ticket stays open) |
| `POST /internal/proof-done` | `VERIFIER_TOKEN` | `{ ticket, regno }` or `{ ticket, code }` | `204`; `400 bad_request`; `404 challenge_invalid` |
| `POST /internal/mail` | `MAIL_TOKEN` | `{ addressId, receivedAt, otp?, gmailConfirm?: { code?, link?, requester? } }` (`receivedAt` in ms) | `200 { ok: true }`; `400 bad_request`; `404 mailbox_not_found` |
| `POST /internal/releases/register` | `RELEASE_TOKEN` or `INTERNAL_TOKEN` | `{ versionCode, versionName, track?, summary, sections, githubReleaseId?, githubReleaseUrl? }` | `200 { ok: true, created, status, versionCode }`; `400 bad_request`. Registers a release for `releases:pollPlay` & `/control` |

## Guides (`/guides/{path}`)

Serves the files bundled from `backend/guides/` by `bun dev/gen-guides.ts`
(`forwarding.json`, `updates.json`, `demo.json`, and WebP images under
`forwarding/`). Carries `ETag` and `cache-control: public, max-age=3600`;
honors `If-None-Match` with `304`. JSON files carry `"schema": 1` and are also
readable as Convex queries (`guides:updates`, `guides:forwarding`, `guides:demo`).

## Discord invite bot (`POST /discord/interactions`)

Serverless Discord HTTP Interactions endpoint (`convex/discord.ts`). Every
request is verified with `DISCORD_PUBLIC_KEY` (Ed25519 over
`timestamp || rawBody`, ±300 s skew; `401 invalid_signature` on failure, `413
too_large` above 64 KiB). Answers `PING` (`type: 1`) with `{ type: 1 }`.
Restricts interactions to `DISCORD_GUILD_ID` when set, and gates `/invite *`
and Approve/Deny buttons strictly to `DISCORD_ADMIN_USER_ID` (fails closed when
unset). Register guild slash commands with `bun run discord:register` (pass
`-- --global` explicitly for global commands, `dev/discord-register.ts`).

`/control` (admin only) provides minimal emergency and channel controls in
Discord: `/control status` prints the current version policy, kill-switches,
access flags, auto-accept status, active notices and latest release;
`/control switch <scope> <paused> [duration] [message]` toggles any global or
`page:*` kill-switch; and `/control updates-channel` configures the release
announcement channel and role ping. Full Control Panel editing (notices,
version policy, flags, releases) lives in the Admin Web Dashboard (`admin/`).

## Community projects

`/project` (any student) opens the apply form (name, what it does, link, type
and an optional icon file) or lists their own applications and asks for
changes; the maker name and a source code link come through Add more on the
reply. Limits: 2 waiting applications per student; name, maker, section title,
page title and apply title 40 characters, description 300, apply line 120,
links 300, decline reason 300. Links must be `https:`, with no user name or
password, and are stored normalised (a missing scheme is added, spaces trimmed,
`http://` refused).
Icons: PNG, JPEG or WebP by content, at most 512 KB, sides 128 to 1024 px, long
side at most 1.25 times the short side; a bad icon drops only the icon.

`/community post [channel]` and `/community channel [channel]` are owner only
(`DISCORD_ADMIN_USER_ID`; review card `cp:ok|no|pub:*` buttons check it too).
`post` posts the public Add your project button; `channel` sets the private
channel where Approve/Decline/Publish review cards are posted. Full CMS editing
and arrangement lives in the Admin Web Dashboard (`admin/`). At most 60 projects
and 10 sections.

Public queries, no auth, shared by every phone:

- `community:page {}` (live) returns the published page: `schema: 1`,
  `revision`, `title`, `showOnMore`, `apply` (`open`, `title`, `body`), `top`
  (one project or null, never repeated in `sections`) and `sections`
  (`id`, `title` or null, `projects`; empty sections are left out). Hidden
  projects are not sent. A project whose `until` has passed may still be sent
  (the query result only changes when the page does), so phones drop such
  projects themselves, `top` included. Icons load from `/community/icons/{icon}`.
  Each project also carries additive `openUrl` (`{PUBLIC_URL}/c/{id}`) and
  optional `sourceOpenUrl` (`{PUBLIC_URL}/c/{id}/source`) redirect links so
  updated apps keep displaying the canonical project host while opening the
  tracked redirect (`GET /c/{id}[/source]` → `302` with `utm_source=vitap_mate&utm_medium=community`,
  bot/prefetch filtering, 1/min IP dedup, and 90-day daily IST aggregates).
  The Discord link is `discordUrl` from `access:check`. Shape guarded by
  `rust/vmate-shared/vectors/community_page.json`.
- `community:preview { code }` returns the unpublished draft in the same shape
  while the owner's preview code is live and matches, else `null`. Apps must not
  keep it as the saved page.

Authenticated student upvote calls (require the phone's access JWT):

- `community:myUpvotes {}` returns the array of project ids upvoted by the
  caller's verified account (`[]` for the demo account).
- `community:toggleUpvote { flow, projectId }` adds or removes the caller's
  upvote on a live project (`realCaller`, rate-limited) and returns
  `{ upvoted, upvotes }`. Removing an existing upvote is allowed even if the
  project was later hidden. Deleting the account (`account:remove`) removes its
  upvotes and decrements counts.

## Convex functions (phones & extension)

Phones talk to Convex over `/api/*` using signed `vm1` calls (`auth:proveStart`,
`auth:token`) or their ES256 access JWT (`account:view`,
`account:signIns`, `account:setSettings`, `account:saveCredentials`,
`account:forgetCredentials`, `account:setSemester`, `account:removeDevice`,
`account:clearSignIns`, `account:remove`, `app:*`, `auth:signOut`, `devices:*`,
`keys:*`, `mail:*`, `pair:info`, `sessions:*`),
plus public queries (`config:status`, `guides:*`, `proxy:info`). `account:view`
includes `sessionSavedAt`, `sessionSource`, `vaultExpiresAt` and
`settings.cacheSession` (`false` by default for new accounts; missing on legacy
rows reads as `sealedVault !== null`); `sessions:pending` reports `pushSent` per
request and always sets `wantCredentials: false`. Burn-After-Proving account proofs
connect to `wss://vmate.aster0.dev/proof/v2?ticket=` (routed by Caddy
to `rust/vtop-verifier`).

## Convex → engine (`rust/vtop-engine`)

Every Convex → engine call carries `Authorization: Bearer <INTERNAL_TOKEN>` plus
`x-vtop-flow` and `x-vtop-regno` trace headers (except `/mcp`, which preserves
the client's key).

| Route | Purpose |
|---|---|
| `POST /engine/session` | Validate cookies or a sealed session (`{ cookies, seal? }` or `{ sealedSession, account, seal? }`, `seal` defaults `true`; `seal: false` omits `sealedSession`) → `SessionChecked`. |
| `POST /engine/seal` | Seal saved credentials (`SealVault`) under `VAULT_KEY` → `{ sealedVault }`. |
| `POST /engine/login` | One step of server sign-in: `{ account, sealedVault, forwarding }` or `{ account, sealedState, otp }` → tagged `LoginStepped` (`ok`, `otp_needed`, `invalid_credentials`, `vault_unusable`, `forwarding_required`, `gmail_revoked`, `failed` with optional `code` + `reason`). |
| `POST /engine/mcp/evict` | Evict the MCP server's in-memory session and key caches for `{ keyHashes: [sha256Hex] }` → `{ evicted }`. Called when storage turns off, a session is cleared, a key is revoked, or an account is deleted. |
| `ANY /mcp`, `/mcp/{key}` | MCP tools (`vtop-mcp`). |

## Admin dashboard (`admin/` + `/admin/auth/*` + `admin:*`)

Browser admin SPA authenticated via Discord OAuth (`identify` scope) verified against `DISCORD_ADMIN_USER_ID` (fail-closed when unset):

- `GET /admin/auth/login?origin=<dashboardOrigin>` — validates `origin` against `ADMIN_URL` / `ADMIN_ORIGINS`, signs a 10-minute HMAC state token, and redirects to Discord OAuth (`redirect_uri: <PUBLIC_URL>/admin/auth/callback`).
- `GET /admin/auth/callback` — verifies state, exchanges the Discord code with `DISCORD_CLIENT_SECRET`, checks `/users/@me` `id === DISCORD_ADMIN_USER_ID`, issues a 60-second single-use code (`adminAuthCodes`), and redirects to `<origin>/?code=<code>` (or `/?auth_error=forbidden`).
- `POST /admin/auth/exchange` (CORS restricted to `ADMIN_URL` / `ADMIN_ORIGINS`) — `{ code }` → `200 { jwt, expiresAt, user: { id, username } }`. Mints an ES256 JWT (`kind: "admin"`, 7-day TTL) that `identity.ts` rejects on all phone endpoints and `requireAdmin` enforces on all `admin:*` queries/actions (`admin:me`, `admin:overview`, `admin:invites`, `admin:community`, `admin:feedbackList`, `admin:feedbackThread`, `admin:releases`, plus mutation/action wrappers).

## Configuration

Convex deployment env (listed in `backend/.env.example`, set via `bunx convex env set`):

- **Required:** `JWT_PRIVATE_JWK`, `JWT_PUBLIC_JWK`, `INTERNAL_TOKEN`,
  `MAIL_TOKEN`, `VERIFIER_TOKEN`,
  `ENGINE_URL`, `PUBLIC_URL`, `MAIL_DOMAIN`, `PROXY_HOPS` (`3` behind Railway's
  edge + origin proxy + Caddy; `4` if Cloudflare orange-cloud is enabled).
- **Optional (unset or empty turns off / uses default):** `ALLOWED_ORIGINS`
  (empty allows `*`), `PROXY_URL` (unset disables the Proxy route),
  `FIREBASE_CREDENTIALS_JSON` (unset disables FCM pushes), `FCM_URL` (test
  override; unset or empty uses `https://fcm.googleapis.com`),
  `DISCORD_PUBLIC_KEY`, `DISCORD_BOT_TOKEN`, `DISCORD_ADMIN_USER_ID`,
  `DISCORD_APP_ID`, `DISCORD_CLIENT_SECRET`, `DISCORD_GUILD_ID`,
  `DISCORD_INVITED_ROLE_ID`, `DISCORD_COMMUNITY_ROLE_ID`, `DISCORD_API_URL`, `ADMIN_URL` (serverless
  Discord bot and Admin Dashboard OAuth).
