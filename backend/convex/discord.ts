// Serverless Discord invite-management bot (HTTP Interactions API).
// Handles `/request`, `/invite` (strictly single-admin via `DISCORD_ADMIN_USER_ID`),
// the "Request Invite" modal panel, inline or private-channel Approve/Deny cards, the
// admin-only `/control` Control Panel for the public client config (`config.ts`), and the
// admin-only `/feedback` commands and card buttons (`feedback.ts`).

import { v } from "convex/values";
import { internal } from "./_generated/api";
import type { Id } from "./_generated/dataModel";
import { type ActionCtx, type MutationCtx, internalAction, internalMutation, internalQuery } from "./_generated/server";
import {
  type AccessFlagsSnapshot,
  DEMO_REGNO_ACCESS,
  INVITE_ONLY_FLAG,
  SERVER_INVITE_ONLY_FLAG,
  allowRegnos,
  revokeRegno,
} from "./lib/access";
import { addGuildMemberRole, editChannelMessage, postChannelMessage, removeGuildMemberRole, sendDm } from "./lib/discordApi";
import {
  AUTO_ACCEPT_DECIDED_BY,
  channelMessage,
  ephemeral,
  escapeDiscordMarkdown,
  isAllowedGuild,
  isDiscordAdmin,
  isDiscordSnowflake,
  isStudentRequestRegno,
  openRequestModal,
  panelMessage,
  pong,
  requestCard,
  updateMessage,
  verifyDiscordSignature,
} from "./lib/discordVerify";
import type { ClientConfigPayload } from "./lib/clientConfig";
import {
  type ApplyId,
  CLOSED,
  type CpId,
  PANEL_TEXT,
  type ProjectAction,
  REFUSAL,
  REVIEW_TEXT,
  type ReviewId,
  addPost,
  added,
  applyForm,
  canAddNew,
  declineForm,
  editApplicationForm,
  iconForm,
  kindLabel,
  isReviewId,
  linksForm,
  moreForm,
  panelMessage as communityPanel,
  parseApplyId,
  parseCpId,
  privateReply,
  projectMessage,
  received,
  reviewCard,
  sectionForm,
  sectionsMessage,
  settingsMessage,
  statusMessage,
  textForm,
  typedBack,
  untilForm,
  waitingMessage,
  wordsForm,
} from "./lib/discordCommunity";
import type { Change } from "./community";
import { endOfDayIndia, findProject } from "./lib/community";
import { iconProblem } from "./lib/image";
import {
  MAX_FEEDBACK_BODY,
  STATUS_LABEL,
  feedbackCard,
  feedbackReplyModal,
  isFeedbackStatus,
  isSettableStatus,
  parseFeedbackAction,
} from "./lib/discordFeedback";
import type { ReleaseSummaryView } from "./lib/releaseFormat";
import {
  type AutoAcceptStatus,
  CTL,
  MAX_AUTO_ACCEPT_COUNT,
  MAX_EXPIRY_SECS,
  autoAcceptModal,
  controlPanelMessage,
  controlStatusText,
  formatAutoAcceptDetail,
  isControlAccessFlag,
  isGlobalScope,
  isPageScope,
  killSwitchModal,
  noticeAddModal,
  noticeRemoveMenu,
  parseExpiry,
  parseNoticeExpiry,
  parseOptionalBuild,
  parseOptionalCount,
  parseReleasePromoteId,
  parseSeverity,
  releasePromoteMenu,
  resolveAutoAccept,
  switchesByScope,
  versionPolicyModal,
} from "./lib/discordControl";
import { badRequest, error, errorData } from "./lib/errors";
import { MAX_BODY_BYTES, readBodyCapped } from "./lib/httpKit";
import { rateLimits } from "./lib/rateLimits";
import { accountId, log, logError, logWarn, now, parseObject, str } from "./lib/util";

const MAX_REQUEST_CHANNELS = 20;
const MAX_PENDING_PER_USER = 2;
const MAX_NOTE_CHARS = 200;
/** Short REST timeout for calls made synchronously inside an interaction handler (Discord enforces a 3 s reply deadline). */
const INTERACTION_REST_TIMEOUT_MS = 2_000;

/** Best effort: re-renders posted Control Panels when one exists. */
async function refreshPanelsIfPosted(ctx: MutationCtx): Promise<void> {
  const rows = await ctx.db.query("discordConfig").collect();
  if (rows.some((row) => row.controlChannelId && row.controlMessageId)) {
    await ctx.scheduler.runAfter(0, internal.discord.refreshControlPanels, {});
  }
}

// ---- internal queries & mutations -----------------------------------------------------------

export const getConfig = internalQuery({
  args: { guildId: v.string() },
  handler: async (ctx, { guildId }) => {
    const row = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", guildId))
      .unique();
    return {
      guildId,
      requestChannelIds: row?.requestChannelIds ?? [],
      reviewChannelId: row?.reviewChannelId ?? null,
      updatesChannelId: row?.updatesChannelId ?? null,
      updatesRoleId: row?.updatesRoleId ?? null,
      feedbackChannelId: row?.feedbackChannelId ?? null,
      autoAccept: resolveAutoAccept(row?.autoAccept, now()),
    };
  },
});

/** Enables or disables auto-accepting Discord invite requests for a guild, with optional
 * expiry (`expiresAt`, unix seconds) and/or request count cap (`count`). */
export const setAutoAccept = internalMutation({
  args: {
    guildId: v.string(),
    enabled: v.boolean(),
    expiresAt: v.optional(v.union(v.number(), v.null())),
    count: v.optional(v.union(v.number(), v.null())),
    enabledBy: v.optional(v.string()),
  },
  handler: async (ctx, args): Promise<AutoAcceptStatus> => {
    const at = now();
    const row = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", args.guildId))
      .unique();
    let next: {
      enabled: boolean;
      expiresAt?: number;
      remaining?: number;
      limit?: number;
      enabledBy?: string;
      updatedAt: number;
    };
    if (!args.enabled) {
      next = { enabled: false, updatedAt: at };
    } else {
      let expiresAt: number | undefined;
      if (args.expiresAt != null) {
        if (!Number.isInteger(args.expiresAt) || args.expiresAt <= at || args.expiresAt > at + MAX_EXPIRY_SECS) {
          badRequest("Expiry must be in the future and at most 90 days ahead.");
        }
        expiresAt = args.expiresAt;
      }
      let count: number | undefined;
      if (args.count != null) {
        if (!Number.isInteger(args.count) || args.count < 1 || args.count > MAX_AUTO_ACCEPT_COUNT) {
          badRequest(`Count must be a whole number between 1 and ${MAX_AUTO_ACCEPT_COUNT}.`);
        }
        count = args.count;
      }
      next = {
        enabled: true,
        ...(expiresAt !== undefined ? { expiresAt } : {}),
        ...(count !== undefined ? { remaining: count, limit: count } : {}),
        ...(args.enabledBy ? { enabledBy: args.enabledBy } : {}),
        updatedAt: at,
      };
    }
    if (row) {
      await ctx.db.patch(row._id, { autoAccept: next, updatedAt: at });
    } else {
      await ctx.db.insert("discordConfig", {
        guildId: args.guildId,
        requestChannelIds: [],
        autoAccept: next,
        updatedAt: at,
      });
    }
    await refreshPanelsIfPosted(ctx);
    const resolved = resolveAutoAccept(next, at);
    log({}, `discord: auto-accept ${formatAutoAcceptDetail(resolved)}`);
    return resolved;
  },
});

export const addRequestChannel = internalMutation({
  args: { guildId: v.string(), channelId: v.string() },
  handler: async (ctx, { guildId, channelId }) => {
    const at = now();
    const row = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", guildId))
      .unique();
    if (row) {
      if (row.requestChannelIds.includes(channelId)) {
        return { added: false, limitReached: false, requestChannelIds: row.requestChannelIds };
      }
      if (row.requestChannelIds.length >= MAX_REQUEST_CHANNELS) {
        return { added: false, limitReached: true, requestChannelIds: row.requestChannelIds };
      }
      const next = [...row.requestChannelIds, channelId];
      await ctx.db.patch(row._id, { requestChannelIds: next, updatedAt: at });
      return { added: true, limitReached: false, requestChannelIds: next };
    }
    const next = [channelId];
    await ctx.db.insert("discordConfig", { guildId, requestChannelIds: next, updatedAt: at });
    return { added: true, limitReached: false, requestChannelIds: next };
  },
});

export const removeRequestChannel = internalMutation({
  args: { guildId: v.string(), channelId: v.string() },
  handler: async (ctx, { guildId, channelId }) => {
    const at = now();
    const row = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", guildId))
      .unique();
    if (!row || !row.requestChannelIds.includes(channelId)) {
      return { removed: false, requestChannelIds: row?.requestChannelIds ?? [] };
    }
    const next = row.requestChannelIds.filter((id) => id !== channelId);
    await ctx.db.patch(row._id, { requestChannelIds: next, updatedAt: at });
    return { removed: true, requestChannelIds: next };
  },
});

export const setReviewChannel = internalMutation({
  args: { guildId: v.string(), channelId: v.optional(v.string()) },
  handler: async (ctx, { guildId, channelId }) => {
    const at = now();
    const cleaned = channelId?.trim() || undefined;
    const row = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", guildId))
      .unique();
    if (row) {
      await ctx.db.patch(row._id, { reviewChannelId: cleaned, updatedAt: at });
    } else {
      await ctx.db.insert("discordConfig", {
        guildId,
        requestChannelIds: [],
        ...(cleaned ? { reviewChannelId: cleaned } : {}),
        updatedAt: at,
      });
    }
    return { reviewChannelId: cleaned ?? null };
  },
});

export const setUpdatesChannel = internalMutation({
  args: {
    guildId: v.string(),
    channelId: v.optional(v.union(v.string(), v.null())),
    roleId: v.optional(v.union(v.string(), v.null())),
  },
  handler: async (ctx, { guildId, channelId, roleId }) => {
    const at = now();
    const row = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", guildId))
      .unique();
    const nextChannel =
      channelId === undefined ? row?.updatesChannelId : (channelId?.trim() || undefined);
    const nextRole =
      roleId === undefined ? row?.updatesRoleId : (roleId?.trim() || undefined);
    if (row) {
      await ctx.db.patch(row._id, {
        updatesChannelId: nextChannel,
        updatesRoleId: nextRole,
        updatedAt: at,
      });
    } else {
      await ctx.db.insert("discordConfig", {
        guildId,
        requestChannelIds: [],
        ...(nextChannel ? { updatesChannelId: nextChannel } : {}),
        ...(nextRole ? { updatesRoleId: nextRole } : {}),
        updatedAt: at,
      });
    }
    return { updatesChannelId: nextChannel ?? null, updatesRoleId: nextRole ?? null };
  },
});

