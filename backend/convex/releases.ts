// Automated release watcher & idempotent multi-channel announcement fan-out.
// 1. CI (or local CLI) registers a release via `POST /internal/releases/register` -> `releases:register`.
// 2. Every 10 min, `releases:pollPlay` checks Google Play's `applications.tracks.releases.list`
//    for pending releases (zero network calls when none are pending).
// 3. Once Play reports `PUBLISHED` (or an admin taps Announce in Discord `/control`),
//    `releases:announce` runs idempotently across Discord `#◆・app-updates`, GitHub draft
//    Release publish, and `config:setVersionPolicy`.

import { v } from "convex/values";
import { internal } from "./_generated/api";
import { type MutationCtx, internalAction, internalMutation, internalQuery } from "./_generated/server";
import { crosspostChannelMessage, editChannelMessage, postChannelMessage, postInteractionFollowup } from "./lib/discordApi";
import { isDiscordSnowflake } from "./lib/discordVerify";
import { badRequest } from "./lib/errors";
import { checkPlayTrackRelease, promotePlayRelease } from "./lib/playApi";
import {
  type ReleaseSummaryView,
  buildDiscordReleasePayload,
} from "./lib/releaseFormat";
import { log, logWarn, now, parseObject, str } from "./lib/util";

const DEFAULT_GITHUB_API_URL = "https://api.github.com";
const EXTERNAL_TIMEOUT_MS = 10_000;
const STAGED_WATCH_WINDOW_SECS = 14 * 86_400;

const sectionValidator = v.object({
  title: v.string(),
  items: v.array(v.string()),
});

async function refreshPanelsIfPosted(ctx: MutationCtx): Promise<void> {
  const rows = await ctx.db.query("discordConfig").collect();
  if (rows.some((row) => row.controlChannelId && row.controlMessageId)) {
    await ctx.scheduler.runAfter(0, internal.discord.refreshControlPanels, {});
  }
}

function toSummaryView(row: {
  versionCode: number;
  versionName: string;
  track: string;
  status: "pending" | "announced" | "skipped";
  playState?: string;
  rolloutFraction?: number;
  lastCheckedAt?: number;
  lastError?: string;
  announcedAt?: number;
}): ReleaseSummaryView {
  return {
    versionCode: row.versionCode,
    versionName: row.versionName,
    track: row.track,
    status: row.status,
    playState: row.playState ?? null,
    rolloutFraction: row.rolloutFraction ?? null,
    lastCheckedAt: row.lastCheckedAt ?? null,
    lastError: row.lastError ?? null,
    announcedAt: row.announcedAt ?? null,
  };
}

