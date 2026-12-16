// The Community projects page: its shape, limits, text cleaning, the moves the owner makes, and
// the public view phones read. Pure: no I/O, no clock (callers pass `nowSecs`).

import { cleanHttpsUrl } from "./clientConfig";
import { badRequest } from "./errors";

export type Kind = "app" | "website" | "tool";
export type Project = {
  id: string;
  name: string;
  maker: string;
  description: string;
  kind: Kind;
  url: string;
  sourceUrl: string | null;
  size: "wide" | "card";
  color: "theme" | "icon";
  icon: string | null;
  tint: string | null;
  until: number | null;
  hidden: boolean;
  makerDiscordId: string;
};
export type SectionSort = "manual" | "popular" | "upvotes";
export type SortDir = "desc" | "asc";
export type Section = { id: string; title: string | null; sort?: SectionSort; sortDir?: SortDir; projects: Project[] };
export type Page = {
  title: string;
  showOnMore: boolean;
  apply: { open: boolean; title: string; body: string };
  topId: string | null;
  sections: Section[];
};
export type PublicProject = Omit<Project, "hidden" | "makerDiscordId"> & {
  upvotes: number;
  /** Tracked redirect URL (`/c/<id>`) opened by clients when present; `url` remains the canonical
   * destination so the app still displays and stores consent for the real project domain. */
  openUrl?: string;
  /** Tracked redirect URL (`/c/<id>/source`) for `sourceUrl`, when present. */
  sourceOpenUrl?: string;
};
export type PublicPage = {
  schema: 1;
  revision: number;
  title: string;
  showOnMore: boolean;
  apply: Page["apply"];
  top: PublicProject | null;
  sections: { id: string; title: string | null; projects: PublicProject[] }[];
};

export const MAX_PROJECTS = 60;
export const MAX_SECTIONS = 10;
export const MAX_LINE = 40;
export const MAX_DESCRIPTION = 300;
export const MAX_APPLY_LINE = 120;
export const MAX_LINK = 300;
export const MAX_REASON = 300;
/** Waiting applications per student. */
export const MAX_WAITING = 2;

export function emptyPage(): Page {
  return {
    title: "Community projects",
    showOnMore: false,
    apply: { open: false, title: "Made something?", body: "Add your project on our Discord" },
    topId: null,
    sections: [],
  };
}

export const isProjectVisible = (p: Project, nowSecs: number): boolean => !p.hidden && (p.until === null || p.until > nowSecs);

function publicProject(
  { hidden: _hidden, makerDiscordId: _maker, ...rest }: Project,
  counts?: Readonly<Record<string, number>>,
  redirectBase?: string | null,
): PublicProject {
  const raw = counts?.[rest.id] ?? 0;
  const base = redirectBase?.trim().replace(/\/+$/, "") || "";
  return {
    ...rest,
    upvotes: Number.isFinite(raw) && raw > 0 ? Math.floor(raw) : 0,
    ...(base ? { openUrl: `${base}/c/${rest.id}` } : {}),
    ...(base && rest.sourceUrl !== null ? { sourceOpenUrl: `${base}/c/${rest.id}/source` } : {}),
  };
}

/** What phones read: no hidden or ended projects, no empty sections, no Discord ids, and the top
 * project lifted out of its section so it shows once. Sections with `sort === "popular"` are
 * ordered by `clickRanks` (with manual order as the deterministic tie-breaker). */
