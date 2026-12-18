// Admin Web Dashboard API: live Convex queries and action wrappers behind `requireAdmin`.
//
// Every public function here requires an ES256 admin JWT (`kind: "admin"`, `sub === DISCORD_ADMIN_USER_ID`)
// minted through Discord OAuth (`/admin/auth/login` -> `/admin/auth/callback` -> `/admin/auth/exchange`).
// Actions delegate to the same internal mutations/actions used by the Discord bot so Discord panels,
// review cards, student DMs, and push notifications remain in sync.

import { v } from "convex/values";
import forwardingJson from "../guides/forwarding.json";
import updatesJson from "../guides/updates.json";
import { internal } from "./_generated/api";
import type { Doc, Id } from "./_generated/dataModel";
import { type ActionCtx, type MutationCtx, type QueryCtx, action, internalAction, internalMutation, internalQuery, query } from "./_generated/server";
import { type BackfillRolesResult, change as communityChange, loadPages, voteCounts } from "./community";
import { INVITE_ONLY_FLAG, readAccessFlagsSnapshot } from "./lib/access";
import { accountPacks } from "./lib/accountState";
import { accountByRegno, keyOf, unlinkPhone } from "./lib/accounts";
import { ADMIN_CODE_TTL_SECS, requireAdmin } from "./lib/adminAuth";
import { fromBase64 } from "./lib/base64";
import {
  KNOWN_GLOBAL_SCOPES, KNOWN_PAGE_SCOPES, LIMITS, PACK_CHANNELS, type PackChannel, type ScriptPackConfig,
  activeHistory, cleanPackHash, cleanScriptPack, cleanText, packInteger, packsOf, readAdminNotices, readPublicClientConfig, versionPolicyRow,
} from "./lib/clientConfig";
import { istDay, unpublished } from "./lib/community";
import { sha256Hex } from "./lib/crypto";
import { postChannelMessage } from "./lib/discordApi";
import { addPost } from "./lib/discordCommunity";
import { resolveAutoAccept } from "./lib/discordControl";
import { isDiscordSnowflake, panelMessage } from "./lib/discordVerify";
import { badRequest } from "./lib/errors";
import { fetchCiStatus, triggerReleaseWorkflow } from "./lib/githubApi";
import { deviceFcmToken } from "./lib/identity";
import { MAX_ICON_BYTES, iconProblem, readPicture } from "./lib/image";
import { fetchAllPlayTracks, haltOrResumePlayRollout, promotePlayRelease } from "./lib/playApi";
import { devManifest, signManifest } from "./lib/packSign";
import { presignPackUpload } from "./lib/s3Presign";
import { accountId, now, parseObject } from "./lib/util";
import { proxyOrigin } from "./proxy";
import { buildNotificationPush, sendFcm } from "./push";
import { communityKind, feedbackStatus, packChannel, packErrorPhase, scopeMode, scriptPack } from "./schema";

const nullableNumber = v.optional(v.union(v.number(), v.null()));
const nullableString = v.optional(v.union(v.string(), v.null()));
const severity = v.union(v.literal("info"), v.literal("warning"), v.literal("danger"));
const channel = v.union(v.literal("play"), v.literal("sideload"), v.literal("debug"));
const accountFilter = v.union(
  v.literal("all"),
  v.literal("vault"),
  v.literal("mailbox"),
  v.literal("keys"),
  v.literal("rejected"),
  v.literal("active7d"),
);

const FEEDBACK_STATUSES = ["open", "replied", "planned", "resolved"] as const;
const MAX_ADMIN_INVITES = 5000;
const DEFAULT_ADMIN_INVITES = 80;
const MAX_ADMIN_FEEDBACK = 100;
const MAX_ADMIN_RELEASES = 30;
const MAX_ADMIN_ACCOUNTS = 5000;
const DEFAULT_ADMIN_ACCOUNTS = 80;
const MAX_AUDIT_ROWS = 200;
const PROBE_TIMEOUT_MS = 6_000;
const DAY_SECS = 86_400;

function updatesGuideCodes(): number[] {
  const releases = (updatesJson as { releases?: Array<{ code?: unknown }> }).releases ?? [];
  return releases
    .map((r) => (typeof r.code === "number" && Number.isInteger(r.code) ? r.code : null))
    .filter((c): c is number => c !== null);
}

async function audit(
  ctx: ActionCtx | MutationCtx,
  admin: { userId: string; username: string },
  entry: { action: string; target?: string; summary: string; details?: string },
): Promise<void> {
  await ctx.runMutation(internal.admin.recordAudit, {
    actor: admin.userId,
    actorName: admin.username,
    source: "web",
    action: entry.action,
    ...(entry.target ? { target: entry.target } : {}),
    summary: entry.summary,
    ...(entry.details ? { details: entry.details } : {}),
  });
}

async function resolveGuild(ctx: QueryCtx): Promise<{ guildId: string | null; config: Awaited<ReturnType<typeof getGuildRow>> }> {
  const configured = (process.env.DISCORD_GUILD_ID ?? "").trim();
  if (configured) {
    return { guildId: configured, config: await getGuildRow(ctx, configured) };
  }
  const first = await ctx.db.query("discordConfig").first();
  return { guildId: first?.guildId ?? null, config: first ?? null };
}

async function getGuildRow(ctx: QueryCtx, guildId: string) {
  return ctx.db
    .query("discordConfig")
    .withIndex("by_guild", (q) => q.eq("guildId", guildId))
    .unique();
}

function publicBase(): string {
  return (process.env.PUBLIC_URL ?? "").trim().replace(/\/+$/, "");
}

// ---- internal OAuth one-time exchange codes -------------------------------------------------

export const issueAuthCode = internalMutation({
  args: { codeHash: v.string(), discordUserId: v.string(), discordUsername: v.string() },
  handler: async (ctx, { codeHash, discordUserId, discordUsername }) => {
    const at = now();
    await ctx.db.insert("adminAuthCodes", {
      codeHash,
      discordUserId,
      discordUsername,
      expiresAt: at + ADMIN_CODE_TTL_SECS,
    });
  },
});

export const consumeAuthCode = internalMutation({
  args: { codeHash: v.string() },
  handler: async (ctx, { codeHash }): Promise<{ discordUserId: string; discordUsername: string } | null> => {
    const row = await ctx.db
      .query("adminAuthCodes")
      .withIndex("by_codeHash", (q) => q.eq("codeHash", codeHash))
      .unique();
    if (!row) return null;
    await ctx.db.delete(row._id);
    if (row.expiresAt <= now()) return null;
    return { discordUserId: row.discordUserId, discordUsername: row.discordUsername };
  },
});

export const recordAudit = internalMutation({
  args: {
    actor: v.string(),
    actorName: v.optional(v.string()),
    source: v.union(v.literal("web"), v.literal("discord")),
    action: v.string(),
    target: v.optional(v.string()),
    summary: v.string(),
    details: v.optional(v.string()),
  },
  handler: async (ctx, args) => {
    await ctx.db.insert("adminAuditLog", {
      at: now(),
      actor: args.actor,
      ...(args.actorName ? { actorName: args.actorName } : {}),
      source: args.source,
      action: args.action,
      ...(args.target ? { target: args.target } : {}),
      summary: args.summary.slice(0, 240),
      ...(args.details ? { details: args.details.slice(0, 1000) } : {}),
    });
  },
});

export const savePlayTrackCache = internalMutation({
  args: {
    configured: v.boolean(),
    highestVersionCode: v.union(v.number(), v.null()),
    productionInReview: v.union(
      v.object({ versionCode: v.union(v.number(), v.null()), releaseName: v.union(v.string(), v.null()) }),
      v.null(),
    ),
    tracks: v.array(
      v.object({
        track: v.string(),
        error: v.union(v.string(), v.null()),
        releases: v.array(
          v.object({
            versionCodes: v.array(v.number()),
            releaseName: v.union(v.string(), v.null()),
            state: v.string(),
            rolloutFraction: v.union(v.number(), v.null()),
            status: v.union(v.string(), v.null()),
          }),
        ),
      }),
    ),
  },
  handler: async (ctx, args) => {
    const existing = await ctx.db
      .query("playTrackCache")
      .withIndex("by_key", (q) => q.eq("key", "default"))
      .unique();
    const doc = { key: "default", fetchedAt: now(), ...args };
    if (existing) await ctx.db.patch(existing._id, doc);
    else await ctx.db.insert("playTrackCache", doc);
  },
});

export const accountClearSessionMut = internalMutation({
  args: { regno: v.string() },
  handler: async (ctx, { regno }): Promise<{ ok: boolean; regno: string; keyHashes: string[] }> => {
    const normalized = accountId(regno);
    if (!normalized) return badRequest("Invalid registration number.");
    const account = await ctx.db
      .query("accounts")
      .withIndex("by_regno", (q) => q.eq("regno", normalized))
      .unique();
    if (!account) return { ok: false, regno: normalized, keyHashes: [] };
    const keys = await ctx.db
      .query("accessKeys")
      .withIndex("by_account", (q) => q.eq("accountId", account._id))
      .collect();
    await ctx.db.patch(account._id, {
      sealedSession: null,
      sessionSavedAt: null,
      sessionSource: null,
      updatedAt: now(),
    });
    return { ok: true, regno: normalized, keyHashes: keys.map((k) => k.keyHash) };
  },
});

export const accountUnlinkDeviceMut = internalMutation({
  args: { regno: v.string(), deviceId: v.string() },
  handler: async (ctx, { regno, deviceId }): Promise<{ ok: boolean; regno: string; label: string | null }> => {
    const normalized = accountId(regno);
    if (!normalized) return badRequest("Invalid registration number.");
    const account = await ctx.db
      .query("accounts")
      .withIndex("by_regno", (q) => q.eq("regno", normalized))
      .unique();
    if (!account) return { ok: false, regno: normalized, label: null };
    const device = await ctx.db
      .query("devices")
      .withIndex("by_deviceId", (q) => q.eq("deviceId", deviceId))
      .unique();
    if (!device || device.accountId !== account._id) return { ok: false, regno: normalized, label: null };
    await unlinkPhone(ctx, device);
    return { ok: true, regno: normalized, label: device.label };
  },
});

export const accountRevokeKeyMut = internalMutation({
  args: { regno: v.string(), keyId: v.id("accessKeys") },
  handler: async (ctx, { regno, keyId }): Promise<{ ok: boolean; regno: string; label: string | null; keyHash: string | null }> => {
    const normalized = accountId(regno);
    if (!normalized) return badRequest("Invalid registration number.");
    const account = await ctx.db
      .query("accounts")
      .withIndex("by_regno", (q) => q.eq("regno", normalized))
      .unique();
    if (!account) return { ok: false, regno: normalized, label: null, keyHash: null };
    const row = await ctx.db.get(keyId);
    if (!row || row.accountId !== account._id) return { ok: false, regno: normalized, label: null, keyHash: null };
    await ctx.db.delete(row._id);
    return { ok: true, regno: normalized, label: row.label, keyHash: row.keyHash };
  },
});

export const accountPushTargets = internalQuery({
  args: { regno: v.string(), deviceId: v.optional(v.string()) },
  handler: async (
    ctx,
    { regno, deviceId },
  ): Promise<{ regno: string; devices: Array<{ deviceId: string; label: string | null; token: string | null }> } | null> => {
    const normalized = accountId(regno);
    if (!normalized) return null;
    const account = await ctx.db
      .query("accounts")
      .withIndex("by_regno", (q) => q.eq("regno", normalized))
      .unique();
    if (!account) return null;
    if (deviceId !== undefined) {
      const device = await ctx.db
        .query("devices")
        .withIndex("by_deviceId", (q) => q.eq("deviceId", deviceId))
        .unique();
      if (!device || device.accountId !== account._id) return { regno: normalized, devices: [] };
      return {
        regno: normalized,
        devices: [{ deviceId: device.deviceId, label: device.label, token: deviceFcmToken(device) }],
      };
    }
    const devices = await ctx.db
      .query("devices")
      .withIndex("by_account", (q) => q.eq("accountId", account._id))
      .collect();
    return {
      regno: normalized,
      devices: devices.map((d) => ({ deviceId: d.deviceId, label: d.label, token: deviceFcmToken(d) })),
    };
  },
});

// ---- live admin queries ---------------------------------------------------------------------

/** Verifies the admin session and returns identity + deployment metadata. */
export const me = query({
  args: {},
  handler: async (ctx) => {
    const admin = await requireAdmin(ctx);
    const { guildId } = await resolveGuild(ctx);
    return {
      userId: admin.userId,
      username: admin.username,
      publicUrl: publicBase(),
      guildId,
    };
  },
});

/** Live overview for the Control Panel + top-level dashboard metrics. */
export const overview = query({
  args: {},
  handler: async (ctx) => {
    await requireAdmin(ctx);
    const [config, allNotices, flags, inviteFlagRow, accounts, devices, invites, pendingInvites, openFeedback, pendingApps, pendingReleases, latestRelease] =
      await Promise.all([
        readPublicClientConfig(ctx),
        readAdminNotices(ctx),
        readAccessFlagsSnapshot(ctx),
        ctx.db
          .query("featureFlags")
          .withIndex("by_key", (q) => q.eq("key", INVITE_ONLY_FLAG))
          .unique(),
        ctx.db.query("accounts").collect(),
        ctx.db.query("devices").collect(),
        ctx.db.query("invites").collect(),
        ctx.db
          .query("inviteRequests")
          .withIndex("by_status_createdAt", (q) => q.eq("status", "pending"))
          .collect(),
        ctx.db
          .query("feedbackThreads")
          .withIndex("by_status_updatedAt", (q) => q.eq("status", "open"))
          .collect(),
        ctx.db
          .query("communityApplications")
          .withIndex("by_status_createdAt", (q) => q.eq("status", "pending"))
          .collect(),
        ctx.db
          .query("releases")
          .withIndex("by_status_updatedAt", (q) => q.eq("status", "pending"))
          .collect(),
        ctx.db.query("releases").withIndex("by_versionCode").order("desc").first(),
      ]);

    const linkedDevices = devices.filter((d) => d.accountId !== undefined).length;
    return {
      config,
      allNotices,
      flags: {
        ...flags,
        inviteMessage: inviteFlagRow?.message?.trim() || null,
        discordUrl: inviteFlagRow?.discordUrl?.trim() || null,
      },
      knownScopes: {
        global: [...KNOWN_GLOBAL_SCOPES],
        pages: [...KNOWN_PAGE_SCOPES],
      },
      counts: {
        accounts: accounts.length,
        linkedDevices,
        invites: invites.length,
        pendingInvites: pendingInvites.length,
        openFeedback: openFeedback.length,
        pendingApps: pendingApps.length,
        pendingReleases: pendingReleases.length,
      },
      latestRelease: latestRelease
        ? {
            versionCode: latestRelease.versionCode,
            versionName: latestRelease.versionName,
            track: latestRelease.track,
            status: latestRelease.status,
            playState: latestRelease.playState,
            rolloutFraction: latestRelease.rolloutFraction ?? null,
            updatedAt: latestRelease.updatedAt,
          }
        : null,
    };
  },
});

