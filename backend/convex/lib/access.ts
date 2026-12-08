// Invite-only feature flag and allowlist checks shared by public live queries (`access.ts`),
// token issuance (`auth.ts`), authenticated callers (`lib/identity.ts`), and the Discord bot.

import type { MutationCtx, QueryCtx } from "../_generated/server";
import { accountByRegno, phoneRows, scheduleMcpEvict, unlinkPhone } from "./accounts";
import { badRequest } from "./errors";
import { accountId, now } from "./util";

export const INVITE_ONLY_FLAG = "invite_only";
export const DEMO_REGNO_ACCESS = "DEMO2026";
export const NOT_INVITED_MESSAGE = "Vitap Mate is currently invite-only. Your registration number isn't on the invite list yet.";

export type AccessStatus = {
  inviteOnly: boolean;
  allowed: boolean;
  message: string | null;
  discordUrl: string | null;
};

export type InviteOnlyFlag = {
  enabled: boolean;
  message: string | null;
  discordUrl: string | null;
  /** Unix seconds when `invite_only` was turned on (fallback to `updatedAt` for dashboard-edited rows). */
  enabledAt: number | null;
};

/** Validates and normalizes an optional Discord invite link (`https://discord.gg/...`,
 * `https://discord.com/invite/...`, or `https://discordapp.com/invite/...`). Empty returns null;
 * any non-https or non-Discord invite link throws `bad_request`. */
export function cleanDiscordUrl(raw?: string): string | null {
  if (raw === undefined) return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return badRequest("Discord link must be a valid https://discord.gg/... or https://discord.com/invite/... URL.");
  }
  const host = parsed.hostname.toLowerCase();
  const path = parsed.pathname;
  const validHostAndPath =
    (host === "discord.gg" && /^\/[A-Za-z0-9_-]+\/?$/.test(path)) ||
    ((host === "discord.com" || host === "discordapp.com") && /^\/invite\/[A-Za-z0-9_-]+\/?$/.test(path));
  if (parsed.protocol !== "https:" || parsed.username || parsed.password || parsed.port || parsed.hash || !validHostAndPath) {
    return badRequest("Discord link must be an https://discord.gg/... or https://discord.com/invite/... invite URL.");
  }
  return `${parsed.origin}${path.replace(/\/+$/, "")}${parsed.search}`;
}

/** Reads the `invite_only` feature flag row; absent means invite-only is off. */
export async function inviteOnlyFlag(ctx: QueryCtx): Promise<InviteOnlyFlag> {
  const row = await ctx.db
    .query("featureFlags")
    .withIndex("by_key", (q) => q.eq("key", INVITE_ONLY_FLAG))
    .unique();
  const discordUrl = row?.discordUrl?.trim() || null;
  if (!row || !row.enabled) return { enabled: false, message: null, discordUrl, enabledAt: null };
  const trimmed = row.message?.trim();
  return { enabled: true, message: trimmed ? trimmed : null, discordUrl, enabledAt: row.enabledAt ?? row.updatedAt };
}

/** Evaluates invite-only access for `regno` (or flag-only when omitted). Demo always passes.
 * Always includes `discordUrl` when configured so every client can cache and show the live server
 * link on both the invite gate and About screens. */
export async function accessStatus(ctx: QueryCtx, regno?: string): Promise<AccessStatus> {
  const flag = await inviteOnlyFlag(ctx);
  if (!flag.enabled) return { inviteOnly: false, allowed: true, message: null, discordUrl: flag.discordUrl };
  if (regno === undefined) return { inviteOnly: true, allowed: false, message: flag.message, discordUrl: flag.discordUrl };
  const normalized = accountId(regno);
  if (!normalized) return { inviteOnly: true, allowed: false, message: flag.message, discordUrl: flag.discordUrl };
  if (normalized === DEMO_REGNO_ACCESS) return { inviteOnly: true, allowed: true, message: null, discordUrl: flag.discordUrl };
  const invited = await ctx.db
    .query("invites")
    .withIndex("by_regno", (q) => q.eq("regno", normalized))
    .unique();
  return invited
    ? { inviteOnly: true, allowed: true, message: null, discordUrl: flag.discordUrl }
    : { inviteOnly: true, allowed: false, message: flag.message, discordUrl: flag.discordUrl };
}

/** Whether `regno` may use the server right now. When `linkedAt` is passed (for an already-linked
 * device on `renew` / authenticated calls), devices linked strictly before `invite_only` was
 * enabled remain allowed until unlinked or explicitly revoked. */
export async function isAccessAllowed(ctx: QueryCtx, regno: string, linkedAt?: number): Promise<boolean> {
  const flag = await inviteOnlyFlag(ctx);
  if (!flag.enabled) return true;
  const normalized = accountId(regno);
  if (!normalized) return false;
  if (normalized === DEMO_REGNO_ACCESS) return true;
  if (linkedAt !== undefined && flag.enabledAt !== null && linkedAt < flag.enabledAt) return true;
  const invited = await ctx.db
    .query("invites")
    .withIndex("by_regno", (q) => q.eq("regno", normalized))
    .unique();
  return invited !== null;
}

export type AutoDecidedRequest = {
  requestId: string;
  guildId: string;
  regno: string;
  discordUserId: string;
  discordUsername: string;
  note: string | null;
  requestChannelId: string;
  reviewChannelId: string;
  reviewMessageId: string | null;
  status: "approved" | "denied";
  decidedBy: string | null;
};

/** Shared invite-grant logic used by `access:allow`, `discord:adminAllow`, and `discord:decideRequest`:
 * inserts normalized regnos into `invites` (idempotently) and resolves any pending Discord
 * invite requests for those regnos. */