export const createRequest = internalMutation({
  args: {
    guildId: v.string(),
    channelId: v.string(),
    regno: v.string(),
    discordUserId: v.string(),
    discordUsername: v.string(),
    note: v.optional(v.string()),
  },
  handler: async (ctx, args) => {
    const config = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", args.guildId))
      .unique();
    const allowedChannels = config?.requestChannelIds ?? [];
    if (!allowedChannels.includes(args.channelId)) {
      return { ok: false as const, reason: "wrong_channel" as const, channels: allowedChannels };
    }

    const regno = accountId(args.regno);
    if (!isStudentRequestRegno(regno)) {
      return { ok: false as const, reason: "invalid_regno" as const };
    }

    // Rate-limit before DB membership checks so an attacker cannot probe unlimited regnos.
    const limit = await rateLimits.limit(ctx, "discordRequestUser", { key: args.discordUserId });
    if (!limit.ok) {
      return { ok: false as const, reason: "rate_limited" as const };
    }

    if (regno === DEMO_REGNO_ACCESS) {
      return { ok: false as const, reason: "already_invited" as const, regno };
    }
    const existingInvite = await ctx.db
      .query("invites")
      .withIndex("by_regno", (q) => q.eq("regno", regno))
      .unique();
    if (existingInvite) {
      return { ok: false as const, reason: "already_invited" as const, regno };
    }

    // Deduplicate per (user, regno) so another guild member cannot squat on a student's regno.
    const pendingByUser = await ctx.db
      .query("inviteRequests")
      .withIndex("by_user_status", (q) => q.eq("discordUserId", args.discordUserId).eq("status", "pending"))
      .collect();

    const at = now();
    const autoAccept = resolveAutoAccept(config?.autoAccept, at);
    if (config && config.autoAccept?.enabled && !autoAccept.active) {
      // Lazily clear expired auto-accept so stored state and Control Panels stay in sync.
      await ctx.db.patch(config._id, {
        autoAccept: { ...config.autoAccept, enabled: false, updatedAt: at },
        updatedAt: at,
      });
      await refreshPanelsIfPosted(ctx);
    }

    const reviewChannelId = config?.reviewChannelId ?? args.channelId;
    const inline = reviewChannelId === args.channelId;
    const trimmedNote = args.note?.trim() ?? "";
    const cleanedNote = trimmedNote ? [...trimmedNote].slice(0, MAX_NOTE_CHARS).join("") : undefined;

    if (autoAccept.active && config?.autoAccept) {
      if (autoAccept.remaining !== null) {
        const nextRemaining = autoAccept.remaining - 1;
        await ctx.db.patch(config._id, {
          autoAccept: {
            ...config.autoAccept,
            enabled: nextRemaining > 0,
            remaining: nextRemaining,
            updatedAt: at,
          },
          updatedAt: at,
        });
        await refreshPanelsIfPosted(ctx);
      }

      const existingPending = pendingByUser.find((r) => r.regno === regno);
      const effectiveNote = cleanedNote ?? existingPending?.note;
      let requestId: Id<"inviteRequests">;
      let existingReviewMessageId: string | undefined;
      if (existingPending) {
        requestId = existingPending._id;
        existingReviewMessageId = existingPending.reviewMessageId;
        await ctx.db.patch(existingPending._id, {
          ...(effectiveNote ? { note: effectiveNote } : {}),
          status: "approved",
          decidedBy: AUTO_ACCEPT_DECIDED_BY,
          decidedAt: at,
        });
      } else {
        requestId = await ctx.db.insert("inviteRequests", {
          regno,
          guildId: args.guildId,
          requestChannelId: args.channelId,
          reviewChannelId,
          discordUserId: args.discordUserId,
          discordUsername: args.discordUsername,
          ...(effectiveNote ? { note: effectiveNote } : {}),
          status: "approved",
          decidedBy: AUTO_ACCEPT_DECIDED_BY,
          decidedAt: at,
          createdAt: at,
        });
      }

      const baseNote = `discord:${args.discordUsername} (${args.discordUserId}) [auto]`;
      const inviteNote = effectiveNote ? `${baseNote} — ${effectiveNote}` : baseNote;
      const { resolvedRequests } = await allowRegnos(ctx, [regno], {
        note: inviteNote,
        decidedBy: AUTO_ACCEPT_DECIDED_BY,
        preserveExistingNote: true,
        pendingStatus: "denied",
      });
      for (const sibling of resolvedRequests) {
        if (!sibling.reviewMessageId) continue;
        await ctx.scheduler.runAfter(0, internal.discord.syncReviewMessage, {
          requestId: sibling.requestId,
          regno: sibling.regno,
          discordUserId: sibling.discordUserId,
          discordUsername: sibling.discordUsername,
          ...(sibling.note ? { note: sibling.note } : {}),
          status: sibling.status,
          ...(sibling.decidedBy ? { decidedBy: sibling.decidedBy } : {}),
          reviewChannelId: sibling.reviewChannelId,
          reviewMessageId: sibling.reviewMessageId,
        });
      }
      await ctx.scheduler.runAfter(0, internal.discord.syncInvitedRole, {
        guildId: args.guildId,
        discordUserId: args.discordUserId,
        action: "add",
        regno,
      });
      if (existingPending && existingReviewMessageId) {
        await ctx.scheduler.runAfter(0, internal.discord.syncReviewMessage, {
          requestId: String(requestId),
          regno,
          discordUserId: args.discordUserId,
          discordUsername: args.discordUsername,
          ...(effectiveNote ? { note: effectiveNote } : {}),
          status: "approved",
          decidedBy: AUTO_ACCEPT_DECIDED_BY,
          reviewChannelId: existingPending.reviewChannelId,
          reviewMessageId: existingReviewMessageId,
        });
      } else if (!inline) {
        await ctx.scheduler.runAfter(0, internal.discord.postAutoApprovedCard, {
          requestId,
          regno,
          reviewChannelId,
          discordUserId: args.discordUserId,
          discordUsername: args.discordUsername,
          ...(effectiveNote ? { note: effectiveNote } : {}),
        });
      }

      log({ regno }, `discord: invite request auto-approved for ${args.discordUserId} (${inline ? "inline" : "review"})`);
      return {
        ok: true as const,
        autoApproved: true as const,
        requestId: String(requestId),
        regno,
        reviewChannelId,
        inline,
        note: effectiveNote ?? null,
      };
    }

    if (pendingByUser.some((r) => r.regno === regno)) {
      return { ok: false as const, reason: "already_pending" as const, regno };
    }
    if (pendingByUser.length >= MAX_PENDING_PER_USER) {
      return { ok: false as const, reason: "too_many_pending" as const };
    }

    const id = await ctx.db.insert("inviteRequests", {
      regno,
      guildId: args.guildId,
      requestChannelId: args.channelId,
      reviewChannelId,
      discordUserId: args.discordUserId,
      discordUsername: args.discordUsername,
      ...(cleanedNote ? { note: cleanedNote } : {}),
      status: "pending",
      createdAt: at,
    });

    if (!inline) {
      await ctx.scheduler.runAfter(0, internal.discord.postReviewCard, {
        requestId: id,
        regno,
        reviewChannelId,
        discordUserId: args.discordUserId,
        discordUsername: args.discordUsername,
        ...(cleanedNote ? { note: cleanedNote } : {}),
      });
    }

    log({ regno }, `discord: invite request created by ${args.discordUserId} (${inline ? "inline" : "review"})`);
    return {
      ok: true as const,
      autoApproved: false as const,
      requestId: String(id),
      regno,
      reviewChannelId,
      inline,
      note: cleanedNote ?? null,
    };
  },
});

export const attachReviewMessage = internalMutation({
  args: { requestId: v.id("inviteRequests"), reviewMessageId: v.string() },
  handler: async (ctx, { requestId, reviewMessageId }) => {
    const row = await ctx.db.get(requestId);
    if (row) await ctx.db.patch(requestId, { reviewMessageId });
  },
});

export const deletePendingRequest = internalMutation({
  args: { requestId: v.id("inviteRequests") },
  handler: async (ctx, { requestId }) => {
    const row = await ctx.db.get(requestId);
    if (row && row.status === "pending") await ctx.db.delete(requestId);
  },
});

export const decideRequest = internalMutation({
  args: {
    requestId: v.string(),
    decision: v.union(v.literal("approved"), v.literal("denied")),
    decidedBy: v.string(),
    /** When true (e.g. decided from the web admin dashboard), also edits the Discord review card. */
    syncCard: v.optional(v.boolean()),
  },
  handler: async (ctx, { requestId, decision, decidedBy, syncCard }) => {
    const id = ctx.db.normalizeId("inviteRequests", requestId);
    if (!id) return { ok: false as const, reason: "not_found" as const };
    const row = await ctx.db.get(id);
    if (!row) return { ok: false as const, reason: "not_found" as const };
    const inline = row.reviewChannelId === row.requestChannelId;
    if (row.status !== "pending") {
      return {
        ok: false as const,
        reason: "already_decided" as const,
        request: {
          requestId: String(row._id),
          regno: row.regno,
          discordUserId: row.discordUserId,
          discordUsername: row.discordUsername,
          note: row.note ?? null,
          status: row.status,
          decidedBy: row.decidedBy ?? null,
          inline,
        },
      };
    }

    const at = now();
    await ctx.db.patch(row._id, { status: decision, decidedBy, decidedAt: at });

    if (decision === "approved") {
      const baseNote = `discord:${row.discordUsername} (${row.discordUserId})`;
      const inviteNote = row.note ? `${baseNote} — ${row.note}` : baseNote;
      const { resolvedRequests } = await allowRegnos(ctx, [row.regno], {
        note: inviteNote,
        decidedBy,
        preserveExistingNote: true,
        // Close any other users' competing pending requests for the same regno without DMing them.
        pendingStatus: "denied",
      });
      for (const sibling of resolvedRequests) {
        if (!sibling.reviewMessageId) continue;
        await ctx.scheduler.runAfter(0, internal.discord.syncReviewMessage, {
          requestId: sibling.requestId,
          regno: sibling.regno,
          discordUserId: sibling.discordUserId,
          discordUsername: sibling.discordUsername,
          ...(sibling.note ? { note: sibling.note } : {}),
          status: sibling.status,
          ...(sibling.decidedBy ? { decidedBy: sibling.decidedBy } : {}),
          reviewChannelId: sibling.reviewChannelId,
          reviewMessageId: sibling.reviewMessageId,
        });
      }
      await ctx.scheduler.runAfter(0, internal.discord.syncInvitedRole, {
        guildId: row.guildId,
        discordUserId: row.discordUserId,
        action: "add",
        regno: row.regno,
      });
    }

    // Always DM the requester (Discord `UPDATE_MESSAGE` edits never trigger a ping notification).
    await ctx.scheduler.runAfter(0, internal.discord.notifyDecision, {
      decision,
      regno: row.regno,
      discordUserId: row.discordUserId,
    });
    if (syncCard && row.reviewMessageId) {
      await ctx.scheduler.runAfter(0, internal.discord.syncReviewMessage, {
        requestId: String(row._id),
        regno: row.regno,
        discordUserId: row.discordUserId,
        discordUsername: row.discordUsername,
        ...(row.note ? { note: row.note } : {}),
        status: decision,
        decidedBy,
        reviewChannelId: row.reviewChannelId,
        reviewMessageId: row.reviewMessageId,
      });
    }

    log({ regno: row.regno }, `discord: invite request ${decision} by ${decidedBy}`);
    return {
      ok: true as const,
      request: {
        requestId: String(row._id),
        regno: row.regno,
        discordUserId: row.discordUserId,
        discordUsername: row.discordUsername,
        note: row.note ?? null,
        status: decision,
        decidedBy,
        inline,
      },
    };
  },
});

export const statusSummary = internalQuery({
  args: { guildId: v.string() },
  handler: async (ctx, { guildId }) => {
    const flagRow = await ctx.db
      .query("featureFlags")
      .withIndex("by_key", (q) => q.eq("key", INVITE_ONLY_FLAG))
      .unique();
    const config = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", guildId))
      .unique();
    const invites = await ctx.db.query("invites").collect();
    const pending = await ctx.db
      .query("inviteRequests")
      .withIndex("by_status_createdAt", (q) => q.eq("status", "pending"))
      .collect();
    return {
      inviteOnly: flagRow?.enabled === true,
      message: flagRow?.message?.trim() || null,
      discordUrl: flagRow?.discordUrl?.trim() || null,
      autoAccept: resolveAutoAccept(config?.autoAccept, now()),
      invitedCount: invites.length,
      pendingCount: pending.length,
      requestChannelIds: config?.requestChannelIds ?? [],
      reviewChannelId: config?.reviewChannelId ?? null,
    };
  },
});

export const listPending = internalQuery({
  args: { limit: v.optional(v.number()) },
  handler: async (ctx, { limit }) => {
    const take = Math.max(1, Math.min(limit ?? 25, 25));
    const rows = await ctx.db
      .query("inviteRequests")
      .withIndex("by_status_createdAt", (q) => q.eq("status", "pending"))
      .order("desc")
      .take(take);
    return rows.map((row) => ({
      requestId: String(row._id),
      regno: row.regno,
      discordUserId: row.discordUserId,
      discordUsername: row.discordUsername,
      note: row.note ?? null,
      createdAt: row.createdAt,
      requestChannelId: row.requestChannelId,
      reviewChannelId: row.reviewChannelId,
    }));
  },
});

