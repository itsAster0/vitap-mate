// Community projects: the page phones read (`page`), and the owner's draft and live copies behind
// the Discord panel. Page rules live in lib/community.ts.

import { readStreamCapped } from "@vmate/edge-kit/http";
import { type Infer, v } from "convex/values";
import { internal } from "./_generated/api";
import type { Doc } from "./_generated/dataModel";
import { type MutationCtx, type QueryCtx, internalAction, internalMutation, internalQuery, query } from "./_generated/server";
import {
  MAX_APPLY_LINE,
  MAX_LINE,
  type Page,
  type PublicPage,
  addSection,
  cleanLine,
  emptyPage,
  findProject,
  moveProject,
  moveSection,
  moveToSection,
  patchProject,
  publicPage,
  removeProject,
  removeSection,
  renameSection,
  setSize,
} from "./lib/community";
import { randomBytes, sha256Hex } from "./lib/crypto";
import { SHORT_ID_ALPHABET } from "./lib/discordFeedback";
import { badRequest } from "./lib/errors";
import { MAX_ICON_BYTES, averageColor, iconProblem, readPicture } from "./lib/image";
import { logWarn, now } from "./lib/util";
import { communityKind } from "./schema";

type Key = "draft" | "live";
type Row = Doc<"communityPages">;

const row = (ctx: QueryCtx, key: Key): Promise<Row | null> =>
  ctx.db
    .query("communityPages")
    .withIndex("by_key", (q) => q.eq("key", key))
    .unique();

function pageOf(r: Row | null): Page {
  if (!r) return emptyPage();
  const { title, showOnMore, apply, topId, sections } = r;
  return { title, showOnMore, apply, topId, sections };
}

/** What phones read. Takes `{}` and no `flow`, so every phone shares one subscription. */
export const page = query({
  args: {},
  handler: async (ctx): Promise<PublicPage> => {
    const live = await row(ctx, "live");
    return publicPage(pageOf(live), live?.revision ?? 0, now());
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

/** Changes the draft only. */
async function editDraft(ctx: MutationCtx, fn: (page: Page) => Page): Promise<number> {
  const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
  await write(ctx, "draft", draft, fn(pageOf(draft ?? live)));
  return (draft?.revision ?? 0) + 1;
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
    } else if (c.op === "applyOpen") {
      await editBoth(ctx, (p) => ({ ...p, apply: { ...p.apply, open: c.open } }));
    } else {
      const newId = c.op === "addSection" ? await freshId(ctx) : "";
      await editDraft(ctx, (p) => applyChange(p, c, newId));
    }
    return { revision: (await row(ctx, "draft"))?.revision ?? 0 };
  },
});

/** Copies the draft over the live page, but only if the draft is still the one the owner saw. */
export const publish = internalMutation({
  args: { revision: v.number() },
  handler: async (ctx, { revision }): Promise<{ ok: boolean }> => {
    const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
    if (!draft || draft.revision !== revision) return { ok: false };
    await write(ctx, "live", live, pageOf(draft));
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

/** Where the picture goes. Task 3 adds `{ application }`. */
const iconTarget = v.object({ project: v.string() });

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
    if (!parsed || parsed.protocol !== "https:" || !ICON_HOSTS.has(parsed.hostname)) return { ok: false, problem: "The icon must be uploaded to Discord." };
    if (size > MAX_ICON_BYTES) return { ok: false, problem: iconProblem({ size, width: null, height: null }) ?? "" };

    let body: ArrayBuffer | null = null;
    try {
      const res = await fetch(parsed, { signal: AbortSignal.timeout(ICON_FETCH_MS) });
      if (!res.ok) throw new Error(`status ${res.status}`);
      body = await readStreamCapped(res.body, Number(res.headers.get("content-length") ?? "") || null, MAX_ICON_BYTES);
    } catch (e) {
      const delay = ICON_RETRY_SECS[attempt];
      logWarn({}, `community: icon download failed (${e instanceof Error ? e.message : "error"}), ${delay === undefined ? "giving up" : `retry in ${delay}s`}`);
      if (delay !== undefined) await ctx.scheduler.runAfter(delay * 1000, internal.community.saveIcon, { target, url, size, placeholder, attempt: attempt + 1 });
      return { ok: false, problem: null };
    }
    if (body === null) return { ok: false, problem: iconProblem({ size: MAX_ICON_BYTES + 1, width: null, height: null }) ?? "" };

    const bytes = new Uint8Array(body);
    const picture = readPicture(bytes);
    const problem = iconProblem({ size: bytes.length, width: picture?.width ?? null, height: picture?.height ?? null });
    if (problem !== null || picture === null) return { ok: false, problem: problem ?? "" };

    const icon = await ctx.runMutation(internal.community.putIcon, { hash: (await sha256Hex(bytes)).slice(0, 32), type: picture.type, bytes: body });
    await ctx.runMutation(internal.community.setIcon, { target, icon, tint: averageColor(placeholder) });
    return { ok: true, icon };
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

/** Points a draft project at a stored icon. The colour is only replaced when Discord sent one. */
export const setIcon = internalMutation({
  args: { target: iconTarget, icon: v.string(), tint: v.union(v.string(), v.null()) },
  handler: async (ctx, { target, icon, tint }): Promise<void> => {
    const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
    const before = pageOf(draft ?? live);
    // A late retry for a project that is gone must not move the revision, or Publish is refused.
    if (!findProject(before, target.project)) return;
    await write(ctx, "draft", draft, patchProject(before, target.project, { icon, ...(tint === null ? {} : { tint }) }));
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

/** Part of the 15-minute sweep: icons whose check is due are kept 7 days more when the draft or
 * the live page (hidden projects included) still shows them, and deleted otherwise. */
export async function sweepIcons(ctx: MutationCtx, at: number): Promise<void> {
  const due = await ctx.db
    .query("communityIcons")
    .withIndex("by_checkAt", (q) => q.lte("checkAt", at))
    .take(ICON_SWEEP_BATCH);
  if (due.length === 0) return;
  const [draft, live] = await Promise.all([row(ctx, "draft"), row(ctx, "live")]);
  const used = new Set([draft, live].flatMap((r) => pageOf(r).sections.flatMap((s) => s.projects.map((p) => p.icon))));
  for (const icon of due) {
    if (used.has(icon.hash)) await ctx.db.patch(icon._id, { checkAt: at + ICON_RECHECK_SECS });
    else await ctx.db.delete(icon._id);
  }
}