/** Live Invites & Access view: flags, auto-accept, pending Discord requests, allowlist, regno lookup. */
export const invites = query({
  args: { search: v.optional(v.string()), lookupRegno: v.optional(v.string()), limit: v.optional(v.number()) },
  handler: async (ctx, { search, lookupRegno, limit }) => {
    await requireAdmin(ctx);
    const at = now();
    const [flags, inviteFlagRow, { guildId, config }, pendingRows, allInvites] = await Promise.all([
      readAccessFlagsSnapshot(ctx),
      ctx.db
        .query("featureFlags")
        .withIndex("by_key", (q) => q.eq("key", INVITE_ONLY_FLAG))
        .unique(),
      resolveGuild(ctx),
      ctx.db
        .query("inviteRequests")
        .withIndex("by_status_createdAt", (q) => q.eq("status", "pending"))
        .order("desc")
        .take(50),
      ctx.db.query("invites").collect(),
    ]);

    const q = search?.trim().toLowerCase() ?? "";
    const sorted = allInvites.sort((a, b) => b.createdAt - a.createdAt);
    const filtered = q
      ? sorted.filter((row) => row.regno.toLowerCase().includes(q) || (row.note ?? "").toLowerCase().includes(q))
      : sorted;

    let lookup: {
      regno: string;
      invited: boolean;
      inviteNote: string | null;
      invitedAt: number | null;
      hasAccount: boolean;
      deviceCount: number;
      pendingRequest: {
        requestId: string;
        discordUserId: string;
        discordUsername: string;
        note: string | null;
        createdAt: number;
      } | null;
    } | null = null;

    if (lookupRegno !== undefined && lookupRegno.trim() !== "") {
      const normalized = accountId(lookupRegno);
      if (normalized) {
        const [invite, account, pending] = await Promise.all([
          ctx.db
            .query("invites")
            .withIndex("by_regno", (q2) => q2.eq("regno", normalized))
            .unique(),
          ctx.db
            .query("accounts")
            .withIndex("by_regno", (q2) => q2.eq("regno", normalized))
            .unique(),
          ctx.db
            .query("inviteRequests")
            .withIndex("by_regno_status", (q2) => q2.eq("regno", normalized).eq("status", "pending"))
            .first(),
        ]);
        const deviceCount = account
          ? (
              await ctx.db
                .query("devices")
                .withIndex("by_account", (q2) => q2.eq("accountId", account._id))
                .collect()
            ).length
          : 0;
        lookup = {
          regno: normalized,
          invited: invite !== null,
          inviteNote: invite?.note ?? null,
          invitedAt: invite?.createdAt ?? null,
          hasAccount: account !== null,
          deviceCount,
          pendingRequest: pending
            ? {
                requestId: String(pending._id),
                discordUserId: pending.discordUserId,
                discordUsername: pending.discordUsername,
                note: pending.note ?? null,
                createdAt: pending.createdAt,
              }
            : null,
        };
      }
    }

    return {
      flags: {
        ...flags,
        inviteMessage: inviteFlagRow?.message?.trim() || null,
        discordUrl: inviteFlagRow?.discordUrl?.trim() || null,
      },
      guildId,
      autoAccept: resolveAutoAccept(config?.autoAccept, at),
      pendingRequests: pendingRows.map((row) => ({
        requestId: String(row._id),
        regno: row.regno,
        discordUserId: row.discordUserId,
        discordUsername: row.discordUsername,
        note: row.note ?? null,
        createdAt: row.createdAt,
      })),
      totalInvites: allInvites.length,
      matchedInvites: filtered.length,
      hasMore: filtered.length > Math.max(1, Math.min(MAX_ADMIN_INVITES, Math.trunc(limit ?? DEFAULT_ADMIN_INVITES))),
      invites: filtered
        .slice(0, Math.max(1, Math.min(MAX_ADMIN_INVITES, Math.trunc(limit ?? DEFAULT_ADMIN_INVITES))))
        .map((row) => ({
          regno: row.regno,
          note: row.note ?? null,
          createdAt: row.createdAt,
        })),
      lookup,
    };
  },
});

/** Live Community Projects CMS view: draft vs live, diff, upvotes, active preview, applications. */
export const community = query({
  args: {},
  handler: async (ctx) => {
    await requireAdmin(ctx);
    const at = now();
    const [{ draft, draftRow, live, liveRow }, counts, clickTotals, clickDaily30, pendingApps, approvedApps, recentLogs] = await Promise.all([
      loadPages(ctx),
      voteCounts(ctx),
      ctx.db.query("communityClickTotals").collect(),
      ctx.db
        .query("communityClickDaily")
        .withIndex("by_day", (q) => q.gte("day", istDay(at - 29 * 86_400)))
        .collect(),
      ctx.db
        .query("communityApplications")
        .withIndex("by_status_createdAt", (q) => q.eq("status", "pending"))
        .order("desc")
        .take(50),
      ctx.db
        .query("communityApplications")
        .withIndex("by_status_decidedAt", (q) => q.eq("status", "approved"))
        .order("desc")
        .take(10),
      ctx.db
        .query("communityApplicationLogs")
        .withIndex("by_decidedAt")
        .order("desc")
        .take(15),
    ]);

    const preview = draftRow?.preview && draftRow.preview.expiresAt > at ? draftRow.preview : null;
    const base = publicBase();
    const day7Cutoff = istDay(at - 6 * 86_400);

    const clickStats: Record<
      string,
      {
        clicks: number;
        sourceClicks: number;
        last7d: number;
        last30d: number;
        lastClickedAt: number | null;
        daily: Array<{ day: string; clicks: number; sourceClicks: number }>;
      }
    > = {};
    const ensureStats = (projectId: string) =>
      (clickStats[projectId] ??= { clicks: 0, sourceClicks: 0, last7d: 0, last30d: 0, lastClickedAt: null, daily: [] });
    for (const row of clickTotals) {
      const s = ensureStats(row.projectId);
      s.clicks = row.clicks;
      s.sourceClicks = row.sourceClicks;
      s.lastClickedAt = row.lastClickedAt;
    }
    for (const row of clickDaily30) {
      const s = ensureStats(row.projectId);
      const total = row.clicks + row.sourceClicks;
      s.last30d += total;
      if (row.day >= day7Cutoff) s.last7d += total;
      s.daily.push({ day: row.day, clicks: row.clicks, sourceClicks: row.sourceClicks });
    }
    for (const s of Object.values(clickStats)) {
      s.daily.sort((a, b) => a.day.localeCompare(b.day));
    }

    const projectNames = new Map<string, string>();
    for (const p of [...live.sections, ...draft.sections].flatMap((s) => s.projects)) {
      projectNames.set(p.id, p.name);
    }

    const formatApp = (a: (typeof pendingApps)[number]) => ({
      id: String(a._id),
      discordUserId: a.discordUserId,
      discordUsername: a.discordUsername,
      projectId: a.projectId ?? null,
      addedProjectId: a.addedProjectId ?? null,
      projectName: a.projectName ?? a.fields.name ?? (a.projectId ? (projectNames.get(a.projectId) ?? null) : null),
      fields: a.fields,
      icon: a.icon ?? null,
      tint: a.tint ?? null,
      iconNote: a.iconNote ?? null,
      status: a.status,
      reason: a.reason ?? null,
      notified: a.notified ?? null,
      createdAt: a.createdAt,
      decidedAt: a.decidedAt ?? null,
    });

    const formatLog = (entry: (typeof recentLogs)[number]) => ({
      id: entry.applicationId,
      discordUserId: entry.discordUserId,
      discordUsername: entry.discordUsername,
      projectId: entry.action === "edit" ? (entry.projectId ?? null) : null,
      addedProjectId: entry.action === "new" ? (entry.projectId ?? null) : null,
      projectName: entry.projectName,
      fields: entry.fields,
      icon: entry.icon ?? null,
      tint: entry.tint ?? null,
      iconNote: entry.iconNote ?? null,
      status: entry.status,
      reason: entry.reason ?? null,
      notified: entry.notified ?? null,
      createdAt: entry.createdAt,
      decidedAt: entry.decidedAt,
    });

    const recentDecided = [...approvedApps.map(formatApp), ...recentLogs.map(formatLog)]
      .sort((a, b) => (b.decidedAt ?? b.createdAt) - (a.decidedAt ?? a.createdAt))
      .slice(0, 15);

    return {
      draft,
      draftRevision: draftRow?.revision ?? 0,
      live,
      liveRevision: liveRow?.revision ?? 0,
      unpublishedChanges: unpublished(draft, live),
      voteCounts: counts,
      clickStats,
      liveClickRanks: liveRow?.clickRanks ?? [],
      preview,
      iconBase: base ? `${base}/community/icons/` : "/community/icons/",
      redirectBase: base ? `${base}/c/` : "/c/",
      pendingApplications: pendingApps.map(formatApp),
      recentApplications: recentDecided,
    };
  },
});

/** Live Feedback inbox list with per-status counts and optional status/search filter. */
export const feedbackList = query({
  args: { status: v.optional(feedbackStatus), search: v.optional(v.string()) },
  handler: async (ctx, { status, search }) => {
    await requireAdmin(ctx);
    const byStatus = await Promise.all(
      FEEDBACK_STATUSES.map(async (st) => {
        const rows = await ctx.db
          .query("feedbackThreads")
          .withIndex("by_status_updatedAt", (q) => q.eq("status", st))
          .order("desc")
          .take(MAX_ADMIN_FEEDBACK);
        return [st, rows] as const;
      }),
    );

    const counts: Record<(typeof FEEDBACK_STATUSES)[number], number> = {
      open: 0,
      replied: 0,
      planned: 0,
      resolved: 0,
    };
    for (const [st, rows] of byStatus) counts[st] = rows.length;

    const selected = status ? (byStatus.find(([st]) => st === status)?.[1] ?? []) : byStatus.flatMap(([, rows]) => rows);
    const sorted = selected.sort((a, b) => b.updatedAt - a.updatedAt);

    const hydrated = await Promise.all(
      sorted.slice(0, MAX_ADMIN_FEEDBACK).map(async (row) => {
        const regno = (await ctx.db.get(row.accountId))?.regno ?? "unknown";
        return {
          id: String(row._id),
          shortId: row.shortId,
          regno,
          category: row.category,
          title: row.title,
          status: row.status,
          lastSender: row.lastSender,
          lastMessagePreview: row.lastMessagePreview,
          messageCount: row.messageCount,
          hasLogs: row.hasLogs === true,
          diagnostics: row.diagnostics ?? null,
          unreadForStudent: row.unreadForStudent,
          createdAt: row.createdAt,
          updatedAt: row.updatedAt,
        };
      }),
    );

    const q = search?.trim().toLowerCase() ?? "";
    const threads = q
      ? hydrated.filter(
          (t) =>
            t.shortId.toLowerCase().includes(q) ||
            t.regno.toLowerCase().includes(q) ||
            t.title.toLowerCase().includes(q) ||
            t.lastMessagePreview.toLowerCase().includes(q),
        )
      : hydrated;

    return { counts, threads };
  },
});

/** Live Feedback thread detail: full message history, diagnostics, and attached logs if still stored. */
export const feedbackThread = query({
  args: { shortId: v.string() },
  handler: async (ctx, { shortId }) => {
    await requireAdmin(ctx);
    const normalized = shortId.trim().toUpperCase();
    if (!normalized) return null;
    const thread = await ctx.db
      .query("feedbackThreads")
      .withIndex("by_shortId", (q) => q.eq("shortId", normalized))
      .unique();
    if (!thread) return null;

    const [account, messages, logRow] = await Promise.all([
      ctx.db.get(thread.accountId),
      ctx.db
        .query("feedbackMessages")
        .withIndex("by_thread", (q) => q.eq("threadId", thread._id))
        .order("asc")
        .collect(),
      ctx.db
        .query("feedbackLogs")
        .withIndex("by_thread", (q) => q.eq("threadId", thread._id))
        .first(),
    ]);

    return {
      id: String(thread._id),
      shortId: thread.shortId,
      regno: account?.regno ?? "unknown",
      category: thread.category,
      title: thread.title,
      status: thread.status,
      diagnostics: thread.diagnostics ?? null,
      hasLogs: thread.hasLogs === true,
      unreadForStudent: thread.unreadForStudent,
      createdAt: thread.createdAt,
      updatedAt: thread.updatedAt,
      messages: messages.map((m) => ({
        id: String(m._id),
        sender: m.sender,
        body: m.body,
        createdAt: m.createdAt,
      })),
      logs: logRow ? { content: logRow.content, expiresAt: logRow.expiresAt } : null,
    };
  },
});

/** Live Google Play releases list, newest `versionCode` first. */
export const releases = query({
  args: {},
  handler: async (ctx) => {
    await requireAdmin(ctx);
    const rows = await ctx.db.query("releases").withIndex("by_versionCode").order("desc").take(MAX_ADMIN_RELEASES);
    return rows.map((r) => ({
      versionCode: r.versionCode,
      versionName: r.versionName,
      track: r.track,
      status: r.status,
      playState: r.playState,
      rolloutFraction: r.rolloutFraction ?? null,
      summary: r.summary,
      sections: r.sections,
      githubReleaseUrl: r.githubReleaseUrl ?? null,
      githubPublishedAt: r.githubPublishedAt ?? null,
      discordMessageId: r.discordMessageId ?? null,
      announcedAt: r.announcedAt ?? null,
      announcedBy: r.announcedBy ?? null,
      lastCheckedAt: r.lastCheckedAt ?? null,
      lastError: r.lastError ?? null,
      createdAt: r.createdAt,
      updatedAt: r.updatedAt,
    }));
  },
});

