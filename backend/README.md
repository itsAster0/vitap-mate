# backend

The v3 server state: one self-hosted Convex deployment (`vmate.aster0.dev`).
The HTTP contract is [`API.md`](API.md), and the Rust/server architecture is in
[`rust/ARCHITECTURE.md`](../rust/ARCHITECTURE.md).

## Layout

```
convex/schema.ts        every table; regno only on accounts, the rest link by accountId
convex/auth.config.ts   customJwt provider (PUBLIC_URL + JWT_PUBLIC_JWK)
convex/convex.config.ts Convex app config (@convex-dev/rate-limiter)
convex/auth.ts          Burn-After-Proving proof tickets (taken and judged by vtop-verifier over /internal/proof-*), auth:token (7-day JWT, renewed with the device signature; the rotating refresh chain stays for older apps), signOut
convex/access.ts        invite-only feature flag (`featureFlags`, incl. `discordUrl`) & allowlist (`invites`): live public `access:check`, internal admin `setInviteOnly`, `setDiscordUrl`, `allow`, `revoke`
convex/account.ts       account:view, account:signIns and the account's settings (cacheSession off by default), phones, sign-ins, delete
convex/app.ts           app:status, app:sessionClear, app:login and app:loginResult (live)
convex/logins.ts        server sign-ins as scheduled engine steps: the OTP mail resumes them
convex/proxy.ts         proxy:info, the Proxy route's Worker (PROXY_URL)
convex/pair.ts          pair:info and pairing a browser or AI app
convex/devices.ts       the install itself
convex/discord.ts       serverless Discord invite bot (`POST /discord/interactions`, `/request`, `/invite`, modal panel & Approve/Deny cards)
convex/sessions.ts      key holders' session requests, sessions:pending, sessions:answer, sessions:scrubRequest (30 s cookie scrub when storage off), sessions:evictMcpCache
convex/keys.ts          access keys for the extension and MCP: named when made, renamed, revoked (revoking evicts MCP RAM cache); setOutings and setSession (an AI app may take the live VTOP session; off by default)
convex/extension.ts     the extension's live queries (extension:key, request, pairing)
convex/guides.ts        public queries serving guides/*.json
convex/identity.ts      internal caller check for actions
convex/mail.ts          forwarding addresses (register, join), the sealed inbox, mail in
convex/oauth.ts         MCP OAuth (register, authorize, token)
convex/http.ts          HTTP actions: key routes, pairing, OAuth, /mcp, /guides/*, /discord/interactions, /internal/*
convex/push.ts          FCM (off without FIREBASE_CREDENTIALS_JSON)
convex/sweeps.ts        periodic cleanup backstops for expired rows, run by crons.ts
convex/crons.ts         cron schedules (5 min and 15 min sweeps)
convex/lib/             pure rules (accountState.ts), crypto, discordVerify/discordApi, mailSeal, vm1 (device_sig), engine/engineApi, httpKit (over @vmate/edge-kit), rateLimits, helpers
guides/                 help JSON and WebP images (bundled into convex/lib/guideFiles.ts by dev/gen-guides.ts)
test/kit.ts             convex-test setup, fake phones, a stub engine
dev/                    gen-guides.ts, guideFiles.ts, demo.ts (anonymiser), smoke.ts, discord-register.ts
```

## Commands

```sh
bun install
bun run check        # tsc
bun run test         # vitest + convex-test
bunx convex deploy   # to CONVEX_SELF_HOSTED_URL in .env.local
bun run smoke        # against https://vmate.aster0.dev (SMOKE_URL to change)
bun run discord:register  # register /request & /invite slash commands with Discord
```

`mise run check-backend` runs the check and the tests (unit tests stub their
env in `test/kit.ts`). Shared Web-Standard HTTP/error/mailbox helpers live in
`packages/edge-kit` (`@vmate/edge-kit`). The deployment's env is listed in
`.env.example`. `.env.local` holds the deploy target and admin key and is
gitignored.

## Logs

Log lines carry `[flow=… regno=…]` (`log` in `convex/lib/util.ts`). The regno
comes from the JWT or the linked account. Calls to the engine send the same
values as `x-vtop-flow` and `x-vtop-regno`. Never log tokens, cookies, OTPs or
keys.
