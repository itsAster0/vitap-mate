// Read-only Google Play Developer API v3 client for checking release review & publish state
// via `applications.tracks.releases.list`.

import { clearGoogleTokenCache, googleAccessToken, parseServiceAccount } from "./googleAuth";

const PLAY_SCOPE = "https://www.googleapis.com/auth/androidpublisher";
const DEFAULT_PLAY_API_URL = "https://androidpublisher.googleapis.com";
const DEFAULT_PACKAGE_NAME = "com.vitap_pal.app";
const PLAY_TIMEOUT_MS = 10_000;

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

type RawArtifact = { versionCode?: string | number };
type RawRelease = {
  name?: string;
  releaseLifecycleState?: string;
  activeArtifacts?: RawArtifact[];
  versionCodes?: Array<string | number>;
  userFraction?: number;
  rolloutFraction?: number;
};

function parseVersionCode(raw: string | number | undefined): number | null {
  if (typeof raw === "number" && Number.isInteger(raw)) return raw;
  if (typeof raw === "string" && /^\d+$/.test(raw.trim())) return Number(raw.trim());
  return null;
}

/** Pure parser for the `applications.tracks.releases.list` JSON body. */
export function findReleaseInTrackResponse(body: unknown, versionCode: number): PlayReleaseMatch | null {
  if (!body || typeof body !== "object") return null;
  const list = (body as { releases?: unknown }).releases;
  if (!Array.isArray(list)) return null;

  for (const item of list) {
    if (!item || typeof item !== "object") continue;
    const rel = item as RawRelease;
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
    if (!codes.includes(versionCode)) continue;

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

/** Queries Google Play Developer API for `versionCode` on `track` (e.g. `"production"`). Never throws. */
export async function checkPlayTrackRelease(track: string, versionCode: number): Promise<PlayCheckResult> {
  const rawJson = (process.env.PLAY_SERVICE_ACCOUNT_JSON ?? "").trim();
  if (!rawJson) return { ok: true, configured: false };
  const account = parseServiceAccount(rawJson);
  if (!account) return { ok: false, error: "PLAY_SERVICE_ACCOUNT_JSON is not valid service account JSON" };

  let access: string;
  try {
    access = await googleAccessToken(account, PLAY_SCOPE, { timeoutMs: PLAY_TIMEOUT_MS });
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : "Play OAuth token exchange failed" };
  }

  const base = (process.env.PLAY_API_URL?.trim() || DEFAULT_PLAY_API_URL).replace(/\/+$/, "");
  const pkg = (process.env.PLAY_PACKAGE_NAME?.trim() || DEFAULT_PACKAGE_NAME);
  const url = `${base}/androidpublisher/v3/applications/${encodeURIComponent(pkg)}/tracks/${encodeURIComponent(track)}/releases`;

  try {
    const res = await fetch(url, {
      method: "GET",
      headers: { authorization: `Bearer ${access}` },
      signal: AbortSignal.timeout(PLAY_TIMEOUT_MS),
    });
    if (res.status === 401) {
      clearGoogleTokenCache(account.client_email, PLAY_SCOPE);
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
