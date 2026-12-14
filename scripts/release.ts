// Release orchestrator driven by root `CHANGELOG.md`.
// Subcommands:
//   bun scripts/release.ts notes [since] [--append]
//   bun scripts/release.ts prep [version] [--bump] [--code N] [--priority 0-5] [--date YYYY-MM-DD] [--summary "..."] [--allow-empty]
//   bun scripts/release.ts sync
//   bun scripts/release.ts check
//   bun scripts/release.ts github-notes [version]
//   bun scripts/release.ts payload [version] [--track production] [--github-release-id N] [--github-release-url URL]
//   bun scripts/release.ts register [version] [--track production] [--github-release-id N] [--github-release-url URL] [--optional]
//   bun scripts/release.ts ship [--bump] [--dry-run] [--yes]

import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import {
  DEFAULT_UPDATE_PRIORITY,
  PLAY_CHANGELOG_MAX_CHARS,
  type ParsedChangelog,
  type ReleaseEntry,
  type SectionTitle,
  bumpLatestRelease,
  charCount,
  computeNextVersion,
  computeVersionCode,
  formatPlayNotes,
  parseChangelog,
  promoteUnreleased,
  renderChangelog,
  toConvexRegisterPayload,
  toGithubReleaseBody,
  toUpdatesRelease,
  validateVersionName,
} from "./lib/changelog";

const ROOT = new URL("..", import.meta.url).pathname;
const CHANGELOG_PATH = `${ROOT}CHANGELOG.md`;
const MODULE_YAML_PATH = `${ROOT}app/module.yaml`;
const IOS_PBXPROJ_PATH = `${ROOT}iosApp/module.xcodeproj/project.pbxproj`;
const UPDATES_JSON_PATH = `${ROOT}backend/guides/updates.json`;
const PRIORITIES_JSON_PATH = `${ROOT}fastlane/priorities.json`;
const PLAY_CHANGELOG_DIR = `${ROOT}fastlane/metadata/android/en-GB/changelogs`;

/** Historical patch-build priorities whose codes don't each have a separate section in CHANGELOG.md. */
const HISTORICAL_PRIORITIES: Record<string, number> = {
  "3002000": 5,
  "3002100": 3,
  "3002503": 5,
  "3002602": 4,
  "3002607": 3,
};

