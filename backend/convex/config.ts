// Public client config for phones (`config:status`, also served as `GET /v1/config` with an
// ETag) and the internal admin mutations behind the Discord Control Panel and `bunx convex run`.
// Every change refreshes the posted Control Panel messages.

import { v } from "convex/values";
import { internal } from "./_generated/api";
import { type MutationCtx, internalMutation, internalQuery, query } from "./_generated/server";
import { badRequest } from "./lib/errors";
import {
  CLIENT_CONFIG_KEY,
  type ClientConfigPayload,
  type ClientNotice,
  DEFAULT_PLAY_URL,
  DEFAULT_SIDELOAD_URL,
  DEFAULT_VERSION_POLICY,
  type KillSwitch,
  LIMITS,
  NOTICE_CHANNELS,
  type VersionPolicy,
  cleanBuild,
  cleanExpiresAt,
  cleanHttpsUrl,
  cleanScope,
  cleanText,
  readPublicClientConfig,
  requireText,
  versionPolicyRow,
} from "./lib/clientConfig";
import { log, now } from "./lib/util";

const nullableNumber = v.optional(v.union(v.number(), v.null()));
const nullableString = v.optional(v.union(v.string(), v.null()));
const severity = v.union(v.literal("info"), v.literal("warning"), v.literal("danger"));
const channel = v.union(v.literal("play"), v.literal("sideload"), v.literal("debug"));

/** Live public config. Takes `{}` and no `flow`, needs no auth, so every phone shares one
 * subscription in Convex's reactive cache. */
export const status = query({
  args: {},
  handler: (ctx): Promise<ClientConfigPayload> => readPublicClientConfig(ctx),
});

/** The same payload for `GET /v1/config` and the Control Panel. */
export const adminSnapshot = internalQuery({
  args: {},
  handler: (ctx): Promise<ClientConfigPayload> => readPublicClientConfig(ctx),
});

/** Best effort: re-renders posted Control Panels, only when one was posted. */
async function refreshPanels(ctx: MutationCtx): Promise<void> {
  const rows = await ctx.db.query("discordConfig").collect();
  if (rows.some((row) => row.controlChannelId && row.controlMessageId)) {
    await ctx.scheduler.runAfter(0, internal.discord.refreshControlPanels, {});
  }
}

const orUndefined = <T>(value: T | null): T | undefined => value ?? undefined;

/** Turns a kill-switch on for `scope`, replacing whatever it held (omitted fields are cleared).
 * `belowBuild` limits it to older builds; `expiresAt` lifts it on its own. */
export const setKillSwitch = internalMutation({
  args: {
    scope: v.string(),
    belowBuild: nullableNumber,
    title: nullableString,
    message: nullableString,
    noticeId: nullableString,
    expiresAt: nullableNumber,
  },
  handler: async (ctx, args): Promise<KillSwitch> => {
    const at = now();
    const scope = cleanScope(args.scope);
    const view: KillSwitch = {
      scope,
      belowBuild: args.belowBuild == null ? null : cleanBuild(args.belowBuild, "belowBuild"),
      title: cleanText(args.title, LIMITS.title, "title"),
      message: cleanText(args.message, LIMITS.message, "message"),
      noticeId: args.noticeId?.trim() ? cleanScope(args.noticeId, "noticeId") : null,
      expiresAt: args.expiresAt == null ? null : cleanExpiresAt(args.expiresAt, at),
    };
    const fields = {
      enabled: true,
      belowBuild: orUndefined(view.belowBuild),
      title: orUndefined(view.title),
      message: orUndefined(view.message),
      noticeId: orUndefined(view.noticeId),
      expiresAt: orUndefined(view.expiresAt),
      updatedAt: at,
    };
    const existing = await ctx.db
      .query("killSwitches")
      .withIndex("by_scope", (q) => q.eq("scope", scope))
      .unique();
    if (existing) await ctx.db.replace(existing._id, { scope, ...fields });
    else await ctx.db.insert("killSwitches", { scope, ...fields });
    log({}, `config: kill-switch ${scope} on${view.belowBuild ? ` below ${view.belowBuild}` : ""}`);
    await refreshPanels(ctx);
    return view;
  },
});

/** Turns a kill-switch off (the row stays, disabled). */
export const clearKillSwitch = internalMutation({
  args: { scope: v.string() },
  handler: async (ctx, args): Promise<{ cleared: boolean }> => {
    const scope = cleanScope(args.scope);
    const existing = await ctx.db
      .query("killSwitches")
      .withIndex("by_scope", (q) => q.eq("scope", scope))
      .unique();
    if (!existing?.enabled) return { cleared: false };
    await ctx.db.patch(existing._id, { enabled: false, updatedAt: now() });
    log({}, `config: kill-switch ${scope} off`);
    await refreshPanels(ctx);
    return { cleared: true };
  },
});

function slug(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 40);
}

/** Creates a notice (revision 1) or replaces one and bumps its revision, so phones that
 * dismissed it show it again. Without `noticeId` one is made from the title. */
