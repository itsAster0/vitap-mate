// Serverless Discord invite-management bot (HTTP Interactions API).
// Handles `/request`, `/invite` (strictly single-admin via `DISCORD_ADMIN_USER_ID`),
// the "Request Invite" modal panel, and inline or private-channel Approve/Deny cards.

import { v } from "convex/values";
import { internal } from "./_generated/api";
import type { Id } from "./_generated/dataModel";
import { type ActionCtx, internalAction, internalMutation, internalQuery } from "./_generated/server";
import { DEMO_REGNO_ACCESS, INVITE_ONLY_FLAG, allowRegnos, revokeRegno } from "./lib/access";
import { postChannelMessage, sendDm } from "./lib/discordApi";
import {
  channelMessage,
  ephemeral,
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
import { error, errorData } from "./lib/errors";
import { MAX_BODY_BYTES, readBodyCapped } from "./lib/httpKit";
import { rateLimits } from "./lib/rateLimits";
import { accountId, log, logError, logWarn, now, parseObject, str } from "./lib/util";

const MAX_REQUEST_CHANNELS = 20;
const MAX_PENDING_PER_USER = 2;
const MAX_NOTE_CHARS = 200;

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
    };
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

    const pendingForRegno = await ctx.db
      .query("inviteRequests")
      .withIndex("by_regno_status", (q) => q.eq("regno", regno).eq("status", "pending"))
      .first();
    if (pendingForRegno) {
      return { ok: false as const, reason: "already_pending" as const, regno };
    }

    const pendingByUser = await ctx.db
      .query("inviteRequests")
      .withIndex("by_user_status", (q) => q.eq("discordUserId", args.discordUserId).eq("status", "pending"))
      .collect();
    if (pendingByUser.length >= MAX_PENDING_PER_USER) {
      return { ok: false as const, reason: "too_many_pending" as const };
    }

    const limit = await rateLimits.limit(ctx, "discordRequestUser", { key: args.discordUserId });
    if (!limit.ok) {
      return { ok: false as const, reason: "rate_limited" as const };
    }

    const reviewChannelId = config?.reviewChannelId ?? args.channelId;
    const inline = reviewChannelId === args.channelId;
    const cleanedNote = args.note?.trim().slice(0, MAX_NOTE_CHARS) || undefined;

    const id = await ctx.db.insert("inviteRequests", {
      regno,
      guildId: args.guildId,
      requestChannelId: args.channelId,
      reviewChannelId,
      discordUserId: args.discordUserId,
      discordUsername: args.discordUsername,
      ...(cleanedNote ? { note: cleanedNote } : {}),
      status: "pending",
      createdAt: now(),
    });

    log({ regno }, `discord: invite request created by ${args.discordUserId} (${inline ? "inline" : "review"})`);
    return {
      ok: true as const,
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
  },
  handler: async (ctx, { requestId, decision, decidedBy }) => {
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
      await allowRegnos(ctx, [row.regno], { note: inviteNote, decidedBy, preserveExistingNote: true });
    }

    if (!inline) {
      await ctx.scheduler.runAfter(0, internal.discord.notifyDecision, {
        decision,
        regno: row.regno,
        discordUserId: row.discordUserId,
        requestChannelId: row.requestChannelId,
        reviewChannelId: row.reviewChannelId,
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
    return await allowRegnos(ctx, regnos, { note, decidedBy });
  },
});

export const adminRevoke = internalMutation({
  args: { regno: v.string() },
  handler: async (ctx, { regno }) => {
    return await revokeRegno(ctx, regno);
  },
});