/** Cached Google Play tracks matrix + list of versionCodes present in deployed `updates.json`. */
export const playTracks = query({
  args: {},
  handler: async (ctx) => {
    await requireAdmin(ctx);
    const cached = await ctx.db
      .query("playTrackCache")
      .withIndex("by_key", (q) => q.eq("key", "default"))
      .unique();
    return {
      playConfigured: Boolean((process.env.PLAY_SERVICE_ACCOUNT_JSON ?? "").trim()),
      githubConfigured: Boolean((process.env.GITHUB_TOKEN ?? "").trim() && (process.env.GITHUB_REPO ?? "").trim()),
      updatesGuideCodes: updatesGuideCodes(),
      snapshot: cached
        ? {
            fetchedAt: cached.fetchedAt,
            configured: cached.configured,
            highestVersionCode: cached.highestVersionCode,
            productionInReview: cached.productionInReview,
            tracks: cached.tracks,
          }
        : null,
    };
  },
});

/** Searchable, filterable accounts directory (zero plaintext secrets). */
export const accounts = query({
  args: {
    search: v.optional(v.string()),
    filter: v.optional(accountFilter),
    packChannel: v.optional(v.union(packChannel, v.literal("pinned"), v.literal("unhealthy"))),
    limit: v.optional(v.number()),
  },
  handler: async (ctx, { search, filter, limit, packChannel }) => {
    await requireAdmin(ctx);
    const at = now();
    const cutoff7d = at - 7 * DAY_SECS;
    const q = search?.trim().toLowerCase() ?? "";
    const [allAccounts, allDevices, allKeys, allMailboxes, openFeedback, allInvites, matchingDevices] = await Promise.all([
      ctx.db.query("accounts").collect(),
      ctx.db.query("devices").collect(),
      ctx.db.query("accessKeys").collect(),
      ctx.db.query("mailboxes").collect(),
      ctx.db
        .query("feedbackThreads")
        .withIndex("by_status_updatedAt", (q) => q.eq("status", "open"))
        .collect(),
      ctx.db.query("invites").collect(),
      // "g" sorts immediately after the last possible hex digit.
      /^[0-9a-f]{8,64}$/.test(q)
        ? ctx.db.query("devices").withIndex("by_installHash", (index) =>
            index.gte("installHash", q).lt("installHash", q + "g")).collect()
        : [],
    ]);

    const devicesByAcc = new Map<string, { count: number; fcm: number; latestSeenAt: number | null }>();
    for (const d of allDevices) {
      if (!d.accountId) continue;
      const k = String(d.accountId);
      const cur = devicesByAcc.get(k) ?? { count: 0, fcm: 0, latestSeenAt: null };
      cur.count++;
      if (deviceFcmToken(d) !== null) cur.fcm++;
      const seen = d.seenAt ?? d.linkedAt ?? null;
      if (seen !== null && (cur.latestSeenAt === null || seen > cur.latestSeenAt)) cur.latestSeenAt = seen;
      devicesByAcc.set(k, cur);
    }

    const keysByAcc = new Map<string, { total: number; browser: number; mcp: number }>();
    for (const row of allKeys) {
      const k = String(row.accountId);
      const cur = keysByAcc.get(k) ?? { total: 0, browser: 0, mcp: 0 };
      const parsed = keyOf(row);
      cur.total++;
      if (parsed.kind === "browser") cur.browser++;
      else cur.mcp++;
      keysByAcc.set(k, cur);
    }

    const mailboxByAcc = new Map<string, { confirmed: boolean; lastOtpAt: number | null }>();
    for (const m of allMailboxes) {
      mailboxByAcc.set(String(m.accountId), {
        confirmed: (m.confirmedAt !== undefined && m.confirmedAt !== null) || m.lastOtpAt !== null,
        lastOtpAt: m.lastOtpAt,
      });
    }

    const openFbByAcc = new Map<string, number>();
    for (const f of openFeedback) {
      const k = String(f.accountId);
      openFbByAcc.set(k, (openFbByAcc.get(k) ?? 0) + 1);
    }

    const invitedSet = new Set(allInvites.map((i) => i.regno));

    const summary = {
      all: allAccounts.length,
      vault: 0,
      mailbox: 0,
      keys: 0,
      rejected: 0,
      active7d: 0,
    };

    const matchingAccounts = new Set(matchingDevices.map((device) => device.accountId));
    const hydrated = allAccounts.map((acc) => {
      const k = String(acc._id);
      const dev = devicesByAcc.get(k) ?? { count: 0, fcm: 0, latestSeenAt: null };
      const keys = keysByAcc.get(k) ?? { total: 0, browser: 0, mcp: 0 };
      const mb = mailboxByAcc.get(k) ?? null;
      const hasVault = acc.sealedVault !== null;
      const hasSession = acc.sealedSession !== null;
      const hasMailbox = mb !== null;
      const mailboxConfirmed = mb?.confirmed ?? false;
      const active7d = dev.latestSeenAt !== null && dev.latestSeenAt >= cutoff7d;

      if (hasVault) summary.vault++;
      if (hasMailbox) summary.mailbox++;
      if (keys.total > 0) summary.keys++;
      if (acc.credentialsRejectedAt !== null) summary.rejected++;
      if (active7d) summary.active7d++;

      if (q && !matchingAccounts.has(acc._id) && !acc.regno.toLowerCase().includes(q) &&
          !acc.activePack?.sha256.startsWith(q) && !(acc.semesterId ?? "").toLowerCase().includes(q)) return null;
      return {
        regno: acc.regno,
        ...accountPacks(acc),
        createdAt: acc.createdAt,
        updatedAt: acc.updatedAt,
        semesterId: acc.semesterId,
        deviceCount: dev.count,
        fcmCount: dev.fcm,
        keyCount: keys.total,
        browserKeys: keys.browser,
        mcpKeys: keys.mcp,
        hasVault,
        hasSession,
        cacheSession: acc.settings.cacheSession ?? acc.sealedVault !== null,
        hasMailbox,
        mailboxConfirmed,
        lastOtpAt: mb?.lastOtpAt ?? null,
        credentialsRejectedAt: acc.credentialsRejectedAt,
        latestSeenAt: dev.latestSeenAt,
        openFeedbackCount: openFbByAcc.get(k) ?? 0,
        invited: invitedSet.has(acc.regno),
        active7d,
      };
    });

    const activeFilter = filter ?? "all";
    const filtered = hydrated
      .filter((row) => row !== null)
      .filter((row) => {
        if (activeFilter === "vault" && !row.hasVault) return false;
        if (activeFilter === "mailbox" && !row.hasMailbox) return false;
        if (activeFilter === "keys" && row.keyCount === 0) return false;
        if (activeFilter === "rejected" && row.credentialsRejectedAt === null) return false;
        if (activeFilter === "active7d" && !row.active7d) return false;
        return matchesCohort(row, packChannel);
      })
      .sort((a, b) => (b.latestSeenAt ?? b.createdAt) - (a.latestSeenAt ?? a.createdAt));

    const take = Math.max(1, Math.min(MAX_ADMIN_ACCOUNTS, Math.trunc(limit ?? DEFAULT_ADMIN_ACCOUNTS)));
    return {
      summary,
      matched: filtered.length,
      hasMore: filtered.length > take,
      accounts: filtered.slice(0, take),
    };
  },
});

/** Full read-only account footprint for one student (zero plaintext secrets). */
export const accountDetail = query({
  args: { regno: v.string() },
  handler: async (ctx, { regno }) => {
    await requireAdmin(ctx);
    const normalized = accountId(regno);
    if (!normalized) return null;
    const account = await ctx.db
      .query("accounts")
      .withIndex("by_regno", (q) => q.eq("regno", normalized))
      .unique();
    if (!account) return null;

    const [invite, devices, keys, mailbox, mailboxDevices, signIns, feedbackThreads] = await Promise.all([
      ctx.db
        .query("invites")
        .withIndex("by_regno", (q) => q.eq("regno", normalized))
        .unique(),
      ctx.db
        .query("devices")
        .withIndex("by_account", (q) => q.eq("accountId", account._id))
        .collect(),
      ctx.db
        .query("accessKeys")
        .withIndex("by_account", (q) => q.eq("accountId", account._id))
        .collect(),
      ctx.db
        .query("mailboxes")
        .withIndex("by_account", (q) => q.eq("accountId", account._id))
        .first(),
      ctx.db
        .query("mailboxDevices")
        .withIndex("by_account", (q) => q.eq("accountId", account._id))
        .collect(),
      ctx.db
        .query("signIns")
        .withIndex("by_account", (q) => q.eq("accountId", account._id))
        .order("desc")
        .take(10),
      ctx.db
        .query("feedbackThreads")
        .withIndex("by_account", (q) => q.eq("accountId", account._id))
        .order("desc")
        .take(20),
    ]);

    return {
      regno: account.regno,
      ...accountPacks(account),
      createdAt: account.createdAt,
      updatedAt: account.updatedAt,
      semesterId: account.semesterId,
      settings: {
        alwaysUseVault: account.settings.alwaysUseVault,
        phoneWaitSecs: account.settings.phoneWaitSecs,
        vaultTtlSecs: account.settings.vaultTtlSecs,
        cacheSession: account.settings.cacheSession ?? account.sealedVault !== null,
      },
      hasVault: account.sealedVault !== null,
      vaultSavedAt: account.vaultSavedAt,
      vaultGmail: account.vaultGmail,
      hasSession: account.sealedSession !== null,
      sessionSavedAt: account.sessionSavedAt,
      sessionSource: account.sessionSource,
      credentialsRejectedAt: account.credentialsRejectedAt,
      invite: invite ? { note: invite.note ?? null, createdAt: invite.createdAt } : null,
      devices: devices
        .sort((a, b) => (b.seenAt ?? b.linkedAt ?? b.createdAt) - (a.seenAt ?? a.linkedAt ?? a.createdAt))
        .map((d) => ({
          deviceId: d.deviceId,
          installHash: d.installHash ?? null,
          pack: d.pack ?? null,
          platform: d.platform,
          label: d.label,
          createdAt: d.createdAt,
          linkedAt: d.linkedAt ?? null,
          seenAt: d.seenAt ?? null,
          hasFcmToken: deviceFcmToken(d) !== null,
        })),
      keys: keys
        .sort((a, b) => (b.lastUsedAt ?? b.createdAt) - (a.lastUsedAt ?? a.createdAt))
        .map((row) => {
          const parsed = keyOf(row);
          return {
            id: String(row._id),
            label: row.label,
            kind: parsed.kind,
            deviceId: row.deviceId,
            createdAt: row.createdAt,
            lastUsedAt: row.lastUsedAt,
            outings: row.outings,
            session: row.session === true,
            ipCount: row.ips?.length ?? 0,
            recentUses: row.uses.slice(0, 5),
          };
        }),
      mailbox: mailbox
        ? {
            confirmed: (mailbox.confirmedAt !== undefined && mailbox.confirmedAt !== null) || mailbox.lastOtpAt !== null,
            confirmedAt: mailbox.confirmedAt ?? null,
            lastOtpAt: mailbox.lastOtpAt,
            hasPendingConfirmation: mailbox.confirmation !== null,
            confirmationAt: mailbox.confirmationAt,
            subscriberCount: mailboxDevices.length,
            createdAt: mailbox.createdAt,
          }
        : null,
      signIns: signIns.map((s) => ({
        at: s.at,
        by: s.by,
        ok: s.ok,
        reason: s.reason,
      })),
      feedbackThreads: feedbackThreads.map((t) => ({
        shortId: t.shortId,
        category: t.category,
        title: t.title,
        status: t.status,
        messageCount: t.messageCount,
        updatedAt: t.updatedAt,
      })),
    };
  },
});