function git(...args: string[]): string {
  return execFileSync("git", args, { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
}

function lastReleaseRef(): string {
  try {
    return git("describe", "--tags", "--abbrev=0", "--match", "v*");
  } catch {
    const commit = git("log", "--format=%H", "-1", "--extended-regexp", "--grep=^chore\\(release\\)");
    if (!commit) throw new Error("no v* tag or chore(release) commit; pass a revision explicitly");
    return commit;
  }
}

function readAppModuleVersion(): { version: string; code: number } {
  const yaml = readFileSync(MODULE_YAML_PATH, "utf8");
  const code = Number(/^\s*versionCode:\s*(\d+)/m.exec(yaml)?.[1]);
  const version = /^\s*versionName:\s*"?([\d.]+)"?/m.exec(yaml)?.[1];
  if (!code || !version) throw new Error("no versionCode or versionName in app/module.yaml");
  return { version, code };
}

function writeAppModuleVersion(version: string, code: number): void {
  const yaml = readFileSync(MODULE_YAML_PATH, "utf8");
  const updated = yaml
    .replace(/^(\s*versionCode:\s*)\d+/m, `$1${code}`)
    .replace(/^(\s*versionName:\s*)"?[\d.]+"?/m, `$1"${version}"`);
  if (updated === yaml) {
    throw new Error("failed to update versionCode/versionName in app/module.yaml");
  }
  writeFileSync(MODULE_YAML_PATH, updated);
}

function writeIosProjectVersion(version: string, code: number): void {
  if (!existsSync(IOS_PBXPROJ_PATH)) return;
  const pbx = readFileSync(IOS_PBXPROJ_PATH, "utf8");
  const updated = pbx
    .replace(/^(\s*CURRENT_PROJECT_VERSION\s*=\s*)\d+;/gm, `$1${code};`)
    .replace(/^(\s*MARKETING_VERSION\s*=\s*)[\d.]+;/gm, `$1${version};`);
  if (updated !== pbx) {
    writeFileSync(IOS_PBXPROJ_PATH, updated);
    console.log(`updated iosApp/module.xcodeproj/project.pbxproj (${version} / ${code})`);
  }
}

function readIosProjectVersions(): Array<{ version: string; code: number }> {
  if (!existsSync(IOS_PBXPROJ_PATH)) return [];
  const pbx = readFileSync(IOS_PBXPROJ_PATH, "utf8");
  const codes = [...pbx.matchAll(/^\s*CURRENT_PROJECT_VERSION\s*=\s*(\d+);/gm)].map((m) => Number(m[1]));
  const versions = [...pbx.matchAll(/^\s*MARKETING_VERSION\s*=\s*([\d.]+);/gm)].map((m) => m[1]);
  if (codes.length === 0 || codes.length !== versions.length) {
    throw new Error("mismatched CURRENT_PROJECT_VERSION / MARKETING_VERSION in iosApp/module.xcodeproj/project.pbxproj");
  }
  return versions.map((version, i) => ({ version, code: codes[i] }));
}

function existingPlayCodes(): number[] {
  if (!existsSync(PLAY_CHANGELOG_DIR)) return [];
  return readdirSync(PLAY_CHANGELOG_DIR)
    .map((f) => /^(\d+)\.txt$/.exec(f)?.[1])
    .filter((s): s is string => s !== undefined)
    .map(Number);
}

function buildPrioritiesMap(doc: ParsedChangelog): Record<string, number> {
  const out: Record<string, number> = { ...HISTORICAL_PRIORITIES };
  for (const rel of doc.releases) {
    if (rel.priority !== DEFAULT_UPDATE_PRIORITY) {
      out[String(rel.code)] = rel.priority;
    } else {
      delete out[String(rel.code)];
    }
  }
  const sorted: Record<string, number> = {};
  for (const key of Object.keys(out).sort((a, b) => Number(a) - Number(b))) {
    sorted[key] = out[key];
  }
  return sorted;
}

function runGenGuides(): void {
  execFileSync("bun", ["dev/gen-guides.ts"], { cwd: `${ROOT}backend`, stdio: "inherit" });
}

function syncDerivedFiles(doc: ParsedChangelog): void {
  const latest = doc.releases[0];
  if (!latest) throw new Error("CHANGELOG.md has no releases");

  // 1. Play changelog for the latest release
  const playBody = formatPlayNotes(latest);
  const playPath = `${PLAY_CHANGELOG_DIR}/${latest.code}.txt`;
  writeFileSync(playPath, playBody);
  console.log(`wrote ${playPath} (${charCount(playBody.trimEnd())}/${PLAY_CHANGELOG_MAX_CHARS} chars)`);

  // 2. backend/guides/updates.json (`releases` synced, `features` preserved)
  const updates = JSON.parse(readFileSync(UPDATES_JSON_PATH, "utf8")) as {
    schema: number;
    features: unknown[];
    releases: unknown[];
  };
  updates.releases = doc.releases.map(toUpdatesRelease);
  writeFileSync(UPDATES_JSON_PATH, `${JSON.stringify(updates, null, 2)}\n`);
  console.log(`synced ${doc.releases.length} releases to backend/guides/updates.json`);

  // 3. Bundle guides into Convex guideFiles.ts
  runGenGuides();

  // 4. fastlane/priorities.json
  const priorities = {
    default: DEFAULT_UPDATE_PRIORITY,
    overrides: buildPrioritiesMap(doc),
  };
  writeFileSync(PRIORITIES_JSON_PATH, `${JSON.stringify(priorities, null, 2)}\n`);
  console.log(`wrote fastlane/priorities.json`);

  // 5. iosApp/module.xcodeproj/project.pbxproj
  writeIosProjectVersion(latest.version, latest.code);
}

function printServerDrift(since: string): void {
  let files: string[] = [];
  try {
    files = git("diff", "--name-only", `${since}..HEAD`).split("\n").filter(Boolean);
  } catch {
    return;
  }
  const checks: Array<{ label: string; match: (f: string) => boolean }> = [
    { label: "Convex backend (`cd backend && bunx convex deploy`)", match: (f) => f.startsWith("backend/convex/") || f.startsWith("packages/edge-kit/") },
    { label: "Discord slash commands (`cd backend && bun run discord:register`)", match: (f) => f === "backend/dev/discord-register.ts" },
    { label: "Cloudflare Proxy Worker (`proxy/`)", match: (f) => f.startsWith("proxy/") },
    { label: "Cloudflare Mail Worker (`mail/`)", match: (f) => f.startsWith("mail/") },
    { label: "Railway deploy config (`deploy/railway/`)", match: (f) => f.startsWith("deploy/") },
  ];
  const touched = checks.filter((c) => files.some(c.match));
  console.log(`\nServer / worker changes since ${since}:`);
  if (touched.length === 0) {
    console.log("  none (only updates.json guide needs `bunx convex deploy`)");
  } else {
    for (const item of touched) console.log(`  - [ ] ${item.label}`);
  }
}

function parseFlags(argv: string[]): { positional: string[]; flags: Map<string, string | true> } {
  const positional: string[] = [];
  const flags = new Map<string, string | true>();
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg.startsWith("--")) {
      const eq = arg.indexOf("=");
      if (eq !== -1) {
        flags.set(arg.slice(2, eq), arg.slice(eq + 1));
      } else {
        const key = arg.slice(2);
        const next = argv[i + 1];
        if (next !== undefined && !next.startsWith("--")) {
          flags.set(key, next);
          i++;
        } else {
          flags.set(key, true);
        }
      }
    } else {
      positional.push(arg);
    }
  }
  return { positional, flags };
}

