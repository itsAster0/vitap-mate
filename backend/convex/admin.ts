// Admin Web Dashboard API: live Convex queries and action wrappers behind `requireAdmin`.
//
// Every public function here requires an ES256 admin JWT (`kind: "admin"`, `sub === DISCORD_ADMIN_USER_ID`)
// minted through Discord OAuth (`/admin/auth/login` -> `/admin/auth/callback` -> `/admin/auth/exchange`).
// Actions delegate to the same internal mutations/actions used by the Discord bot so Discord panels,
// review cards, student DMs, and push notifications remain in sync.

import { v } from "convex/values";
import { internal } from "./_generated/api";
import type { Id } from "./_generated/dataModel";
import { type QueryCtx, action, internalMutation, query } from "./_generated/server";
import { change as communityChange, pageOf, voteCounts } from "./community";
import { INVITE_ONLY_FLAG, readAccessFlagsSnapshot } from "./lib/access";
import { ADMIN_CODE_TTL_SECS, requireAdmin } from "./lib/adminAuth";
import { fromBase64 } from "./lib/base64";
import { KNOWN_GLOBAL_SCOPES, KNOWN_PAGE_SCOPES, readPublicClientConfig } from "./lib/clientConfig";
import { istDay, unpublished } from "./lib/community";
import { sha256Hex } from "./lib/crypto";
import { resolveAutoAccept } from "./lib/discordControl";
import { badRequest } from "./lib/errors";
import { MAX_ICON_BYTES, iconProblem, readPicture } from "./lib/image";
import { accountId, now } from "./lib/util";
import { communityKind, feedbackStatus } from "./schema";

const nullableNumber = v.optional(v.union(v.number(), v.null()));
const nullableString = v.optional(v.union(v.string(), v.null()));
const severity = v.union(v.literal("info"), v.literal("warning"), v.literal("danger"));
const channel = v.union(v.literal("play"), v.literal("sideload"), v.literal("debug"));

const FEEDBACK_STATUSES = ["open", "replied", "planned", "resolved"] as const;
const MAX_ADMIN_INVITES = 200;
const MAX_ADMIN_FEEDBACK = 100;
const MAX_ADMIN_RELEASES = 30;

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
    const [config, flags, inviteFlagRow, accounts, devices, invites, pendingInvites, openFeedback, pendingApps, pendingReleases, latestRelease] =
      await Promise.all([
        readPublicClientConfig(ctx),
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
  args: { search: v.optional(v.string()), lookupRegno: v.optional(v.string()) },
  handler: async (ctx, { search, lookupRegno }) => {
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
      invites: filtered.slice(0, MAX_ADMIN_INVITES).map((row) => ({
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
    const [draftRow, liveRow, counts, clickTotals, clickDaily30, pendingApps, approvedApps, declinedApps] = await Promise.all([
      ctx.db
        .query("communityPages")
        .withIndex("by_key", (q) => q.eq("key", "draft"))
        .unique(),
      ctx.db
        .query("communityPages")
        .withIndex("by_key", (q) => q.eq("key", "live"))
        .unique(),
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
        .query("communityApplications")
        .withIndex("by_status_decidedAt", (q) => q.eq("status", "declined"))
        .order("desc")
        .take(10),
    ]);

    const draft = pageOf(draftRow ?? liveRow);
    const live = pageOf(liveRow);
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

    const formatApp = (a: (typeof pendingApps)[number]) => ({
      id: String(a._id),
      discordUserId: a.discordUserId,
      discordUsername: a.discordUsername,
      projectId: a.projectId ?? null,
      addedProjectId: a.addedProjectId ?? null,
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

    const recentDecided = [...approvedApps, ...declinedApps]
      .sort((a, b) => (b.decidedAt ?? b.updatedAt) - (a.decidedAt ?? a.updatedAt))
      .slice(0, 15)
      .map(formatApp);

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
    await requireAdmin(ctx);
    return ctx.runMutation(internal.config.setVersionPolicy, args);
  },
});

export const setKillSwitch = action({
  args: {
    scope: v.string(),
    belowBuild: nullableNumber,
    title: nullableString,
    message: nullableString,
    noticeId: nullableString,
    expiresAt: nullableNumber,
  },
  handler: async (ctx, args): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.config.setKillSwitch, args);
  },
});

export const clearKillSwitch = action({
  args: { scope: v.string() },
  handler: async (ctx, args): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.config.clearKillSwitch, args);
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
    expiresAt: nullableNumber,
  },
  handler: async (ctx, args): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.config.upsertNotice, args);
  },
});

export const removeNotice = action({
  args: { noticeId: v.string() },
  handler: async (ctx, args): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.config.removeNotice, args);
  },
});

export const setFlag = action({
  args: { key: v.string(), enabled: v.boolean() },
  handler: async (ctx, args): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.access.setFlag, args);
  },
});

export const setInviteOnly = action({
  args: {
    enabled: v.boolean(),
    message: v.optional(v.string()),
    discordUrl: v.optional(v.string()),
  },
  handler: async (ctx, args): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.access.setInviteOnly, args);
  },
});

export const setDiscordUrl = action({
  args: { url: v.optional(v.string()) },
  handler: async (ctx, args): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.access.setDiscordUrl, args);
  },
});

// ---- admin actions: Invites -----------------------------------------------------------------

export const allowRegnos = action({
  args: { regnos: v.array(v.string()), note: v.optional(v.string()) },
  handler: async (ctx, { regnos, note }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    return ctx.runMutation(internal.discord.adminAllow, {
      regnos,
      ...(note !== undefined ? { note } : {}),
      decidedBy: admin.userId,
    });
  },
});

export const revokeRegno = action({
  args: { regno: v.string() },
  handler: async (ctx, { regno }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    return ctx.runMutation(internal.discord.adminRevoke, { regno, decidedBy: admin.userId });
  },
});

export const decideInviteRequest = action({
  args: { requestId: v.string(), decision: v.union(v.literal("approved"), v.literal("denied")) },
  handler: async (ctx, { requestId, decision }): Promise<unknown> => {
    const admin = await requireAdmin(ctx);
    return ctx.runMutation(internal.discord.decideRequest, {
      requestId,
      decision,
      decidedBy: admin.userId,
      syncCard: true,
    });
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
    return ctx.runMutation(internal.discord.setAutoAccept, {
      guildId,
      enabled: args.enabled,
      expiresAt: args.expiresAt,
      count: args.count,
      enabledBy: admin.userId,
    });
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
    await requireAdmin(ctx);
    return ctx.runMutation(internal.community.publish, { revision });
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
    await requireAdmin(ctx);
    return ctx.runMutation(internal.community.decide, args);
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
    return ctx.runAction(internal.releases.promote, {
      versionCode,
      action: promoteAction,
      ...(rollout !== undefined ? { rollout } : {}),
      actorUserId: admin.userId,
    });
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
    return ctx.runAction(internal.releases.announce, {
      versionCode,
      announcedBy: admin.userId,
      ...(rolloutFraction !== undefined ? { rolloutFraction } : {}),
      ...(updateOnly !== undefined ? { updateOnly } : {}),
    });
  },
});

export const releaseSkip = action({
  args: { versionCode: v.number() },
  handler: async (ctx, { versionCode }): Promise<unknown> => {
    await requireAdmin(ctx);
    return ctx.runMutation(internal.releases.skip, { versionCode });
  },
});
