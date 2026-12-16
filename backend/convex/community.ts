// Community projects: the page phones read (`page`), and the owner's draft and live copies behind
// the Discord panel. Page rules live in lib/community.ts.

import { readStreamCapped } from "@vmate/edge-kit/http";
import { type Infer, v } from "convex/values";
import { internal } from "./_generated/api";
import type { Doc, Id } from "./_generated/dataModel";
import { type ActionCtx, type MutationCtx, type QueryCtx, internalAction, internalMutation, internalQuery, mutation, query } from "./_generated/server";
import {
  CLICK_KEEP_DAYS,
  type DuplicateCandidate,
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
  type Section,
  addProject,
  addSection,
  cleanDescription,
  cleanLine,
  cleanLink,
  emptyPage,
  findDuplicateEditUrl,
  findDuplicateNewProject,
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
type ProjectRow = Doc<"communityProjects">;
type ProjectDraft = NonNullable<ProjectRow["draft"]>;
type Snapshot = NonNullable<Doc<"communityApplications">["was"]>;

const row = (ctx: QueryCtx, key: Key): Promise<Row | null> =>
  ctx.db
    .query("communityPages")
    .withIndex("by_key", (q) => q.eq("key", key))
    .unique();

const hasLegacyProjects = (r: Row | null): boolean => r?.sections.some((s) => (s.projects?.length ?? 0) > 0) ?? false;

/** Reads a legacy `communityPages` document (before migration to `communityProjects`). */
export function pageOf(r: Row | null): Page {
  if (!r) return emptyPage();
  const { title, showOnMore, apply, topId, sections } = r;
  return {
    title,
    showOnMore,
    apply,
    topId,
    sections: sections.map((s) => ({
      id: s.id,
      title: s.title,
      ...(s.sort === undefined ? {} : { sort: s.sort }),
      ...(s.sortDir === undefined ? {} : { sortDir: s.sortDir }),
      projects: s.projects ?? [],
    })),
  };
}

/** Strips `projects` from `sections` so `communityPages` stores page & section metadata only. */
function pageMetaOf(page: Page) {
  return {
    title: page.title,
    showOnMore: page.showOnMore,
    apply: page.apply,
    topId: page.topId,
    sections: page.sections.map((s) => ({
      id: s.id,
      title: s.title,
      ...(s.sort === undefined ? {} : { sort: s.sort }),
      ...(s.sortDir === undefined ? {} : { sortDir: s.sortDir }),
    })),
  };
}

function projectFromRow(r: ProjectRow, useDraft: boolean): { project: Project; sectionId: string; order: number } {
  const d = useDraft ? r.draft : undefined;
  return {
    sectionId: d?.sectionId !== undefined ? d.sectionId : r.sectionId,
    order: d?.order !== undefined ? d.order : r.order,
    project: {
      id: r.projectId,
      name: d?.name !== undefined ? d.name : r.name,
      maker: d?.maker !== undefined ? d.maker : r.maker,
      description: d?.description !== undefined ? d.description : r.description,
      kind: d?.kind !== undefined ? d.kind : r.kind,
      url: d?.url !== undefined ? d.url : r.url,
      sourceUrl: d?.sourceUrl !== undefined ? d.sourceUrl : r.sourceUrl,
      size: d?.size !== undefined ? d.size : r.size,
      color: d?.color !== undefined ? d.color : r.color,
      icon: d?.icon !== undefined ? d.icon : r.icon,
      tint: d?.tint !== undefined ? d.tint : r.tint,
      until: d?.until !== undefined ? d.until : r.until,
      hidden: r.hidden,
      makerDiscordId: r.makerDiscordId,
    },
  };
}

function assemblePage(metaRow: Row | null, rows: ReadonlyArray<ProjectRow>, useDraft: boolean): Page {
  const base = metaRow
    ? { title: metaRow.title, showOnMore: metaRow.showOnMore, apply: metaRow.apply, topId: metaRow.topId }
    : (() => {
        const e = emptyPage();
        return { title: e.title, showOnMore: e.showOnMore, apply: e.apply, topId: e.topId };
      })();
  const sections: Section[] = (metaRow?.sections ?? []).map((s) => ({
    id: s.id,
    title: s.title,
    ...(s.sort === undefined ? {} : { sort: s.sort }),
    ...(s.sortDir === undefined ? {} : { sortDir: s.sortDir }),
    projects: [],
  }));
  const buckets = new Map<string, Array<{ project: Project; order: number }>>();
  for (const s of sections) buckets.set(s.id, []);

  const included = useDraft ? rows : rows.filter((r) => r.published);
  for (const r of included) {
    const entry = projectFromRow(r, useDraft);
    let bucket = buckets.get(entry.sectionId);
    if (!bucket) {
      if (sections.length === 0) {
        sections.push({ id: "main", title: null, projects: [] });
        buckets.set("main", []);
      }
      bucket = buckets.get(sections[sections.length - 1].id)!;
    }
    bucket.push({ project: entry.project, order: entry.order });
  }
  for (const s of sections) {
    const items = buckets.get(s.id) ?? [];
    items.sort((a, b) => a.order - b.order || a.project.id.localeCompare(b.project.id));
    s.projects = items.map((i) => i.project);
  }
  return { ...base, sections };
}

/** Fast path for read-only live queries (`community:page`, `/c/*`, `/project`): reads only
 * `live` metadata + published rows in `communityProjects` (falls back to legacy inline projects
 * before migration). */
export async function loadLivePage(ctx: QueryCtx): Promise<{ live: Page; liveRow: Row | null }> {
  const [liveRow, publishedRows] = await Promise.all([
    row(ctx, "live"),
    ctx.db
      .query("communityProjects")
      .withIndex("by_published", (q) => q.eq("published", true))
      .collect(),
  ]);
  if (publishedRows.length === 0 && hasLegacyProjects(liveRow)) {
    return { live: pageOf(liveRow), liveRow };
  }
  return { live: assemblePage(liveRow, publishedRows, false), liveRow };
}

/** Loads both draft and live pages from `communityPages` + `communityProjects` (with legacy
 * fallback before migration). Used by mutations and `admin.community`. */
export async function loadPages(
  ctx: QueryCtx,
): Promise<{ draft: Page; draftRow: Row | null; live: Page; liveRow: Row | null; projectRows: ProjectRow[]; legacy: boolean }> {
  const [draftRow, liveRow, projectRows] = await Promise.all([row(ctx, "draft"), row(ctx, "live"), ctx.db.query("communityProjects").collect()]);
  if (projectRows.length === 0 && (hasLegacyProjects(draftRow) || hasLegacyProjects(liveRow))) {
    return { draft: pageOf(draftRow ?? liveRow), draftRow, live: pageOf(liveRow), liveRow, projectRows, legacy: true };
  }
  return {
    draft: assemblePage(draftRow ?? liveRow, projectRows, true),
    draftRow,
    live: assemblePage(liveRow, projectRows, false),
    liveRow,
    projectRows,
    legacy: false,
  };
}

type PlacedProject = { project: Project; sectionId: string; order: number };

function indexPlaced(page: Page): Map<string, PlacedProject> {
  const map = new Map<string, PlacedProject>();
  for (const s of page.sections) {
    for (let i = 0; i < s.projects.length; i++) {
      map.set(s.projects[i].id, { project: s.projects[i], sectionId: s.id, order: i });
    }
  }
  return map;
}

function projectColumns(placed: PlacedProject) {
  const { id: _id, ...rest } = placed.project;
  return {
    projectId: placed.project.id,
    ...rest,
    sectionId: placed.sectionId,
    order: placed.order,
  };
}

function computeDraftDiff(live: PlacedProject, draft: PlacedProject): ProjectDraft | undefined {
  const diff: ProjectDraft = {};
  const lp = live.project;
  const dp = draft.project;
  if (dp.name !== lp.name) diff.name = dp.name;
  if (dp.maker !== lp.maker) diff.maker = dp.maker;
  if (dp.description !== lp.description) diff.description = dp.description;
  if (dp.kind !== lp.kind) diff.kind = dp.kind;
  if (dp.url !== lp.url) diff.url = dp.url;
  if (dp.sourceUrl !== lp.sourceUrl) diff.sourceUrl = dp.sourceUrl;
  if (draft.sectionId !== live.sectionId) diff.sectionId = draft.sectionId;
  if (draft.order !== live.order) diff.order = draft.order;
  if (dp.size !== lp.size) diff.size = dp.size;
  if (dp.color !== lp.color) diff.color = dp.color;
  if (dp.icon !== lp.icon) diff.icon = dp.icon;
  if (dp.tint !== lp.tint) diff.tint = dp.tint;
  if (dp.until !== lp.until) diff.until = dp.until;
  return Object.keys(diff).length > 0 ? diff : undefined;
}

/** Syncs `communityProjects` so its live fields match `livePage` and its draft overlay matches
 * `draftPage`. Unchanged rows are untouched so Convex subscriptions stay quiet. */
async function syncProjects(
  ctx: MutationCtx,
  existingRows: ReadonlyArray<ProjectRow>,
  livePage: Page,
  draftPage: Page,
  at: number,
): Promise<void> {
  const liveMap = indexPlaced(livePage);
  const draftMap = indexPlaced(draftPage);
  const existingMap = new Map(existingRows.map((r) => [r.projectId, r]));
  const allIds = new Set([...liveMap.keys(), ...draftMap.keys()]);

  for (const row of existingRows) {
    if (!allIds.has(row.projectId)) await ctx.db.delete(row._id);
  }
  for (const id of allIds) {
    const inLive = liveMap.get(id);
    const inDraft = draftMap.get(id);
    const current = existingMap.get(id);
    const base = inLive ?? inDraft!;
    const published = inLive !== undefined;
    const draft = inLive && inDraft ? computeDraftDiff(inLive, inDraft) : undefined;
    const cols = projectColumns(base);

    if (!current) {
      await ctx.db.insert("communityProjects", { ...cols, published, ...(draft ? { draft } : {}), updatedAt: at });
      continue;
    }
    const prevComparable = {
      projectId: current.projectId,
      name: current.name,
      maker: current.maker,
      description: current.description,
      kind: current.kind,
      url: current.url,
      sourceUrl: current.sourceUrl,
      sectionId: current.sectionId,
      order: current.order,
      size: current.size,
      color: current.color,
      icon: current.icon,
      tint: current.tint,
      until: current.until,
      hidden: current.hidden,
      makerDiscordId: current.makerDiscordId,
      published: current.published,
      draft: current.draft ?? null,
    };
    const nextComparable = { ...cols, published, draft: draft ?? null };
    if (JSON.stringify(prevComparable) !== JSON.stringify(nextComparable)) {
      await ctx.db.patch(current._id, { ...cols, published, draft, updatedAt: at });
    }
  }
}

function snapshotOf(p: Project): Snapshot {
  const { name, maker, description, kind, url, sourceUrl } = p;
  return { name, maker, description, kind, url, sourceUrl };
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
  const { live: page, liveRow: live } = await loadLivePage(ctx);
  if (!live) return false;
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
    const [{ live, liveRow }, counts] = await Promise.all([loadLivePage(ctx), voteCounts(ctx)]);
    return publicPage(live, liveRow?.revision ?? 0, now(), counts, iconBase(), liveRow?.clickRanks);
  },
});

