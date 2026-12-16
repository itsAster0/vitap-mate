// Community projects: the page phones read (`page`), and the owner's draft and live copies behind
// the Discord panel. Page rules live in lib/community.ts.

import { readStreamCapped } from "@vmate/edge-kit/http";
import { type Infer, v } from "convex/values";
import { internal } from "./_generated/api";
import type { Doc, Id } from "./_generated/dataModel";
import { type ActionCtx, type MutationCtx, type QueryCtx, internalAction, internalMutation, internalQuery, mutation, query } from "./_generated/server";
import {
  CLICK_KEEP_DAYS,
  type Kind,
  MAX_APPLY_LINE,
  MAX_LINE,
  MAX_PROJECTS,
  MAX_REASON,
  MAX_WAITING,
  POPULAR_RECENT_DAYS,
  type Page,
  type Project,
  type PublicPage,
  addProject,
  addSection,
  cleanDescription,
  cleanLine,
  cleanLink,
  emptyPage,
  findProject,
  isProjectVisible,
  istDay,
  moveProject,
  moveSection,
  moveToSection,
  patchProject,
  publicPage,
  rankProjectsByClicks,
  removeProject,
  removeSection,
  renameSection,
  setSectionSort,
  setSize,
  unpublished,
} from "./lib/community";
import { randomBytes, sha256Hex } from "./lib/crypto";
import { addGuildMemberRole, editChannelMessage, postChannelMessage, sendDm } from "./lib/discordApi";
import { type Mine, type Refusal, type ReviewView, decisionMessage, reviewCard } from "./lib/discordCommunity";
import { SHORT_ID_ALPHABET, escaped } from "./lib/discordFeedback";
import { isDiscordSnowflake } from "./lib/discordVerify";
import { badRequest, errorData, fail } from "./lib/errors";
import { caller, realCaller } from "./lib/identity";
import { MAX_ICON_BYTES, averageColor, iconProblem, readPicture } from "./lib/image";
import { rateLimits } from "./lib/rateLimits";
import { log, logWarn, now } from "./lib/util";
import { communityKind } from "./schema";

type Key = "draft" | "live";
type Row = Doc<"communityPages">;

const row = (ctx: QueryCtx, key: Key): Promise<Row | null> =>
  ctx.db
    .query("communityPages")
    .withIndex("by_key", (q) => q.eq("key", key))
    .unique();

export function pageOf(r: Row | null): Page {
  if (!r) return emptyPage();
  const { title, showOnMore, apply, topId, sections } = r;
  return { title, showOnMore, apply, topId, sections };
}

/** Current upvote counts by project id (at most MAX_PROJECTS rows). */
export async function voteCounts(ctx: QueryCtx): Promise<Record<string, number>> {
  const rows = await ctx.db.query("communityVoteCounts").collect();
  const out: Record<string, number> = {};
  for (const r of rows) {
    if (r.count > 0) out[r.projectId] = r.count;
  }
  return out;
}

/** Atomically adjusts a project's upvote count and keeps zero-count rows pruned. */
async function adjustVoteCount(ctx: MutationCtx, projectId: string, delta: number): Promise<number> {
  const existing = await ctx.db
    .query("communityVoteCounts")
    .withIndex("by_project", (q) => q.eq("projectId", projectId))
    .unique();
  const next = Math.max(0, (existing?.count ?? 0) + delta);
  if (next === 0) {
    if (existing) await ctx.db.delete(existing._id);
  } else if (existing) {
    await ctx.db.patch(existing._id, { count: next });
  } else {
    await ctx.db.insert("communityVoteCounts", { projectId, count: next });
  }
  return next;
}

/** Deletes all upvote rows and the count row for a permanently removed project. */
async function deleteProjectVotes(ctx: MutationCtx, projectId: string): Promise<void> {
  const votes = await ctx.db
    .query("communityUpvotes")
    .withIndex("by_project", (q) => q.eq("projectId", projectId))
    .collect();
  for (const vRow of votes) await ctx.db.delete(vRow._id);
  const countRow = await ctx.db
    .query("communityVoteCounts")
    .withIndex("by_project", (q) => q.eq("projectId", projectId))
    .unique();
  if (countRow) await ctx.db.delete(countRow._id);
}

/** Deletes all click total and daily rows for a permanently removed project. */
async function deleteProjectClicks(ctx: MutationCtx, projectId: string): Promise<void> {
  const totalRow = await ctx.db
    .query("communityClickTotals")
    .withIndex("by_project", (q) => q.eq("projectId", projectId))
    .unique();
  if (totalRow) await ctx.db.delete(totalRow._id);
  const dailyRows = await ctx.db
    .query("communityClickDaily")
    .withIndex("by_project_day", (q) => q.eq("projectId", projectId))
    .collect();
  for (const r of dailyRows) await ctx.db.delete(r._id);
}

/** Part of the 15-minute sweep: prunes daily click rows older than `CLICK_KEEP_DAYS` (90 days). */
export async function sweepDailyClicks(ctx: MutationCtx, at: number, batch: number): Promise<void> {
  const cutoff = istDay(at - CLICK_KEEP_DAYS * 86_400);
  const stale = await ctx.db
    .query("communityClickDaily")
    .withIndex("by_day", (q) => q.lt("day", cutoff))
    .take(batch);
  for (const r of stale) await ctx.db.delete(r._id);
}

/** Computes ranked project IDs across all `"popular"` sections of `page` from lifetime + 14-day clicks. */
async function computeClickRanks(ctx: QueryCtx, page: Page, at: number): Promise<string[]> {
  const eligible = new Set<string>();
  for (const s of page.sections) {
    if (s.sort === "popular") for (const p of s.projects) eligible.add(p.id);
  }
  if (eligible.size === 0) return [];
  const cutoff = istDay(at - (POPULAR_RECENT_DAYS - 1) * 86_400);
  const [totals, recentDaily] = await Promise.all([
    ctx.db.query("communityClickTotals").collect(),
    ctx.db
      .query("communityClickDaily")
      .withIndex("by_day", (q) => q.gte("day", cutoff))
      .collect(),
  ]);
  return rankProjectsByClicks(totals, recentDaily, eligible);
}

/** Materializes popularity rankings onto `live.clickRanks` only when a `"popular"` section exists
 * and the ranked order actually changed. Called by the 15-minute sweep and on demand from Admin. */
export async function refreshClickRanks(ctx: MutationCtx, at: number): Promise<boolean> {
  const live = await row(ctx, "live");
  if (!live) return false;
  const page = pageOf(live);
  if (!page.sections.some((s) => s.sort === "popular")) {
    if (live.clickRanks && live.clickRanks.length > 0) {
      await ctx.db.patch(live._id, { clickRanks: undefined, updatedAt: at });
      return true;
    }
    return false;
  }
  const next = await computeClickRanks(ctx, page, at);
  const prev = live.clickRanks ?? [];
  if (next.length === prev.length && next.every((id, i) => id === prev[i])) return false;
  await ctx.db.patch(live._id, { clickRanks: next, revision: live.revision + 1, updatedAt: at });
  log({}, `community: refreshed click rankings (${next.length} ranked)`);
  return true;
}

export const refreshRanksNow = internalMutation({
  args: {},
  handler: async (ctx): Promise<{ changed: boolean }> => ({ changed: await refreshClickRanks(ctx, now()) }),
});