function flagStr(flags: Map<string, string | true>, key: string): string | undefined {
  const v = flags.get(key);
  return typeof v === "string" ? v : undefined;
}

function pickRelease(doc: ParsedChangelog, versionArg?: string): ReleaseEntry {
  if (!versionArg) {
    const latest = doc.releases[0];
    if (!latest) throw new Error("CHANGELOG.md has no releases");
    return latest;
  }
  const clean = versionArg.replace(/^v/, "");
  const found = doc.releases.find((r) => r.version === clean || String(r.code) === clean);
  if (!found) throw new Error(`release "${versionArg}" not found in CHANGELOG.md`);
  return found;
}

function cmdNotes(args: string[]): void {
  const { positional, flags } = parseFlags(args);
  const since = positional[0] || lastReleaseRef();
  const KINDS: Record<string, SectionTitle> = { feat: "New", perf: "Improved", fix: "Fixed" };
  const SERVER = new Set([
    "edge",
    "extension",
    "ci",
    "gateway",
    "bridge",
    "engine",
    "mcp",
    "backend",
    "deploy",
    "admin",
    "server",
    "release",
    "mail",
    "proxy",
  ]);
  const grouped: Record<SectionTitle, string[]> = { New: [], Improved: [], Fixed: [] };

  for (const subject of git("log", "--no-merges", "--format=%s", `${since}..HEAD`).split("\n")) {
    const m = /^(\w+)(?:\(([^)]*)\))?!?:\s*(.+)$/.exec(subject);
    const kind = m && KINDS[m[1]];
    if (!m || !kind) continue;
    const scopes = (m[2] ?? "").split(",").map((s) => s.trim()).filter(Boolean);
    if (scopes.length > 0 && scopes.every((s) => SERVER.has(s))) continue;
    grouped[kind].push(m[3].charAt(0).toUpperCase() + m[3].slice(1));
  }

  console.log(`App-facing commits since ${since}:`);
  let total = 0;
  for (const [kind, items] of Object.entries(grouped)) {
    if (items.length === 0) continue;
    total += items.length;
    console.log(`\n### ${kind}`);
    for (const item of items) console.log(`- ${item}`);
  }
  if (total === 0) console.log("  (none)");

  if (flags.get("append") === true && total > 0) {
    const doc = parseChangelog(readFileSync(CHANGELOG_PATH, "utf8"));
    for (const title of ["New", "Improved", "Fixed"] as const) {
      const additions = grouped[title];
      if (additions.length === 0) continue;
      let sec = doc.unreleased.find((s) => s.title === title);
      if (!sec) {
        sec = { title, items: [] };
        doc.unreleased.push(sec);
      }
      const existing = new Set(sec.items.map((i) => i.text));
      for (const text of additions) {
        if (!existing.has(text)) sec.items.push({ text });
      }
    }
    writeFileSync(CHANGELOG_PATH, renderChangelog(doc));
    console.log(`\nappended draft bullets into CHANGELOG.md [Unreleased]`);
  }

  printServerDrift(since);
}

