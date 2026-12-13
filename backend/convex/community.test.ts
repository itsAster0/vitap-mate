// Community projects: the page rules, the public view shared with the app, the draft and live
// copies, and Publish.

import { beforeEach, describe, expect, it } from "vitest";
import vector from "../../rust/vmate-shared/vectors/community_page.json";
import { type T, setup } from "../test/kit";
import { api, internal } from "./_generated/api";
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
  setSize,
  unpublished,
} from "./lib/community";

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
    expect(publicPage(vector.stored as Page, 7, vector.now)).toEqual(vector.page);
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
    expect(await t.mutation(internal.community.publish, { revision: draftRevision })).toEqual({ ok: false });
    expect(await shownNames()).toEqual(["Project a"]);
    const now = await view();
    expect(await t.mutation(internal.community.publish, { revision: now.draftRevision })).toEqual({ ok: true });
    expect(await shownNames()).toEqual(["Newer"]);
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

  it("refuses an unknown project", async () => {
    await seedBoth(pageOf(["a"]));
    await expect(edit({ op: "hide", id: "zzz", hidden: true })).rejects.toThrow();
    await expect(edit({ op: "size", id: "zzz", size: "big" })).rejects.toThrow();
  });
});
