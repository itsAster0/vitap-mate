// Pure parser, validator, and multi-target formatter for root `CHANGELOG.md`.
// One source of truth feeds:
//   - `app/module.yaml` (versionName / versionCode)
//   - `fastlane/metadata/android/en-GB/changelogs/<code>.txt` (<= 500 Unicode codepoints)
//   - `fastlane/priorities.json` (in-app update priority 0..5)
//   - `backend/guides/updates.json` (`releases` array; `features` stays manual)
//   - GitHub Release markdown & Convex `/internal/releases/register` payload

export type SectionTitle = "New" | "Improved" | "Fixed";

export const SECTION_TITLES: readonly SectionTitle[] = ["New", "Improved", "Fixed"];
export const DEFAULT_UPDATE_PRIORITY = 2;
export const PLAY_CHANGELOG_MAX_CHARS = 500;

export type ChangelogItem = {
  text: string;
  since?: number;
};

export type ChangelogSection = {
  title: SectionTitle;
  items: ChangelogItem[];
};

export type ReleaseEntry = {
  version: string;
  code: number;
  priority: number;
  date: string | null;
  summary: string;
  sections: ChangelogSection[];
  play: string | null;
};

export type ParsedChangelog = {
  header: string;
  unreleased: ChangelogSection[];
  releases: ReleaseEntry[];
};

export type UpdatesJsonItem = string | { text: string; since: number };
export type UpdatesJsonRelease = {
  version: string;
  code: number;
  summary: string;
  sections: Array<{ title: SectionTitle; items: UpdatesJsonItem[] }>;
};

const SECTION_SET = new Set<string>(SECTION_TITLES);
const SINCE_RE = /\s*<!--\s*since:\s*(\d+)\s*-->\s*$/;
const META_RE = /^<!--\s*release:\s*(.+?)\s*-->$/;
const RELEASE_HEADING_RE = /^##\s+\[([^\]]+)\](?:\s*-\s*(\d{4}-\d{2}-\d{2}))?\s*$/;

/** Counts Unicode codepoints (matching `wc -m` and Play Console's 500-char limit). */
export function charCount(text: string): number {
  return [...text].length;
}

const DATE_RE = /^(\d{4})-(\d{2})-(\d{2})$/;

function parseDateParts(date: string): { year: number; yy: number; month: number; day: number } {
  const m = DATE_RE.exec(date.trim());
  if (!m) throw new Error(`date must be YYYY-MM-DD, got "${date}"`);
  const year = Number(m[1]);
  const month = Number(m[2]);
  const day = Number(m[3]);
  if (year < 2026 || year > 2099 || month < 1 || month > 12 || day < 1 || day > 31) {
    throw new Error(`date "${date}" is out of range for YYMMDDbb`);
  }
  return { year, yy: year % 100, month, day };
}

/** Validates a 3-part integer version compatible with both Android and Apple App Store
 * (`MARKETING_VERSION` forbids leading zeros like `26.01.1`). */
export function validateVersionName(version: string): string {
  const clean = version.trim();
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(clean)) {
    throw new Error(`version must be three dot-separated integers without leading zeros (e.g. 26.12.1), got "${version}"`);
  }
  return clean;
}

/** Auto-generates the next CalVer `YY.M.N` version for `date` (e.g. `26.12.1`, `26.12.2`, `27.1.1`). */
export function computeNextVersion(date: string, existingVersions: Iterable<string>): string {
  const { yy, month } = parseDateParts(date);
  const prefix = `${yy}.${month}.`;
  let maxN = 0;
  for (const v of existingVersions) {
    if (!v.startsWith(prefix)) continue;
    const rest = v.slice(prefix.length);
    if (/^[1-9]\d*$/.test(rest)) {
      maxN = Math.max(maxN, Number(rest));
    }
  }
  return `${prefix}${maxN + 1}`;
}

/** Computes a strictly increasing `YYMMDDbb` versionCode (e.g. `2026-12-13` -> `26121301`),
 * bumping `bb` (`01..99`) past any used code and above the highest existing code. */
export function computeVersionCode(date: string, existingCodes: Iterable<number>): number {
  const { yy, month, day } = parseDateParts(date);
  const used = new Set<number>();
  let maxUsed = 0;
  for (const c of existingCodes) {
    used.add(c);
    if (c > maxUsed) maxUsed = c;
  }
  const base = yy * 1_000_000 + month * 10_000 + day * 100;
  for (let build = 1; build <= 99; build++) {
    const candidate = base + build;
    if (!used.has(candidate) && candidate > maxUsed) return candidate;
  }
  throw new Error(`no unused YYMMDDbb code for ${date} (${base + 1}..${base + 99}) above ${maxUsed}; pass --code explicitly`);
}