function todayIst(): string {
  return new Intl.DateTimeFormat("en-CA", { timeZone: "Asia/Kolkata" }).format(new Date());
}

function cmdPrep(args: string[]): void {
  const { positional, flags } = parseFlags(args);
  const bump = flags.get("bump") === true;
  const date = flagStr(flags, "date") ?? todayIst();
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) throw new Error(`--date must be YYYY-MM-DD, got "${date}"`);

  const doc = parseChangelog(readFileSync(CHANGELOG_PATH, "utf8"));
  const usedCodes = new Set([...doc.releases.map((r) => r.code), ...existingPlayCodes()]);
  const codeFlag = flagStr(flags, "code");
  const code = codeFlag ? Number(codeFlag) : computeVersionCode(date, usedCodes);
  if (!Number.isInteger(code) || code < 1) throw new Error(`invalid --code "${codeFlag}"`);
  if (usedCodes.has(code)) throw new Error(`versionCode ${code} was already used`);

  const prioFlag = flagStr(flags, "priority");
  const priority = prioFlag === undefined ? undefined : Number(prioFlag);
  if (priority !== undefined && (!Number.isInteger(priority) || priority < 0 || priority > 5)) {
    throw new Error(`--priority must be 0..5, got "${prioFlag}"`);
  }

  let nextDoc: ParsedChangelog;
  let entry: ReleaseEntry;
  if (bump) {
    if (positional[0]) throw new Error("--bump reuses the latest versionName; omit <version>");
    ({ doc: nextDoc, entry } = bumpLatestRelease(doc, {
      code,
      date,
      priority,
      summary: flagStr(flags, "summary"),
    }));
  } else {
    const rawVersion = positional[0]?.replace(/^v/, "").trim();
    const version = rawVersion
      ? validateVersionName(rawVersion)
      : computeNextVersion(date, doc.releases.map((r) => r.version));
    ({ doc: nextDoc, entry } = promoteUnreleased(doc, {
      version,
      code,
      priority: priority ?? DEFAULT_UPDATE_PRIORITY,
      date,
      summary: flagStr(flags, "summary"),
      allowEmpty: flags.get("allow-empty") === true,
    }));
  }

  // Validate Play notes length before mutating any files.
  formatPlayNotes(entry);

  writeFileSync(CHANGELOG_PATH, renderChangelog(nextDoc));
  writeAppModuleVersion(entry.version, entry.code);
  syncDerivedFiles(nextDoc);

  console.log(`\nPrepared release ${entry.version} (${entry.code}), priority ${entry.priority}.`);
  console.log("Review CHANGELOG.md (summary + ### Play), then run `mise run check`.");
  try {
    printServerDrift(lastReleaseRef());
  } catch {
    // ignore if repo has no prior release tag/commit
  }
}

