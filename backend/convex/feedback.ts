// Feedback: a student's conversations with the developer. The app lists, opens
// and answers them; the developer answers from the private Discord feedback
// channel, where each thread has one card (discord.ts handles the clicks).

import { type Infer, v } from "convex/values";
import { internal } from "./_generated/api";
import type { Doc, Id } from "./_generated/dataModel";
import { type MutationCtx, type QueryCtx, internalAction, internalMutation, internalQuery, mutation, query } from "./_generated/server";
import { phoneRows } from "./lib/accounts";
import { cleanPackHash, packInteger } from "./lib/clientConfig";
import { randomBytes } from "./lib/crypto";
import { editChannelMessage, postChannelMessage } from "./lib/discordApi";
import {
  CARD_RECENT,
  FEEDBACK_STATUSES,
  type FeedbackCard,
  type FeedbackThread,
  MAX_FEEDBACK_BODY,
  SHORT_ID_ALPHABET,
  clip,
  feedbackCard,
  feedbackReplyNotice,
} from "./lib/discordFeedback";
import { isDiscordSnowflake } from "./lib/discordVerify";
import { badRequest, fail } from "./lib/errors";
import { caller, realCaller } from "./lib/identity";
import { notify } from "./lib/notify";
import { rateLimits } from "./lib/rateLimits";
import { log, logWarn, now } from "./lib/util";
import { feedbackCategory, feedbackDiagnostics, feedbackStatus } from "./schema";

const MAX_TITLE = 120;
const MAX_PREVIEW = 140;
/** Max UTF-8 bytes kept in temporary `feedbackLogs` before attaching to Discord and sweeping. */
export const MAX_FEEDBACK_LOGS_BYTES = 200_000;
/** Backstop expiry if Discord cannot accept the log attachment immediately. */
export const FEEDBACK_LOG_TTL_SECS = 24 * 3600;
/** Threads the app lists, and messages it gets of each. */
const LIST_THREADS = 50;
const LIST_MESSAGES = 50;
/** Threads `/feedback list` shows. */
const ADMIN_LIST = 25;

// ---- the student ---------------------------------------------------------------------------

/** The student's threads, newest activity first, each with its latest messages oldest first. Live;
 * empty for the demo. */
export const list = query({
  args: {},
  handler: async (ctx) => {
    const me = await caller(ctx);
    const account = me.account;
    if (!account) return { registrationNumber: me.regno, unreadCount: 0, threads: [] };
    const rows = await ctx.db
      .query("feedbackThreads")
      .withIndex("by_account", (q) => q.eq("accountId", account._id))
      .order("desc")
      .take(LIST_THREADS);
    const threads = await Promise.all(
      rows.map(async (row) => ({
        id: row._id as string,
        shortId: row.shortId,
        category: row.category,
        title: row.title,
        status: row.status,
        diagnostics: row.diagnostics ?? null,
        logsAttached: row.hasLogs ?? false,
        lastMessagePreview: row.lastMessagePreview,
        lastSender: row.lastSender,
        unread: row.unreadForStudent,
        messageCount: row.messageCount,
        createdAt: row.createdAt,
        updatedAt: row.updatedAt,
        messages: (await latestMessages(ctx, row._id, LIST_MESSAGES)).map((m) => ({ id: m._id as string, sender: m.sender, body: m.body, createdAt: m.createdAt })),
      })),
    );
    return { registrationNumber: me.regno, unreadCount: threads.filter((thread) => thread.unread).length, threads };
  },
});