/** Resolves a live visible project's destination URL for `/c/<projectId>[/source]`. Returns null
 * for unknown, hidden, or expired projects so `/c/*` can never act as an open redirect. */
export const resolveRedirect = internalQuery({
  args: { projectId: v.string(), target: v.union(v.literal("main"), v.literal("source")) },
  handler: async (ctx, { projectId, target }): Promise<{ url: string } | null> => {
    const { live } = await loadLivePage(ctx);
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
    const { live } = await loadLivePage(ctx);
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
    const { draft, draftRow, live, liveRow } = await loadPages(ctx);
    return { draft, draftRevision: draftRow?.revision ?? 0, live, liveRevision: liveRow?.revision ?? 0 };
  },
});

async function writeMeta(ctx: MutationCtx, key: Key, existing: Row | null, next: Page, at: number): Promise<void> {
  const fields = { ...pageMetaOf(next), updatedAt: at };
  if (existing) await ctx.db.patch(existing._id, { ...fields, revision: existing.revision + 1 });
  else await ctx.db.insert("communityPages", { key, revision: 1, ...fields });
}

/** Changes the draft only. A change that changes nothing keeps the revision, so a repeated menu
 * pick doesn't make an open Publish button stale. */
async function editDraft(ctx: MutationCtx, fn: (page: Page) => Page): Promise<void> {
  const { draft, draftRow, live, liveRow, projectRows, legacy } = await loadPages(ctx);
  const after = fn(draft);
  if (!draftRow || JSON.stringify(after) !== JSON.stringify(draft)) {
    const at = now();
    await syncProjects(ctx, projectRows, live, after, at);
    await writeMeta(ctx, "draft", draftRow, after, at);
    if (legacy && liveRow) await ctx.db.patch(liveRow._id, pageMetaOf(live));
  }
}