export function publicPage(
  page: Page,
  revision: number,
  nowSecs: number,
  counts?: Readonly<Record<string, number>>,
  redirectBase?: string | null,
  clickRanks?: ReadonlyArray<string>,
): PublicPage {
  const shown = page.sections.flatMap((s) => s.projects).filter((p) => isProjectVisible(p, nowSecs));
  const top = shown.find((p) => p.id === page.topId);
  const rankMap = clickRanks && clickRanks.length > 0 ? new Map(clickRanks.map((id, idx) => [id, idx])) : null;
  return {
    schema: 1,
    revision,
    title: page.title,
    showOnMore: page.showOnMore,
    apply: page.apply,
    top: top ? publicProject(top, counts, redirectBase) : null,
    sections: page.sections
      .map((s) => {
        const visible = s.projects.filter((p) => p !== top && isProjectVisible(p, nowSecs));
        const dir: SortDir = s.sortDir === "asc" ? "asc" : "desc";
        let ordered = visible;
        if (s.sort === "popular" && rankMap) {
          const totalRanked = rankMap.size;
          ordered = visible
            .map((p, idx) => {
              const r = rankMap.get(p.id);
              const key =
                dir === "asc"
                  ? r === undefined
                    ? -1
                    : totalRanked - 1 - r
                  : r === undefined
                    ? Number.POSITIVE_INFINITY
                    : r;
              return { p, idx, key };
            })
            .sort((a, b) => a.key - b.key || a.idx - b.idx)
            .map((x) => x.p);
        } else if (s.sort === "upvotes") {
          const voteOf = (id: string) => {
            const raw = counts?.[id] ?? 0;
            return Number.isFinite(raw) && raw > 0 ? Math.floor(raw) : 0;
          };
          ordered = visible
            .map((p, idx) => ({ p, idx, v: voteOf(p.id) }))
            .sort((a, b) => (dir === "asc" ? a.v - b.v : b.v - a.v) || a.idx - b.idx)
            .map((x) => x.p);
        }
        return {
          id: s.id,
          title: s.title,
          projects: ordered.map((p) => publicProject(p, counts, redirectBase)),
        };
      })
      .filter((s) => s.projects.length > 0),
  };
}

export function findProject(page: Page, id: string): { section: number; index: number; project: Project } | null {
  for (const [section, s] of page.sections.entries()) {
    const index = s.projects.findIndex((p) => p.id === id);
    if (index >= 0) return { section, index, project: s.projects[index] };
  }
  return null;
}

function mustFind(page: Page, id: string) {
  return findProject(page, id) ?? badRequest("That project is no longer on the page.");
}

function sectionIndex(page: Page, id: string): number {
  const i = page.sections.findIndex((s) => s.id === id);
  return i >= 0 ? i : badRequest("That section is no longer on the page.");
}

const mapProjects = (page: Page, fn: (projects: Project[], section: Section) => Project[]): Page => ({
  ...page,
  sections: page.sections.map((s) => ({ ...s, projects: fn(s.projects, s) })),
});

export function addProject(page: Page, project: Project): Page {
  if (page.sections.flatMap((s) => s.projects).length >= MAX_PROJECTS) badRequest(`The page holds at most ${MAX_PROJECTS} projects.`);
  if (findProject(page, project.id)) badRequest("That project id is taken.");
  const sections = page.sections.length > 0 ? page.sections : [{ id: "main", title: null, projects: [] }];
  const last = sections.length - 1;
  return { ...page, sections: sections.map((s, i) => (i === last ? { ...s, projects: [...s.projects, project] } : s)) };
}

export type ProjectPatch = Partial<Omit<Project, "id">>;

/** Text and links in a patch are cleaned here, so every caller is held to the same rules. */
export function patchProject(page: Page, id: string, patch: ProjectPatch): Page {
  mustFind(page, id);
  const clean: ProjectPatch = { ...patch };
  if (patch.name !== undefined) clean.name = cleanLine(patch.name, MAX_LINE, "name");
  if (patch.maker !== undefined) clean.maker = cleanLine(patch.maker, MAX_LINE, "maker");
  if (patch.description !== undefined) clean.description = cleanDescription(patch.description);
  if (patch.url !== undefined) clean.url = cleanLink(patch.url);
  if (patch.sourceUrl !== undefined && patch.sourceUrl !== null) clean.sourceUrl = cleanLink(patch.sourceUrl);
  if (patch.until != null && !Number.isSafeInteger(patch.until)) badRequest("until must be a unix time in seconds.");
  return mapProjects(page, (projects) => projects.map((p) => (p.id === id ? { ...p, ...clean } : p)));
}