/** Removes all of an account's community upvotes and decrements project counts (called on account deletion). */
export async function removeAccountUpvotes(ctx: MutationCtx, accountId: Id<"accounts">): Promise<void> {
  const votes = await ctx.db
    .query("communityUpvotes")
    .withIndex("by_account", (q) => q.eq("accountId", accountId))
    .collect();
  for (const vRow of votes) {
    await adjustVoteCount(ctx, vRow.projectId, -1);
    await ctx.db.delete(vRow._id);
  }
}

/** What phones read. Takes `{}` and no `flow`, so every phone shares one subscription. */
export const page = query({
  args: {},
  handler: async (ctx): Promise<PublicPage> => {
    const [live, counts] = await Promise.all([row(ctx, "live"), voteCounts(ctx)]);
    return publicPage(pageOf(live), live?.revision ?? 0, now(), counts, iconBase(), live?.clickRanks);
  },
});

/** Resolves a live visible project's destination URL for `/c/<projectId>[/source]`. Returns null
 * for unknown, hidden, or expired projects so `/c/*` can never act as an open redirect. */
export const resolveRedirect = internalQuery({
  args: { projectId: v.string(), target: v.union(v.literal("main"), v.literal("source")) },
  handler: async (ctx, { projectId, target }): Promise<{ url: string } | null> => {
    const live = pageOf(await row(ctx, "live"));
    const found = findProject(live, projectId);
    if (!found || !isProjectVisible(found.project, now())) return null;
    const url = target === "source" ? found.project.sourceUrl : found.project.url;
    return url ? { url } : null;
  },
});

/** Records one deduplicated click on `/c/<projectId>[/source]` (zero PII stored). */
export const recordClick = internalMutation({
  args: {
    projectId: v.string(),
    target: v.union(v.literal("main"), v.literal("source")),
    ipHash: v.string(),
  },
  handler: async (ctx, { projectId, target, ipHash }): Promise<{ counted: boolean }> => {
    const limit = await rateLimits.limit(ctx, "communityClickDedup", { key: `${ipHash}:${projectId}:${target}` });
    if (!limit.ok) return { counted: false };
    const at = now();
    const day = istDay(at);
    const incMain = target === "main" ? 1 : 0;
    const incSource = target === "source" ? 1 : 0;

    const total = await ctx.db
      .query("communityClickTotals")
      .withIndex("by_project", (q) => q.eq("projectId", projectId))
      .unique();
    if (total) {
      await ctx.db.patch(total._id, {
        clicks: total.clicks + incMain,
        sourceClicks: total.sourceClicks + incSource,
        lastClickedAt: at,
      });
    } else {
      await ctx.db.insert("communityClickTotals", {
        projectId,
        clicks: incMain,
        sourceClicks: incSource,
        lastClickedAt: at,
      });
    }

    const daily = await ctx.db
      .query("communityClickDaily")
      .withIndex("by_project_day", (q) => q.eq("projectId", projectId).eq("day", day))
      .unique();
    if (daily) {
      await ctx.db.patch(daily._id, {
        clicks: daily.clicks + incMain,
        sourceClicks: daily.sourceClicks + incSource,
      });
    } else {
      await ctx.db.insert("communityClickDaily", {
        projectId,
        day,
        clicks: incMain,
        sourceClicks: incSource,
      });
    }
    return { counted: true };
  },
});

/** Project ids the signed-in student has upvoted. Empty for the demo account. */
export const myUpvotes = query({
  args: {},
  handler: async (ctx): Promise<string[]> => {
    const me = await caller(ctx);
    const account = me.account;
    if (!account) return [];
    const rows = await ctx.db
      .query("communityUpvotes")
      .withIndex("by_account", (q) => q.eq("accountId", account._id))
      .collect();
    return rows.map((r) => r.projectId);
  },
});

/** Adds or removes the signed-in student's upvote on a live project. */
export const toggleUpvote = mutation({
  args: { flow: v.string(), projectId: v.string() },
  handler: async (ctx, { flow, projectId }): Promise<{ upvoted: boolean; upvotes: number }> => {
    const me = await realCaller(ctx);
    const rl = await rateLimits.limit(ctx, "communityUpvote", { key: me.account._id });
    if (!rl.ok) fail("rate_limited", "Too many upvotes right now. Try again in a moment.");
    const existing = await ctx.db
      .query("communityUpvotes")
      .withIndex("by_account_project", (q) => q.eq("accountId", me.account._id).eq("projectId", projectId))
      .unique();
    if (existing) {
      await ctx.db.delete(existing._id);
      const upvotes = await adjustVoteCount(ctx, projectId, -1);
      log({ flow, regno: me.regno }, `community: removed upvote on ${projectId}`);
      return { upvoted: false, upvotes };
    }
    const live = pageOf(await row(ctx, "live"));
    const found = findProject(live, projectId);
    if (!found || !isProjectVisible(found.project, now())) {
      badRequest("That project is no longer on the page.");
    }
    await ctx.db.insert("communityUpvotes", { accountId: me.account._id, projectId, createdAt: now() });
    const upvotes = await adjustVoteCount(ctx, projectId, 1);
    log({ flow, regno: me.regno }, `community: upvoted ${projectId}`);
    return { upvoted: true, upvotes };
  },
});

export const adminView = internalQuery({
  args: {},
  handler: async (ctx): Promise<{ draft: Page; draftRevision: number; live: Page; liveRevision: number }> => {
    const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
    // Before the first change the draft is whatever is live.
    return { draft: pageOf(draft ?? live), draftRevision: draft?.revision ?? 0, live: pageOf(live), liveRevision: live?.revision ?? 0 };
  },
});

async function write(ctx: MutationCtx, key: Key, existing: Row | null, next: Page): Promise<void> {
  const fields = { ...next, updatedAt: now() };
  if (existing) await ctx.db.patch(existing._id, { ...fields, revision: existing.revision + 1 });
  else await ctx.db.insert("communityPages", { key, revision: 1, ...fields });
}

/** Changes the draft only. A change that changes nothing keeps the revision, so a repeated menu
 * pick doesn't make an open Publish button stale. */
async function editDraft(ctx: MutationCtx, fn: (page: Page) => Page): Promise<void> {
  const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
  const before = pageOf(draft ?? live);
  const after = fn(before);
  if (!draft || JSON.stringify(after) !== JSON.stringify(before)) await write(ctx, "draft", draft, after);
}

/** Changes both copies at once, for things that must not wait for Publish. Each copy only moves
 * when `fn` changes it, so a project that is only in the draft leaves the live page alone. */
export async function editBoth(ctx: MutationCtx, fn: (page: Page) => Page): Promise<void> {
  const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
  const draftBefore = pageOf(draft ?? live);
  const draftAfter = fn(draftBefore);
  if (!draft || JSON.stringify(draftAfter) !== JSON.stringify(draftBefore)) await write(ctx, "draft", draft, draftAfter);
  const liveBefore = pageOf(live);
  const liveAfter = fn(liveBefore);
  if (JSON.stringify(liveAfter) !== JSON.stringify(liveBefore)) await write(ctx, "live", live, liveAfter);
}

/** An unused 8-character id for a project or section. */
export async function freshId(ctx: QueryCtx): Promise<string> {
  const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
  const used = new Set([draft, live].flatMap((r) => pageOf(r).sections.flatMap((s) => [s.id, ...s.projects.map((p) => p.id)])));
  for (;;) {
    const id = Array.from(randomBytes(8), (b) => SHORT_ID_ALPHABET[b & 31]).join("");
    if (!used.has(id)) return id;
  }
}

