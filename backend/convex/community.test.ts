// Community projects: the page rules, the public view shared with the app, the draft and live
// copies, and Publish.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import vector from "../../rust/vmate-shared/vectors/community_page.json";
import { type T, advance, codeOf, phone, prove, setup } from "../test/kit";
import { api, internal } from "./_generated/api";
import type { Doc } from "./_generated/dataModel";
import type { Change } from "./community";
import {
  type Page,
  type Project,
  addProject,
  addSection,
  appendUtm,
  cleanDescription,
  cleanLine,
  cleanLink,
  emptyPage,
  endOfDayIndia,
  isBotOrPrefetch,
  istDay,
  moveProject,
  moveSection,
  moveToSection,
  publicPage,
  rankProjectsByClicks,
  removeProject,
  removeSection,
  renameSection,
  setSectionSort,
  setSize,
  unpublished,
} from "./lib/community";
import { type CpId, cpId, parseCpId } from "./lib/discordCommunity";

const project = (id: string, extra: Partial<Project> = {}): Project => ({
  id,
  name: `Project ${id}`,
  maker: "Student name",
  description: "Does something useful.",
  kind: "app",
  url: `https://${id}.example/`,
  sourceUrl: null,
  size: "card",
  color: "theme",
  icon: null,
  tint: null,
  until: null,
  hidden: false,
  makerDiscordId: "100000000000000001",
  ...extra,
});

/** Sections of project ids, e.g. `pageOf(["a", "b"], ["c"])`. */
const pageOf = (...sections: string[][]): Page => ({
  ...emptyPage(),
  sections: sections.map((ids, i) => ({ id: `s${i + 1}`, title: `Section ${i + 1}`, projects: ids.map((id) => project(id)) })),
});
const ids = (page: Page) => page.sections.map((s) => s.projects.map((p) => p.id));
const message = (fn: () => unknown): string => {
  try {
    fn();
  } catch (e) {
    return JSON.stringify((e as { data?: unknown }).data);
  }
  return "no error";
};

describe("page rules", () => {
  it("matches the shared example", () => {
    expect(publicPage(vector.stored as Page, 7, vector.now, vector.counts, vector.redirectBase)).toEqual(vector.page);
  });

  it("moves a project past the end of its section into the next one, and back", () => {
    expect(ids(moveProject(pageOf(["a", "b"], ["c"]), "b", 1))).toEqual([["a"], ["b", "c"]]);
    expect(ids(moveProject(pageOf(["a"], ["b", "c"]), "b", -1))).toEqual([["a", "b"], ["c"]]);
    expect(ids(moveProject(pageOf(["a", "b"]), "a", 1))).toEqual([["b", "a"]]);
  });

  it("leaves the page alone at the very ends", () => {
    const page = pageOf(["a", "b"], ["c"]);
    expect(moveProject(page, "a", -1)).toBe(page);
    expect(moveProject(page, "c", 1)).toBe(page);
  });

  it("keeps one top project and its place", () => {
    const page = pageOf(["a", "b"]);
    const big = setSize(page, "a", "big");
    expect(big.topId).toBe("a");
    expect(ids(big)).toEqual([["a", "b"]]);
    expect(setSize(big, "b", "big").topId).toBe("b");
    expect(setSize(big, "a", "card").topId).toBeNull();
    expect(setSize(big, "b", "wide").topId).toBe("a");
    expect(setSize(big, "b", "wide").sections[0].projects[1].size).toBe("wide");
    expect(removeProject(big, "a").topId).toBeNull();
  });

  it("moves a project to the end of another section", () => {
    expect(ids(moveToSection(pageOf(["a", "b"], ["c"]), "a", "s2"))).toEqual([["b"], ["c", "a"]]);
  });

  it("moves projects of a removed section up, or to the start of the next for the first, and keeps the last", () => {
    expect(ids(removeSection(pageOf(["a"], ["b"], ["c"]), "s2"))).toEqual([["a", "b"], ["c"]]);
    expect(ids(removeSection(pageOf(["a"], ["b"], ["c"]), "s1"))).toEqual([["a", "b"], ["c"]]);
    expect(message(() => removeSection(pageOf(["a"]), "s1"))).toContain("last section");
  });

  it("orders and renames sections", () => {
    const page = pageOf(["a"], ["b"]);
    expect(moveSection(page, "s2", -1).sections.map((s) => s.id)).toEqual(["s2", "s1"]);
    expect(moveSection(page, "s1", -1)).toBe(page);
    expect(renameSection(page, "s1", "  ").sections[0].title).toBeNull();
    expect(addSection(page, "s3", "New").sections[2]).toEqual({ id: "s3", title: "New", projects: [] });
  });

  it("holds at most 60 projects and 10 sections", () => {
    let page = emptyPage();
    for (let i = 0; i < 60; i++) page = addProject(page, project(`p${i}`));
    expect(message(() => addProject(page, project("extra")))).toContain("at most 60");
    let sections = emptyPage();
    for (let i = 0; i < 10; i++) sections = addSection(sections, `s${i}`, null);
    expect(message(() => addSection(sections, "extra", null))).toContain("at most 10");
  });

  it("throws for an unknown id", () => {
    expect(message(() => moveProject(pageOf(["a"]), "zzz", 1))).toContain("bad_request");
    expect(message(() => moveToSection(pageOf(["a"]), "a", "nope"))).toContain("bad_request");
  });

  it("cleans links", () => {
    expect(cleanLink(" example.com/a ")).toBe("https://example.com/a");
    expect(cleanLink("https://exämple.com")).toMatch(/^https:\/\/xn--/);
    expect(message(() => cleanLink("http://example.com"))).toContain("bad_request");
    // Students read these: no technical words.
    for (const bad of ["http://example.com", "https://a@b.com", "javascript:alert(1)", "a b"]) {
      const said = JSON.parse(message(() => cleanLink(bad))).error as string;
      expect(said, bad).toBe("Use a secure link, like the one in your browser's address bar.");
    }
    expect(message(() => cleanLink(`example.com/${"a".repeat(300)}`))).toContain("link must be at most 300 characters.");
    expect(message(() => cleanLink("https://a@b.com"))).toContain("bad_request");
    expect(message(() => cleanLink("javascript:alert(1)"))).toContain("bad_request");
    expect(message(() => cleanLink(`example.com/${"a".repeat(300)}`))).toContain("bad_request");
  });

  it("cleans text", () => {
    expect(cleanLine("  Block \n\t Finder‮ ", 40, "name")).toBe("Block Finder");
    expect(cleanLine("a\u0007b", 40, "name")).toBe("ab");
    expect(cleanLine("👨‍👩‍👧 family", 40, "name")).toBe("👨‍👩‍👧 family");
    expect(message(() => cleanLine(" \n ", 40, "name"))).toContain("name is required");
    expect(message(() => cleanLine("x".repeat(41), 40, "name"))).toContain("at most 40");
    expect(cleanDescription("one  line\r\n\r\n\r\nnext‪ line")).toBe("one line\nnext line");
    expect(message(() => cleanDescription("x".repeat(301)))).toContain("at most 300");
  });

  it("ends a day at 23:59:59 India time, and refuses bad, past and far dates", () => {
    const now = 1_800_000_000; // 15 Jan 2027
    expect(endOfDayIndia("31/01/2027", now)).toBe(1801420199);
    expect(endOfDayIndia(" 2027-01-31 ", now)).toBe(1801420199);
    expect(endOfDayIndia("  ", now)).toBeNull();
    for (const bad of ["31/02/2027", "2027-13-01", "tomorrow", "14/01/2027", "2028-02-01"]) {
      expect(message(() => endOfDayIndia(bad, now)), bad).toContain("bad_request");
    }
    expect(endOfDayIndia("15/01/2027", now)).toBe(1800037799);
  });

  it("lists what is unpublished", () => {
    const live = pageOf(["a", "b", "c"]);
    expect(unpublished(live, live)).toEqual([]);
    const renamed = { ...live, sections: [{ ...live.sections[0], projects: live.sections[0].projects.map((p) => (p.id === "a" ? { ...p, name: "Fresh" } : p)) }] };
    expect(unpublished(renamed, live)).toEqual(["Renamed Project a to Fresh"]);
    expect(unpublished(addProject(live, project("d")), live)).toEqual(["Added Project d"]);
    expect(unpublished(moveProject(live, "c", -1), live)).toEqual(["Moved Project c", "Moved Project b"]);
    expect(unpublished(removeProject(live, "b"), live)).toEqual(["Removed Project b"]);
  });
});