/** Registers (or updates while still pending) a release to be watched on Google Play. */
export const register = internalMutation({
  args: {
    versionCode: v.number(),
    versionName: v.string(),
    track: v.optional(v.string()),
    summary: v.string(),
    sections: v.array(sectionValidator),
    githubReleaseId: v.optional(v.number()),
    githubReleaseUrl: v.optional(v.string()),
  },
  handler: async (ctx, args) => {
    if (!Number.isInteger(args.versionCode) || args.versionCode < 1) {
      badRequest("versionCode must be a positive integer.");
    }
    const versionName = args.versionName.trim();
    if (!versionName || versionName.length > 32) {
      badRequest("versionName must be 1..32 characters.");
    }
    const track = (args.track?.trim() || "production").toLowerCase();
    if (!/^[a-z0-9_-]{1,40}$/.test(track)) {
      badRequest("track must be a valid Google Play track name.");
    }
    const summary = args.summary.trim();
    if (summary.length > 2000) badRequest("summary must be at most 2000 characters.");
    const sections = args.sections
      .map((s) => ({
        title: s.title.trim().slice(0, 64),
        items: s.items.map((i) => i.trim()).filter(Boolean).slice(0, 50),
      }))
      .filter((s) => s.title.length > 0 && s.items.length > 0)
      .slice(0, 10);
    if (sections.length === 0 && !summary) {
      badRequest("release must have a summary or at least one section item.");
    }
    const githubReleaseId =
      args.githubReleaseId !== undefined && Number.isInteger(args.githubReleaseId) && args.githubReleaseId > 0
        ? args.githubReleaseId
        : undefined;
    const githubReleaseUrl = args.githubReleaseUrl?.trim().startsWith("https://")
      ? args.githubReleaseUrl.trim()
      : undefined;

    const at = now();
    const existing = await ctx.db
      .query("releases")
      .withIndex("by_versionCode", (q) => q.eq("versionCode", args.versionCode))
      .unique();

    if (existing) {
      if (existing.status === "announced") {
        // Never re-open an already-announced release; only backfill missing GitHub metadata.
        const patch: Partial<typeof existing> = {};
        if (githubReleaseId !== undefined && existing.githubReleaseId === undefined) {
          patch.githubReleaseId = githubReleaseId;
        }
        if (githubReleaseUrl !== undefined && existing.githubReleaseUrl === undefined) {
          patch.githubReleaseUrl = githubReleaseUrl;
        }
        if (Object.keys(patch).length > 0) {
          await ctx.db.patch(existing._id, { ...patch, updatedAt: at });
        }
        return { created: false, status: existing.status, versionCode: existing.versionCode };
      }
      await ctx.db.patch(existing._id, {
        versionName,
        track,
        summary,
        sections,
        status: "pending",
        lastError: undefined,
        ...(githubReleaseId !== undefined ? { githubReleaseId } : {}),
        ...(githubReleaseUrl !== undefined ? { githubReleaseUrl } : {}),
        updatedAt: at,
      });
      await refreshPanelsIfPosted(ctx);
      log({}, `releases: updated pending ${versionName} (${args.versionCode}) on ${track}`);
      return { created: false, status: "pending" as const, versionCode: args.versionCode };
    }

    await ctx.db.insert("releases", {
      versionCode: args.versionCode,
      versionName,
      track,
      summary,
      sections,
      status: "pending",
      ...(githubReleaseId !== undefined ? { githubReleaseId } : {}),
      ...(githubReleaseUrl !== undefined ? { githubReleaseUrl } : {}),
      createdAt: at,
      updatedAt: at,
    });
    await refreshPanelsIfPosted(ctx);
    log({}, `releases: registered pending ${versionName} (${args.versionCode}) on ${track}`);
    return { created: true, status: "pending" as const, versionCode: args.versionCode };
  },
});

export const getByVersionCode = internalQuery({
  args: { versionCode: v.number() },
  handler: async (ctx, { versionCode }) =>
    await ctx.db
      .query("releases")
      .withIndex("by_versionCode", (q) => q.eq("versionCode", versionCode))
      .unique(),
});

/** Latest pending release (if any), else the most recently updated release, for the Control Panel. */
export const latestSummary = internalQuery({
  args: {},
  handler: async (ctx): Promise<ReleaseSummaryView | null> => {
    const pending = await ctx.db
      .query("releases")
      .withIndex("by_status_updatedAt", (q) => q.eq("status", "pending"))
      .order("desc")
      .take(10);
    if (pending.length > 0) {
      pending.sort((a, b) => b.versionCode - a.versionCode);
      return toSummaryView(pending[0]);
    }
    const announced = await ctx.db
      .query("releases")
      .withIndex("by_status_updatedAt", (q) => q.eq("status", "announced"))
      .order("desc")
      .first();
    if (announced) return toSummaryView(announced);
    const skipped = await ctx.db
      .query("releases")
      .withIndex("by_status_updatedAt", (q) => q.eq("status", "skipped"))
      .order("desc")
      .first();
    return skipped ? toSummaryView(skipped) : null;
  },
});

/** Releases that `pollPlay` should check: all `pending` releases plus recently announced staged
 * rollouts (`rolloutFraction < 1`) so widening to 100% updates the Discord embed in place. */
export const listWatchable = internalQuery({
  args: {},
  handler: async (ctx) => {
    const pending = await ctx.db
      .query("releases")
      .withIndex("by_status_updatedAt", (q) => q.eq("status", "pending"))
      .order("desc")
      .take(10);
    const cutoff = now() - STAGED_WATCH_WINDOW_SECS;
    const recentAnnounced = await ctx.db
      .query("releases")
      .withIndex("by_status_updatedAt", (q) => q.eq("status", "announced"))
      .order("desc")
      .take(5);
    const staged = recentAnnounced.filter(
      (r) =>
        r.rolloutFraction !== undefined &&
        r.rolloutFraction < 1 &&
        (r.announcedAt ?? r.updatedAt) >= cutoff &&
        Boolean(r.discordChannelId && r.discordMessageId),
    );
    return [...pending, ...staged];
  },
});