function parseMetaLine(line: string, version: string): { code: number; priority: number } {
  const m = META_RE.exec(line.trim());
  if (!m) throw new Error(`release [${version}] is missing <!-- release: code=... --> metadata`);
  const pairs = new Map<string, string>();
  for (const token of m[1].trim().split(/\s+/)) {
    const eq = token.indexOf("=");
    if (eq <= 0) throw new Error(`malformed release metadata token "${token}" in [${version}]`);
    pairs.set(token.slice(0, eq), token.slice(eq + 1));
  }
  const code = Number(pairs.get("code"));
  if (!Number.isInteger(code) || code < 1) {
    throw new Error(`invalid code in release [${version}] metadata`);
  }
  const priorityRaw = pairs.get("priority");
  const priority = priorityRaw === undefined ? DEFAULT_UPDATE_PRIORITY : Number(priorityRaw);
  if (!Number.isInteger(priority) || priority < 0 || priority > 5) {
    throw new Error(`invalid priority "${priorityRaw}" in release [${version}] (must be 0..5)`);
  }
  return { code, priority };
}

function parseBullet(raw: string): ChangelogItem {
  const sinceMatch = SINCE_RE.exec(raw);
  if (!sinceMatch) return { text: raw.trim() };
  const text = raw.slice(0, sinceMatch.index).trim();
  const since = Number(sinceMatch[1]);
  return { text, since };
}

function parseSections(lines: string[], context: string): {
  summary: string;
  sections: ChangelogSection[];
  play: string | null;
} {
  const summaryLines: string[] = [];
  const playLines: string[] = [];
  const sections: ChangelogSection[] = [];
  let current: SectionTitle | "Play" | null = null;

  for (const rawLine of lines) {
    const trimmed = rawLine.trim();
    if (trimmed.startsWith("### ")) {
      const heading = trimmed.slice(4).trim();
      if (heading === "Play") {
        current = "Play";
      } else if (SECTION_SET.has(heading)) {
        const title = heading as SectionTitle;
        current = title;
        if (!sections.some((s) => s.title === title)) {
          sections.push({ title, items: [] });
        }
      } else {
        throw new Error(`unknown subsection "### ${heading}" in ${context}`);
      }
      continue;
    }

    if (current === null) {
      if (trimmed.startsWith(">")) {
        summaryLines.push(trimmed.replace(/^>\s?/, ""));
      } else if (trimmed.length > 0) {
        throw new Error(`unexpected line before section heading in ${context}: "${trimmed}"`);
      }
      continue;
    }

    if (current === "Play") {
      playLines.push(rawLine);
      continue;
    }

    if (trimmed.startsWith("- ")) {
      const sec = sections.find((s) => s.title === current)!;
      sec.items.push(parseBullet(trimmed.slice(2)));
    } else if (trimmed.length > 0) {
      throw new Error(`expected "- " bullet under ### ${current} in ${context}, got "${trimmed}"`);
    }
  }

  const nonEmptySections = sections.filter((s) => s.items.length > 0);
  const playText = playLines.join("\n").trim();
  return {
    summary: summaryLines.join(" ").trim(),
    sections: nonEmptySections,
    play: playText.length > 0 ? playText : null,
  };
}