/** Live System Health & pipeline queues (env readiness, in-flight requests, error spikes, OAuth clients). */
export const systemHealth = query({
  args: {},
  handler: async (ctx) => {
    await requireAdmin(ctx);
    const at = now();
    const cutoff24h = at - DAY_SECS;

    const [
      sessionRequests,
      logins,
      proofTickets,
      signIns,
      pairings,
      oauthRequests,
      oauthClients,
      otpInbox,
      devices,
      accountsCount,
      keysCount,
      mailboxesCount,
      feedbackCount,
      releasesCount,
      invitesCount,
      auditCount,
    ] = await Promise.all([
      ctx.db.query("sessionRequests").collect(),
      ctx.db.query("logins").collect(),
      ctx.db.query("proofTickets").collect(),
      ctx.db.query("signIns").collect(),
      ctx.db.query("pairings").collect(),
      ctx.db.query("oauthRequests").collect(),
      ctx.db.query("oauthClients").withIndex("by_usedAt").order("desc").take(30),
      ctx.db.query("otpInbox").collect(),
      ctx.db.query("devices").collect(),
      ctx.db.query("accounts").collect(),
      ctx.db.query("accessKeys").collect(),
      ctx.db.query("mailboxes").collect(),
      ctx.db.query("feedbackThreads").collect(),
      ctx.db.query("releases").collect(),
      ctx.db.query("invites").collect(),
      ctx.db.query("adminAuditLog").collect(),
    ]);

    const reqSummary = {
      pending: 0,
      success: 0,
      error: 0,
      expired: 0,
      viaExtension: 0,
      viaMcp: 0,
      recentErrors: [] as Array<{ requestId: string; code: string; message: string; at: number; via: string | null }>,
    };
    for (const r of sessionRequests) {
      if (r.asker?.via === "extension") reqSummary.viaExtension++;
      else if (r.asker?.via === "mcp") reqSummary.viaMcp++;
      if (r.status === "pending") reqSummary.pending++;
      else if (r.phase.kind === "success" || r.phase.kind === "scrubbed") reqSummary.success++;
      else if (r.phase.kind === "expired") reqSummary.expired++;
      else if (r.phase.kind === "error") {
        reqSummary.error++;
        reqSummary.recentErrors.push({
          requestId: r.requestId.slice(0, 8),
          code: r.phase.error.code,
          message: r.phase.error.message,
          at: r.createdAt,
          via: r.asker?.via ?? null,
        });
      }
    }
    reqSummary.recentErrors.sort((a, b) => b.at - a.at);
    reqSummary.recentErrors = reqSummary.recentErrors.slice(0, 10);

    const loginSummary = { total: logins.length, starting: 0, waitingOtp: 0, checkingOtp: 0 };
    for (const l of logins) {
      if (l.phase.kind === "starting") loginSummary.starting++;
      else if (l.phase.kind === "waiting_otp") loginSummary.waitingOtp++;
      else if (l.phase.kind === "checking_otp") loginSummary.checkingOtp++;
    }

    const proofSummary = { open: 0, taken: 0, proved: 0, failed: 0, failureCodes: {} as Record<string, number> };
    for (const p of proofTickets) {
      proofSummary[p.status]++;
      if (p.status === "failed") {
        const code = p.code ?? "unknown";
        proofSummary.failureCodes[code] = (proofSummary.failureCodes[code] ?? 0) + 1;
      }
    }

    const signIn24h = {
      total: 0,
      ok: 0,
      failed: 0,
      serverTotal: 0,
      serverFailed: 0,
      phoneTotal: 0,
      phoneFailed: 0,
    };
    const reasonCounts = new Map<string, number>();
    for (const s of signIns) {
      if (s.at < cutoff24h) continue;
      signIn24h.total++;
      if (s.ok) signIn24h.ok++;
      else {
        signIn24h.failed++;
        const reason = s.reason?.trim() || "unknown";
        reasonCounts.set(reason, (reasonCounts.get(reason) ?? 0) + 1);
      }
      if (s.by === "server") {
        signIn24h.serverTotal++;
        if (!s.ok) signIn24h.serverFailed++;
      } else {
        signIn24h.phoneTotal++;
        if (!s.ok) signIn24h.phoneFailed++;
      }
    }
    const topReasons = Array.from(reasonCounts.entries())
      .map(([reason, count]) => ({ reason, count }))
      .sort((a, b) => b.count - a.count)
      .slice(0, 8);

    let unlinkedDevices = 0;
    let demoDevices = 0;
    for (const d of devices) {
      if (d.accountId === undefined) {
        unlinkedDevices++;
        if (d.demoExpiresAt !== undefined) demoDevices++;
      }
    }

    return {
      env: {
        engine: Boolean((process.env.ENGINE_URL ?? "").trim()),
        verifier: Boolean((process.env.VERIFIER_URL ?? "").trim()),
        proxy: proxyOrigin(process.env.PROXY_URL) !== null,
        proxyUrl: proxyOrigin(process.env.PROXY_URL),
        firebase: Boolean((process.env.FIREBASE_CREDENTIALS_JSON ?? "").trim()),
        play: Boolean((process.env.PLAY_SERVICE_ACCOUNT_JSON ?? "").trim()),
        github: Boolean((process.env.GITHUB_TOKEN ?? "").trim() && (process.env.GITHUB_REPO ?? "").trim()),
        discordBot: Boolean((process.env.DISCORD_BOT_TOKEN ?? "").trim()),
        discordGuild: Boolean((process.env.DISCORD_GUILD_ID ?? "").trim()),
      },
      queues: {
        sessionRequests: reqSummary,
        activeLogins: loginSummary,
        proofTickets: proofSummary,
        signIns24h: { ...signIn24h, topReasons },
        pairings: pairings.length,
        oauthRequests: oauthRequests.length,
        otpInbox: otpInbox.length,
        unlinkedDevices,
        demoDevices,
      },
      oauthClients: oauthClients.map((c) => ({
        clientId: c.clientId,
        name: c.name,
        redirectCount: c.redirectUris.length,
        createdAt: c.createdAt,
        usedAt: c.usedAt,
      })),
      counts: {
        accounts: accountsCount.length,
        devices: devices.length,
        accessKeys: keysCount.length,
        mailboxes: mailboxesCount.length,
        feedbackThreads: feedbackCount.length,
        releases: releasesCount.length,
        invites: invitesCount.length,
        auditLog: auditCount.length,
      },
    };
  },
});

/** Layer 1 analytics from existing Convex tables (growth, linked activity, adoption, community clicks, feedback builds). */
export const analytics = query({
  args: { days: v.optional(v.number()) },
  handler: async (ctx, { days }) => {
    await requireAdmin(ctx);
    const windowDays = days === 90 ? 90 : 30;
    const at = now();
    const cutoff7d = at - 7 * DAY_SECS;
    const cutoff30d = at - 30 * DAY_SECS;
    const firstDay = istDay(at - (windowDays - 1) * DAY_SECS);
    const day7Cutoff = istDay(at - 6 * DAY_SECS);
    const day30Cutoff = istDay(at - 29 * DAY_SECS);

    const [allAccounts, allDevices, allKeys, allMailboxes, clickTotals, clickDaily, feedbackRows] = await Promise.all([
      ctx.db.query("accounts").collect(),
      ctx.db.query("devices").collect(),
      ctx.db.query("accessKeys").collect(),
      ctx.db.query("mailboxes").collect(),
      ctx.db.query("communityClickTotals").collect(),
      ctx.db
        .query("communityClickDaily")
        .withIndex("by_day", (q) => q.gte("day", firstDay))
        .collect(),
      ctx.db.query("feedbackThreads").collect(),
    ]);

    // Build contiguous IST day slots for the chosen window.
    const daySlots: string[] = [];
    for (let i = windowDays - 1; i >= 0; i--) {
      daySlots.push(istDay(at - i * DAY_SECS));
    }
    const signupByDay = new Map<string, number>(daySlots.map((d) => [d, 0]));
    const clicksByDay = new Map<string, { clicks: number; sourceClicks: number }>(
      daySlots.map((d) => [d, { clicks: 0, sourceClicks: 0 }]),
    );

    let newAccounts7d = 0;
    let newAccounts30d = 0;
    let hasVault = 0;
    let cacheSession = 0;
    for (const acc of allAccounts) {
      if (acc.createdAt >= cutoff7d) newAccounts7d++;
      if (acc.createdAt >= cutoff30d) newAccounts30d++;
      if (acc.sealedVault !== null) hasVault++;
      if (acc.settings.cacheSession ?? acc.sealedVault !== null) cacheSession++;
      const d = istDay(acc.createdAt);
      if (signupByDay.has(d)) signupByDay.set(d, (signupByDay.get(d) ?? 0) + 1);
    }

    let linkedDevices = 0;
    let activeLinked7d = 0;
    let activeLinked30d = 0;
    let unlinkedDevices = 0;
    let demoDevices = 0;
    let fcmDevices = 0;
    const activeAccounts7d = new Set<string>();
    const activeAccounts30d = new Set<string>();
    for (const d of allDevices) {
      if (d.accountId !== undefined) {
        linkedDevices++;
        if (deviceFcmToken(d) !== null) fcmDevices++;
        const seen = d.seenAt ?? d.linkedAt ?? d.createdAt;
        if (seen >= cutoff7d) {
          activeLinked7d++;
          activeAccounts7d.add(String(d.accountId));
        }
        if (seen >= cutoff30d) {
          activeLinked30d++;
          activeAccounts30d.add(String(d.accountId));
        }
      } else {
        unlinkedDevices++;
        if (d.demoExpiresAt !== undefined) demoDevices++;
      }
    }

    const extAccounts = new Set<string>();
    const mcpAccounts = new Set<string>();
    let activeKeys30d = 0;
    for (const row of allKeys) {
      const parsed = keyOf(row);
      if (parsed.kind === "browser") extAccounts.add(String(row.accountId));
      else mcpAccounts.add(String(row.accountId));
      if (row.lastUsedAt !== null && row.lastUsedAt >= cutoff30d) activeKeys30d++;
    }

    let mailboxConfirmed = 0;
    for (const m of allMailboxes) {
      if ((m.confirmedAt !== undefined && m.confirmedAt !== null) || m.lastOtpAt !== null) mailboxConfirmed++;
    }

    let totalClicks = 0;
    let totalSourceClicks = 0;
    for (const row of clickTotals) {
      totalClicks += row.clicks;
      totalSourceClicks += row.sourceClicks;
    }
    let clicks7d = 0;
    let clicks30d = 0;
    for (const row of clickDaily) {
      const slot = clicksByDay.get(row.day);
      if (slot) {
        slot.clicks += row.clicks;
        slot.sourceClicks += row.sourceClicks;
      }
      const total = row.clicks + row.sourceClicks;
      if (row.day >= day7Cutoff) clicks7d += total;
      if (row.day >= day30Cutoff) clicks30d += total;
    }

    const feedbackByCategory = { bug: 0, feature: 0, vtop: 0, other: 0 };
    const buildMap = new Map<string, { buildCode: number | null; appVersion: string | null; open: number; total: number; bugs: number }>();
    for (const fb of feedbackRows) {
      feedbackByCategory[fb.category]++;
      const code = fb.diagnostics?.buildCode ?? null;
      const ver = fb.diagnostics?.appVersion ?? null;
      const key = code !== null ? String(code) : "unknown";
      const cur = buildMap.get(key) ?? { buildCode: code, appVersion: ver, open: 0, total: 0, bugs: 0 };
      cur.total++;
      if (fb.status === "open") cur.open++;
      if (fb.category === "bug" || fb.category === "vtop") cur.bugs++;
      if (!cur.appVersion && ver) cur.appVersion = ver;
      buildMap.set(key, cur);
    }
    const feedbackByBuild = Array.from(buildMap.values())
      .sort((a, b) => (b.buildCode ?? -1) - (a.buildCode ?? -1))
      .slice(0, 12);

    return {
      windowDays,
      summary: {
        totalAccounts: allAccounts.length,
        newAccounts7d,
        newAccounts30d,
        linkedDevices,
        activeLinked7d,
        activeLinked30d,
        activeAccounts7d: activeAccounts7d.size,
        activeAccounts30d: activeAccounts30d.size,
        unlinkedDevices,
        demoDevices,
        fcmDevices,
        fcmRate: linkedDevices > 0 ? Math.round((fcmDevices / linkedDevices) * 100) : 0,
      },
      adoption: {
        totalAccounts: allAccounts.length,
        mailboxSetup: allMailboxes.length,
        mailboxConfirmed,
        hasVault,
        cacheSession,
        hasExtensionKey: extAccounts.size,
        hasMcpKey: mcpAccounts.size,
        totalKeys: allKeys.length,
        activeKeys30d,
      },
      dailySignups: daySlots.map((day) => ({ day, count: signupByDay.get(day) ?? 0 })),
      communityClicks: {
        totalClicks,
        totalSourceClicks,
        last7d: clicks7d,
        last30d: clicks30d,
        daily: daySlots.map((day) => {
          const s = clicksByDay.get(day) ?? { clicks: 0, sourceClicks: 0 };
          return { day, clicks: s.clicks, sourceClicks: s.sourceClicks };
        }),
      },
      feedbackByCategory,
      feedbackByBuild,
    };
  },
});

/** Recent admin audit trail entries, newest first. */
export const auditLog = query({
  args: { limit: v.optional(v.number()) },
  handler: async (ctx, { limit }) => {
    await requireAdmin(ctx);
    const take = Math.max(1, Math.min(MAX_AUDIT_ROWS, Math.trunc(limit ?? 80)));
    const rows = await ctx.db.query("adminAuditLog").withIndex("by_at").order("desc").take(take);
    return rows.map((r) => ({
      id: String(r._id),
      at: r.at,
      actor: r.actor,
      actorName: r.actorName ?? null,
      source: r.source,
      action: r.action,
      target: r.target ?? null,
      summary: r.summary,
      details: r.details ?? null,
    }));
  },
});

// ---- admin actions: Control Panel -----------------------------------------------------------

export const setVersionPolicy = action({
  args: {
    minBuild: nullableNumber,
    latestBuild: nullableNumber,
    latestVersion: nullableString,
    allowOfflineRead: v.optional(v.boolean()),
    playUrl: nullableString,
    sideloadUrl: nullableString,
    noticeId: nullableString,
    note: nullableString,
  },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.config.setVersionPolicy, args);
    await audit(ctx, admin, {
      action: "config.version_policy",
      summary: `Updated version policy (min=${args.minBuild ?? "—"}, latest=${args.latestBuild ?? "—"})`,
    });
    return res;
  },
});

export const setKillSwitch = action({
  args: {
    scope: v.string(),
    mode: v.optional(scopeMode),
    belowPack: nullableNumber,
    channel: v.optional(v.union(packChannel, v.null())),
    belowBuild: nullableNumber,
    title: nullableString,
    message: nullableString,
    noticeId: nullableString,
    expiresAt: nullableNumber,
  },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.config.setKillSwitch, { ...args, preservePackRules: true });
    await audit(ctx, admin, {
      action: "config.kill_switch.set",
      target: args.scope,
      summary: `Set ${args.scope} to ${res.mode ?? "paused"}${args.belowBuild ? ` (<${args.belowBuild})` : ""}`,
    });
    return res;
  },
});

export const clearKillSwitch = action({
  args: { scope: v.string() },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.config.clearKillSwitch, args);
    await audit(ctx, admin, {
      action: "config.kill_switch.clear",
      target: args.scope,
      summary: `Resumed scope ${args.scope}`,
    });
    return res;
  },
});

export const upsertNotice = action({
  args: {
    noticeId: v.optional(v.string()),
    severity,
    title: v.string(),
    shortMessage: v.string(),
    body: v.optional(v.string()),
    belowBuild: nullableNumber,
    minBuild: nullableNumber,
    channels: v.optional(v.union(v.array(channel), v.null())),
    dismissible: v.optional(v.boolean()),
    actionLabel: nullableString,
    actionUrl: nullableString,
    affectedScopes: v.optional(v.array(v.string())),
    startsAt: nullableNumber,
    expiresAt: nullableNumber,
  },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.config.upsertNotice, args);
    await audit(ctx, admin, {
      action: "config.notice.upsert",
      ...(args.noticeId ? { target: args.noticeId } : {}),
      summary: `Saved ${args.severity} notice "${args.title}"${args.startsAt ? " (scheduled)" : ""}`,
    });
    return res;
  },
});

export const removeNotice = action({
  args: { noticeId: v.string() },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.config.removeNotice, args);
    await audit(ctx, admin, {
      action: "config.notice.remove",
      target: args.noticeId,
      summary: `Removed notice ${args.noticeId}`,
    });
    return res;
  },
});