export const create = mutation({
  args: {
    flow: v.string(),
    category: feedbackCategory,
    title: v.string(),
    body: v.string(),
    diagnostics: v.optional(feedbackDiagnostics),
    logs: v.optional(v.string()),
  },
  handler: async (ctx, args): Promise<{ id: string; shortId: string }> => {
    const me = await realCaller(ctx);
    await limited(ctx, "feedbackCreate", me.account._id);
    const title = args.title.trim().replace(/\s+/g, " ");
    if (!title || [...title].length > MAX_TITLE) return badRequest(`title must be 1 to ${MAX_TITLE} characters.`);
    const body = messageBody(args.body) ?? badRequest(`body must be 1 to ${MAX_FEEDBACK_BODY} characters.`);
    const logs = args.logs ? tailLogs(args.logs) : null;
    const at = now();
    const shortId = await freshShortId(ctx);
    const threadId = await ctx.db.insert("feedbackThreads", {
      accountId: me.account._id,
      shortId,
      category: args.category,
      title,
      status: "open",
      ...(args.diagnostics ? { diagnostics: cleanDiagnostics(args.diagnostics) } : {}),
      ...(logs ? { hasLogs: true } : {}),
      lastMessagePreview: preview(body),
      lastSender: "student",
      unreadForStudent: false,
      messageCount: 1,
      createdAt: at,
      updatedAt: at,
    });
    await ctx.db.insert("feedbackMessages", { threadId, accountId: me.account._id, sender: "student", body, createdAt: at });
    if (logs) {
      await ctx.db.insert("feedbackLogs", {
        threadId,
        accountId: me.account._id,
        content: logs,
        createdAt: at,
        expiresAt: at + FEEDBACK_LOG_TTL_SECS,
      });
    }
    await ctx.scheduler.runAfter(0, internal.feedback.syncToDiscord, { threadId, kind: "created" });
    log({ flow: args.flow, regno: me.regno }, `feedback: ${shortId} opened (${args.category}${logs ? ", with logs" : ""})`);
    return { id: threadId, shortId };
  },
});

/** The student answers; a replied or resolved thread opens again. */
export const reply = mutation({
  args: { flow: v.string(), threadId: v.string(), body: v.string() },
  handler: async (ctx, args) => {
    const me = await realCaller(ctx);
    await limited(ctx, "feedbackReply", me.account._id);
    const body = messageBody(args.body) ?? badRequest(`body must be 1 to ${MAX_FEEDBACK_BODY} characters.`);
    const thread = await ownThread(ctx, args.threadId, me.account._id);
    await addMessage(ctx, thread, "student", body, thread.status === "planned" ? "planned" : "open");
    await ctx.scheduler.runAfter(0, internal.feedback.syncToDiscord, { threadId: thread._id, kind: "student_reply" });
    log({ flow: args.flow, regno: me.regno }, `feedback: ${thread.shortId} answered by the student`);
    return null;
  },
});

export const markRead = mutation({
  args: { flow: v.string(), threadId: v.string() },
  handler: async (ctx, { flow, threadId }) => {
    const me = await realCaller(ctx);
    const thread = await ownThread(ctx, threadId, me.account._id);
    if (!thread.unreadForStudent) return null;
    await ctx.db.patch(thread._id, { unreadForStudent: false });
    log({ flow, regno: me.regno }, `feedback: ${thread.shortId} read`);
    return null;
  },
});

async function limited(ctx: MutationCtx, name: "feedbackCreate" | "feedbackReply", accountId: Id<"accounts">): Promise<void> {
  const { ok, retryAfter } = await rateLimits.limit(ctx, name, { key: accountId });
  if (!ok) fail("rate_limited", "You've sent a lot of feedback just now; try again later.", { retryAfterMs: retryAfter });
}

async function ownThread(ctx: QueryCtx, threadId: string, accountId: Id<"accounts">): Promise<FeedbackThread> {
  const id = ctx.db.normalizeId("feedbackThreads", threadId);
  const thread = id && (await ctx.db.get(id));
  if (!thread || thread.accountId !== accountId) return fail("not_found", "No such feedback.");
  return thread;
}

// ---- shared --------------------------------------------------------------------------------

/** A message's text, trimmed; null when empty or too long. */
function messageBody(raw: string): string | null {
  const body = raw.trim();
  return body && [...body].length <= MAX_FEEDBACK_BODY ? body : null;
}

const preview = (body: string) => clip(body.replace(/\s+/g, " "), MAX_PREVIEW);

/** Trims and caps an attached log tail to `MAX_FEEDBACK_LOGS_BYTES` UTF-8 bytes at a newline
 * boundary so oversized client logs stay valid JSONL. */
function tailLogs(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const bytes = new TextEncoder().encode(trimmed);
  if (bytes.byteLength <= MAX_FEEDBACK_LOGS_BYTES) return trimmed;
  let start = bytes.byteLength - MAX_FEEDBACK_LOGS_BYTES;
  // Advance past any UTF-8 continuation bytes so decoding stays valid.
  while (start < bytes.byteLength && (bytes[start]! & 0xc0) === 0x80) start++;
  let tail = new TextDecoder().decode(bytes.subarray(start));
  const nl = tail.indexOf("\n");
  if (nl >= 0 && nl + 1 < tail.length) tail = tail.slice(nl + 1);
  return tail.trim() || null;
}