/** Changes both copies at once, for things that must not wait for Publish. Each copy only moves
 * when `fn` changes it, so a project that is only in the draft leaves the live page alone. */
export async function editBoth(ctx: MutationCtx, fn: (page: Page) => Page): Promise<void> {
  const { draft, draftRow, live, liveRow, projectRows, legacy } = await loadPages(ctx);
  const draftAfter = fn(draft);
  const liveAfter = fn(live);
  const draftChanged = !draftRow || JSON.stringify(draftAfter) !== JSON.stringify(draft);
  const liveChanged = JSON.stringify(liveAfter) !== JSON.stringify(live);
  if (draftChanged || liveChanged) {
    const at = now();
    await syncProjects(ctx, projectRows, liveAfter, draftAfter, at);
    if (draftChanged) await writeMeta(ctx, "draft", draftRow, draftAfter, at);
    if (liveChanged) await writeMeta(ctx, "live", liveRow, liveAfter, at);
    else if (legacy && liveRow) await ctx.db.patch(liveRow._id, pageMetaOf(liveAfter));
  }
}

/** An unused 8-character id for a project or section. */
export async function freshId(ctx: QueryCtx): Promise<string> {
  const { draft, live } = await loadPages(ctx);
  const used = new Set([draft, live].flatMap((p) => p.sections.flatMap((s) => [s.id, ...s.projects.map((proj) => proj.id)])));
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
    const { draft: current } = await loadPages(ctx);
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
    const { draft: current } = await loadPages(ctx);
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
    const { draftRow, live, liveRow, projectRows, legacy } = await loadPages(ctx);
    const code = Array.from(randomBytes(8), (b) => SHORT_ID_ALPHABET[b & 31]).join("");
    const at = now();
    const preview = { code, expiresAt: at + PREVIEW_SECS };
    if (draftRow) {
      await ctx.db.patch(draftRow._id, { preview });
    } else {
      if (legacy) {
        await syncProjects(ctx, projectRows, live, live, at);
        if (liveRow) await ctx.db.patch(liveRow._id, pageMetaOf(live));
      }
      await ctx.db.insert("communityPages", { key: "draft", revision: 1, ...pageMetaOf(live), preview, updatedAt: at });
    }
    return { code };
  },
});

/** The draft as phones would see it, for the code from Preview; null for any other code. */
export const preview = query({
  args: { code: v.string() },
  handler: async (ctx, { code }): Promise<PublicPage | null> => {
    const { draft, draftRow } = await loadPages(ctx);
    const shown = draftRow?.preview;
    if (!draftRow || !shown || shown.expiresAt <= now() || shown.code !== code.trim().toUpperCase()) return null;
    return publicPage(draft, draftRow.revision, now(), await voteCounts(ctx));
  },
});

export type Published = { ok: true } | { ok: false; reason: "changed" | "unchanged" };

