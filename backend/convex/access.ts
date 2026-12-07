// Invite-only feature flag and allowlist: live public check for the app, plus internal admin
// mutations for toggling `invite_only` and managing invited registration numbers.

import { v } from "convex/values";
import { internalMutation, query } from "./_generated/server";
import { DEMO_REGNO_ACCESS, INVITE_ONLY_FLAG, accessStatus } from "./lib/access";
import { accountByRegno, phoneRows, scheduleMcpEvict, unlinkPhone } from "./lib/accounts";
import { accountId, now } from "./lib/util";

/** Live access check: `{ inviteOnly, allowed, message }`. Takes no `flow` arg so identical
 * subscriptions share Convex's reactive cache. Calling with `{}` checks the flag without sending
 * a registration number. */
export const check = query({
  args: { regno: v.optional(v.string()) },
  handler: (ctx, { regno }) => accessStatus(ctx, regno),
});

/** Enables or disables the `invite_only` feature flag (with an optional custom message shown on
 * the invite gate screen). Callable via Convex dashboard or `bunx convex run`. */
export const setInviteOnly = internalMutation({
  args: { enabled: v.boolean(), message: v.optional(v.string()) },
  handler: async (ctx, { enabled, message }) => {
    const at = now();
    const cleaned = message?.trim();
    const existing = await ctx.db
      .query("featureFlags")
      .withIndex("by_key", (q) => q.eq("key", INVITE_ONLY_FLAG))
      .unique();
    // Preserve `enabledAt` while staying enabled so updating the message doesn't grandfather newer devices.
    const enabledAt = enabled ? (existing?.enabled ? (existing.enabledAt ?? existing.updatedAt) : at) : undefined;
    if (existing) {
      await ctx.db.patch(existing._id, {
        enabled,
        message: cleaned ? cleaned : undefined,
        enabledAt,
        updatedAt: at,
      });
    } else {
      await ctx.db.insert("featureFlags", {
        key: INVITE_ONLY_FLAG,
        enabled,
        ...(cleaned ? { message: cleaned } : {}),
        ...(enabledAt !== undefined ? { enabledAt } : {}),
        updatedAt: at,
      });
    }
    return { enabled, message: cleaned || null };
  },
});

/** Adds one or more registration numbers to `invites` (normalized upper-case, idempotent). */
export const allow = internalMutation({
  args: { regnos: v.array(v.string()), note: v.optional(v.string()) },
  handler: async (ctx, { regnos, note }) => {
    const at = now();
    const cleanedNote = note?.trim();
    const added: string[] = [];
    for (const raw of regnos) {
      const regno = accountId(raw);
      if (!regno) continue;
      const existing = await ctx.db
        .query("invites")
        .withIndex("by_regno", (q) => q.eq("regno", regno))
        .unique();
      if (existing) {
        if (cleanedNote !== undefined && existing.note !== cleanedNote) {
          await ctx.db.patch(existing._id, { note: cleanedNote || undefined });
        }
        continue;
      }
      await ctx.db.insert("invites", {
        regno,
        ...(cleanedNote ? { note: cleanedNote } : {}),
        createdAt: at,
      });
      added.push(regno);
    }
    return { added };
  },
});

/** Removes a registration number from `invites` and unlinks any active phones on its account so
 * revocation ends access immediately (including legacy devices). */
export const revoke = internalMutation({
  args: { regno: v.string() },
  handler: async (ctx, { regno }) => {
    const normalized = accountId(regno);
    if (!normalized) return { removed: false, unlinked: 0 };
    const existing = await ctx.db
      .query("invites")
      .withIndex("by_regno", (q) => q.eq("regno", normalized))
      .unique();
    if (existing) await ctx.db.delete(existing._id);
    const account = await accountByRegno(ctx, normalized);
    let unlinked = 0;
    if (account) {
      for (const phone of await phoneRows(ctx, account._id)) {
        await unlinkPhone(ctx, phone);
        unlinked += 1;
      }
      await scheduleMcpEvict(ctx, account._id, undefined, normalized);
    }
    return { removed: existing !== null, unlinked };
  },
});

/** One-off idempotent migration: copies every existing `accounts` row's registration number into
 * `invites` so current users remain invited even if they reinstall later. */
export const migrateAccountsToInvites = internalMutation({
  args: { note: v.optional(v.string()) },
  handler: async (ctx, { note }) => {
    const at = now();
    const cleanedNote = note?.trim() || "existing account";
    const accounts = await ctx.db.query("accounts").collect();
    let added = 0;
    let alreadyInvited = 0;
    for (const account of accounts) {
      const regno = accountId(account.regno);
      if (!regno || regno === DEMO_REGNO_ACCESS) continue;
      const existing = await ctx.db
        .query("invites")
        .withIndex("by_regno", (q) => q.eq("regno", regno))
        .unique();
      if (existing) {
        alreadyInvited += 1;
        continue;
      }
      await ctx.db.insert("invites", { regno, note: cleanedNote, createdAt: at });
      added += 1;
    }
    return { totalAccounts: accounts.length, added, alreadyInvited };
  },
});