describe("community page", () => {
  let t: T;
  beforeEach(async () => {
    t = await setup();
  });

  const view = () => t.query(internal.community.adminView, {});
  const edit = (change: Change) => t.mutation(internal.community.edit, { change });
  /** Puts `page` in the draft, as an approved application will. */
  const seedDraft = (page: Page) =>
    t.run(async (ctx) => {
      await ctx.db.insert("communityPages", { key: "draft", revision: 1, ...page, updatedAt: 1 });
    });
  const seedBoth = (page: Page) =>
    t.run(async (ctx) => {
      for (const key of ["draft", "live"] as const) await ctx.db.insert("communityPages", { key, revision: 1, ...page, updatedAt: 1 });
    });
  const shownNames = async () => {
    const page = await t.query(api.community.page, {});
    return [page.top, ...page.sections.flatMap((s) => s.projects)].filter((p) => p !== null).map((p) => p.name);
  };

  it("is an empty page before anything is published", async () => {
    expect(await t.query(api.community.page, {})).toEqual({
      schema: 1,
      revision: 0,
      title: "Community projects",
      showOnMore: false,
      apply: { open: false, title: "Made something?", body: "Add your project on our Discord" },
      top: null,
      sections: [],
    });
  });

  it("shows draft changes only after publishing", async () => {
    await seedDraft(addProject(emptyPage(), project("a")));
    expect((await t.query(api.community.page, {})).sections).toEqual([]);
    const { draftRevision } = await view();
    expect(await t.mutation(internal.community.publish, { revision: draftRevision })).toEqual({ ok: true });
    const page = await t.query(api.community.page, {});
    expect(page.revision).toBe(1);
    expect(page.sections.flatMap((s) => s.projects.map((p) => p.id))).toEqual(["a"]);
    expect(JSON.stringify(page)).not.toContain("makerDiscordId");
  });

  it("refuses to publish an older draft", async () => {
    await seedBoth(pageOf(["a"]));
    const { draftRevision } = await view();
    await edit({ op: "patch", id: "a", patch: { name: "Newer" } });
    expect(await t.mutation(internal.community.publish, { revision: draftRevision })).toEqual({ ok: false, reason: "changed" });
    expect(await shownNames()).toEqual(["Project a"]);
    const now = await view();
    expect(await t.mutation(internal.community.publish, { revision: now.draftRevision })).toEqual({ ok: true });
    expect(await shownNames()).toEqual(["Newer"]);
  });

  it("publishes a draft once: the same page again keeps the live revision", async () => {
    expect(await t.mutation(internal.community.publish, { revision: 0 })).toEqual({ ok: false, reason: "unchanged" });
    await seedDraft(addProject(emptyPage(), project("a")));
    const { draftRevision } = await view();
    expect(await t.mutation(internal.community.publish, { revision: draftRevision })).toEqual({ ok: true });
    const first = await t.query(api.community.page, {});
    expect(await t.mutation(internal.community.publish, { revision: draftRevision })).toEqual({ ok: false, reason: "unchanged" });
    expect(await t.query(api.community.page, {})).toEqual(first);
    expect((await view()).liveRevision).toBe(first.revision);
  });

  it("changes the draft only until published", async () => {
    await seedBoth(pageOf(["a", "b"]));
    await edit({ op: "move", id: "b", by: -1 });
    await edit({ op: "addSection", title: "More" });
    await edit({ op: "words", title: "  Our  projects ", applyTitle: "Built it?", applyBody: "Tell us" });
    const { draft, live } = await view();
    expect(ids(draft)).toEqual([["b", "a"], []]);
    expect(draft.sections[1].id).toMatch(/^[2-9A-HJ-NP-Z]{8}$/);
    expect(draft.title).toBe("Our projects");
    expect(ids(live)).toEqual([["a", "b"]]);
    expect(live.title).toBe("Community projects");
  });

  it("hides, shows, removes and closes applications at once on both copies", async () => {
    await seedBoth(pageOf(["a", "b"]));
    await edit({ op: "patch", id: "a", patch: { name: "Renamed" } });

    await edit({ op: "hide", id: "a", hidden: true });
    expect(await shownNames()).toEqual(["Project b"]);
    await edit({ op: "hide", id: "a", hidden: false });
    expect(await shownNames()).toEqual(["Project a", "Project b"]);
    expect((await view()).draft.sections[0].projects[0].name).toBe("Renamed");

    await expect(edit({ op: "remove", id: "a" })).rejects.toThrow();
    await edit({ op: "hide", id: "a", hidden: true });
    await edit({ op: "remove", id: "a" });
    const { draft, live } = await view();
    expect(ids(draft)).toEqual([["b"]]);
    expect(ids(live)).toEqual([["b"]]);

    await edit({ op: "applyOpen", open: true });
    expect((await t.query(api.community.page, {})).apply.open).toBe(true);
    expect((await view()).draft.apply.open).toBe(true);
  });

  it("leaves the live page alone when hiding a project that is only in the draft", async () => {
    await seedBoth(pageOf(["a"]));
    await t.run(async (ctx) => {
      const draft = (await ctx.db.query("communityPages").collect()).find((r) => r.key === "draft");
      await ctx.db.patch(draft!._id, addProject(pageOf(["a"]), project("n")));
    });
    const before = (await t.query(api.community.page, {})).revision;
    await edit({ op: "hide", id: "n", hidden: true });
    expect((await t.query(api.community.page, {})).revision).toBe(before);
    expect((await view()).draft.sections[0].projects[1].hidden).toBe(true);
  });

  it("opens applications before the first publish", async () => {
    await edit({ op: "applyOpen", open: true });
    const page = await t.query(api.community.page, {});
    expect(page.apply.open).toBe(true);
    expect(page.sections).toEqual([]);
  });

  it("keeps the preview code of the draft and matches it in any letter case until it expires", async () => {
    await seedBoth(pageOf(["a"]));
    const { code } = await t.mutation(internal.community.startPreview, {});
    expect(code).toMatch(/^[2-9A-HJ-NP-Z]{8}$/);
    await edit({ op: "patch", id: "a", patch: { name: "Draft name" } });
    for (const typed of [code, code.toLowerCase()]) {
      const shown = await t.query(api.community.preview, { code: typed });
      expect(shown?.sections[0].projects[0].name).toBe("Draft name");
    }
    expect(JSON.stringify(await t.query(api.community.preview, { code }))).not.toMatch(/100000000000000001|makerDiscordId/);
    expect(await t.query(api.community.preview, { code: "AAAAAAAA" })).toBeNull();
    expect(await t.query(api.community.preview, { code: "" })).toBeNull();
    expect((await t.query(api.community.page, {})).sections[0].projects[0].name).toBe("Project a");

    const next = await t.mutation(internal.community.startPreview, {});
    expect(await t.query(api.community.preview, { code })).toBeNull();
    expect(await t.query(api.community.preview, { code: next.code })).not.toBeNull();
    advance(3599);
    expect(await t.query(api.community.preview, { code: next.code })).not.toBeNull();
    advance(2);
    expect(await t.query(api.community.preview, { code: next.code })).toBeNull();
  });

  it("starts a preview before anything is drafted without touching the draft's revision", async () => {
    const { code } = await t.mutation(internal.community.startPreview, {});
    expect((await t.query(api.community.preview, { code }))?.sections).toEqual([]);
    expect((await view()).draftRevision).toBe(1);
    await edit({ op: "addSection", title: "More" });
    expect((await t.query(api.community.preview, { code }))?.revision).toBe(2);
  });

  it("changes sections one control at a time and keeps the last one", async () => {
    await seedBoth(pageOf(["a"], ["b"]));
    await edit({ op: "renameSection", sectionId: "s1", title: "  First " });
    await edit({ op: "moveSection", sectionId: "s1", by: 1 });
    expect((await view()).draft.sections.map((s) => [s.id, s.title])).toEqual([["s2", "Section 2"], ["s1", "First"]]);
    await edit({ op: "removeSection", sectionId: "s2" });
    expect(ids((await view()).draft)).toEqual([["b", "a"]]);
    await expect(edit({ op: "removeSection", sectionId: "s1" })).rejects.toThrow();
    expect(ids((await view()).live)).toEqual([["a"], ["b"]]);
  });

  it("refuses an unknown project", async () => {
    await seedBoth(pageOf(["a"]));
    await expect(edit({ op: "hide", id: "zzz", hidden: true })).rejects.toThrow();
    await expect(edit({ op: "size", id: "zzz", size: "big" })).rejects.toThrow();
  });
});