export const checkRegno = internalQuery({
  args: { regno: v.string() },
  handler: async (ctx, { regno }) => {
    const normalized = accountId(regno);
    if (!normalized) {
      return { regno: "", invited: false, inviteNote: null, hasAccount: false, pendingRequest: null };
    }
    const invite = await ctx.db
      .query("invites")
      .withIndex("by_regno", (q) => q.eq("regno", normalized))
      .unique();
    const account = await ctx.db
      .query("accounts")
      .withIndex("by_regno", (q) => q.eq("regno", normalized))
      .unique();
    const pending = await ctx.db
      .query("inviteRequests")
      .withIndex("by_regno_status", (q) => q.eq("regno", normalized).eq("status", "pending"))
      .first();
    return {
      regno: normalized,
      invited: invite !== null,
      inviteNote: invite?.note ?? null,
      hasAccount: account !== null,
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
  },
});

export const adminAllow = internalMutation({
  args: {
    regnos: v.array(v.string()),
    note: v.optional(v.string()),
    decidedBy: v.string(),
  },
  handler: async (ctx, { regnos, note, decidedBy }) => {
    const res = await allowRegnos(ctx, regnos, { note, decidedBy });
    for (const req of res.resolvedRequests) {
      await ctx.scheduler.runAfter(0, internal.discord.notifyDecision, {
        decision: "approved",
        regno: req.regno,
        discordUserId: req.discordUserId,
      });
      await ctx.scheduler.runAfter(0, internal.discord.syncInvitedRole, {
        guildId: req.guildId,
        discordUserId: req.discordUserId,
        action: "add",
        regno: req.regno,
      });
      if (req.reviewMessageId) {
        await ctx.scheduler.runAfter(0, internal.discord.syncReviewMessage, {
          requestId: req.requestId,
          regno: req.regno,
          discordUserId: req.discordUserId,
          discordUsername: req.discordUsername,
          ...(req.note ? { note: req.note } : {}),
          status: "approved",
          decidedBy,
          reviewChannelId: req.reviewChannelId,
          reviewMessageId: req.reviewMessageId,
        });
      }
    }
    return {
      added: res.added,
      alreadyInvited: res.alreadyInvited,
      approvedRequests: res.approvedRequests,
    };
  },
});

export const adminRevoke = internalMutation({
  args: { regno: v.string(), decidedBy: v.optional(v.string()) },
  handler: async (ctx, { regno, decidedBy }) => {
    const res = await revokeRegno(ctx, regno, { decidedBy });
    for (const req of res.deniedRequests) {
      await ctx.scheduler.runAfter(0, internal.discord.notifyDecision, {
        decision: "denied",
        regno: req.regno,
        discordUserId: req.discordUserId,
      });
      if (req.reviewMessageId) {
        await ctx.scheduler.runAfter(0, internal.discord.syncReviewMessage, {
          requestId: req.requestId,
          regno: req.regno,
          discordUserId: req.discordUserId,
          discordUsername: req.discordUsername,
          ...(req.note ? { note: req.note } : {}),
          status: "denied",
          ...(decidedBy ? { decidedBy } : {}),
          reviewChannelId: req.reviewChannelId,
          reviewMessageId: req.reviewMessageId,
        });
      }
    }
    for (const user of res.revokedDiscordUsers) {
      await ctx.scheduler.runAfter(0, internal.discord.syncInvitedRole, {
        guildId: user.guildId,
        discordUserId: user.discordUserId,
        action: "remove",
        regno: res.regno,
      });
    }
    return {
      regno: res.regno,
      removed: res.removed,
      unlinked: res.unlinked,
      deniedRequests: res.deniedRequests.length,
    };
  },
});

export const postReviewCard = internalAction({
  args: {
    requestId: v.id("inviteRequests"),
    regno: v.string(),
    reviewChannelId: v.string(),
    discordUserId: v.string(),
    discordUsername: v.string(),
    note: v.optional(v.string()),
  },
  handler: async (ctx, args) => {
    const card = requestCard({
      requestId: String(args.requestId),
      regno: args.regno,
      discordUserId: args.discordUserId,
      discordUsername: args.discordUsername,
      note: args.note ?? null,
      status: "pending",
    });
    const posted = await postChannelMessage(args.reviewChannelId, card);
    if (posted.ok) {
      if (posted.messageId) {
        await ctx.runMutation(internal.discord.attachReviewMessage, {
          requestId: args.requestId,
          reviewMessageId: posted.messageId,
        });
      }
      return;
    }
    // On a timeout, Discord may still have posted the card — keep the row so Approve/Deny buttons work.
    if (posted.timedOut) {
      logWarn({ regno: args.regno }, `discord: review card post timed out; keeping pending request: ${posted.error}`);
      return;
    }
    await ctx.runMutation(internal.discord.deletePendingRequest, { requestId: args.requestId });
    logError({ regno: args.regno }, `discord: failed to post review card: ${posted.error}`);
    await sendDm(args.discordUserId, {
      content: `Could not forward your Vitap Mate invite request for \`${args.regno}\` to the review channel right now. Please try again later.`,
      allowed_mentions: { parse: [] },
    });
  },
});

export const postAutoApprovedCard = internalAction({
  args: {
    requestId: v.id("inviteRequests"),
    regno: v.string(),
    reviewChannelId: v.string(),
    discordUserId: v.string(),
    discordUsername: v.string(),
    note: v.optional(v.string()),
  },
  handler: async (ctx, args) => {
    const card = requestCard({
      requestId: String(args.requestId),
      regno: args.regno,
      discordUserId: args.discordUserId,
      discordUsername: args.discordUsername,
      note: args.note ?? null,
      status: "approved",
      decidedBy: AUTO_ACCEPT_DECIDED_BY,
    });
    const posted = await postChannelMessage(args.reviewChannelId, card);
    if (posted.ok) {
      if (posted.messageId) {
        await ctx.runMutation(internal.discord.attachReviewMessage, {
          requestId: args.requestId,
          reviewMessageId: posted.messageId,
        });
      }
      return;
    }
    logWarn({ regno: args.regno }, `discord: could not post auto-approved audit card: ${posted.error}`);
  },
});

export const syncReviewMessage = internalAction({
  args: {
    requestId: v.string(),
    regno: v.string(),
    discordUserId: v.string(),
    discordUsername: v.string(),
    note: v.optional(v.string()),
    status: v.union(v.literal("approved"), v.literal("denied")),
    decidedBy: v.optional(v.string()),
    reviewChannelId: v.string(),
    reviewMessageId: v.string(),
  },
  handler: async (_ctx, args) => {
    const card = requestCard({
      requestId: args.requestId,
      regno: args.regno,
      discordUserId: args.discordUserId,
      discordUsername: args.discordUsername,
      note: args.note ?? null,
      status: args.status,
      decidedBy: args.decidedBy ?? null,
    });
    const res = await editChannelMessage(args.reviewChannelId, args.reviewMessageId, card);
    if (!res.ok) logWarn({ regno: args.regno }, `discord: could not update review card: ${res.error}`);
  },
});

export const notifyDecision = internalAction({
  args: {
    decision: v.union(v.literal("approved"), v.literal("denied")),
    regno: v.string(),
    discordUserId: v.string(),
  },
  handler: async (_ctx, args) => {
    const content =
      args.decision === "approved"
        ? `Your Vitap Mate invite request for \`${args.regno}\` has been approved! Your access is now active and unlocks automatically in the app.`
        : `Your Vitap Mate invite request for \`${args.regno}\` was not approved. Please check with the server admin if you think this was a mistake.`;
    const res = await sendDm(args.discordUserId, {
      content,
      allowed_mentions: { parse: [] },
    });
    if (!res.ok) logWarn({ regno: args.regno }, `discord: could not DM ${args.decision}: ${res.error}`);
  },
});

export const syncInvitedRole = internalAction({
  args: {
    guildId: v.string(),
    discordUserId: v.string(),
    action: v.union(v.literal("add"), v.literal("remove")),
    regno: v.string(),
  },
  handler: async (_ctx, args) => {
    const roleId = (process.env.DISCORD_INVITED_ROLE_ID ?? "").trim();
    if (!isDiscordSnowflake(roleId)) return;
    const res =
      args.action === "add"
        ? await addGuildMemberRole(args.guildId, args.discordUserId, roleId)
        : await removeGuildMemberRole(args.guildId, args.discordUserId, roleId);
    if (!res.ok) {
      logWarn({ regno: args.regno }, `discord: could not ${args.action} invited role for ${args.discordUserId}: ${res.error}`);
    }
  },
});

export const setControlPanel = internalMutation({
  args: { guildId: v.string(), channelId: v.string(), messageId: v.string() },
  handler: async (ctx, { guildId, channelId, messageId }) => {
    const at = now();
    const row = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", guildId))
      .unique();
    if (row) {
      await ctx.db.patch(row._id, { controlChannelId: channelId, controlMessageId: messageId, updatedAt: at });
    } else {
      await ctx.db.insert("discordConfig", { guildId, requestChannelIds: [], controlChannelId: channelId, controlMessageId: messageId, updatedAt: at });
    }
  },
});

export const controlPanels = internalQuery({
  args: {},
  handler: async (
    ctx,
  ): Promise<Array<{ guildId: string; channelId: string; messageId: string; autoAccept: AutoAcceptStatus }>> => {
    const at = now();
    const rows = await ctx.db.query("discordConfig").collect();
    return rows.flatMap((row) =>
      row.controlChannelId && row.controlMessageId
        ? [
            {
              guildId: row.guildId,
              channelId: row.controlChannelId,
              messageId: row.controlMessageId,
              autoAccept: resolveAutoAccept(row.autoAccept, at),
            },
          ]
        : [],
    );
  },
});

/** Re-renders every posted Control Panel after a config change. A quiet no-op without
 * `DISCORD_BOT_TOKEN`; never throws. */
export const refreshControlPanels = internalAction({
  args: {},
  handler: async (ctx): Promise<void> => {
    if (!(process.env.DISCORD_BOT_TOKEN ?? "").trim()) return;
    const panels = await ctx.runQuery(internal.discord.controlPanels, {});
    if (panels.length === 0) return;
    const [config, accessFlags, release]: [ClientConfigPayload, AccessFlagsSnapshot, ReleaseSummaryView | null] =
      await Promise.all([
        ctx.runQuery(internal.config.adminSnapshot, {}),
        ctx.runQuery(internal.access.flagsSnapshot, {}),
        ctx.runQuery(internal.releases.latestSummary, {}),
      ]);
    for (const panel of panels) {
      const message = controlPanelMessage(config, accessFlags, panel.autoAccept, release);
      const res = await editChannelMessage(panel.channelId, panel.messageId, message);
      if (!res.ok) logWarn({}, `discord: could not refresh the control panel in ${panel.channelId}: ${res.error}`);
    }
  },
});

// ---- Discord interaction HTTP handler -------------------------------------------------------

type JsonObj = Record<string, unknown>;

function asObj(value: unknown): JsonObj | null {
  return value !== null && typeof value === "object" && !Array.isArray(value) ? (value as JsonObj) : null;
}

function optionsToMap(options: unknown): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  if (!Array.isArray(options)) return out;
  for (const item of options) {
    const opt = asObj(item);
    const name = str(opt?.name);
    if (name !== undefined && opt && "value" in opt) out[name] = opt.value;
  }
  return out;
}

/** A file sent in a form, as Discord describes it. Width and height are null for what is not a
 * picture. */
export type Upload = { url: string; size: number; width: number | null; height: number | null; placeholder: string | null };
export type FormValues = { text: Record<string, string>; files: Record<string, Upload[]> };

const num = (value: unknown): number | null => (typeof value === "number" && Number.isFinite(value) ? value : null);

/** What a form sent. Old forms send rows (`components`) of text inputs; newer ones send Labels,
 * each with one `component`: a text input (`value`), a menu (`values`, the first is kept) or a
 * file upload (type 19, whose `values` are ids in `resolved.attachments`). */
