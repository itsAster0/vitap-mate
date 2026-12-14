// GitHub Actions & repo metadata API client for the Admin Dashboard Releases panel.
// Uses `GITHUB_TOKEN` (fine-grained PAT with `actions: read/write` + `contents: read/write`)
// and `GITHUB_REPO` (`owner/repo`). Never throws.

import { parseObject, str } from "./util";

const DEFAULT_GITHUB_API_URL = "https://api.github.com";
const GITHUB_TIMEOUT_MS = 10_000;
export const RELEASE_WORKFLOW_FILE = "android-release.yml";
export const BUILD_WORKFLOW_FILE = "android-build.yml";

export type CiWorkflowRun = {
  id: number;
  workflow: string;
  name: string;
  status: string;
  conclusion: string | null;
  event: string;
  headBranch: string;
  headSha: string;
  commitTitle: string | null;
  htmlUrl: string;
  createdAt: string;
  updatedAt: string;
};

export type MainModuleVersion = {
  versionName: string;
  versionCode: number;
};

export type CiStatusResult =
  | { ok: true; configured: false }
  | {
      ok: true;
      configured: true;
      repo: string;
      mainVersion: MainModuleVersion | null;
      runs: CiWorkflowRun[];
      warnings: string[];
    }
  | { ok: false; error: string };

export type CiTriggerResult =
  | { ok: true; configured: false }
  | { ok: true; configured: true; workflow: string; ref: string }
  | { ok: false; status?: number; error: string };

function githubConfig(): { token: string; repo: string; base: string } | null {
  const token = (process.env.GITHUB_TOKEN ?? "").trim();
  const repo = (process.env.GITHUB_REPO ?? "").trim();
  if (!token || !repo) return null;
  const base = (process.env.GITHUB_API_URL?.trim() || DEFAULT_GITHUB_API_URL).replace(/\/+$/, "");
  return { token, repo, base };
}

function githubHeaders(token: string): Record<string, string> {
  return {
    authorization: `Bearer ${token}`,
    accept: "application/vnd.github+json",
    "x-github-api-version": "2022-11-28",
    "user-agent": "vitapmate-convex",
  };
}

/** Pure parser for `app/module.yaml` versionName & versionCode. */
export function parseModuleYamlVersion(yaml: string): MainModuleVersion | null {
  const versionName = /^\s*versionName:\s*"?([^"\r\n#]+)"?/m.exec(yaml)?.[1]?.trim();
  const rawCode = /^\s*versionCode:\s*(\d+)/m.exec(yaml)?.[1];
  const versionCode = rawCode ? Number(rawCode) : NaN;
  if (!versionName || !Number.isInteger(versionCode) || versionCode < 1) return null;
  return { versionName, versionCode };
}

function decodeGithubBase64(b64: string): string {
  const clean = b64.replace(/\s+/g, "");
  const binary = atob(clean);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return new TextDecoder().decode(bytes);
}

function parseWorkflowRuns(body: unknown, workflow: string): CiWorkflowRun[] {
  if (!body || typeof body !== "object") return [];
  const rawRuns = (body as { workflow_runs?: unknown }).workflow_runs;
  if (!Array.isArray(rawRuns)) return [];
  const out: CiWorkflowRun[] = [];
  for (const item of rawRuns) {
    if (!item || typeof item !== "object") continue;
    const r = item as Record<string, unknown>;
    const id = typeof r.id === "number" ? r.id : NaN;
    if (!Number.isFinite(id)) continue;
    const headCommit = r.head_commit && typeof r.head_commit === "object" ? (r.head_commit as Record<string, unknown>) : null;
    const commitMsg = typeof headCommit?.message === "string" ? headCommit.message.split("\n")[0]?.trim() || null : null;
    out.push({
      id,
      workflow,
      name: str(r.name) ?? workflow,
      status: str(r.status) ?? "unknown",
      conclusion: str(r.conclusion) ?? null,
      event: str(r.event) ?? "unknown",
      headBranch: str(r.head_branch) ?? "",
      headSha: (str(r.head_sha) ?? "").slice(0, 8),
      commitTitle: commitMsg,
      htmlUrl: str(r.html_url) ?? "",
      createdAt: str(r.created_at) ?? "",
      updatedAt: str(r.updated_at) ?? "",
    });
  }
  return out;
}