function cmdSync(): void {
  const doc = parseChangelog(readFileSync(CHANGELOG_PATH, "utf8"));
  const latest = doc.releases[0];
  if (!latest) throw new Error("CHANGELOG.md has no releases");
  const appVer = readAppModuleVersion();
  if (appVer.version !== latest.version || appVer.code !== latest.code) {
    throw new Error(
      `app/module.yaml (${appVer.version} / ${appVer.code}) does not match CHANGELOG.md latest (${latest.version} / ${latest.code})`,
    );
  }
  syncDerivedFiles(doc);
}

function cmdCheck(): void {
  const doc = parseChangelog(readFileSync(CHANGELOG_PATH, "utf8"));
  const latest = doc.releases[0];
  if (!latest) throw new Error("CHANGELOG.md has no releases");
  const errors: string[] = [];

  const appVer = readAppModuleVersion();
  if (appVer.version !== latest.version || appVer.code !== latest.code) {
    errors.push(
      `app/module.yaml (${appVer.version} / ${appVer.code}) != CHANGELOG.md latest (${latest.version} / ${latest.code})`,
    );
  }

  for (const iosVer of readIosProjectVersions()) {
    if (iosVer.version !== latest.version || iosVer.code !== latest.code) {
      errors.push(
        `iosApp/module.xcodeproj/project.pbxproj (${iosVer.version} / ${iosVer.code}) != CHANGELOG.md latest (${latest.version} / ${latest.code}) (run \`mise run release-sync\`)`,
      );
      break;
    }
  }

  const playPath = `${PLAY_CHANGELOG_DIR}/${latest.code}.txt`;
  if (!existsSync(playPath)) {
    errors.push(`missing Play changelog ${playPath}`);
  } else {
    const actualPlay = readFileSync(playPath, "utf8").trimEnd();
    const expectedPlay = formatPlayNotes(latest).trimEnd();
    if (charCount(actualPlay) > PLAY_CHANGELOG_MAX_CHARS) {
      errors.push(`${playPath} exceeds ${PLAY_CHANGELOG_MAX_CHARS} chars (${charCount(actualPlay)})`);
    }
    if (actualPlay !== expectedPlay) {
      errors.push(`${playPath} differs from CHANGELOG.md (run \`mise run release-sync\`)`);
    }
  }

  const updates = JSON.parse(readFileSync(UPDATES_JSON_PATH, "utf8")) as { releases: unknown[] };
  const expectedReleases = doc.releases.map(toUpdatesRelease);
  if (JSON.stringify(updates.releases) !== JSON.stringify(expectedReleases)) {
    errors.push("backend/guides/updates.json releases differ from CHANGELOG.md (run `mise run release-sync`)");
  }

  if (!existsSync(PRIORITIES_JSON_PATH)) {
    errors.push("missing fastlane/priorities.json (run `mise run release-sync`)");
  } else {
    const actualPrio = JSON.parse(readFileSync(PRIORITIES_JSON_PATH, "utf8"));
    const expectedPrio = { default: DEFAULT_UPDATE_PRIORITY, overrides: buildPrioritiesMap(doc) };
    if (JSON.stringify(actualPrio) !== JSON.stringify(expectedPrio)) {
      errors.push("fastlane/priorities.json differs from CHANGELOG.md (run `mise run release-sync`)");
    }
  }

  if (errors.length > 0) {
    for (const err of errors) console.error(`release-check: ${err}`);
    process.exit(1);
  }
  console.log(`release-check: ok (${latest.version} / ${latest.code}, ${doc.releases.length} releases in sync)`);
}

function cmdGithubNotes(args: string[]): void {
  const { positional } = parseFlags(args);
  const doc = parseChangelog(readFileSync(CHANGELOG_PATH, "utf8"));
  const entry = pickRelease(doc, positional[0]);
  process.stdout.write(toGithubReleaseBody(entry));
}

