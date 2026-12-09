// Invite-only feature flag and allowlist: live public check for the app, plus internal admin
// mutations for toggling `invite_only`, updating the Discord invite link, and managing invited
// registration numbers.

import { v } from "convex/values";
import { internal } from "./_generated/api";
import { type MutationCtx, internalMutation, internalQuery, query } from "./_generated/server";
import { badRequest } from "./lib/errors";
import {
  type AccessFlagsSnapshot,
  DEMO_REGNO_ACCESS,
  INVITE_ONLY_FLAG,
  SERVER_INVITE_ONLY_FLAG,
  accessStatus,
  allowRegnos,
  cleanDiscordUrl,
  readAccessFlagsSnapshot,
  revokeRegno,
} from "./lib/access";
import { accountId, now } from "./lib/util";

/** Best effort: re-renders posted Discord Control Panels when one exists. */
async function refreshPanels(ctx: MutationCtx): Promise<void> {
  const rows = await ctx.db.query("discordConfig").collect();
  if (rows.some((row) => row.controlChannelId && row.controlMessageId)) {
    await ctx.scheduler.runAfter(0, internal.discord.refreshControlPanels, {});
  }
}

/** Live access check: `{ inviteOnly, allowed, message, discordUrl, flags }`. Takes no `flow` arg so
 * identical subscriptions share Convex's reactive cache. Calling with `{}` checks the flags
 * without sending a registration number. */
export const check = query({
  args: { regno: v.optional(v.string()) },
  handler: (ctx, { regno }) => accessStatus(ctx, regno),
});

/** Raw invite/access flag states for the Discord Control Panel. */
export const flagsSnapshot = internalQuery({
  args: {},
  handler: (ctx): Promise<AccessFlagsSnapshot> => readAccessFlagsSnapshot(ctx),
});

/** Enables or disables the `invite_only` feature flag (with an optional custom message and
 * Discord invite link shown on the invite gate screen). Omitting `message` or `discordUrl`
 * preserves the existing value; passing `""` clears it. Callable via Convex dashboard, Discord
 * `/invite mode`, or `bunx convex run`. */
export const setInviteOnly = internalMutation({
  args: {
    enabled: v.boolean(),
    message: v.optional(v.string()),
    discordUrl: v.optional(v.string()),
  },
  handler: async (ctx, { enabled, message, discordUrl }) => {
    const at = now();
    const existing = await ctx.db
      .query("featureFlags")
      .withIndex("by_key", (q) => q.eq("key", INVITE_ONLY_FLAG))
      .unique();
    const nextMessage = message !== undefined ? (message.trim() || null) : (existing?.message?.trim() || null);
    const nextDiscordUrl = discordUrl !== undefined ? cleanDiscordUrl(discordUrl) : (existing?.discordUrl?.trim() || null);
    // Preserve `enabledAt` while staying enabled so updating the message doesn't grandfather newer devices.
    const enabledAt = enabled ? (existing?.enabled ? (existing.enabledAt ?? existing.updatedAt) : at) : undefined;
    if (existing) {
      await ctx.db.patch(existing._id, {
        enabled,
        message: nextMessage ?? undefined,
        discordUrl: nextDiscordUrl ?? undefined,
        enabledAt,
        updatedAt: at,
      });
    } else {
      await ctx.db.insert("featureFlags", {
        key: INVITE_ONLY_FLAG,
        enabled,
        ...(nextMessage ? { message: nextMessage } : {}),
        ...(nextDiscordUrl ? { discordUrl: nextDiscordUrl } : {}),
        ...(enabledAt !== undefined ? { enabledAt } : {}),
        updatedAt: at,
      });
    }
    await refreshPanels(ctx);
    return { enabled, message: nextMessage, discordUrl: nextDiscordUrl };
  },
});

/** Updates or clears the Discord invite link on the `invite_only` flag without changing
 * `enabled`, `enabledAt`, or `message` (inserts a disabled row if none exists yet so the link
 * can be pre-configured before turning invite-only on). */
export const setDiscordUrl = internalMutation({
  args: { url: v.optional(v.string()) },
  handler: async (ctx, { url }) => {
    const at = now();
    const cleanedUrl = cleanDiscordUrl(url);
    const existing = await ctx.db
      .query("featureFlags")
      .withIndex("by_key", (q) => q.eq("key", INVITE_ONLY_FLAG))
      .unique();
    if (existing) {
      // Pin `enabledAt` when already enabled so bumping `updatedAt` never shifts the grandfathering
      // cutoff on dashboard-edited rows that omitted `enabledAt`.
      const enabledAt = existing.enabled ? (existing.enabledAt ?? existing.updatedAt) : existing.enabledAt;
      await ctx.db.patch(existing._id, {
        discordUrl: cleanedUrl ?? undefined,
        ...(enabledAt !== undefined ? { enabledAt } : {}),
        updatedAt: at,
      });
    } else {
      await ctx.db.insert("featureFlags", {
        key: INVITE_ONLY_FLAG,
        enabled: false,
        ...(cleanedUrl ? { discordUrl: cleanedUrl } : {}),
        updatedAt: at,
      });
    }
    return { discordUrl: cleanedUrl };
  },
});

/** Sets any runtime feature flag row in `featureFlags` (e.g. `server_features`). Preserves extra
 * fields when patching an existing row. Callable via Convex dashboard or `bunx convex run`. */
export const setFlag = internalMutation({
  args: {
    key: v.string(),
    enabled: v.boolean(),
  },
  handler: async (ctx, { key, enabled }) => {
    const cleanedKey = key.trim();
    if (!cleanedKey) return badRequest("Feature flag key must not be empty.");
    const at = now();
    const existing = await ctx.db
      .query("featureFlags")
      .withIndex("by_key", (q) => q.eq("key", cleanedKey))
      .unique();
    const tracksEnabledAt = cleanedKey === INVITE_ONLY_FLAG || cleanedKey === SERVER_INVITE_ONLY_FLAG;
    if (existing) {
      const enabledAt = tracksEnabledAt
        ? enabled
          ? existing.enabled
            ? (existing.enabledAt ?? existing.updatedAt)
            : at
          : undefined
        : existing.enabledAt;
      await ctx.db.patch(existing._id, {
        enabled,
        enabledAt,
        updatedAt: at,
      });
    } else {
      await ctx.db.insert("featureFlags", {
        key: cleanedKey,
        enabled,
        ...(tracksEnabledAt && enabled ? { enabledAt: at } : {}),
        updatedAt: at,
      });
    }
    await refreshPanels(ctx);
    return { key: cleanedKey, enabled };
  },
});

/** Adds one or more registration numbers to `invites` (normalized upper-case, idempotent) and
 * auto-approves any matching pending Discord invite requests. */
export const allow = internalMutation({
  args: {
    regnos: v.array(v.string()),
    note: v.optional(v.string()),
    decidedBy: v.optional(v.string()),
  },
  handler: async (ctx, { regnos, note, decidedBy }) => {
    const { added } = await allowRegnos(ctx, regnos, { note, decidedBy });
    return { added };
  },
});

/** Removes a registration number from `invites` and unlinks any active phones on its account so
 * revocation ends access immediately (including legacy devices). */
export const revoke = internalMutation({
  args: { regno: v.string() },
  handler: async (ctx, { regno }) => {
    const { removed, unlinked } = await revokeRegno(ctx, regno);
    return { removed, unlinked };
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
