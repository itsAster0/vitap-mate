// Invite-only feature flag and allowlist checks shared by public live queries (`access.ts`),
// token issuance (`auth.ts`), authenticated callers (`lib/identity.ts`), and the Discord bot.

import type { MutationCtx, QueryCtx } from "../_generated/server";
import { accountByRegno, phoneRows, scheduleMcpEvict, unlinkPhone } from "./accounts";
import { badRequest } from "./errors";
import { accountId, now } from "./util";

export const INVITE_ONLY_FLAG = "invite_only";
export const SERVER_INVITE_ONLY_FLAG = "server_invite_only";
export const SERVER_FEATURES_FLAG = "server_features";
export const DEMO_REGNO_ACCESS = "DEMO2026";
export const NOT_INVITED_MESSAGE = "Vitap Mate is currently invite-only. Your registration number isn't on the invite list yet.";

export type AccessFlagsSnapshot = {
  inviteOnly: boolean;
  serverInviteOnly: boolean;
  serverFeatures: boolean;
};

export type AccessStatus = {
  inviteOnly: boolean;
  allowed: boolean;
  message: string | null;
  discordUrl: string | null;
  serverInviteOnly: boolean;
  serverAllowed: boolean;
  serverMessage: string | null;
  flags: Record<string, boolean>;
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

/** Reads every row in `featureFlags` as a `{ [key]: enabled }` map plus the global `invite_only`
 * and per-feature `server_invite_only` gate state. */
async function readFeatureFlags(ctx: QueryCtx): Promise<{
  globalGate: InviteOnlyFlag;
  serverGate: InviteOnlyFlag;
  flags: Record<string, boolean>;
}> {
  const rows = await ctx.db.query("featureFlags").collect();
  const flags: Record<string, boolean> = {};
  let inviteRow: (typeof rows)[number] | null = null;
  let serverInviteRow: (typeof rows)[number] | null = null;
  for (const row of rows) {
    flags[row.key] = row.enabled;
    if (row.key === INVITE_ONLY_FLAG) inviteRow = row;
    if (row.key === SERVER_INVITE_ONLY_FLAG) serverInviteRow = row;
  }
  const discordUrl = serverInviteRow?.discordUrl?.trim() || inviteRow?.discordUrl?.trim() || null;
  const globalGate: InviteOnlyFlag =
    !inviteRow || !inviteRow.enabled
      ? { enabled: false, message: null, discordUrl, enabledAt: null }
      : {
          enabled: true,
          message: inviteRow.message?.trim() || null,
          discordUrl,
          enabledAt: inviteRow.enabledAt ?? inviteRow.updatedAt,
        };
  const serverGateEnabled = globalGate.enabled || Boolean(serverInviteRow?.enabled);
  const serverEnabledAt = (() => {
    const times: number[] = [];
    if (globalGate.enabled && globalGate.enabledAt !== null) times.push(globalGate.enabledAt);
    if (serverInviteRow?.enabled) times.push(serverInviteRow.enabledAt ?? serverInviteRow.updatedAt);
    return times.length > 0 ? Math.min(...times) : null;
  })();
  const serverGate: InviteOnlyFlag = !serverGateEnabled
    ? { enabled: false, message: null, discordUrl, enabledAt: null }
    : {
        enabled: true,
        message: serverInviteRow?.message?.trim() || inviteRow?.message?.trim() || null,
        discordUrl,
        enabledAt: serverEnabledAt,
      };
  return { globalGate, serverGate, flags };
}

/** Reads the raw runtime access/invite flags for the Discord Control Panel.
 * `server_features` defaults to `true` when absent, matching `FeatureFlags::resolve` in Rust. */
export async function readAccessFlagsSnapshot(ctx: QueryCtx): Promise<AccessFlagsSnapshot> {
  const { flags } = await readFeatureFlags(ctx);
  return {
    inviteOnly: Boolean(flags[INVITE_ONLY_FLAG]),
    serverInviteOnly: Boolean(flags[SERVER_INVITE_ONLY_FLAG]),
    serverFeatures: flags[SERVER_FEATURES_FLAG] ?? true,
  };
}

/** Evaluates global (`invite_only`) and server-feature (`invite_only || server_invite_only`)
 * access for `regno` against the shared `invites` table and returns all runtime feature flags.
 * Turning `invite_only` off opens the app for everyone while `server_invite_only` can keep
 * server-side features invite-only. Always includes `discordUrl` when configured. */
export async function accessStatus(ctx: QueryCtx, regno?: string): Promise<AccessStatus> {
  const { globalGate, serverGate, flags } = await readFeatureFlags(ctx);
  if (!globalGate.enabled && !serverGate.enabled) {
    return {
      inviteOnly: false,
      allowed: true,
      message: null,
      discordUrl: globalGate.discordUrl,
      serverInviteOnly: false,
      serverAllowed: true,
      serverMessage: null,
      flags,
    };
  }
  let isInvited = false;
  if (regno !== undefined) {
    const normalized = accountId(regno);
    if (normalized === DEMO_REGNO_ACCESS) {
      isInvited = true;
    } else if (normalized) {
      const invited = await ctx.db
        .query("invites")
        .withIndex("by_regno", (q) => q.eq("regno", normalized))
        .unique();
      isInvited = invited !== null;
    }
  }
  const allowed = !globalGate.enabled || isInvited;
  const serverAllowed = !serverGate.enabled || isInvited;
  return {
    inviteOnly: globalGate.enabled,
    allowed,
    message: allowed ? null : globalGate.message,
    discordUrl: globalGate.discordUrl,
    serverInviteOnly: serverGate.enabled,
    serverAllowed,
    serverMessage: serverAllowed ? null : serverGate.message,
    flags,
  };
}

/** Whether `regno` may use the server right now (enforcing either `invite_only` or
 * `server_invite_only` against the shared `invites` table). When `linkedAt` is passed (for an
 * already-linked device on `renew` / authenticated calls), devices linked strictly before the gate
 * was enabled remain allowed until unlinked or explicitly revoked. */
export async function isAccessAllowed(ctx: QueryCtx, regno: string, linkedAt?: number): Promise<boolean> {
  const { serverGate } = await readFeatureFlags(ctx);
  if (!serverGate.enabled) return true;
  const normalized = accountId(regno);
  if (!normalized) return false;
  if (normalized === DEMO_REGNO_ACCESS) return true;
  if (linkedAt !== undefined && serverGate.enabledAt !== null && linkedAt < serverGate.enabledAt) return true;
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
