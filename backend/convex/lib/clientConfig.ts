// Public client config: version policy, parser/feature kill-switches and notices, read with no
// auth by every phone (`config:status`, `GET /v1/config`). One wire shape, built here, so the
// query and the HTTP route can never drift; key order is fixed so the ETag is deterministic.

import type { Doc } from "../_generated/dataModel";
import type { QueryCtx } from "../_generated/server";
import { badRequest } from "./errors";

export const DEFAULT_PLAY_URL = "https://play.google.com/store/apps/details?id=com.vitap_pal.app";
export const DEFAULT_SIDELOAD_URL = "https://github.com/itsAster0/vitap-mate/releases/latest";

/** The `clientConfig` row holding the version policy. */
export const CLIENT_CONFIG_KEY = "default";

export const KNOWN_GLOBAL_SCOPES = ["vtop_all", "vtop_login", "vtop_writes", "background_sync", "vitian_backup"] as const;

export const KNOWN_PAGE_SCOPES = [
  "page:semesters",
  "page:attendance",
  "page:timetable",
  "page:marks",
  "page:exams",
  "page:grade_history",
  "page:academic_calendar",
  "page:outing_general",
  "page:outing_weekend",
  "page:outing_vacation",
  "page:biometric",
  "page:course_page",
  "page:profile",
  "page:faculty_directory",
] as const;

export const NOTICE_SEVERITIES = ["info", "warning", "danger"] as const;
export const NOTICE_CHANNELS = ["play", "sideload", "debug"] as const;

export type NoticeSeverity = (typeof NOTICE_SEVERITIES)[number];
export type NoticeChannel = (typeof NOTICE_CHANNELS)[number];

export type VersionPolicy = {
  minBuild: number | null;
  latestBuild: number | null;
  latestVersion: string | null;
  allowOfflineRead: boolean;
  playUrl: string;
  sideloadUrl: string;
  noticeId: string | null;
  note: string | null;
};

export type ScriptPackConfig = NonNullable<Doc<"clientConfig">["scriptPack"]>;

export type PackChannel = ScriptPackConfig["channel"];
export const PACK_CHANNELS = ["stable", "preview", "dev"] as const;

export type ScopeMode = NonNullable<Doc<"killSwitches">["mode"]>;

export type KillSwitch = {
  mode?: ScopeMode;
  channel?: PackChannel;
  scope: string;
  belowBuild: number | null;
  belowPack?: number;
  title: string | null;
  message: string | null;
  noticeId: string | null;
  expiresAt: number | null;
};

export type ClientNotice = {
  id: string;
  revision: number;
  severity: NoticeSeverity;
  title: string;
  shortMessage: string;
  body: string;
  belowBuild: number | null;
  minBuild: number | null;
  channels: NoticeChannel[] | null;
  dismissible: boolean;
  actionLabel: string | null;
  actionUrl: string | null;
  affectedScopes: string[];
  expiresAt: number | null;
  updatedAt: number;
};

export type ClientConfigPayload = {
  schema: 1;
  updatedAt: number;
  versionPolicy: VersionPolicy;
  scriptPack?: ScriptPackConfig;
  scriptPacks?: Partial<Record<PackChannel, ScriptPackConfig>>;
  killSwitches: KillSwitch[];
  notices: ClientNotice[];
};

export const DEFAULT_VERSION_POLICY: VersionPolicy = {
  minBuild: null,
  latestBuild: null,
  latestVersion: null,
  allowOfflineRead: true,
  playUrl: DEFAULT_PLAY_URL,
  sideloadUrl: DEFAULT_SIDELOAD_URL,
  noticeId: null,
  note: null,
};

export const LIMITS = {
  title: 100,
  shortMessage: 200,
  body: 4000,
  message: 500,
  note: 500,
  actionLabel: 40,
  latestVersion: 32,
  url: 2048,
  affectedScopes: 20,
} as const;

const SCOPE_RE = /^[a-z0-9_:.-]{1,64}$/;

/** A kill-switch scope or notice id: trimmed, lower-cased, `[a-z0-9_:.-]{1,64}`. */
export function cleanScope(raw: string, what = "scope"): string {
  const scope = raw.trim().toLowerCase();
  if (!SCOPE_RE.test(scope)) badRequest(`${what} must be 1-64 of a-z, 0-9, _ : . -`);
  return scope;
}

/** An `https:` URL without credentials, at most 2048 characters (rejects `javascript:` and the
 * like, as these open on the phone). */
export function cleanHttpsUrl(raw: string, what = "url"): string {
  const trimmed = raw.trim();
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return badRequest(`${what} must be an https URL.`);
  }
  if (url.protocol !== "https:" || !url.hostname || url.username || url.password || url.href.length > LIMITS.url) {
    badRequest(`${what} must be an https URL.`);
  }
  return url.href;
}