/** Parses root `CHANGELOG.md` into its header, `[Unreleased]` sections, and released entries. */
export function parseChangelog(markdown: string): ParsedChangelog {
  const lines = markdown.replace(/\r\n/g, "\n").split("\n");
  const blocks: Array<{ heading: string; date: string | null; startLine: number; body: string[] }> = [];
  let headerLines: string[] = [];
  let active: { heading: string; date: string | null; startLine: number; body: string[] } | null = null;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line.startsWith("## ")) {
      const m = RELEASE_HEADING_RE.exec(line);
      if (!m) throw new Error(`malformed ## heading on line ${i + 1}: "${line}"`);
      active = { heading: m[1].trim(), date: m[2] ?? null, startLine: i + 1, body: [] };
      blocks.push(active);
    } else if (active) {
      active.body.push(line);
    } else {
      headerLines.push(line);
    }
  }

  let unreleased: ChangelogSection[] = [];
  const releases: ReleaseEntry[] = [];
  const seenVersions = new Set<string>();
  const seenCodes = new Set<number>();

  for (const block of blocks) {
    if (block.heading.toLowerCase() === "unreleased") {
      const parsed = parseSections(block.body, "[Unreleased]");
      unreleased = parsed.sections;
      continue;
    }
    const firstNonEmptyIdx = block.body.findIndex((l) => l.trim().length > 0);
    if (firstNonEmptyIdx === -1) {
      throw new Error(`release [${block.heading}] has an empty body`);
    }
    const { code, priority } = parseMetaLine(block.body[firstNonEmptyIdx], block.heading);
    if (seenVersions.has(block.heading)) throw new Error(`duplicate release version [${block.heading}]`);
    if (seenCodes.has(code)) throw new Error(`duplicate release code ${code}`);
    seenVersions.add(block.heading);
    seenCodes.add(code);

    const rest = block.body.slice(firstNonEmptyIdx + 1);
    const { summary, sections, play } = parseSections(rest, `[${block.heading}]`);
    if (!summary) throw new Error(`release [${block.heading}] is missing a "> summary" line`);
    if (sections.length === 0) throw new Error(`release [${block.heading}] must have at least one bullet`);
    releases.push({
      version: block.heading,
      code,
      priority,
      date: block.date,
      summary,
      sections,
      play,
    });
  }

  return {
    header: headerLines.join("\n").trimEnd(),
    unreleased,
    releases,
  };
}

function formatItem(item: ChangelogItem): string {
  return item.since !== undefined ? `- ${item.text} <!-- since: ${item.since} -->` : `- ${item.text}`;
}

function formatSectionsBlock(sections: ChangelogSection[], includeEmptyDefaults = false): string[] {
  const out: string[] = [];
  const byTitle = new Map(sections.map((s) => [s.title, s.items]));
  const titles = includeEmptyDefaults
    ? SECTION_TITLES
    : SECTION_TITLES.filter((t) => (byTitle.get(t)?.length ?? 0) > 0);
  for (const title of titles) {
    out.push(`### ${title}`);
    const items = byTitle.get(title) ?? [];
    for (const item of items) out.push(formatItem(item));
    out.push("");
  }
  return out;
}

/** Renders a parsed changelog back to canonical `CHANGELOG.md` text. */
export function renderChangelog(doc: ParsedChangelog): string {
  const lines: string[] = [];
  if (doc.header) {
    lines.push(doc.header, "");
  }
  lines.push("## [Unreleased]", "");
  lines.push(...formatSectionsBlock(doc.unreleased, true));

  for (const rel of doc.releases) {
    lines.push(rel.date ? `## [${rel.version}] - ${rel.date}` : `## [${rel.version}]`);
    lines.push(`<!-- release: code=${rel.code} priority=${rel.priority} -->`, "");
    lines.push(`> ${rel.summary}`, "");
    lines.push(...formatSectionsBlock(rel.sections, false));
    if (rel.play) {
      lines.push("### Play", rel.play, "");
    }
  }
  return `${lines.join("\n").trimEnd()}\n`;
}

/** Converts a `ReleaseEntry` into the exact shape stored in `backend/guides/updates.json`. */
export function toUpdatesRelease(entry: ReleaseEntry): UpdatesJsonRelease {
  return {
    version: entry.version,
    code: entry.code,
    summary: entry.summary,
    sections: entry.sections.map((s) => ({
      title: s.title,
      items: s.items.map((item) => (item.since !== undefined ? { text: item.text, since: item.since } : item.text)),
    })),
  };
}

/** Builds the Play Store `changelogs/<code>.txt` body and validates its 500-char limit. */
export function formatPlayNotes(entry: ReleaseEntry): string {
  const raw = entry.play
    ? entry.play.trim()
    : entry.sections
        .flatMap((s) => s.items)
        .map((i) => `• ${i.text}`)
        .join("\n");
  const count = charCount(raw);
  if (count === 0) throw new Error(`Play changelog for ${entry.version} (${entry.code}) is empty`);
  if (count > PLAY_CHANGELOG_MAX_CHARS) {
    throw new Error(
      `Play changelog for ${entry.version} (${entry.code}) is ${count} chars (max ${PLAY_CHANGELOG_MAX_CHARS}); add or shorten ### Play in CHANGELOG.md`,
    );
  }
  return `${raw}\n`;
}

/** Formats Markdown body for a GitHub Release. */
export function toGithubReleaseBody(entry: ReleaseEntry): string {
  const lines: string[] = [entry.summary, ""];
  for (const sec of entry.sections) {
    lines.push(`## ${sec.title}`, "");
    for (const item of sec.items) lines.push(`- ${item.text}`);
    lines.push("");
  }
  lines.push(`---`, `Build \`${entry.code}\``);
  return `${lines.join("\n").trimEnd()}\n`;
}

