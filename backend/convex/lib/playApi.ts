// Google Play Developer API v3 client for checking release review & publish state
// (`applications.tracks.releases.list`) and promoting/widening track releases via Edits API.

import { clearGoogleTokenCache, googleAccessToken, parseServiceAccount } from "./googleAuth";

const PLAY_SCOPE = "https://www.googleapis.com/auth/androidpublisher";
const DEFAULT_PLAY_API_URL = "https://androidpublisher.googleapis.com";
const DEFAULT_PACKAGE_NAME = "com.vitap_pal.app";
const PLAY_TIMEOUT_MS = 10_000;
const TESTING_TRACKS = ["friends", "alpha", "beta"] as const;

export type PlayLifecycleState =
  | "DRAFT"
  | "NOT_SENT_FOR_REVIEW"
  | "IN_REVIEW"
  | "APPROVED_NOT_PUBLISHED"
  | "NOT_APPROVED"
  | "PUBLISHED"
  | "UNKNOWN";

const KNOWN_STATES = new Set<string>([
  "DRAFT",
  "NOT_SENT_FOR_REVIEW",
  "IN_REVIEW",
  "APPROVED_NOT_PUBLISHED",
  "NOT_APPROVED",
  "PUBLISHED",
]);

export type PlayReleaseMatch = {
  state: PlayLifecycleState;
  rolloutFraction: number | null;
  releaseName: string | null;
};

export type PlayCheckResult =
  | { ok: true; configured: false }
  | { ok: true; configured: true; found: false }
  | { ok: true; configured: true; found: true; release: PlayReleaseMatch }
  | { ok: false; status?: number; error: string };

export type PlayPromoteAction = "testing" | "production" | "widen";

export type PlayPromoteResult =
  | { ok: true; configured: false }
  | { ok: true; configured: true; tracks: string[]; rollout: number }
  | { ok: false; inReview?: boolean; status?: number; error: string };

type RawArtifact = { versionCode?: string | number };
type RawRelease = {
  name?: string;
  releaseLifecycleState?: string;
  activeArtifacts?: RawArtifact[];
  versionCodes?: Array<string | number>;
  userFraction?: number;
  rolloutFraction?: number;
};

export type PlayEditTrackRelease = {
  name?: string;
  versionCodes?: Array<string | number>;
  status?: string;
  userFraction?: number;
  inAppUpdatePriority?: number;
  releaseNotes?: Array<{ language?: string; text?: string }>;
};

function parseVersionCode(raw: string | number | undefined): number | null {
  if (typeof raw === "number" && Number.isInteger(raw)) return raw;
  if (typeof raw === "string" && /^\d+$/.test(raw.trim())) return Number(raw.trim());
  return null;
}

function releaseVersionCodes(rel: RawRelease): number[] {
  const codes: number[] = [];
  if (Array.isArray(rel.activeArtifacts)) {
    for (const art of rel.activeArtifacts) {
      const parsed = parseVersionCode(art?.versionCode);
      if (parsed !== null) codes.push(parsed);
    }
  }
  if (Array.isArray(rel.versionCodes)) {
    for (const vc of rel.versionCodes) {
      const parsed = parseVersionCode(vc);
      if (parsed !== null) codes.push(parsed);
    }
  }
  return codes;
}

/** Pure parser for the `applications.tracks.releases.list` JSON body. */
export function findReleaseInTrackResponse(body: unknown, versionCode: number): PlayReleaseMatch | null {
  if (!body || typeof body !== "object") return null;
  const list = (body as { releases?: unknown }).releases;
  if (!Array.isArray(list)) return null;

  for (const item of list) {
    if (!item || typeof item !== "object") continue;
    const rel = item as RawRelease;
    if (!releaseVersionCodes(rel).includes(versionCode)) continue;

    const rawState = typeof rel.releaseLifecycleState === "string" ? rel.releaseLifecycleState.trim() : "";
    const state: PlayLifecycleState = KNOWN_STATES.has(rawState) ? (rawState as PlayLifecycleState) : "UNKNOWN";
    const frac =
      typeof rel.userFraction === "number" && Number.isFinite(rel.userFraction)
        ? rel.userFraction
        : typeof rel.rolloutFraction === "number" && Number.isFinite(rel.rolloutFraction)
          ? rel.rolloutFraction
          : null;
    return {
      state,
      rolloutFraction: frac !== null ? Math.max(0, Math.min(1, frac)) : null,
      releaseName: typeof rel.name === "string" && rel.name.trim() ? rel.name.trim() : null,
    };
  }
  return null;
}