/** A build number (versionCode): a positive safe integer. */
export function cleanBuild(raw: number, what = "build"): number {
  if (!Number.isSafeInteger(raw) || raw < 1) badRequest(`${what} must be a positive whole number.`);
  return raw;
}

export function packInteger(value: number, field: string, min = 0, max = 0xffff_ffff): number {
  if (!Number.isInteger(value) || value < min || value > max) badRequest(`${field} must be a whole number from ${min} to ${max}.`);
  return value;
}

export function cleanInstallHash(value: string): string {
  if (!/^[0-9a-f]{64}$/.test(value)) badRequest("installHash must be 64 lowercase hex digits.");
  return value;
}

export function cleanPackHash(value: string, field = "sha256"): string {
  if (value !== "embedded" && !/^[0-9a-f]{64}$/i.test(value)) badRequest(`${field} must be 64 hex digits or embedded.`);
  return value.toLowerCase();
}

/** Keep signed bytes intact. The phone verifies the signature against its embedded key ring. */
export function cleanScriptPack(pack: ScriptPackConfig): ScriptPackConfig {
  if (!PACK_CHANNELS.includes(pack.channel)) badRequest("Invalid channel.");
  packInteger(pack.version, "version", 1);
  packInteger(pack.api, "api");
  packInteger(pack.minEngine, "minEngine");
  packInteger(pack.archiveBytes, "archiveBytes", 1, 4 * 1024 * 1024);
  packInteger(pack.rolloutPct, "rolloutPct", 0, 100);
  const sha = /^[0-9a-f]{64}$/;
  if (!sha.test(pack.archiveSha256)) badRequest("Invalid archiveSha256.");
  if (pack.contentSha256 != null && !sha.test(pack.contentSha256)) badRequest("Invalid contentSha256.");
  if (pack.pinnedSha256 != null && !sha.test(pack.pinnedSha256)) badRequest("Invalid pinnedSha256.");
  // A 64-byte Ed25519 signature has two padding characters and four zero trailing bits.
  if (!/^[A-Za-z0-9+/]{85}[AQgw]==$/.test(pack.signatureB64)) badRequest("Invalid Ed25519 signatureB64.");
  if (new TextEncoder().encode(pack.manifestJson).length > 16 * 1024) badRequest("manifestJson exceeds 16 KiB.");
  let manifest: Record<string, unknown>;
  try {
    manifest = JSON.parse(pack.manifestJson);
  } catch {
    return badRequest("Invalid manifestJson.");
  }
  if ((manifest?.schema !== 1 && manifest?.schema !== 2) || typeof manifest.packId !== "string" || typeof manifest.keyId !== "string" ||
      !Number.isSafeInteger(manifest.publishedAt)) {
    badRequest("Invalid manifestJson metadata.");
  }
  if ((manifest.schema === 2 || "channel" in manifest) && manifest.channel !== pack.channel) {
    badRequest("manifestJson does not match channel.");
  }
  if (manifest.contentSha256 != null && (typeof manifest.contentSha256 !== "string" ||
      !sha.test(manifest.contentSha256) || (pack.contentSha256 != null && manifest.contentSha256 !== pack.contentSha256))) {
    badRequest("manifestJson does not match contentSha256.");
  }
  if (manifest.maxEngine != null) {
    if (typeof manifest.maxEngine !== "number") return badRequest("Invalid manifestJson maxEngine.");
    packInteger(manifest.maxEngine, "manifestJson maxEngine", pack.minEngine);
  }
  for (const field of ["version", "api", "minEngine", "archiveBytes", "archiveSha256"] as const) {
    if (manifest[field] !== pack[field]) badRequest(`manifestJson does not match ${field}.`);
  }
  return { ...pack, url: cleanHttpsUrl(pack.url) };
}

/** A future unix time in seconds. */
export function cleanExpiresAt(raw: number, nowSecs: number): number {
  if (!Number.isSafeInteger(raw) || raw <= nowSecs) badRequest("expiresAt must be a future unix time in seconds.");
  return raw;
}

/** Trimmed text capped at `max` characters; blank is null. */
export function cleanText(raw: string | null | undefined, max: number, what: string): string | null {
  const text = raw?.trim() ?? "";
  if (!text) return null;
  if ([...text].length > max) badRequest(`${what} must be at most ${max} characters.`);
  return text;
}

/** Required trimmed text capped at `max` characters. */
export function requireText(raw: string, max: number, what: string): string {
  const text = cleanText(raw, max, what);
  if (text === null) return badRequest(`${what} is required.`);
  return text;
}

const live = (expiresAt: number | null | undefined, nowSecs: number) => expiresAt == null || expiresAt > nowSecs;
const started = (startsAt: number | null | undefined, nowSecs: number) => startsAt == null || startsAt <= nowSecs;

export type AdminClientNotice = ClientNotice & {
  startsAt: number | null;
  scheduled: boolean;
};