/** Fetches recent `android-release.yml` runs and `app/module.yaml` version on `main`. Never throws. */
export async function fetchCiStatus(): Promise<CiStatusResult> {
  const cfg = githubConfig();
  if (!cfg) return { ok: true, configured: false };
  const headers = githubHeaders(cfg.token);
  const warnings: string[] = [];

  try {
    const [runsRes, moduleRes] = await Promise.all([
      fetch(`${cfg.base}/repos/${cfg.repo}/actions/workflows/${encodeURIComponent(RELEASE_WORKFLOW_FILE)}/runs?per_page=8`, {
        headers,
        signal: AbortSignal.timeout(GITHUB_TIMEOUT_MS),
      }),
      fetch(`${cfg.base}/repos/${cfg.repo}/contents/app/module.yaml?ref=main`, {
        headers,
        signal: AbortSignal.timeout(GITHUB_TIMEOUT_MS),
      }),
    ]);

    let runs: CiWorkflowRun[] = [];
    if (runsRes.ok) {
      runs = parseWorkflowRuns(await runsRes.json(), RELEASE_WORKFLOW_FILE);
    } else if (runsRes.status === 401 || runsRes.status === 403) {
      warnings.push(`GitHub Actions read returned ${runsRes.status} (check GITHUB_TOKEN actions:read permission)`);
    } else {
      warnings.push(`GitHub Actions runs returned ${runsRes.status}`);
    }

    let mainVersion: MainModuleVersion | null = null;
    if (moduleRes.ok) {
      const parsed = parseObject(await moduleRes.text());
      const content = str(parsed?.content);
      if (content) {
        try {
          mainVersion = parseModuleYamlVersion(decodeGithubBase64(content));
        } catch {
          warnings.push("Could not decode app/module.yaml from GitHub");
        }
      }
    } else {
      warnings.push(`Could not read app/module.yaml from main (${moduleRes.status})`);
    }

    return { ok: true, configured: true, repo: cfg.repo, mainVersion, runs, warnings };
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : "GitHub API request failed" };
  }
}

/** Dispatches `android-release.yml` via `workflow_dispatch`. Never throws. */
export async function triggerReleaseWorkflow(args: {
  ref?: string;
  upload: boolean;
  track: "internal" | "testing" | "production";
  rollout?: string;
  testBuild?: boolean;
  testerNote?: string;
}): Promise<CiTriggerResult> {
  const cfg = githubConfig();
  if (!cfg) return { ok: true, configured: false };
  const ref = (args.ref?.trim() || "main").slice(0, 64);
  if (!/^[a-zA-Z0-9._/-]+$/.test(ref)) {
    return { ok: false, error: "Invalid git ref." };
  }
  if (args.testBuild && args.track === "production") {
    return { ok: false, error: "Zero-commit test builds cannot target production." };
  }
  const inputs: Record<string, string> = {
    upload: args.upload ? "true" : "false",
    track: args.track,
    rollout: args.rollout?.trim() || "0.2",
    test_build: args.testBuild ? "true" : "false",
    tester_note: (args.testerNote ?? "").trim().slice(0, 400),
  };
  try {
    const res = await fetch(
      `${cfg.base}/repos/${cfg.repo}/actions/workflows/${encodeURIComponent(RELEASE_WORKFLOW_FILE)}/dispatches`,
      {
        method: "POST",
        headers: { ...githubHeaders(cfg.token), "content-type": "application/json" },
        body: JSON.stringify({ ref, inputs }),
        signal: AbortSignal.timeout(GITHUB_TIMEOUT_MS),
      },
    );
    if (res.status === 204 || res.ok) {
      return { ok: true, configured: true, workflow: RELEASE_WORKFLOW_FILE, ref };
    }
    const text = (await res.text()).slice(0, 240);
    if (res.status === 403) {
      return { ok: false, status: 403, error: "GitHub returned 403 — ensure GITHUB_TOKEN has Actions: Read and write." };
    }
    return { ok: false, status: res.status, error: `GitHub dispatch returned ${res.status}${text ? `: ${text}` : ""}` };
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : "GitHub workflow dispatch failed" };
  }
}