export function modalValues(components: unknown, resolved?: unknown): FormValues {
  const out: FormValues = { text: {}, files: {} };
  if (!Array.isArray(components)) return out;
  const attachments = asObj(asObj(resolved)?.attachments);
  for (const item of components) {
    const outer = asObj(item);
    const inner = Array.isArray(outer?.components) ? outer.components : [outer?.component];
    for (const compItem of inner) {
      const comp = asObj(compItem);
      const id = str(comp?.custom_id);
      if (id === undefined || !comp) continue;
      const value = str(comp.value);
      const values = Array.isArray(comp.values) ? comp.values.filter((x): x is string => typeof x === "string") : null;
      if (value !== undefined) out.text[id] = value;
      else if (values !== null && comp.type === 19) {
        out.files[id] = values.flatMap((key) => {
          const file = asObj(attachments?.[key]);
          const url = str(file?.url);
          const size = num(file?.size);
          return url === undefined || size === null ? [] : [{ url, size, width: num(file?.width), height: num(file?.height), placeholder: str(file?.placeholder) ?? null }];
        });
      } else if (values !== null) out.text[id] = values[0] ?? "";
    }
  }
  return out;
}

function channelList(ids: string[]): string {
  return ids.length === 0 ? "none" : ids.map((id) => `<#${id}>`).join(", ");
}

function formatCodeList(items: string[], maxItems = 40): string {
  const shown = items.slice(0, maxItems).map((item) => `\`${item.replace(/`/g, "")}\``);
  return items.length > maxItems ? `${shown.join(", ")} …and ${items.length - maxItems} more` : shown.join(", ");
}

async function submitInviteRequest(
  ctx: ActionCtx,
  params: {
    guildId: string;
    channelId: string;
    regno: string;
    note?: string;
    actorUserId: string;
    actorUsername: string;
  },
): Promise<Response> {
  const created = await ctx.runMutation(internal.discord.createRequest, {
    guildId: params.guildId,
    channelId: params.channelId,
    regno: params.regno,
    discordUserId: params.actorUserId,
    discordUsername: params.actorUsername,
    ...(params.note?.trim() ? { note: params.note } : {}),
  });

  if (!created.ok) {
    switch (created.reason) {
      case "wrong_channel":
        return ephemeral(
          created.channels.length === 0
            ? "Invite requests are not enabled in any channel yet. Ask the admin to set up a request channel."
            : `Please submit invite requests in ${channelList(created.channels)}.`,
        );
      case "invalid_regno":
        return ephemeral("Please enter a valid VIT-AP registration number (6–20 letters and digits, e.g. `22BCE0001`).");
      case "already_invited":
        return ephemeral(`\`${created.regno}\` is already on the invite list! Your access is active in Vitap Mate.`);
      case "already_pending":
        return ephemeral(`You already have a pending invite request for \`${created.regno}\`. Please wait for it to be reviewed.`);
      case "too_many_pending":
        return ephemeral(`You already have ${MAX_PENDING_PER_USER} pending invite requests. Please wait for them to be reviewed first.`);
      case "rate_limited":
        return ephemeral("You've submitted too many requests recently. Please try again later.");
    }
  }

  if (created.autoApproved) {
    if (created.inline) {
      const card = requestCard({
        requestId: created.requestId,
        regno: created.regno,
        discordUserId: params.actorUserId,
        discordUsername: params.actorUsername,
        note: created.note,
        status: "approved",
        decidedBy: AUTO_ACCEPT_DECIDED_BY,
      });
      return channelMessage({
        ...card,
        content: `<@${params.actorUserId}> Your invite request for \`${created.regno}\` has been approved! Your access is now active and unlocks automatically in the app.`,
        allowed_mentions: { parse: [], users: [params.actorUserId] },
      });
    }
    return ephemeral(
      `Your invite request for \`${created.regno}\` has been approved! Your access is now active and unlocks automatically in the app.`,
    );
  }

  if (created.inline) {
    const card = requestCard({
      requestId: created.requestId,
      regno: created.regno,
      discordUserId: params.actorUserId,
      discordUsername: params.actorUsername,
      note: created.note,
      status: "pending",
    });
    return channelMessage(card);
  }

  // Review-channel posting was scheduled atomically by `createRequest`, so reply immediately
  // well within Discord's 3 s interaction deadline.
  return ephemeral(`Your invite request for \`${created.regno}\` has been submitted for review! You'll be notified once it's approved.`);
}

async function handleInviteAdminCommand(
  ctx: ActionCtx,
  params: { guildId: string; channelId: string; actorUserId: string; options: unknown },
): Promise<Response> {
  if (!isDiscordAdmin(params.actorUserId)) {
    return ephemeral("Only the bot owner can use this command.");
  }
  const top = Array.isArray(params.options) ? asObj(params.options[0]) : null;
  const subName = str(top?.name);
  if (!top || !subName) return ephemeral("Please choose an `/invite` subcommand.");
  const opts = optionsToMap(top.options);

  switch (subName) {
    case "allow": {
      const raw = str(opts.regnos) ?? "";
      const tokens = raw
        .split(/[\s,]+/)
        .map((s) => s.trim())
        .filter(Boolean);
      if (tokens.length === 0) return ephemeral("Provide at least one registration number.");
      const invalid = tokens.filter((t) => !isStudentRequestRegno(t));
      if (invalid.length > 0) {
        return ephemeral(`Invalid registration number(s): ${formatCodeList(invalid, 20)}.`);
      }
      const res = await ctx.runMutation(internal.discord.adminAllow, {
        regnos: tokens,
        note: str(opts.note),
        decidedBy: params.actorUserId,
      });
      const parts: string[] = [];
      if (res.added.length > 0) parts.push(`Invited (${res.added.length}): ${formatCodeList(res.added)}`);
      if (res.alreadyInvited.length > 0) parts.push(`Already invited (${res.alreadyInvited.length}): ${formatCodeList(res.alreadyInvited)}`);
      if (res.approvedRequests > 0) parts.push(`Auto-approved ${res.approvedRequests} pending request(s).`);
      return ephemeral(parts.join("\n") || "No changes made.");
    }

    case "revoke": {
      const regno = accountId(str(opts.regno) ?? "");
      if (!regno) return ephemeral("Provide a registration number to revoke.");
      const res = await ctx.runMutation(internal.discord.adminRevoke, { regno, decidedBy: params.actorUserId });
      const status = res.removed ? `Removed \`${res.regno}\` from the invite list.` : `\`${res.regno}\` was not on the invite list.`;
      const unlinked = res.unlinked > 0 ? ` Unlinked ${res.unlinked} phone(s).` : "";
      const denied = res.deniedRequests > 0 ? ` Denied ${res.deniedRequests} pending request(s).` : "";
      return ephemeral(`${status}${unlinked}${denied}`);
    }

    case "check": {
      const regno = accountId(str(opts.regno) ?? "");
      if (!regno) return ephemeral("Provide a registration number to check.");
      const info = await ctx.runQuery(internal.discord.checkRegno, { regno });
      const lines = [
        `**\`${info.regno}\`**`,
        `Invited: ${info.invited ? "Yes" : "No"}${info.inviteNote ? ` (${escapeDiscordMarkdown(info.inviteNote)})` : ""}`,
        `Account exists: ${info.hasAccount ? "Yes" : "No"}`,
        info.pendingRequest
          ? `Pending request: <@${info.pendingRequest.discordUserId}> (${escapeDiscordMarkdown(info.pendingRequest.discordUsername)})${info.pendingRequest.note ? ` — ${escapeDiscordMarkdown(info.pendingRequest.note)}` : ""}`
          : "Pending request: None",
      ];
      return ephemeral(lines.join("\n"));
    }

    case "mode": {
      const enabled = typeof opts.enabled === "boolean" ? opts.enabled : undefined;
      if (enabled === undefined) return ephemeral("Specify `enabled` (true/false).");
      const clearMessage = opts.clear_message === true;
      const explicitMessage = str(opts.message);
      const messageArg = clearMessage ? { message: "" } : explicitMessage !== undefined ? { message: explicitMessage } : {};
      const updated = await ctx.runMutation(internal.access.setInviteOnly, {
        enabled,
        ...messageArg,
      });
      return ephemeral(
        `Invite-only mode is now **${updated.enabled ? "ON" : "OFF"}**.` +
          (updated.message ? `\nMessage: ${updated.message}` : "\nMessage: *(default)*"),
      );
    }

    case "auto-accept": {
      const enabledOpt = typeof opts.enabled === "boolean" ? opts.enabled : undefined;
      const durationRaw = str(opts.duration);
      const countOpt = typeof opts.count === "number" ? opts.count : undefined;
      if (enabledOpt === undefined && durationRaw === undefined && countOpt === undefined) {
        const cfg = await ctx.runQuery(internal.discord.getConfig, { guildId: params.guildId });
        const detail = formatAutoAcceptDetail(cfg.autoAccept).replace(/^(ON|OFF)/, "**$1**");
        return ephemeral(`Auto-accept is currently ${detail}.`);
      }
      const enabled = enabledOpt ?? true;
      if (!enabled) {
        await ctx.runMutation(internal.discord.setAutoAccept, { guildId: params.guildId, enabled: false });
        return ephemeral("Auto-accept is now **OFF**. Incoming requests will require manual review.");
      }
      const at = now();
      const expiry = parseExpiry(durationRaw, at);
      if (!expiry.ok) return ephemeral(expiry.error);
      if (countOpt !== undefined && (!Number.isInteger(countOpt) || countOpt < 1 || countOpt > MAX_AUTO_ACCEPT_COUNT)) {
        return ephemeral(`Count must be a whole number between 1 and ${MAX_AUTO_ACCEPT_COUNT}.`);
      }
      const updated = await ctx.runMutation(internal.discord.setAutoAccept, {
        guildId: params.guildId,
        enabled: true,
        expiresAt: expiry.value,
        count: countOpt ?? null,
        enabledBy: params.actorUserId,
      });
      const detail = formatAutoAcceptDetail(updated).replace(/^ON/, "**ON**");
      return ephemeral(`Auto-accept is now ${detail}.`);
    }

    case "link": {
      const clear = opts.clear === true;
      const url = str(opts.url);
      if (!clear && url === undefined) {
        const current = await ctx.runQuery(internal.discord.statusSummary, { guildId: params.guildId });
        return ephemeral(current.discordUrl ? `Current Discord link: ${current.discordUrl}` : "No Discord link is currently set.");
      }
      try {
        const updated = await ctx.runMutation(internal.access.setDiscordUrl, { url: clear ? "" : url });
        return ephemeral(updated.discordUrl ? `Discord invite link updated to ${updated.discordUrl}` : "Discord invite link cleared.");
      } catch (e) {
        const data = errorData(e);
        if (data) return ephemeral(data.error);
        throw e;
      }
    }

    case "status": {
      const s = await ctx.runQuery(internal.discord.statusSummary, { guildId: params.guildId });
      const autoAcceptLabel = formatAutoAcceptDetail(s.autoAccept).replace(/^(ON|OFF)/, "**$1**");
      return ephemeral(
        [
          `Invite-only: **${s.inviteOnly ? "ON" : "OFF"}**`,
          `Auto-accept: ${autoAcceptLabel}`,
          `Message: ${s.message ?? "*(default)*"}`,
          `Discord link: ${s.discordUrl ?? "*(unset)*"}`,
          `Invited students: **${s.invitedCount}**`,
          `Pending requests: **${s.pendingCount}**`,
          `Request channels: ${channelList(s.requestChannelIds)}`,
          `Review channel: ${s.reviewChannelId ? `<#${s.reviewChannelId}>` : "*(inline in request channel)*"}`,
        ].join("\n"),
      );
    }

    case "pending": {
      const rows = await ctx.runQuery(internal.discord.listPending, { limit: 25 });
      if (rows.length === 0) return ephemeral("No pending invite requests.");
      const header = `**Pending invite requests (${rows.length}):**`;
      const lines: string[] = [];
      let len = header.length;
      for (let i = 0; i < rows.length; i++) {
        const r = rows[i];
        const shortNote = r.note ? ([...r.note].length > 60 ? `${[...r.note].slice(0, 59).join("")}…` : r.note) : null;
        const line = `${i + 1}. \`${r.regno}\` — <@${r.discordUserId}> (${escapeDiscordMarkdown(r.discordUsername)})${shortNote ? ` — ${escapeDiscordMarkdown(shortNote)}` : ""}`;
        if (len + 1 + line.length > 1900) {
          lines.push(`…and ${rows.length - i} more.`);
          break;
        }
        lines.push(line);
        len += 1 + line.length;
      }
      return ephemeral(`${header}\n${lines.join("\n")}`);
    }

    case "channels": {
      const nested = Array.isArray(top.options) ? asObj(top.options[0]) : null;
      const action = str(nested?.name);
      const subOpts = optionsToMap(nested?.options);
      if (action === "list") {
        const cfg = await ctx.runQuery(internal.discord.getConfig, { guildId: params.guildId });
        return ephemeral(
          cfg.requestChannelIds.length > 0
            ? `Configured request channels: ${channelList(cfg.requestChannelIds)}`
            : "No request channels configured yet.",
        );
      }
      const target = str(subOpts.channel) ?? "";
      if (!isDiscordSnowflake(target)) return ephemeral("Select a valid channel.");
      if (action === "add") {
        const res = await ctx.runMutation(internal.discord.addRequestChannel, {
          guildId: params.guildId,
          channelId: target,
        });
        if (res.limitReached) return ephemeral(`Maximum of ${MAX_REQUEST_CHANNELS} request channels reached.`);
        return ephemeral(
          `${res.added ? `Added <#${target}>` : `<#${target}> is already`} in request channels.\nAllowed channels: ${channelList(res.requestChannelIds)}`,
        );
      }
      if (action === "remove") {
        const res = await ctx.runMutation(internal.discord.removeRequestChannel, {
          guildId: params.guildId,
          channelId: target,
        });
        return ephemeral(
          `${res.removed ? `Removed <#${target}>` : `<#${target}> was not`} in request channels.\nAllowed channels: ${channelList(res.requestChannelIds)}`,
        );
      }
      return ephemeral("Unknown `channels` action.");
    }

    case "review-channel": {
      const clear = opts.clear === true;
      const target = str(opts.channel);
      if (clear) {
        await ctx.runMutation(internal.discord.setReviewChannel, { guildId: params.guildId });
        return ephemeral("Cleared review channel. Request cards will now be posted inline in the request channel.");
      }
      if (target !== undefined) {
        if (!isDiscordSnowflake(target)) return ephemeral("Select a valid channel.");
        await ctx.runMutation(internal.discord.setReviewChannel, { guildId: params.guildId, channelId: target });
        return ephemeral(`Review channel set to <#${target}>. New requests will be forwarded there.`);
      }
      const cfg = await ctx.runQuery(internal.discord.getConfig, { guildId: params.guildId });
      return ephemeral(
        cfg.reviewChannelId
          ? `Current review channel: <#${cfg.reviewChannelId}>`
          : "No separate review channel is set (cards are posted inline).",
      );
    }

    case "panel": {
      const target = str(opts.channel) || params.channelId;
      if (!isDiscordSnowflake(target)) return ephemeral("Select a valid channel.");
      const cfg = await ctx.runQuery(internal.discord.getConfig, { guildId: params.guildId });
      if (!cfg.requestChannelIds.includes(target) && cfg.requestChannelIds.length >= MAX_REQUEST_CHANNELS) {
        return ephemeral(`Maximum of ${MAX_REQUEST_CHANNELS} request channels reached.`);
      }
      const posted = await postChannelMessage(target, panelMessage(), { timeoutMs: INTERACTION_REST_TIMEOUT_MS });
      if (!posted.ok) {
        logError({}, `discord: failed to post panel to ${target}: ${posted.error}`);
        return ephemeral(`Could not post the invite panel to <#${target}>. Check the bot's channel permissions.`);
      }
      const added = await ctx.runMutation(internal.discord.addRequestChannel, {
        guildId: params.guildId,
        channelId: target,
      });
      if (added.limitReached) return ephemeral(`Maximum of ${MAX_REQUEST_CHANNELS} request channels reached.`);
      const privacyHint = cfg.reviewChannelId
        ? ""
        : "\nNote: no private review channel is set yet, so request cards will post inline here. Run `/invite review-channel` for private review.";
      return ephemeral(`Posted the invite request panel in <#${target}> and enabled requests there.${privacyHint}`);
    }

    default:
      return ephemeral(`Unknown subcommand \`${subName}\`.`);
  }
}