export const setFlag = action({
  args: { key: v.string(), enabled: v.boolean() },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.access.setFlag, args);
    await audit(ctx, admin, {
      action: "access.flag",
      target: args.key,
      summary: `${args.enabled ? "Enabled" : "Disabled"} flag ${args.key}`,
    });
    return res;
  },
});

export const setInviteOnly = action({
  args: {
    enabled: v.boolean(),
    message: v.optional(v.string()),
    discordUrl: v.optional(v.string()),
  },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.access.setInviteOnly, args);
    await audit(ctx, admin, {
      action: "access.invite_only",
      summary: `Updated invite-only gate (enabled=${args.enabled})`,
    });
    return res;
  },
});

export const setDiscordUrl = action({
  args: { url: v.optional(v.string()) },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.access.setDiscordUrl, args);
    await audit(ctx, admin, {
      action: "access.discord_url",
      summary: args.url ? "Updated Discord invite URL" : "Cleared Discord invite URL",
    });
    return res;
  },
});

// ---- admin actions: Invites -----------------------------------------------------------------

export const allowRegnos = action({
  args: { regnos: v.array(v.string()), note: v.optional(v.string()) },
  handler: async (ctx, { regnos, note }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.discord.adminAllow, {
      regnos,
      ...(note !== undefined ? { note } : {}),
      decidedBy: admin.userId,
    });
    await audit(ctx, admin, {
      action: "invites.allow",
      target: regnos.slice(0, 3).join(", "),
      summary: `Allowed ${regnos.length} regno${regnos.length === 1 ? "" : "s"}`,
    });
    return res;
  },
});

export const revokeRegno = action({
  args: { regno: v.string() },
  handler: async (ctx, { regno }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.discord.adminRevoke, { regno, decidedBy: admin.userId });
    await audit(ctx, admin, {
      action: "invites.revoke",
      target: regno.toUpperCase(),
      summary: `Revoked invite for ${regno.toUpperCase()}`,
    });
    return res;
  },
});

export const decideInviteRequest = action({
  args: { requestId: v.string(), decision: v.union(v.literal("approved"), v.literal("denied")) },
  handler: async (ctx, { requestId, decision }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.discord.decideRequest, {
      requestId,
      decision,
      decidedBy: admin.userId,
      syncCard: true,
    });
    await audit(ctx, admin, {
      action: `invites.request.${decision}`,
      target: requestId,
      summary: `${decision === "approved" ? "Approved" : "Denied"} invite request`,
    });
    return res;
  },
});

export const setAutoAccept = action({
  args: {
    guildId: v.optional(v.string()),
    enabled: v.boolean(),
    expiresAt: nullableNumber,
    count: nullableNumber,
  },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const guildId = args.guildId?.trim() || (process.env.DISCORD_GUILD_ID ?? "").trim();
    if (!guildId) return badRequest("No Discord guild is configured (set DISCORD_GUILD_ID or pass guildId).");
    const res = await ctx.runMutation(internal.discord.setAutoAccept, {
      guildId,
      enabled: args.enabled,
      expiresAt: args.expiresAt,
      count: args.count,
      enabledBy: admin.userId,
    });
    await audit(ctx, admin, {
      action: "invites.auto_accept",
      summary: args.enabled ? "Enabled invite auto-accept" : "Disabled invite auto-accept",
    });
    return res;
  },
});

// ---- admin actions: Community CMS -----------------------------------------------------------

export const communityEdit = action({
  args: { change: communityChange },
  handler: async (ctx, { change }): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.community.edit, { change });
  },
});

export const communityAddProject = action({
  args: {
    name: v.string(),
    maker: v.string(),
    description: v.string(),
    kind: communityKind,
    url: v.string(),
    sourceUrl: nullableString,
    sectionId: v.optional(v.string()),
  },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    return ctx.runMutation(internal.community.addDirectProject, {
      ...args,
      makerDiscordId: admin.userId,
    });
  },
});

export const communityUploadIcon = action({
  args: {
    target: v.union(v.object({ project: v.string() }), v.object({ application: v.id("communityApplications") })),
    base64: v.string(),
    tint: nullableString,
  },
  handler: async (ctx, { target, base64, tint }): Promise<{ icon: string }> => {
    await requireAdmin(ctx);
    const bytes = fromBase64(base64.trim());
    if (!bytes || bytes.length === 0) return badRequest("Invalid base64 image data.");
    if (bytes.length > MAX_ICON_BYTES) {
      return badRequest(iconProblem({ size: bytes.length, width: null, height: null }) ?? "The icon is too large.");
    }
    const picture = readPicture(bytes);
    const problem = iconProblem({ size: bytes.length, width: picture?.width ?? null, height: picture?.height ?? null });
    if (problem !== null || picture === null) return badRequest(problem ?? "Invalid picture.");
    let cleanTint: string | null = null;
    if (tint !== undefined && tint !== null && tint.trim() !== "") {
      const t = tint.trim().toLowerCase();
      if (!/^#[0-9a-f]{6}$/.test(t)) return badRequest("Tint must be a 6-digit hex color like #3b82f6.");
      cleanTint = t;
    }
    const hash = (await sha256Hex(bytes)).slice(0, 32);
    // Copy into a standalone ArrayBuffer so Convex v.bytes() receives exact byte range.
    const buffer = bytes.slice().buffer;
    const icon = await ctx.runMutation(internal.community.putIcon, { hash, type: picture.type, bytes: buffer });
    await ctx.runMutation(internal.community.setIcon, { target, icon, tint: cleanTint });
    return { icon };
  },
});

export const communityStartPreview = action({
  args: {},
  handler: async (ctx): Promise<{ code: string }> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.community.startPreview, {});
  },
});

export const communityPublish = action({
  args: { revision: v.number() },
  handler: async (ctx, { revision }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.community.publish, { revision });
    await audit(ctx, admin, {
      action: "community.publish",
      summary: `Published Community page (draft rev ${revision})`,
    });
    return res;
  },
});

export const communityRefreshRanks = action({
  args: {},
  handler: async (ctx): Promise<{ changed: boolean }> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.community.refreshRanksNow, {});
  },
});

export const communityDecideApp = action({
  args: {
    id: v.string(),
    decision: v.union(v.literal("approved"), v.literal("declined")),
    reason: v.optional(v.string()),
  },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.community.decide, args);
    await audit(ctx, admin, {
      action: `community.app.${args.decision}`,
      target: args.id,
      summary: `${args.decision === "approved" ? "Approved" : "Declined"} community application`,
    });
    return res;
  },
});

export const communityEditApp = action({
  args: {
    id: v.string(),
    name: v.string(),
    maker: v.string(),
    description: v.string(),
    url: v.string(),
    sourceUrl: v.string(),
  },
  handler: async (ctx, args): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.community.editApplication, args);
  },
});

/** Grants the configured community maker role to every previously approved project maker. */
export const communityBackfillRoles = action({
  args: {},
  handler: async (ctx): Promise<BackfillRolesResult> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runAction(internal.community.backfillMakerRoles, {});
    if (res.ok) {
      await audit(ctx, admin, {
        action: "community.backfill_roles",
        target: res.roleId,
        summary: `Backfilled community maker role (${res.assigned}/${res.total} assigned${res.failed.length > 0 ? `, ${res.failed.length} failed` : ""})`,
      });
    }
    return res;
  },
});

// ---- admin actions: Feedback ----------------------------------------------------------------

export const feedbackReply = action({
  args: {
    shortId: v.string(),
    body: v.string(),
    status: v.optional(v.union(v.literal("replied"), v.literal("planned"), v.literal("resolved"))),
  },
  handler: async (ctx, { shortId, body, status }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    return ctx.runMutation(internal.feedback.devReply, {
      shortId,
      body,
      actorUserId: admin.userId,
      ...(status ? { status } : {}),
    });
  },
});

export const feedbackSetStatus = action({
  args: {
    shortId: v.string(),
    status: v.union(v.literal("open"), v.literal("planned"), v.literal("resolved")),
  },
  handler: async (ctx, { shortId, status }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    return ctx.runMutation(internal.feedback.devSetStatus, {
      shortId,
      status,
      actorUserId: admin.userId,
    });
  },
});

// ---- admin actions: Releases ----------------------------------------------------------------

export const releasePollPlay = action({
  args: {},
  handler: async (ctx): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runAction(internal.releases.pollPlay, {});
  },
});

export const releasePromote = action({
  args: {
    versionCode: v.number(),
    action: v.union(v.literal("testing"), v.literal("production"), v.literal("widen")),
    rollout: v.optional(v.number()),
  },
  handler: async (ctx, { versionCode, action: promoteAction, rollout }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runAction(internal.releases.promote, {
      versionCode,
      action: promoteAction,
      ...(rollout !== undefined ? { rollout } : {}),
      actorUserId: admin.userId,
    });
    await audit(ctx, admin, {
      action: `releases.${promoteAction}`,
      target: String(versionCode),
      summary: `Play ${promoteAction} for build ${versionCode}${rollout !== undefined ? ` (${Math.round(rollout * 100)}%)` : ""}`,
    });
    return res;
  },
});

export const releaseAnnounce = action({
  args: {
    versionCode: v.number(),
    rolloutFraction: v.optional(v.number()),
    updateOnly: v.optional(v.boolean()),
  },
  handler: async (ctx, { versionCode, rolloutFraction, updateOnly }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runAction(internal.releases.announce, {
      versionCode,
      announcedBy: admin.userId,
      ...(rolloutFraction !== undefined ? { rolloutFraction } : {}),
      ...(updateOnly !== undefined ? { updateOnly } : {}),
    });
    await audit(ctx, admin, {
      action: updateOnly ? "releases.update_announcement" : "releases.announce",
      target: String(versionCode),
      summary: `${updateOnly ? "Updated announcement" : "Announced"} build ${versionCode}`,
    });
    return res;
  },
});

export const releaseSkip = action({
  args: { versionCode: v.number() },
  handler: async (ctx, { versionCode }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.releases.skip, { versionCode });
    await audit(ctx, admin, {
      action: "releases.skip",
      target: String(versionCode),
      summary: `Skipped release watcher for build ${versionCode}`,
    });
    return res;
  },
});

// ---- admin actions: Play Track Matrix & CI --------------------------------------------------

/** Fetches live Google Play release status across all 5 tracks and caches the snapshot. */
export const refreshPlayTracks = action({
  args: {},
  handler: async (ctx): Promise<unknown> => {
    await requireAdmin(ctx);
    const res = await fetchAllPlayTracks();
    if (!res.ok) return res;
    if (!res.configured) {
      await ctx.runMutation(internal.admin.savePlayTrackCache, {
        configured: false,
        highestVersionCode: null,
        productionInReview: null,
        tracks: [],
      });
      return res;
    }
    await ctx.runMutation(internal.admin.savePlayTrackCache, {
      configured: true,
      highestVersionCode: res.highestVersionCode,
      productionInReview: res.productionInReview,
      tracks: res.tracks,
    });
    return res;
  },
});

/** Promotes or widens any Google Play build (even if not registered in Convex's `releases` table). */
export const playPromoteAny = action({
  args: {
    versionCode: v.number(),
    action: v.union(v.literal("testing"), v.literal("production"), v.literal("widen")),
    rollout: v.optional(v.number()),
  },
  handler: async (ctx, { versionCode, action: promoteAction, rollout }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await promotePlayRelease({ versionCode, action: promoteAction, rollout });
    if (!res.ok) return { ok: false, inReview: res.inReview, message: res.error };
    if (!res.configured) return { ok: false, message: "PLAY_SERVICE_ACCOUNT_JSON is not configured on Convex." };

    const pct = `${Math.round(res.rollout * 100)}%`;
    const message =
      promoteAction === "testing"
        ? `Promoted build ${versionCode} to ${res.tracks.join(", ")}.`
        : promoteAction === "widen"
          ? `Widened build ${versionCode} on production to ${pct}.`
          : `Promoted build ${versionCode} to ${res.tracks.join(", ")} (${pct} rollout).`;

    await audit(ctx, admin, {
      action: `play.${promoteAction}`,
      target: String(versionCode),
      summary: message,
    });
    const fresh = await fetchAllPlayTracks();
    if (fresh.ok && fresh.configured) {
      await ctx.runMutation(internal.admin.savePlayTrackCache, {
        configured: true,
        highestVersionCode: fresh.highestVersionCode,
        productionInReview: fresh.productionInReview,
        tracks: fresh.tracks,
      });
    }
    await ctx.scheduler.runAfter(0, internal.releases.pollPlay, {});
    return { ok: true, tracks: res.tracks, rollout: res.rollout, message };
  },
});

/** Halts or resumes an active staged production rollout on Google Play. */
export const playRolloutControl = action({
  args: {
    versionCode: v.number(),
    action: v.union(v.literal("halt"), v.literal("resume")),
  },
  handler: async (ctx, { versionCode, action: ctrlAction }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await haltOrResumePlayRollout({ versionCode, action: ctrlAction });
    if (!res.ok) return { ok: false, inReview: res.inReview, message: res.error };
    if (!res.configured) return { ok: false, message: "PLAY_SERVICE_ACCOUNT_JSON is not configured on Convex." };

    const pct = `${Math.round(res.rollout * 100)}%`;
    const message =
      ctrlAction === "halt"
        ? `Halted production rollout of build ${versionCode} at ${pct}.`
        : `Resumed production rollout of build ${versionCode} at ${pct}.`;

    await audit(ctx, admin, {
      action: `play.${ctrlAction}`,
      target: String(versionCode),
      summary: message,
    });
    const fresh = await fetchAllPlayTracks();
    if (fresh.ok && fresh.configured) {
      await ctx.runMutation(internal.admin.savePlayTrackCache, {
        configured: true,
        highestVersionCode: fresh.highestVersionCode,
        productionInReview: fresh.productionInReview,
        tracks: fresh.tracks,
      });
    }
    return { ok: true, status: res.status, rollout: res.rollout, message };
  },
});

/** Reads recent `android-release.yml` CI runs and `app/module.yaml` version on `main`. */
export const ciStatus = action({
  args: {},
  handler: async (ctx): Promise<unknown> => {
    await requireAdmin(ctx);
    return fetchCiStatus();
  },
});