/** Marks a pending release as skipped so the watcher stops polling and announcing it. */
export const skip = internalMutation({
  args: { versionCode: v.number() },
  handler: async (ctx, { versionCode }) => {
    const row = await ctx.db
      .query("releases")
      .withIndex("by_versionCode", (q) => q.eq("versionCode", versionCode))
      .unique();
    if (!row || row.status !== "pending") return { skipped: false };
    await ctx.db.patch(row._id, { status: "skipped", updatedAt: now() });
    await refreshPanelsIfPosted(ctx);
    log({}, `releases: skipped ${row.versionName} (${row.versionCode})`);
    return { skipped: true, versionName: row.versionName };
  },
});

export const recordPoll = internalMutation({
  args: {
    versionCode: v.number(),
    playState: v.optional(v.string()),
    rolloutFraction: v.optional(v.union(v.number(), v.null())),
    lastError: v.optional(v.union(v.string(), v.null())),
  },
  handler: async (ctx, args) => {
    const row = await ctx.db
      .query("releases")
      .withIndex("by_versionCode", (q) => q.eq("versionCode", args.versionCode))
      .unique();
    if (!row) return;
    const at = now();
    const nextPlayState = args.playState ?? row.playState;
    const nextFraction =
      args.rolloutFraction === undefined ? row.rolloutFraction : (args.rolloutFraction ?? undefined);
    const nextError = args.lastError === undefined ? row.lastError : (args.lastError ?? undefined);
    const changed =
      nextPlayState !== row.playState ||
      nextFraction !== row.rolloutFraction ||
      nextError !== row.lastError;
    await ctx.db.patch(row._id, {
      playState: nextPlayState,
      rolloutFraction: nextFraction,
      lastCheckedAt: at,
      lastError: nextError,
      updatedAt: changed ? at : row.updatedAt,
    });
    if (changed) await refreshPanelsIfPosted(ctx);
  },
});

export const recordAnnouncement = internalMutation({
  args: {
    versionCode: v.number(),
    markAnnounced: v.boolean(),
    announcedBy: v.string(),
    rolloutFraction: v.optional(v.number()),
    discordChannelId: v.optional(v.string()),
    discordMessageId: v.optional(v.string()),
    discordCrossposted: v.optional(v.boolean()),
    githubPublishedAt: v.optional(v.number()),
    githubReleaseUrl: v.optional(v.string()),
    lastError: v.optional(v.union(v.string(), v.null())),
  },
  handler: async (ctx, args) => {
    const row = await ctx.db
      .query("releases")
      .withIndex("by_versionCode", (q) => q.eq("versionCode", args.versionCode))
      .unique();
    if (!row) return;
    const at = now();
    await ctx.db.patch(row._id, {
      ...(args.markAnnounced ? { status: "announced" as const, announcedAt: row.announcedAt ?? at, announcedBy: row.announcedBy ?? args.announcedBy } : {}),
      ...(args.rolloutFraction !== undefined ? { rolloutFraction: args.rolloutFraction } : {}),
      ...(args.discordChannelId !== undefined ? { discordChannelId: args.discordChannelId } : {}),
      ...(args.discordMessageId !== undefined ? { discordMessageId: args.discordMessageId } : {}),
      ...(args.discordCrossposted !== undefined ? { discordCrossposted: args.discordCrossposted } : {}),
      ...(args.githubPublishedAt !== undefined ? { githubPublishedAt: args.githubPublishedAt } : {}),
      ...(args.githubReleaseUrl !== undefined ? { githubReleaseUrl: args.githubReleaseUrl } : {}),
      lastError: args.lastError === null ? undefined : (args.lastError ?? row.lastError),
      updatedAt: at,
    });
    await refreshPanelsIfPosted(ctx);
  },
});

/** Resolves the Discord announcement channel and optional opt-in role ping from `discordConfig`
 * (preferred) or `DISCORD_UPDATES_CHANNEL_ID` / `DISCORD_UPDATES_ROLE_ID` env vars. */
export const discordUpdatesTarget = internalQuery({
  args: {},
  handler: async (ctx): Promise<{ channelId: string | null; roleId: string | null }> => {
    const guildId = (process.env.DISCORD_GUILD_ID ?? "").trim();
    const row = guildId
      ? await ctx.db
          .query("discordConfig")
          .withIndex("by_guild", (q) => q.eq("guildId", guildId))
          .unique()
      : (await ctx.db.query("discordConfig").collect()).find((r) => Boolean(r.updatesChannelId)) ?? null;
    const envChannel = (process.env.DISCORD_UPDATES_CHANNEL_ID ?? "").trim();
    const envRole = (process.env.DISCORD_UPDATES_ROLE_ID ?? "").trim();
    const channelId = row?.updatesChannelId ?? (isDiscordSnowflake(envChannel) ? envChannel : null);
    const roleId = row?.updatesRoleId ?? (isDiscordSnowflake(envRole) ? envRole : null);
    return { channelId, roleId };
  },
});