export function removeProject(page: Page, id: string): Page {
  mustFind(page, id);
  return { ...mapProjects(page, (projects) => projects.filter((p) => p.id !== id)), topId: page.topId === id ? null : page.topId };
}

/** One place up or down. Past the end of a section it goes to the other side of the neighbouring
 * section; at the very ends nothing changes. */
export function moveProject(page: Page, id: string, by: -1 | 1): Page {
  const { section, index, project } = mustFind(page, id);
  const target = index + by;
  const here = page.sections[section].projects;
  if (target >= 0 && target < here.length) {
    const projects = [...here];
    [projects[index], projects[target]] = [projects[target], projects[index]];
    return { ...page, sections: page.sections.map((s, i) => (i === section ? { ...s, projects } : s)) };
  }
  const next = section + by;
  if (next < 0 || next >= page.sections.length) return page;
  return {
    ...page,
    sections: page.sections.map((s, i) => {
      if (i === section) return { ...s, projects: here.filter((p) => p.id !== id) };
      if (i === next) return { ...s, projects: by === 1 ? [project, ...s.projects] : [...s.projects, project] };
      return s;
    }),
  };
}

/** To the end of the chosen section. */
export function moveToSection(page: Page, id: string, sectionId: string): Page {
  const { section, project } = mustFind(page, id);
  const to = sectionIndex(page, sectionId);
  if (to === section) return page;
  return mapProjects(page, (projects, s) => (s.id === sectionId ? [...projects, project] : projects.filter((p) => p.id !== id)));
}

/** "big" makes it the top project and leaves it where it is; any other size ends that. */
export function setSize(page: Page, id: string, size: "big" | "wide" | "card"): Page {
  mustFind(page, id);
  if (size === "big") return { ...page, topId: id };
  const resized = mapProjects(page, (projects) => projects.map((p) => (p.id === id ? { ...p, size } : p)));
  return { ...resized, topId: page.topId === id ? null : page.topId };
}

const cleanSectionTitle = (title: string | null): string | null => {
  if (title === null || title.trim() === "") return null;
  return cleanLine(title, MAX_LINE, "section title");
};

export function addSection(page: Page, id: string, title: string | null): Page {
  if (page.sections.length >= MAX_SECTIONS) badRequest(`The page holds at most ${MAX_SECTIONS} sections.`);
  if (page.sections.some((s) => s.id === id)) badRequest("That section id is taken.");
  return { ...page, sections: [...page.sections, { id, title: cleanSectionTitle(title), projects: [] }] };
}

export function renameSection(page: Page, id: string, title: string | null): Page {
  sectionIndex(page, id);
  const clean = cleanSectionTitle(title);
  return { ...page, sections: page.sections.map((s) => (s.id === id ? { ...s, title: clean } : s)) };
}

export function setSectionSort(page: Page, id: string, sort: SectionSort, sortDir: SortDir = "desc"): Page {
  sectionIndex(page, id);
  return {
    ...page,
    sections: page.sections.map((s) => {
      if (s.id !== id) return s;
      const { sort: _prevSort, sortDir: _prevDir, ...rest } = s;
      if (sort === "manual") return rest;
      return sortDir === "asc" ? { ...rest, sort, sortDir: "asc" } : { ...rest, sort };
    }),
  };
}

export function moveSection(page: Page, id: string, by: -1 | 1): Page {
  const i = sectionIndex(page, id);
  const j = i + by;
  if (j < 0 || j >= page.sections.length) return page;
  const sections = [...page.sections];
  [sections[i], sections[j]] = [sections[j], sections[i]];
  return { ...page, sections };
}

/** Its projects go to the end of the section above; for the first, to the start of the one below,
 * so the order students see stays the same. */