function cmdPayload(args: string[]): void {
  const { positional, flags } = parseFlags(args);
  const doc = parseChangelog(readFileSync(CHANGELOG_PATH, "utf8"));
  const entry = pickRelease(doc, positional[0]);
  const ghIdRaw = flagStr(flags, "github-release-id");
  const githubReleaseId = ghIdRaw ? Number(ghIdRaw) : undefined;
  if (ghIdRaw && (!Number.isInteger(githubReleaseId) || (githubReleaseId ?? 0) < 1)) {
    throw new Error(`invalid --github-release-id "${ghIdRaw}"`);
  }
  const payload = toConvexRegisterPayload(entry, {
    track: flagStr(flags, "track") ?? "production",
    githubReleaseId,
    githubReleaseUrl: flagStr(flags, "github-release-url"),
  });
  process.stdout.write(`${JSON.stringify(payload, null, 2)}\n`);
}

async function cmdRegister(args: string[]): Promise<void> {
  const { positional, flags } = parseFlags(args);
  const optional = flags.get("optional") === true;
  const serverUrl = (process.env.VMATE_SERVER_URL ?? "https://vmate.aster0.dev").trim().replace(/\/+$/, "");
  const token = (process.env.RELEASE_TOKEN ?? process.env.INTERNAL_TOKEN ?? "").trim();
  if (!token) {
    if (optional) {
      console.log("release-register: RELEASE_TOKEN / INTERNAL_TOKEN not set; skipping.");
      return;
    }
    throw new Error("RELEASE_TOKEN or INTERNAL_TOKEN is required to register a release");
  }
  const doc = parseChangelog(readFileSync(CHANGELOG_PATH, "utf8"));
  const entry = pickRelease(doc, positional[0]);
  const ghIdRaw = flagStr(flags, "github-release-id");
  const githubReleaseId = ghIdRaw ? Number(ghIdRaw) : undefined;
  const payload = toConvexRegisterPayload(entry, {
    track: flagStr(flags, "track") ?? "production",
    githubReleaseId,
    githubReleaseUrl: flagStr(flags, "github-release-url"),
  });
  const res = await fetch(`${serverUrl}/internal/releases/register`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${token}`,
      "content-type": "application/json",
    },
    body: JSON.stringify(payload),
  });
  const text = await res.text();
  if (!res.ok) {
    throw new Error(`release register failed (${res.status}): ${text}`);
  }
  console.log(`registered ${entry.version} (${entry.code}) on ${serverUrl}: ${text}`);
}

function jj(...args: string[]): string {
  return execFileSync("jj", ["--no-pager", ...args], {
    cwd: ROOT,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}

function runInherited(cmd: string, args: string[]): void {
  execFileSync(cmd, args, { cwd: ROOT, stdio: "inherit" });
}

const RELEASE_FILE_PREFIXES = [
  "CHANGELOG.md",
  "app/module.yaml",
  "iosApp/module.xcodeproj/project.pbxproj",
  "backend/guides/updates.json",
  "backend/convex/lib/guideFiles.ts",
  "fastlane/priorities.json",
  "fastlane/metadata/android/",
];

function isReleaseFile(path: string): boolean {
  return RELEASE_FILE_PREFIXES.some((p) => path === p || (p.endsWith("/") && path.startsWith(p)));
}

function tagVersionCode(tag: string): number | null {
  try {
    const yaml = git("show", `${tag}:app/module.yaml`);
    const code = Number(/^\s*versionCode:\s*(\d+)/m.exec(yaml)?.[1]);
    return Number.isInteger(code) ? code : null;
  } catch {
    return null;
  }
}

async function confirmPrompt(question: string): Promise<boolean> {
  process.stdout.write(`${question} [y/N] `);
  for await (const chunk of process.stdin) {
    const answer = chunk.toString().trim().toLowerCase();
    return answer === "y" || answer === "yes";
  }
  return false;
}

async function cmdShip(args: string[]): Promise<void> {
  const { flags } = parseFlags(args);
  const wantBump = flags.get("bump") === true;
  const dryRun = flags.get("dry-run") === true;
  const autoYes = flags.get("yes") === true;

  const changed = jj("diff", "--name-only")
    .split("\n")
    .map((s) => s.trim())
    .filter(Boolean);
  const nonRelease = changed.filter((f) => !isReleaseFile(f));
  if (nonRelease.length > 0) {
    throw new Error(
      `Uncommitted non-release files in working copy:\n  - ${nonRelease.join("\n  - ")}\nCommit those first, then run \`mise run ship\`.`,
    );
  }

  let { version, code } = readAppModuleVersion();
  const tag = `v${version}`;
  const taggedCode = tagVersionCode(tag);
  const needsBump = wantBump || (taggedCode !== null && taggedCode >= code);

  if (needsBump) {
    if (dryRun) {
      console.log(`[dry-run] would run \`mise run release-prep --bump\` (${tag} already tagged with code ${taggedCode ?? code})`);
    } else {
      console.log(`Bumping ${version} (existing ${tag} code ${taggedCode ?? code})…`);
      cmdPrep(["--bump"]);
      ({ version, code } = readAppModuleVersion());
    }
  }

  cmdCheck();
  printServerDrift(lastReleaseRef());

  const finalTag = `v${version}`;
  const postChanged = jj("diff", "--name-only")
    .split("\n")
    .map((s) => s.trim())
    .filter(Boolean);

  console.log(`\nShip plan for ${version} (${code}):`);
  if (postChanged.length > 0) console.log(`  1. jj commit -m "chore(release): ${version} (${code})"`);
  console.log(`  2. jj bookmark set main -r ${postChanged.length > 0 ? "@-" : "@- (or @ if non-empty)"}`);
  console.log(`  3. jj git push --bookmark main`);
  console.log(`  4. git tag -f ${finalTag} <main> && git push -f origin refs/tags/${finalTag}`);
  console.log(`     -> Triggers App Release CI (signed AAB/APKs -> Play internal + draft GH Release + Convex watcher)`);

  if (dryRun) {
    console.log("\n[dry-run] No changes were committed or pushed.");
    return;
  }

  if (!autoYes) {
    const ok = await confirmPrompt(`\nPush main and tag ${finalTag} (${code}) to upload to Play internal?`);
    if (!ok) {
      console.log("Aborted.");
      return;
    }
  }

  if (postChanged.length > 0) {
    runInherited("jj", ["--no-pager", "commit", "-m", `chore(release): ${version} (${code})`]);
  }
  const targetRev = jj("diff", "--name-only") === "" && jj("log", "-r", "@", "--no-graph", "-T", "empty") === "true" ? "@-" : "@";
  runInherited("jj", ["--no-pager", "bookmark", "set", "main", "-r", targetRev]);
  runInherited("jj", ["--no-pager", "git", "push", "--bookmark", "main"]);
  const sha = jj("log", "-r", "main", "--no-graph", "-T", "commit_id");
  runInherited("git", ["tag", "-f", finalTag, sha]);
  runInherited("git", ["push", "-f", "origin", `refs/tags/${finalTag}`]);

  console.log(`\nShipped ${finalTag} (${code}) -> App Release CI is now uploading to Play internal.`);
  console.log("Once tested on internal, promote from Discord `/control` (Promote…) or:");
  console.log("  gh workflow run android-promote.yml -f action=promote_production -f rollout=1");
}

const [sub, ...rest] = process.argv.slice(2);
switch (sub) {
  case "notes":
    cmdNotes(rest);
    break;
  case "prep":
    cmdPrep(rest);
    break;
  case "sync":
    cmdSync();
    break;
  case "check":
    cmdCheck();
    break;
  case "github-notes":
    cmdGithubNotes(rest);
    break;
  case "payload":
    cmdPayload(rest);
    break;
  case "register":
    await cmdRegister(rest);
    break;
  case "ship":
    await cmdShip(rest);
    break;
  default:
    console.error("Usage: bun scripts/release.ts <notes|prep|sync|check|github-notes|payload|register|ship> [args]");
    process.exit(1);
}