/** Copies the draft over the live page, but only if the draft is still the one the owner saw and
 * differs from it: publishing the same page again would only move the revision and send it to
 * every phone. `card` is the review card whose Publish was pressed; it is redrawn too. */
export const publish = internalMutation({
  args: { revision: v.number(), card: v.optional(v.string()) },
  handler: async (ctx, { revision, card }): Promise<Published> => {
    const { draft, draftRow, live, liveRow, projectRows, legacy } = await loadPages(ctx);
    if (card !== undefined) await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: card });
    if ((draftRow?.revision ?? 0) !== revision) return { ok: false, reason: "changed" };
    if (!draftRow || unpublished(draft, live).length === 0) return { ok: false, reason: "unchanged" };
    const at = now();
    await syncProjects(ctx, projectRows, draft, draft, at);
    await writeMeta(ctx, "live", liveRow, draft, at);
    if (legacy) await ctx.db.patch(draftRow._id, pageMetaOf(draft));
    const updatedLive = await row(ctx, "live");
    if (updatedLive) {
      const ranks = await computeClickRanks(ctx, draft, at);
      await ctx.db.patch(updatedLive._id, { clickRanks: ranks.length > 0 ? ranks : undefined });
    }
    // Move approved applications from the active queue to `communityApplicationLogs`.
    const approvedApps = await ctx.db
      .query("communityApplications")
      .withIndex("by_status_createdAt", (q) => q.eq("status", "approved"))
      .collect();
    for (const a of approvedApps) {
      const targetId = a.addedProjectId ?? a.projectId;
      const projectName = a.projectName ?? a.fields.name ?? (targetId ? findProject(draft, targetId)?.project.name : undefined) ?? "Project";
      await archiveApplication(ctx, a, {
        status: "approved",
        decidedAt: a.decidedAt ?? a.updatedAt,
        publishedAt: at,
        projectId: targetId,
        projectName,
      });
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
    const [channelId, { draft }] = await Promise.all([communityChannel(ctx), loadPages(ctx)]);
    const found = findProject(draft, project);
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
      await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: String(application._id) });
      return;
    }
    const { draft } = await loadPages(ctx);
    // A late retry for a project that is gone must not move the revision, or Publish is refused.
    if (!findProject(draft, target.project)) return;
    await editDraft(ctx, (p) => patchProject(p, target.project, { icon, ...(tint === null ? {} : { tint }) }));
  },
});