export function removeSection(page: Page, id: string): Page {
  const i = sectionIndex(page, id);
  if (page.sections.length === 1) badRequest("The last section can't be removed.");
  const to = i === 0 ? 1 : i - 1;
  const moved = page.sections[i].projects;
  return {
    ...page,
    sections: page.sections.flatMap((s, k) => (k === i ? [] : k === to ? [{ ...s, projects: i === 0 ? [...moved, ...s.projects] : [...s.projects, ...moved] }] : [s])),
  };
}

/** One short line per difference between the draft and what phones see. */
export function unpublished(draft: Page, live: Page): string[] {
  const lines: string[] = [];
  const flat = (p: Page) => p.sections.flatMap((s) => s.projects.map((project) => ({ project, section: s.id })));
  const d = flat(draft);
  const l = flat(live);
  const liveById = new Map(l.map((x) => [x.project.id, x]));
  const draftIds = new Set(d.map((x) => x.project.id));
  // Place = section plus the project before it among those on both pages, so adding or removing
  // one project doesn't make every project after it look moved.
  const place = (list: typeof d, other: Set<string>) => {
    const out = new Map<string, string>();
    let prev = "";
    for (const { project, section } of list) {
      if (!other.has(project.id)) continue;
      out.set(project.id, `${section}|${prev}`);
      prev = project.id;
    }
    return out;
  };
  const draftPlace = place(d, new Set(liveById.keys()));
  const livePlace = place(l, draftIds);
  for (const { project } of d) {
    const was = liveById.get(project.id)?.project;
    if (!was) {
      lines.push(`Added ${project.name}`);
      continue;
    }
    if (was.name !== project.name) lines.push(`Renamed ${was.name} to ${project.name}`);
    if (draftPlace.get(project.id) !== livePlace.get(project.id)) lines.push(`Moved ${project.name}`);
    const { name: _a, ...a } = was;
    const { name: _b, ...b } = project;
    if (JSON.stringify(a) !== JSON.stringify(b)) lines.push(`Changed ${project.name}`);
  }
  for (const { project } of l) if (!draftIds.has(project.id)) lines.push(`Removed ${project.name}`);

  const liveSections = new Map(live.sections.map((s) => [s.id, s]));
  for (const s of draft.sections) {
    const was = liveSections.get(s.id);
    if (!was) {
      lines.push(`Added section ${s.title ?? "(untitled)"}`);
    } else {
      if (was.title !== s.title) lines.push(`Renamed section ${was.title ?? "(untitled)"} to ${s.title ?? "(untitled)"}`);
      if ((was.sort ?? "manual") !== (s.sort ?? "manual") || (was.sortDir ?? "desc") !== (s.sortDir ?? "desc")) {
        const mode = s.sort ?? "manual";
        const dir = mode === "manual" ? "" : ` (${s.sortDir ?? "desc"})`;
        lines.push(`Set section ${s.title ?? "(untitled)"} order to ${mode}${dir}`);
      }
    }
  }
  const draftSections = new Set(draft.sections.map((s) => s.id));
  for (const s of live.sections) if (!draftSections.has(s.id)) lines.push(`Removed section ${s.title ?? "(untitled)"}`);
  const common = (p: Page, other: Set<string>) => p.sections.filter((s) => other.has(s.id)).map((s) => s.id).join(",");
  if (common(draft, new Set(liveSections.keys())) !== common(live, draftSections)) lines.push("Moved sections");

  if (draft.title !== live.title) lines.push("Changed the page title");
  if (JSON.stringify(draft.apply) !== JSON.stringify(live.apply)) lines.push("Changed the apply words");
  if (draft.topId !== live.topId) lines.push("Changed the big project");
  if (draft.showOnMore !== live.showOnMore) lines.push("Changed the card on the More page");
  return lines;
}

// Dates. A project's `until` is the last second of a day in India (UTC+5:30), where students are.