export const notifyDecision = internalAction({
  args: {
    decision: v.union(v.literal("approved"), v.literal("denied")),
    regno: v.string(),
    discordUserId: v.string(),
    requestChannelId: v.string(),
    reviewChannelId: v.string(),
  },
  handler: async (_ctx, args) => {
    if (args.reviewChannelId === args.requestChannelId) return;
    const content =
      args.decision === "approved"
        ? `Your Vitap Mate invite request for \`${args.regno}\` has been approved! You can now sign in to Vitap Mate.`
        : `Your Vitap Mate invite request for \`${args.regno}\` was not approved. Please check with the server admin if you think this was a mistake.`;
    const res = await sendDm(args.discordUserId, {
      content,
      allowed_mentions: { parse: [] },
    });
    if (!res.ok) logWarn({ regno: args.regno }, `discord: could not DM ${args.decision}: ${res.error}`);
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

function modalValues(components: unknown): Record<string, string> {
  const out: Record<string, string> = {};
  if (!Array.isArray(components)) return out;
  for (const rowItem of components) {
    const row = asObj(rowItem);
    const inner = row?.components;
    if (!Array.isArray(inner)) continue;
    for (const compItem of inner) {
      const comp = asObj(compItem);
      const id = str(comp?.custom_id);
      const val = str(comp?.value);
      if (id !== undefined && val !== undefined) out[id] = val;
    }
  }
  return out;
}

function channelList(ids: string[]): string {
  return ids.length === 0 ? "none" : ids.map((id) => `<#${id}>`).join(", ");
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
        return ephemeral(`\`${created.regno}\` is already on the invite list! You can sign in to Vitap Mate right away.`);
      case "already_pending":
        return ephemeral(`There is already a pending invite request for \`${created.regno}\`. Please wait for it to be reviewed.`);
      case "too_many_pending":
        return ephemeral(`You already have ${MAX_PENDING_PER_USER} pending invite requests. Please wait for them to be reviewed first.`);
      case "rate_limited":
        return ephemeral("You've submitted too many requests recently. Please try again later.");
    }
  }

  const card = requestCard({
    requestId: created.requestId,
    regno: created.regno,
    discordUserId: params.actorUserId,
    discordUsername: params.actorUsername,
    note: created.note,
    status: "pending",
  });

  if (created.inline) {
    return channelMessage(card);
  }

  const posted = await postChannelMessage(created.reviewChannelId, card);
  if (!posted.ok) {
    await ctx.runMutation(internal.discord.deletePendingRequest, {
      requestId: created.requestId as Id<"inviteRequests">,
    });
    logError({ regno: created.regno }, `discord: failed to post review card: ${posted.error}`);
    return ephemeral("Could not forward your request to the review channel right now. Please try again later.");
  }

  if (posted.messageId) {
    await ctx.runMutation(internal.discord.attachReviewMessage, {
      requestId: created.requestId as Id<"inviteRequests">,
      reviewMessageId: posted.messageId,
    });
  }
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
        return ephemeral(`Invalid registration number(s): ${invalid.map((x) => `\`${x}\``).join(", ")}.`);
      }
      const res = await ctx.runMutation(internal.discord.adminAllow, {
        regnos: tokens,
        note: str(opts.note),
        decidedBy: params.actorUserId,
      });
      const parts: string[] = [];
      if (res.added.length > 0) parts.push(`Invited: ${res.added.map((r) => `\`${r}\``).join(", ")}`);
      if (res.alreadyInvited.length > 0) parts.push(`Already invited: ${res.alreadyInvited.map((r) => `\`${r}\``).join(", ")}`);
      if (res.approvedRequests > 0) parts.push(`Auto-approved ${res.approvedRequests} pending request(s).`);
      return ephemeral(parts.join("\n") || "No changes made.");
    }

    case "revoke": {
      const regno = accountId(str(opts.regno) ?? "");
      if (!regno) return ephemeral("Provide a registration number to revoke.");
      const res = await ctx.runMutation(internal.discord.adminRevoke, { regno });
      const status = res.removed ? `Removed \`${res.regno}\` from the invite list.` : `\`${res.regno}\` was not on the invite list.`;
      const unlinked = res.unlinked > 0 ? ` Unlinked ${res.unlinked} phone(s).` : "";
      return ephemeral(`${status}${unlinked}`);
    }

    case "check": {
      const regno = accountId(str(opts.regno) ?? "");
      if (!regno) return ephemeral("Provide a registration number to check.");
      const info = await ctx.runQuery(internal.discord.checkRegno, { regno });
      const lines = [
        `**\`${info.regno}\`**`,
        `Invited: ${info.invited ? "Yes" : "No"}${info.inviteNote ? ` (${info.inviteNote})` : ""}`,
        `Account exists: ${info.hasAccount ? "Yes" : "No"}`,
        info.pendingRequest
          ? `Pending request: <@${info.pendingRequest.discordUserId}> (${info.pendingRequest.discordUsername})${info.pendingRequest.note ? ` — ${info.pendingRequest.note}` : ""}`
          : "Pending request: None",
      ];
      return ephemeral(lines.join("\n"));
    }

    case "mode": {
      const enabled = typeof opts.enabled === "boolean" ? opts.enabled : undefined;
      if (enabled === undefined) return ephemeral("Specify `enabled` (true/false).");
      const clearMessage = opts.clear_message === true;
      const explicitMessage = str(opts.message);
      let messageToSet: string | undefined;
      if (clearMessage) {
        messageToSet = "";
      } else if (explicitMessage !== undefined) {
        messageToSet = explicitMessage;
      } else {
        const current = await ctx.runQuery(internal.discord.statusSummary, { guildId: params.guildId });
        messageToSet = current.message ?? undefined;
      }
      const updated = await ctx.runMutation(internal.access.setInviteOnly, {
        enabled,
        ...(messageToSet !== undefined ? { message: messageToSet } : {}),
      });
      return ephemeral(
        `Invite-only mode is now **${updated.enabled ? "ON" : "OFF"}**.` +
          (updated.message ? `\nMessage: ${updated.message}` : "\nMessage: *(default)*"),
      );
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
      return ephemeral(
        [
          `Invite-only: **${s.inviteOnly ? "ON" : "OFF"}**`,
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
        const shortNote = r.note ? (r.note.length > 60 ? `${r.note.slice(0, 59)}…` : r.note) : null;
        const line = `${i + 1}. \`${r.regno}\` — <@${r.discordUserId}> (${r.discordUsername})${shortNote ? ` — ${shortNote}` : ""}`;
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
      const added = await ctx.runMutation(internal.discord.addRequestChannel, {
        guildId: params.guildId,
        channelId: target,
      });
      if (added.limitReached) return ephemeral(`Maximum of ${MAX_REQUEST_CHANNELS} request channels reached.`);
      const posted = await postChannelMessage(target, panelMessage());
      if (!posted.ok) {
        logError({}, `discord: failed to post panel to ${target}: ${posted.error}`);
        return ephemeral(`Could not post the invite panel to <#${target}>. Check the bot's channel permissions.`);
      }
      return ephemeral(`Posted the invite request panel in <#${target}> and enabled requests there.`);
    }

    default:
      return ephemeral(`Unknown subcommand \`${subName}\`.`);
  }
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
  if (!isDiscordSnowflake(actorUserId)) {
    return ephemeral("Could not identify your Discord account.");
  }

  const data = asObj(body.data);

  // Type 2: APPLICATION_COMMAND (`/request`, `/invite`).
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

  // Type 3: MESSAGE_COMPONENT (panel button, Approve/Deny buttons).
  if (body.type === 3) {
    const customId = str(data?.custom_id) ?? "";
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
        return ephemeral(`This request for \`${decided.request.regno}\` was already ${decided.request.status}.`);
      }
      const card = requestCard(decided.request);
      if (decided.request.inline) {
        const content =
          decision === "approved"
            ? `<@${decided.request.discordUserId}> Your invite request for \`${decided.request.regno}\` has been approved! You can now sign in to Vitap Mate.`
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
    if (customId === "inv:submit_modal") {
      const values = modalValues(data?.components);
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