// ---- Control Panel (`/control`, `ctl:*`) ------------------------------------------------------

const CONTROL_ADMIN_ONLY = "Only the bot owner can use the control panel.";

function snapshot(ctx: ActionCtx): Promise<ClientConfigPayload> {
  return ctx.runQuery(internal.config.adminSnapshot, {});
}

async function panelState(
  ctx: ActionCtx,
  guildId: string,
): Promise<[ClientConfigPayload, AccessFlagsSnapshot, AutoAcceptStatus, ReleaseSummaryView | null]> {
  const [config, accessFlags, guildConfig, release] = await Promise.all([
    snapshot(ctx),
    ctx.runQuery(internal.access.flagsSnapshot, {}),
    ctx.runQuery(internal.discord.getConfig, { guildId }),
    ctx.runQuery(internal.releases.latestSummary, {}),
  ]);
  return [config, accessFlags, guildConfig.autoAccept, release];
}

/** Runs a config mutation; its `bad_request` becomes an ephemeral reply. */
async function tryConfig(run: () => Promise<unknown>): Promise<Response | null> {
  try {
    await run();
    return null;
  } catch (e) {
    const data = errorData(e);
    if (data) return ephemeral(data.error);
    throw e;
  }
}

/** The panel, freshly rendered, in place of the message the click came from. */
async function updatedPanel(ctx: ActionCtx, guildId: string): Promise<Response> {
  const [config, accessFlags, autoAccept, release] = await panelState(ctx, guildId);
  return updateMessage(controlPanelMessage(config, accessFlags, autoAccept, release));
}

/** Paused: resume in one tap and update the panel. Active: open the pause form. */
async function toggleScope(ctx: ActionCtx, guildId: string, scope: string, actorUserId: string): Promise<Response> {
  const config = await snapshot(ctx);
  if (!switchesByScope(config).has(scope)) return killSwitchModal(scope);
  await ctx.runMutation(internal.config.clearKillSwitch, { scope });
  log({}, `discord: ${actorUserId} resumed ${scope}`);
  return await updatedPanel(ctx, guildId);
}

async function handleControlCommand(
  ctx: ActionCtx,
  params: { guildId: string; channelId: string; options: unknown },
): Promise<Response> {
  const top = Array.isArray(params.options) ? asObj(params.options[0]) : null;
  const subName = str(top?.name);
  if (subName === "status") {
    const [config, accessFlags, autoAccept, release] = await panelState(ctx, params.guildId);
    return ephemeral(controlStatusText(config, accessFlags, autoAccept, release));
  }
  if (subName === "updates-channel") {
    const opts = optionsToMap(top?.options);
    const clear = opts.clear === true;
    const channel = str(opts.channel);
    const role = str(opts.role);
    if (clear) {
      await ctx.runMutation(internal.discord.setUpdatesChannel, {
        guildId: params.guildId,
        channelId: null,
        roleId: null,
      });
      return ephemeral("Cleared release updates channel and role override (falls back to env vars if set).");
    }
    if (channel === undefined && role === undefined) {
      const cfg = await ctx.runQuery(internal.discord.getConfig, { guildId: params.guildId });
      const ch = cfg.updatesChannelId ? `<#${cfg.updatesChannelId}>` : "*(unset; uses DISCORD_UPDATES_CHANNEL_ID)*";
      const rl = cfg.updatesRoleId ? `<@&${cfg.updatesRoleId}>` : "*(none)*";
      return ephemeral(`Updates channel: ${ch}\nPing role: ${rl}`);
    }
    if (channel !== undefined && !isDiscordSnowflake(channel)) return ephemeral("Select a valid channel.");
    if (role !== undefined && !isDiscordSnowflake(role)) return ephemeral("Select a valid role.");
    const saved = await ctx.runMutation(internal.discord.setUpdatesChannel, {
      guildId: params.guildId,
      ...(channel !== undefined ? { channelId: channel } : {}),
      ...(role !== undefined ? { roleId: role } : {}),
    });
    const ch = saved.updatesChannelId ? `<#${saved.updatesChannelId}>` : "*(unset)*";
    const rl = saved.updatesRoleId ? `<@&${saved.updatesRoleId}>` : "*(none)*";
    return ephemeral(`Release updates configured.\nChannel: ${ch}\nPing role: ${rl}`);
  }
  if (subName !== "panel") return ephemeral("Please choose a `/control` subcommand.");
  const target = str(optionsToMap(top?.options).channel) || params.channelId;
  if (!isDiscordSnowflake(target)) return ephemeral("Select a valid channel.");
  const [config, accessFlags, autoAccept, release] = await panelState(ctx, params.guildId);
  const posted = await postChannelMessage(target, controlPanelMessage(config, accessFlags, autoAccept, release), {
    timeoutMs: INTERACTION_REST_TIMEOUT_MS,
  });
  if (!posted.ok || !isDiscordSnowflake(posted.messageId)) {
    logError({}, `discord: failed to post the control panel to ${target}: ${posted.ok ? "no message id" : posted.error}`);
    return ephemeral(`Could not post the control panel to <#${target}>. Check the bot's channel permissions.`);
  }
  await ctx.runMutation(internal.discord.setControlPanel, { guildId: params.guildId, channelId: target, messageId: posted.messageId });
  return ephemeral(`Posted the control panel in <#${target}>. Keep that channel private: anyone who sees it can read the config (only you can change it).`);
}