const nullableString = v.union(v.string(), v.null());
const by = v.union(v.literal(-1), v.literal(1));

/** The one validator for the owner's changes; each op maps to one function in lib/community.ts. */
export const change = v.union(
  v.object({
    op: v.literal("patch"),
    id: v.string(),
    patch: v.object({
      name: v.optional(v.string()),
      maker: v.optional(v.string()),
      description: v.optional(v.string()),
      kind: v.optional(communityKind),
      url: v.optional(v.string()),
      sourceUrl: v.optional(nullableString),
      color: v.optional(v.union(v.literal("theme"), v.literal("icon"))),
      until: v.optional(v.union(v.number(), v.null())),
    }),
  }),
  v.object({ op: v.literal("size"), id: v.string(), size: v.union(v.literal("big"), v.literal("wide"), v.literal("card")) }),
  v.object({ op: v.literal("move"), id: v.string(), by }),
  v.object({ op: v.literal("section"), id: v.string(), sectionId: v.string() }),
  v.object({ op: v.literal("hide"), id: v.string(), hidden: v.boolean() }),
  v.object({ op: v.literal("remove"), id: v.string() }),
  v.object({ op: v.literal("addSection"), title: nullableString }),
  v.object({ op: v.literal("renameSection"), sectionId: v.string(), title: nullableString }),
  v.object({
    op: v.literal("sortSection"),
    sectionId: v.string(),
    sort: v.union(v.literal("manual"), v.literal("popular"), v.literal("upvotes")),
    sortDir: v.optional(v.union(v.literal("desc"), v.literal("asc"))),
  }),
  v.object({ op: v.literal("moveSection"), sectionId: v.string(), by }),
  v.object({ op: v.literal("removeSection"), sectionId: v.string() }),
  v.object({ op: v.literal("words"), title: v.string(), applyTitle: v.string(), applyBody: v.string() }),
  v.object({ op: v.literal("noTop") }),
  v.object({ op: v.literal("showOnMore"), on: v.boolean() }),
  v.object({ op: v.literal("applyOpen"), open: v.boolean() }),
);
export type Change = Infer<typeof change>;

/** Hide, Show and Remove work on both copies, so a project that is only in the draft is left out
 * of the live page's pass. */
const ifPresent = (id: string, fn: (page: Page) => Page) => (page: Page) => (findProject(page, id) ? fn(page) : page);

/** A draft-only change. `newId` is used by `addSection`. */
function applyChange(page: Page, c: Change, newId: string): Page {
  switch (c.op) {
    case "patch":
      return patchProject(page, c.id, c.patch);
    case "size":
      return setSize(page, c.id, c.size);
    case "move":
      return moveProject(page, c.id, c.by);
    case "section":
      return moveToSection(page, c.id, c.sectionId);
    case "addSection":
      return addSection(page, newId, c.title);
    case "renameSection":
      return renameSection(page, c.sectionId, c.title);
    case "sortSection":
      return setSectionSort(page, c.sectionId, c.sort, c.sortDir ?? "desc");
    case "moveSection":
      return moveSection(page, c.sectionId, c.by);
    case "removeSection":
      return removeSection(page, c.sectionId);
    case "words":
      return {
        ...page,
        title: cleanLine(c.title, MAX_LINE, "page title"),
        apply: { ...page.apply, title: cleanLine(c.applyTitle, MAX_LINE, "apply title"), body: cleanLine(c.applyBody, MAX_APPLY_LINE, "apply line") },
      };
    case "noTop":
      return { ...page, topId: null };
    case "showOnMore":
      return { ...page, showOnMore: c.on };
    case "hide":
    case "remove":
    case "applyOpen":
      return badRequest("That change belongs on both copies.");
  }
}

export const edit = internalMutation({
  args: { change },
  handler: async (ctx, { change: c }): Promise<{ revision: number }> => {
    const current = pageOf((await row(ctx, "draft")) ?? (await row(ctx, "live")));
    if (c.op === "hide") {
      if (!findProject(current, c.id)) badRequest("That project is no longer on the page.");
      await editBoth(ctx, ifPresent(c.id, (p) => patchProject(p, c.id, { hidden: c.hidden })));
    } else if (c.op === "remove") {
      if (!findProject(current, c.id)?.project.hidden) badRequest("Hide a project before removing it.");
      await editBoth(ctx, ifPresent(c.id, (p) => removeProject(p, c.id)));
      await deleteProjectVotes(ctx, c.id);
      await deleteProjectClicks(ctx, c.id);
    } else if (c.op === "applyOpen") {
      await editBoth(ctx, (p) => ({ ...p, apply: { ...p.apply, open: c.open } }));
    } else {
      const newId = c.op === "addSection" ? await freshId(ctx) : "";
      await editDraft(ctx, (p) => applyChange(p, c, newId));
    }
    return { revision: (await row(ctx, "draft"))?.revision ?? 0 };
  },
});

/** Adds a project directly to the draft (used by the Admin Dashboard). */
export const addDirectProject = internalMutation({
  args: {
    name: v.string(),
    maker: v.string(),
    description: v.string(),
    kind: communityKind,
    url: v.string(),
    sourceUrl: v.optional(nullableString),
    sectionId: v.optional(v.string()),
    makerDiscordId: v.optional(v.string()),
  },
  handler: async (ctx, args): Promise<{ projectId: string; revision: number }> => {
    const current = pageOf((await row(ctx, "draft")) ?? (await row(ctx, "live")));
    if (current.sections.flatMap((s) => s.projects).length >= MAX_PROJECTS) {
      badRequest(`A page holds at most ${MAX_PROJECTS} projects.`);
    }
    const projectId = await freshId(ctx);
    const project: Project = {
      id: projectId,
      name: cleanLine(args.name, MAX_LINE, "name"),
      maker: cleanLine(args.maker, MAX_LINE, "maker"),
      description: cleanDescription(args.description),
      kind: args.kind,
      url: cleanLink(args.url),
      sourceUrl: args.sourceUrl?.trim() ? cleanLink(args.sourceUrl) : null,
      size: "card",
      color: "theme",
      icon: null,
      tint: null,
      until: null,
      hidden: false,
      makerDiscordId: args.makerDiscordId?.trim() || "admin",
    };
    await editDraft(ctx, (p) => {
      const added = addProject(p, project);
      return args.sectionId ? moveToSection(added, projectId, args.sectionId) : added;
    });
    return { projectId, revision: (await row(ctx, "draft"))?.revision ?? 0 };
  },
});

const PREVIEW_SECS = 3600;

/** Gives the owner a code that shows the draft in the app for an hour; a new code replaces the
 * old one. The code sits on the draft row, which is made first if there is none yet. */
export const startPreview = internalMutation({
  args: {},
  handler: async (ctx): Promise<{ code: string }> => {
    const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
    const code = Array.from(randomBytes(8), (b) => SHORT_ID_ALPHABET[b & 31]).join("");
    const preview = { code, expiresAt: now() + PREVIEW_SECS };
    if (draft) await ctx.db.patch(draft._id, { preview });
    else await ctx.db.insert("communityPages", { key: "draft", revision: 1, ...pageOf(live), preview, updatedAt: now() });
    return { code };
  },
});

