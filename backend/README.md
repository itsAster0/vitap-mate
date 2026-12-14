# backend

The v3 server state: one self-hosted Convex deployment (`vmate.aster0.dev`).
The HTTP contract is [`API.md`](API.md), and the Rust/server architecture is in
[`rust/ARCHITECTURE.md`](../rust/ARCHITECTURE.md).

## Layout

```
convex/schema.ts        every table; regno only on accounts, the rest link by accountId
convex/auth.config.ts   customJwt provider (PUBLIC_URL + JWT_PUBLIC_JWK)
convex/convex.config.ts Convex app config (@convex-dev/rate-limiter)
convex/auth.ts          Burn-After-Proving proof tickets (taken and judged by vtop-verifier over /internal/proof-*), auth:token (7-day JWT, renewed with the device signature), signOut
convex/access.ts        invite-only feature flag (`featureFlags`, incl. `discordUrl`) & allowlist (`invites`): live public `access:check`, internal admin `setInviteOnly`, `setDiscordUrl`, `allow`, `revoke`
convex/account.ts       account:view, account:signIns and the account's settings (cacheSession off by default), phones, sign-ins, delete
convex/admin.ts         Admin Web Dashboard API (`admin/*` live queries & actions, strictly gated by `kind: "admin"` JWT matching `DISCORD_ADMIN_USER_ID`)
convex/config.ts        public client config: live zero-arg `config:status` (also `GET /v1/config` with ETag), internal `adminSnapshot`, `setKillSwitch`, `clearKillSwitch`, `upsertNotice`, `removeNotice`, `setVersionPolicy`
convex/app.ts           app:sessionClear
convex/logins.ts        server sign-ins as scheduled engine steps: the OTP mail resumes them
convex/proxy.ts         proxy:info, the Proxy route's Worker (PROXY_URL)
convex/pair.ts          pair:info and pairing a browser or AI app
convex/devices.ts       the install itself
convex/discord.ts       serverless Discord bot (`POST /discord/interactions`): student `/request` & `/project` apply flows, Approve/Deny review cards, `/feedback` notifications & quick replies, minimal `/invite`, `/control status|switch|updates-channel`, `/community post|channel`
convex/community.ts     Community projects page: public live `community:page {}` and `community:preview { code }`, authenticated `community:myUpvotes {}` and `community:toggleUpvote { flow, projectId }`, draft/live documents, applications, icons (`GET /community/icons/<icon>`), publish
convex/feedback.ts      student feedback threads: live feedback:list, create, reply, markRead; one card per thread in a private Discord channel, answered there (`/feedback`, card buttons)
convex/sessions.ts      key holders' session requests, sessions:pending, sessions:answer, sessions:scrubRequest (30 s cookie scrub when storage off), sessions:evictMcpCache
convex/keys.ts          access keys for the extension and MCP: named when made, renamed, revoked (revoking evicts MCP RAM cache); setOutings and setSession (an AI app may take the live VTOP session; off by default)
convex/extension.ts     the extension's live queries (extension:key, request, pairing)
convex/guides.ts        public queries serving guides/*.json
convex/identity.ts      internal caller check for actions
convex/mail.ts          forwarding addresses (register, join), the sealed inbox, mail in
convex/oauth.ts         MCP OAuth (register, authorize, token)
convex/http.ts          HTTP actions: key routes, /v1/config, pairing, OAuth, /mcp, /guides/*, /discord/interactions, /internal/*
convex/push.ts          FCM (off without FIREBASE_CREDENTIALS_JSON)
convex/releases.ts      Google Play release watcher (`pollPlay` cron) & idempotent multi-channel fan-out (`announce`: Discord, GitHub draft publish, versionPolicy)
convex/sweeps.ts        periodic cleanup backstops for expired rows, run by crons.ts
convex/crons.ts         cron schedules (5 min, 10 min Play watcher, and 15 min sweeps)
convex/lib/community.ts pure page rules: limits, text cleaning, moves, public view, unpublished changes (no I/O)
convex/lib/discordCommunity.ts  every `/project` and `/community` message, form and `cp:*` button id
convex/lib/image.ts     tells PNG, JPEG or WebP from bytes, reads its size, average colour from a thumbhash
convex/lib/             pure rules (accountState.ts), clientConfig (config wire shape & validation), crypto, discordVerify/discordApi/discordControl/discordFeedback, mailSeal, vm1 (device_sig), engine/engineApi, httpKit (over @vmate/edge-kit), rateLimits, helpers
guides/                 help JSON and WebP images (bundled into convex/lib/guideFiles.ts by dev/gen-guides.ts)
test/kit.ts             convex-test setup, fake phones, a stub engine
dev/                    gen-guides.ts, guideFiles.ts, demo.ts (anonymiser), smoke.ts, discord-register.ts, setup-feedback-channel.ts
```

## Commands

```sh
bun install
bun run check        # tsc
bun run test         # vitest + convex-test
bunx convex deploy   # to CONVEX_SELF_HOSTED_URL in .env.local
bun run smoke        # against https://vmate.aster0.dev (SMOKE_URL to change)
bun run discord:register  # register /request, /invite, /control, /feedback, /project & /community slash commands with Discord
bun dev/setup-feedback-channel.ts  # find or create the private #feedback channel and save its id (after a deploy)
```

Community projects, first-time setup (each step needs the owner's OK, in order):
deploy the backend; `bun run discord:register` (replaces the whole command list);
run `/community channel` in a private channel (bot needs View Channel, Send
Messages, Embed Links, Read Message History); run `/community post` in the public
channel and open applications in the Admin Dashboard (closed at first); check
`/invite link` is set; arrange, preview and Publish in the Admin Dashboard once
the app version showing the page is out.

`mise run check-backend` runs the check and the tests (unit tests stub their
env in `test/kit.ts`). Shared Web-Standard HTTP/error/mailbox helpers live in
`packages/edge-kit` (`@vmate/edge-kit`). The deployment's env is listed in
`.env.example`. `.env.local` holds the deploy target and admin key and is
gitignored.

## Client config

Phones read `config:status` (no args, no auth, shared subscription) or
`GET /v1/config` before sign-in: the version policy, enabled kill-switches and
active notices (shape in `convex/lib/clientConfig.ts`, documented in
[`API.md`](API.md#client-config-get-v1config-configstatus)). Change it from the
private-channel Discord Control Panel (`/control panel`, then the buttons) or
with `bunx convex run`, e.g.

```sh
bunx convex run config:setKillSwitch '{"scope":"vtop_login","belowBuild":3002607}'
bunx convex run config:clearKillSwitch '{"scope":"vtop_login"}'
bunx convex run config:upsertNotice '{"noticeId":"login-outage","severity":"warning","title":"Login is slow","shortMessage":"VTOP changed its login page."}'
bunx convex run config:setVersionPolicy '{"minBuild":3002500,"latestBuild":3002607,"latestVersion":"3.2.6"}'
```

Every change re-renders the posted Control Panel.

## Logs

Log lines carry `[flow=… regno=…]` (`log` in `convex/lib/util.ts`). The regno
comes from the JWT or the linked account. Calls to the engine send the same
values as `x-vtop-flow` and `x-vtop-regno`. Never log tokens, cookies, OTPs or
keys.