export async function allowRegnos(
  ctx: MutationCtx,
  regnos: string[],
  opts?: {
    note?: string;
    decidedBy?: string;
    preserveExistingNote?: boolean;
    /** Status applied to other pending requests for the same regno (default: `"approved"`). */
    pendingStatus?: "approved" | "denied";
  },
): Promise<{ added: string[]; alreadyInvited: string[]; approvedRequests: number; resolvedRequests: AutoDecidedRequest[] }> {
  const at = now();
  const cleanedNote = opts?.note !== undefined ? opts.note.trim() : undefined;
  const pendingStatus = opts?.pendingStatus ?? "approved";
  const added: string[] = [];
  const alreadyInvited: string[] = [];
  const resolvedRequests: AutoDecidedRequest[] = [];
  const seen = new Set<string>();
  let approvedRequests = 0;

  for (const raw of regnos) {
    const regno = accountId(raw);
    if (!regno || seen.has(regno)) continue;
    seen.add(regno);
    const existing = await ctx.db
      .query("invites")
      .withIndex("by_regno", (q) => q.eq("regno", regno))
      .unique();
    if (existing) {
      if (!opts?.preserveExistingNote && cleanedNote !== undefined && existing.note !== cleanedNote) {
        await ctx.db.patch(existing._id, { note: cleanedNote || undefined });
      }
      alreadyInvited.push(regno);
    } else {
      await ctx.db.insert("invites", {
        regno,
        ...(cleanedNote ? { note: cleanedNote } : {}),
        createdAt: at,
      });
      added.push(regno);
    }
    const pending = await ctx.db
      .query("inviteRequests")
      .withIndex("by_regno_status", (q) => q.eq("regno", regno).eq("status", "pending"))
      .collect();
    for (const req of pending) {
      await ctx.db.patch(req._id, {
        status: pendingStatus,
        ...(opts?.decidedBy ? { decidedBy: opts.decidedBy } : {}),
        decidedAt: at,
      });
      if (pendingStatus === "approved") approvedRequests += 1;
      resolvedRequests.push({
        requestId: String(req._id),
        guildId: req.guildId,
        regno: req.regno,
        discordUserId: req.discordUserId,
        discordUsername: req.discordUsername,
        note: req.note ?? null,
        requestChannelId: req.requestChannelId,
        reviewChannelId: req.reviewChannelId,
        reviewMessageId: req.reviewMessageId ?? null,
        status: pendingStatus,
        decidedBy: opts?.decidedBy ?? null,
      });
    }
  }
  return { added, alreadyInvited, approvedRequests, resolvedRequests };
}

/** Shared revoke logic used by `access:revoke` and `discord:adminRevoke`: removes the invite row,
 * denies any pending Discord invite requests for `regno`, unlinks active phones immediately, and
 * schedules MCP cache eviction. */
export async function revokeRegno(
  ctx: MutationCtx,
  regno: string,
  opts?: { decidedBy?: string },
): Promise<{
  regno: string;
  removed: boolean;
  unlinked: number;
  deniedRequests: AutoDecidedRequest[];
  revokedDiscordUsers: Array<{ guildId: string; discordUserId: string }>;
}> {
  const normalized = accountId(regno);
  if (!normalized) return { regno: "", removed: false, unlinked: 0, deniedRequests: [], revokedDiscordUsers: [] };
  const at = now();
  const existing = await ctx.db
    .query("invites")
    .withIndex("by_regno", (q) => q.eq("regno", normalized))
    .unique();
  if (existing) await ctx.db.delete(existing._id);
  const pending = await ctx.db
    .query("inviteRequests")
    .withIndex("by_regno_status", (q) => q.eq("regno", normalized).eq("status", "pending"))
    .collect();
  const deniedRequests: AutoDecidedRequest[] = [];
  for (const req of pending) {
    await ctx.db.patch(req._id, {
      status: "denied",
      ...(opts?.decidedBy ? { decidedBy: opts.decidedBy } : {}),
      decidedAt: at,
    });
    deniedRequests.push({
      requestId: String(req._id),
      guildId: req.guildId,
      regno: req.regno,
      discordUserId: req.discordUserId,
      discordUsername: req.discordUsername,
      note: req.note ?? null,
      requestChannelId: req.requestChannelId,
      reviewChannelId: req.reviewChannelId,
      reviewMessageId: req.reviewMessageId ?? null,
      status: "denied",
      decidedBy: opts?.decidedBy ?? null,
    });
  }
  const approved = await ctx.db
    .query("inviteRequests")
    .withIndex("by_regno_status", (q) => q.eq("regno", normalized).eq("status", "approved"))
    .collect();
  const seenUsers = new Set<string>();
  const revokedDiscordUsers: Array<{ guildId: string; discordUserId: string }> = [];
  for (const req of approved) {
    const key = `${req.guildId}:${req.discordUserId}`;
    if (seenUsers.has(key)) continue;
    seenUsers.add(key);
    revokedDiscordUsers.push({ guildId: req.guildId, discordUserId: req.discordUserId });
  }
  const account = await accountByRegno(ctx, normalized);
  let unlinked = 0;
  if (account) {
    for (const phone of await phoneRows(ctx, account._id)) {
      await unlinkPhone(ctx, phone);
      unlinked += 1;
    }
    await scheduleMcpEvict(ctx, account._id, undefined, normalized);
  }
  return { regno: normalized, removed: existing !== null, unlinked, deniedRequests, revokedDiscordUsers };
}