export const upsertNotice = internalMutation({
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
  handler: async (ctx, args): Promise<ClientNotice> => {
    const at = now();
    const title = requireText(args.title, LIMITS.title, "title");
    const shortMessage = requireText(args.shortMessage, LIMITS.shortMessage, "shortMessage");
    const noticeId = args.noticeId?.trim() ? cleanScope(args.noticeId, "noticeId") : `${slug(title) || "notice"}-${at.toString(36)}`;
    const body = cleanText(args.body, LIMITS.body, "body") ?? shortMessage;
    const belowBuild = args.belowBuild == null ? null : cleanBuild(args.belowBuild, "belowBuild");
    const minBuild = args.minBuild == null ? null : cleanBuild(args.minBuild, "minBuild");
    if (belowBuild !== null && minBuild !== null && minBuild >= belowBuild) badRequest("minBuild must be below belowBuild.");
    let channels: ClientNotice["channels"] = null;
    if (args.channels != null) {
      if (args.channels.length === 0) badRequest("channels must list at least one channel, or be null for all.");
      channels = NOTICE_CHANNELS.filter((c) => args.channels!.includes(c));
    }
    const actionUrl = args.actionUrl?.trim() ? cleanHttpsUrl(args.actionUrl, "actionUrl") : null;
    const actionLabel = cleanText(args.actionLabel, LIMITS.actionLabel, "actionLabel");
    if ((actionUrl === null) !== (actionLabel === null)) badRequest("actionLabel and actionUrl go together.");
    const affectedScopes = [...new Set((args.affectedScopes ?? []).map((s) => cleanScope(s)))].sort();
    if (affectedScopes.length > LIMITS.affectedScopes) badRequest(`affectedScopes holds at most ${LIMITS.affectedScopes} scopes.`);
    const expiresAt = args.expiresAt == null ? null : cleanExpiresAt(args.expiresAt, at);

    const existing = await ctx.db
      .query("clientNotices")
      .withIndex("by_noticeId", (q) => q.eq("noticeId", noticeId))
      .unique();
    const revision = existing ? existing.revision + 1 : 1;
    const view: ClientNotice = {
      id: noticeId,
      revision,
      severity: args.severity,
      title,
      shortMessage,
      body,
      belowBuild,
      minBuild,
      channels,
      dismissible: args.dismissible ?? true,
      actionLabel,
      actionUrl,
      affectedScopes,
      expiresAt,
      updatedAt: at,
    };
    const row = {
      noticeId,
      revision,
      active: true,
      severity: view.severity,
      title,
      shortMessage,
      body,
      belowBuild: orUndefined(belowBuild),
      minBuild: orUndefined(minBuild),
      channels: orUndefined(channels),
      dismissible: view.dismissible,
      actionLabel: orUndefined(actionLabel),
      actionUrl: orUndefined(actionUrl),
      affectedScopes,
      expiresAt: orUndefined(expiresAt),
      updatedAt: at,
    };
    if (existing) await ctx.db.replace(existing._id, row);
    else await ctx.db.insert("clientNotices", row);
    log({}, `config: notice ${noticeId} rev ${revision}`);
    await refreshPanels(ctx);
    return view;
  },
});

/** Takes a notice down (the row stays, inactive). */
export const removeNotice = internalMutation({
  args: { noticeId: v.string() },
  handler: async (ctx, args): Promise<{ removed: boolean }> => {
    const noticeId = cleanScope(args.noticeId, "noticeId");
    const existing = await ctx.db
      .query("clientNotices")
      .withIndex("by_noticeId", (q) => q.eq("noticeId", noticeId))
      .unique();
    if (!existing?.active) return { removed: false };
    await ctx.db.patch(existing._id, { active: false, updatedAt: now() });
    log({}, `config: notice ${noticeId} removed`);
    await refreshPanels(ctx);
    return { removed: true };
  },
});

/** Updates the version policy. Omitted fields keep their value; `null` clears one (`playUrl` and
 * `sideloadUrl` go back to their defaults). */
export const setVersionPolicy = internalMutation({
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
  handler: async (ctx, args): Promise<VersionPolicy> => {
    const at = now();
    const existing = await versionPolicyRow(ctx);
    const prev = existing?.versionPolicy ?? DEFAULT_VERSION_POLICY;
    /** Omitted keeps `prev`, null gives `cleared`, a value is cleaned. */
    const pick = <A, R>(value: A | null | undefined, prev: R, cleared: R, clean: (value: A) => R): R =>
      value === undefined ? prev : value === null ? cleared : clean(value);
    const url = (what: string, fallback: string) => (s: string) => (s.trim() ? cleanHttpsUrl(s, what) : fallback);
    const next: VersionPolicy = {
      minBuild: pick(args.minBuild, prev.minBuild, null, (n) => cleanBuild(n, "minBuild")),
      latestBuild: pick(args.latestBuild, prev.latestBuild, null, (n) => cleanBuild(n, "latestBuild")),
      latestVersion: pick(args.latestVersion, prev.latestVersion, null, (s) => cleanText(s, LIMITS.latestVersion, "latestVersion")),
      allowOfflineRead: args.allowOfflineRead ?? prev.allowOfflineRead,
      playUrl: pick(args.playUrl, prev.playUrl, DEFAULT_PLAY_URL, url("playUrl", DEFAULT_PLAY_URL)),
      sideloadUrl: pick(args.sideloadUrl, prev.sideloadUrl, DEFAULT_SIDELOAD_URL, url("sideloadUrl", DEFAULT_SIDELOAD_URL)),
      noticeId: pick(args.noticeId, prev.noticeId, null, (s) => (s.trim() ? cleanScope(s, "noticeId") : null)),
      note: pick(args.note, prev.note, null, (s) => cleanText(s, LIMITS.note, "note")),
    };
    if (next.minBuild !== null && next.latestBuild !== null && next.minBuild > next.latestBuild) {
      badRequest("minBuild must not be above latestBuild.");
    }
    if (existing) await ctx.db.patch(existing._id, { versionPolicy: next, updatedAt: at });
    else await ctx.db.insert("clientConfig", { key: CLIENT_CONFIG_KEY, versionPolicy: next, updatedAt: at });
    log({}, `config: version policy min=${next.minBuild ?? "-"} latest=${next.latestBuild ?? "-"}`);
    await refreshPanels(ctx);
    return next;
  },
});
