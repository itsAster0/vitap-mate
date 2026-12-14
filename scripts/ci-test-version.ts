// Prepares an ephemeral, zero-commit test build in CI (never committed/pushed back to git):
// 1. Queries Google Play across all tracks to find the highest existing versionCode.
// 2. Picks the next monotonic YYMMDDnn code above today's base, app/module.yaml, and Play.
// 3. Patches app/module.yaml in the runner workspace (`versionCode`, `versionName: "<base>-test.<sha>"`).
// 4. Writes `fastlane/metadata/android/<locale>/changelogs/<versionCode>.txt` (<= 500 chars)
//    using `--note` or recent git commits.
//
// Usage:
//   bun scripts/ci-test-version.ts --key keystore/play-service-account.json [--note "..."] [--sha <shortsha>]

import { createSign } from "node:crypto";
import { mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";

const ROOT = new URL("..", import.meta.url).pathname;
const MODULE_YAML = `${ROOT}app/module.yaml`;
const METADATA_DIR = `${ROOT}fastlane/metadata/android`;
const DEFAULT_PKG = "com.vitap_pal.app";
const PLAY_SCOPE = "https://www.googleapis.com/auth/androidpublisher";
const MAX_CHANGELOG_CHARS = 500;

function argValue(args: string[], flag: string): string | null {
  const idx = args.indexOf(flag);
  return idx >= 0 && idx + 1 < args.length ? args[idx + 1] : null;
}

function base64Url(input: string | Buffer): string {
  return Buffer.from(input).toString("base64").replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

async function getPlayAccessToken(keyPath: string): Promise<string> {
  const raw = JSON.parse(readFileSync(keyPath, "utf8")) as {
    client_email?: string;
    private_key?: string;
    token_uri?: string;
  };
  if (!raw.client_email || !raw.private_key) {
    throw new Error(`${keyPath} is missing client_email or private_key`);
  }
  const tokenUri = raw.token_uri || "https://oauth2.googleapis.com/token";
  const nowSec = Math.floor(Date.now() / 1000);
  const header = base64Url(JSON.stringify({ alg: "RS256", typ: "JWT" }));
  const claim = base64Url(
    JSON.stringify({ iss: raw.client_email, scope: PLAY_SCOPE, aud: tokenUri, iat: nowSec, exp: nowSec + 300 }),
  );
  const signingInput = `${header}.${claim}`;
  const signer = createSign("RSA-SHA256");
  signer.update(signingInput);
  const sig = base64Url(signer.sign(raw.private_key));
  const res = await fetch(tokenUri, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      grant_type: "urn:ietf:params:oauth:grant-type:jwt-bearer",
      assertion: `${signingInput}.${sig}`,
    }),
    signal: AbortSignal.timeout(15_000),
  });
  if (!res.ok) throw new Error(`Google OAuth token exchange failed (${res.status})`);
  const json = (await res.json()) as { access_token?: string };
  if (!json.access_token) throw new Error("Google OAuth response missing access_token");
  return json.access_token;
}

async function highestPlayVersionCode(accessToken: string): Promise<number> {
  const pkg = process.env.PLAY_PACKAGE_NAME?.trim() || DEFAULT_PKG;
  const base = `https://androidpublisher.googleapis.com/androidpublisher/v3/applications/${encodeURIComponent(pkg)}`;
  const editRes = await fetch(`${base}/edits`, {
    method: "POST",
    headers: { authorization: `Bearer ${accessToken}`, "content-type": "application/json" },
    body: "{}",
    signal: AbortSignal.timeout(15_000),
  });
  if (!editRes.ok) throw new Error(`Google Play Edits open failed (${editRes.status})`);
  const { id } = (await editRes.json()) as { id?: string };
  if (!id) throw new Error("Google Play Edits response missing id");

  try {
    const tracksRes = await fetch(`${base}/edits/${encodeURIComponent(id)}/tracks`, {
      headers: { authorization: `Bearer ${accessToken}` },
      signal: AbortSignal.timeout(15_000),
    });
    if (!tracksRes.ok) throw new Error(`Google Play tracks list failed (${tracksRes.status})`);
    const body = (await tracksRes.json()) as {
      tracks?: Array<{ releases?: Array<{ versionCodes?: Array<string | number> }> }>;
    };
    let maxCode = 0;
    for (const t of body.tracks ?? []) {
      for (const rel of t.releases ?? []) {
        for (const vc of rel.versionCodes ?? []) {
          const n = Number(vc);
          if (Number.isInteger(n) && n > maxCode) maxCode = n;
        }
      }
    }
    return maxCode;
  } finally {
    await fetch(`${base}/edits/${encodeURIComponent(id)}`, {
      method: "DELETE",
      headers: { authorization: `Bearer ${accessToken}` },
      signal: AbortSignal.timeout(15_000),
    }).catch(() => {});
  }
}