/** Why a waiting application's picture was not used. */
export const noteIcon = internalMutation({
  args: { application: v.id("communityApplications"), note: v.string() },
  handler: async (ctx, { application, note }): Promise<void> => {
    const found = await ctx.db.get(application);
    if (found?.status !== "pending") return;
    await ctx.db.patch(application, { iconNote: note, updatedAt: now() });
    await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: String(application) });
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
 * live page (hidden projects included) or an active application still uses them, and deleted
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
    const [{ draft, live }, activeApps] = await Promise.all([loadPages(ctx), ctx.db.query("communityApplications").collect()]);
    const used = new Set<string | null | undefined>([draft, live].flatMap((p) => p.sections.flatMap((s) => s.projects.map((proj) => proj.icon))));
    for (const application of activeApps) used.add(application.icon);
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
  if (icon === null) await ctx.scheduler.runAfter(0, internal.community.syncCard, { id: String(application) });
  else await ctx.scheduler.runAfter(0, internal.community.saveIcon, { target: { application }, url: icon.url, size: icon.size, placeholder: icon.placeholder, attempt: 0 });
}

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
    const [{ draft, live }, allPending] = await Promise.all([
      loadPages(ctx),
      ctx.db
        .query("communityApplications")
        .withIndex("by_status_createdAt", (q) => q.eq("status", "pending"))
        .collect(),
    ]);
    const project = a.projectId === null ? null : (findProject(live, a.projectId)?.project ?? null);
    if (a.projectId !== null) {
      if (!project) return { ok: false, refused: "gone" };
      if (project.makerDiscordId !== a.discordUserId) return { ok: false, refused: "not_yours" };
    } else if (!live.apply.open) {
      return { ok: false, refused: "closed" };
    }

    let typed: { name: string; description: string; url: string; kind: Kind };
    let fields: Fields;
    try {
      typed = {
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

    const waiting = allPending.filter((w) => w.discordUserId === a.discordUserId);
    // A second change to the same project replaces the first while it waits.
    const replaced = project ? (waiting.find((w) => w.projectId === project.id) ?? null) : null;

    // Prevent duplicate new-project submissions or colliding links across live, draft, and pending.
    const liveIds = new Set<string>();
    const candidates: DuplicateCandidate[] = [];
    for (const s of live.sections) {
      for (const p of s.projects) {
        liveIds.add(p.id);
        candidates.push({ id: p.id, name: p.name, url: p.url, discordUserId: p.makerDiscordId, status: "live" });
      }
    }
    for (const s of draft.sections) {
      for (const p of s.projects) {
        if (liveIds.has(p.id)) continue;
        candidates.push({ id: p.id, name: p.name, url: p.url, discordUserId: p.makerDiscordId, status: "draft" });
      }
    }
    for (const w of allPending) {
      if (replaced && w._id === replaced._id) continue;
      if (w.projectId === undefined && w.fields.name && w.fields.url) {
        candidates.push({ name: w.fields.name, url: w.fields.url, discordUserId: w.discordUserId, status: "pending" });
      }
    }
    if (!project) {
      const dup = findDuplicateNewProject({ name: typed.name, url: typed.url, discordUserId: a.discordUserId }, candidates);
      if (dup !== null) return { ok: false, invalid: dup };
    } else if (fields.url !== undefined) {
      const dup = findDuplicateEditUrl(project.id, fields.url, candidates);
      if (dup !== null) return { ok: false, invalid: dup };
    }

    if (!replaced && waiting.length >= MAX_WAITING) return { ok: false, refused: "too_many" };
    if (!(await rateLimits.check(ctx, "communityApply", {})).ok) return { ok: false, refused: "busy" };
    if (!(await rateLimits.limit(ctx, "communityApplyUser", { key: a.discordUserId })).ok) return { ok: false, refused: "busy_user" };
    await rateLimits.limit(ctx, "communityApply", {});

    const at = now();
    const next = {
      discordUserId: a.discordUserId,
      discordUsername: a.discordUsername,
      ...(project ? { projectId: project.id, projectName: project.name, was: snapshotOf(project) } : { projectName: typed.name }),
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
    if (!application) {
      const archived = await logOf(ctx, a.applicationId);
      if (archived && archived.discordUserId === a.discordUserId) return { ok: false, refused: "decided" };
      return { ok: false, refused: "not_yours" };
    }
    if (application.discordUserId !== a.discordUserId) return { ok: false, refused: "not_yours" };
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
    const { live } = await loadLivePage(ctx);
    const project = application.projectId === undefined ? null : (findProject(live, application.projectId)?.project ?? null);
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
    const since = now() - SHOWN_SECS;
    const [{ live }, pending, approvedActive, declinedLegacy, archivedLogs] = await Promise.all([
      loadLivePage(ctx),
      ctx.db
        .query("communityApplications")
        .withIndex("by_user_status", (q) => q.eq("discordUserId", discordUserId).eq("status", "pending"))
        .order("desc")
        .take(10),
      ctx.db
        .query("communityApplications")
        .withIndex("by_user_status", (q) => q.eq("discordUserId", discordUserId).eq("status", "approved"))
        .order("desc")
        .take(10),
      ctx.db
        .query("communityApplications")
        .withIndex("by_user_status", (q) => q.eq("discordUserId", discordUserId).eq("status", "declined"))
        .order("desc")
        .take(10),
      ctx.db
        .query("communityApplicationLogs")
        .withIndex("by_user_decidedAt", (q) => q.eq("discordUserId", discordUserId).gte("decidedAt", since))
        .order("desc")
        .take(10),
    ]);
    const all = live.sections.flatMap((s) => s.projects);
    const seen = new Set<string>();
    const combined: Array<{
      id: string;
      name: string;
      change: boolean;
      status: "pending" | "approved" | "declined";
      reason: string | null;
      iconNote: string | null;
      createdAt: number;
    }> = [];
    for (const a of [...pending, ...[...approvedActive, ...declinedLegacy].filter((x) => (x.decidedAt ?? x.updatedAt) >= since)]) {
      seen.add(String(a._id));
      combined.push({
        id: String(a._id),
        name: a.fields.name ?? a.projectName ?? all.find((p) => p.id === a.projectId)?.name ?? "Your project",
        change: a.projectId !== undefined,
        status: a.status,
        reason: a.reason ?? null,
        iconNote: a.iconNote ?? null,
        createdAt: a.createdAt,
      });
    }
    for (const entry of archivedLogs) {
      if (seen.has(entry.applicationId)) continue;
      combined.push({
        id: entry.applicationId,
        name: entry.fields.name ?? entry.projectName ?? all.find((p) => p.id === entry.projectId)?.name ?? "Your project",
        change: entry.action === "edit",
        status: entry.status,
        reason: entry.reason ?? null,
        iconNote: entry.iconNote ?? null,
        createdAt: entry.createdAt,
      });
    }
    return {
      open: live.apply.open,
      waiting: pending.length,
      projects: all.filter((p) => p.makerDiscordId === discordUserId).map(({ id, name, description, url, kind }) => ({ id, name, description, url, kind })),
      applications: combined
        .sort((x, y) => y.createdAt - x.createdAt)
        .slice(0, 10)
        .map(({ createdAt: _createdAt, ...rest }) => rest),
    };
  },
});

// Reviewing, from the cards in the panel's channel (`cp:ok|no|edit:<id>`). Approving writes into
// the draft only; students see it after Publish.

type Application = Doc<"communityApplications">;
type ApplicationLog = Doc<"communityApplicationLogs">;

const logOf = (ctx: QueryCtx, applicationId: string): Promise<ApplicationLog | null> =>
  ctx.db
    .query("communityApplicationLogs")
    .withIndex("by_applicationId", (q) => q.eq("applicationId", applicationId))
    .unique();

/** Moves an application out of the active `communityApplications` queue into
 * `communityApplicationLogs` (idempotent on `applicationId`). */