/** The draft as phones would see it, for the code from Preview; null for any other code. */
export const preview = query({
  args: { code: v.string() },
  handler: async (ctx, { code }): Promise<PublicPage | null> => {
    const draft = await row(ctx, "draft");
    const shown = draft?.preview;
    if (!draft || !shown || shown.expiresAt <= now() || shown.code !== code.trim().toUpperCase()) return null;
    return publicPage(pageOf(draft), draft.revision, now(), await voteCounts(ctx));
  },
});

export type Published = { ok: true } | { ok: false; reason: "changed" | "unchanged" };

/** Copies the draft over the live page, but only if the draft is still the one the owner saw and
 * differs from it: publishing the same page again would only move the revision and send it to
 * every phone. `card` is the review card whose Publish was pressed; it is redrawn too. */
export const publish = internalMutation({
  args: { revision: v.number(), card: v.optional(v.string()) },
  handler: async (ctx, { revision, card }): Promise<Published> => {
    const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
    const cardId = card === undefined ? null : ctx.db.normalizeId("communityApplications", card);
    if (cardId !== null) await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: cardId });
    if ((draft?.revision ?? 0) !== revision) return { ok: false, reason: "changed" };
    if (!draft || unpublished(pageOf(draft), pageOf(live)).length === 0) return { ok: false, reason: "unchanged" };
    const nextPage = pageOf(draft);
    await write(ctx, "live", live, nextPage);
    const updatedLive = await row(ctx, "live");
    if (updatedLive) {
      const ranks = await computeClickRanks(ctx, nextPage, now());
      await ctx.db.patch(updatedLive._id, { clickRanks: ranks.length > 0 ? ranks : undefined });
    }
    log({}, `community: published revision ${revision}`);
    return { ok: true };
  },
});

// Icons. Discord's attachment links expire, so the picture is copied at once and only our own
// address is kept: `/community/icons/<icon>`, served by http.ts.

const ICON_HOSTS: ReadonlySet<string> = new Set(["cdn.discordapp.com", "media.discordapp.net"]);
const ICON_FETCH_MS = 8000;
/** Seconds to wait before the second and the third try. */
const ICON_RETRY_SECS = [60, 600];
const ICON_CHECK_SECS = 24 * 3600;
const ICON_RECHECK_SECS = 7 * ICON_CHECK_SECS;
/** Rows carry up to 512 KB each and a transaction may read about 16 MiB, so a run takes few; the
 * rest are still due next time. */
const ICON_SWEEP_BATCH = 10;
const ICON_NAME = /^[0-9a-f]{32}$/;

export const isIconName = (name: string): boolean => ICON_NAME.test(name);

/** Where the picture goes: a draft project, or a waiting application. */
const iconTarget = v.union(v.object({ project: v.string() }), v.object({ application: v.id("communityApplications") }));
/** Said in /project and on the card when the third try fails. */
const ICON_LOST = "The icon didn't arrive. You can send it again with Add more.";

export type IconResult = { ok: true; icon: string } | { ok: false; problem: string };

/** Downloads a Discord upload, checks the bytes and stores it; then points `target` at it. A
 * failed download is tried again after 1 and 10 minutes. A picture that can't be used comes back
 * as `problem`, in words for the student. */
export const saveIcon = internalAction({
  args: { target: iconTarget, url: v.string(), size: v.number(), placeholder: v.union(v.string(), v.null()), attempt: v.number() },
  handler: async (ctx, { target, url, size, placeholder, attempt }): Promise<IconResult | { ok: false; problem: null }> => {
    let parsed: URL | null = null;
    try {
      parsed = new URL(url);
    } catch {
      // Not a link at all: refused below with the foreign hosts.
    }
    // An application keeps going without its picture, and says why; for a project, the panel's
    // channel hears why.
    const refuse = async (problem: string): Promise<IconResult> => {
      if ("application" in target) await ctx.runMutation(internal.community.noteIcon, { application: target.application, note: problem });
      else await iconRefused(ctx, target.project, problem);
      return { ok: false, problem };
    };
    if (!parsed || parsed.protocol !== "https:" || !ICON_HOSTS.has(parsed.hostname)) return await refuse("The icon must be uploaded to Discord.");
    if (size > MAX_ICON_BYTES) return await refuse(iconProblem({ size, width: null, height: null }) ?? "");

    let body: ArrayBuffer | null = null;
    try {
      // A redirect could lead off Discord's hosts.
      const res = await fetch(parsed, { redirect: "error", signal: AbortSignal.timeout(ICON_FETCH_MS) });
      if (!res.ok) throw new Error(`status ${res.status}`);
      body = await readStreamCapped(res.body, Number(res.headers.get("content-length") ?? "") || null, MAX_ICON_BYTES);
    } catch (e) {
      const delay = ICON_RETRY_SECS[attempt];
      logWarn({}, `community: icon download failed (${e instanceof Error ? e.message : "error"}), ${delay === undefined ? "giving up" : `retry in ${delay}s`}`);
      if (delay !== undefined) await ctx.scheduler.runAfter(delay * 1000, internal.community.saveIcon, { target, url, size, placeholder, attempt: attempt + 1 });
      else if ("application" in target) await ctx.runMutation(internal.community.noteIcon, { application: target.application, note: ICON_LOST });
      else await iconRefused(ctx, target.project, "It didn't arrive. Try Change icon again.");
      // The card doesn't wait for the retries.
      if (delay !== undefined && attempt === 0 && "application" in target) await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: target.application });
      return { ok: false, problem: null };
    }
    if (body === null) return await refuse(iconProblem({ size: MAX_ICON_BYTES + 1, width: null, height: null }) ?? "");

    const bytes = new Uint8Array(body);
    const picture = readPicture(bytes);
    const problem = iconProblem({ size: bytes.length, width: picture?.width ?? null, height: picture?.height ?? null });
    if (problem !== null || picture === null) return await refuse(problem ?? "");

    const icon = await ctx.runMutation(internal.community.putIcon, { hash: (await sha256Hex(bytes)).slice(0, 32), type: picture.type, bytes: body });
    await ctx.runMutation(internal.community.setIcon, { target, icon, tint: averageColor(placeholder) });
    return { ok: true, icon };
  },
});

/** Says in the panel's channel why a project's new icon was not used. */
async function iconRefused(ctx: ActionCtx, project: string, problem: string): Promise<void> {
  const found = await ctx.runQuery(internal.community.projectNotice, { project });
  if (found === null) return;
  const posted = await postChannelMessage(found.channelId, { content: `The new icon for **${escaped(found.name, 100)}** wasn't used. ${problem}`, allowed_mentions: { parse: [] } });
  if (!posted.ok) logWarn({}, `community: could not say why project ${project}'s icon was not used: ${posted.error}`);
}

export const projectNotice = internalQuery({
  args: { project: v.string() },
  handler: async (ctx, { project }): Promise<{ channelId: string; name: string } | null> => {
    const channelId = await communityChannel(ctx);
    const found = findProject(pageOf((await row(ctx, "draft")) ?? (await row(ctx, "live"))), project);
    return channelId === null || found === null ? null : { channelId, name: found.project.name };
  },
});

/** Stores a picture, once. Storing it again only pushes its check a day out. */
export const putIcon = internalMutation({
  args: { hash: v.string(), type: v.union(v.literal("image/png"), v.literal("image/jpeg"), v.literal("image/webp")), bytes: v.bytes() },
  handler: async (ctx, { hash, type, bytes }): Promise<string> => {
    const at = now();
    const existing = await ctx.db
      .query("communityIcons")
      .withIndex("by_hash", (q) => q.eq("hash", hash))
      .unique();
    if (existing) await ctx.db.patch(existing._id, { checkAt: at + ICON_CHECK_SECS });
    else await ctx.db.insert("communityIcons", { hash, type, bytes, checkAt: at + ICON_CHECK_SECS, createdAt: at });
    return hash;
  },
});