async function publishGithubDraft(releaseId: number): Promise<{ ok: true; htmlUrl?: string } | { ok: false; error: string }> {
  const token = (process.env.GITHUB_TOKEN ?? "").trim();
  const repo = (process.env.GITHUB_REPO ?? "").trim();
  if (!token || !repo) return { ok: false, error: "GITHUB_TOKEN or GITHUB_REPO not set" };
  const base = (process.env.GITHUB_API_URL?.trim() || DEFAULT_GITHUB_API_URL).replace(/\/+$/, "");
  try {
    const res = await fetch(`${base}/repos/${repo}/releases/${releaseId}`, {
      method: "PATCH",
      headers: {
        authorization: `Bearer ${token}`,
        accept: "application/vnd.github+json",
        "content-type": "application/json",
        "user-agent": "vitapmate-convex",
      },
      body: JSON.stringify({ draft: false }),
      signal: AbortSignal.timeout(EXTERNAL_TIMEOUT_MS),
    });
    if (!res.ok) return { ok: false, error: `GitHub release publish returned ${res.status}` };
    const parsed = parseObject(await res.text());
    return { ok: true, htmlUrl: str(parsed?.html_url) };
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : "GitHub release publish failed" };
  }
}

export type AnnounceResult =
  | { ok: false; reason: "not_found" }
  | { ok: false; reason: "discord_failed"; errors: string[] }
  | { ok: true; alreadyAnnounced: true }
  | {
      ok: true;
      alreadyAnnounced: false;
      discordMessageId: string | null;
      githubPublished: boolean;
      errors: string[];
    };

export type PollPlayResult = {
  checked: number;
  announced: number;
  updated: number;
  configured?: false;
};

/** Idempotent multi-channel fan-out for a release:
 *  - Discord `#◆・app-updates` (post once, edit in place on rollout widening, optional crosspost)
 *  - Un-draft GitHub Release (if `githubReleaseId` + `GITHUB_TOKEN` + `GITHUB_REPO` are set)
 *  - Advance `config:setVersionPolicy` (`latestBuild` / `latestVersion`, forward-only) */