describe("icons", () => {
  let t: T;
  let discord: { urls: string[]; answer: (url: URL) => Response };
  beforeEach(async () => {
    t = await setup();
    discord = { urls: [], answer: () => new Response("no", { status: 404 }) };
    vi.stubGlobal("fetch", async (input: string | URL | Request) => {
      const url = new URL(typeof input === "string" || input instanceof URL ? input : input.url);
      discord.urls.push(url.href);
      return discord.answer(url);
    });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  /** Only the header is read, so a header and some padding stand in for a picture. */
  const pngBytes = (width: number, height: number, extra = 40) => {
    const b = new Uint8Array(new ArrayBuffer(33 + extra));
    b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
    const view = new DataView(b.buffer);
    view.setUint32(16, width);
    view.setUint32(20, height);
    return b;
  };
  const CDN = "https://cdn.discordapp.com/attachments/1/2/icon.png?ex=1&hm=2";
  const serve = (bytes: Uint8Array<ArrayBuffer> | string, status = 200) => {
    discord.answer = () => new Response(bytes, { status });
  };
  const save = (extra: { url?: string; size?: number; placeholder?: string | null; attempt?: number } = {}) =>
    t.action(internal.community.saveIcon, { target: { project: "a" }, url: CDN, size: 1000, placeholder: null, attempt: 0, ...extra });
  const seed = (key: "draft" | "live", page: Page) =>
    t.run(async (ctx) => {
      await ctx.db.insert("communityPages", { key, revision: 1, ...page, updatedAt: 1 });
    });
  const draftIcon = async () => (await t.query(internal.community.adminView, {})).draft.sections[0].projects[0].icon;
  const rows = () => t.run((ctx) => ctx.db.query("communityIcons").collect());
  /** One 15-minute sweep and the icon sweep it schedules. Each turn moves the clock 1 ms: a 0 ms
   * advance leaves work scheduled for now waiting. */
  const sweep = async () => {
    vi.useFakeTimers({ now: Date.now(), toFake: ["Date", "setTimeout", "clearTimeout"] });
    await t.mutation(internal.sweeps.quarter, {});
    await t.finishAllScheduledFunctions(() => vi.advanceTimersByTime(1));
  };

  it("stores a good picture, points the draft project at it and serves it", async () => {
    await seed("draft", pageOf(["a"]));
    const png = pngBytes(512, 512);
    serve(png);
    const header = 63 | (32 << 6) | (32 << 12);
    const placeholder = btoa(String.fromCharCode(header & 255, (header >> 8) & 255, header >> 16, 0, 0));
    const result = await save({ placeholder });
    expect(result).toMatchObject({ ok: true });
    const icon = (result as { icon: string }).icon;
    const expected = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", png)), (x) => x.toString(16).padStart(2, "0"))
      .join("")
      .slice(0, 32);
    expect(icon).toBe(expected);
    expect(await draftIcon()).toBe(icon);
    expect((await view()).draft.sections[0].projects[0].tint).toBe("#FFFEFC");

    const res = await t.fetch(`/community/icons/${icon}`);
    expect(res.status).toBe(200);
    expect(res.headers.get("content-type")).toBe("image/png");
    expect(res.headers.get("cache-control")).toBe("public, max-age=31536000, immutable");
    expect(res.headers.get("x-content-type-options")).toBe("nosniff");
    expect(new Uint8Array(await res.arrayBuffer())).toEqual(png);

    const again = await t.fetch(`/community/icons/${icon}`, { headers: { "if-none-match": res.headers.get("etag") ?? "" } });
    expect(again.status).toBe(304);
  });

  const view = () => t.query(internal.community.adminView, {});

  it("answers 404 for bad and unknown names", async () => {
    for (const path of ["nope", "../x", "0123456789abcdef0123456789abcdef", "0123456789ABCDEF0123456789ABCDEF", "%2e%2e%2fx"]) {
      expect((await t.fetch(`/community/icons/${path}`)).status, path).toBe(404);
    }
  });

  it("stores the same picture once", async () => {
    await seed("draft", pageOf(["a"]));
    serve(pngBytes(256, 256));
    await save();
    await save();
    expect(await rows()).toHaveLength(1);
  });

  it("refuses what is not a usable picture, and keeps the page as it was", async () => {
    await seed("draft", pageOf(["a"]));
    serve("this is only text, called icon.png");
    expect(await save()).toEqual({ ok: false, problem: "The logo must be a PNG, JPG or WebP image (SVG, GIF and HEIC aren't supported)." });
    serve(pngBytes(64, 64));
    expect(await save()).toEqual({ ok: false, problem: "The logo is 64×64 px, which is too small (min 128 px per side; 512×512 px works best)." });
    serve(pngBytes(2000, 2000));
    expect(await save()).toEqual({ ok: false, problem: "The logo is 2000×2000 px, which is too large (max 1024 px per side; resize to 512×512 px)." });
    serve(pngBytes(1000, 500));
    expect(await save()).toEqual({ ok: false, problem: "The logo is 1000×500 px, which isn't square. Crop it to 1:1 (e.g. 512×512 px) with the mark centered." });
    serve(pngBytes(512, 512, 600 * 1024));
    expect(await save()).toEqual({ ok: false, problem: "The logo is 513 KB (max 512 KB). Compress it or export as WebP/JPG." });
    // The size Discord reported is enough to refuse it without a download.
    discord.urls.length = 0;
    expect(await save({ size: 600 * 1024 })).toEqual({ ok: false, problem: "The logo is 600 KB (max 512 KB). Compress it or export as WebP/JPG." });
    expect(discord.urls).toEqual([]);
    expect(await rows()).toHaveLength(0);
    expect(await draftIcon()).toBeNull();
  });

  it("never requests a host other than Discord's", async () => {
    await seed("draft", pageOf(["a"]));
    serve(pngBytes(256, 256));
    for (const url of ["https://evil.example/x.png", "http://cdn.discordapp.com/x.png", "https://cdn.discordapp.com.evil.example/x.png", "https://a@evil.example/", "not a link"]) {
      expect(await save({ url }), url).toMatchObject({ ok: false });
    }
    expect(discord.urls).toEqual([]);
    serve(pngBytes(256, 256));
    expect(await save({ url: "https://media.discordapp.net/attachments/1/2/icon.png" })).toMatchObject({ ok: true });
  });

  it("tries a failed download again after 1 and 10 minutes, then gives up", async () => {
    await seed("draft", pageOf(["a"]));
    vi.useFakeTimers({ now: Date.now(), toFake: ["Date", "setTimeout", "clearTimeout"] });
    serve("", 500);
    const scheduled = () => t.run(async (ctx) => (await ctx.db.system.query("_scheduled_functions").collect()).filter((f) => f.state.kind === "pending").map((f) => Math.round((f.scheduledTime - Date.now()) / 1000)));
    expect(await save()).toEqual({ ok: false, problem: null });
    expect(discord.urls).toHaveLength(1);
    expect(await scheduled()).toEqual([60]);

    vi.advanceTimersByTime(60_000);
    await t.finishInProgressScheduledFunctions();
    expect(discord.urls).toHaveLength(2);
    expect(await scheduled()).toEqual([600]);

    vi.advanceTimersByTime(600_000);
    await t.finishInProgressScheduledFunctions();
    expect(discord.urls).toHaveLength(3);
    expect(await scheduled()).toEqual([]);
    expect(await rows()).toHaveLength(0);
  });

  it("sweeps unused icons after a day and keeps the ones the page still uses", async () => {
    const put = (n: number) => t.mutation(internal.community.putIcon, { hash: n.toString(16).padStart(32, "0"), type: "image/png", bytes: pngBytes(256, 256).buffer });
    const [inDraft, inLive, inHidden, unused] = await Promise.all([put(1), put(2), put(3), put(4)]);
    await seed("draft", pageOf(["a"]));
    await seed("live", pageOf(["b", "c"]));
    await t.run(async (ctx) => {
      const [draft, live] = await ctx.db.query("communityPages").collect();
      const mark = (r: Doc<"communityPages">, icons: (string | null)[], hidden: boolean[] = []) =>
        ctx.db.patch(r._id, { sections: r.sections.map((s) => ({ ...s, projects: (s.projects ?? []).map((p, i) => ({ ...p, icon: icons[i] ?? null, hidden: hidden[i] ?? false })) })) });
      await mark(draft, [inDraft]);
      await mark(live, [inLive, inHidden], [false, true]);
    });

    advance(24 * 3600 - 1);
    await sweep();
    expect(await rows()).toHaveLength(4);

    advance(1);
    await sweep();
    expect((await rows()).map((r) => r.hash).sort()).toEqual([inDraft, inLive, inHidden].sort());
    expect(unused).not.toBe(inDraft);
    expect((await t.fetch(`/community/icons/${unused}`)).status).toBe(404);
    expect((await t.fetch(`/community/icons/${inHidden}`)).status).toBe(200);
    // Kept ones are looked at again a week later.
    const next = Math.min(...(await rows()).map((r) => r.checkAt));
    expect(next).toBe(Math.floor(Date.now() / 1000) + 7 * 24 * 3600);
  });

  it("sweeps more due icons than one batch over successive runs", async () => {
    for (let n = 1; n <= 25; n++) await t.mutation(internal.community.putIcon, { hash: n.toString(16).padStart(32, "0"), type: "image/png", bytes: pngBytes(256, 256).buffer });
    advance(24 * 3600);
    await sweep();
    const left = (await rows()).length;
    expect(left).toBeGreaterThan(0);
    expect(left).toBeLessThan(25);
    for (let run = 0; run < 3; run++) await sweep();
    expect(await rows()).toHaveLength(0);
  });

  it("leaves the draft alone when a late icon arrives for a project that is gone", async () => {
    const setIcon = () => t.mutation(internal.community.setIcon, { target: { project: "gone" }, icon: "0".repeat(32), tint: null });
    await setIcon();
    expect(await t.run((ctx) => ctx.db.query("communityPages").collect())).toHaveLength(0);
    await seed("live", pageOf(["a"]));
    await setIcon();
    expect(await t.run((ctx) => ctx.db.query("communityPages").collect())).toHaveLength(1);
    await seed("draft", pageOf(["a"]));
    const before = (await view()).draftRevision;
    await setIcon();
    expect((await view()).draftRevision).toBe(before);
  });
});

describe("applying from Discord", () => {
  const GUILD = "111111111111111111";
  const OWNER = "222222222222222222";
  const ALICE = "333333333333333333";
  const BOB = "444444444444444444";
  const CHANNEL = "555555555555555555";
  const REVIEW = "666666666666666666";
  const DM = "777777777777777777";
  const CDN = "https://cdn.discordapp.com/ephemeral-attachments/1/2/icon.png?ex=1&hm=2";
  const FILE_TYPES = [".png", ".jpg", ".jpeg", ".webp"];

  let t: T;
  let posts: Array<{ method: string; path: string; body: Record<string, any> }>;
  /** Answers for Discord calls that should fail, by `METHOD /path`. */
  let fail: Record<string, number>;
  let send: (payload: object) => Promise<Record<string, any>>;
  let cdnBody: Uint8Array<ArrayBuffer> | string;

  /** Only the header is read, so a header and some padding stand in for a picture. */
  const png = (side: number) => {
    const b = new Uint8Array(new ArrayBuffer(80));
    b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
    new DataView(b.buffer).setUint32(16, side);
    new DataView(b.buffer).setUint32(20, side);
    return b;
  };

  beforeEach(async () => {
    t = await setup();
    const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
    const hex = (b: ArrayBuffer) => Array.from(new Uint8Array(b), (x) => x.toString(16).padStart(2, "0")).join("");
    for (const [k, value] of Object.entries({
      DISCORD_PUBLIC_KEY: hex(await crypto.subtle.exportKey("raw", pair.publicKey)),
      DISCORD_BOT_TOKEN: "bot-test-token",
      DISCORD_ADMIN_USER_ID: OWNER,
      DISCORD_GUILD_ID: GUILD,
      DISCORD_API_URL: "https://discord.test/api/v10",
    })) {
      vi.stubEnv(k, value);
    }
    posts = [];
    fail = {};
    cdnBody = png(256);
    let messageId = 910000000000000001n;
    vi.stubGlobal("fetch", async (input: string | URL | Request, init?: RequestInit) => {
      const url = new URL(typeof input === "string" || input instanceof URL ? input : input.url);
      if (url.hostname === "cdn.discordapp.com") return new Response(cdnBody);
      const method = init?.method ?? "GET";
      const path = url.pathname.replace("/api/v10", "");
      posts.push({ method, path, body: JSON.parse(String(init?.body ?? "{}")) });
      const status = fail[`${method} ${path}`];
      if (status !== undefined) return Response.json({ message: "refused", code: status === 403 ? 50007 : 10008 }, { status });
      if (path === "/users/@me/channels") return Response.json({ id: DM });
      return Response.json({ id: String(messageId++) });
    });
    send = async (payload) => {
      const body = JSON.stringify(payload);
      const time = String(Math.floor(Date.now() / 1000));
      const sig = await crypto.subtle.sign({ name: "Ed25519" }, pair.privateKey, new TextEncoder().encode(time + body));
      const res = await t.fetch("/discord/interactions", {
        method: "POST",
        headers: { "x-signature-ed25519": hex(sig), "x-signature-timestamp": time },
        body,
      });
      expect(res.status).toBe(200);
      return res.json();
    };
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
  });

  const user = (id: string, globalName: string | null = "Alice K") => ({
    guild_id: GUILD,
    channel_id: CHANNEL,
    member: { user: { id, username: id === BOB ? "bob" : "alice", global_name: globalName } },
  });
  const command = (name: string, id = ALICE, options?: unknown[]) => ({ type: 2, ...user(id), data: { name, ...(options ? { options } : {}) } });
  const click = (customId: string, id = ALICE) => ({ type: 3, ...user(id), data: { custom_id: customId, component_type: 2 } });
  const pick = (value: string, id = ALICE) => ({ type: 3, ...user(id), data: { custom_id: "prj:pick", component_type: 3, values: [value] } });
  type Upload = { size?: number; width?: number | null; height?: number | null; url?: string };
  const upload = (icon: Upload | undefined) => {
    if (!icon) return { part: { type: 18, component: { type: 19, custom_id: "icon", values: [] } }, resolved: {} };
    const { size = 4000, width = 256, height = 256, url = CDN } = icon;
    const attachment = { id: "120000000000000001", filename: "icon.png", size, url, proxy_url: url, content_type: "image/png", ...(width === null ? {} : { width }), ...(height === null ? {} : { height }), placeholder: null };
    return { part: { type: 18, component: { type: 19, custom_id: "icon", values: [attachment.id] } }, resolved: { resolved: { attachments: { [attachment.id]: attachment } } } };
  };
  const text = (customId: string, value: string) => ({ type: 18, component: { type: 4, custom_id: customId, value } });
  const FORM = { name: "Block Finder", description: "Finds free blocks.", url: "blockfinder.example", kind: "website" };
  const form = (fields: Partial<typeof FORM> & { icon?: Upload } = {}, customId = "prj:form", id = ALICE, globalName: string | null = "Alice K") => {
    const f = { ...FORM, ...fields };
    const icon = upload(fields.icon);
    return {
      type: 5,
      ...user(id, globalName),
      data: {
        custom_id: customId,
        components: [text("name", f.name), text("description", f.description), text("url", f.url), { type: 18, component: { type: 3, custom_id: "kind", values: [f.kind] } }, icon.part],
        ...icon.resolved,
      },
    };
  };
  const more = (applicationId: string, fields: { maker?: string; sourceUrl?: string; icon?: Upload } = {}, id = ALICE) => {
    const icon = upload(fields.icon);
    return {
      type: 5,
      ...user(id),
      data: { custom_id: `prj:more:${applicationId}`, components: [text("maker", fields.maker ?? ""), text("sourceUrl", fields.sourceUrl ?? ""), icon.part], ...icon.resolved },
    };
  };
  const applications = () => t.run((ctx) => ctx.db.query("communityApplications").collect());
  const applicationLogs = () => t.run((ctx) => ctx.db.query("communityApplicationLogs").collect());
  const projectRows = () => t.run((ctx) => ctx.db.query("communityProjects").collect());
  const openApplications = () => t.mutation(internal.community.edit, { change: { op: "applyOpen", open: true } });
  const decide = (status: "approved" | "declined", reason?: string) =>
    t.run(async (ctx) => {
      for (const a of await ctx.db.query("communityApplications").collect()) {
        if (a.status === "pending") await ctx.db.patch(a._id, { status, decidedAt: Math.floor(Date.now() / 1000), ...(reason ? { reason } : {}) });
      }
    });
  const scheduledIcons = () =>
    t.run(async (ctx) => (await ctx.db.system.query("_scheduled_functions").collect()).filter((f) => f.name.includes("saveIcon") && f.state.kind === "pending"));
  /** Runs what was scheduled for now, keeping the clock. */
  const drain = async () => {
    const at = Date.now();
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    vi.setSystemTime(at);
    await t.finishAllScheduledFunctions(() => vi.advanceTimersByTime(0));
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(at);
  };
  /** Alice's project "a", on both copies. */
  const seedOwn = () =>
    t.run(async (ctx) => {
      const page = { ...emptyPage(), apply: { ...emptyPage().apply, open: true }, sections: [{ id: "s1", title: null, projects: [project("a", { makerDiscordId: ALICE })] }] };
      for (const key of ["draft", "live"] as const) await ctx.db.insert("communityPages", { key, revision: 1, ...page, updatedAt: 1 });
    });

  it("opens the form when applications are open and the student has sent nothing", async () => {
    await openApplications();
    for (const res of [await send(command("project")), await send(click("prj:open"))]) {
      expect(res.type).toBe(9);
      expect(res.data.custom_id).toBe("prj:form");
      const parts = res.data.components as Array<{ type: number; label: string; description?: string; component: Record<string, any> }>;
      expect(parts.map((p) => p.type)).toEqual([18, 18, 18, 18, 18]);
      const [name, description, link, kind, icon] = parts.map((p) => p.component);
      expect(name).toMatchObject({ type: 4, custom_id: "name", style: 1, max_length: 40, required: true });
      expect(description).toMatchObject({ type: 4, custom_id: "description", style: 2, max_length: 300, required: true });
      expect(link).toMatchObject({ type: 4, custom_id: "url", max_length: 300, required: true });
      expect(kind).toMatchObject({ type: 3, custom_id: "kind" });
      expect(kind.options.map((o: { value: string }) => o.value)).toEqual(["app", "website", "tool"]);
      expect(icon).toMatchObject({ type: 19, custom_id: "icon", required: false, min_values: 0, max_values: 1, file_types: FILE_TYPES });
      expect(parts[4].label).toBe("Logo / icon (optional)");
      expect(parts[4].description).toBe("Square PNG/JPG/WebP (best 512×512, 128–1024 px, ≤512 KB). Solid bg, centered with edge padding.");
      expect(parts[4].description!.length).toBeLessThanOrEqual(100);
    }
  });

  it("says applications are closed, but a maker can still change their own project", async () => {
    expect(await send(command("project"))).toMatchObject({ type: 4, data: { content: "We're not taking new projects right now.", flags: 64 } });
    expect(await send(click("prj:open"))).toMatchObject({ data: { content: "We're not taking new projects right now." } });
    const refused = (await send(form())).data.content;
    expect(refused).toMatch(/^We're not taking new projects right now\.\nHere is what you sent, to copy:/);
    expect(refused).toContain("Finds free blocks.");
    expect(await applications()).toEqual([]);

    await seedOwn();
    await t.mutation(internal.community.edit, { change: { op: "applyOpen", open: false } });
    const status = await send(command("project"));
    expect(status.data.content).toContain("We're not taking new projects right now.");
    const options = status.data.components[0].components[0].options.map((o: { value: string }) => o.value);
    expect(options).toEqual(["a"]);
    expect((await send(pick("a"))).data.custom_id).toBe("prj:form:a");
    expect((await send(pick("new"))).data.content).toBe("We're not taking new projects right now.");
    await send(form({ name: "Block Finder", description: "Does something useful.", url: "https://a.example/", kind: "app" }, "prj:form:a"));
    expect((await applications()).map((a) => a.fields)).toEqual([{ name: "Block Finder" }]);
  });

  it("stores a sent form and answers privately, naming the maker shown", async () => {
    await openApplications();
    const res = await send(form({ url: "  blockfinder.example " }));
    const [stored] = await applications();
    expect(stored).toMatchObject({
      discordUserId: ALICE,
      discordUsername: "alice",
      status: "pending",
      fields: { name: "Block Finder", maker: "Alice K", description: "Finds free blocks.", kind: "website", url: "https://blockfinder.example/" },
    });
    expect(stored.projectId).toBeUndefined();
    expect(res.type).toBe(4);
    expect(res.data.flags).toBe(64);
    expect(res.data.allowed_mentions).toEqual({ parse: [] });
    expect(res.data.content.startsWith("Got it! We'll look at Block Finder and message you.")).toBe(true);
    expect(res.data.content).toContain("Alice K");
    expect(res.data.components[0].components[0]).toMatchObject({ type: 2, label: "Add more", custom_id: `prj:more:${stored._id}` });

    const marked = await send(form({ name: "Block*Finder <@&1>", url: "marked.example" }, "prj:form", ALICE, "__Alice__"));
    expect(marked.data.content).toContain("Block\\*Finder");
    expect(marked.data.content).toContain("\\_\\_Alice\\_\\_");
    expect(marked.data.allowed_mentions).toEqual({ parse: [] });

    const plain = await send(form({ name: "Second", url: "second.example" }, "prj:form", BOB, null));
    expect(plain.data.content).toContain("bob");
    expect((await applications()).find((a) => a.discordUserId === BOB)?.fields.maker).toBe("bob");
  });

  it("refuses an http link with the reason in plain words and everything typed, and stores nothing", async () => {
    await openApplications();
    const res = await send(form({ url: "http://blockfinder.example" }));
    expect(res.data.flags).toBe(64);
    const [reason] = res.data.content.split("\n");
    expect(reason).toBe("Use a secure link, like the one in your browser's address bar.");
    expect(res.data.content).toContain("```");
    for (const typed of ["Block Finder", "Finds free blocks.", "http://blockfinder.example"]) expect(res.data.content).toContain(typed);
    expect(await applications()).toEqual([]);
  });

  it("reports a bad icon by its stated size at once and keeps the application without it", async () => {
    await openApplications();
    const res = await send(form({ icon: { size: 600 * 1024 } }));
    expect(res.data.content).toContain("The logo is 600 KB (max 512 KB).");
    const [stored] = await applications();
    expect(stored.iconNote).toBe("The logo is 600 KB (max 512 KB). Compress it or export as WebP/JPG.");
    expect(stored.icon).toBeUndefined();
    expect(await scheduledIcons()).toEqual([]);

    // A renamed text file has no picture size.
    const text = await send(form({ name: "Other", url: "other.example", icon: { width: null, height: null } }));
    expect(text.data.content).toContain("The logo must be a PNG, JPG or WebP image");
  });

  it("copies a good icon onto the application", async () => {
    await openApplications();
    await send(form({ icon: {} }));
    expect(await scheduledIcons()).toHaveLength(1);
    await drain();
    const [stored] = await applications();
    expect(stored.icon).toMatch(/^[0-9a-f]{32}$/);
    // Waiting applications keep their icon through the sweep.
    advance(24 * 3600);
    await t.mutation(internal.sweeps.quarter, {});
    expect((await t.fetch(`/community/icons/${stored.icon}`)).status).toBe(200);
  });

  it("keeps an application whose upload turns out not to be a picture, and says why", async () => {
    await openApplications();
    cdnBody = "only text, renamed icon.png";
    await send(form({ icon: {} }));
    await drain();
    const [stored] = await applications();
    expect(stored.status).toBe("pending");
    expect(stored.icon).toBeUndefined();
    expect(stored.iconNote).toBe("The logo must be a PNG, JPG or WebP image (SVG, GIF and HEIC aren't supported).");
    expect((await send(command("project"))).data.content).toContain("The logo must be a PNG, JPG or WebP image");
  });

  it("adds a maker, source code and icon while waiting, and only for its sender", async () => {
    await openApplications();
    await send(form());
    const [{ _id: id }] = await applications();

    const opened = await send(click(`prj:more:${id}`));
    expect(opened.type).toBe(9);
    expect(opened.data.custom_id).toBe(`prj:more:${id}`);
    expect(opened.data.components.map((p: { type: number; component: { custom_id: string } }) => [p.type, p.component.custom_id])).toEqual([
      [18, "maker"],
      [18, "sourceUrl"],
      [18, "icon"],
    ]);
    expect((await send(click(`prj:more:${id}`, BOB))).type).toBe(4);
    expect((await send(more(id, { maker: "Mallory" }, BOB))).type).toBe(4);

    const res = await send(more(id, { maker: "  Team  Blocks ", sourceUrl: "github.com/alice/blocks", icon: {} }));
    expect(res.data.flags).toBe(64);
    await drain();
    const [stored] = await applications();
    expect(stored.fields).toMatchObject({ maker: "Team Blocks", sourceUrl: "https://github.com/alice/blocks" });
    expect(stored.icon).toMatch(/^[0-9a-f]{32}$/);

    await decide("declined", "Not for students");
    expect((await send(click(`prj:more:${id}`))).data.content).toBe("This one has already been decided.");
    const late = (await send(more(id, { maker: "Late" }))).data.content;
    expect(late).toMatch(/^This one has already been decided\.\n/);
    expect(late).toContain("Name to show: Late");
    expect((await applications())[0].fields.maker).toBe("Team Blocks");
  });

  it("holds two waiting applications per student, 5 an hour per student and 60 an hour in all", async () => {
    await openApplications();
    await send(form({ name: "One", url: "one.example" }));
    await send(form({ name: "Two", url: "two.example" }));
    const third = (await send(form({ name: "Three", url: "three.example" }))).data.content;
    expect(third).toMatch(/^You already have 2 projects waiting\. Please wait until we've looked at them\.\n/);
    expect(third).toContain("Name: Three");
    expect(await applications()).toHaveLength(2);
    // /project says why, offers no new project, and doesn't open the form.
    for (const res of [await send(command("project")), await send(click("prj:open"))]) {
      expect(res.type).toBe(4);
      expect(res.data.content).toContain("You already have 2 projects waiting.");
      expect(res.data.components).toEqual([]);
    }
    expect((await send(pick("new"))).data.content).toBe("You already have 2 projects waiting. Please wait until we've looked at them.");

    await decide("declined");
    for (const name of ["Three", "Four", "Five"]) {
      await send(form({ name, url: `${name.toLowerCase()}.example` }));
      await decide("declined");
    }
    expect(await applications()).toHaveLength(5);
    const sixth = await send(form({ name: "Six", url: "six.example" }));
    expect(sixth.data.content).toMatch(/try again/i);
    expect(sixth.data.content).toContain("Name: Six");
    expect(await applications()).toHaveLength(5);
  });

  it("counts pictures sent with Add more against the student's hourly allowance", async () => {
    await openApplications();
    await send(form());
    const id = String((await applications())[0]._id);
    for (let i = 0; i < 4; i++) expect((await send(more(id, { icon: {} }))).data.content).toMatch(/^Saved\./);
    const refused = (await send(more(id, { maker: "Team Blocks", icon: {} }))).data.content;
    expect(refused).toMatch(/^You've sent a lot of projects recently\. Please try again later\.\n/);
    expect(refused).toContain("Name to show: Team Blocks");
    expect((await applications())[0].fields.maker).toBe("Alice K");
    // Without a picture nothing is spent or refused.
    expect((await send(more(id, { maker: "Team Blocks" }))).data.content).toMatch(/^Saved\./);
    expect((await applications())[0].fields.maker).toBe("Team Blocks");
  });

  it("takes at most 60 applications an hour from everyone", async () => {
    await openApplications();
    for (let i = 0; i < 60; i++) await send(form({ name: `P${i}`, url: `p${i}.example` }, "prj:form", String(300000000000000100n + BigInt(i))));
    expect(await applications()).toHaveLength(60);
    const last = await send(form({ name: "Last", url: "last.example" }, "prj:form", BOB));
    expect(last.data.content).toMatch(/try again/i);
    expect(await applications()).toHaveLength(60);
  }, 60_000);

  it("shows each status and lets a maker change their own project", async () => {
    await seedOwn();
    await send(form({ name: "Waiting one" }));
    const status = await send(command("project"));
    expect(status.data.flags).toBe(64);
    expect(status.data.content).toContain("Project a");
    expect(status.data.content).toContain("Waiting");
    const menu = status.data.components[0].components[0];
    expect(menu.custom_id).toBe("prj:pick");
    expect(menu.options).toEqual([
      { label: "Add another project", value: "new" },
      { label: "Change Project a", value: "a" },
    ]);
    await decide("declined", "Too close to an existing one");
    expect((await send(command("project"))).data.content).toContain("Not accepted: Too close to an existing one");

    const opened = await send(pick("a"));
    expect(opened.data.custom_id).toBe("prj:form:a");
    const values = opened.data.components.map((p: { component: { value?: string } }) => p.component.value);
    expect(values.slice(0, 3)).toEqual(["Project a", "Does something useful.", "https://a.example/"]);
    expect(opened.data.components[3].component.options.find((o: { default?: boolean }) => o.default).value).toBe("app");
    expect(opened.data.components[4].component.required).toBe(false);

    const same = { name: "Project a", description: "Does something useful.", url: "a.example", kind: "app" };
    expect((await send(form(same, "prj:form:a"))).data.content).toMatch(/^Nothing changed\.\nHere is what you sent, to copy:/);
    await send(form({ ...same, name: "Block Finder" }, "prj:form:a"));
    const changes = () => applications().then((all) => all.filter((a) => a.projectId === "a"));
    expect((await changes()).map((a) => a.fields)).toEqual([{ name: "Block Finder" }]);
    await send(form({ ...same, description: "Finds blocks." }, "prj:form:a"));
    expect((await changes()).map((a) => [a.status, a.fields])).toEqual([["pending", { description: "Finds blocks." }]]);
    expect((await t.query(api.community.page, {})).sections[0].projects[0].name).toBe("Project a");

    // Someone else's project.
    expect((await send(pick("a", BOB))).type).toBe(4);
    expect((await send(form({ ...same, name: "Hijack" }, "prj:form:a", BOB))).type).toBe(4);
    expect(await changes()).toHaveLength(1);
  });

  it("posts the add button for the owner only", async () => {
    const refused = await send(command("community", ALICE, [{ type: 1, name: "post", options: [] }]));
    expect(refused.data.flags).toBe(64);
    expect(posts).toEqual([]);
    const done = await send(command("community", OWNER, [{ type: 1, name: "post", options: [{ type: 7, name: "channel", value: CHANNEL }] }]));
    expect(done.data.flags).toBe(64);
    expect(posts).toHaveLength(1);
    expect(posts[0].path).toBe(`/channels/${CHANNEL}/messages`);
    expect(posts[0].body).toMatchObject({
      embeds: [
        {
          title: "Add your project",
          description: "Made an app, website or tool for VIT-AP students? Send it in and it could show up in Vitap Mate.",
          fields: [{ name: "Logo guidelines (optional)" }],
        },
      ],
      components: [{ type: 1, components: [{ type: 2, label: "Add your project", custom_id: "prj:open" }] }],
      allowed_mentions: { parse: [] },
    });
    expect(posts[0].body.embeds[0].fields[0].value).toContain("512×512 px");
    expect(posts[0].body.embeds[0].fields[0].value).toContain("Solid background");
  });
  describe("reviewing", () => {
    const ADMIN_ONLY = "Only the bot owner can manage Community projects.";
    const panel = () => t.mutation(internal.community.setCommunityChannel, { guildId: GUILD, channelId: REVIEW });
    const cardPosts = () => posts.filter((p) => p.method === "POST" && p.path === `/channels/${REVIEW}/messages`);
    const cardEdits = () => posts.filter((p) => p.method === "PATCH" && p.path.startsWith(`/channels/${REVIEW}/messages/`));
    /** The card as Discord last saw it. */
    const lastCard = () => [...cardPosts(), ...cardEdits()].map((p) => p.body).at(-1) ?? null;
    const dms = () => posts.filter((p) => p.path === `/channels/${DM}/messages`).map((p) => p.body.content as string);
    const approve = (id: string, who = OWNER) => send(click(`cp:ok:${id}`, who));
    const submit = (customId: string, values: Record<string, string>, who = OWNER) => ({
      type: 5,
      ...user(who),
      message: { id: "910000000000000001" },
      data: { custom_id: customId, components: Object.entries(values).map(([k, value]) => text(k, value)) },
    });
    const decline = (id: string, reason = "", who = OWNER) => send(submit(`cp:no:${id}`, { reason }, who));
    const draft = async () => (await t.query(internal.community.adminView, {})).draft;
    const buttons = (res: Record<string, any>) => (res.data.components ?? []).flatMap((row: { components: Array<{ custom_id: string }> }) => row.components.map((c) => c.custom_id));
    /** One new application from Alice, sent and carded. */
    const applied = async (fields: Partial<typeof FORM> & { icon?: Upload } = {}, who = ALICE) => {
      await send(form(fields, "prj:form", who));
      await settle();
      return String((await applications()).find((a) => a.discordUserId === who && a.status === "pending")!._id);
    };

    /** Scheduled work runs only here, so nothing fires between two steps of a test. Each turn
     * moves the clock 1 ms: a 0 ms advance leaves work scheduled for now waiting. */
    const settle = () => t.finishAllScheduledFunctions(() => vi.advanceTimersByTime(1));

    beforeEach(async () => {
      vi.useFakeTimers({ now: Date.now(), toFake: ["Date", "setTimeout", "clearTimeout"] });
      await panel();
    });

    it("posts one card for a new application in the panel's channel", async () => {
      await openApplications();
      await send(form({ name: "Block_Finder", icon: {} }));
      await settle();
      const [{ _id: id, icon }] = await applications();
      await send(more(String(id), { maker: "Team Blocks", sourceUrl: "github.com/alice/blocks" }));
      await settle();
      expect(cardPosts()).toHaveLength(1);
      const card = lastCard()!;
      expect(card.allowed_mentions).toEqual({ parse: [] });
      const embed = card.embeds[0];
      expect(embed.thumbnail).toEqual({ url: `https://vmate.test/community/icons/${icon}` });
      const shown = JSON.stringify(embed);
      for (const part of ["Block\\\\_Finder", "Website", "Finds free blocks.", "https://blockfinder.example/", "Host", "https://github.com/alice/blocks", "Team Blocks", `<@${ALICE}>`, "alice", "Waiting"]) {
        expect(shown, part).toContain(part);
      }
      expect(buttons({ data: card })).toEqual([`cp:ok:${id}`, `cp:no:${id}`]);
      expect((await applications())[0]).toMatchObject({ channelId: REVIEW, messageId: "910000000000000001" });
    });

    it("keeps an application and logs it when no channel is set", async () => {
      await openApplications();
      await t.run(async (ctx) => {
        for (const row of await ctx.db.query("discordConfig").collect()) await ctx.db.delete(row._id);
      });
      const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
      await send(form());
      await settle();
      const [stored] = await applications();
      expect(stored.status).toBe("pending");
      expect(posts.filter((p) => p.path.startsWith("/channels/"))).toEqual([]);
      const lines = warn.mock.calls.map((c) => String(c[0]));
      expect(lines.some((l) => l.includes(String(stored._id)))).toBe(true);
      expect(lines.join("\n")).not.toContain("Block Finder");
      warn.mockRestore();
    });

    it("adds an approved project to the end of the draft only, and tells the student", async () => {
      await t.run(async (ctx) => {
        const page = { ...emptyPage(), apply: { ...emptyPage().apply, open: true }, sections: [{ id: "s1", title: null, projects: [project("x")] }, { id: "s2", title: "Tools", projects: [project("y")] }] };
        for (const key of ["draft", "live"] as const) await ctx.db.insert("communityPages", { key, revision: 1, ...page, updatedAt: 1 });
      });
      const id = await applied({ icon: {} });
      const icon = (await applications())[0].icon;
      const before = await t.query(api.community.page, {});

      const res = await approve(id);
      expect(res.type).toBe(7);
      expect(JSON.stringify(res.data.embeds)).toContain("Accepted");
      expect(buttons(res)).not.toContain(`cp:ok:${id}`);
      const added = (await draft()).sections[1].projects;
      expect(added.map((p) => p.name)).toEqual(["Project y", "Block Finder"]);
      expect(added[1]).toMatchObject({ size: "card", color: "theme", icon, maker: "Alice K", url: "https://blockfinder.example/", sourceUrl: null, hidden: false, until: null, makerDiscordId: ALICE });
      expect(await t.query(api.community.page, {})).toEqual(before);

      await settle();
      expect(dms()).toEqual(["Good news! Block Finder was accepted and will show in the app soon."]);
      expect((await applications())[0]).toMatchObject({ status: "approved", notified: true });

      await t.mutation(internal.community.publish, { revision: (await t.query(internal.community.adminView, {})).draftRevision });
      expect((await t.query(api.community.page, {})).sections[1].projects.map((p) => p.name)).toEqual(["Project y", "Block Finder"]);
    });

    it("grants the configured community maker role on approval and skips on decline", async () => {
      const MAKER_ROLE = "990000000000000001";
      await t.mutation(internal.admin.setDiscordConfigMut, { guildId: GUILD, communityChannelId: REVIEW, communityRoleId: MAKER_ROLE });
      await openApplications();

      const approvedId = await applied({ name: "Approved App", url: "approved-app.example" }, ALICE);
      await approve(approvedId);
      await settle();
      expect(posts.some((p) => p.method === "PUT" && p.path === `/guilds/${GUILD}/members/${ALICE}/roles/${MAKER_ROLE}`)).toBe(true);

      const declinedId = await applied({ name: "Declined App", url: "declined-app.example" }, BOB);
      await decline(declinedId, "Not ready yet");
      await settle();
      expect(posts.some((p) => p.method === "PUT" && p.path === `/guilds/${GUILD}/members/${BOB}/roles/${MAKER_ROLE}`)).toBe(false);
    });

    it("falls back to DISCORD_COMMUNITY_ROLE_ID when no saved role is set, and backfills unique non-hidden makers", async () => {
      const ENV_ROLE = "990000000000000002";
      const CAROL = "555555555555555555";
      const DAVE = "666666666666666666";
      const EVE = "777777777777777777";
      vi.stubEnv("DISCORD_COMMUNITY_ROLE_ID", ENV_ROLE);

      await t.run(async (ctx) => {
        const livePage = {
          ...emptyPage(),
          apply: { ...emptyPage().apply, open: true },
          sections: [
            {
              id: "s1",
              title: null,
              projects: [
                { ...project("live1"), makerDiscordId: ALICE },
                { ...project("live2"), makerDiscordId: ALICE }, // duplicate maker
                { ...project("hidden1"), makerDiscordId: DAVE, hidden: true },
                { ...project("admin1"), makerDiscordId: "admin" }, // non-snowflake
              ],
            },
          ],
        };
        const draftPage = {
          ...livePage,
          sections: [{ id: "s1", title: null, projects: [...livePage.sections[0].projects, { ...project("draft1"), makerDiscordId: BOB }] }],
        };
        await ctx.db.insert("communityPages", { key: "live", revision: 1, ...livePage, updatedAt: 1 });
        await ctx.db.insert("communityPages", { key: "draft", revision: 2, ...draftPage, updatedAt: 2 });
        await ctx.db.insert("communityApplications", {
          discordUserId: CAROL,
          discordUsername: "carol",
          addedProjectId: "old1",
          fields: { name: "Carol App" },
          status: "approved",
          decidedAt: 10,
          createdAt: 5,
          updatedAt: 10,
        });
        await ctx.db.insert("communityApplications", {
          discordUserId: DAVE,
          discordUsername: "dave",
          addedProjectId: "hidden1",
          fields: { name: "Hidden App" },
          status: "approved",
          decidedAt: 10,
          createdAt: 5,
          updatedAt: 10,
        });
        await ctx.db.insert("communityApplications", {
          discordUserId: EVE,
          discordUsername: "eve",
          fields: { name: "Pending App" },
          status: "pending",
          createdAt: 5,
          updatedAt: 5,
        });
      });

      // Bob left the guild (404): reported in failed without stopping others.
      fail[`PUT /guilds/${GUILD}/members/${BOB}/roles/${ENV_ROLE}`] = 404;

      const res = await t.action(internal.community.backfillMakerRoles, {});
      expect(res).toEqual({
        ok: true,
        guildId: GUILD,
        roleId: ENV_ROLE,
        total: 3,
        assigned: 2,
        failed: [{ discordUserId: BOB, error: "Discord role PUT returned 404" }],
      });
      const rolePuts = posts.filter((p) => p.method === "PUT" && p.path.includes(`/roles/${ENV_ROLE}`)).map((p) => p.path);
      expect(rolePuts).toEqual([
        `/guilds/${GUILD}/members/${ALICE}/roles/${ENV_ROLE}`,
        `/guilds/${GUILD}/members/${BOB}/roles/${ENV_ROLE}`,
        `/guilds/${GUILD}/members/${CAROL}/roles/${ENV_ROLE}`,
      ]);
    });

    it("writes only the changed parts of an approved change, keeping the owner's edits", async () => {
      await seedOwn();
      const same = { name: "Project a", description: "Does something useful.", url: "a.example", kind: "app" };
      await send(form({ ...same, name: "Block Finder" }, "prj:form:a"));
      await settle();
      const [{ _id: id }] = await applications();
      expect(JSON.stringify(lastCard())).toContain("Project a");
      await t.mutation(internal.community.edit, { change: { op: "patch", id: "a", patch: { description: "Owner's words." } } });

      expect((await approve(String(id))).type).toBe(7);
      expect((await draft()).sections[0].projects[0]).toMatchObject({ name: "Block Finder", description: "Owner's words.", url: "https://a.example/" });
      expect((await t.query(api.community.page, {})).sections[0].projects[0].name).toBe("Project a");
      await settle();
      expect(dms()).toEqual(["Your changes to Block Finder were accepted and will show in the app soon."]);
    });

    it("declines with and without a reason", async () => {
      await openApplications();
      const id = await applied();
      const opened = await send(click(`cp:no:${id}`, OWNER));
      expect(opened.type).toBe(9);
      expect(opened.data.custom_id).toBe(`cp:no:${id}`);
      expect(opened.data.components[0].component).toMatchObject({ type: 4, custom_id: "reason", style: 2, max_length: 300, required: false });

      const res = await decline(id, "Please add a source code link.");
      expect(res.type).toBe(7);
      expect(JSON.stringify(res.data.embeds)).toContain("Please add a source code link.");
      expect(buttons(res)).toEqual([]);
      const other = await applied({ name: "Second" }, BOB);
      await decline(other);
      await settle();
      expect(dms()).toEqual([
        "Block Finder wasn't accepted this time. Reason: Please add a source code link. You can change it and send it again with /project.",
        "Second wasn't accepted this time. You can change it and send it again with /project.",
      ]);
      expect(await applications()).toEqual([]);
      expect((await applicationLogs()).map((a) => [a.status, a.reason])).toEqual([
        ["declined", "Please add a source code link."],
        ["declined", undefined],
      ]);
      expect((await draft()).sections).toEqual([]);
    });

    it("decides once when Approve is clicked twice, or Approve then Decline", async () => {
      await openApplications();
      const id = await applied();
      await approve(id);
      const again = await approve(id);
      expect(again.type).toBe(7);
      expect(JSON.stringify(again.data.embeds)).toContain("Accepted");
      // The decided card offers one-tap Publish.
      const added = (await applications())[0].addedProjectId!;
      expect((await draft()).sections[0].projects[0].id).toBe(added);
      const { draftRevision } = await t.query(internal.community.adminView, {});
      expect(buttons(again)).toEqual([`cp:pub:${id}:${draftRevision}`]);
      const declineClick = await send(click(`cp:no:${id}`, OWNER));
      expect(declineClick.type).toBe(7);
      expect((await decline(id, "Late")).type).toBe(7);
      await settle();
      expect((await draft()).sections.flatMap((s) => s.projects)).toHaveLength(1);
      expect(dms()).toHaveLength(1);
      expect((await applications())[0]).toMatchObject({ status: "approved" });
      expect((await applications())[0].reason).toBeUndefined();
    });

    it("redraws a decided card on its Publish, so a stale one publishes on the second press and then turns off", async () => {
      await openApplications();
      const id = await applied();
      await approve(id);
      await settle();
      type Button = { custom_id: string; disabled?: boolean };
      const cardPublish = () => (lastCard()!.components as Array<{ components: Button[] }>).flatMap((r) => r.components).find((c) => c.custom_id.startsWith("cp:pub:"))!;
      const revision = async () => (await t.query(internal.community.adminView, {})).draftRevision;
      const liveRevision = async () => (await t.query(api.community.page, {})).revision;
      const stale = cardPublish().custom_id;
      expect(stale).toBe(`cp:pub:${id}:${await revision()}`);

      // An unrelated edit makes the card's revision old.
      await t.mutation(internal.community.edit, { change: { op: "showOnMore", on: true } });
      const live = await liveRevision();
      expect(await send(click(stale, OWNER))).toMatchObject({ type: 4, data: { flags: 64, content: "The draft changed. Review and publish it in the Admin Dashboard." } });
      expect(await liveRevision()).toBe(live);
      await settle();
      expect(cardPublish()).toMatchObject({ custom_id: `cp:pub:${id}:${await revision()}`, disabled: false });

      expect(await send(click(cardPublish().custom_id, OWNER))).toMatchObject({ data: { flags: 64, content: "Published. The app shows the new page now." } });
      expect(await liveRevision()).toBe(live + 1);
      await settle();
      expect(cardPublish().disabled).toBe(true);
      expect(await send(click(cardPublish().custom_id, OWNER))).toMatchObject({ data: { flags: 64, content: "Nothing to publish: the app already shows this page." } });
      expect(await liveRevision()).toBe(live + 1);
    });

    it("refuses Approve on a full page and on a change to a removed project", async () => {
      await t.run(async (ctx) => {
        const page = { ...emptyPage(), apply: { ...emptyPage().apply, open: true }, sections: [{ id: "s1", title: null, projects: Array.from({ length: 60 }, (_, i) => project(`p${i}`)) }] };
        for (const key of ["draft", "live"] as const) await ctx.db.insert("communityPages", { key, revision: 1, ...page, updatedAt: 1 });
      });
      const id = await applied();
      const full = await approve(id);
      expect(full.type).toBe(4);
      expect(full.data.content).toContain("full");
      expect((await applications())[0].status).toBe("pending");
      expect((await draft()).sections[0].projects).toHaveLength(60);
      expect(dms()).toEqual([]);
    });

    it("leaves only Decline when the changed project was removed", async () => {
      await seedOwn();
      await send(form({ name: "Block Finder", description: "Does something useful.", url: "a.example", kind: "app" }, "prj:form:a"));
      await settle();
      const id = String((await applications())[0]._id);
      await t.mutation(internal.community.edit, { change: { op: "hide", id: "a", hidden: true } });
      await t.mutation(internal.community.edit, { change: { op: "remove", id: "a" } });
      const res = await approve(id);
      expect(res.type).toBe(7);
      expect(buttons(res)).toEqual([`cp:no:${id}`]);
      expect(JSON.stringify(res.data.embeds)).toContain("no longer on the page");
      expect((await applications())[0].status).toBe("pending");
      await decline(id);
      expect(await applications()).toEqual([]);
      expect((await applicationLogs())[0].status).toBe("declined");
    });

    it("notes on the card when the student can't be messaged, and /project still says why", async () => {
      await openApplications();
      const id = await applied();
      fail[`POST /channels/${DM}/messages`] = 403;
      await decline(id, "Not for students");
      await settle();
      expect(await applications()).toEqual([]);
      expect((await applicationLogs())[0]).toMatchObject({ status: "declined", notified: false });
      expect(JSON.stringify(lastCard())).toContain("Couldn't message them");
      expect(posts.filter((p) => p.method === "POST" && p.path.startsWith("/channels/") && p.path !== `/channels/${REVIEW}/messages` && p.path !== `/channels/${DM}/messages`)).toEqual([]);
      expect((await send(command("project"))).data.content).toContain("Not accepted: Not for students");
    });

    it("posts the card again when it was deleted", async () => {
      await openApplications();
      await applied();
      const [{ messageId }] = await applications();
      fail[`PATCH /channels/${REVIEW}/messages/${messageId}`] = 404;
      await t.action(internal.community.syncCard, { id: (await applications())[0]._id });
      expect(cardPosts()).toHaveLength(2);
      const after = (await applications())[0].messageId;
      expect(after).not.toBe(messageId);
      expect(after).toBe("910000000000000002");
    });

    it("refuses everyone but the owner, and changes nothing", async () => {
      await openApplications();
      const id = await applied();
      const before = await applications();
      const sent = posts.length;
      for (const payload of [
        click(`cp:ok:${id}`, ALICE),
        click(`cp:no:${id}`, ALICE),
        submit(`cp:no:${id}`, { reason: "x" }, ALICE),
        click(`cp:pub:${id}:1`, ALICE),
        click("cp:nope", ALICE),
      ]) {
        expect(await send(payload)).toMatchObject({ type: 4, data: { flags: 64, content: ADMIN_ONLY } });
      }
      await settle();
      expect(await applications()).toEqual(before);
      expect(posts.length).toBe(sent);
      expect((await send(click("cp:nope", OWNER))).data.content).toBe("Manage Community projects in the Admin Dashboard.");
    });

    it("deletes decided application logs 30 days after the decision and never waiting ones", async () => {
      await openApplications();
      const old = await applied({ name: "Old", url: "old.example" }, BOB);
      advance(40 * 24 * 3600);
      await t.mutation(internal.sweeps.quarter, {});
      expect(await applications()).toHaveLength(1);
      await decline(old);
      await send(form());
      const waiting = (await applications()).find((a) => a.status === "pending")!;
      expect(await applications()).toHaveLength(1);
      expect(await applicationLogs()).toHaveLength(1);
      advance(30 * 24 * 3600 - 1);
      await t.mutation(internal.sweeps.quarter, {});
      expect(await applications()).toHaveLength(1);
      expect(await applicationLogs()).toHaveLength(1);
      advance(1);
      await t.mutation(internal.sweeps.quarter, {});
      expect((await applications()).map((a) => a._id)).toEqual([waiting._id]);
      expect(await applicationLogs()).toEqual([]);
      advance(400 * 24 * 3600);
      await t.mutation(internal.sweeps.quarter, {});
      expect((await applications()).map((a) => a._id)).toEqual([waiting._id]);
    });

    it("preserves the pre-edit Was value on the Discord card after approving an edit and moves approved rows to logs on publish", async () => {
      await seedOwn();
      const same = { name: "Project a", description: "Does something useful.", url: "a.example", kind: "app" };
      await send(form({ ...same, url: "a.example/v1" }, "prj:form:a"));
      await settle();
      const [pending] = await applications();
      expect(pending.projectName).toBe("Project a");
      expect(pending.was?.url).toBe("https://a.example/");

      const approvedCard = await approve(String(pending._id));
      await settle();
      const fields = (approvedCard.data.embeds[0].fields as Array<{ name: string; value: string }>);
      const linkField = fields.find((f) => f.name === "Link")!;
      expect(linkField.value).toContain("https://a.example/v1");
      expect(linkField.value).toContain("Was: https://a.example/");
      // Before publish, live project row keeps top-level live url and stages v1 under `draft`.
      const [rowBefore] = await projectRows();
      expect(rowBefore).toMatchObject({ projectId: "a", url: "https://a.example/", published: true, draft: { url: "https://a.example/v1" } });

      // Publishing flattens `communityProjects` and moves the approved application into `communityApplicationLogs`.
      const { draftRevision } = await t.query(internal.community.adminView, {});
      expect(await t.mutation(internal.community.publish, { revision: draftRevision, card: String(pending._id) })).toEqual({ ok: true });
      await settle();
      expect(await applications()).toEqual([]);
      expect(await applicationLogs()).toHaveLength(1);
      expect((await applicationLogs())[0]).toMatchObject({
        applicationId: String(pending._id),
        action: "edit",
        projectId: "a",
        projectName: "Project a",
        status: "approved",
        was: { url: "https://a.example/" },
      });
      const [rowAfter] = await projectRows();
      expect(rowAfter).toMatchObject({ projectId: "a", url: "https://a.example/v1", published: true });
      expect(rowAfter.draft).toBeUndefined();

      // Hand-editing top-level fields on `communityProjects` immediately reflects on `community:page`.
      await t.run(async (ctx) => {
        await ctx.db.patch(rowAfter._id, { url: "https://a.example/" });
      });
      expect((await t.query(api.community.page, {})).sections[0].projects[0].url).toBe("https://a.example/");
    });

    it("blocks duplicate new-project submissions while allowing distinct projects on shared hosts", async () => {
      await seedOwn();
      // Same student + same name as live project -> refused with guidance to edit.
      const dupName = await send(form({ name: "project   a", url: "different-app.vercel.app" }));
      expect(dupName.data.content).toContain("Pick Change Project a in /project");

      // Same student + same single-project origin (like Rohith's /v1 vs /) -> refused.
      const dupOrigin = await send(form({ name: "Renamed", url: "a.example/v2" }));
      expect(dupOrigin.data.content).toContain("Pick Change Project a in /project");

      // Different student + exact same URL (ignoring trailing slash & utm) -> refused.
      const otherDupUrl = await send(form({ name: "Copycat", url: "a.example/?utm_source=test" }, "prj:form", BOB));
      expect(otherDupUrl.data.content).toContain("already listed or waiting");

      // Same student CAN submit two distinct projects on a multi-project host like github.io.
      const gh1 = await send(form({ name: "App One", url: "alice.github.io/one" }));
      expect(gh1.data.content).toMatch(/^Got it!/);
      const gh2 = await send(form({ name: "App Two", url: "alice.github.io/two" }));
      expect(gh2.data.content).toMatch(/^Got it!/);
      expect(await applications()).toHaveLength(2);
    });

    it("migrates legacy embedded communityPages and decided communityApplications idempotently", async () => {
      await t.run(async (ctx) => {
        const livePage = {
          ...emptyPage(),
          apply: { ...emptyPage().apply, open: true },
          sections: [{ id: "main", title: null, projects: [project("P1", { makerDiscordId: ALICE, url: "https://p1.example/" })] }],
        };
        const draftPage = {
          ...livePage,
          sections: [
            {
              id: "main",
              title: null,
              projects: [
                project("P1", { makerDiscordId: ALICE, url: "https://p1.example/v2" }),
                project("P2", { makerDiscordId: BOB, url: "https://p2.example/" }),
              ],
            },
          ],
        };
        await ctx.db.insert("communityPages", { key: "live", revision: 1, ...livePage, updatedAt: 1 });
        await ctx.db.insert("communityPages", { key: "draft", revision: 2, ...draftPage, updatedAt: 2 });
        // Historical approved edit (already superseded/done on P1? Wait: P1 has draft diff, so stays unpublished;
        // add a declined row and an approved row for an old removed test project that must archive).
        await ctx.db.insert("communityApplications", {
          discordUserId: ALICE,
          discordUsername: "alice",
          addedProjectId: "OLDTEST1",
          fields: { name: "Old Test", url: "https://old.example/" },
          status: "approved",
          decidedAt: 100,
          createdAt: 90,
          updatedAt: 100,
        });
        await ctx.db.insert("communityApplications", {
          discordUserId: BOB,
          discordUsername: "bob",
          fields: { name: "Declined App", url: "https://dec.example/" },
          status: "declined",
          reason: "Duplicate",
          decidedAt: 110,
          createdAt: 105,
          updatedAt: 110,
        });
        await ctx.db.insert("communityApplications", {
          discordUserId: ALICE,
          discordUsername: "alice",
          projectId: "P1",
          fields: {},
          status: "pending",
          createdAt: 120,
          updatedAt: 120,
        });
      });

      const first = await t.mutation(internal.community.migrateCommunityTables, {});
      expect(first).toEqual({
        projectsMigrated: 2,
        pagesStripped: 2,
        logsArchived: 2,
        pendingUpdated: 1,
        pendingKept: 1,
      });

      // communityPages no longer embeds projects; communityProjects holds flat rows.
      const pages = await t.run((ctx) => ctx.db.query("communityPages").collect());
      for (const p of pages) expect(p.sections[0].projects).toBeUndefined();
      const rows = await projectRows();
      expect(rows.find((r) => r.projectId === "P1")).toMatchObject({ published: true, url: "https://p1.example/", draft: { url: "https://p1.example/v2" } });
      expect(rows.find((r) => r.projectId === "P2")).toMatchObject({ published: false, url: "https://p2.example/" });

      // Pending row got projectName & was backfilled; decided rows moved to communityApplicationLogs.
      const remaining = await applications();
      expect(remaining).toHaveLength(1);
      expect(remaining[0]).toMatchObject({ projectId: "P1", projectName: "Project P1", status: "pending" });
      expect(remaining[0].was?.url).toBe("https://p1.example/v2");
      expect(await applicationLogs()).toHaveLength(2);

      // Live query still serves P1 cleanly.
      expect((await t.query(api.community.page, {})).sections[0].projects.map((p) => [p.id, p.url])).toEqual([["P1", "https://p1.example/"]]);

      // Second run is a complete no-op.
      const second = await t.mutation(internal.community.migrateCommunityTables, {});
      expect(second).toEqual({
        projectsMigrated: 0,
        pagesStripped: 0,
        logsArchived: 0,
        pendingUpdated: 0,
        pendingKept: 1,
      });
    });
  });

  describe("minimal /community commands and review card ids", () => {
    it("sets the review channel with /community channel and posts the Apply button with /community post", async () => {
      const chReply = await send(command("community", OWNER, [{ type: 1, name: "channel", options: [{ type: 7, name: "channel", value: REVIEW }] }]));
      expect(chReply).toMatchObject({ type: 4, data: { flags: 64 } });
      expect(chReply.data.content).toContain(`<#${REVIEW}>`);
      const cfg = await t.run((ctx) => ctx.db.query("discordConfig").collect());
      expect(cfg).toHaveLength(1);
      expect(cfg[0].communityChannelId).toBe(REVIEW);

      const postReply = await send(command("community", OWNER, [{ type: 1, name: "post", options: [{ type: 7, name: "channel", value: CHANNEL }] }]));
      expect(postReply).toMatchObject({ type: 4, data: { flags: 64 } });
      expect(posts.some((p) => p.method === "POST" && p.path === `/channels/${CHANNEL}/messages`)).toBe(true);

      // Non-owners are refused on /community.
      const denied = await send(command("community", ALICE, [{ type: 1, name: "post" }]));
      expect(denied).toMatchObject({ type: 4, data: { flags: 64, content: "Only the bot owner can manage Community projects." } });
    });

    it("roundtrips review card cp:* custom ids and refuses unknown ones", () => {
      const cases: CpId[] = [
        { kind: "ok", id: "abc123" },
        { kind: "no", id: "abc123" },
        { kind: "cardPublish", id: "abc123", revision: 4 },
      ];
      for (const id of cases) expect(parseCpId(cpId(id))).toEqual(id);
      for (const bad of ["", "cp:pick", "cp:edit:abc", "cp:p:abc:open", "cp:pub:abc:-1", "other:ok:abc"]) {
        expect(parseCpId(bad), bad).toBeNull();
      }
    });
  });

  describe("upvotes", () => {
    let t: T;
    beforeEach(async () => {
      t = await setup();
    });

    async function seedPublished(id: string) {
      await t.run(async (ctx) => {
        const page: Page = {
          ...emptyPage(),
          sections: [{ id: "sec1", title: null, projects: [project(id)] }],
        };
        const at = 1_800_000_000;
        await ctx.db.insert("communityPages", { key: "draft", revision: 1, ...page, updatedAt: at });
        await ctx.db.insert("communityPages", { key: "live", revision: 1, ...page, updatedAt: at });
      });
    }

    it("toggles per verified account, deduplicates across phones, and updates public page and Discord panel", async () => {
      await seedPublished("proj0001");
      const p1 = await prove(t, await phone(1), "24BCE0001");
      const p1SecondPhone = await prove(t, await phone(2), "24BCE0001");
      const p2 = await prove(t, await phone(3), "24BCE0002");

      // Public page starts at 0 upvotes; student's list is empty.
      expect((await t.query(api.community.page, {})).sections[0].projects[0].upvotes).toBe(0);
      expect(await p1.as.query(api.community.myUpvotes, {})).toEqual([]);

      // Student 1 upvotes from phone 1; phone 2 sees it and toggling from phone 2 removes it.
      expect(await p1.as.mutation(api.community.toggleUpvote, { flow: "f1", projectId: "proj0001" })).toEqual({ upvoted: true, upvotes: 1 });
      expect(await p1SecondPhone.as.query(api.community.myUpvotes, {})).toEqual(["proj0001"]);
      expect((await t.query(api.community.page, {})).sections[0].projects[0].upvotes).toBe(1);

      // Student 2 also upvotes -> count is 2.
      expect(await p2.as.mutation(api.community.toggleUpvote, { flow: "f2", projectId: "proj0001" })).toEqual({ upvoted: true, upvotes: 2 });
      expect((await t.query(api.community.page, {})).sections[0].projects[0].upvotes).toBe(2);

      // Student 1 toggles off from phone 2 -> count drops to 1.
      expect(await p1SecondPhone.as.mutation(api.community.toggleUpvote, { flow: "f3", projectId: "proj0001" })).toEqual({ upvoted: false, upvotes: 1 });
      expect(await p1.as.query(api.community.myUpvotes, {})).toEqual([]);
      expect((await t.query(api.community.page, {})).sections[0].projects[0].upvotes).toBe(1);
    });

    it("rejects unauthenticated callers, demo accounts, and non-live projects while still allowing undo on hidden", async () => {
      await seedPublished("proj0001");
      const student = await prove(t, await phone(1), "24BCE0010");
      expect(await codeOf(t.mutation(api.community.toggleUpvote, { flow: "f", projectId: "proj0001" }))).toBe("unauthenticated");
      expect(await codeOf(t.query(api.community.myUpvotes, {}))).toBe("unauthenticated");

      // Demo account gets empty myUpvotes and cannot toggle.
      const demoPhone = await phone(99);
      const demoTok = await t.action(api.auth.token, await demoPhone.signed("auth:token", { demo: true, device: demoPhone.device }));
      const demoAs = t.withIdentity({ subject: demoPhone.deviceId, regno: demoTok.regno, acct: demoTok.account, demo: true });
      expect(await demoAs.query(api.community.myUpvotes, {})).toEqual([]);
      expect(await codeOf(demoAs.mutation(api.community.toggleUpvote, { flow: "f", projectId: "proj0001" }))).toBe("demo_unavailable");

      // Unknown project cannot be upvoted.
      expect(await codeOf(student.as.mutation(api.community.toggleUpvote, { flow: "f", projectId: "nope0001" }))).toBe("bad_request");

      // Upvote while live, then hide -> student can still undo, but cannot re-upvote while hidden.
      await student.as.mutation(api.community.toggleUpvote, { flow: "f", projectId: "proj0001" });
      await t.mutation(internal.community.edit, { change: { op: "hide", id: "proj0001", hidden: true } });
      expect(await student.as.mutation(api.community.toggleUpvote, { flow: "f", projectId: "proj0001" })).toEqual({ upvoted: false, upvotes: 0 });
      expect(await codeOf(student.as.mutation(api.community.toggleUpvote, { flow: "f", projectId: "proj0001" }))).toBe("bad_request");
    });

    it("cleans up upvotes when a project is permanently removed or an account is deleted", async () => {
      await seedPublished("proj0001");
      const s1 = await prove(t, await phone(1), "24BCE0021");
      const s2 = await prove(t, await phone(2), "24BCE0022");
      await s1.as.mutation(api.community.toggleUpvote, { flow: "f1", projectId: "proj0001" });
      await s2.as.mutation(api.community.toggleUpvote, { flow: "f2", projectId: "proj0001" });
      expect((await t.query(api.community.page, {})).sections[0].projects[0].upvotes).toBe(2);

      // Deleting s1's account removes their upvote and decrements count to 1.
      await s1.as.mutation(api.account.remove, { flow: "f3" });
      expect((await t.query(api.community.page, {})).sections[0].projects[0].upvotes).toBe(1);

      // Permanently removing the project deletes all remaining vote rows and the count row.
      await t.mutation(internal.community.edit, { change: { op: "hide", id: "proj0001", hidden: true } });
      await t.mutation(internal.community.edit, { change: { op: "remove", id: "proj0001" } });
      const leftover = await t.run(async (ctx) => ({
        votes: await ctx.db.query("communityUpvotes").collect(),
        counts: await ctx.db.query("communityVoteCounts").collect(),
      }));
      expect(leftover).toEqual({ votes: [], counts: [] });
    });
  });

  describe("redirect links & click analytics", () => {
    let t: T;
    beforeEach(async () => {
      t = await setup();
    });

    async function seedLiveProjects() {
      await t.run(async (ctx) => {
        const page: Page = {
          ...emptyPage(),
          sections: [
            {
              id: "sec1",
              title: null,
              projects: [
                project("proj0001", { url: "https://calc.example/app?tab=gpa#top", sourceUrl: "https://github.com/student/calc" }),
                project("proj0002", { url: "https://custom.example/?utm_source=maker_own" }),
                project("hid00001", { hidden: true }),
                project("exp00001", { until: 1_799_999_999 }),
              ],
            },
          ],
        };
        const at = 1_800_000_000;
        await ctx.db.insert("communityPages", { key: "draft", revision: 1, ...page, updatedAt: at });
        await ctx.db.insert("communityPages", { key: "live", revision: 1, ...page, updatedAt: at });
      });
    }

    it("appends utm_source=vitap_mate & utm_medium=community while preserving existing query, hash, and maker utm_source", () => {
      expect(appendUtm("https://calc.example/app?tab=gpa#top")).toBe(
        "https://calc.example/app?tab=gpa&utm_source=vitap_mate&utm_medium=community#top",
      );
      expect(appendUtm("https://custom.example/?utm_source=maker_own")).toBe(
        "https://custom.example/?utm_source=maker_own&utm_medium=community",
      );
      expect(istDay(1_800_000_000)).toBe("2027-01-15");
    });

    it("redirects live projects with UTM, counts deduplicated clicks, skips bots/prefetches, and cleans up on sweep/remove", async () => {
      await seedLiveProjects();

      // community:page exposes openUrl & sourceOpenUrl using PUBLIC_URL while preserving canonical url.
      const pub = await t.query(api.community.page, {});
      expect(pub.sections[0].projects[0]).toMatchObject({
        id: "proj0001",
        url: "https://calc.example/app?tab=gpa#top",
        openUrl: "https://vmate.test/c/proj0001",
        sourceUrl: "https://github.com/student/calc",
        sourceOpenUrl: "https://vmate.test/c/proj0001/source",
      });
      expect(pub.sections[0].projects[1].sourceOpenUrl).toBeUndefined();

      // Unknown, hidden, expired, or missing-source redirects return 404.
      for (const path of ["/c/nope", "/c/hid00001", "/c/exp00001", "/c/proj0002/source", "/c/proj0001/other", "/c/bad/a/b"]) {
        expect((await t.fetch(path)).status, path).toBe(404);
      }

      // Main redirect returns 302 with UTM, no-store, no-referrer, and records 1 click.
      const res1 = await t.fetch("/c/proj0001", { headers: { "x-forwarded-for": "1.2.3.4", "user-agent": "Mozilla/5.0 Android" } });
      expect(res1.status).toBe(302);
      expect(res1.headers.get("location")).toBe("https://calc.example/app?tab=gpa&utm_source=vitap_mate&utm_medium=community#top");
      expect(res1.headers.get("cache-control")).toBe("no-store");
      expect(res1.headers.get("referrer-policy")).toBe("no-referrer");

      // Same IP within 60 s still redirects, but does not double count.
      const dup = await t.fetch("/c/proj0001", { headers: { "x-forwarded-for": "1.2.3.4", "user-agent": "Mozilla/5.0 Android" } });
      expect(dup.status).toBe(302);

      // Bot UA, HEAD, and prefetch headers still redirect without counting.
      expect(isBotOrPrefetch("HEAD", new Headers())).toBe(true);
      expect((await t.fetch("/c/proj0001", { headers: { "x-forwarded-for": "6.6.6.6", "user-agent": "Discordbot/2.0" } })).status).toBe(302);
      expect((await t.fetch("/c/proj0001", { headers: { "x-forwarded-for": "7.7.7.7", "sec-purpose": "prefetch" } })).status).toBe(302);

      // Different IP counts as a 2nd main click; source redirect counts as 1 source click.
      expect((await t.fetch("/c/proj0001", { headers: { "x-forwarded-for": "8.8.8.8", "user-agent": "Mozilla/5.0" } })).status).toBe(302);
      const srcRes = await t.fetch("/c/proj0001/source", { headers: { "x-forwarded-for": "1.2.3.4", "user-agent": "Mozilla/5.0" } });
      expect(srcRes.status).toBe(302);
      expect(srcRes.headers.get("location")).toBe("https://github.com/student/calc?utm_source=vitap_mate&utm_medium=community");

      // Admin query exposes clickStats & redirectBase.
      vi.stubEnv("DISCORD_ADMIN_USER_ID", "123456789012345678");
      const asAdmin = t.withIdentity({ subject: "123456789012345678", kind: "admin", name: "owner" });
      const adminComm = await asAdmin.query(api.admin.community, {});
      expect(adminComm.redirectBase).toBe("https://vmate.test/c/");
      expect(adminComm.clickStats.proj0001).toMatchObject({
        clicks: 2,
        sourceClicks: 1,
        last7d: 3,
        last30d: 3,
        daily: [{ day: "2027-01-15", clicks: 2, sourceClicks: 1 }],
      });

      // After 91 days, sweeps:quarter prunes stale daily rows while keeping lifetime totals.
      advance(91 * 86_400);
      await t.mutation(internal.sweeps.quarter, {});
      const afterSweep = await t.run(async (ctx) => ({
        totals: await ctx.db.query("communityClickTotals").collect(),
        daily: await ctx.db.query("communityClickDaily").collect(),
      }));
      expect(afterSweep.totals).toHaveLength(1);
      expect(afterSweep.daily).toEqual([]);

      // Permanently removing the project deletes all click rows.
      await t.mutation(internal.community.edit, { change: { op: "hide", id: "proj0001", hidden: true } });
      await t.mutation(internal.community.edit, { change: { op: "remove", id: "proj0001" } });
      const afterRemove = await t.run(async (ctx) => ({
        totals: await ctx.db.query("communityClickTotals").collect(),
        daily: await ctx.db.query("communityClickDaily").collect(),
      }));
      expect(afterRemove).toEqual({ totals: [], daily: [] });
    });

    it("auto-orders popular sections by clicks on publish and 15-min sweep without disturbing manual sections or topId", async () => {
      await t.run(async (ctx) => {
        const page: Page = {
          ...emptyPage(),
          topId: "top00001",
          sections: [
            {
              id: "popSec",
              title: "Popular tools",
              projects: [project("top00001"), project("pA"), project("pB"), project("pC")],
            },
            {
              id: "manSec",
              title: "Curated",
              projects: [project("m1"), project("m2")],
            },
          ],
        };
        const at = 1_800_000_000;
        await ctx.db.insert("communityPages", { key: "draft", revision: 1, ...page, updatedAt: at });
        await ctx.db.insert("communityPages", { key: "live", revision: 1, ...page, updatedAt: at });
      });

      // Pure ranking weights 14d recent clicks 3x over lifetime clicks.
      expect(
        rankProjectsByClicks(
          [
            { projectId: "oldHit", clicks: 10, sourceClicks: 0 },
            { projectId: "newHit", clicks: 4, sourceClicks: 0 },
          ],
          [{ projectId: "newHit", clicks: 4, sourceClicks: 0 }],
        ),
      ).toEqual(["newHit", "oldHit"]);

      // Enable popular sort on popSec via edit + publish.
      await t.mutation(internal.community.edit, { change: { op: "sortSection", sectionId: "popSec", sort: "popular" } });
      const { draftRevision } = await t.query(internal.community.adminView, {});
      expect(await t.mutation(internal.community.publish, { revision: draftRevision })).toEqual({ ok: true });

      // With 0 clicks, manual order is preserved and top00001 stays pinned as top.
      const before = await t.query(api.community.page, {});
      expect(before.top?.id).toBe("top00001");
      expect(before.sections[0].projects.map((p) => p.id)).toEqual(["pA", "pB", "pC"]);

      // Click pC twice and pB once (and m2 in the manual section 3 times).
      for (const [id, ip] of [
        ["pC", "1.1.1.1"],
        ["pC", "1.1.1.2"],
        ["pB", "1.1.1.3"],
        ["m2", "2.2.2.1"],
        ["m2", "2.2.2.2"],
        ["m2", "2.2.2.3"],
      ] as const) {
        expect((await t.fetch(`/c/${id}`, { headers: { "x-forwarded-for": ip, "user-agent": "Mozilla/5.0" } })).status).toBe(302);
      }

      // Before the 15-min sweep, community:page revision did NOT churn on individual clicks!
      const mid = await t.query(api.community.page, {});
      expect(mid.revision).toBe(before.revision);

      // Quarter sweep materializes clickRanks and bumps live revision once.
      await t.mutation(internal.sweeps.quarter, {});
      const after = await t.query(api.community.page, {});
      expect(after.revision).toBe(before.revision + 1);
      expect(after.top?.id).toBe("top00001");
      // popSec is now ordered pC (2 clicks), pB (1 click), pA (0 clicks, manual tiebreak).
      expect(after.sections[0].projects.map((p) => p.id)).toEqual(["pC", "pB", "pA"]);
      // manSec stays in manual order (m1, m2) despite m2 having 3 clicks.
      expect(after.sections[1].projects.map((p) => p.id)).toEqual(["m1", "m2"]);

      // Running the sweep again with no rank change is a no-op (revision stays unchanged).
      await t.mutation(internal.sweeps.quarter, {});
      expect((await t.query(api.community.page, {})).revision).toBe(after.revision);

      // Draft vs live diff is still clean (clickRanks does not cause phantom unpublished changes).
      vi.stubEnv("DISCORD_ADMIN_USER_ID", "123456789012345678");
      const asAdmin = t.withIdentity({ subject: "123456789012345678", kind: "admin", name: "owner" });
      const adminComm = await asAdmin.query(api.admin.community, {});
      expect(adminComm.unpublishedChanges).toEqual([]);
      expect(adminComm.liveClickRanks).toEqual(["pC", "pB"]);

      // Switching back to manual works cleanly via setSectionSort.
      const back = setSectionSort(adminComm.draft, "popSec", "manual");
      expect(back.sections[0].sort).toBeUndefined();
      expect(back.sections[0].sortDir).toBeUndefined();

      // Ascending popular sort puts 0-click first, then lowest clicks -> highest.
      const popAsc = setSectionSort(adminComm.draft, "popSec", "popular", "asc");
      expect(publicPage(popAsc, 1, 1_800_000_000, {}, null, ["pC", "pB"]).sections[0].projects.map((p) => p.id)).toEqual([
        "pA",
        "pB",
        "pC",
      ]);

      // Upvotes sort orders live by vote counts (desc & asc) with manual order tie-breaker.
      const upDesc = setSectionSort(adminComm.draft, "popSec", "upvotes", "desc");
      expect(publicPage(upDesc, 1, 1_800_000_000, { pB: 5, pC: 2 }).sections[0].projects.map((p) => p.id)).toEqual([
        "pB",
        "pC",
        "pA",
      ]);
      const upAsc = setSectionSort(adminComm.draft, "popSec", "upvotes", "asc");
      expect(publicPage(upAsc, 1, 1_800_000_000, { pB: 5, pC: 2 }).sections[0].projects.map((p) => p.id)).toEqual([
        "pA",
        "pC",
        "pB",
      ]);
    });
  });
});