/** Triggers `android-release.yml` via GitHub Actions `workflow_dispatch`. */
export const ciTriggerRelease = action({
  args: {
    ref: v.optional(v.string()),
    upload: v.boolean(),
    track: v.union(v.literal("internal"), v.literal("testing"), v.literal("production")),
    rollout: v.optional(v.string()),
    testBuild: v.optional(v.boolean()),
    testerNote: v.optional(v.string()),
  },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const res = await triggerReleaseWorkflow(args);
    if (!res.ok) return res;
    if (!res.configured) return res;
    const mode = args.testBuild ? `zero-commit test build -> ${args.track}` : args.upload ? `release -> ${args.track}` : "build-only";
    await audit(ctx, admin, {
      action: "ci.trigger_release",
      target: res.ref,
      summary: `Triggered android-release.yml (${mode}) on ${res.ref}`,
      ...(args.testerNote?.trim() ? { details: args.testerNote.trim() } : {}),
    });
    return res;
  },
});

// ---- admin actions: Accounts Inspector ------------------------------------------------------

export const accountClearSession = action({
  args: { regno: v.string() },
  handler: async (ctx, { regno }): Promise<{ ok: boolean; regno: string }> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.admin.accountClearSessionMut, { regno });
    if (res.ok) {
      if (res.keyHashes.length > 0) {
        await ctx.scheduler.runAfter(0, internal.sessions.evictMcpCache, {
          keyHashes: res.keyHashes,
          regno: res.regno,
        });
      }
      await audit(ctx, admin, {
        action: "account.clear_session",
        target: res.regno,
        summary: `Cleared cached session & evicted MCP cache for ${res.regno}`,
      });
    }
    return { ok: res.ok, regno: res.regno };
  },
});

export const accountUnlinkDevice = action({
  args: { regno: v.string(), deviceId: v.string() },
  handler: async (ctx, { regno, deviceId }): Promise<{ ok: boolean; regno: string }> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.admin.accountUnlinkDeviceMut, { regno, deviceId });
    if (res.ok) {
      await audit(ctx, admin, {
        action: "account.unlink_device",
        target: res.regno,
        summary: `Unlinked device ${res.label ?? deviceId.slice(0, 8)} from ${res.regno}`,
      });
    }
    return { ok: res.ok, regno: res.regno };
  },
});

export const accountRevokeKey = action({
  args: { regno: v.string(), keyId: v.id("accessKeys") },
  handler: async (ctx, { regno, keyId }): Promise<{ ok: boolean; regno: string }> => {
    const admin = await requireAdmin(ctx);
    const res = await ctx.runMutation(internal.admin.accountRevokeKeyMut, { regno, keyId });
    if (res.ok) {
      if (res.keyHash) {
        await ctx.scheduler.runAfter(0, internal.sessions.evictMcpCache, {
          keyHashes: [res.keyHash],
          regno: res.regno,
        });
      }
      await audit(ctx, admin, {
        action: "account.revoke_key",
        target: res.regno,
        summary: `Revoked access key "${res.label ?? "key"}" for ${res.regno}`,
      });
    }
    return { ok: res.ok, regno: res.regno };
  },
});

export const accountSendPush = action({
  args: {
    regno: v.string(),
    deviceId: v.optional(v.string()),
    title: v.optional(v.string()),
    body: v.optional(v.string()),
    open: v.optional(v.string()),
    tag: v.optional(v.string()),
    dataOnly: v.optional(v.boolean()),
  },
  handler: async (
    ctx,
    { regno, deviceId, title, body, open, tag, dataOnly },
  ): Promise<{
    ok: boolean;
    outcome: string;
    sent: number;
    total: number;
    results: Array<{ deviceId: string; label: string | null; outcome: string }>;
  }> => {
    const admin = await requireAdmin(ctx);
    const built = buildNotificationPush({ title, body, open, tag, dataOnly });
    const target = await ctx.runQuery(internal.admin.accountPushTargets, {
      regno,
      ...(deviceId !== undefined ? { deviceId } : {}),
    });
    if (!target) {
      return { ok: false, outcome: "account_not_found", sent: 0, total: 0, results: [] };
    }
    if (target.devices.length === 0) {
      return { ok: false, outcome: deviceId !== undefined ? "device_not_found" : "no_devices", sent: 0, total: 0, results: [] };
    }

    const results: Array<{ deviceId: string; label: string | null; outcome: string }> = [];
    for (const dev of target.devices) {
      if (!dev.token) {
        results.push({ deviceId: dev.deviceId, label: dev.label, outcome: "no_fcm_token" });
        continue;
      }
      const outcome = await sendFcm(dev.token, built.data, built.opts);
      if (outcome === "token_invalid") {
        await ctx.runMutation(internal.push.clearToken, { deviceId: dev.deviceId, token: dev.token });
      }
      results.push({ deviceId: dev.deviceId, label: dev.label, outcome });
    }

    const sent = results.filter((r) => r.outcome === "sent").length;
    const withToken = results.filter((r) => r.outcome !== "no_fcm_token");
    let outcome: string;
    if (results.length === 1) {
      outcome = results[0]!.outcome;
    } else if (withToken.length === 0) {
      outcome = "no_fcm_token";
    } else if (sent === withToken.length) {
      outcome = "sent";
    } else if (sent > 0) {
      outcome = "partial";
    } else if (withToken.some((r) => r.outcome === "off")) {
      outcome = "off";
    } else if (withToken.every((r) => r.outcome === "token_invalid")) {
      outcome = "token_invalid";
    } else {
      outcome = "failed";
    }

    const targetDesc =
      results.length === 1
        ? (results[0]!.label ?? results[0]!.deviceId.slice(0, 8))
        : `${sent}/${withToken.length} phone${withToken.length === 1 ? "" : "s"}`;
    const meta = [
      built.open ? `open=${built.open}` : null,
      built.tag ? `tag=${built.tag}` : null,
      built.dataOnly ? "dataOnly" : null,
    ].filter(Boolean);
    await audit(ctx, admin, {
      action: "account.send_push",
      target: target.regno,
      summary: `Sent push "${built.title}" to ${targetDesc} (${outcome})`,
      details: meta.length > 0 ? `${built.body}\n[${meta.join(", ")}]` : built.body,
    });
    return { ok: sent > 0, outcome, sent, total: withToken.length, results };
  },
});

// ---- admin actions: System Health & Maintenance ---------------------------------------------

async function probeUrl(
  id: string,
  label: string,
  url: string | null,
  acceptAnyHttpStatus = false,
): Promise<{
  id: string;
  label: string;
  configured: boolean;
  ok: boolean;
  status: number | null;
  latencyMs: number | null;
  error: string | null;
}> {
  if (!url) {
    return { id, label, configured: false, ok: false, status: null, latencyMs: null, error: "Not configured" };
  }
  const started = Date.now();
  try {
    const res = await fetch(url, { method: "GET", signal: AbortSignal.timeout(PROBE_TIMEOUT_MS) });
    const latencyMs = Date.now() - started;
    const ok = acceptAnyHttpStatus ? res.status < 500 : res.ok;
    return {
      id,
      label,
      configured: true,
      ok,
      status: res.status,
      latencyMs,
      error: ok ? null : `HTTP ${res.status}`,
    };
  } catch (e) {
    return {
      id,
      label,
      configured: true,
      ok: false,
      status: null,
      latencyMs: Date.now() - started,
      error: e instanceof Error ? e.message : "Request failed",
    };
  }
}

export const probeServices = action({
  args: {},
  handler: async (ctx): Promise<{
    probedAt: number;
    services: Array<{
      id: string;
      label: string;
      configured: boolean;
      ok: boolean;
      status: number | null;
      latencyMs: number | null;
      error: string | null;
    }>;
  }> => {
    await requireAdmin(ctx);
    const engineBase = (process.env.ENGINE_URL ?? "").trim().replace(/\/+$/, "");
    const verifierBase = (process.env.VERIFIER_URL ?? "").trim().replace(/\/+$/, "");
    const proxy = proxyOrigin(process.env.PROXY_URL);
    const vtopProbeUrl = (process.env.VTOP_PROBE_URL ?? "https://vtop.vitap.ac.in/vtop/login").trim();

    const services = await Promise.all([
      probeUrl("engine", "vtop-engine", engineBase ? `${engineBase}/healthz` : null),
      probeUrl("verifier", "vtop-verifier", verifierBase ? `${verifierBase}/healthz` : null),
      probeUrl("proxy", "Proxy Worker", proxy, true),
      probeUrl("vtop", "VIT-AP VTOP", vtopProbeUrl || null, true),
    ]);
    return { probedAt: now(), services };
  },
});

export const runSweep = action({
  args: { kind: v.union(v.literal("fiveMinutes"), v.literal("quarter")) },
  handler: async (ctx, { kind }): Promise<{ ok: true; kind: string }> => {
    const admin = await requireAdmin(ctx);
    if (kind === "fiveMinutes") await ctx.runMutation(internal.sweeps.fiveMinutes, {});
    else await ctx.runMutation(internal.sweeps.quarter, {});
    await audit(ctx, admin, {
      action: "system.sweep",
      target: kind,
      summary: `Ran manual ${kind} sweep`,
    });
    return { ok: true, kind };
  },
});

// ---- Wave 2: Incident Playbooks, Discord Bot Wiring & Deployed Guides -----------------------

/** Applies a notice and its linked scope rules. */
export const applyPlaybook = action({
  args: {
    name: v.string(),
    scopes: v.array(v.string()),
    mode: v.optional(scopeMode),
    belowPack: nullableNumber,
    channel: v.optional(v.union(packChannel, v.null())),
    belowBuild: nullableNumber,
    expiresAt: nullableNumber,
    notice: v.object({
      noticeId: v.string(),
      severity,
      title: v.string(),
      shortMessage: v.string(),
      body: v.optional(v.string()),
      dismissible: v.optional(v.boolean()),
    }),
  },
  handler: async (ctx, args): Promise<{ noticeId: string; scopes: string[] }> => {
    const admin = await requireAdmin(ctx);
    const savedNotice = await ctx.runMutation(internal.config.upsertNotice, {
      noticeId: args.notice.noticeId,
      severity: args.notice.severity,
      title: args.notice.title,
      shortMessage: args.notice.shortMessage,
      body: args.notice.body,
      belowBuild: args.belowBuild,
      dismissible: args.notice.dismissible ?? false,
      affectedScopes: args.scopes,
      expiresAt: args.expiresAt,
    });
    const appliedScopes: string[] = [];
    for (const scope of args.scopes) {
      const ks = await ctx.runMutation(internal.config.setKillSwitch, {
        scope,
        preservePackRules: true,
        mode: args.mode,
        belowPack: args.belowPack,
        channel: args.channel,
        belowBuild: args.belowBuild,
        title: args.notice.title,
        message: args.notice.shortMessage,
        noticeId: savedNotice.id,
        expiresAt: args.expiresAt,
      });
      appliedScopes.push(ks.scope);
    }
    await audit(ctx, admin, {
      action: "playbook.apply",
      target: savedNotice.id,
      summary: `Applied playbook "${args.name}" (${appliedScopes.length} scope${appliedScopes.length === 1 ? "" : "s"})`,
      details: appliedScopes.join(", "),
    });
    return { noticeId: savedNotice.id, scopes: appliedScopes };
  },
});

/** Clears an incident playbook: resumes its kill-switch scopes and removes the linked notice. */
export const clearPlaybook = action({
  args: {
    scopes: v.array(v.string()),
    noticeId: v.optional(v.string()),
  },
  handler: async (ctx, args): Promise<{ clearedScopes: string[]; removedNotice: boolean }> => {
    const admin = await requireAdmin(ctx);
    const clearedScopes: string[] = [];
    for (const scope of args.scopes) {
      const res = await ctx.runMutation(internal.config.clearKillSwitch, { scope });
      if (res.cleared) clearedScopes.push(scope);
    }
    let removedNotice = false;
    if (args.noticeId?.trim()) {
      const res = await ctx.runMutation(internal.config.removeNotice, { noticeId: args.noticeId.trim() });
      removedNotice = res.removed;
    }
    await audit(ctx, admin, {
      action: "playbook.clear",
      ...(args.noticeId ? { target: args.noticeId } : {}),
      summary: `Cleared playbook (${clearedScopes.length} scope${clearedScopes.length === 1 ? "" : "s"}${removedNotice ? " + notice" : ""})`,
    });
    return { clearedScopes, removedNotice };
  },
});

/** Live Discord bot channel & role wiring for the configured guild. */
export const discordConfig = query({
  args: {},
  handler: async (ctx) => {
    await requireAdmin(ctx);
    const { guildId, config } = await resolveGuild(ctx);
    const envSnowflake = (key: string) => {
      const val = (process.env[key] ?? "").trim();
      return isDiscordSnowflake(val) ? val : null;
    };
    return {
      botConfigured: Boolean((process.env.DISCORD_BOT_TOKEN ?? "").trim()),
      guildId,
      envGuildId: (process.env.DISCORD_GUILD_ID ?? "").trim() || null,
      requestChannelIds: config?.requestChannelIds ?? [],
      reviewChannelId: config?.reviewChannelId ?? null,
      updatesChannelId: config?.updatesChannelId ?? null,
      updatesRoleId: config?.updatesRoleId ?? null,
      feedbackChannelId: config?.feedbackChannelId ?? null,
      communityChannelId: config?.communityChannelId ?? null,
      communityRoleId: config?.communityRoleId ?? null,
      envFallbacks: {
        updatesChannelId: envSnowflake("DISCORD_UPDATES_CHANNEL_ID"),
        updatesRoleId: envSnowflake("DISCORD_UPDATES_ROLE_ID"),
        feedbackChannelId: envSnowflake("DISCORD_FEEDBACK_CHANNEL_ID"),
        communityRoleId: envSnowflake("DISCORD_COMMUNITY_ROLE_ID"),
      },
      updatedAt: config?.updatedAt ?? null,
    };
  },
});

function cleanSnowflakeOrUndefined(raw: string | null | undefined, label: string): string | undefined {
  if (raw == null) return undefined;
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  if (!isDiscordSnowflake(trimmed)) badRequest(`${label} must be a valid Discord channel/role ID (17-20 digits).`);
  return trimmed;
}