export const announce = internalAction({
  args: {
    versionCode: v.number(),
    announcedBy: v.string(),
    rolloutFraction: v.optional(v.number()),
    updateOnly: v.optional(v.boolean()),
  },
  handler: async (ctx, args): Promise<AnnounceResult> => {
    const row = await ctx.runQuery(internal.releases.getByVersionCode, { versionCode: args.versionCode });
    if (!row) return { ok: false as const, reason: "not_found" as const };
    const updateOnly = args.updateOnly === true;
    if (row.status === "announced" && !updateOnly) {
      return { ok: true as const, alreadyAnnounced: true as const };
    }

    const effectiveRollout = args.rolloutFraction ?? row.rolloutFraction ?? null;
    const errors: string[] = [];

    // 1. GitHub draft release publish (run before Discord so the live URL can appear in the embed).
    let githubPublishedAt = row.githubPublishedAt;
    let githubReleaseUrl = row.githubReleaseUrl;
    if (row.githubReleaseId && !githubPublishedAt && !updateOnly) {
      const gh = await publishGithubDraft(row.githubReleaseId);
      if (gh.ok) {
        githubPublishedAt = now();
        if (gh.htmlUrl) githubReleaseUrl = gh.htmlUrl;
      } else if ((process.env.GITHUB_TOKEN ?? "").trim() && (process.env.GITHUB_REPO ?? "").trim()) {
        logWarn({}, `releases: ${gh.error}`);
        errors.push(gh.error);
      }
    }

    // 2. Discord announcement (post once, edit in place if message already exists).
    const target = await ctx.runQuery(internal.releases.discordUpdatesTarget, {});
    const discordChannelId = row.discordChannelId ?? target.channelId ?? undefined;
    let discordMessageId = row.discordMessageId;
    let discordCrossposted = row.discordCrossposted;
    let discordFailed = false;

    if (discordChannelId) {
      const payload = buildDiscordReleasePayload({
        versionCode: row.versionCode,
        versionName: row.versionName,
        summary: row.summary,
        sections: row.sections,
        rolloutFraction: effectiveRollout,
        githubReleaseUrl: githubReleaseUrl ?? null,
        // Role ping only on initial post, never on edits.
        updatesRoleId: discordMessageId ? null : target.roleId,
      });
      if (discordMessageId) {
        const edited = await editChannelMessage(discordChannelId, discordMessageId, payload);
        if (!edited.ok) {
          discordFailed = true;
          errors.push(`Discord edit failed: ${edited.error}`);
          logWarn({}, `releases: Discord edit failed for ${row.versionName}: ${edited.error}`);
        }
      } else {
        const posted = await postChannelMessage(discordChannelId, payload);
        if (posted.ok && isDiscordSnowflake(posted.messageId)) {
          discordMessageId = posted.messageId;
          if ((process.env.DISCORD_CROSSPOST_UPDATES ?? "").trim().toLowerCase() === "true") {
            const xpost = await crosspostChannelMessage(discordChannelId, discordMessageId);
            if (xpost.ok) {
              discordCrossposted = true;
            } else {
              logWarn({}, `releases: crosspost skipped for ${row.versionName}: ${xpost.error}`);
            }
          }
        } else {
          discordFailed = true;
          const msg = posted.ok ? "Discord returned no message id" : posted.error;
          errors.push(`Discord post failed: ${msg}`);
          logWarn({}, `releases: Discord post failed for ${row.versionName}: ${msg}`);
        }
      }
    }

    // 3. Advance client versionPolicy (`latestBuild` / `latestVersion`), forward-only.
    if (!updateOnly && !discordFailed) {
      const currentConfig = await ctx.runQuery(internal.config.adminSnapshot, {});
      const currentLatest = currentConfig.versionPolicy.latestBuild;
      if (currentLatest === null || row.versionCode > currentLatest) {
        await ctx.runMutation(internal.config.setVersionPolicy, {
          latestBuild: row.versionCode,
          latestVersion: row.versionName,
        });
      }
    }

    const markAnnounced = !updateOnly && !discordFailed;
    await ctx.runMutation(internal.releases.recordAnnouncement, {
      versionCode: row.versionCode,
      markAnnounced,
      announcedBy: args.announcedBy,
      ...(effectiveRollout !== null ? { rolloutFraction: effectiveRollout } : {}),
      ...(discordChannelId ? { discordChannelId } : {}),
      ...(discordMessageId ? { discordMessageId } : {}),
      ...(discordCrossposted !== undefined ? { discordCrossposted } : {}),
      ...(githubPublishedAt !== undefined ? { githubPublishedAt } : {}),
      ...(githubReleaseUrl !== undefined ? { githubReleaseUrl } : {}),
      lastError: errors.length > 0 ? errors.join("; ") : null,
    });

    if (discordFailed) {
      return { ok: false as const, reason: "discord_failed" as const, errors };
    }
    log({}, `releases: ${updateOnly ? "updated rollout for" : "announced"} ${row.versionName} (${row.versionCode}) by ${args.announcedBy}`);
    return {
      ok: true as const,
      alreadyAnnounced: false as const,
      discordMessageId: discordMessageId ?? null,
      githubPublished: githubPublishedAt !== undefined,
      errors,
    };
  },
});

function minRolloutThreshold(): number {
  const raw = (process.env.RELEASE_MIN_ROLLOUT ?? "").trim();
  if (!raw) return 0;
  const n = Number(raw);
  return Number.isFinite(n) ? Math.max(0, Math.min(1, n)) : 0;
}

/** Polls Google Play for all pending releases (and recently announced staged rollouts).
 * Short-circuits with zero network calls when nothing is pending or staged. */