/** Points a waiting application or a draft project at a stored icon. A project's colour is only
 * replaced when Discord sent one. */
export const setIcon = internalMutation({
  args: { target: iconTarget, icon: v.string(), tint: v.union(v.string(), v.null()) },
  handler: async (ctx, { target, icon, tint }): Promise<void> => {
    if ("application" in target) {
      // Decided meanwhile: what was approved stays as it was.
      const application = await ctx.db.get(target.application);
      if (application?.status !== "pending") return;
      await ctx.db.patch(application._id, { icon, tint: tint ?? undefined, iconNote: undefined, updatedAt: now() });
      await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: application._id });
      return;
    }
    const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
    const before = pageOf(draft ?? live);
    // A late retry for a project that is gone must not move the revision, or Publish is refused.
    if (!findProject(before, target.project)) return;
    await write(ctx, "draft", draft, patchProject(before, target.project, { icon, ...(tint === null ? {} : { tint }) }));
  },
});

/** Why a waiting application's picture was not used. */
export const noteIcon = internalMutation({
  args: { application: v.id("communityApplications"), note: v.string() },
  handler: async (ctx, { application, note }): Promise<void> => {
    const found = await ctx.db.get(application);
    if (found?.status !== "pending") return;
    await ctx.db.patch(application, { iconNote: note, updatedAt: now() });
    await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: application });
  },
});

export const iconBytes = internalQuery({
  args: { icon: v.string() },
  handler: async (ctx, { icon }): Promise<{ type: string; bytes: ArrayBuffer } | null> => {
    if (!isIconName(icon)) return null;
    const found = await ctx.db
      .query("communityIcons")
      .withIndex("by_hash", (q) => q.eq("hash", icon))
      .unique();
    return found ? { type: found.type, bytes: found.bytes } : null;
  },
});

/** Scheduled by the 15-minute sweep in a transaction of its own, so a large or failing batch
 * can't undo the other sweeps: icons whose check is due are kept 7 days more when the draft, the
 * live page (hidden projects included) or a waiting application still uses them, and deleted
 * otherwise. */
export const sweepIcons = internalMutation({
  args: {},
  handler: async (ctx): Promise<void> => {
    const at = now();
    const due = await ctx.db
      .query("communityIcons")
      .withIndex("by_checkAt", (q) => q.lte("checkAt", at))
      .take(ICON_SWEEP_BATCH);
    if (due.length === 0) return;
    const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
    const used = new Set<string | null | undefined>([draft, live].flatMap((r) => pageOf(r).sections.flatMap((s) => s.projects.map((p) => p.icon))));
    const waiting = await ctx.db
      .query("communityApplications")
      .withIndex("by_status_createdAt", (q) => q.eq("status", "pending"))
      .collect();
    for (const application of waiting) used.add(application.icon);
    for (const icon of due) {
      if (used.has(icon.hash)) await ctx.db.patch(icon._id, { checkAt: at + ICON_RECHECK_SECS });
      else await ctx.db.delete(icon._id);
    }
  },
});

// Applying, from Discord (/project and the "Add your project" button). Every refusal comes back as
// a value, so the rate limits spent stay spent.

/** Decided applications show in /project this long. */
const SHOWN_SECS = 30 * 24 * 3600;
const KINDS: readonly Kind[] = ["app", "website", "tool"];

const upload = v.object({
  url: v.string(),
  size: v.number(),
  width: v.union(v.number(), v.null()),
  height: v.union(v.number(), v.null()),
  placeholder: v.union(v.string(), v.null()),
});
type Upload = Infer<typeof upload>;
type Fields = Doc<"communityApplications">["fields"];

export type Refused = { ok: false; refused: Refusal } | { ok: false; invalid: string };
export type Applied = { ok: true; applicationId: Id<"communityApplications">; name: string; maker: string; iconNote: string | null };

/** A cleaning rule's refusal, in a sentence for the student. */
function invalid(e: unknown): { ok: false; invalid: string } {
  const data = errorData(e);
  if (!data) throw e;
  return { ok: false, invalid: data.error.charAt(0).toUpperCase() + data.error.slice(1) };
}

/** The Discord name as a maker name; the user name when the display name cleans to nothing. */
function makerName(displayName: string, username: string): string {
  for (const name of [displayName, username]) {
    try {
      return cleanLine([...name].slice(0, MAX_LINE).join(""), MAX_LINE, "maker");
    } catch {
      // Only spaces or control characters: try the next one.
    }
  }
  return "Student";
}

/** The fields of `typed` that differ from `project`. */
function differences(project: Project, typed: Fields): Fields {
  const out: Fields = {};
  for (const key of ["name", "maker", "description", "kind", "url", "sourceUrl"] as const) {
    const value = typed[key];
    if (value !== undefined && value !== project[key]) Object.assign(out, { [key]: value });
  }
  return out;
}

/** After an application is sent or added to: copies its upload after the answer, since Discord
 * wants one within 3 seconds, and brings its card up to date. With an upload, `saveIcon` updates
 * the card after its first try, so the card isn't posted twice at once. */
async function afterSent(ctx: MutationCtx, application: Id<"communityApplications">, icon: Upload | null): Promise<void> {
  if (icon === null) await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: application });
  else await ctx.scheduler.runAfter(0, internal.community.saveIcon, { target: { application }, url: icon.url, size: icon.size, placeholder: icon.placeholder, attempt: 0 });
}

const waitingOf = (ctx: QueryCtx, discordUserId: string) =>
  ctx.db
    .query("communityApplications")
    .withIndex("by_user_status", (q) => q.eq("discordUserId", discordUserId).eq("status", "pending"))
    .collect();