export const setDiscordConfigMut = internalMutation({
  args: {
    guildId: v.string(),
    requestChannelIds: v.optional(v.array(v.string())),
    reviewChannelId: nullableString,
    updatesChannelId: nullableString,
    updatesRoleId: nullableString,
    feedbackChannelId: nullableString,
    communityChannelId: nullableString,
    communityRoleId: nullableString,
  },
  handler: async (ctx, args) => {
    if (!isDiscordSnowflake(args.guildId)) badRequest("guildId must be a valid Discord guild ID.");
    const at = now();
    const existing = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", args.guildId))
      .unique();

    let requestChannelIds = existing?.requestChannelIds ?? [];
    if (args.requestChannelIds !== undefined) {
      const deduped: string[] = [];
      for (const raw of args.requestChannelIds) {
        const clean = raw.trim();
        if (!clean) continue;
        if (!isDiscordSnowflake(clean)) badRequest(`Invalid request channel ID: ${clean}`);
        if (!deduped.includes(clean)) deduped.push(clean);
      }
      if (deduped.length > 20) badRequest("At most 20 request channels are allowed.");
      requestChannelIds = deduped;
    }

    const resolveOpt = (val: string | null | undefined, current: string | undefined, label: string): string | undefined =>
      val === undefined ? current : cleanSnowflakeOrUndefined(val, label);

    const next = {
      guildId: args.guildId,
      requestChannelIds,
      reviewChannelId: resolveOpt(args.reviewChannelId, existing?.reviewChannelId, "reviewChannelId"),
      updatesChannelId: resolveOpt(args.updatesChannelId, existing?.updatesChannelId, "updatesChannelId"),
      updatesRoleId: resolveOpt(args.updatesRoleId, existing?.updatesRoleId, "updatesRoleId"),
      feedbackChannelId: resolveOpt(args.feedbackChannelId, existing?.feedbackChannelId, "feedbackChannelId"),
      communityChannelId: resolveOpt(args.communityChannelId, existing?.communityChannelId, "communityChannelId"),
      communityRoleId: resolveOpt(args.communityRoleId, existing?.communityRoleId, "communityRoleId"),
      updatedAt: at,
    };

    if (existing) {
      await ctx.db.patch(existing._id, next);
    } else {
      await ctx.db.insert("discordConfig", next);
    }
    return {
      guildId: next.guildId,
      requestChannelIds: next.requestChannelIds,
      reviewChannelId: next.reviewChannelId ?? null,
      updatesChannelId: next.updatesChannelId ?? null,
      updatesRoleId: next.updatesRoleId ?? null,
      feedbackChannelId: next.feedbackChannelId ?? null,
      communityChannelId: next.communityChannelId ?? null,
      communityRoleId: next.communityRoleId ?? null,
      updatedAt: at,
    };
  },
});

export const setDiscordConfig = action({
  args: {
    guildId: v.optional(v.string()),
    requestChannelIds: v.optional(v.array(v.string())),
    reviewChannelId: nullableString,
    updatesChannelId: nullableString,
    updatesRoleId: nullableString,
    feedbackChannelId: nullableString,
    communityChannelId: nullableString,
    communityRoleId: nullableString,
  },
  handler: async (ctx, args): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    const guildId = args.guildId?.trim() || (process.env.DISCORD_GUILD_ID ?? "").trim();
    if (!guildId) return badRequest("No Discord guild ID configured (set DISCORD_GUILD_ID or pass guildId).");
    const res = await ctx.runMutation(internal.admin.setDiscordConfigMut, { ...args, guildId });
    await audit(ctx, admin, {
      action: "discord.config",
      target: guildId,
      summary: `Updated Discord channel/role wiring for guild ${guildId}`,
    });
    return res;
  },
});

/** Posts the student Invite Request panel or Community "Add your project" panel directly to a Discord channel. */
export const postDiscordPanel = action({
  args: {
    kind: v.union(v.literal("invite"), v.literal("community")),
    channelId: v.string(),
    enableInviteRequests: v.optional(v.boolean()),
  },
  handler: async (ctx, { kind, channelId, enableInviteRequests }): Promise<{ ok: boolean; messageId?: string; error?: string }> => {
    const admin = await requireAdmin(ctx);
    const target = channelId.trim();
    if (!isDiscordSnowflake(target)) return badRequest("channelId must be a valid Discord channel ID (17-20 digits).");
    if (!(process.env.DISCORD_BOT_TOKEN ?? "").trim()) {
      return { ok: false, error: "DISCORD_BOT_TOKEN is not configured on Convex." };
    }
    const payload = kind === "invite" ? panelMessage() : addPost();
    const posted = await postChannelMessage(target, payload);
    if (!posted.ok) return { ok: false, error: posted.error };

    if (kind === "invite" && enableInviteRequests !== false) {
      const guildId = (process.env.DISCORD_GUILD_ID ?? "").trim();
      if (isDiscordSnowflake(guildId)) {
        await ctx.runMutation(internal.discord.addRequestChannel, { guildId, channelId: target });
      }
    }
    await audit(ctx, admin, {
      action: `discord.post_panel.${kind}`,
      target,
      summary: `Posted ${kind} panel to channel ${target}`,
    });
    return { ok: true, messageId: posted.messageId };
  },
});

/** Deployed read-only `guides/updates.json` & `guides/forwarding.json` payloads served to phones. */
export const guides = query({
  args: {},
  handler: async (ctx) => {
    await requireAdmin(ctx);
    return {
      updates: updatesJson,
      forwarding: forwardingJson,
    };
  },
});

// ---- Script packs -------------------------------------------------------------------------

function unhealthy(health: NonNullable<Doc<"devices">["pack"]>["health"]) {
  return health === "rolled_back" || health === "safe_mode";
}

function matchesCohort(row: ReturnType<typeof accountPacks>, filter?: PackChannel | "pinned" | "unhealthy") {
  if (filter === "pinned") return row.packPin !== null;
  if (filter === "unhealthy") return !!row.activePack && unhealthy(row.activePack.health);
  return !filter || row.packChannel === filter;
}

function channelStats(active: ScriptPackConfig | undefined) {
  return {
    active: active ?? null, cohortCount: 0, deviceCount: 0, confirmedCount: 0, pendingCount: 0,
    rolledBackCount: 0, safeModeCount: 0, rollbacks24h: 0,
    bySha: [] as Array<{ sha256: string; version: number; count: number; confirmed: number; unhealthy: number }>,
  };
}

type PackError = Doc<"packErrors">;

function packErrorAlerts(errors: PackError[], at: number) {
  const groups = new Map<string, {
    kind: "vtop_parse_spike" | "script_crash_spike";
    channel: PackChannel; entry: string; sha256: string; version: number;
    installs: Set<string>; messages: Map<string, number>; totalHits: number; lastAt: number;
  }>();
  for (const error of errors) {
    const { channel, entry, sha256, version, message, count } = error;
    const parse = error.phase === "parse" && error.errorKind === "parse_error";
    if (error.at < at - (parse ? 900 : 3600)) continue;
    const kind = parse ? "vtop_parse_spike" : "script_crash_spike";
    const key = JSON.stringify([kind, channel, entry, sha256]);
    let group = groups.get(key);
    if (!group) {
      group = { kind, channel, entry, sha256, version, installs: new Set(), messages: new Map(), totalHits: 0, lastAt: error.at };
      groups.set(key, group);
    }
    group.installs.add(error.installHash ?? error.deviceId);
    group.messages.set(message, (group.messages.get(message) ?? 0) + count);
    group.totalHits += count;
    group.lastAt = Math.max(group.lastAt, error.at);
  }
  const alerts = [];
  for (const { installs, messages, ...group } of groups.values()) {
    if (installs.size < 3) continue;
    const topMessage = [...messages].sort((a, b) => b[1] - a[1])[0][0];
    alerts.push({ ...group, uniqueInstalls: installs.size, topMessage });
  }
  return alerts.sort((a, b) => b.lastAt - a.lastAt);
}

export const scriptPacksOverview = query({
  args: {},
  handler: async (ctx) => {
    await requireAdmin(ctx);
    const at = now();
    const [config, accounts, linked, anonymous, events, errors] = await Promise.all([
      versionPolicyRow(ctx),
      ctx.db.query("accounts").collect(),
      ctx.db.query("devices").withIndex("by_packSha", (q) => q.gt("pack.sha256", undefined))
        .filter((q) => q.neq(q.field("accountId"), undefined)).collect(),
      ctx.db.query("packInstalls").withIndex("by_account", (q) => q.eq("accountId", undefined)).collect(),
      ctx.db.query("packRollbacks").withIndex("by_at", (q) => q.gte("at", at - DAY_SECS).lte("at", at)).collect(),
      ctx.db.query("packErrors").withIndex("by_at", (q) => q.gte("at", at - DAY_SECS).lte("at", at)).collect(),
    ]);
    const packs = packsOf(config);
    const channels = {
      stable: channelStats(packs.stable), preview: channelStats(packs.preview), dev: channelStats(packs.dev),
    };
    for (const account of accounts) channels[account.packChannel ?? "stable"].cohortCount++;
    const hashes = new Map<string, ReturnType<typeof channelStats>["bySha"][number]>();
    let totalUnhealthyDevices = 0;
    let quarantinedDevices = 0;
    for (const { pack } of [...linked, ...anonymous]) {
      if (!pack) continue;
      if (pack.quarantined?.length) quarantinedDevices++;
      const { channel, sha256, version, health } = pack;
      const stats = channels[channel];
      stats.deviceCount++;
      const key = `${channel}:${sha256}`;
      let hash = hashes.get(key);
      if (!hash) {
        hash = { sha256, version, count: 0, confirmed: 0, unhealthy: 0 };
        hashes.set(key, hash);
        stats.bySha.push(hash);
      }
      hash.count++;
      if (health === "confirmed") {
        stats.confirmedCount++;
        hash.confirmed++;
      } else if (health === "pending") stats.pendingCount++;
      else {
        if (health === "rolled_back") stats.rolledBackCount++;
        else stats.safeModeCount++;
        hash.unhealthy++;
        totalUnhealthyDevices++;
      }
    }
    const alerts = [];
    const autoFrozen = [];
    for (const channel of PACK_CHANNELS) {
      const stats = channels[channel];
      stats.bySha.sort((a, b) => b.count - a.count);
      const recent = events.filter((event) => event.channel === channel);
      stats.rollbacks24h = recent.length;
      const active = stats.active;
      if (!active) continue;
      // An incident with a superseded archive must not flag its replacement.
      const sha256 = active.archiveSha256;
      if (active.autoFrozenAt != null && active.autoFreezeReason != null) {
        autoFrozen.push({ channel, version: active.version, sha256, reason: active.autoFreezeReason, frozenAt: active.autoFrozenAt });
      }
      const failures = recent.filter((event) => event.fromSha256 === sha256);
      const rollbacks = failures.length;
      const devices = hashes.get(`${channel}:${sha256}`)?.count ?? 0;
      const ratePct = devices ? (rollbacks / devices) * 100 : 0;
      if (rollbacks >= 3 || (devices >= 5 && ratePct > 3)) {
        const reasons = new Map<string, number>();
        for (const { reason } of failures) reasons.set(reason, (reasons.get(reason) ?? 0) + 1);
        const topReason = [...reasons].sort((a, b) => b[1] - a[1])[0][0];
        alerts.push({ channel, version: active.version, sha256, rollbacks, devices, ratePct, topReason });
      }
    }
    return {
      channels, totalReportedDevices: linked.length + anonymous.length,
      anonymousReportedDevices: anonymous.length, totalUnhealthyDevices, alerts,
      totalErrors24h: errors.reduce((total, error) => total + error.count, 0),
      quarantinedDevices, autoFrozen, errorAlerts: packErrorAlerts(errors, at),
    };
  },
});

const packListArgs = { channel: v.optional(packChannel), limit: v.optional(v.number()) };

export const scriptPackHistory = query({
  args: packListArgs,
  handler: async (ctx, { channel, limit }) => {
    await requireAdmin(ctx);
    const rows = ctx.db.query("scriptPackHistory").withIndex("by_publishedAt").order("desc");
    const items = await (channel ? rows.filter((q) => q.eq(q.field("channel"), channel)) : rows)
      .take(Math.max(1, Math.min(200, Math.trunc(limit ?? 50))));
    return {
      items: items.map(({ _id, _creationTime, ...pack }) => ({
        id: _id, ...pack, notes: pack.notes ?? null, contentSha256: pack.contentSha256 ?? null, pinnedSha256: pack.pinnedSha256 ?? null,
      })),
    };
  },
});

export const scriptPackRollbacks = query({
  args: packListArgs,
  handler: async (ctx, { channel, limit }) => {
    await requireAdmin(ctx);
    const rows = ctx.db.query("packRollbacks");
    const recent = channel ? rows.withIndex("by_channel_at", (q) => q.eq("channel", channel)) : rows.withIndex("by_at");
    const entries = await recent.order("desc").take(Math.max(1, Math.min(500, Math.trunc(limit ?? 100))));
    const groups = new Map<string, {
      channel: PackChannel; fromVersion: number; fromSha256: string; reason: string; count: number; lastAt: number;
    }>();
    const events = entries.map(({ _id, _creationTime, accountId, expiresAt, ...event }) => {
      const { channel, fromVersion, fromSha256, reason, at } = event;
      const key = JSON.stringify([channel, fromVersion, fromSha256, reason]);
      const group = groups.get(key);
      if (group) group.count++;
      else groups.set(key, { channel, fromVersion, fromSha256, reason, count: 1, lastAt: at });
      return { id: _id, ...event, regno: event.regno ?? null, installHash: event.installHash ?? null };
    });
    return { groups: [...groups.values()].sort((a, b) => b.count - a.count), events };
  },
});