function killSwitchView(row: Doc<"killSwitches">): KillSwitch {
  return {
    scope: row.scope,
    ...(row.mode && row.mode !== "paused" && { mode: row.mode }),
    ...(row.channel && { channel: row.channel }),
    belowBuild: row.belowBuild ?? null,
    ...(row.belowPack == null ? {} : { belowPack: row.belowPack }),
    title: row.title ?? null,
    message: row.message ?? null,
    noticeId: row.noticeId ?? null,
    expiresAt: row.expiresAt ?? null,
  };
}

function noticeView(row: Doc<"clientNotices">): ClientNotice {
  return {
    id: row.noticeId,
    revision: row.revision,
    severity: row.severity,
    title: row.title,
    shortMessage: row.shortMessage,
    body: row.body,
    belowBuild: row.belowBuild ?? null,
    minBuild: row.minBuild ?? null,
    channels: row.channels ?? null,
    dismissible: row.dismissible,
    actionLabel: row.actionLabel ?? null,
    actionUrl: row.actionUrl ?? null,
    affectedScopes: [...row.affectedScopes],
    expiresAt: row.expiresAt ?? null,
    updatedAt: row.updatedAt,
  };
}

function versionPolicyView(stored: VersionPolicy | undefined): VersionPolicy {
  const p = stored ?? DEFAULT_VERSION_POLICY;
  return {
    minBuild: p.minBuild,
    latestBuild: p.latestBuild,
    latestVersion: p.latestVersion,
    allowOfflineRead: p.allowOfflineRead,
    playUrl: p.playUrl,
    sideloadUrl: p.sideloadUrl,
    noticeId: p.noticeId,
    note: p.note,
  };
}

/** The version policy row, or null before anything was set. */
export function versionPolicyRow(ctx: Pick<QueryCtx, "db">) {
  return ctx.db
    .query("clientConfig")
    .withIndex("by_key", (q) => q.eq("key", CLIENT_CONFIG_KEY))
    .unique();
}

export function activeHistory(ctx: Pick<QueryCtx, "db">, channel: PackChannel) {
  return ctx.db.query("scriptPackHistory")
    .withIndex("by_channel_status", (q) => q.eq("channel", channel).eq("status", "active"))
    .unique();
}

/** Include a pre-channel advertisement until its first replacement. */
export function packsOf(row: Doc<"clientConfig"> | null): Partial<Record<PackChannel, ScriptPackConfig>> {
  const packs = { ...row?.scriptPacks };
  if (row?.scriptPack) packs[row.scriptPack.channel] ??= row.scriptPack;
  return packs;
}

/** The public payload. `updatedAt` is the newest change across all three tables (disabled
 * switches and removed notices included, so clearing one still moves it). Expired switches and
 * notices are left out; clients also honour `expiresAt` because a cached copy outlives it. */
export async function readPublicClientConfig(ctx: Pick<QueryCtx, "db">, nowSecs = Math.floor(Date.now() / 1000)): Promise<ClientConfigPayload> {
  const policyRow = await versionPolicyRow(ctx);
  const scriptPacks = packsOf(policyRow);
  const switchRows = await ctx.db.query("killSwitches").collect();
  const noticeRows = await ctx.db.query("clientNotices").collect();
  let updatedAt = policyRow?.updatedAt ?? 0;
  for (const row of [...switchRows, ...noticeRows]) updatedAt = Math.max(updatedAt, row.updatedAt);
  const killSwitches = switchRows
    .filter((row) => row.enabled && live(row.expiresAt, nowSecs))
    .map(killSwitchView)
    .sort((a, b) => (a.scope < b.scope ? -1 : a.scope > b.scope ? 1 : 0));
  const notices = noticeRows
    .filter((row) => row.active && started(row.startsAt, nowSecs) && live(row.expiresAt, nowSecs))
    .map(noticeView)
    .sort((a, b) => b.updatedAt - a.updatedAt || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  return {
    schema: 1,
    updatedAt,
    versionPolicy: versionPolicyView(policyRow?.versionPolicy),
    ...(Object.keys(scriptPacks).length > 0 && { scriptPacks }),
    ...(scriptPacks.stable && { scriptPack: scriptPacks.stable }),
    killSwitches,
    notices,
  };
}

/** All active non-expired notices for the Admin Console, including future scheduled ones (`startsAt > now`). */
export async function readAdminNotices(
  ctx: Pick<QueryCtx, "db">,
  nowSecs = Math.floor(Date.now() / 1000),
): Promise<AdminClientNotice[]> {
  const noticeRows = await ctx.db.query("clientNotices").collect();
  return noticeRows
    .filter((row) => row.active && live(row.expiresAt, nowSecs))
    .map((row) => ({
      ...noticeView(row),
      startsAt: row.startsAt ?? null,
      scheduled: !started(row.startsAt, nowSecs),
    }))
    .sort((a, b) => b.updatedAt - a.updatedAt || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
}