async function archiveApplication(
  ctx: MutationCtx,
  a: Application,
  extra: {
    status: "approved" | "declined";
    reason?: string;
    decidedAt: number;
    publishedAt?: number;
    projectId?: string;
    projectName: string;
    was?: Snapshot;
  },
): Promise<void> {
  const appId = String(a._id);
  const existing = await logOf(ctx, appId);
  if (!existing) {
    await ctx.db.insert("communityApplicationLogs", {
      applicationId: appId,
      action: a.projectId === undefined ? "new" : "edit",
      discordUserId: a.discordUserId,
      discordUsername: a.discordUsername,
      projectId: extra.projectId ?? a.addedProjectId ?? a.projectId,
      projectName: extra.projectName,
      fields: a.fields,
      was: extra.was ?? a.was,
      icon: a.icon,
      tint: a.tint,
      iconNote: a.iconNote,
      status: extra.status,
      reason: extra.reason ?? a.reason,
      notified: a.notified,
      channelId: a.channelId,
      messageId: a.messageId,
      createdAt: a.createdAt,
      decidedAt: extra.decidedAt,
      publishedAt: extra.publishedAt,
    });
  }
  await ctx.db.delete(a._id);
}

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

type ReviewRecord =
  | {
      source: "queue";
      id: string;
      action: "new" | "edit";
      projectId: string | undefined;
      addedProjectId: string | undefined;
      fields: Fields;
      was: Snapshot | undefined;
      icon: string | undefined;
      iconNote: string | undefined;
      status: "pending" | "approved" | "declined";
      reason: string | undefined;
      notified: boolean | undefined;
      discordUserId: string;
      discordUsername: string;
      channelId: string | undefined;
      messageId: string | undefined;
      publishedAt: undefined;
    }
  | {
      source: "log";
      id: string;
      action: "new" | "edit";
      projectId: string | undefined;
      addedProjectId: string | undefined;
      fields: Fields;
      was: Snapshot | undefined;
      icon: string | undefined;
      iconNote: string | undefined;
      status: "approved" | "declined";
      reason: string | undefined;
      notified: boolean | undefined;
      discordUserId: string;
      discordUsername: string;
      channelId: string | undefined;
      messageId: string | undefined;
      publishedAt: number | undefined;
    };

async function viewOf(ctx: QueryCtx, r: ReviewRecord): Promise<ReviewView> {
  const { draft, draftRow, live } = await loadPages(ctx);
  const draftTarget = r.projectId === undefined ? null : (findProject(draft, r.projectId)?.project ?? null);
  // While pending, compare against the current draft (and detect removal). Once decided, keep the
  // pre-edit snapshot so approving an edit doesn't overwrite `Was:` with the new value.
  const was = r.action === "new" ? null : r.status === "pending" ? draftTarget : (r.was ?? draftTarget);
  const base = iconBase();
  const added = r.status === "approved" ? (r.addedProjectId ?? r.projectId) : undefined;
  return {
    id: r.id,
    status: r.status,
    discordUserId: r.discordUserId,
    discordUsername: r.discordUsername,
    fields: r.fields,
    target: r.action === "new" ? { kind: "new" } : was ? { kind: "change", was } : { kind: "gone" },
    iconUrl: r.icon !== undefined && base !== null ? `${base}/community/icons/${r.icon}` : null,
    iconNote: r.iconNote ?? null,
    reason: r.reason ?? null,
    notified: r.notified ?? null,
    approved:
      added !== undefined && findProject(draft, added)
        ? {
            projectId: added,
            revision: draftRow?.revision ?? 0,
            publishable: r.publishedAt === undefined && unpublished(draft, live).length > 0,
          }
        : null,
  };
}

async function applicationOf(ctx: QueryCtx, id: string): Promise<Application | null> {
  const normalized = ctx.db.normalizeId("communityApplications", id);
  return normalized === null ? null : await ctx.db.get(normalized);
}

async function lookupReviewRecord(ctx: QueryCtx, id: string): Promise<ReviewRecord | null> {
  const a = await applicationOf(ctx, id);
  if (a) {
    return {
      source: "queue",
      id: String(a._id),
      action: a.projectId === undefined ? "new" : "edit",
      projectId: a.projectId,
      addedProjectId: a.addedProjectId,
      fields: a.fields,
      was: a.was,
      icon: a.icon,
      iconNote: a.iconNote,
      status: a.status,
      reason: a.reason,
      notified: a.notified,
      discordUserId: a.discordUserId,
      discordUsername: a.discordUsername,
      channelId: a.channelId,
      messageId: a.messageId,
      publishedAt: undefined,
    };
  }
  const entry = await logOf(ctx, id);
  if (!entry) return null;
  return {
    source: "log",
    id: entry.applicationId,
    action: entry.action,
    projectId: entry.projectId,
    addedProjectId: entry.action === "new" ? entry.projectId : undefined,
    fields: entry.fields,
    was: entry.was,
    icon: entry.icon,
    iconNote: entry.iconNote,
    status: entry.status,
    reason: entry.reason,
    notified: entry.notified,
    discordUserId: entry.discordUserId,
    discordUsername: entry.discordUsername,
    channelId: entry.channelId,
    messageId: entry.messageId,
    publishedAt: entry.publishedAt,
  };
}

/** One application as its card shows it, where cards go, and where its own card is. */
export const review = internalQuery({
  args: { id: v.string() },
  handler: async (ctx, { id }): Promise<{ view: ReviewView; channelId: string | null; card: { channelId: string; messageId: string } | null } | null> => {
    const r = await lookupReviewRecord(ctx, id);
    if (!r) return null;
    return {
      view: await viewOf(ctx, r),
      channelId: await communityChannel(ctx),
      card: r.channelId !== undefined && r.messageId !== undefined ? { channelId: r.channelId, messageId: r.messageId } : null,
    };
  },
});