const INDIA_SECS = 19_800;
const DAY_SECS = 86_400;
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** The day in India that `secs` falls on. */
export function indiaDate(secs: number): { year: number; month: number; day: number; label: string } {
  const d = new Date((secs + INDIA_SECS) * 1000);
  const [year, month, day] = [d.getUTCFullYear(), d.getUTCMonth() + 1, d.getUTCDate()];
  return { year, month, day, label: `${day} ${MONTHS[month - 1]}` };
}

/** 23:59:59 India time on the day typed as `31/01/2027` or `2027-01-31`; null when blank. A day
 * that has passed, doesn't exist or is more than a year ahead is refused. */
export function endOfDayIndia(text: string, nowSecs: number): number | null {
  const typed = text.trim();
  if (typed === "") return null;
  const dmy = /^(\d{1,2})\/(\d{1,2})\/(\d{4})$/.exec(typed);
  const ymd = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(typed);
  const [year, month, day] = dmy ? [dmy[3], dmy[2], dmy[1]].map(Number) : ymd ? [ymd[1], ymd[2], ymd[3]].map(Number) : [];
  if (year === undefined) return badRequest("Type the date as 31/01/2027 or 2027-01-31.");
  const start = new Date(Date.UTC(year, month - 1, day));
  if (start.getUTCFullYear() !== year || start.getUTCMonth() !== month - 1 || start.getUTCDate() !== day) return badRequest("That date doesn't exist.");
  const end = start.getTime() / 1000 + DAY_SECS - 1 - INDIA_SECS;
  if (end <= nowSecs) return badRequest("That date has passed.");
  if (end > nowSecs + 366 * DAY_SECS) return badRequest("Choose a date within a year.");
  return end;
}

// Text-direction overrides and isolates, which can make a name read backwards or hide text.
const DIRECTION = /[؜‎‏‪-‮⁦-⁩]/gu;
const CONTROL = /\p{Cc}/gu;

function checkLength(text: string, max: number, what: string): string {
  if (text === "") return badRequest(`${what} is required.`);
  if ([...text].length > max) return badRequest(`${what} must be at most ${max} characters.`);
  return text;
}

/** One required line: line breaks and runs of spaces become one space; control and direction
 * characters go; joiners inside emoji stay. */
export function cleanLine(raw: string, max: number, what: string): string {
  const text = raw.replace(/\s+/gu, " ").replace(CONTROL, "").replace(DIRECTION, "").replace(/ {2,}/g, " ").trim();
  return checkLength(text, max, what);
}

/** Like `cleanLine`, but single line breaks stay. */
export function cleanDescription(raw: string): string {
  const text = raw
    .replace(/\r\n?/g, "\n")
    .replace(CONTROL, (c) => (c === "\n" ? c : c === "\t" ? " " : ""))
    .replace(DIRECTION, "")
    .split("\n")
    .map((line) => line.replace(/[^\S\n]+/gu, " ").trim())
    .filter((line) => line !== "")
    .join("\n");
  return checkLength(text, MAX_DESCRIPTION, "description");
}

/** Said to students for any link that can't be used; `cleanHttpsUrl`'s own words are technical. */
export const LINK_PROBLEM = "Use a secure link, like the one in your browser's address bar.";