/** A new project, or a change to the sender's own project (`projectId`). */
export const apply = internalMutation({
  args: {
    discordUserId: v.string(),
    discordUsername: v.string(),
    displayName: v.string(),
    projectId: v.union(v.string(), v.null()),
    name: v.string(),
    description: v.string(),
    url: v.string(),
    kind: v.string(),
    icon: v.union(upload, v.null()),
  },
  handler: async (ctx, a): Promise<Applied | Refused> => {
    const live = pageOf(await row(ctx, "live"));
    const project = a.projectId === null ? null : (findProject(live, a.projectId)?.project ?? null);
    if (a.projectId !== null) {
      if (!project) return { ok: false, refused: "gone" };
      if (project.makerDiscordId !== a.discordUserId) return { ok: false, refused: "not_yours" };
    } else if (!live.apply.open) {
      return { ok: false, refused: "closed" };
    }

    let fields: Fields;
    try {
      const typed = {
        name: cleanLine(a.name, MAX_LINE, "name"),
        description: cleanDescription(a.description),
        url: cleanLink(a.url),
        kind: KINDS.find((k) => k === a.kind) ?? badRequest("Choose a type: App, Website or Tool."),
      };
      fields = project ? differences(project, typed) : { ...typed, maker: makerName(a.displayName, a.discordUsername) };
    } catch (e) {
      return invalid(e);
    }
    const iconNote = a.icon === null ? null : iconProblem(a.icon);
    if (project && Object.keys(fields).length === 0 && (a.icon === null || iconNote !== null)) {
      return iconNote === null ? { ok: false, refused: "unchanged" } : { ok: false, invalid: iconNote };
    }

    const waiting = await waitingOf(ctx, a.discordUserId);
    // A second change to the same project replaces the first while it waits.
    const replaced = project ? (waiting.find((w) => w.projectId === project.id) ?? null) : null;
    if (!replaced && waiting.length >= MAX_WAITING) return { ok: false, refused: "too_many" };
    if (!(await rateLimits.check(ctx, "communityApply", {})).ok) return { ok: false, refused: "busy" };
    if (!(await rateLimits.limit(ctx, "communityApplyUser", { key: a.discordUserId })).ok) return { ok: false, refused: "busy_user" };
    await rateLimits.limit(ctx, "communityApply", {});

    const at = now();
    const next = {
      discordUserId: a.discordUserId,
      discordUsername: a.discordUsername,
      ...(project ? { projectId: project.id } : {}),
      fields,
      ...(iconNote === null ? {} : { iconNote }),
      status: "pending" as const,
      updatedAt: at,
    };
    let id: Id<"communityApplications">;
    if (replaced) {
      const { channelId, messageId, createdAt } = replaced;
      await ctx.db.replace(replaced._id, { ...next, channelId, messageId, createdAt });
      id = replaced._id;
    } else {
      id = await ctx.db.insert("communityApplications", { ...next, createdAt: at });
    }
    await afterSent(ctx, id, iconNote === null ? a.icon : null);
    log({}, `community: application ${id} from ${a.discordUserId}${project ? ` changes project ${project.id}` : ""}`);
    return { ok: true, applicationId: id, name: fields.name ?? project?.name ?? "", maker: fields.maker ?? project?.maker ?? "", iconNote };
  },
});

/** The second form: the name to show, a source code link and an icon, while still waiting. Blank
 * parts keep what is there. */
export const addMore = internalMutation({
  args: { applicationId: v.string(), discordUserId: v.string(), maker: v.string(), sourceUrl: v.string(), icon: v.union(upload, v.null()) },
  handler: async (ctx, a): Promise<{ ok: true; iconNote: string | null } | Refused> => {
    const id = ctx.db.normalizeId("communityApplications", a.applicationId);
    const application = id === null ? null : await ctx.db.get(id);
    if (!application || application.discordUserId !== a.discordUserId) return { ok: false, refused: "not_yours" };
    if (application.status !== "pending") return { ok: false, refused: "decided" };

    let typed: Fields;
    try {
      typed = {
        ...(a.maker.trim() === "" ? {} : { maker: cleanLine(a.maker, MAX_LINE, "name to show") }),
        ...(a.sourceUrl.trim() === "" ? {} : { sourceUrl: cleanLink(a.sourceUrl) }),
      };
    } catch (e) {
      return invalid(e);
    }
    if (Object.keys(typed).length === 0 && a.icon === null) return { ok: false, refused: "unchanged" };
    // Each picture is stored until the sweep finds it unused, so sending them shares the
    // student's hourly allowance with sending projects.
    if (a.icon !== null && !(await rateLimits.limit(ctx, "communityApplyUser", { key: a.discordUserId })).ok) return { ok: false, refused: "busy_user" };
    const project = application.projectId === undefined ? null : (findProject(pageOf(await row(ctx, "live")), application.projectId)?.project ?? null);
    const fields: Fields = { ...application.fields, ...typed };
    // A change keeps only what differs from the live project.
    if (project) for (const key of ["maker", "sourceUrl"] as const) if (fields[key] === project[key]) delete fields[key];

    const iconNote = a.icon === null ? null : iconProblem(a.icon);
    await ctx.db.patch(application._id, { fields, ...(a.icon === null ? {} : { iconNote: iconNote ?? undefined }), updatedAt: now() });
    await afterSent(ctx, application._id, iconNote === null ? a.icon : null);
    log({}, `community: application ${application._id} added to by ${a.discordUserId}`);
    return { ok: true, iconNote };
  },
});

/** What /project shows a student: their projects on the live page, and their applications that
 * wait or were decided in the last 30 days, newest first. */
export const mine = internalQuery({
  args: { discordUserId: v.string() },
  handler: async (ctx, { discordUserId }): Promise<Mine> => {
    const live = pageOf(await row(ctx, "live"));
    const all = live.sections.flatMap((s) => s.projects);
    const since = now() - SHOWN_SECS;
    const rows: Doc<"communityApplications">[] = [];
    for (const status of ["pending", "approved", "declined"] as const) {
      const found = await ctx.db
        .query("communityApplications")
        .withIndex("by_user_status", (q) => q.eq("discordUserId", discordUserId).eq("status", status))
        .order("desc")
        .take(10);
      rows.push(...found.filter((a) => status === "pending" || (a.decidedAt ?? a.updatedAt) >= since));
    }
    return {
      open: live.apply.open,
      waiting: rows.filter((a) => a.status === "pending").length,
      projects: all.filter((p) => p.makerDiscordId === discordUserId).map(({ id, name, description, url, kind }) => ({ id, name, description, url, kind })),
      applications: rows
        .sort((x, y) => y.createdAt - x.createdAt)
        .slice(0, 10)
        .map((a) => ({
          id: a._id,
          name: a.fields.name ?? all.find((p) => p.id === a.projectId)?.name ?? "Your project",
          change: a.projectId !== undefined,
          status: a.status,
          reason: a.reason ?? null,
          iconNote: a.iconNote ?? null,
        })),
    };
  },
});

// Reviewing, from the cards in the panel's channel (`cp:ok|no|edit:<id>`). Approving writes into
// the draft only; students see it after Publish.

type Application = Doc<"communityApplications">;

/** Where the review cards go and which role approved makers receive. */
async function communityDiscord(ctx: QueryCtx): Promise<{ guildId: string | null; channelId: string | null; roleId: string | null }> {
  const envGuild = (process.env.DISCORD_GUILD_ID ?? "").trim();
  const rows = await ctx.db.query("discordConfig").collect();
  const byEnv = isDiscordSnowflake(envGuild) ? rows.find((r) => r.guildId === envGuild) : undefined;
  const withChannel = rows.find((r) => r.communityChannelId !== undefined);
  const withRole = rows.find((r) => r.communityRoleId !== undefined);
  const guildId = isDiscordSnowflake(envGuild)
    ? envGuild
    : withRole && isDiscordSnowflake(withRole.guildId)
      ? withRole.guildId
      : withChannel && isDiscordSnowflake(withChannel.guildId)
        ? withChannel.guildId
        : rows[0] && isDiscordSnowflake(rows[0].guildId)
          ? rows[0].guildId
          : null;
  const channelId = byEnv?.communityChannelId ?? withChannel?.communityChannelId ?? null;
  const envRole = (process.env.DISCORD_COMMUNITY_ROLE_ID ?? "").trim();
  const savedRole = isDiscordSnowflake(envGuild) ? byEnv?.communityRoleId : withRole?.communityRoleId;
  const roleId = savedRole && isDiscordSnowflake(savedRole) ? savedRole : isDiscordSnowflake(envRole) ? envRole : null;
  return { guildId, channelId, roleId };
}

/** Where the review cards go: the panel's channel. */
async function communityChannel(ctx: QueryCtx): Promise<string | null> {
  return (await communityDiscord(ctx)).channelId;
}

