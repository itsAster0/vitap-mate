// Every rate limit, kept by the rate-limiter component.

import { HOUR, MINUTE, RateLimiter, SECOND } from "@convex-dev/rate-limiter";
import { components } from "../_generated/api";

export const rateLimits = new RateLimiter(components.rateLimiter, {
  /** Allow bursts during startup and rollback, then one report every five minutes per install. */
  anonymousPack: { kind: "token bucket", rate: 12, period: HOUR, capacity: 20 },
  /** Error batches have their own allowance so a crash loop cannot suppress rollback reports. */
  anonymousPackErrors: { kind: "token bucket", rate: 12, period: HOUR, capacity: 20 },
  /** Proofs an install starts (by device id): each holds a VTOP connection on the engine. One
   * every 5 s, 20 an hour. */
  proofGap: { kind: "token bucket", rate: 1, period: 5 * SECOND, capacity: 1 },
  proofHourly: { kind: "fixed window", rate: 20, period: HOUR },
  /** Proofs the verifier runs (counted when it takes a ticket).
   * Counted there rather than at `proveStart`: a ticket costs nothing until a proof uses it, so
   * fresh device keys asking for tickets can't use this up for everyone. */
  proofGlobal: { kind: "token bucket", rate: 60, period: MINUTE, capacity: 20 },
  /** Tickets from all installs together: only so a flood of fresh keys can't fill the table. */
  proofTickets: { kind: "token bucket", rate: 600, period: MINUTE, capacity: 200 },
  /** OAuth clients registered: per IP so one caller can't crowd out real apps, with a higher
   * global ceiling. */
  oauthRegisterIp: { kind: "token bucket", rate: 10, period: HOUR, capacity: 10 },
  oauthRegister: { kind: "token bucket", rate: 200, period: HOUR, capacity: 60 },
  /** OAuth `/authorize` page opens, per IP and globally. */
  oauthAuthorizeIp: { kind: "token bucket", rate: 30, period: HOUR, capacity: 15 },
  oauthAuthorize: { kind: "token bucket", rate: 300, period: HOUR, capacity: 100 },
  /** OAuth `/authorize/poll` (page polls every 2 s), per IP and globally. */
  oauthPollIp: { kind: "token bucket", rate: 60, period: MINUTE, capacity: 30 },
  oauthPoll: { kind: "token bucket", rate: 1200, period: MINUTE, capacity: 300 },
  /** OAuth `/token` exchanges, per IP and globally. */
  oauthTokenIp: { kind: "token bucket", rate: 30, period: MINUTE, capacity: 15 },
  oauthToken: { kind: "token bucket", rate: 300, period: MINUTE, capacity: 100 },
  /** Extension `/v1/pair` polling (polls every 2 s), per IP and globally. */
  pairIp: { kind: "token bucket", rate: 60, period: MINUTE, capacity: 30 },
  pairGlobal: { kind: "token bucket", rate: 1200, period: MINUTE, capacity: 300 },
  /** Session calls from an account's keys (extension, MCP), by account id. */
  sessionCall: { kind: "fixed window", rate: 60, period: MINUTE },
  /** Key JWTs for the extension's socket, by account: a client stuck reconnecting can't keep the
   * backend signing. */
  keyToken: { kind: "token bucket", rate: 30, period: MINUTE, capacity: 10 },
  /** Demo `auth:token` grants: per install and globally so fresh device keys can't fill `devices`. */
  tokenDemoDevice: { kind: "token bucket", rate: 10, period: HOUR, capacity: 5 },
  tokenDemoGlobal: { kind: "token bucket", rate: 120, period: MINUTE, capacity: 40 },
  /** `auth:token` JWT renewals, per install, so a looping client can't hammer JWT signing. */
  tokenRefresh: { kind: "token bucket", rate: 30, period: MINUTE, capacity: 15 },
  /** Proof ticket `auth:token` exchanges, per install. */
  tokenTicket: { kind: "token bucket", rate: 30, period: MINUTE, capacity: 15 },
  /** Student invite requests via Discord, per Discord user id. */
  discordRequestUser: { kind: "token bucket", rate: 5, period: HOUR, capacity: 5 },
  /** Community project applications and changes, by Discord user id, and from everyone so a raid
   * can't fill the table or the icon store. */
  communityApplyUser: { kind: "token bucket", rate: 5, period: HOUR, capacity: 5 },
  communityApply: { kind: "token bucket", rate: 60, period: HOUR, capacity: 60 },
  /** Community project upvote toggles, by account id. */
  communityUpvote: { kind: "token bucket", rate: 60, period: MINUTE, capacity: 20 },
  /** Community redirect click dedup per (hashed IP, project, target): at most 1 counted click/min. */
  communityClickDedup: { kind: "token bucket", rate: 1, period: MINUTE, capacity: 1 },
  /** Feedback threads a student opens and replies they send, by account. */
  feedbackCreate: { kind: "token bucket", rate: 5, period: HOUR, capacity: 5 },
  feedbackReply: { kind: "token bucket", rate: 30, period: HOUR, capacity: 15 },
  /** Admin dashboard Discord OAuth endpoints, per IP and globally. */
  adminAuthIp: { kind: "token bucket", rate: 30, period: HOUR, capacity: 15 },
  adminAuthGlobal: { kind: "token bucket", rate: 120, period: HOUR, capacity: 40 },
});