/** A link in its stored form. A missing `https://` is added; `http://` is refused. */
export function cleanLink(raw: string): string {
  const text = raw.trim();
  let url: string;
  try {
    url = cleanHttpsUrl(/^[a-z][a-z0-9+.-]*:\/\//iu.test(text) ? text : `https://${text}`, "link");
  } catch {
    return badRequest(LINK_PROBLEM);
  }
  if ([...url].length > MAX_LINK) badRequest(`link must be at most ${MAX_LINK} characters.`);
  return url;
}

const MULTI_PROJECT_HOSTS = new Set([
  "github.com",
  "gitlab.com",
  "bitbucket.org",
  "play.google.com",
  "apps.apple.com",
  "chromewebstore.google.com",
  "addons.mozilla.org",
  "npmjs.com",
  "www.npmjs.com",
  "pypi.org",
  "huggingface.co",
  "t.me",
  "discord.gg",
  "linktr.ee",
]);
const MULTI_PROJECT_SUFFIXES = [".github.io", ".gitlab.io", ".notion.site"];

export function normalizeProjectName(name: string): string {
  return name.trim().replace(/\s+/gu, " ").toLowerCase();
}

/** Canonical form of an https URL for duplicate detection: lowercase host, default port dropped,
 * trailing slashes stripped, `utm_*` query params and fragment removed. */
export function normalizeProjectUrl(raw: string): string {
  try {
    const u = new URL(raw);
    const host = u.hostname.toLowerCase();
    const port = u.port && u.port !== "443" ? `:${u.port}` : "";
    const pathname = u.pathname.replace(/\/+$/u, "");
    const params = [...u.searchParams.entries()]
      .filter(([k]) => !k.toLowerCase().startsWith("utm_"))
      .sort(([a], [b]) => a.localeCompare(b));
    const search = params.length > 0 ? `?${new URLSearchParams(params).toString()}` : "";
    return `${u.protocol}//${host}${port}${pathname}${search}`;
  } catch {
    return raw.trim().toLowerCase().replace(/\/+$/u, "");
  }
}

/** Host key for single-project origins (e.g. `<app>.vercel.app`), or null for shared multi-project
 * hosts like `github.com` or `*.github.io` where path distinguishes unrelated projects. */
export function projectOriginKey(raw: string): string | null {
  try {
    const host = new URL(raw).hostname.toLowerCase();
    if (MULTI_PROJECT_HOSTS.has(host)) return null;
    if (MULTI_PROJECT_SUFFIXES.some((s) => host.endsWith(s))) return null;
    return host;
  } catch {
    return null;
  }
}

export type DuplicateCandidate = {
  id?: string;
  name: string;
  url: string;
  discordUserId: string;
  status: "live" | "draft" | "pending";
};

/** Checks whether a new project submission duplicates an existing live, draft, or pending project.
 * Returns a student-facing refusal message, or null when allowed. */
export function findDuplicateNewProject(
  candidate: { name: string; url: string; discordUserId: string },
  existing: ReadonlyArray<DuplicateCandidate>,
): string | null {
  const normUrl = normalizeProjectUrl(candidate.url);
  const normName = normalizeProjectName(candidate.name);
  const origin = projectOriginKey(candidate.url);

  for (const other of existing) {
    if (normalizeProjectUrl(other.url) === normUrl) {
      if (other.discordUserId === candidate.discordUserId) {
        return other.status === "live"
          ? `You already have ${other.name} listed with that link. Pick Change ${other.name} in /project to update it.`
          : `You already have ${other.name} waiting with that link.`;
      }
      return "A project with that link is already listed or waiting for review.";
    }
  }
  for (const other of existing) {
    if (other.discordUserId !== candidate.discordUserId) continue;
    if (normalizeProjectName(other.name) === normName) {
      return other.status === "live"
        ? `You already have ${other.name} on the page. Pick Change ${other.name} in /project to update it.`
        : `You already have ${other.name} waiting for review.`;
    }
    if (origin !== null && projectOriginKey(other.url) === origin) {
      return other.status === "live"
        ? `You already have ${other.name} on ${origin}. Pick Change ${other.name} in /project to update it.`
        : `You already have ${other.name} waiting on ${origin}.`;
    }
  }
  return null;
}

/** Checks whether changing a project's link would collide with another project's exact link. */
export function findDuplicateEditUrl(
  projectId: string,
  nextUrl: string,
  existing: ReadonlyArray<DuplicateCandidate>,
): string | null {
  const normUrl = normalizeProjectUrl(nextUrl);
  for (const other of existing) {
    if (other.id === projectId) continue;
    if (normalizeProjectUrl(other.url) === normUrl) {
      return "Another project already uses that link.";
    }
  }
  return null;
}

/** Daily click rows are kept for 90 days; totals stay for the lifetime of the project. */
export const CLICK_KEEP_DAYS = 90;
/** Recent click window weighted 3x in popularity ranking (`score = recent14d * 3 + lifetime`). */
export const POPULAR_RECENT_DAYS = 14;

/** Computes ranked project IDs for auto-ordered `"popular"` sections from lifetime totals and
 * recent daily rows. Projects with 0 clicks are omitted so they keep their manual order. */
export function rankProjectsByClicks(
  totals: ReadonlyArray<{ projectId: string; clicks: number; sourceClicks: number }>,
  recentDaily: ReadonlyArray<{ projectId: string; clicks: number; sourceClicks: number }>,
  eligibleIds?: ReadonlySet<string>,
): string[] {
  const lifetime = new Map<string, number>();
  for (const r of totals) {
    if (eligibleIds && !eligibleIds.has(r.projectId)) continue;
    const sum = r.clicks + r.sourceClicks;
    if (sum > 0) lifetime.set(r.projectId, sum);
  }
  const recent = new Map<string, number>();
  for (const r of recentDaily) {
    if (eligibleIds && !eligibleIds.has(r.projectId)) continue;
    const sum = r.clicks + r.sourceClicks;
    if (sum > 0) recent.set(r.projectId, (recent.get(r.projectId) ?? 0) + sum);
  }
  const ids = new Set<string>([...lifetime.keys(), ...recent.keys()]);
  return [...ids].sort((a, b) => {
    const recA = recent.get(a) ?? 0;
    const recB = recent.get(b) ?? 0;
    const lifeA = lifetime.get(a) ?? 0;
    const lifeB = lifetime.get(b) ?? 0;
    const scoreDiff = recB * 3 + lifeB - (recA * 3 + lifeA);
    if (scoreDiff !== 0) return scoreDiff;
    if (recB !== recA) return recB - recA;
    if (lifeB !== lifeA) return lifeB - lifeA;
    return a.localeCompare(b);
  });
}

/** Formats `unixSecs` as an IST (`UTC+5:30`) calendar date `YYYY-MM-DD`. */
export function istDay(unixSecs: number): string {
  const d = new Date((unixSecs + INDIA_SECS) * 1000);
  const y = d.getUTCFullYear();
  const m = String(d.getUTCMonth() + 1).padStart(2, "0");
  const day = String(d.getUTCDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

/** Appends `utm_source=vitap_mate` and `utm_medium=community` when not already set by the maker,
 * preserving existing query parameters and URL fragment. */
export function appendUtm(rawUrl: string): string {
  const parsed = new URL(rawUrl);
  if (!parsed.searchParams.has("utm_source")) parsed.searchParams.set("utm_source", "vitap_mate");
  if (!parsed.searchParams.has("utm_medium")) parsed.searchParams.set("utm_medium", "community");
  return parsed.toString();
}

const BOT_UA = /bot\b|crawler|spider|preview|discordbot|whatsapp|telegrambot|twitterbot|slackbot|facebookexternalhit|linkedinbot|applebot|googlebot|bingbot|duckduckbot|yandex|baiduspider|headlesschrome|lighthouse/i;

/** True for HEAD probes, browser prefetches, and known link-preview bots (still redirected, never counted). */
export function isBotOrPrefetch(method: string, headers: Headers): boolean {
  if (method.toUpperCase() === "HEAD") return true;
  const purpose = `${headers.get("sec-purpose") ?? ""} ${headers.get("purpose") ?? ""}`.toLowerCase();
  if (purpose.includes("prefetch") || purpose.includes("preview") || purpose.includes("prerender")) return true;
  const ua = headers.get("user-agent") ?? "";
  return ua.trim() !== "" && BOT_UA.test(ua);
}