/** Returns the first release in `applications.tracks.releases.list` that is currently `IN_REVIEW`, or null. */
export function findInReviewRelease(body: unknown): { versionCode: number | null; releaseName: string | null } | null {
  if (!body || typeof body !== "object") return null;
  const list = (body as { releases?: unknown }).releases;
  if (!Array.isArray(list)) return null;

  for (const item of list) {
    if (!item || typeof item !== "object") continue;
    const rel = item as RawRelease;
    const rawState = typeof rel.releaseLifecycleState === "string" ? rel.releaseLifecycleState.trim() : "";
    if (rawState !== "IN_REVIEW") continue;
    const codes = releaseVersionCodes(rel);
    return {
      versionCode: codes[0] ?? null,
      releaseName: typeof rel.name === "string" && rel.name.trim() ? rel.name.trim() : null,
    };
  }
  return null;
}

/** Builds a Google Play Edits API track release object from an existing source release. */
export function buildPromotedTrackRelease(
  source: PlayEditTrackRelease,
  versionCode: number,
  rollout: number,
): Record<string, unknown> {
  const out: Record<string, unknown> = {
    versionCodes: [String(versionCode)],
    status: rollout >= 1 ? "completed" : "inProgress",
  };
  if (rollout < 1) out.userFraction = rollout;
  if (typeof source.name === "string" && source.name.trim()) out.name = source.name.trim();
  if (typeof source.inAppUpdatePriority === "number" && Number.isInteger(source.inAppUpdatePriority)) {
    out.inAppUpdatePriority = source.inAppUpdatePriority;
  }
  if (Array.isArray(source.releaseNotes) && source.releaseNotes.length > 0) {
    out.releaseNotes = source.releaseNotes;
  }
  return out;
}

function playConfig() {
  const rawJson = (process.env.PLAY_SERVICE_ACCOUNT_JSON ?? "").trim();
  const base = (process.env.PLAY_API_URL?.trim() || DEFAULT_PLAY_API_URL).replace(/\/+$/, "");
  const pkg = process.env.PLAY_PACKAGE_NAME?.trim() || DEFAULT_PACKAGE_NAME;
  return { rawJson, base, pkg };
}

async function getPlayAuth(): Promise<
  | { ok: true; configured: false }
  | { ok: true; configured: true; access: string; email: string; base: string; pkg: string }
  | { ok: false; error: string }
> {
  const { rawJson, base, pkg } = playConfig();
  if (!rawJson) return { ok: true, configured: false };
  const account = parseServiceAccount(rawJson);
  if (!account) return { ok: false, error: "PLAY_SERVICE_ACCOUNT_JSON is not valid service account JSON" };
  try {
    const access = await googleAccessToken(account, PLAY_SCOPE, { timeoutMs: PLAY_TIMEOUT_MS });
    return { ok: true, configured: true, access, email: account.client_email, base, pkg };
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : "Play OAuth token exchange failed" };
  }
}

/** Queries Google Play Developer API for `versionCode` on `track` (e.g. `"production"`). Never throws. */
export async function checkPlayTrackRelease(track: string, versionCode: number): Promise<PlayCheckResult> {
  const auth = await getPlayAuth();
  if (!auth.ok) return auth;
  if (!auth.configured) return { ok: true, configured: false };

  const url = `${auth.base}/androidpublisher/v3/applications/${encodeURIComponent(auth.pkg)}/tracks/${encodeURIComponent(track)}/releases`;
  try {
    const res = await fetch(url, {
      method: "GET",
      headers: { authorization: `Bearer ${auth.access}` },
      signal: AbortSignal.timeout(PLAY_TIMEOUT_MS),
    });
    if (res.status === 401) {
      clearGoogleTokenCache(auth.email, PLAY_SCOPE);
      return { ok: false, status: 401, error: "Play API returned 401 (cleared cached token)" };
    }
    if (!res.ok) {
      return { ok: false, status: res.status, error: `Play API returned ${res.status}` };
    }
    const json = (await res.json()) as unknown;
    const match = findReleaseInTrackResponse(json, versionCode);
    if (!match) return { ok: true, configured: true, found: false };
    return { ok: true, configured: true, found: true, release: match };
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : "Play API request failed" };
  }
}

/**
 * Promotes `versionCode` across Google Play tracks or widens an active production rollout.
 * Always refuses if `production` currently has an `IN_REVIEW` release so in-flight reviews are
 * never cancelled. Never throws.
 */
