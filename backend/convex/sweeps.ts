// Rows past their time, swept by crons.ts. Each sweep reads only rows that are due, through an
// index, and at most `BATCH` a run; the next run takes the rest.

import { internal } from "./_generated/api";
import { internalMutation } from "./_generated/server";
import { revokeDevice, saveRecord } from "./lib/accounts";
import { REQUEST_KEEP_SECS, SESSION_CACHE_SECS } from "./lib/accountState";
import { refreshClickRanks, sweepApplications, sweepDailyClicks } from "./community";
import { recordOf } from "./lib/identity";
import { sweepLogins } from "./logins";
import { CONFIRMATION_TTL_SECS } from "./lib/mailboxes";
import { OAUTH_CLIENT_STALE_SECS } from "./oauth";
import { now } from "./lib/util";

const BATCH = 500;
const INVITE_REQUEST_KEEP_SECS = 30 * 24 * 3600;
const AUDIT_LOG_KEEP_SECS = 180 * 24 * 3600;

/** Every 5 minutes: expired tickets, pairings, OAuth requests and codes, server sign-ins whose OTP
 * mail never came, and finished session requests (kept 10 minutes for late polls and answers). */
export const fiveMinutes = internalMutation({
  args: {},
  handler: async (ctx) => {
    const at = now();
    for (const table of ["proofTickets", "pairings", "oauthRequests", "oauthCodes", "feedbackLogs", "adminAuthCodes", "packRollbacks", "packErrors"] as const) {
      const rows = await ctx.db
        .query(table)
        .withIndex("by_expiresAt", (q) => q.lte("expiresAt", at))
        .take(BATCH);
      for (const row of rows) await ctx.db.delete(row._id);
    }
    // Missing expiry sorts before numbers and belongs to linked installs.
    const expiredInstalls = await ctx.db.query("packInstalls")
      .withIndex("by_expiresAt", (q) => q.gte("expiresAt", 0).lte("expiresAt", at))
      .take(BATCH);
    for (const row of expiredInstalls) if (!row.accountId) await ctx.db.delete(row._id);
    await sweepLogins(ctx, at, BATCH);
    const requests = await ctx.db
      .query("sessionRequests")
      .withIndex("by_createdAt", (q) => q.lte("createdAt", at - REQUEST_KEEP_SECS))
      .take(BATCH);
    for (const row of requests) await ctx.db.delete(row._id);
  },
});

/** Every 15 minutes: sealed mail past its use (an OTP box after 5 minutes, a confirmation after
 * a day), cached sessions past their week, saved credentials past the student's chosen lifetime,
 * decided Community applications after 30 days; unused Community icons go in a run of their own. */
export const quarter = internalMutation({
  args: {},
  handler: async (ctx) => {
    const at = now();
    const expired = await ctx.db
      .query("otpInbox")
      .withIndex("by_expiresAt", (q) => q.lte("expiresAt", at))
      .take(BATCH);
    for (const row of expired) await ctx.db.delete(row._id);
    const confirmations = await ctx.db
      .query("mailboxes")
      .withIndex("by_confirmationAt", (q) => q.gte("confirmationAt", 0).lte("confirmationAt", at - CONFIRMATION_TTL_SECS))
      .take(BATCH);
    for (const mailbox of confirmations) await ctx.db.patch(mailbox._id, { confirmation: null, confirmationAt: null });
    const due = await ctx.db
      .query("accounts")
      .withIndex("by_sweepAt", (q) => q.gte("sweepAt", 0).lte("sweepAt", at))
      .take(BATCH);
    for (const account of due) {
      const doc = await recordOf(ctx, account);
      if (doc.sealedSession !== null && (!doc.settings.cacheSession || at >= (doc.sessionSavedAt ?? 0) + SESSION_CACHE_SECS)) {
        doc.clearSession();
      }
      const ttl = doc.settings.vaultTtlSecs;
      if (doc.sealedVault !== null && ttl !== null && doc.vaultSavedAt !== null && at >= doc.vaultSavedAt + ttl) {
        doc.clearVault();
      }
      // Saving sets the next `sweepAt` (or unsets it), so the row leaves this range either way.
      await saveRecord(ctx, account._id, doc);
    }
    // Inactive demo devices past `demoExpiresAt`: bounded by index so linked devices are never touched.
    const staleDemoDevices = await ctx.db
      .query("devices")
      .withIndex("by_demoExpiresAt", (q) => q.gte("demoExpiresAt", 0).lte("demoExpiresAt", at))
      .take(BATCH);
    for (const device of staleDemoDevices) {
      if (device.accountId !== undefined) {
        await ctx.db.patch(device._id, { demoExpiresAt: undefined });
        continue;
      }
      await revokeDevice(ctx, device.deviceId);
      await ctx.db.delete(device._id);
    }
    // Unused OAuth clients past 90 days: bounded by `by_usedAt`.
    const staleClients = await ctx.db
      .query("oauthClients")
      .withIndex("by_usedAt", (q) => q.lte("usedAt", at - OAUTH_CLIENT_STALE_SECS))
      .take(BATCH);
    for (const row of staleClients) await ctx.db.delete(row._id);
    // Decided Discord invite requests past 30 days: bounded by `by_status_createdAt`.
    for (const status of ["approved", "denied"] as const) {
      const staleRequests = await ctx.db
        .query("inviteRequests")
        .withIndex("by_status_createdAt", (q) => q.eq("status", status).lte("createdAt", at - INVITE_REQUEST_KEEP_SECS))
        .take(BATCH);
      for (const row of staleRequests) await ctx.db.delete(row._id);
    }
    await sweepApplications(ctx, at, BATCH);
    await sweepDailyClicks(ctx, at, BATCH);
    await refreshClickRanks(ctx, at);
    const staleAudit = await ctx.db
      .query("adminAuditLog")
      .withIndex("by_at", (q) => q.lte("at", at - AUDIT_LOG_KEEP_SECS))
      .take(BATCH);
    for (const row of staleAudit) await ctx.db.delete(row._id);
    // Its own transaction: icon rows are large, and a failure there must not undo the sweeps above.
    await ctx.scheduler.runAfter(0, internal.community.sweepIcons, {});
  },
});