/** Sets the private Discord channel where Community application review cards are posted. */
export const setCommunityChannel = internalMutation({
  args: { guildId: v.string(), channelId: v.string() },
  handler: async (ctx, { guildId, channelId }): Promise<void> => {
    const at = now();
    const found = await ctx.db
      .query("discordConfig")
      .withIndex("by_guild", (q) => q.eq("guildId", guildId))
      .unique();
    if (found) await ctx.db.patch(found._id, { communityChannelId: channelId, updatedAt: at });
    else await ctx.db.insert("discordConfig", { guildId, requestChannelIds: [], communityChannelId: channelId, updatedAt: at });
  },
});

/** Where icons are served from; null when unset. */
function iconBase(): string | null {
  const base = (process.env.PUBLIC_URL ?? "").trim().replace(/\/+$/, "");
  return base === "" ? null : base;
}

async function viewOf(ctx: QueryCtx, a: Application): Promise<ReviewView> {
  const [draftRow, liveRow] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
  const draft = pageOf(draftRow ?? liveRow);
  const was = a.projectId === undefined ? null : (findProject(draft, a.projectId)?.project ?? null);
  const base = iconBase();
  const added = a.status === "approved" ? (a.addedProjectId ?? a.projectId) : undefined;
  return {
    id: a._id,
    status: a.status,
    discordUserId: a.discordUserId,
    discordUsername: a.discordUsername,
    fields: a.fields,
    target: a.projectId === undefined ? { kind: "new" } : was ? { kind: "change", was } : { kind: "gone" },
    iconUrl: a.icon !== undefined && base !== null ? `${base}/community/icons/${a.icon}` : null,
    iconNote: a.iconNote ?? null,
    reason: a.reason ?? null,
    notified: a.notified ?? null,
    approved:
      added !== undefined && findProject(draft, added)
        ? { projectId: added, revision: draftRow?.revision ?? 0, publishable: unpublished(draft, pageOf(liveRow)).length > 0 }
        : null,
  };
}

async function applicationOf(ctx: QueryCtx, id: string): Promise<Application | null> {
  const normalized = ctx.db.normalizeId("communityApplications", id);
  return normalized === null ? null : await ctx.db.get(normalized);
}

/** One application as its card shows it, where cards go, and where its own card is. */
export const review = internalQuery({
  args: { id: v.string() },
  handler: async (ctx, { id }): Promise<{ view: ReviewView; channelId: string | null; card: { channelId: string; messageId: string } | null } | null> => {
    const a = await applicationOf(ctx, id);
    if (!a) return null;
    return {
      view: await viewOf(ctx, a),
      channelId: await communityChannel(ctx),
      card: a.channelId !== undefined && a.messageId !== undefined ? { channelId: a.channelId, messageId: a.messageId } : null,
    };
  },
});

export const recordCard = internalMutation({
  args: { id: v.id("communityApplications"), channelId: v.string(), messageId: v.string() },
  handler: async (ctx, { id, channelId, messageId }): Promise<void> => {
    if (await ctx.db.get(id)) await ctx.db.patch(id, { channelId, messageId });
  },
});

/** Posts the application's card, or brings it up to date; a deleted card is posted again. Quiet
 * without `DISCORD_BOT_TOKEN`.
 * shortcut: a failed call is logged, not retried (the next change to the application tries again,
 * and the panel's Waiting list shows it meanwhile); add retries if cards go missing. */
export const syncCard = internalAction({
  args: { id: v.id("communityApplications") },
  handler: async (ctx, { id }): Promise<void> => {
    if (!(process.env.DISCORD_BOT_TOKEN ?? "").trim()) return;
    const found = await ctx.runQuery(internal.community.review, { id });
    if (!found) return;
    const message = reviewCard(found.view);
    if (found.card) {
      const edited = await editChannelMessage(found.card.channelId, found.card.messageId, message);
      if (edited.ok) return;
      logWarn({}, `community: could not update the card of application ${id}: ${edited.error}`);
      // 404: someone deleted the card, so it is posted again below.
      if (edited.status !== 404) return;
    }
    if (!found.channelId) {
      logWarn({}, `community: no panel channel is set; application ${id} has no card`);
      return;
    }
    const posted = await postChannelMessage(found.channelId, message);
    if (!posted.ok) logWarn({}, `community: could not post the card of application ${id}: ${posted.error}`);
    else if (isDiscordSnowflake(posted.messageId)) await ctx.runMutation(internal.community.recordCard, { id, channelId: found.channelId, messageId: posted.messageId });
  },
});

export type Decided = { ok: true } | { ok: false; reason: "decided" | "full" | "gone" | "not_found" };

/** Approves or declines a waiting application, once: a second click finds it decided. A new
 * project goes to the end of the draft's last section as a card in theme colours; a change writes
 * only its own parts into the draft, so the owner's edits to other parts stay. */
export const decide = internalMutation({
  args: { id: v.string(), decision: v.union(v.literal("approved"), v.literal("declined")), reason: v.optional(v.string()) },
  handler: async (ctx, { id, decision, reason }): Promise<Decided> => {
    const a = await applicationOf(ctx, id);
    if (!a) return { ok: false, reason: "not_found" };
    if (a.status !== "pending") return { ok: false, reason: "decided" };
    const cleanReason = decision === "declined" && reason !== undefined && reason.trim() !== "" ? cleanLine(reason, MAX_REASON, "reason") : undefined;
    let projectId = a.projectId;
    if (decision === "approved") {
      const draft = pageOf((await row(ctx, "draft")) ?? (await row(ctx, "live")));
      const icon = a.icon === undefined ? {} : { icon: a.icon, tint: a.tint ?? null };
      if (projectId !== undefined) {
        if (!findProject(draft, projectId)) return { ok: false, reason: "gone" };
        const target = projectId;
        await editDraft(ctx, (p) => patchProject(p, target, { ...a.fields, ...icon }));
      } else {
        if (draft.sections.flatMap((s) => s.projects).length >= MAX_PROJECTS) return { ok: false, reason: "full" };
        const { name, maker, description, kind, url, sourceUrl } = a.fields;
        if (name === undefined || maker === undefined || description === undefined || kind === undefined || url === undefined) {
          return badRequest("That application is missing a part.");
        }
        projectId = await freshId(ctx);
        const project: Project = {
          id: projectId,
          name,
          maker,
          description,
          kind,
          url,
          sourceUrl: sourceUrl ?? null,
          size: "card",
          color: "theme",
          icon: null,
          tint: null,
          ...icon,
          until: null,
          hidden: false,
          makerDiscordId: a.discordUserId,
        };
        await editDraft(ctx, (p) => addProject(p, project));
      }
    }
    const at = now();
    const added = decision === "approved" && a.projectId === undefined ? projectId : undefined;
    await ctx.db.patch(a._id, { status: decision, reason: cleanReason, decidedAt: at, updatedAt: at, addedProjectId: added });
    await ctx.scheduler.runAfter(0, internal.community.tellStudent, { id: a._id });
    if (decision === "approved") {
      await ctx.scheduler.runAfter(0, internal.community.grantMakerRole, { discordUserId: a.discordUserId });
    }
    log({}, `community: application ${a._id} ${decision}${projectId === undefined ? "" : `, project ${projectId}`}`);
    return { ok: true };
  },
});

export const makerRoleTarget = internalQuery({
  args: {},
  handler: async (ctx): Promise<{ guildId: string | null; roleId: string | null }> => {
    const { guildId, roleId } = await communityDiscord(ctx);
    return { guildId, roleId };
  },
});