/** One line each and short: they are shown on the Discord card. */
function cleanDiagnostics(d: Infer<typeof feedbackDiagnostics>): Infer<typeof feedbackDiagnostics> {
  const line = (text: string, max: number) => clip(text.replace(/[\s\p{Cc}]+/gu, " ").trim(), max);
  return {
    appVersion: line(d.appVersion, 40),
    buildCode: Number.isSafeInteger(d.buildCode) && d.buildCode >= 0 ? d.buildCode : 0,
    route: line(d.route, 120),
    platform: line(d.platform, 40),
    osVersion: line(d.osVersion, 40),
    packVersion: d.packVersion === undefined ? undefined : packInteger(d.packVersion, "packVersion"),
    packSha256: d.packSha256 === undefined ? undefined : cleanPackHash(d.packSha256, "packSha256"),
    packChannel: d.packChannel,
    packHealth: d.packHealth,
  };
}

async function freshShortId(ctx: MutationCtx): Promise<string> {
  for (;;) {
    const shortId = `FB${Array.from(randomBytes(4), (b) => SHORT_ID_ALPHABET[b & 31]).join("")}`;
    if (!(await byShortId(ctx, shortId))) return shortId;
  }
}

/** The thread of a short id, as typed into Discord. */
async function byShortId(ctx: QueryCtx, shortId: string): Promise<FeedbackThread | null> {
  return ctx.db
    .query("feedbackThreads")
    .withIndex("by_shortId", (q) => q.eq("shortId", shortId.trim().toUpperCase()))
    .unique();
}

/** The thread's latest messages, oldest first. */
async function latestMessages(ctx: QueryCtx, threadId: Id<"feedbackThreads">, count: number): Promise<Doc<"feedbackMessages">[]> {
  const rows = await ctx.db
    .query("feedbackMessages")
    .withIndex("by_thread", (q) => q.eq("threadId", threadId))
    .order("desc")
    .take(count);
  return rows.reverse();
}

async function addMessage(ctx: MutationCtx, thread: FeedbackThread, sender: "student" | "dev", body: string, status: FeedbackThread["status"]): Promise<void> {
  const at = now();
  await ctx.db.insert("feedbackMessages", { threadId: thread._id, accountId: thread.accountId, sender, body, createdAt: at });
  await ctx.db.patch(thread._id, {
    status,
    unreadForStudent: sender === "dev",
    lastSender: sender,
    lastMessagePreview: preview(body),
    messageCount: thread.messageCount + 1,
    updatedAt: at,
  });
}

// ---- the developer, from Discord -----------------------------------------------------------

async function cardOf(ctx: QueryCtx, threadId: Id<"feedbackThreads">): Promise<FeedbackCard | null> {
  const thread = await ctx.db.get(threadId);
  const account = thread && (await ctx.db.get(thread.accountId));
  if (!thread || !account) return null;
  const opening = await ctx.db
    .query("feedbackMessages")
    .withIndex("by_thread", (q) => q.eq("threadId", threadId))
    .first();
  const recent = (await latestMessages(ctx, threadId, CARD_RECENT)).filter((m) => m._id !== opening?._id);
  const { shortId, category, title, status, diagnostics, hasLogs, discordChannelId, discordMessageId, messageCount, createdAt } = thread;
  return {
    shortId,
    category,
    title,
    status,
    diagnostics,
    hasLogs,
    discordChannelId,
    discordMessageId,
    messageCount,
    createdAt,
    regno: account.regno,
    opening: opening?.body ?? "",
    recent: recent.map(({ sender, body }) => ({ sender, body })),
  };
}

/** The private channel cards go to: the configured guild's (or the first guild that has one when
 * no guild is configured), else `DISCORD_FEEDBACK_CHANNEL_ID`. */
async function feedbackChannel(ctx: QueryCtx): Promise<string | null> {
  const guildId = (process.env.DISCORD_GUILD_ID ?? "").trim();
  const row = guildId
    ? await configOf(ctx, guildId)
    : (await ctx.db.query("discordConfig").collect()).find((r) => r.feedbackChannelId !== undefined);
  const fallback = (process.env.DISCORD_FEEDBACK_CHANNEL_ID ?? "").trim();
  return row?.feedbackChannelId ?? (isDiscordSnowflake(fallback) ? fallback : null);
}

async function configOf(ctx: QueryCtx, guildId: string): Promise<Doc<"discordConfig"> | null> {
  return ctx.db
    .query("discordConfig")
    .withIndex("by_guild", (q) => q.eq("guildId", guildId))
    .unique();
}