async function handleControlComponent(
  ctx: ActionCtx,
  guildId: string,
  customId: string,
  data: JsonObj | null,
  actorUserId: string,
  followup?: { applicationId: string; token: string },
): Promise<Response> {
  if (customId.startsWith(CTL.togglePrefix)) {
    const scope = customId.slice(CTL.togglePrefix.length);
    if (!isGlobalScope(scope)) return ephemeral("Unknown switch.");
    return await toggleScope(ctx, guildId, scope, actorUserId);
  }
  if (customId.startsWith(CTL.flagPrefix)) {
    const key = customId.slice(CTL.flagPrefix.length);
    if (!isControlAccessFlag(key)) return ephemeral("Unknown flag.");
    const flags = await ctx.runQuery(internal.access.flagsSnapshot, {});
    const current =
      key === INVITE_ONLY_FLAG
        ? flags.inviteOnly
        : key === SERVER_INVITE_ONLY_FLAG
          ? flags.serverInviteOnly
          : flags.serverFeatures;
    await ctx.runMutation(internal.access.setFlag, { key, enabled: !current });
    log({}, `discord: ${actorUserId} set flag ${key} = ${!current}`);
    return await updatedPanel(ctx, guildId);
  }
  if (customId.startsWith(CTL.releasePromoteMenuPrefix)) {
    const rawCode = customId.slice(CTL.releasePromoteMenuPrefix.length);
    if (!/^\d{1,12}$/.test(rawCode)) return ephemeral("Invalid release build code.");
    const versionCode = Number(rawCode);
    const rel = await ctx.runQuery(internal.releases.getByVersionCode, { versionCode });
    if (!rel) return ephemeral(`Release \`${versionCode}\` not found.`);
    return channelMessage(
      releasePromoteMenu({
        versionCode: rel.versionCode,
        versionName: rel.versionName,
        track: rel.track,
        status: rel.status,
        playState: rel.playState ?? null,
        rolloutFraction: rel.rolloutFraction ?? null,
        lastCheckedAt: rel.lastCheckedAt ?? null,
        lastError: rel.lastError ?? null,
        announcedAt: rel.announcedAt ?? null,
      }),
    );
  }
  if (customId.startsWith(CTL.releasePromoteRunPrefix)) {
    const parsed = parseReleasePromoteId(customId);
    if (!parsed) return ephemeral("Invalid release promote action.");
    const rel = await ctx.runQuery(internal.releases.getByVersionCode, { versionCode: parsed.versionCode });
    if (!rel) return ephemeral(`Release \`${parsed.versionCode}\` not found.`);
    await ctx.scheduler.runAfter(0, internal.releases.promote, {
      versionCode: parsed.versionCode,
      action: parsed.action,
      rollout: parsed.rollout,
      actorUserId,
      ...(followup ? { followupAppId: followup.applicationId, followupToken: followup.token } : {}),
    });
    const pct = `${Math.round(parsed.rollout * 100)}%`;
    const verb =
      parsed.action === "testing"
        ? `Promoting **${rel.versionName}** (\`${parsed.versionCode}\`) to testing tracks (friends, alpha, beta)`
        : parsed.action === "widen"
          ? `Widening **${rel.versionName}** (\`${parsed.versionCode}\`) on production to **${pct}**`
          : `Promoting **${rel.versionName}** (\`${parsed.versionCode}\`) to production (**${pct}**)`;
    log({}, `discord: ${actorUserId} queued ${parsed.action} (${pct}) for ${rel.versionName} (${parsed.versionCode})`);
    return ephemeral(`${verb}… I'll post the Google Play result here in a moment.`);
  }
  if (customId.startsWith(CTL.releaseAnnouncePrefix)) {
    const rawCode = customId.slice(CTL.releaseAnnouncePrefix.length);
    if (!/^\d{1,12}$/.test(rawCode)) return ephemeral("Invalid release build code.");
    const versionCode = Number(rawCode);
    const rel = await ctx.runQuery(internal.releases.getByVersionCode, { versionCode });
    if (!rel) return ephemeral(`Release \`${versionCode}\` not found.`);
    if (rel.status === "announced") return ephemeral(`Release **${rel.versionName}** (\`${versionCode}\`) was already announced.`);
    await ctx.scheduler.runAfter(0, internal.releases.announce, { versionCode, announcedBy: actorUserId });
    log({}, `discord: ${actorUserId} triggered manual announce for ${rel.versionName} (${versionCode})`);
    return ephemeral(`Announcing **${rel.versionName}** (\`${versionCode}\`) now… The panel will update when done.`);
  }
  if (customId.startsWith(CTL.releaseSkipPrefix)) {
    const rawCode = customId.slice(CTL.releaseSkipPrefix.length);
    if (!/^\d{1,12}$/.test(rawCode)) return ephemeral("Invalid release build code.");
    const versionCode = Number(rawCode);
    const res = await ctx.runMutation(internal.releases.skip, { versionCode });
    if (!res.skipped) return ephemeral(`Release \`${versionCode}\` is not pending.`);
    log({}, `discord: ${actorUserId} skipped release ${versionCode}`);
    return await updatedPanel(ctx, guildId);
  }
  const picked = Array.isArray(data?.values) ? str(data.values[0]) : undefined;
  switch (customId) {
    case CTL.releaseCheck: {
      await ctx.scheduler.runAfter(0, internal.releases.pollPlay, {});
      log({}, `discord: ${actorUserId} triggered manual Play release check`);
      return ephemeral("Checking Google Play for pending releases… The panel will update if anything changed.");
    }
    case CTL.autoAccept: {
      const cfg = await ctx.runQuery(internal.discord.getConfig, { guildId });
      if (!cfg.autoAccept.active) return autoAcceptModal();
      await ctx.runMutation(internal.discord.setAutoAccept, { guildId, enabled: false });
      log({}, `discord: ${actorUserId} disabled auto-accept`);
      return await updatedPanel(ctx, guildId);
    }
    case CTL.pageSelect:
      if (!picked || !isPageScope(picked)) return ephemeral("Unknown page.");
      return await toggleScope(ctx, guildId, picked, actorUserId);
    case CTL.noticeAdd:
      return noticeAddModal();
    case CTL.noticeManage: {
      const config = await snapshot(ctx);
      if (config.notices.length === 0) return ephemeral("No active notices.");
      return channelMessage(noticeRemoveMenu(config));
    }
    case CTL.noticeRemove: {
      if (!picked) return ephemeral("Pick a notice.");
      const failed = await tryConfig(() => ctx.runMutation(internal.config.removeNotice, { noticeId: picked }));
      if (failed) return failed;
      log({}, `discord: ${actorUserId} removed notice ${picked}`);
      return updateMessage({ content: `Removed notice \`${picked.replace(/`/g, "")}\`.`, components: [] });
    }
    case CTL.versionPolicy:
      return versionPolicyModal((await snapshot(ctx)).versionPolicy);
    case CTL.refresh:
      return await updatedPanel(ctx, guildId);
    default:
      return ephemeral("Unknown control action.");
  }
}

async function handleControlModal(
  ctx: ActionCtx,
  guildId: string,
  customId: string,
  values: Record<string, string>,
  actorUserId: string,
): Promise<Response> {
  const at = now();
  if (customId.startsWith(CTL.killSwitchModalPrefix)) {
    const scope = customId.slice(CTL.killSwitchModalPrefix.length);
    if (!isGlobalScope(scope) && !isPageScope(scope)) return ephemeral("Unknown switch.");
    const below = parseOptionalBuild(values.below_build, "Below build");
    if (!below.ok) return ephemeral(below.error);
    const expires = parseExpiry(values.expires, at);
    if (!expires.ok) return ephemeral(expires.error);
    const failed = await tryConfig(() =>
      ctx.runMutation(internal.config.setKillSwitch, {
        scope,
        belowBuild: below.value,
        expiresAt: expires.value,
        title: values.title?.trim() || null,
        message: values.message?.trim() || null,
      }),
    );
    if (failed) return failed;
    log({}, `discord: ${actorUserId} paused ${scope}`);
    return await updatedPanel(ctx, guildId);
  }
  if (customId === CTL.noticeAddModal) {
    const severity = parseSeverity(values.severity);
    if (!severity.ok) return ephemeral(severity.error);
    const below = parseOptionalBuild(values.below_build, "Below build");
    if (!below.ok) return ephemeral(below.error);
    const expiry = parseNoticeExpiry(values.expires, at);
    if (!expiry.ok) return ephemeral(expiry.error);
    const failed = await tryConfig(() =>
      ctx.runMutation(internal.config.upsertNotice, {
        severity: severity.value,
        title: values.title ?? "",
        shortMessage: values.message ?? "",
        belowBuild: below.value,
        expiresAt: expiry.value.expiresAt,
        dismissible: expiry.value.dismissible,
      }),
    );
    if (failed) return failed;
    log({}, `discord: ${actorUserId} posted a notice`);
    return await updatedPanel(ctx, guildId);
  }
  if (customId === CTL.versionPolicyModal) {
    const minBuild = parseOptionalBuild(values.min_build, "Min build");
    if (!minBuild.ok) return ephemeral(minBuild.error);
    const latestBuild = parseOptionalBuild(values.latest_build, "Latest build");
    if (!latestBuild.ok) return ephemeral(latestBuild.error);
    const failed = await tryConfig(() =>
      ctx.runMutation(internal.config.setVersionPolicy, {
        minBuild: minBuild.value,
        latestBuild: latestBuild.value,
        latestVersion: values.latest_version?.trim() || null,
        sideloadUrl: values.sideload_url?.trim() || null,
        note: values.note?.trim() || null,
      }),
    );
    if (failed) return failed;
    log({}, `discord: ${actorUserId} updated the version policy`);
    return await updatedPanel(ctx, guildId);
  }
  if (customId === CTL.autoAcceptModal) {
    const expiry = parseExpiry(values.duration, at);
    if (!expiry.ok) return ephemeral(expiry.error);
    const count = parseOptionalCount(values.count);
    if (!count.ok) return ephemeral(count.error);
    const failed = await tryConfig(() =>
      ctx.runMutation(internal.discord.setAutoAccept, {
        guildId,
        enabled: true,
        expiresAt: expiry.value,
        count: count.value,
        enabledBy: actorUserId,
      }),
    );
    if (failed) return failed;
    log({}, `discord: ${actorUserId} enabled auto-accept`);
    return await updatedPanel(ctx, guildId);
  }
  return ephemeral("Unknown control form.");
}

// ---- Feedback (`/feedback`, `fb:*`) -----------------------------------------------------------

const FEEDBACK_ADMIN_ONLY = "Only the bot owner can manage feedback.";

function feedbackFailure(reason: "not_found" | "invalid_body"): Response {
  return ephemeral(reason === "not_found" ? "No feedback with that id." : `A reply must be 1 to ${MAX_FEEDBACK_BODY} characters.`);
}

async function handleFeedbackCommand(
  ctx: ActionCtx,
  params: { guildId: string; channelId: string; actorUserId: string; options: unknown },
): Promise<Response> {
  const top = Array.isArray(params.options) ? asObj(params.options[0]) : null;
  const opts = optionsToMap(top?.options);
  const { actorUserId } = params;
  switch (str(top?.name)) {
    case "channel": {
      const target = str(opts.channel) || params.channelId;
      if (!isDiscordSnowflake(target)) return ephemeral("Select a valid channel.");
      await ctx.runMutation(internal.feedback.setFeedbackChannel, { guildId: params.guildId, channelId: target });
      return ephemeral(`Feedback now goes to <#${target}>. Keep that channel private: the cards show registration numbers and what students wrote.`);
    }
    case "reply": {
      const res = await ctx.runMutation(internal.feedback.devReply, { shortId: str(opts.id) ?? "", body: str(opts.message) ?? "", actorUserId });
      return res.ok ? ephemeral(`Reply sent to \`${res.card.regno}\` on **${res.card.shortId}**.`) : feedbackFailure(res.reason);
    }
    case "status": {
      const status = str(opts.status);
      if (!isSettableStatus(status)) return ephemeral("Pick a status: open, planned or resolved.");
      const res = await ctx.runMutation(internal.feedback.devSetStatus, { shortId: str(opts.id) ?? "", status, actorUserId });
      return res.ok ? ephemeral(`**${res.card.shortId}** is now **${STATUS_LABEL[res.card.status]}**.`) : feedbackFailure(res.reason);
    }
    case "list": {
      const status = str(opts.status);
      if (status !== undefined && !isFeedbackStatus(status)) return ephemeral("Unknown status.");
      const rows = await ctx.runQuery(internal.feedback.listRecentAdmin, { status });
      if (rows.length === 0) return ephemeral("No feedback yet.");
      let text = `**Recent feedback${status ? ` (${STATUS_LABEL[status]})` : ""}:**`;
      for (const [i, row] of rows.entries()) {
        const line = `\n**${row.shortId}** ${STATUS_LABEL[row.status]} · \`${row.regno}\` · ${escapeDiscordMarkdown(row.title)}${row.lastSender === "student" ? "" : " *(you answered last)*"}`;
        if (text.length + line.length > 1900) return ephemeral(`${text}\n…and ${rows.length - i} more.`);
        text += line;
      }
      return ephemeral(text);
    }
    default:
      return ephemeral("Please choose a `/feedback` subcommand.");
  }
}

/** A click on a feedback card or notice, or the reply form it opened. `messageId` is the message
 * the click came from. */
async function handleFeedbackAction(
  ctx: ActionCtx,
  customId: string,
  params: { values: Record<string, string>; messageId: string | undefined; actorUserId: string },
): Promise<Response> {
  const action = parseFeedbackAction(customId);
  if (!action) return ephemeral("Unknown feedback action.");
  const { shortId } = action;
  const { actorUserId } = params;
  switch (action.kind) {
    case "open_reply": {
      const title = await ctx.runQuery(internal.feedback.titleOf, { shortId });
      return title === null ? feedbackFailure("not_found") : feedbackReplyModal(shortId, title);
    }
    case "status": {
      const res = await ctx.runMutation(internal.feedback.devSetStatus, { shortId, status: action.status, actorUserId });
      return res.ok ? updateMessage(feedbackCard(res.card)) : feedbackFailure(res.reason);
    }
    case "submit_reply": {
      const res = await ctx.runMutation(internal.feedback.devReply, { shortId, body: params.values.body ?? "", actorUserId });
      if (!res.ok) return feedbackFailure(res.reason);
      // The card shows the reply itself. A notice stays as it is, so it gets a confirmation.
      if (params.messageId !== undefined && params.messageId === res.card.discordMessageId) return updateMessage(feedbackCard(res.card));
      return ephemeral(`Reply sent to \`${res.card.regno}\` on **${res.card.shortId}**.`);
    }
  }
}