export async function promotePlayRelease(args: {
  versionCode: number;
  action: PlayPromoteAction;
  rollout?: number;
}): Promise<PlayPromoteResult> {
  const rollout = args.action === "testing" ? 1 : (args.rollout ?? (args.action === "widen" ? 1 : 0.2));
  if (!Number.isFinite(rollout) || rollout <= 0 || rollout > 1) {
    return { ok: false, error: `Invalid rollout fraction: ${rollout} (must be > 0 and <= 1)` };
  }

  const auth = await getPlayAuth();
  if (!auth.ok) return auth;
  if (!auth.configured) return { ok: true, configured: false };

  const appBase = `${auth.base}/androidpublisher/v3/applications/${encodeURIComponent(auth.pkg)}`;
  const headers = { authorization: `Bearer ${auth.access}`, "content-type": "application/json" };

  // 1. Refuse if production already has an IN_REVIEW release (Play edits cancel in-flight reviews).
  try {
    const prodRes = await fetch(`${appBase}/tracks/production/releases`, {
      method: "GET",
      headers: { authorization: `Bearer ${auth.access}` },
      signal: AbortSignal.timeout(PLAY_TIMEOUT_MS),
    });
    if (prodRes.status === 401) {
      clearGoogleTokenCache(auth.email, PLAY_SCOPE);
      return { ok: false, status: 401, error: "Play API returned 401 (cleared cached token)" };
    }
    if (!prodRes.ok) {
      return { ok: false, status: prodRes.status, error: `Play production check returned ${prodRes.status}` };
    }
    const inReview = findInReviewRelease(await prodRes.json());
    if (inReview) {
      const label = inReview.releaseName ?? (inReview.versionCode ? `code ${inReview.versionCode}` : "current release");
      return {
        ok: false,
        inReview: true,
        error: `Production already has ${label} IN_REVIEW — wait for Google Play to finish reviewing before promoting or widening.`,
      };
    }
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : "Play production check failed" };
  }

  // 2. Open an edit, read source track, update target track(s), and commit.
  let editId: string | null = null;
  const cleanup = async () => {
    if (!editId) return;
    try {
      await fetch(`${appBase}/edits/${encodeURIComponent(editId)}`, {
        method: "DELETE",
        headers: { authorization: `Bearer ${auth.access}` },
        signal: AbortSignal.timeout(PLAY_TIMEOUT_MS),
      });
    } catch {
      // Best-effort draft cleanup.
    }
  };

  try {
    const editRes = await fetch(`${appBase}/edits`, {
      method: "POST",
      headers,
      body: "{}",
      signal: AbortSignal.timeout(PLAY_TIMEOUT_MS),
    });
    if (!editRes.ok) {
      return { ok: false, status: editRes.status, error: `Failed to open Play edit (${editRes.status})` };
    }
    const editJson = (await editRes.json()) as { id?: unknown };
    editId = typeof editJson.id === "string" && editJson.id.trim() ? editJson.id.trim() : null;
    if (!editId) return { ok: false, error: "Play edit response missing id" };

    const sourceTrack = args.action === "widen" ? "production" : "internal";
    const srcRes = await fetch(`${appBase}/edits/${encodeURIComponent(editId)}/tracks/${encodeURIComponent(sourceTrack)}`, {
      method: "GET",
      headers: { authorization: `Bearer ${auth.access}` },
      signal: AbortSignal.timeout(PLAY_TIMEOUT_MS),
    });
    if (!srcRes.ok) {
      await cleanup();
      return { ok: false, status: srcRes.status, error: `Failed to read '${sourceTrack}' track (${srcRes.status})` };
    }
    const srcJson = (await srcRes.json()) as { releases?: PlayEditTrackRelease[] };
    const sourceRelease = (srcJson.releases ?? []).find((r) =>
      (r.versionCodes ?? []).some((vc) => parseVersionCode(vc) === args.versionCode),
    );
    if (!sourceRelease) {
      await cleanup();
      return {
        ok: false,
        error: `Build ${args.versionCode} was not found on track '${sourceTrack}'.`,
      };
    }

    const targets: Array<{ track: string; fraction: number }> =
      args.action === "testing"
        ? TESTING_TRACKS.map((track) => ({ track, fraction: 1 }))
        : args.action === "production"
          ? [...TESTING_TRACKS.map((track) => ({ track, fraction: 1 })), { track: "production", fraction: rollout }]
          : [{ track: "production", fraction: rollout }];

    for (const t of targets) {
      const releaseBody = buildPromotedTrackRelease(sourceRelease, args.versionCode, t.fraction);
      const putRes = await fetch(`${appBase}/edits/${encodeURIComponent(editId)}/tracks/${encodeURIComponent(t.track)}`, {
        method: "PUT",
        headers,
        body: JSON.stringify({ track: t.track, releases: [releaseBody] }),
        signal: AbortSignal.timeout(PLAY_TIMEOUT_MS),
      });
      if (!putRes.ok) {
        await cleanup();
        return { ok: false, status: putRes.status, error: `Failed to update track '${t.track}' (${putRes.status})` };
      }
    }

    const commitRes = await fetch(`${appBase}/edits/${encodeURIComponent(editId)}:commit`, {
      method: "POST",
      headers: { authorization: `Bearer ${auth.access}` },
      signal: AbortSignal.timeout(PLAY_TIMEOUT_MS),
    });
    if (!commitRes.ok) {
      await cleanup();
      return { ok: false, status: commitRes.status, error: `Failed to commit Play edit (${commitRes.status})` };
    }

    return { ok: true, configured: true, tracks: targets.map((t) => t.track), rollout };
  } catch (e) {
    await cleanup();
    return { ok: false, error: e instanceof Error ? e.message : "Play promote request failed" };
  }
}