/** Payload sent to Convex `POST /internal/releases/register`. */
export function toConvexRegisterPayload(
  entry: ReleaseEntry,
  opts?: { track?: string; githubReleaseId?: number; githubReleaseUrl?: string },
) {
  return {
    versionCode: entry.code,
    versionName: entry.version,
    track: opts?.track ?? "production",
    summary: entry.summary,
    sections: entry.sections.map((s) => ({
      title: s.title,
      items: s.items.map((i) => i.text),
    })),
    ...(opts?.githubReleaseId !== undefined ? { githubReleaseId: opts.githubReleaseId } : {}),
    ...(opts?.githubReleaseUrl ? { githubReleaseUrl: opts.githubReleaseUrl } : {}),
  };
}

/** Promotes `[Unreleased]` into a new release at the top of `doc.releases`. */
export function promoteUnreleased(
  doc: ParsedChangelog,
  opts: {
    version: string;
    code: number;
    priority: number;
    date: string;
    summary?: string;
    play?: string | null;
    allowEmpty?: boolean;
  },
): { doc: ParsedChangelog; entry: ReleaseEntry } {
  if (doc.releases.some((r) => r.version === opts.version)) {
    throw new Error(`version ${opts.version} already exists in CHANGELOG.md`);
  }
  if (doc.releases.some((r) => r.code === opts.code)) {
    throw new Error(`versionCode ${opts.code} already exists in CHANGELOG.md`);
  }
  const sections = doc.unreleased.filter((s) => s.items.length > 0);
  if (sections.length === 0 && !opts.allowEmpty) {
    throw new Error("CHANGELOG.md [Unreleased] has no bullets; add user-facing items (or run `mise run notes --append`) first");
  }
  const finalSections: ChangelogSection[] =
    sections.length > 0 ? sections : [{ title: "Improved", items: [{ text: "Maintenance and reliability improvements." }] }];

  const firstItems = finalSections.flatMap((s) => s.items.map((i) => i.text));
  const autoSummary = opts.summary?.trim() || `${opts.version}: ${firstItems.slice(0, 2).join(" ")}`;
  const entry: ReleaseEntry = {
    version: opts.version,
    code: opts.code,
    priority: opts.priority,
    date: opts.date,
    summary: autoSummary,
    sections: finalSections,
    play: opts.play ?? null,
  };
  return {
    entry,
    doc: {
      header: doc.header,
      unreleased: [],
      releases: [entry, ...doc.releases],
    },
  };
}

/** Updates the latest release's build code (for internal iterations before production), folding
 * any `[Unreleased]` bullets into it without changing its versionName. */
export function bumpLatestRelease(
  doc: ParsedChangelog,
  opts: {
    code: number;
    date: string;
    priority?: number;
    summary?: string;
  },
): { doc: ParsedChangelog; entry: ReleaseEntry } {
  const latest = doc.releases[0];
  if (!latest) throw new Error("CHANGELOG.md has no release to bump");
  if (doc.releases.some((r) => r.code === opts.code)) {
    throw new Error(`versionCode ${opts.code} already exists in CHANGELOG.md`);
  }
  const merged = latest.sections.map((s) => ({ title: s.title, items: [...s.items] }));
  let addedAny = false;
  for (const incoming of doc.unreleased) {
    if (incoming.items.length === 0) continue;
    let target = merged.find((s) => s.title === incoming.title);
    if (!target) {
      target = { title: incoming.title, items: [] };
      merged.push(target);
    }
    const existing = new Set(target.items.map((i) => i.text));
    for (const item of incoming.items) {
      if (!existing.has(item.text)) {
        target.items.push(item);
        addedAny = true;
      }
    }
  }
  merged.sort((a, b) => SECTION_TITLES.indexOf(a.title) - SECTION_TITLES.indexOf(b.title));
  const entry: ReleaseEntry = {
    ...latest,
    code: opts.code,
    date: opts.date,
    priority: opts.priority ?? latest.priority,
    summary: opts.summary?.trim() || latest.summary,
    sections: merged,
    // Drop custom ### Play when new bullets were folded in so Play notes regenerate cleanly.
    play: addedAny ? null : latest.play,
  };
  return {
    entry,
    doc: {
      header: doc.header,
      unreleased: [],
      releases: [entry, ...doc.releases.slice(1)],
    },
  };
}