export const pollPlay = internalAction({
  args: {},
  handler: async (ctx): Promise<PollPlayResult> => {
    const watchable = await ctx.runQuery(internal.releases.listWatchable, {});
    if (watchable.length === 0) return { checked: 0, announced: 0, updated: 0 };

    const minRollout = minRolloutThreshold();
    let checked = 0;
    let announced = 0;
    let updated = 0;

    for (const rel of watchable) {
      const res = await checkPlayTrackRelease(rel.track, rel.versionCode);
      if (!res.ok) {
        logWarn({}, `releases: Play poll failed for ${rel.versionName} (${rel.versionCode}): ${res.error}`);
        await ctx.runMutation(internal.releases.recordPoll, {
          versionCode: rel.versionCode,
          lastError: res.error,
        });
        continue;
      }
      if (!res.configured) {
        return { checked, announced, updated, configured: false };
      }
      checked++;
      if (!res.found) {
        await ctx.runMutation(internal.releases.recordPoll, {
          versionCode: rel.versionCode,
          playState: "NOT_FOUND",
          lastError: null,
        });
        continue;
      }

      const { state, rolloutFraction } = res.release;
      await ctx.runMutation(internal.releases.recordPoll, {
        versionCode: rel.versionCode,
        playState: state,
        rolloutFraction,
        lastError: null,
      });

      if (rel.status === "pending" && state === "PUBLISHED") {
        const effective = rolloutFraction ?? 1;
        if (minRollout <= 0 || effective >= minRollout) {
          const outcome = await ctx.runAction(internal.releases.announce, {
            versionCode: rel.versionCode,
            announcedBy: "auto",
            ...(rolloutFraction !== null ? { rolloutFraction } : {}),
          });
          if (outcome.ok && !outcome.alreadyAnnounced) announced++;
        }
      } else if (
        rel.status === "announced" &&
        state === "PUBLISHED" &&
        rolloutFraction !== null &&
        (rel.rolloutFraction === undefined || rolloutFraction > rel.rolloutFraction)
      ) {
        const outcome = await ctx.runAction(internal.releases.announce, {
          versionCode: rel.versionCode,
          announcedBy: "auto",
          rolloutFraction,
          updateOnly: true,
        });
        if (outcome.ok) updated++;
      }
    }

    return { checked, announced, updated };
  },
});

/**
 * Promotes a registered release across Google Play tracks (or widens an active production rollout)
 * with an automatic `IN_REVIEW` safety guard, then posts an optional Discord ephemeral follow-up.
 */
export const promote = internalAction({
  args: {
    versionCode: v.number(),
    action: v.union(v.literal("testing"), v.literal("production"), v.literal("widen")),
    rollout: v.optional(v.number()),
    actorUserId: v.string(),
    followupAppId: v.optional(v.string()),
    followupToken: v.optional(v.string()),
  },
  handler: async (
    ctx,
    args,
  ): Promise<{ ok: boolean; inReview?: boolean; tracks?: string[]; rollout?: number; message: string }> => {
    const reply = async (message: string) => {
      if (args.followupAppId && args.followupToken) {
        await postInteractionFollowup(args.followupAppId, args.followupToken, message);
      }
    };

    const row = await ctx.runQuery(internal.releases.getByVersionCode, { versionCode: args.versionCode });
    if (!row) {
      const message = `Release \`${args.versionCode}\` is not registered in Convex.`;
      await reply(message);
      return { ok: false, message };
    }

    const res = await promotePlayRelease({
      versionCode: args.versionCode,
      action: args.action,
      rollout: args.rollout,
    });

    if (!res.ok) {
      logWarn({}, `releases: promote ${row.versionName} (${args.versionCode}) failed: ${res.error}`);
      const message = res.inReview
        ? `⛔ **Blocked:** ${res.error}`
        : `❌ Could not promote **${row.versionName}** (\`${args.versionCode}\`): ${res.error}`;
      await reply(message);
      return { ok: false, inReview: res.inReview, message };
    }

    if (!res.configured) {
      const message = "PLAY_SERVICE_ACCOUNT_JSON is not configured on Convex.";
      await reply(message);
      return { ok: false, message };
    }

    const pct = `${Math.round(res.rollout * 100)}%`;
    const summary =
      args.action === "testing"
        ? `✅ Promoted **${row.versionName}** (\`${args.versionCode}\`) to **${res.tracks.join(", ")}**.`
        : args.action === "widen"
          ? `✅ Widened **${row.versionName}** (\`${args.versionCode}\`) on **production** to **${pct}**.`
          : `✅ Promoted **${row.versionName}** (\`${args.versionCode}\`) to **${res.tracks.join(", ")}** (**${pct}** rollout). Convex will auto-announce once Google Play marks it \`PUBLISHED\`.`;

    log({}, `releases: ${args.actorUserId} ${args.action} ${row.versionName} (${args.versionCode}) -> ${res.tracks.join(", ")} (${pct})`);
    await ctx.scheduler.runAfter(0, internal.releases.pollPlay, {});
    await reply(summary);
    return { ok: true, tracks: res.tracks, rollout: res.rollout, message: summary };
  },
});