// ---- Community projects (`/project`, `/community`, `prj:*`) -------------------------------

const COMMUNITY_ADMIN_ONLY = "Only the bot owner can manage Community projects.";

/** The form for a student with nothing sent yet; otherwise how theirs are doing. */
async function openApply(ctx: ActionCtx, discordUserId: string): Promise<Response> {
  const mine = await ctx.runQuery(internal.community.mine, { discordUserId });
  // Nothing listed means nothing waits, so only a closed page stops the form.
  if (mine.projects.length === 0 && mine.applications.length === 0) return mine.open ? applyForm() : ephemeral(CLOSED);
  return statusMessage(mine);
}

async function handleApply(
  ctx: ActionCtx,
  id: ApplyId,
  p: { form: FormValues | null; picked: string | undefined; actorUserId: string; actorUsername: string; displayName: string },
): Promise<Response> {
  const { form, actorUserId } = p;
  if (form === null) {
    if (id.kind === "open") return await openApply(ctx, actorUserId);
    if (id.kind === "form") return ephemeral("Unknown button action.");
    const mine = await ctx.runQuery(internal.community.mine, { discordUserId: actorUserId });
    if (id.kind === "pick") {
      if (p.picked === "new") return canAddNew(mine) ? applyForm() : ephemeral(mine.open ? REFUSAL.too_many : CLOSED);
      const project = mine.projects.find((x) => x.id === p.picked);
      return project ? applyForm(project, project.id) : ephemeral(REFUSAL.not_yours);
    }
    const application = mine.applications.find((a) => a.id === id.applicationId);
    if (!application) return ephemeral(REFUSAL.not_yours);
    return application.status === "pending" ? moreForm(id.applicationId) : ephemeral(REFUSAL.decided);
  }

  // Every refusal of a sent form gives back what was typed: a form can't be opened again filled in.
  const icon = form.files.icon?.[0] ?? null;
  if (id.kind === "form") {
    const { name = "", description = "", url = "", kind = "" } = form.text;
    const typed: Array<[string, string]> = [
      ["Name", name],
      ["What it does", description],
      ["Link", url],
      ["Type", kindLabel(kind)],
    ];
    const res = await ctx.runMutation(internal.community.apply, {
      discordUserId: actorUserId,
      discordUsername: p.actorUsername,
      displayName: p.displayName,
      projectId: id.projectId,
      name,
      description,
      url,
      kind,
      icon,
    });
    if (res.ok) return received(res);
    return typedBack("refused" in res ? REFUSAL[res.refused] : res.invalid, typed);
  }
  if (id.kind === "more") {
    const { maker = "", sourceUrl = "" } = form.text;
    const res = await ctx.runMutation(internal.community.addMore, { applicationId: id.applicationId, discordUserId: actorUserId, maker, sourceUrl, icon });
    if (res.ok) return added(res.iconNote);
    return typedBack("refused" in res ? REFUSAL[res.refused] : res.invalid, [
      ["Name to show", maker],
      ["Source code", sourceUrl],
    ]);
  }
  return ephemeral("Unknown modal submission.");
}

/** A click on a review card (`cp:ok|no|edit:<id>`), or the decline or edit form it opened. A
 * decided application answers with its card redrawn, so a second click changes nothing. */
async function handleReview(ctx: ActionCtx, id: ReviewId, form: FormValues | null): Promise<Response> {
  const card = async (): Promise<Response> => {
    const found = await ctx.runQuery(internal.community.review, { id: id.id });
    return found ? updateMessage(reviewCard(found.view)) : ephemeral(REVIEW_TEXT.notFound);
  };
  if (form === null && id.kind !== "ok") {
    const found = await ctx.runQuery(internal.community.review, { id: id.id });
    if (!found) return ephemeral(REVIEW_TEXT.notFound);
    const { view } = found;
    if (view.status !== "pending" || (id.kind === "edit" && view.target.kind === "gone")) return updateMessage(reviewCard(view));
    return id.kind === "no" ? declineForm(id.id) : editApplicationForm(view);
  }
  if (id.kind === "edit" && form !== null) {
    const { name = "", maker = "", description = "", url = "", sourceUrl = "" } = form.text;
    const res = await ctx.runMutation(internal.community.editApplication, { id: id.id, name, maker, description, url, sourceUrl });
    if ("invalid" in res) {
      return typedBack(res.invalid, [
        ["Name", name],
        ["Maker", maker],
        ["Description", description],
        ["Link", url],
        ["Source code", sourceUrl],
      ]);
    }
    return res.ok || res.reason !== "not_found" ? await card() : ephemeral(REVIEW_TEXT.notFound);
  }
  const res = await ctx.runMutation(internal.community.decide, {
    id: id.id,
    decision: id.kind === "ok" ? "approved" : "declined",
    ...(form?.text.reason === undefined ? {} : { reason: form.text.reason }),
  });
  if (res.ok || res.reason === "decided" || res.reason === "gone") return await card();
  return ephemeral(res.reason === "full" ? REVIEW_TEXT.full : REVIEW_TEXT.notFound);
}

/** The owner's text for a refused change, as a sentence. */
function refusalText(e: unknown): string {
  const data = errorData(e);
  if (!data) throw e;
  return data.error.charAt(0).toUpperCase() + data.error.slice(1);
}

/** Saves one change; the refusal in words, or null when saved. */
async function saveChange(ctx: ActionCtx, change: Change): Promise<string | null> {
  try {
    await ctx.runMutation(internal.community.edit, { change });
    return null;
  } catch (e) {
    return refusalText(e);
  }
}

const KINDS = ["app", "website", "tool"] as const;
const pickOf = <T extends string>(options: readonly T[], value: string | undefined): T | undefined => options.find((o) => o === value);

/** A control on a project's screen (`cp:p:<id>:<action>`), or the form it opened. Changes answer
 * by redrawing the screen in place; the posted panel redraws on its own. */
async function handleProject(ctx: ActionCtx, id: string, action: ProjectAction, p: { form: FormValues | null; picked: string | undefined }): Promise<Response> {
  const { view } = await ctx.runQuery(internal.community.panelState, {});
  const project = findProject(view.draft, id)?.project;
  if (!project) return ephemeral(PANEL_TEXT.gone);
  const screen = async (): Promise<Response> => {
    const message = projectMessage((await ctx.runQuery(internal.community.panelState, {})).view, id);
    return message ? updateMessage(message) : ephemeral(PANEL_TEXT.gone);
  };
  const { form, picked } = p;

  if (form !== null) {
    const t = form.text;
    let change: Change;
    let typed: Array<[string, string]>;
    if (action === "text") {
      const { name = "", maker = "", description = "", kind = "" } = t;
      typed = [
        ["Name", name],
        ["Maker", maker],
        ["What it does", description],
        ["Type", kindLabel(kind)],
      ];
      const k = pickOf(KINDS, kind);
      if (k === undefined) return typedBack("Choose a type: App, Website or Tool.", typed);
      change = { op: "patch", id, patch: { name, maker, description, kind: k } };
    } else if (action === "links") {
      const { url = "", sourceUrl = "" } = t;
      typed = [
        ["Link", url],
        ["Source code", sourceUrl],
      ];
      change = { op: "patch", id, patch: { url, sourceUrl: sourceUrl.trim() === "" ? null : sourceUrl } };
    } else if (action === "until") {
      const until = t.until ?? "";
      typed = [["Show until", until]];
      try {
        change = { op: "patch", id, patch: { until: endOfDayIndia(until, now()) } };
      } catch (e) {
        return typedBack(refusalText(e), typed);
      }
    } else if (action === "icon") {
      const file = form.files.icon?.[0];
      if (file === undefined) return ephemeral(PANEL_TEXT.noIcon);
      const problem = iconProblem(file);
      if (problem !== null) return ephemeral(problem);
      await ctx.scheduler.runAfter(0, internal.community.saveIcon, { target: { project: id }, url: file.url, size: file.size, placeholder: file.placeholder, attempt: 0 });
      log({}, `community: new icon for project ${id} on its way`);
      return ephemeral(PANEL_TEXT.iconSoon);
    } else {
      return ephemeral(REVIEW_TEXT.oldPanel);
    }
    const refused = await saveChange(ctx, change);
    return refused === null ? await screen() : typedBack(refused, typed);
  }

  let change: Change;
  switch (action) {
    case "open":
      return privateReply(projectMessage(view, id) ?? { content: PANEL_TEXT.gone });
    case "text":
      return textForm(project);
    case "links":
      return linksForm(project);
    case "icon":
      return iconForm(project);
    case "until":
      return untilForm(project);
    case "size": {
      const size = pickOf(["big", "wide", "card"] as const, picked);
      if (size === undefined) return ephemeral(REVIEW_TEXT.oldPanel);
      change = { op: "size", id, size };
      break;
    }
    case "section":
      if (picked === undefined) return ephemeral(REVIEW_TEXT.oldPanel);
      change = { op: "section", id, sectionId: picked };
      break;
    case "color": {
      const color = pickOf(["theme", "icon"] as const, picked);
      if (color === undefined) return ephemeral(REVIEW_TEXT.oldPanel);
      change = { op: "patch", id, patch: { color } };
      break;
    }
    case "up":
    case "down":
      change = { op: "move", id, by: action === "up" ? -1 : 1 };
      break;
    case "hide":
    case "show":
      change = { op: "hide", id, hidden: action === "hide" };
      break;
    case "remove":
      change = { op: "remove", id };
      break;
  }
  const refused = await saveChange(ctx, change);
  if (refused !== null) return ephemeral(refused);
  log({}, `community: project ${id} ${action}`);
  if (action === "remove") return updateMessage({ content: `Removed ${escapeDiscordMarkdown(project.name)}.`, embeds: [], components: [] });
  return await screen();
}

/** One control on the sections screen, or the form it opened. Changes answer by redrawing the
 * screen in place. */
async function handleSection(ctx: ActionCtx, id: Extract<CpId, { kind: "section" }>, p: { form: FormValues | null; picked: string | undefined }): Promise<Response> {
  const screen = async (selected?: string): Promise<Response> => updateMessage(sectionsMessage((await ctx.runQuery(internal.community.panelState, {})).view, selected));
  if (id.action === "pick") return await screen(p.picked);
  const title = p.form?.text.title ?? "";
  let change: Change;
  if (id.id === null) {
    if (p.form === null) return sectionForm(null);
    change = { op: "addSection", title };
  } else {
    const section = (await ctx.runQuery(internal.community.panelState, {})).view.draft.sections.find((s) => s.id === id.id);
    if (!section) return ephemeral(PANEL_TEXT.noSection);
    if (id.action === "rename") {
      if (p.form === null) return sectionForm(section);
      change = { op: "renameSection", sectionId: id.id, title };
    } else {
      change = id.action === "remove" ? { op: "removeSection", sectionId: id.id } : { op: "moveSection", sectionId: id.id, by: id.action === "up" ? -1 : 1 };
    }
  }
  const refused = await saveChange(ctx, change);
  if (refused !== null) return p.form === null ? ephemeral(refused) : typedBack(refused, [["Title", title]]);
  log({}, `community: section ${id.id ?? "new"} ${id.action}`);
  return await screen(id.id !== null && id.action !== "remove" ? id.id : undefined);
}

/** One page setting, or the form for the page's words. */
async function handleSetting(ctx: ActionCtx, action: Extract<CpId, { kind: "setting" }>["action"], form: FormValues | null): Promise<Response> {
  let change: Change;
  if (action === "words") {
    if (form === null) return wordsForm((await ctx.runQuery(internal.community.panelState, {})).view.draft);
    const { title = "", applyTitle = "", applyBody = "" } = form.text;
    change = { op: "words", title, applyTitle, applyBody };
    const refused = await saveChange(ctx, change);
    if (refused !== null) {
      return typedBack(refused, [
        ["Page title", title],
        ["Apply title", applyTitle],
        ["Apply line", applyBody],
      ]);
    }
  } else {
    const refused = await saveChange(
      ctx,
      action === "notop" ? { op: "noTop" } : action.startsWith("more:") ? { op: "showOnMore", on: action === "more:on" } : { op: "applyOpen", open: action === "apply:open" },
    );
    if (refused !== null) return ephemeral(refused);
  }
  log({}, `community: setting ${action}`);
  return updateMessage(settingsMessage((await ctx.runQuery(internal.community.panelState, {})).view));
}