export const recordCard = internalMutation({
  args: { id: v.string(), channelId: v.string(), messageId: v.string() },
  handler: async (ctx, { id, channelId, messageId }): Promise<void> => {
    const a = await applicationOf(ctx, id);
    if (a) {
      await ctx.db.patch(a._id, { channelId, messageId });
      return;
    }
    const entry = await logOf(ctx, id);
    if (entry) await ctx.db.patch(entry._id, { channelId, messageId });
  },
});

/** Posts the application's card, or brings it up to date; a deleted card is posted again. Quiet
 * without `DISCORD_BOT_TOKEN`.
 * shortcut: a failed call is logged, not retried (the next change to the application tries again,
 * and the panel's Waiting list shows it meanwhile); add retries if cards go missing. */
export const syncCard = internalAction({
  args: { id: v.string() },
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
 * only its own parts into the draft, so the owner's edits to other parts stay. Declined
 * applications move immediately to `communityApplicationLogs`; approved ones move on Publish. */
export const decide = internalMutation({
  args: { id: v.string(), decision: v.union(v.literal("approved"), v.literal("declined")), reason: v.optional(v.string()) },
  handler: async (ctx, { id, decision, reason }): Promise<Decided> => {
    const a = await applicationOf(ctx, id);
    if (!a) {
      return (await logOf(ctx, id)) ? { ok: false, reason: "decided" } : { ok: false, reason: "not_found" };
    }
    if (a.status !== "pending") return { ok: false, reason: "decided" };
    const cleanReason = decision === "declined" && reason !== undefined && reason.trim() !== "" ? cleanLine(reason, MAX_REASON, "reason") : undefined;
    const { draft } = await loadPages(ctx);
    let projectId = a.projectId;
    let projectName = a.projectName ?? a.fields.name;
    let was = a.was;
    if (decision === "approved") {
      const icon = a.icon === undefined ? {} : { icon: a.icon, tint: a.tint ?? null };
      if (projectId !== undefined) {
        const existing = findProject(draft, projectId)?.project;
        if (!existing) return { ok: false, reason: "gone" };
        was = was ?? snapshotOf(existing);
        projectName = projectName ?? existing.name;
        const target = projectId;
        await editDraft(ctx, (p) => patchProject(p, target, { ...a.fields, ...icon }));
      } else {
        if (draft.sections.flatMap((s) => s.projects).length >= MAX_PROJECTS) return { ok: false, reason: "full" };
        const { name, maker, description, kind, url, sourceUrl } = a.fields;
        if (name === undefined || maker === undefined || description === undefined || kind === undefined || url === undefined) {
          return badRequest("That application is missing a part.");
        }
        projectId = await freshId(ctx);
        projectName = name;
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
    const appIdStr = String(a._id);
    if (decision === "declined") {
      const targetProj = projectId ? findProject(draft, projectId)?.project : undefined;
      await archiveApplication(ctx, a, {
        status: "declined",
        reason: cleanReason,
        decidedAt: at,
        projectId,
        projectName: projectName ?? targetProj?.name ?? "Project",
        was: was ?? (targetProj ? snapshotOf(targetProj) : undefined),
      });
    } else {
      const added = a.projectId === undefined ? projectId : undefined;
      await ctx.db.patch(a._id, {
        status: "approved",
        reason: undefined,
        decidedAt: at,
        updatedAt: at,
        addedProjectId: added,
        ...(projectName === undefined ? {} : { projectName }),
        ...(was === undefined ? {} : { was }),
      });
    }
    await ctx.scheduler.runAfter(0, internal.community.tellStudent, { id: appIdStr });
    if (decision === "approved") {
      await ctx.scheduler.runAfter(0, internal.community.grantMakerRole, { discordUserId: a.discordUserId });
    }
    log({}, `community: application ${appIdStr} ${decision}${projectId === undefined ? "" : `, project ${projectId}`}`);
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
    const [{ guildId, roleId }, { draft, live }, approvedApps, approvedLogs] = await Promise.all([
      communityDiscord(ctx),
      loadPages(ctx),
      ctx.db
        .query("communityApplications")
        .withIndex("by_status_createdAt", (q) => q.eq("status", "approved"))
        .collect(),
      ctx.db
        .query("communityApplicationLogs")
        .withIndex("by_status_decidedAt", (q) => q.eq("status", "approved"))
        .collect(),
    ]);
    const hiddenProjects = new Set<string>();
    const makers = new Set<string>();
    for (const p of [live, draft]) {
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
    for (const entry of approvedLogs) {
      if (entry.projectId && hiddenProjects.has(entry.projectId)) continue;
      if (isDiscordSnowflake(entry.discordUserId)) makers.add(entry.discordUserId);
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
  args: { id: v.string(), notified: v.boolean() },
  handler: async (ctx, { id, notified }): Promise<void> => {
    const a = await applicationOf(ctx, id);
    if (a) {
      await ctx.db.patch(a._id, { notified });
      await ctx.scheduler.runAfter(0, internal.community.syncCard, { id });
      return;
    }
    const entry = await logOf(ctx, id);
    if (!entry) return;
    await ctx.db.patch(entry._id, { notified });
    await ctx.scheduler.runAfter(0, internal.community.syncCard, { id });
  },
});

/** Messages the student how it went, then redraws the card. Closed messages are no failure: the
 * card says so, and /project shows the same status and reason. */
export const tellStudent = internalAction({
  args: { id: v.string() },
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
    if (!a) return (await logOf(ctx, e.id)) ? { ok: false, reason: "decided" } : { ok: false, reason: "not_found" };
    if (a.status !== "pending") return { ok: false, reason: "decided" };
    const { draft } = await loadPages(ctx);
    const was = a.projectId === undefined ? null : (findProject(draft, a.projectId)?.project ?? null);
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
    await ctx.db.patch(a._id, {
      fields,
      ...(was ? { projectName: was.name } : fields.name ? { projectName: fields.name } : {}),
      updatedAt: now(),
    });
    log({}, `community: application ${a._id} edited by the owner`);
    return { ok: true };
  },
});

/** Part of the 15-minute sweep: archived application logs go 30 days after the decision, when
 * /project stops showing them. Active queue rows wait until published/declined. */
export async function sweepApplications(ctx: MutationCtx, at: number, batch: number): Promise<void> {
  const staleLogs = await ctx.db
    .query("communityApplicationLogs")
    .withIndex("by_decidedAt", (q) => q.lte("decidedAt", at - SHOWN_SECS))
    .take(batch);
  for (const entry of staleLogs) await ctx.db.delete(entry._id);
  // Also prune any legacy decided rows still sitting in `communityApplications` past 30 days.
  for (const status of ["approved", "declined"] as const) {
    const stale = await ctx.db
      .query("communityApplications")
      .withIndex("by_status_decidedAt", (q) => q.eq("status", status).lte("decidedAt", at - SHOWN_SECS))
      .take(batch);
    for (const a of stale) await ctx.db.delete(a._id);
  }
}

/** One-shot idempotent migration:
 * 1. Moves embedded `communityPages.sections[].projects` into flat `communityProjects` rows and
 *    strips `projects` from `communityPages`.
 * 2. Moves decided/published `communityApplications` rows into `communityApplicationLogs` so
 *    `communityApplications` stays a pure active queue.
 * 3. Backfills `projectName` / `was` on any remaining pending edit rows. */
export const migrateCommunityTables = internalMutation({
  args: {},
  handler: async (
    ctx,
  ): Promise<{ projectsMigrated: number; pagesStripped: number; logsArchived: number; pendingUpdated: number; pendingKept: number }> => {
    const at = now();
    const { draft, draftRow, live, liveRow, projectRows, legacy } = await loadPages(ctx);

    let projectsMigrated = 0;
    let pagesStripped = 0;
    if (legacy) {
      await syncProjects(ctx, projectRows, live, draft, at);
      projectsMigrated = (await ctx.db.query("communityProjects").collect()).length;
    }
    for (const pageRow of [draftRow, liveRow]) {
      if (!pageRow) continue;
      if (pageRow.sections.some((s) => s.projects !== undefined)) {
        const meta = pageMetaOf(pageOf(pageRow));
        await ctx.db.patch(pageRow._id, meta);
        pagesStripped++;
      }
    }

    const updatedProjects = await ctx.db.query("communityProjects").collect();
    const projectById = new Map(updatedProjects.map((p) => [p.projectId, p]));
    const allApps = await ctx.db.query("communityApplications").collect();
    const hasUnpublished = unpublished(draft, live).length > 0;

    let logsArchived = 0;
    let pendingUpdated = 0;
    let pendingKept = 0;
    for (const a of allApps) {
      if (a.status === "pending") {
        pendingKept++;
        if (a.projectName === undefined || (a.projectId !== undefined && a.was === undefined)) {
          const target = a.projectId ? findProject(draft, a.projectId)?.project : undefined;
          const nextName = a.projectName ?? a.fields.name ?? target?.name;
          const nextWas = a.was ?? (target ? snapshotOf(target) : undefined);
          await ctx.db.patch(a._id, {
            ...(nextName === undefined ? {} : { projectName: nextName }),
            ...(nextWas === undefined ? {} : { was: nextWas }),
          });
          pendingUpdated++;
        }
        continue;
      }
      if (a.status === "declined") {
        const targetId = a.projectId;
        const proj = targetId ? projectById.get(targetId) : undefined;
        await archiveApplication(ctx, a, {
          status: "declined",
          decidedAt: a.decidedAt ?? a.updatedAt,
          projectId: targetId,
          projectName: a.projectName ?? a.fields.name ?? proj?.name ?? "Project",
        });
        logsArchived++;
        continue;
      }
      // Approved: archive if already published (or project was removed / no draft changes left).
      const targetId = a.addedProjectId ?? a.projectId;
      const proj = targetId ? projectById.get(targetId) : undefined;
      const stillUnpublished = hasUnpublished && proj !== undefined && (!proj.published || proj.draft !== undefined);
      if (!stillUnpublished) {
        await archiveApplication(ctx, a, {
          status: "approved",
          decidedAt: a.decidedAt ?? a.updatedAt,
          publishedAt: a.decidedAt ?? a.updatedAt,
          projectId: targetId,
          projectName: a.projectName ?? a.fields.name ?? proj?.name ?? "Project",
        });
        logsArchived++;
      }
    }

    log(
      {},
      `community: migration complete (projects=${projectsMigrated}, pagesStripped=${pagesStripped}, logsArchived=${logsArchived}, pendingKept=${pendingKept})`,
    );
    return { projectsMigrated, pagesStripped, logsArchived, pendingUpdated, pendingKept };
  },
});