function todayBaseCode(): number {
  const istMs = Date.now() + 5.5 * 3600 * 1000;
  const d = new Date(istMs);
  const yy = d.getUTCFullYear() % 100;
  const mm = d.getUTCMonth() + 1;
  const dd = d.getUTCDate();
  return yy * 1_000_000 + mm * 10_000 + dd * 100 + 1;
}

function buildChangelog(note: string, shortSha: string): string {
  const cleanNote = note.trim();
  if (cleanNote) return cleanNote.slice(0, MAX_CHANGELOG_CHARS);
  try {
    const out = execFileSync("git", ["log", "-n", "6", "--pretty=format:- %s"], {
      cwd: ROOT,
      encoding: "utf8",
    }).trim();
    if (out) {
      const header = `Test build (${shortSha})\n`;
      return `${header}${out}`.slice(0, MAX_CHANGELOG_CHARS);
    }
  } catch {
    // Fallback if git history is unavailable.
  }
  return `Test build (${shortSha})`;
}

async function main(): Promise<void> {
  const args = process.argv.slice(2);
  const keyPath = argValue(args, "--key");
  if (!keyPath) throw new Error("--key <play-service-account.json> is required");
  const note = argValue(args, "--note") ?? "";
  const rawSha = (argValue(args, "--sha") ?? process.env.GITHUB_SHA ?? "local").trim();
  const shortSha = rawSha.replace(/[^a-zA-Z0-9]/g, "").slice(0, 7) || "test";

  const yaml = readFileSync(MODULE_YAML, "utf8");
  const baseVersion = /^\s*versionName:\s*"?([^"\r\n#]+)"?/m.exec(yaml)?.[1]?.trim();
  const moduleCode = Number(/^\s*versionCode:\s*(\d+)/m.exec(yaml)?.[1]);
  if (!baseVersion || !Number.isInteger(moduleCode)) {
    throw new Error("Could not read versionName / versionCode from app/module.yaml");
  }

  const token = await getPlayAccessToken(keyPath);
  const playMax = await highestPlayVersionCode(token);
  const baseToday = todayBaseCode();
  const floor = Math.max(moduleCode, playMax);
  const nextCode = floor >= baseToday ? floor + 1 : baseToday;
  const nextVersion = `${baseVersion.replace(/-test\..*$/, "")}-test.${shortSha}`;

  const patchedYaml = yaml
    .replace(/^(\s*versionCode:\s*)\d+/m, `$1${nextCode}`)
    .replace(/^(\s*versionName:\s*)"?[^"\r\n#]+"?/m, `$1"${nextVersion}"`);
  writeFileSync(MODULE_YAML, patchedYaml, "utf8");

  const changelog = buildChangelog(note, shortSha);
  for (const entry of readdirSync(METADATA_DIR)) {
    const localeDir = `${METADATA_DIR}/${entry}`;
    if (!statSync(localeDir).isDirectory()) continue;
    const changelogsDir = `${localeDir}/changelogs`;
    mkdirSync(changelogsDir, { recursive: true });
    writeFileSync(`${changelogsDir}/${nextCode}.txt`, `${changelog}\n`, "utf8");
  }

  console.log(`ci-test-version: module=${moduleCode}, playMax=${playMax}, next=${nextCode} (${nextVersion})`);
}

main().catch((err) => {
  console.error(`ci-test-version: ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
