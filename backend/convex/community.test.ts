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
  cleanDescription,
  cleanLine,
  cleanLink,
  emptyPage,
  moveProject,
  moveSection,
  moveToSection,
  publicPage,
  removeProject,
  removeSection,
  renameSection,
  endOfDayIndia,
  setSize,
  unpublished,
} from "./lib/community";
import {
  type CpId,
  PROJECT_ACTIONS,
  type PanelView,
  cpId,
  iconForm,
  linksForm,
  panelMessage,
  parseCpId,
  projectMessage,
  sectionForm,
  sectionsMessage,
  settingsMessage,
  textForm,
  untilForm,
  waitingMessage,
  wordsForm,
} from "./lib/discordCommunity";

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
    expect(publicPage(vector.stored as Page, 7, vector.now, vector.counts)).toEqual(vector.page);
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
    expect(await save()).toEqual({ ok: false, problem: "The icon must be a PNG, JPG or WebP picture." });
    serve(pngBytes(64, 64));
    expect(await save()).toEqual({ ok: false, problem: "The icon must be between 128 and 1024 pixels on each side." });
    serve(pngBytes(2000, 2000));
    expect(await save()).toEqual({ ok: false, problem: "The icon must be between 128 and 1024 pixels on each side." });
    serve(pngBytes(1000, 500));
    expect(await save()).toEqual({ ok: false, problem: "The icon must be square, or close to it." });
    serve(pngBytes(512, 512, 600 * 1024));
    expect(await save()).toEqual({ ok: false, problem: "The icon is over 512 KB." });
    // The size Discord reported is enough to refuse it without a download.
    discord.urls.length = 0;
    expect(await save({ size: 600 * 1024 })).toEqual({ ok: false, problem: "The icon is over 512 KB." });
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
        ctx.db.patch(r._id, { sections: r.sections.map((s) => ({ ...s, projects: s.projects.map((p, i) => ({ ...p, icon: icons[i] ?? null, hidden: hidden[i] ?? false })) })) });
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
      expect(parts[4].description).toBe("PNG, JPG or WebP. Square, 128 to 1024 px, up to 512 KB.");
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

    const marked = await send(form({ name: "Block*Finder <@&1>" }, "prj:form", ALICE, "__Alice__"));
    expect(marked.data.content).toContain("Block\\*Finder");
    expect(marked.data.content).toContain("\\_\\_Alice\\_\\_");
    expect(marked.data.allowed_mentions).toEqual({ parse: [] });

    const plain = await send(form({ name: "Second" }, "prj:form", BOB, null));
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
    expect(res.data.content).toContain("The icon is over 512 KB.");
    const [stored] = await applications();
    expect(stored.iconNote).toBe("The icon is over 512 KB.");
    expect(stored.icon).toBeUndefined();
    expect(await scheduledIcons()).toEqual([]);

    // A renamed text file has no picture size.
    const text = await send(form({ name: "Other", icon: { width: null, height: null } }));
    expect(text.data.content).toContain("The icon must be a PNG, JPG or WebP picture.");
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
    expect(stored.iconNote).toBe("The icon must be a PNG, JPG or WebP picture.");
    expect((await send(command("project"))).data.content).toContain("The icon must be a PNG, JPG or WebP picture.");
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
    await send(form({ name: "One" }));
    await send(form({ name: "Two" }));
    const third = (await send(form({ name: "Three" }))).data.content;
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
      await send(form({ name }));
      await decide("declined");
    }
    expect(await applications()).toHaveLength(5);
    const sixth = await send(form({ name: "Six" }));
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
    for (let i = 0; i < 60; i++) await send(form({ name: `P${i}` }, "prj:form", String(300000000000000100n + BigInt(i))));
    expect(await applications()).toHaveLength(60);
    const last = await send(form({ name: "Last" }, "prj:form", BOB));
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
      embeds: [{ title: "Add your project", description: "Made an app, website or tool for VIT-AP students? Send it in and it could show up in Vitap Mate." }],
      components: [{ type: 1, components: [{ type: 2, label: "Add your project", custom_id: "prj:open" }] }],
      allowed_mentions: { parse: [] },
    });
  });
  describe("reviewing", () => {
    const ADMIN_ONLY = "Only the bot owner can manage Community projects.";
    const panel = () => t.mutation(internal.community.setCommunityPanel, { guildId: GUILD, channelId: REVIEW });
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
      expect(buttons({ data: card })).toEqual([`cp:ok:${id}`, `cp:no:${id}`, `cp:edit:${id}`]);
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
      expect((await applications()).map((a) => [a.status, a.reason])).toEqual([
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
      // The decided card offers the new project's screen and Publish.
      const added = (await applications())[0].addedProjectId!;
      expect((await draft()).sections[0].projects[0].id).toBe(added);
      const { draftRevision } = await t.query(internal.community.adminView, {});
      expect(buttons(again)).toEqual([`cp:p:${added}:open`, `cp:pub:${id}:${draftRevision}`]);
      const opened = await send(click(`cp:p:${added}:open`, OWNER));
      expect(opened).toMatchObject({ type: 4, data: { flags: 64, embeds: [{ title: "Block Finder" }] } });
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
      expect(await send(click(stale, OWNER))).toMatchObject({ type: 4, data: { flags: 64, content: "The page changed. Check it and press Publish again." } });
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
      expect((await send(click(`cp:edit:${id}`, OWNER))).type).toBe(7);
      await decline(id);
      expect((await applications())[0].status).toBe("declined");
    });

    it("notes on the card when the student can't be messaged, and /project still says why", async () => {
      await openApplications();
      const id = await applied();
      fail[`POST /channels/${DM}/messages`] = 403;
      await decline(id, "Not for students");
      await settle();
      expect((await applications())[0]).toMatchObject({ status: "declined", notified: false });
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

    it("lets the owner edit an application before deciding", async () => {
      await openApplications();
      const id = await applied();
      const opened = await send(click(`cp:edit:${id}`, OWNER));
      expect(opened.type).toBe(9);
      expect(opened.data.custom_id).toBe(`cp:edit:${id}`);
      expect(opened.data.components.map((p: { component: { custom_id: string; value?: string } }) => [p.component.custom_id, p.component.value])).toEqual([
        ["name", "Block Finder"],
        ["maker", "Alice K"],
        ["description", "Finds free blocks."],
        ["url", "https://blockfinder.example/"],
        ["sourceUrl", undefined],
      ]);
      const values = { name: "Block  Finder 2", maker: "Team", description: "Finds blocks.", url: "blocks.example", sourceUrl: "" };
      const res = await send(submit(`cp:edit:${id}`, values));
      expect(res.type).toBe(7);
      expect(JSON.stringify(res.data.embeds)).toContain("Block Finder 2");
      expect((await applications())[0].fields).toEqual({ name: "Block Finder 2", maker: "Team", description: "Finds blocks.", url: "https://blocks.example/", kind: "website" });
      const refused = await send(submit(`cp:edit:${id}`, { ...values, url: "http://blocks.example" }));
      expect(refused.type).toBe(4);
      expect(refused.data.content).toContain("http://blocks.example");
      expect((await applications())[0].fields.url).toBe("https://blocks.example/");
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
        click(`cp:edit:${id}`, BOB),
        submit(`cp:edit:${id}`, { name: "Hijack", maker: "x", description: "x", url: "x.example", sourceUrl: "" }, BOB),
        click(`cp:pub:${id}:1`, ALICE),
        click("cp:nope", ALICE),
      ]) {
        expect(await send(payload)).toMatchObject({ type: 4, data: { flags: 64, content: ADMIN_ONLY } });
      }
      await settle();
      expect(await applications()).toEqual(before);
      expect(posts.length).toBe(sent);
      expect((await send(click("cp:nope", OWNER))).data.content).toBe("Run /community panel for a new one.");
    });

    it("deletes decided applications 30 days after the decision and never waiting ones", async () => {
      await openApplications();
      const old = await applied({ name: "Old" }, BOB);
      advance(40 * 24 * 3600);
      await t.mutation(internal.sweeps.quarter, {});
      expect(await applications()).toHaveLength(1);
      await decline(old);
      await send(form());
      const waiting = (await applications()).find((a) => a.status === "pending")!;
      advance(30 * 24 * 3600 - 1);
      await t.mutation(internal.sweeps.quarter, {});
      expect(await applications()).toHaveLength(2);
      advance(1);
      await t.mutation(internal.sweeps.quarter, {});
      expect((await applications()).map((a) => a._id)).toEqual([waiting._id]);
      advance(400 * 24 * 3600);
      await t.mutation(internal.sweeps.quarter, {});
      expect((await applications()).map((a) => a._id)).toEqual([waiting._id]);
    });
  });

  describe("the owner's panel", () => {
    const ADMIN_ONLY = "Only the bot owner can manage Community projects.";
    /** The first message the fake Discord numbers: the posted panel. */
    const PANEL = "910000000000000001";
    const settle = () => t.finishAllScheduledFunctions(() => vi.advanceTimersByTime(1));
    const panelEdits = () => posts.filter((p) => p.method === "PATCH" && p.path === `/channels/${REVIEW}/messages/${PANEL}`).map((p) => p.body);
    const postPanel = (who = OWNER) => send(command("community", who, [{ type: 1, name: "panel", options: [{ type: 7, name: "channel", value: REVIEW }] }]));
    const view = () => t.query(internal.community.adminView, {});
    const owner = (customId: string, values?: string[], who = OWNER) => ({
      type: 3,
      ...user(who),
      message: { id: "910000000000000099" },
      data: { custom_id: customId, component_type: values ? 3 : 2, ...(values ? { values } : {}) },
    });
    const ownerForm = (customId: string, values: Record<string, string>, who = OWNER, icon?: Upload) => {
      const file = upload(icon);
      return {
        type: 5,
        ...user(who),
        message: { id: "910000000000000099" },
        data: {
          custom_id: customId,
          components: [...Object.entries(values).map(([k, value]) => (k === "kind" ? { type: 18, component: { type: 3, custom_id: k, values: [value] } } : text(k, value))), ...(icon ? [file.part] : [])],
          ...file.resolved,
        },
      };
    };
    const ids = (page: Page) => page.sections.map((s) => s.projects.map((p) => p.id));
    const find = (page: Page, id: string) => page.sections.flatMap((s) => s.projects).find((p) => p.id === id);
    type Component = { type: number; custom_id: string; label?: string; disabled?: boolean; options?: Array<{ value: string }> };
    const components = (data: { components?: Array<{ components: Component[] }> }) => (data.components ?? []).flatMap((row) => row.components);
    const button = (data: { components?: Array<{ components: Component[] }> }, customId: string) => components(data).find((c) => c.custom_id === customId);
    /** Study help: a (big), b (wide), c; Tools: d, e (hidden), f, g, h (until 31 Jan), i. On both copies. */
    const seedPage = () =>
      t.run(async (ctx) => {
        const page: Page = {
          ...emptyPage(),
          topId: "a",
          sections: [
            { id: "s1", title: "Study help", projects: [project("a"), project("b", { size: "wide" }), project("c")] },
            { id: "s2", title: "Tools", projects: [project("d"), project("e", { hidden: true }), project("f"), project("g"), project("h", { until: 1801420199 }), project("i")] },
          ],
        };
        for (const key of ["draft", "live"] as const) await ctx.db.insert("communityPages", { key, revision: 1, ...page, updatedAt: 1 });
      });
    const seedWaiting = (names: string[]) =>
      t.run(async (ctx) => {
        for (const [i, name] of names.entries()) {
          await ctx.db.insert("communityApplications", {
            discordUserId: ALICE,
            discordUsername: "alice",
            fields: { name, maker: "Alice", description: "x", kind: "app", url: "https://x.example/" },
            status: "pending",
            createdAt: 1_799_000_000 + i,
            updatedAt: 1_799_000_000 + i,
          });
        }
      });

    beforeEach(() => {
      vi.useFakeTimers({ now: Date.now(), toFake: ["Date", "setTimeout", "clearTimeout"] });
    });

    it("posts the panel with the page in order and remembers it", async () => {
      await seedPage();
      await seedWaiting(["One", "Two"]);
      const res = await postPanel();
      expect(res).toMatchObject({ type: 4, data: { flags: 64 } });
      const posted = posts.filter((p) => p.method === "POST" && p.path === `/channels/${REVIEW}/messages`);
      expect(posted).toHaveLength(1);
      const embed = posted[0].body.embeds[0];
      expect(embed.description.startsWith("8 live, 1 hidden, 2 waiting")).toBe(true);
      expect(embed.description).toContain(
        [
          "**Study help**",
          "1. Project a · Big",
          "2. Project b · Wide",
          "3. Project c · Card",
          "**Tools**",
          "4. Project d · Card",
          "5. Project e · Card · hidden",
          "6. Project f · Card",
          "7. Project g · Card",
          "8. Project h · Card · until 31 Jan",
          "9. Project i · Card",
        ].join("\n"),
      );
      expect(JSON.stringify(embed.fields)).toContain("Nothing");
      const shown = posted[0].body;
      expect(button(shown, "cp:pick")?.options?.map((o) => o.value)).toEqual(["a", "b", "c", "d", "e", "f", "g", "h", "i"]);
      expect(button(shown, "cp:waiting")?.label).toBe("Waiting (2)");
      expect(button(shown, "cp:publish:1")?.disabled).toBe(true);
      expect(button(shown, "cp:refresh")).toBeDefined();
      expect(components(shown).some((c) => c.custom_id.startsWith("cp:page:"))).toBe(false);
      const [config] = await t.run((ctx) => ctx.db.query("discordConfig").collect());
      expect(config).toMatchObject({ communityChannelId: REVIEW, communityMessageId: PANEL });
    });

    it("sends each project control as its change, answers in place and redraws the panel", async () => {
      await seedPage();
      await postPanel();
      const picked = await send(owner("cp:pick", ["c"]));
      expect(picked).toMatchObject({ type: 4, data: { flags: 64, embeds: [{ title: "Project c" }] } });
      expect(JSON.stringify(picked.data.embeds)).toContain("3 of 3 in Study help");
      expect(picked.data.components).toHaveLength(5);

      const cases: Array<[string, string[] | null, (draft: Page, live: Page) => void]> = [
        ["cp:p:c:size", ["big"], (d) => expect(d.topId).toBe("c")],
        ["cp:p:c:size", ["wide"], (d) => expect([d.topId, find(d, "c")?.size]).toEqual([null, "wide"])],
        ["cp:p:c:section", ["s2"], (d) => expect(ids(d)).toEqual([["a", "b"], ["d", "e", "f", "g", "h", "i", "c"]])],
        ["cp:p:c:color", ["icon"], (d) => expect(find(d, "c")?.color).toBe("icon")],
        ["cp:p:c:up", null, (d) => expect(ids(d)[1].slice(-2)).toEqual(["c", "i"])],
        ["cp:p:c:down", null, (d) => expect(ids(d)[1].slice(-2)).toEqual(["i", "c"])],
        ["cp:p:c:hide", null, (d, l) => expect([find(d, "c")?.hidden, find(l, "c")?.hidden]).toEqual([true, true])],
        ["cp:p:c:show", null, (d, l) => expect([find(d, "c")?.hidden, find(l, "c")?.hidden]).toEqual([false, false])],
        ["cp:p:c:hide", null, (d) => expect(find(d, "c")?.hidden).toBe(true)],
      ];
      for (const [customId, values, check] of cases) {
        const before = panelEdits().length;
        const res = await send(owner(customId, values ?? undefined));
        expect(res.type, customId).toBe(7);
        expect(res.data.embeds[0].title).toBe("Project c");
        const { draft, live, draftRevision } = await view();
        check(draft, live);
        if (values) {
          // A menu sends the wanted value, so the same pick again changes nothing.
          expect((await send(owner(customId, values))).type).toBe(7);
          expect((await view()).draftRevision).toBe(draftRevision);
        }
        await settle();
        expect(panelEdits().length, customId).toBeGreaterThan(before);
        expect(panelEdits().at(-1)!.embeds[0].description).toContain("Project c");
      }
      const removed = await send(owner("cp:p:c:remove"));
      expect(removed).toMatchObject({ type: 7, data: { components: [], embeds: [] } });
      expect(removed.data.content).toContain("Removed Project c");
      const { draft, live } = await view();
      expect([find(draft, "c"), find(live, "c")]).toEqual([undefined, undefined]);
      expect((await send(owner("cp:p:c:up"))).data.content).toBe("That project is no longer on the page.");
      await settle();
      expect(panelEdits().at(-1)!.embeds[0].description).not.toContain("Project c");
    });

    it("edits text, links, the end date and the icon through forms", async () => {
      await seedPage();
      await postPanel();
      const textForm = await send(owner("cp:p:b:text"));
      expect(textForm).toMatchObject({ type: 9, data: { custom_id: "cp:p:b:text" } });
      expect(textForm.data.components.map((p: { component: { custom_id: string; value?: string } }) => [p.component.custom_id, p.component.value])).toEqual([
        ["name", "Project b"],
        ["maker", "Student name"],
        ["description", "Does something useful."],
        ["kind", undefined],
      ]);
      const edited = await send(ownerForm("cp:p:b:text", { name: " Block  Finder ", maker: "Team", description: "Finds blocks.", kind: "tool" }));
      expect(edited.type).toBe(7);
      expect(find((await view()).draft, "b")).toMatchObject({ name: "Block Finder", maker: "Team", description: "Finds blocks.", kind: "tool" });

      expect((await send(owner("cp:p:b:links"))).data.custom_id).toBe("cp:p:b:links");
      await send(ownerForm("cp:p:b:links", { url: "blocks.example", sourceUrl: "github.com/a/b" }));
      expect(find((await view()).draft, "b")).toMatchObject({ url: "https://blocks.example/", sourceUrl: "https://github.com/a/b" });
      await send(ownerForm("cp:p:b:links", { url: "blocks.example", sourceUrl: " " }));
      expect(find((await view()).draft, "b")?.sourceUrl).toBeNull();
      const refused = await send(ownerForm("cp:p:b:links", { url: "http://blocks.example", sourceUrl: "" }));
      expect(refused.type).toBe(4);
      expect(refused.data.content).toContain("http://blocks.example");

      expect((await send(owner("cp:p:b:until"))).data.custom_id).toBe("cp:p:b:until");
      expect((await send(ownerForm("cp:p:b:until", { until: "31/01/2027" }))).type).toBe(7);
      expect(find((await view()).draft, "b")?.until).toBe(1801420199);
      expect((await send(owner("cp:p:b:until"))).data.components[0].component.value).toBe("31/01/2027");
      const past = await send(ownerForm("cp:p:b:until", { until: "2020-01-01" }));
      expect(past.type).toBe(4);
      expect(past.data.content).toContain("2020-01-01");
      expect(find((await view()).draft, "b")?.until).toBe(1801420199);
      await send(ownerForm("cp:p:b:until", { until: "" }));
      expect(find((await view()).draft, "b")?.until).toBeNull();

      const iconForm = await send(owner("cp:p:b:icon"));
      expect(iconForm.data.components[0].component).toMatchObject({ type: 19, custom_id: "icon", file_types: FILE_TYPES });
      const big = await send(ownerForm("cp:p:b:icon", {}, OWNER, { size: 900_000 }));
      expect(big.type).toBe(4);
      expect(big.data.content).toContain("512 KB");
      const sent = await send(ownerForm("cp:p:b:icon", {}, OWNER, {}));
      expect(sent).toMatchObject({ type: 4, data: { flags: 64 } });
      expect(sent.data.content).toContain("shortly");
      await settle();
      expect(find((await view()).draft, "b")?.icon).toMatch(/^[0-9a-f]{32}$/);
    });

    it("posts a refused icon in the panel's channel", async () => {
      await seedPage();
      await postPanel();
      cdnBody = "not a picture";
      await send(ownerForm("cp:p:b:icon", {}, OWNER, {}));
      await settle();
      const notes = posts.filter((p) => p.method === "POST" && p.path === `/channels/${REVIEW}/messages` && typeof p.body.content === "string");
      expect(notes.map((p) => p.body.content)).toEqual([expect.stringContaining("Project b")]);
      expect(find((await view()).draft, "b")?.icon).toBeNull();
    });

    it("turns Move off for the big project and shows Remove only once hidden", async () => {
      await seedPage();
      const big = (await send(owner("cp:pick", ["a"]))).data;
      expect([button(big, "cp:p:a:up")?.disabled, button(big, "cp:p:a:down")?.disabled]).toEqual([true, true]);
      expect(button(big, "cp:p:a:hide")).toBeDefined();
      expect(button(big, "cp:p:a:remove")).toBeUndefined();
      const normal = (await send(owner("cp:pick", ["d"]))).data;
      expect([button(normal, "cp:p:d:up")?.disabled, button(normal, "cp:p:d:down")?.disabled]).toEqual([false, false]);
      const hidden = (await send(owner("cp:pick", ["e"]))).data;
      expect(button(hidden, "cp:p:e:show")).toBeDefined();
      expect(button(hidden, "cp:p:e:remove")).toBeDefined();
    });

    it("publishes only the draft the panel showed", async () => {
      await seedPage();
      await postPanel();
      await send(owner("cp:p:b:size", ["card"]));
      await settle();
      const { draftRevision } = await view();
      const shown = panelEdits().at(-1)!;
      expect(button(shown, `cp:publish:${draftRevision}`)?.disabled).toBe(false);
      expect(JSON.stringify(shown.embeds[0].fields)).toContain("Changed Project b");
      const livePage = await t.query(api.community.page, {});

      const before = panelEdits().length;
      const stale = await send(owner(`cp:publish:${draftRevision - 1}`));
      expect(stale).toMatchObject({ type: 4, data: { flags: 64, content: "The page changed. Check it and press Publish again." } });
      expect(await t.query(api.community.page, {})).toEqual(livePage);
      await settle();
      expect(panelEdits().length).toBeGreaterThan(before);

      const done = await send(owner(`cp:publish:${draftRevision}`));
      expect(done).toMatchObject({ type: 4, data: { flags: 64 } });
      expect((await t.query(api.community.page, {})).revision).toBe(livePage.revision + 1);
      await settle();
      expect(components(panelEdits().at(-1)!).find((c) => c.custom_id.startsWith("cp:publish:"))?.disabled).toBe(true);
    });

    it("pages through more than 25 projects", async () => {
      await t.run(async (ctx) => {
        const page = { ...emptyPage(), sections: [{ id: "s1", title: null, projects: Array.from({ length: 26 }, (_, i) => project(`p${i}`)) }] };
        await ctx.db.insert("communityPages", { key: "draft", revision: 1, ...page, updatedAt: 1 });
      });
      await postPanel();
      const first = posts[0].body;
      expect(first.embeds[0].footer.text).toBe("Page 1 of 2");
      expect(button(first, "cp:pick")?.options).toHaveLength(25);
      const next = await send(owner("cp:page:2"));
      expect(next.type).toBe(7);
      expect(next.data.embeds[0].footer.text).toBe("Page 2 of 2");
      expect(button(next.data, "cp:pick")?.options?.map((o) => o.value)).toEqual(["p25"]);
      expect(next.data.embeds[0].description).toContain("26. Project p25");
      const refreshed = await send(owner("cp:refresh"));
      expect(refreshed.data.embeds[0].footer.text).toBe("Page 1 of 2");
    });

    it("lists the oldest 25 waiting and posts cards that are missing", async () => {
      await t.mutation(internal.community.setCommunityPanel, { guildId: GUILD, channelId: REVIEW });
      await seedWaiting(Array.from({ length: 27 }, (_, i) => `App ${i}`));
      expect(await t.query(internal.community.waiting, {})).toHaveLength(25);
      const res = await send(owner("cp:waiting"));
      expect(res).toMatchObject({ type: 4, data: { flags: 64 } });
      const shown = JSON.stringify(res.data);
      expect(shown.indexOf("App 0")).toBeLessThan(shown.indexOf("App 24"));
      expect(shown).not.toContain("App 25");
      await settle();
      expect(posts.filter((p) => p.method === "POST" && p.path === `/channels/${REVIEW}/messages`)).toHaveLength(25);
    });

    it("tries the panel again once, 5 seconds after Discord says too many requests", async () => {
      await seedPage();
      await postPanel();
      fail[`PATCH /channels/${REVIEW}/messages/${PANEL}`] = 429;
      await t.action(internal.community.refreshPanel, {});
      expect(panelEdits()).toHaveLength(1);
      await t.finishAllScheduledFunctions(() => vi.advanceTimersByTime(5000));
      expect(panelEdits()).toHaveLength(2);
    });

    it("arranges sections from their own screen and redraws the panel", async () => {
      await seedPage();
      await postPanel();
      const opened = await send(owner("cp:sections"));
      expect(opened).toMatchObject({ type: 4, data: { flags: 64 } });
      expect(button(opened.data, "cp:s:pick")?.options?.map((o) => o.value)).toEqual(["s1", "s2"]);
      expect(button(opened.data, "cp:s:add")).toBeDefined();
      expect(components(opened.data).some((c) => c.custom_id.startsWith("cp:s:s1:"))).toBe(false);

      const picked = await send(owner("cp:s:pick", ["s1"]));
      expect(picked.type).toBe(7);
      expect(button(picked.data, "cp:s:s1:up")?.disabled).toBe(true);
      expect(button(picked.data, "cp:s:s1:down")?.disabled).toBe(false);
      expect(button(picked.data, "cp:s:s1:remove")?.disabled).toBe(false);

      const down = await send(owner("cp:s:s1:down"));
      expect(down.type).toBe(7);
      expect((await view()).draft.sections.map((s) => s.id)).toEqual(["s2", "s1"]);
      expect(button(down.data, "cp:s:s1:down")?.disabled).toBe(true);
      expect(button(down.data, "cp:s:s1:up")?.disabled).toBe(false);
      expect((await send(owner("cp:s:s1:up"))).type).toBe(7);
      expect((await view()).draft.sections.map((s) => s.id)).toEqual(["s1", "s2"]);

      const addForm = await send(owner("cp:s:add"));
      expect(addForm).toMatchObject({ type: 9, data: { custom_id: "cp:s:add" } });
      expect((await send(ownerForm("cp:s:add", { title: " Games " }))).type).toBe(7);
      expect((await send(ownerForm("cp:s:add", { title: "" }))).type).toBe(7);
      expect((await view()).draft.sections.map((s) => s.title)).toEqual(["Study help", "Tools", "Games", null]);

      const renameForm = await send(owner("cp:s:s2:rename"));
      expect(renameForm).toMatchObject({ type: 9, data: { custom_id: "cp:s:s2:rename" } });
      expect(renameForm.data.components[0].component.value).toBe("Tools");
      expect((await send(ownerForm("cp:s:s2:rename", { title: "Utilities" }))).type).toBe(7);
      expect((await view()).draft.sections[1].title).toBe("Utilities");

      const removed = await send(owner("cp:s:s2:remove"));
      expect(removed.type).toBe(7);
      expect(ids((await view()).draft)[0]).toEqual(["a", "b", "c", "d", "e", "f", "g", "h", "i"]);
      expect((await view()).live.sections).toHaveLength(2);
      await settle();
      expect(panelEdits().at(-1)!.embeds[0].description).not.toContain("Utilities");
    });

    it("refuses to remove the last section and a section that is gone", async () => {
      await seedPage();
      await t.mutation(internal.community.edit, { change: { op: "removeSection", sectionId: "s2" } });
      const pick = await send(owner("cp:s:pick", ["s1"]));
      expect(button(pick.data, "cp:s:s1:remove")?.disabled).toBe(true);
      const refused = await send(owner("cp:s:s1:remove"));
      expect(refused).toMatchObject({ type: 4, data: { flags: 64 } });
      expect(refused.data.content).toContain("last section");
      expect((await send(owner("cp:s:s2:up"))).data.content).toContain("no longer on the page");
      expect((await view()).draft.sections.map((s) => s.id)).toEqual(["s1"]);
    });

    it("keeps page words, no big project and the More card for Publish, and opens applications at once", async () => {
      await seedPage();
      await postPanel();
      const opened = await send(owner("cp:settings"));
      expect(opened).toMatchObject({ type: 4, data: { flags: 64 } });
      for (const id of ["cp:g:words", "cp:g:notop", "cp:g:more:on", "cp:g:apply:open"]) expect(button(opened.data, id), id).toBeDefined();

      const form = await send(owner("cp:g:words"));
      expect(form).toMatchObject({ type: 9, data: { custom_id: "cp:g:words" } });
      expect(form.data.components.map((p: { component: { custom_id: string; value?: string } }) => [p.component.custom_id, p.component.value])).toEqual([
        ["title", "Community projects"],
        ["applyTitle", "Made something?"],
        ["applyBody", "Add your project on our Discord"],
      ]);
      const words = await send(ownerForm("cp:g:words", { title: " Our  projects ", applyTitle: "Built it?", applyBody: "Tell us" }));
      expect(words.type).toBe(7);
      expect(JSON.stringify(words.data.embeds)).toContain("Our projects");
      expect(await send(owner("cp:g:notop"))).toMatchObject({ type: 7 });
      const more = await send(owner("cp:g:more:on"));
      expect(button(more.data, "cp:g:more:off")).toBeDefined();
      let { draft, live } = await view();
      expect([draft.title, draft.apply.title, draft.apply.body, draft.topId, draft.showOnMore]).toEqual(["Our projects", "Built it?", "Tell us", null, true]);
      expect([live.title, live.topId, live.showOnMore]).toEqual(["Community projects", "a", false]);
      expect((await send(ownerForm("cp:g:words", { title: "", applyTitle: "x", applyBody: "y" }))).type).toBe(4);

      const open = await send(owner("cp:g:apply:open"));
      expect(button(open.data, "cp:g:apply:close")).toBeDefined();
      ({ draft, live } = await view());
      expect([draft.apply.open, live.apply.open, live.title]).toEqual([true, true, "Community projects"]);
      expect((await t.query(api.community.page, {})).apply.open).toBe(true);
      await send(owner("cp:g:apply:close"));
      expect((await t.query(api.community.page, {})).apply.open).toBe(false);

      expect(await t.mutation(internal.community.publish, { revision: (await view()).draftRevision })).toEqual({ ok: true });
      const page = await t.query(api.community.page, {});
      expect([page.title, page.top, page.showOnMore]).toEqual(["Our projects", null, true]);
      await settle();
      expect(panelEdits().length).toBeGreaterThan(0);
    });

    it("opens applications before the first publish, with a live page that has no projects", async () => {
      await send(owner("cp:g:apply:open"));
      const page = await t.query(api.community.page, {});
      expect([page.apply.open, page.sections]).toEqual([true, []]);
      expect((await view()).live.sections).toEqual([]);
    });

    it("gives the owner a code to see the draft in the app", async () => {
      await seedPage();
      expect(components(panelMessage((await t.query(internal.community.panelState, {})).view, 1) as { components: Array<{ components: Component[] }> }).map((c) => c.custom_id)).toEqual(
        expect.arrayContaining(["cp:sections", "cp:settings", "cp:preview", "cp:waiting"]),
      );
      const res = await send(owner("cp:preview"));
      expect(res).toMatchObject({ type: 4, data: { flags: 64 } });
      const code = /^In the app: Settings, Developer options, Community draft\. Code: ([2-9A-HJ-NP-Z]{8})\. It works for an hour\.$/.exec(res.data.content)?.[1];
      expect(code).toBeDefined();
      await send(owner("cp:p:a:hide"));
      await send(owner("cp:p:b:hide"));
      const shown = await t.query(api.community.preview, { code: code!.toLowerCase() });
      expect(shown?.top).toBeNull();
      expect(JSON.stringify(shown)).not.toContain("b\"");
      const again = /Code: (\w{8})\./.exec((await send(owner("cp:preview"))).data.content)?.[1];
      expect(again).not.toBe(code);
      expect(await t.query(api.community.preview, { code: code! })).toBeNull();
      expect(await t.query(api.community.preview, { code: again! })).not.toBeNull();
    });

    it("refuses everyone but the owner on every id, and changes nothing", async () => {
      await seedPage();
      await seedWaiting(["One"]);
      await postPanel();
      await settle();
      const before = { view: await view(), pages: await t.run((ctx) => ctx.db.query("communityPages").collect()), applications: await applications(), config: await t.run((ctx) => ctx.db.query("discordConfig").collect()) };
      const sent = posts.length;
      const menus: Record<string, string[]> = { "cp:s:pick": ["s1"], "cp:pick": ["a"], "cp:p:a:size": ["big"], "cp:p:a:section": ["s2"], "cp:p:a:color": ["icon"] };
      const forms: Record<string, Record<string, string>> = {
        "cp:p:a:text": { name: "Hijack", maker: "x", description: "x", kind: "app" },
        "cp:p:a:links": { url: "evil.example", sourceUrl: "" },
        "cp:p:a:until": { until: "31/01/2027" },
        "cp:s:add": { title: "Hijack" },
        "cp:s:s1:rename": { title: "Hijack" },
        "cp:g:words": { title: "Hijack", applyTitle: "x", applyBody: "y" },
      };
      const everyId = [
        "cp:pick",
        "cp:page:2",
        "cp:refresh",
        "cp:waiting",
        "cp:sections",
        "cp:settings",
        "cp:preview",
        "cp:s:pick",
        "cp:s:add",
        ...["rename", "up", "down", "remove"].map((a) => `cp:s:s1:${a}`),
        ...["words", "notop", "more:on", "more:off", "apply:open", "apply:close"].map((a) => `cp:g:${a}`),
        `cp:publish:${before.view.draftRevision}`,
        ...["size", "section", "color", "up", "down", "text", "links", "icon", "until", "hide", "show", "remove", "open"].map((a) => `cp:p:a:${a}`),
      ];
      for (const customId of everyId) {
        expect(await send(owner(customId, menus[customId], ALICE)), customId).toMatchObject({ type: 4, data: { flags: 64, content: ADMIN_ONLY } });
      }
      for (const [customId, values] of Object.entries(forms)) {
        expect(await send(ownerForm(customId, values, BOB)), customId).toMatchObject({ type: 4, data: { content: ADMIN_ONLY } });
      }
      expect(await send(ownerForm("cp:p:a:icon", {}, BOB, {}))).toMatchObject({ data: { content: ADMIN_ONLY } });
      expect(await postPanel(ALICE)).toMatchObject({ type: 4, data: { content: ADMIN_ONLY } });
      await settle();
      expect(await view()).toEqual(before.view);
      expect(await t.run((ctx) => ctx.db.query("communityPages").collect())).toEqual(before.pages);
      expect(await applications()).toEqual(before.applications);
      expect(await t.run((ctx) => ctx.db.query("discordConfig").collect())).toEqual(before.config);
      expect(posts.length).toBe(sent);
    });

    it("reads back every id it writes, and sends old ids to a new panel", async () => {
      const all: CpId[] = [
        { kind: "pick" },
        { kind: "page", page: 3 },
        { kind: "refresh" },
        { kind: "waiting" },
        { kind: "sections" },
        { kind: "settings" },
        { kind: "preview" },
        { kind: "section", id: null, action: "pick" },
        { kind: "section", id: null, action: "add" },
        ...(["rename", "up", "down", "remove"] as const).map((action) => ({ kind: "section" as const, id: "AB23CD45", action })),
        ...(["words", "notop", "more:on", "more:off", "apply:open", "apply:close"] as const).map((action) => ({ kind: "setting" as const, action })),
        { kind: "publish", revision: 12 },
        { kind: "cardPublish", id: "k57ab2c", revision: 12 },
        ...PROJECT_ACTIONS.map((action) => ({ kind: "project" as const, id: "AB23CD45", action })),
        { kind: "ok", id: "k57ab2c" },
        { kind: "no", id: "k57ab2c" },
        { kind: "edit", id: "k57ab2c" },
      ];
      for (const id of all) {
        expect(cpId(id).length).toBeLessThanOrEqual(100);
        expect(parseCpId(cpId(id))).toEqual(id);
      }
      for (const bad of ["cp:", "cp:page:x", "cp:page:0", "cp:publish:", "cp:pub:a", "cp:pub:a:x", "cp:pub::1", "cp:pub:a:1:x", "cp:p::up", "cp:p:a:fly", "cp:p:a:up:x", "cp:refresh:1", "cp:ok:", "cp:s:", "cp:s:a:fly", "cp:s:a:up:x", "cp:s:pick:up:x", "cp:g:more", "cp:g:more:maybe", "cp:g:words:x", "cp:sections:x"]) {
        expect(parseCpId(bad), bad).toBeNull();
      }
      expect((await send(owner("cp:p:a:fly"))).data.content).toBe("Run /community panel for a new one.");
    });
  });

  describe("limits of the owner's messages", () => {
    const stars = (n: number) => "*".repeat(n);
    const longProject = (i: number, extra: Partial<Project> = {}): Project =>
      project(`p${i}`, {
        name: stars(40),
        maker: stars(40),
        description: stars(300),
        url: `https://${"a".repeat(60)}.example/${stars(200)}`,
        sourceUrl: `https://${"b".repeat(60)}.example/${stars(200)}`,
        icon: "0".repeat(32),
        until: 1801420199,
        hidden: i % 2 === 0,
        ...extra,
      });
    const viewWith = (count: number): PanelView => {
      const sections = Array.from({ length: 10 }, (_, s) => ({ id: `s${s}`, title: stars(40), projects: [] as Project[] }));
      for (let i = 0; i < count; i++) sections[i % 10].projects.push(longProject(i));
      const draft: Page = { ...emptyPage(), title: stars(40), topId: count > 0 ? "p1" : null, sections };
      return { draft, draftRevision: 5, live: emptyPage(), waiting: 120, nowSecs: 1_800_000_000, iconBase: "https://vmate.test" };
    };
    type Data = {
      content?: string;
      embeds?: Array<{ title?: string; description?: string; footer?: { text: string }; fields?: Array<{ name: string; value: string }> }>;
      components?: Array<{ type: number; components: Array<Record<string, any>> }>;
    };
    const withinMessage = (data: Data) => {
      expect((data.content ?? "").length).toBeLessThanOrEqual(2000);
      expect((data.components ?? []).length).toBeLessThanOrEqual(5);
      for (const row of data.components ?? []) {
        expect(row.type).toBe(1);
        expect(row.components.length).toBeLessThanOrEqual(5);
        for (const c of row.components) {
          expect(c.custom_id.length).toBeLessThanOrEqual(100);
          if (c.type === 2) expect(c.label.length).toBeLessThanOrEqual(80);
          if (c.type === 3) {
            expect(row.components).toHaveLength(1);
            expect(c.options.length).toBeGreaterThan(0);
            expect(c.options.length).toBeLessThanOrEqual(25);
            for (const o of c.options) {
              expect(o.label.length).toBeLessThanOrEqual(100);
              expect(o.value.length).toBeLessThanOrEqual(100);
              expect((o.description ?? "").length).toBeLessThanOrEqual(100);
            }
          }
        }
      }
      let total = 0;
      for (const e of data.embeds ?? []) {
        expect((e.description ?? "").length).toBeLessThanOrEqual(4096);
        expect((e.title ?? "").length).toBeLessThanOrEqual(256);
        expect((e.fields ?? []).length).toBeLessThanOrEqual(25);
        for (const f of e.fields ?? []) {
          expect(f.name.length).toBeLessThanOrEqual(256);
          expect(f.value.length).toBeGreaterThan(0);
          expect(f.value.length).toBeLessThanOrEqual(1024);
        }
        total += (e.title ?? "").length + (e.description ?? "").length + (e.footer?.text ?? "").length;
        total += (e.fields ?? []).reduce((n, f) => n + f.name.length + f.value.length, 0);
      }
      expect(total).toBeLessThanOrEqual(6000);
    };
    const withinForm = async (res: Response) => {
      const { type, data } = (await res.json()) as { type: number; data: { custom_id: string; title: string; components: Array<{ label: string; description?: string; component: Record<string, any> }> } };
      expect(type).toBe(9);
      expect(data.custom_id.length).toBeLessThanOrEqual(100);
      expect(data.title.length).toBeLessThanOrEqual(45);
      expect(data.components.length).toBeLessThanOrEqual(5);
      for (const part of data.components) {
        expect(part.label.length).toBeLessThanOrEqual(45);
        expect((part.description ?? "").length).toBeLessThanOrEqual(100);
        const c = part.component;
        if (c.type === 4 && c.value !== undefined) expect([...c.value].length).toBeLessThanOrEqual(c.max_length);
      }
    };
    const dataOf = async (res: Response) => ((await res.json()) as { data: Data }).data;

    it("keeps every panel, project screen and form inside Discord's limits", async () => {
      for (const count of [0, 25, 26, 60]) {
        const v = viewWith(count);
        const pages = Math.max(1, Math.ceil(count / 25));
        for (let page = 1; page <= pages; page++) {
          const panel = panelMessage(v, page) as Data;
          withinMessage(panel);
          const all = (panel.components ?? []).flatMap((row) => row.components.map((c) => c.custom_id as string));
          expect(all.includes("cp:pick"), `${count}`).toBe(count > 0);
          expect(all.some((id) => id.startsWith("cp:page:")), `${count}`).toBe(count > 25);
        }
        for (const p of v.draft.sections.flatMap((s) => s.projects)) {
          withinMessage(projectMessage(v, p.id) as Data);
          for (const form of [textForm(p), linksForm(p), iconForm(p), untilForm(p)]) await withinForm(form);
        }
        withinMessage(settingsMessage(v) as Data);
        for (const selected of [undefined, ...v.draft.sections.map((x) => x.id)]) withinMessage(sectionsMessage(v, selected) as Data);
        for (const section of [null, ...v.draft.sections]) await withinForm(sectionForm(section));
        await withinForm(wordsForm(v.draft));
      }
      const waiting = Array.from({ length: 25 }, (_, i) => ({
        id: `k57ab2c${i}`.padEnd(32, "x"),
        name: stars(40),
        change: i % 2 === 0,
        username: stars(32),
        createdAt: 1_799_000_000,
        card: { channelId: "666666666666666666", messageId: "910000000000000001" },
      }));
      withinMessage(await dataOf(waitingMessage(waiting, 120, "111111111111111111")));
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

      // Discord panel and project view show the upvote count.
      const { view } = await t.query(internal.community.panelState, {});
      expect(view.counts).toEqual({ proj0001: 2 });
      const panel = panelMessage(view, 1) as { embeds: Array<{ description: string }> };
      expect(panel.embeds[0].description).toContain("▲ 2");
      const projMsg = projectMessage(view, "proj0001") as { embeds: Array<{ fields: Array<{ name: string; value: string }> }> };
      expect(projMsg.embeds[0].fields.find((f) => f.name === "Upvotes")?.value).toBe("2");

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
});
