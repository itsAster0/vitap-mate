// Community projects: the page phones read (`page`), and the owner's draft and live copies behind
// the Discord panel. Page rules live in lib/community.ts.

import { readStreamCapped } from "@vmate/edge-kit/http";
import { type Infer, v } from "convex/values";
import { internal } from "./_generated/api";
import type { Doc, Id } from "./_generated/dataModel";
import { type MutationCtx, type QueryCtx, internalAction, internalMutation, internalQuery, query } from "./_generated/server";
import {
  type Kind,
  MAX_APPLY_LINE,
  MAX_LINE,
  type Page,
  type Project,
  type PublicPage,
  addSection,
  cleanDescription,
  cleanLine,
  cleanLink,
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
import type { Mine, Refusal } from "./lib/discordCommunity";
import { SHORT_ID_ALPHABET } from "./lib/discordFeedback";
import { badRequest, errorData } from "./lib/errors";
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
    // An application keeps going without its picture, and says why.
    const refuse = async (problem: string): Promise<IconResult> => {
      if ("application" in target) await ctx.runMutation(internal.community.noteIcon, { application: target.application, note: problem });
      return { ok: false, problem };
    };
    if (!parsed || parsed.protocol !== "https:" || !ICON_HOSTS.has(parsed.hostname)) return await refuse("The icon must be uploaded to Discord.");
    if (size > MAX_ICON_BYTES) return await refuse(iconProblem({ size, width: null, height: null }) ?? "");

    let body: ArrayBuffer | null = null;
    try {
      const res = await fetch(parsed, { signal: AbortSignal.timeout(ICON_FETCH_MS) });
      if (!res.ok) throw new Error(`status ${res.status}`);
      body = await readStreamCapped(res.body, Number(res.headers.get("content-length") ?? "") || null, MAX_ICON_BYTES);
    } catch (e) {
      const delay = ICON_RETRY_SECS[attempt];
      logWarn({}, `community: icon download failed (${e instanceof Error ? e.message : "error"}), ${delay === undefined ? "giving up" : `retry in ${delay}s`}`);
      if (delay !== undefined) await ctx.scheduler.runAfter(delay * 1000, internal.community.saveIcon, { target, url, size, placeholder, attempt: attempt + 1 });
      else if ("application" in target) await ctx.runMutation(internal.community.noteIcon, { application: target.application, note: ICON_LOST });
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
      if (application?.status === "pending") await ctx.db.patch(application._id, { icon, tint: tint ?? undefined, iconNote: undefined, updatedAt: now() });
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
    if (found?.status === "pending") await ctx.db.patch(application, { iconNote: note, updatedAt: now() });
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

/** Part of the 15-minute sweep: icons whose check is due are kept 7 days more when the draft,
 * the live page (hidden projects included) or a waiting application still uses them, and deleted
 * otherwise. */
export async function sweepIcons(ctx: MutationCtx, at: number): Promise<void> {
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
}

// Applying, from Discord (/project and the "Add your project" button). Every refusal comes back as
// a value, so the rate limits spent stay spent.

const MAX_WAITING = 2;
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
function invalid(e: unknown): Refused {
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

/** Copies an upload after the answer, since Discord wants one within 3 seconds. */
async function takeIcon(ctx: MutationCtx, application: Id<"communityApplications">, icon: Upload): Promise<void> {
  await ctx.scheduler.runAfter(0, internal.community.saveIcon, { target: { application }, url: icon.url, size: icon.size, placeholder: icon.placeholder, attempt: 0 });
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
    if (a.icon !== null && iconNote === null) await takeIcon(ctx, id, a.icon);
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
    const project = application.projectId === undefined ? null : (findProject(pageOf(await row(ctx, "live")), application.projectId)?.project ?? null);
    const fields: Fields = { ...application.fields, ...typed };
    // A change keeps only what differs from the live project.
    if (project) for (const key of ["maker", "sourceUrl"] as const) if (fields[key] === project[key]) delete fields[key];

    const iconNote = a.icon === null ? null : iconProblem(a.icon);
    await ctx.db.patch(application._id, { fields, ...(a.icon === null ? {} : { iconNote: iconNote ?? undefined }), updatedAt: now() });
    if (a.icon !== null && iconNote === null) await takeIcon(ctx, application._id, a.icon);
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