export const getForDiscord = internalQuery({
  args: { threadId: v.id("feedbackThreads") },
  handler: async (
    ctx,
    { threadId },
  ): Promise<{ card: FeedbackCard; channelId: string | null; pendingLogs: { id: Id<"feedbackLogs">; content: string } | null } | null> => {
    const card = await cardOf(ctx, threadId);
    if (!card) return null;
    const logRow = await ctx.db
      .query("feedbackLogs")
      .withIndex("by_thread", (q) => q.eq("threadId", threadId))
      .first();
    return {
      card,
      channelId: await feedbackChannel(ctx),
      pendingLogs: logRow ? { id: logRow._id, content: logRow.content } : null,
    };
  },
});

export const deleteLogs = internalMutation({
  args: { logId: v.id("feedbackLogs") },
  handler: async (ctx, { logId }) => {
    if (await ctx.db.get(logId)) await ctx.db.delete(logId);
  },
});

export const titleOf = internalQuery({
  args: { shortId: v.string() },
  handler: async (ctx, { shortId }): Promise<string | null> => (await byShortId(ctx, shortId))?.title ?? null,
});

export const recordDiscordMessage = internalMutation({
  args: { threadId: v.id("feedbackThreads"), channelId: v.string(), messageId: v.string() },
  handler: async (ctx, { threadId, channelId, messageId }) => {
    // The account may have been deleted while the card was being posted.
    if (await ctx.db.get(threadId)) await ctx.db.patch(threadId, { discordChannelId: channelId, discordMessageId: messageId });
  },
});

/** Posts the thread's card, or brings it up to date; a student's reply also gets a notice. Quiet
 * without `DISCORD_BOT_TOKEN`.
 * shortcut: a failed call is logged, not retried (the thread's next change posts the card, and
 * `/feedback list` shows it meanwhile); add retries if cards go missing. */
export const syncToDiscord = internalAction({
  args: { threadId: v.id("feedbackThreads"), kind: v.union(v.literal("created"), v.literal("student_reply"), v.literal("dev_reply"), v.literal("status")) },
  handler: async (ctx, { threadId, kind }): Promise<void> => {
    if (!(process.env.DISCORD_BOT_TOKEN ?? "").trim()) return;
    const found = await ctx.runQuery(internal.feedback.getForDiscord, { threadId });
    if (!found) return;
    const { card, channelId, pendingLogs } = found;
    const trace = { regno: card.regno };
    const logFiles = pendingLogs
      ? [{ filename: `feedback-${card.shortId}-logs.jsonl`, contentType: "application/x-ndjson", content: pendingLogs.content }]
      : undefined;
    if (card.discordChannelId && card.discordMessageId) {
      const edited = await editChannelMessage(card.discordChannelId, card.discordMessageId, feedbackCard(card));
      if (!edited.ok) logWarn(trace, `feedback: could not update the card of ${card.shortId}: ${edited.error}`);
      // 404: someone deleted the card, so the thread gets a new one below.
      if (edited.ok || edited.status !== 404) {
        const target = channelId ?? card.discordChannelId;
        if (pendingLogs && logFiles) {
          const uploaded = await postChannelMessage(
            target,
            {
              content: `App logs for **${card.shortId}**`,
              ...(card.discordChannelId === target
                ? { message_reference: { message_id: card.discordMessageId, fail_if_not_exists: false } }
                : {}),
            },
            { files: logFiles },
          );
          if (uploaded.ok) await ctx.runMutation(internal.feedback.deleteLogs, { logId: pendingLogs.id });
          else logWarn(trace, `feedback: could not upload logs for ${card.shortId}: ${uploaded.error}`);
        }
        if (kind !== "student_reply") return;
        const noticed = await postChannelMessage(target, feedbackReplyNotice(card, target));
        if (!noticed.ok) logWarn(trace, `feedback: could not post the reply notice of ${card.shortId}: ${noticed.error}`);
        return;
      }
    }
    if (!channelId) {
      logWarn(trace, `feedback: no Discord feedback channel is set; ${card.shortId} has no card`);
      return;
    }
    const posted = await postChannelMessage(channelId, feedbackCard(card), logFiles ? { files: logFiles } : undefined);
    if (!posted.ok) {
      logWarn(trace, `feedback: could not post the card of ${card.shortId}: ${posted.error}`);
    } else {
      if (isDiscordSnowflake(posted.messageId)) {
        await ctx.runMutation(internal.feedback.recordDiscordMessage, { threadId, channelId, messageId: posted.messageId });
      }
      if (pendingLogs) {
        await ctx.runMutation(internal.feedback.deleteLogs, { logId: pendingLogs.id });
      }
    }
  },
});