/** Grants the configured community maker role to an approved student. Quiet when unconfigured. */
export const grantMakerRole = internalAction({
  args: { discordUserId: v.string() },
  handler: async (ctx, { discordUserId }): Promise<void> => {
    if (!isDiscordSnowflake(discordUserId) || !(process.env.DISCORD_BOT_TOKEN ?? "").trim()) return;
    const { guildId, roleId } = await ctx.runQuery(internal.community.makerRoleTarget, {});
    if (!guildId || !roleId) return;
    const res = await addGuildMemberRole(guildId, discordUserId, roleId);
    if (!res.ok) logWarn({}, `community: could not grant role ${roleId} to ${discordUserId}: ${res.error}`);
  },
});

/** Every unique Discord user with an approved (non-hidden) community project, for role backfill. */
export const approvedMakerTargets = internalQuery({
  args: {},
  handler: async (ctx): Promise<{ guildId: string | null; roleId: string | null; discordUserIds: string[] }> => {
    const [{ guildId, roleId }, draftRow, liveRow, approvedApps] = await Promise.all([
      communityDiscord(ctx),
      row(ctx, "draft"),
      row(ctx, "live"),
      ctx.db
        .query("communityApplications")
        .withIndex("by_status_createdAt", (q) => q.eq("status", "approved"))
        .collect(),
    ]);
    const pages = [pageOf(liveRow), pageOf(draftRow)];
    const hiddenProjects = new Set<string>();
    const makers = new Set<string>();
    for (const p of pages) {
      for (const s of p.sections) {
        for (const proj of s.projects) {
          if (proj.hidden) hiddenProjects.add(proj.id);
          else if (isDiscordSnowflake(proj.makerDiscordId)) makers.add(proj.makerDiscordId);
        }
      }
    }
    for (const app of approvedApps) {
      const targetId = app.addedProjectId ?? app.projectId;
      if (targetId && hiddenProjects.has(targetId)) continue;
      if (isDiscordSnowflake(app.discordUserId)) makers.add(app.discordUserId);
    }
    return { guildId, roleId, discordUserIds: [...makers].sort() };
  },
});

export type BackfillRolesResult =
  | { ok: true; guildId: string; roleId: string; total: number; assigned: number; failed: Array<{ discordUserId: string; error: string }> }
  | { ok: false; error: string };

const MAX_RATE_LIMIT_WAIT_MS = 5_000;

/** Grants the configured community maker role to every previously approved project maker.
 * Safe to re-run: Discord's `PUT .../roles/{id}` is idempotent. */
export const backfillMakerRoles = internalAction({
  args: {},
  handler: async (ctx): Promise<BackfillRolesResult> => {
    if (!(process.env.DISCORD_BOT_TOKEN ?? "").trim()) {
      return { ok: false, error: "DISCORD_BOT_TOKEN is not configured on Convex." };
    }
    const { guildId, roleId, discordUserIds } = await ctx.runQuery(internal.community.approvedMakerTargets, {});
    if (!guildId) return { ok: false, error: "No Discord guild ID configured." };
    if (!roleId) return { ok: false, error: "No Community maker role configured. Save a role ID first." };

    let assigned = 0;
    const failed: Array<{ discordUserId: string; error: string }> = [];
    for (const discordUserId of discordUserIds) {
      let res = await addGuildMemberRole(guildId, discordUserId, roleId);
      if (!res.ok && res.status === 429) {
        const waitMs = Math.min(res.retryAfterMs ?? 1_000, MAX_RATE_LIMIT_WAIT_MS);
        await new Promise((resolve) => setTimeout(resolve, waitMs));
        res = await addGuildMemberRole(guildId, discordUserId, roleId);
      }
      if (res.ok) {
        assigned++;
      } else {
        logWarn({}, `community: backfill role ${roleId} failed for ${discordUserId}: ${res.error}`);
        failed.push({ discordUserId, error: res.error });
      }
    }
    log({}, `community: backfilled maker role ${roleId} (${assigned}/${discordUserIds.length} assigned, ${failed.length} failed)`);
    return { ok: true, guildId, roleId, total: discordUserIds.length, assigned, failed };
  },
});

export const recordNotified = internalMutation({
  args: { id: v.id("communityApplications"), notified: v.boolean() },
  handler: async (ctx, { id, notified }): Promise<void> => {
    if (!(await ctx.db.get(id))) return;
    await ctx.db.patch(id, { notified });
    await ctx.scheduler.runAfter(0, internal.community.syncCard, { id });
  },
});

/** Messages the student how it went, then redraws the card. Closed messages are no failure: the
 * card says so, and /project shows the same status and reason. */
export const tellStudent = internalAction({
  args: { id: v.id("communityApplications") },
  handler: async (ctx, { id }): Promise<void> => {
    const found = await ctx.runQuery(internal.community.review, { id });
    const content = found ? decisionMessage(found.view) : null;
    if (!found || content === null) return;
    const sent = await sendDm(found.view.discordUserId, { content, allowed_mentions: { parse: [] } });
    if (!sent.ok) logWarn({}, `community: could not message ${found.view.discordUserId} about application ${id}: ${sent.error}`);
    await ctx.runMutation(internal.community.recordNotified, { id, notified: sent.ok });
  },
});

export type Edited = { ok: true } | { ok: false; reason: "decided" | "gone" | "not_found" } | { ok: false; invalid: string };

/** The owner's edit of a waiting application. A change keeps only what differs from the project
 * in the draft. */
export const editApplication = internalMutation({
  args: { id: v.string(), name: v.string(), maker: v.string(), description: v.string(), url: v.string(), sourceUrl: v.string() },
  handler: async (ctx, e): Promise<Edited> => {
    const a = await applicationOf(ctx, e.id);
    if (!a) return { ok: false, reason: "not_found" };
    if (a.status !== "pending") return { ok: false, reason: "decided" };
    const was = a.projectId === undefined ? null : (findProject(pageOf((await row(ctx, "draft")) ?? (await row(ctx, "live"))), a.projectId)?.project ?? null);
    if (a.projectId !== undefined && !was) return { ok: false, reason: "gone" };
    let fields: Fields;
    try {
      const typed: Fields = {
        name: cleanLine(e.name, MAX_LINE, "name"),
        maker: cleanLine(e.maker, MAX_LINE, "maker"),
        description: cleanDescription(e.description),
        url: cleanLink(e.url),
        ...(e.sourceUrl.trim() === "" ? {} : { sourceUrl: cleanLink(e.sourceUrl) }),
      };
      fields = was ? differences(was, { ...a.fields, ...typed }) : { ...typed, ...(a.fields.kind === undefined ? {} : { kind: a.fields.kind }) };
    } catch (err) {
      return invalid(err);
    }
    await ctx.db.patch(a._id, { fields, updatedAt: now() });
    log({}, `community: application ${a._id} edited by the owner`);
    return { ok: true };
  },
});

/** Part of the 15-minute sweep: decided applications go 30 days after the decision, when /project
 * stops showing them. Waiting ones stay. */
export async function sweepApplications(ctx: MutationCtx, at: number, batch: number): Promise<void> {
  for (const status of ["approved", "declined"] as const) {
    const stale = await ctx.db
      .query("communityApplications")
      .withIndex("by_status_decidedAt", (q) => q.eq("status", status).lte("decidedAt", at - SHOWN_SECS))
      .take(batch);
    for (const a of stale) await ctx.db.delete(a._id);
  }
}