/** The posted panel's controls, and the project screens and review cards opened from it. */
async function handlePanel(ctx: ActionCtx, id: Exclude<CpId, ReviewId>, p: { form: FormValues | null; picked: string | undefined; guildId: string }): Promise<Response> {
  if (id.kind === "project") return await handleProject(ctx, id.id, id.action, p);
  if (id.kind === "publish" || id.kind === "cardPublish") {
    // A review card's Publish also redraws that card, so it carries the draft's revision now.
    const res = await ctx.runMutation(internal.community.publish, { revision: id.revision, ...(id.kind === "cardPublish" ? { card: id.id } : {}) });
    return ephemeral(res.ok ? PANEL_TEXT.published : res.reason === "changed" ? PANEL_TEXT.changed : PANEL_TEXT.nothing);
  }
  if (id.kind === "section") return await handleSection(ctx, id, p);
  if (id.kind === "setting") return await handleSetting(ctx, id.action, p.form);
  if (id.kind === "preview") {
    const { code } = await ctx.runMutation(internal.community.startPreview, {});
    return ephemeral(`In the app: Settings, Developer options, Community draft. Code: ${code}. It works for an hour.`);
  }
  const { view } = await ctx.runQuery(internal.community.panelState, {});
  if (id.kind === "sections") return privateReply(sectionsMessage(view));
  if (id.kind === "settings") return privateReply(settingsMessage(view));
  if (id.kind === "page") return updateMessage(communityPanel(view, id.page));
  if (id.kind === "refresh") return updateMessage(communityPanel(view, 1));
  if (id.kind === "pick") {
    const message = p.picked === undefined ? null : projectMessage(view, p.picked);
    return message ? privateReply(message) : ephemeral(PANEL_TEXT.gone);
  }
  const items = await ctx.runQuery(internal.community.waiting, {});
  // A card that couldn't be posted gets another try.
  for (const item of items) if (item.card === null) await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: item.id });
  return waitingMessage(items, view.waiting, p.guildId);
}

async function handleCommunityCommand(ctx: ActionCtx, params: { guildId: string; channelId: string; options: unknown }): Promise<Response> {
  const top = Array.isArray(params.options) ? asObj(params.options[0]) : null;
  const sub = str(top?.name);
  if (sub !== "post" && sub !== "panel") return ephemeral("Please choose a `/community` subcommand.");
  const target = str(optionsToMap(top?.options).channel) || params.channelId;
  if (!isDiscordSnowflake(target)) return ephemeral("Select a valid channel.");
  if (sub === "panel") {
    const { view } = await ctx.runQuery(internal.community.panelState, {});
    const panel = await postChannelMessage(target, communityPanel(view, 1), { timeoutMs: INTERACTION_REST_TIMEOUT_MS });
    if (!panel.ok || !isDiscordSnowflake(panel.messageId)) {
      logError({}, `discord: failed to post the community panel to ${target}: ${panel.ok ? "no message id" : panel.error}`);
      return ephemeral(`Could not post the panel in <#${target}>. Check the bot's channel permissions.`);
    }
    await ctx.runMutation(internal.community.setCommunityPanel, { guildId: params.guildId, channelId: target, messageId: panel.messageId });
    return ephemeral(`Posted the Community projects panel in <#${target}>. Review cards go there too, so keep that channel private.`);
  }
  const posted = await postChannelMessage(target, addPost(), { timeoutMs: INTERACTION_REST_TIMEOUT_MS });
  if (!posted.ok) {
    logError({}, `discord: failed to post the community post to ${target}: ${posted.error}`);
    return ephemeral(`Could not post in <#${target}>. Check the bot's channel permissions.`);
  }
  return ephemeral(`Posted the Add your project button in <#${target}>.`);
}

/** HTTP action handler mounted on `POST /discord/interactions`. */
export async function handleDiscordInteraction(ctx: ActionCtx, req: Request): Promise<Response> {
  const raw = await readBodyCapped(req, MAX_BODY_BYTES);
  if (raw === null) return error(413, "too_large", "The request is too large.");
  const bodyBytes = new Uint8Array(raw);

  const publicKeyHex = (process.env.DISCORD_PUBLIC_KEY ?? "").trim();
  const signatureHex = req.headers.get("x-signature-ed25519") ?? "";
  const timestamp = req.headers.get("x-signature-timestamp") ?? "";
  if (
    !publicKeyHex ||
    !(await verifyDiscordSignature({ publicKeyHex, signatureHex, timestamp, body: bodyBytes, nowSecs: now() }))
  ) {
    return error(401, "invalid_signature", "Invalid Discord request signature.");
  }

  const body = parseObject(new TextDecoder().decode(bodyBytes));
  if (!body) return error(400, "bad_request", "Invalid JSON body.");

  // Type 1: PING (endpoint verification handshake).
  if (body.type === 1) return pong();

  const guildId = str(body.guild_id);
  if (!isAllowedGuild(guildId) || !guildId) {
    return ephemeral("This bot can only be used inside the configured Discord server.");
  }

  const channelId = str(body.channel_id) ?? "";
  const member = asObj(body.member);
  const user = asObj(member?.user) ?? asObj(body.user);
  const actorUserId = str(user?.id) ?? "";
  const actorUsername = str(user?.username)?.trim() || str(user?.global_name)?.trim() || "unknown";
  const displayName = str(user?.global_name)?.trim() || actorUsername;
  if (!isDiscordSnowflake(actorUserId)) {
    return ephemeral("Could not identify your Discord account.");
  }

  const data = asObj(body.data);

  // Type 2: APPLICATION_COMMAND (`/request`, `/invite`, `/control`, `/feedback`, `/project`, `/community`).
  if (body.type === 2) {
    const commandName = str(data?.name);
    if (commandName === "request") {
      const opts = optionsToMap(data?.options);
      return await submitInviteRequest(ctx, {
        guildId,
        channelId,
        regno: str(opts.regno) ?? "",
        note: str(opts.note),
        actorUserId,
        actorUsername,
      });
    }
    if (commandName === "control") {
      if (!isDiscordAdmin(actorUserId)) return ephemeral(CONTROL_ADMIN_ONLY);
      return await handleControlCommand(ctx, { guildId, channelId, options: data?.options });
    }
    if (commandName === "feedback") {
      if (!isDiscordAdmin(actorUserId)) return ephemeral(FEEDBACK_ADMIN_ONLY);
      return await handleFeedbackCommand(ctx, { guildId, channelId, actorUserId, options: data?.options });
    }
    if (commandName === "project") return await openApply(ctx, actorUserId);
    if (commandName === "community") {
      if (!isDiscordAdmin(actorUserId)) return ephemeral(COMMUNITY_ADMIN_ONLY);
      return await handleCommunityCommand(ctx, { guildId, channelId, options: data?.options });
    }
    if (commandName === "invite") {
      return await handleInviteAdminCommand(ctx, {
        guildId,
        channelId,
        actorUserId,
        options: data?.options,
      });
    }
    return ephemeral("Unknown command.");
  }

  // `fb:*` clicks (type 3) and the reply form (type 5) share one handler.
  const feedbackId = body.type === 3 || body.type === 5 ? (str(data?.custom_id) ?? "") : "";
  if (feedbackId.startsWith("fb:")) {
    if (!isDiscordAdmin(actorUserId)) return ephemeral(FEEDBACK_ADMIN_ONLY);
    return await handleFeedbackAction(ctx, feedbackId, {
      values: modalValues(data?.components).text,
      messageId: str(asObj(body.message)?.id),
      actorUserId,
    });
  }

  // `prj:*`: anyone in the server; each student reaches only their own applications and projects.
  const applyId = body.type === 3 || body.type === 5 ? parseApplyId(str(data?.custom_id) ?? "") : null;
  if (applyId) {
    const picked = Array.isArray(data?.values) ? str(data.values[0]) : undefined;
    const form = body.type === 5 ? modalValues(data?.components, data?.resolved) : null;
    return await handleApply(ctx, applyId, { form, picked, actorUserId, actorUsername, displayName });
  }

  // `cp:*`: the owner's review cards and panel; nothing is read before the check.
  const communityId = body.type === 3 || body.type === 5 ? (str(data?.custom_id) ?? "") : "";
  if (communityId.startsWith("cp:")) {
    if (!isDiscordAdmin(actorUserId)) return ephemeral(COMMUNITY_ADMIN_ONLY);
    const cp = parseCpId(communityId);
    if (!cp) return ephemeral(REVIEW_TEXT.oldPanel);
    const form = body.type === 5 ? modalValues(data?.components, data?.resolved) : null;
    if (isReviewId(cp)) return await handleReview(ctx, cp, form);
    const picked = Array.isArray(data?.values) ? str(data.values[0]) : undefined;
    return await handlePanel(ctx, cp, { form, picked, guildId });
  }

  // Type 3: MESSAGE_COMPONENT (panel button, Approve/Deny buttons).
  if (body.type === 3) {
    const customId = str(data?.custom_id) ?? "";
    if (customId.startsWith("ctl:")) {
      if (!isDiscordAdmin(actorUserId)) return ephemeral(CONTROL_ADMIN_ONLY);
      const appId = str(body.application_id);
      const token = str(body.token);
      const followup = appId && token ? { applicationId: appId, token } : undefined;
      return await handleControlComponent(ctx, guildId, customId, data, actorUserId, followup);
    }
    if (customId === "inv:open_modal") {
      const cfg = await ctx.runQuery(internal.discord.getConfig, { guildId });
      if (!cfg.requestChannelIds.includes(channelId)) {
        return ephemeral(
          cfg.requestChannelIds.length === 0
            ? "Invite requests are not enabled in any channel yet."
            : `Please request an invite in ${channelList(cfg.requestChannelIds)}.`,
        );
      }
      return openRequestModal();
    }
    if (customId.startsWith("inv:approve:") || customId.startsWith("inv:deny:")) {
      if (!isDiscordAdmin(actorUserId)) {
        return ephemeral("Only the bot owner can approve or deny requests.");
      }
      const decision = customId.startsWith("inv:approve:") ? "approved" : "denied";
      const requestId = customId.slice(decision === "approved" ? "inv:approve:".length : "inv:deny:".length);
      const decided = await ctx.runMutation(internal.discord.decideRequest, {
        requestId,
        decision,
        decidedBy: actorUserId,
      });
      if (!decided.ok) {
        if (decided.reason === "not_found") return ephemeral("That invite request could not be found.");
        // Sync stale buttons on cards already resolved via `/invite allow`, `/invite revoke`, or another click.
        return updateMessage(requestCard(decided.request));
      }
      const card = requestCard(decided.request);
      if (decided.request.inline) {
        const content =
          decision === "approved"
            ? `<@${decided.request.discordUserId}> Your invite request for \`${decided.request.regno}\` has been approved! Your access is now active and unlocks automatically in the app.`
            : `<@${decided.request.discordUserId}> Your invite request for \`${decided.request.regno}\` was not approved.`;
        return updateMessage({
          ...card,
          content,
          allowed_mentions: { parse: [], users: [decided.request.discordUserId] },
        });
      }
      return updateMessage(card);
    }
    return ephemeral("Unknown button action.");
  }

  // Type 5: MODAL_SUBMIT (`inv:submit_modal`).
  if (body.type === 5) {
    const customId = str(data?.custom_id) ?? "";
    if (customId.startsWith("ctl:")) {
      if (!isDiscordAdmin(actorUserId)) return ephemeral(CONTROL_ADMIN_ONLY);
      return await handleControlModal(ctx, guildId, customId, modalValues(data?.components).text, actorUserId);
    }
    if (customId === "inv:submit_modal") {
      const values = modalValues(data?.components).text;
      return await submitInviteRequest(ctx, {
        guildId,
        channelId,
        regno: values.regno ?? "",
        note: values.note,
        actorUserId,
        actorUsername,
      });
    }
    return ephemeral("Unknown modal submission.");
  }

  return ephemeral("Unsupported interaction type.");
}