export const scriptPackErrors = query({
  args: { ...packListArgs, entry: v.optional(v.string()), sha256: v.optional(v.string()), phase: v.optional(packErrorPhase) },
  handler: async (ctx, { channel, entry, sha256, phase, limit }) => {
    await requireAdmin(ctx);
    const rows = ctx.db.query("packErrors");
    const hash = sha256 === undefined ? undefined : cleanPackHash(sha256);
    let recent = hash !== undefined ? rows.withIndex("by_sha_at", (q) => q.eq("sha256", hash))
      : channel ? rows.withIndex("by_channel_at", (q) => q.eq("channel", channel)) : rows.withIndex("by_at");
    if (hash && channel) recent = recent.filter((q) => q.eq(q.field("channel"), channel));
    if (entry !== undefined) recent = recent.filter((q) => q.eq(q.field("entry"), entry.trim()));
    if (phase) recent = recent.filter((q) => q.eq(q.field("phase"), phase));
    const entries = await recent.order("desc").take(Math.max(1, Math.min(500, Math.trunc(limit ?? 100))));
    const groups = new Map<string, Pick<PackError, "channel" | "version" | "sha256" | "entry" | "phase" | "errorKind" | "message"> & {
      installs: Set<string>; quarantined: Set<string>; totalHits: number; lastAt: number;
    }>();
    const events = entries.map(({ _id, _creationTime, accountId, expiresAt, ...event }) => {
      const { channel, version, sha256, entry, phase, errorKind, message } = event;
      const fields = { channel, version, sha256, entry, phase, errorKind, message };
      const key = JSON.stringify(fields);
      let group = groups.get(key);
      if (!group) {
        group = { ...fields, installs: new Set(), quarantined: new Set(), totalHits: 0, lastAt: event.at };
        groups.set(key, group);
      }
      const install = event.installHash ?? event.deviceId;
      group.installs.add(install);
      if (event.quarantined) group.quarantined.add(install);
      group.totalHits += event.count;
      return { id: _id, ...event, regno: event.regno ?? null, installHash: event.installHash ?? null };
    });
    return {
      groups: [...groups.values()].map(({ installs, quarantined, ...group }) => ({
        ...group, uniqueInstalls: installs.size, quarantinedCount: quarantined.size,
      })).sort((a, b) => b.totalHits - a.totalHits),
      events,
    };
  },
});

export const scriptPackCohorts = query({
  args: {
    channel: v.optional(v.union(packChannel, v.literal("pinned"))),
    search: v.optional(v.string()),
    limit: v.optional(v.number()),
  },
  handler: async (ctx, { channel, search, limit }) => {
    await requireAdmin(ctx);
    const prefix = search?.trim().toLowerCase() ?? "";
    const rows = ctx.db.query("accounts");
    const accounts = channel === "preview" || channel === "dev"
      ? rows.withIndex("by_packChannel", (q) => q.eq("packChannel", channel))
      : rows.withIndex("by_regno");
    const take = Math.max(1, Math.min(500, Math.trunc(limit ?? 100)));
    const matched = [];
    for await (const row of accounts) {
      if (!matchesCohort(accountPacks(row), channel)) continue;
      if (!row.regno.toLowerCase().startsWith(prefix) && !row.activePack?.sha256.startsWith(prefix)) continue;
      matched.push(row);
      if (matched.length >= take) break;
    }
    const items = await Promise.all(matched.map(async (account) => {
      const devices = await ctx.db.query("devices").withIndex("by_account", (q) => q.eq("accountId", account._id)).collect();
      return { regno: account.regno, ...accountPacks(account), deviceCount: devices.length };
    }));
    return { items };
  },
});

async function verifyPackSignature(pack: ScriptPackConfig, keyId: string) {
  const raw = process.env.PACK_PUBLIC_KEYS;
  if (!raw) return;
  const entry = parseObject(raw)?.[keyId];
  if (!entry || typeof entry !== "object" || !("channels" in entry) || !Array.isArray(entry.channels) ||
      !entry.channels.includes(pack.channel) || !("pubkeyB64" in entry) || typeof entry.pubkeyB64 !== "string") {
    return badRequest("No pack signing key allowed for this channel.");
  }
  const bytes = fromBase64(entry.pubkeyB64);
  const signature = fromBase64(pack.signatureB64);
  if (!bytes || bytes.length !== 32 || !signature) return badRequest("Invalid pack key or signature.");
  const key = await crypto.subtle.importKey("raw", new Uint8Array(bytes), "Ed25519", false, ["verify"]);
  if (!await crypto.subtle.verify("Ed25519", key, new Uint8Array(signature), new TextEncoder().encode(pack.manifestJson))) {
    badRequest("Invalid pack signature.");
  }
}

const publishArgs = { ...scriptPack.fields, notes: nullableString };
const rolloutArgs = { channel: packChannel, rolloutPct: v.number() };
const rollbackArgs = {
  channel: packChannel, targetHistoryId: nullableString, clear: v.optional(v.boolean()), note: v.optional(v.string()),
};

export const presignScriptPackUpload = action({
  args: { archiveSha256: v.string(), archiveBytes: v.number() },
  handler: async (ctx, args) => {
    const admin = await requireAdmin(ctx);
    const upload = await presignPackUpload(args, new Date());
    if (!upload) return { configured: false as const };
    await audit(ctx, admin, {
      action: "script_pack.presign_upload",
      target: upload.objectKey,
      summary: `Issued a script pack upload URL for ${args.archiveBytes} bytes`,
    });
    return { configured: true as const, ...upload };
  },
});

export const publishScriptPack = action({
  args: publishArgs,
  handler: async (ctx, { notes, ...args }): Promise<{ ok: true; channel: PackChannel; version: number; archiveSha256: string }> => {
    await requireAdmin(ctx);
    const pack = cleanScriptPack(args);
    delete pack.autoFrozenAt;
    delete pack.autoFreezeReason;
    const { keyId } = JSON.parse(pack.manifestJson) as { keyId: string };
    await verifyPackSignature(pack, keyId);
    await ctx.runMutation(internal.admin.publishPack, { ...pack, notes, keyId });
    return { ok: true, channel: pack.channel, version: pack.version, archiveSha256: pack.archiveSha256 };
  },
});

/**
 * Signs, uploads and publishes a dev pack in one step, from `mise run pack-publish-dev`
 * (`bunx convex run`). Only dev: `PACK_DEV_SIGNING_KEY` holds a key the phones trust for dev
 * builds, while stable and preview packs stay signed offline.
 */
export const publishDevPack = internalAction({
  args: {
    archiveB64: v.string(), packId: v.string(), version: v.number(), api: v.number(), minEngine: v.number(),
    rolloutPct: v.number(), notes: nullableString,
  },
  handler: async (ctx, { archiveB64, notes, rolloutPct, ...fields }): Promise<{ ok: true; version: number; archiveSha256: string; url: string }> => {
    const pkcs8 = process.env.PACK_DEV_SIGNING_KEY;
    const keyId = process.env.PACK_DEV_KEY_ID?.trim() || "dev-k1";
    if (!pkcs8) return badRequest("Set PACK_DEV_SIGNING_KEY to publish dev packs from here.");
    const archive = fromBase64(archiveB64);
    if (!archive?.length) return badRequest("Invalid archiveB64.");
    const archiveSha256 = await sha256Hex(archive);
    const upload = await presignPackUpload({ archiveSha256, archiveBytes: archive.length }, new Date());
    if (!upload) return badRequest("The pack bucket is not configured.");
    const manifestJson = devManifest({ ...fields, archiveSha256, archiveBytes: archive.length }, keyId, now() * 1000);
    const signatureB64 = await signManifest(pkcs8, manifestJson) ?? badRequest("PACK_DEV_SIGNING_KEY is not a base64 PKCS#8 Ed25519 key.");
    const pack = cleanScriptPack({
      channel: "dev", version: fields.version, api: fields.api, minEngine: fields.minEngine, archiveSha256, archiveBytes: archive.length,
      url: upload.publicUrl, manifestJson, signatureB64, rolloutPct,
    });
    // Before the upload, so a key the phones won't trust never reaches the bucket.
    await verifyPackSignature(pack, keyId);
    const put = await fetch(upload.uploadUrl, { method: "PUT", headers: upload.headers, body: new Uint8Array(archive) });
    if (!put.ok) return badRequest(`Pack upload failed (HTTP ${put.status}).`);
    await ctx.runMutation(internal.admin.publishPack, { ...pack, notes, keyId, by: { userId: "convex-run", username: "pack-publish-dev" } });
    return { ok: true, version: pack.version, archiveSha256, url: pack.url };
  },
});

// Nested config and audit writes share the history mutation's transaction.
export const publishPack = internalMutation({
  // `by`: the publisher when no admin is signed in, as for `publishDevPack`.
  args: { ...publishArgs, keyId: v.string(), by: v.optional(v.object({ userId: v.string(), username: v.string() })) },
  handler: async (ctx, { notes, keyId, by, ...pack }): Promise<void> => {
    const admin = by ?? await requireAdmin(ctx);
    const { channel, version, archiveSha256 } = pack;
    const previous = await activeHistory(ctx, channel);
    if (previous) await ctx.db.patch(previous._id, { status: "superseded" });
    await ctx.runMutation(internal.config.setScriptPack, pack);
    await ctx.db.insert("scriptPackHistory", {
      ...pack, keyId, status: "active",
      notes: cleanText(notes, LIMITS.note, "notes"), publishedAt: now(), publishedBy: admin.userId,
    });
    await audit(ctx, admin, {
      action: "script_pack.publish", target: channel, summary: `Published ${channel} v${version} at ${pack.rolloutPct}%`, details: archiveSha256,
    });
  },
});

export const setScriptPackRollout = action({
  args: rolloutArgs,
  handler: async (ctx, args): Promise<{ ok: true; channel: PackChannel; rolloutPct: number }> => {
    await requireAdmin(ctx);
    await ctx.runMutation(internal.admin.changeRollout, args);
    return { ok: true, ...args };
  },
});

export const changeRollout = internalMutation({
  args: rolloutArgs,
  handler: async (ctx, { channel, rolloutPct }): Promise<void> => {
    const admin = await requireAdmin(ctx);
    packInteger(rolloutPct, "rolloutPct", 0, 100);
    const pack = packsOf(await versionPolicyRow(ctx))[channel];
    if (!pack) return badRequest("No active pack on this channel.");
    await ctx.runMutation(internal.config.setScriptPack, { ...pack, rolloutPct });
    await audit(ctx, admin, {
      action: "script_pack.rollout", target: channel, summary: `Changed ${channel} v${pack.version} rollout to ${rolloutPct}%`,
    });
  },
});

type RollbackResult = { ok: true; channel: PackChannel; action: "reverted" | "cleared"; version: number | null };

export const rollbackScriptPack = action({
  args: rollbackArgs,
  handler: async (ctx, args): Promise<RollbackResult> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.admin.revertPack, args);
  },
});

export const revertPack = internalMutation({
  args: rollbackArgs,
  handler: async (ctx, { channel, targetHistoryId, clear, note }): Promise<RollbackResult> => {
    const admin = await requireAdmin(ctx);
    if (clear && targetHistoryId != null) return badRequest("Choose either a target or clear.");
    const current = await activeHistory(ctx, channel);
    if (current) await ctx.db.patch(current._id, { status: "rolled_back" });
    let version = null;
    if (targetHistoryId != null) {
      const id = ctx.db.normalizeId("scriptPackHistory", targetHistoryId);
      const target = id && await ctx.db.get(id);
      if (!target || target.channel !== channel || id === current?._id) return badRequest("Invalid rollback target for this channel.");
      const { _id, _creationTime, status, notes, publishedBy, publishedAt, keyId, ...pack } = target;
      await ctx.runMutation(internal.config.setScriptPack, pack);
      await ctx.db.patch(_id, { status: "active" });
      version = pack.version;
    } else {
      await ctx.runMutation(internal.config.clearScriptPack, { channel });
    }
    await audit(ctx, admin, {
      action: "script_pack.rollback", target: channel,
      summary: version === null ? `Cleared ${channel}` : `Reverted ${channel} to v${version}`,
      details: cleanText(note, LIMITS.note, "note") ?? undefined,
    });
    return { ok: true, channel, action: version === null ? "cleared" : "reverted", version };
  },
});

const cohortArgs = { regnos: v.array(v.string()), channel: packChannel };
type CohortResult = { ok: true; updated: number; missing: string[]; channel: PackChannel };

export const setAccountPackChannel = action({
  args: cohortArgs,
  handler: async (ctx, args): Promise<CohortResult> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.admin.changeCohort, args);
  },
});

export const changeCohort = internalMutation({
  args: cohortArgs,
  handler: async (ctx, { regnos, channel }): Promise<CohortResult> => {
    const admin = await requireAdmin(ctx);
    const normalized = [...new Set(regnos.map(accountId).filter(Boolean))];
    const missing = [];
    let updated = 0;
    for (const regno of normalized) {
      const account = await accountByRegno(ctx, regno);
      if (!account) missing.push(regno);
      else {
        await ctx.db.patch(account._id, { packChannel: channel, updatedAt: now() });
        updated++;
      }
    }
    await audit(ctx, admin, {
      action: "account.pack_channel", target: channel, summary: `Assigned ${updated} accounts to ${channel}`, details: normalized.join(", "),
    });
    return { ok: true, updated, missing, channel };
  },
});

const pinArgs = { channel: packChannel, version: v.number(), sha256: v.string(), note: v.optional(v.string()) };
type PinResult = { ok: true; regno: string };

export const setAccountPackPin = action({
  args: { regno: v.string(), ...pinArgs },
  handler: async (ctx, { regno, ...pin }): Promise<PinResult> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.admin.changePin, { regno, pin });
  },
});

export const clearAccountPackPin = action({
  args: { regno: v.string() },
  handler: async (ctx, { regno }): Promise<PinResult> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.admin.changePin, { regno, pin: null });
  },
});

export const changePin = internalMutation({
  args: { regno: v.string(), pin: v.union(v.object(pinArgs), v.null()) },
  handler: async (ctx, args): Promise<PinResult> => {
    const admin = await requireAdmin(ctx);
    const regno = accountId(args.regno);
    const account = await accountByRegno(ctx, regno);
    if (!account) return badRequest("Account not found.");
    const pin = args.pin;
    const at = now();
    const packPin = pin && {
      channel: pin.channel, version: packInteger(pin.version, "version"), sha256: cleanPackHash(pin.sha256),
      note: cleanText(pin.note, LIMITS.note, "note"), setAt: at, setBy: admin.userId,
    };
    await ctx.db.patch(account._id, { packPin, updatedAt: at });
    await audit(ctx, admin, {
      action: pin ? "account.pack_pin.set" : "account.pack_pin.clear", target: regno,
      summary: pin ? `Pinned ${regno} to ${pin.channel} v${pin.version}` : `Cleared pack pin for ${regno}`,
      details: packPin?.sha256,
    });
    return { ok: true, regno };
  },
});