type DevResult = { ok: true; card: FeedbackCard } | { ok: false; reason: "not_found" | "invalid_body" };

/** Updates the card, tells the student's phones when there is news for them, and answers with the
 * card as it is now. */
async function afterDevChange(ctx: MutationCtx, thread: FeedbackThread, kind: "dev_reply" | "status", news: string | null): Promise<DevResult> {
  await ctx.scheduler.runAfter(0, internal.feedback.syncToDiscord, { threadId: thread._id, kind });
  if (news !== null) {
    for (const phone of await phoneRows(ctx, thread.accountId)) {
      await notify(ctx, phone.deviceId, "feedback_reply", { threadId: thread._id, shortId: thread.shortId, title: thread.title, preview: news });
    }
  }
  const card = await cardOf(ctx, thread._id);
  return card ? { ok: true, card } : { ok: false, reason: "not_found" };
}

/** The developer's answer. A planned thread stays planned unless `status` says otherwise. */
export const devReply = internalMutation({
  args: { shortId: v.string(), body: v.string(), actorUserId: v.string(), status: v.optional(v.union(v.literal("replied"), v.literal("planned"), v.literal("resolved"))) },
  handler: async (ctx, args): Promise<DevResult> => {
    const body = messageBody(args.body);
    if (body === null) return { ok: false, reason: "invalid_body" };
    const thread = await byShortId(ctx, args.shortId);
    if (!thread) return { ok: false, reason: "not_found" };
    await addMessage(ctx, thread, "dev", body, args.status ?? (thread.status === "planned" ? "planned" : "replied"));
    log({}, `feedback: ${thread.shortId} answered by ${args.actorUserId}`);
    return afterDevChange(ctx, thread, "dev_reply", preview(body));
  },
});

/** What the student's phone says when the status changes; reopening is no news to them. */
const STATUS_NEWS = { open: null, planned: "This is now planned.", resolved: "This is now resolved." } as const;

export const devSetStatus = internalMutation({
  args: { shortId: v.string(), status: v.union(v.literal("open"), v.literal("planned"), v.literal("resolved")), actorUserId: v.string() },
  handler: async (ctx, { shortId, status, actorUserId }): Promise<DevResult> => {
    const thread = await byShortId(ctx, shortId);
    if (!thread) return { ok: false, reason: "not_found" };
    // A second click on an old card: nothing changed, so no second notification.
    if (thread.status === status) return afterDevChange(ctx, thread, "status", null);
    await ctx.db.patch(thread._id, { status, unreadForStudent: STATUS_NEWS[status] !== null, updatedAt: now() });
    log({}, `feedback: ${thread.shortId} set to ${status} by ${actorUserId}`);
    return afterDevChange(ctx, thread, "status", STATUS_NEWS[status]);
  },
});

/** The threads with the latest activity, newest first, for `/feedback list`. */
export const listRecentAdmin = internalQuery({
  args: { status: v.optional(feedbackStatus) },
  handler: async (ctx, { status }) => {
    const groups = await Promise.all(
      (status ? [status] : FEEDBACK_STATUSES).map((each) =>
        ctx.db
          .query("feedbackThreads")
          .withIndex("by_status_updatedAt", (q) => q.eq("status", each))
          .order("desc")
          .take(ADMIN_LIST),
      ),
    );
    const rows = groups.flat().sort((a, b) => b.updatedAt - a.updatedAt).slice(0, ADMIN_LIST);
    return Promise.all(
      rows.map(async (row) => ({
        shortId: row.shortId,
        regno: (await ctx.db.get(row.accountId))?.regno ?? "unknown",
        category: row.category,
        title: row.title,
        status: row.status,
        lastSender: row.lastSender,
        updatedAt: row.updatedAt,
      })),
    );
  },
});

export const setFeedbackChannel = internalMutation({
  args: { guildId: v.string(), channelId: v.string() },
  handler: async (ctx, { guildId, channelId }) => {
    if (!isDiscordSnowflake(guildId) || !isDiscordSnowflake(channelId)) return badRequest("guildId and channelId must be Discord ids.");
    const row = await configOf(ctx, guildId);
    if (row) await ctx.db.patch(row._id, { feedbackChannelId: channelId, updatedAt: now() });
    else await ctx.db.insert("discordConfig", { guildId, requestChannelIds: [], feedbackChannelId: channelId, updatedAt: now() });
    return { feedbackChannelId: channelId };
  },
});
