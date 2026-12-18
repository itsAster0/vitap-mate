// Pure helpers for minimal Discord `/control` status output, auto-accept resolution, and CLI/slash
// duration/count parsing. Full Control Panel editing lives in the Admin Web Dashboard (`admin/`).

import {
  type AccessFlagsSnapshot,
  INVITE_ONLY_FLAG,
  SERVER_FEATURES_FLAG,
  SERVER_INVITE_ONLY_FLAG,
} from "./access";
import {
  type ClientConfigPayload,
  type KillSwitch,
  KNOWN_GLOBAL_SCOPES,
  KNOWN_PAGE_SCOPES,
  type VersionPolicy,
} from "./clientConfig";
import { escapeDiscordMarkdown } from "./discordVerify";
import { type ReleaseSummaryView, formatReleaseControlStatus } from "./releaseFormat";

export const DEFAULT_ACCESS_FLAGS: AccessFlagsSnapshot = {
  inviteOnly: false,
  serverInviteOnly: false,
  serverFeatures: true,
};

export type AutoAcceptStored = {
  enabled: boolean;
  expiresAt?: number;
  remaining?: number;
  limit?: number;
  enabledBy?: string;
  updatedAt: number;
};

export type AutoAcceptStatus = {
  active: boolean;
  expiresAt: number | null;
  remaining: number | null;
  limit: number | null;
};

export const DEFAULT_AUTO_ACCEPT: AutoAcceptStatus = {
  active: false,
  expiresAt: null,
  remaining: null,
  limit: null,
};

export const MAX_AUTO_ACCEPT_COUNT = 10_000;
export const MAX_EXPIRY_SECS = 90 * 86_400;
const UNIT_SECS: Record<string, number> = { m: 60, h: 3600, d: 86_400 };

/** Display order for global kill-switches (login first: the switch most likely needed in a hurry). */
const GLOBAL_ORDER = ["vtop_login", "vtop_all", "vtop_writes", "background_sync", "vitian_backup"] as const;

export const isGlobalScope = (scope: string): scope is (typeof KNOWN_GLOBAL_SCOPES)[number] =>
  (KNOWN_GLOBAL_SCOPES as readonly string[]).includes(scope);
export const isPageScope = (scope: string): boolean => (KNOWN_PAGE_SCOPES as readonly string[]).includes(scope);

export function resolveAutoAccept(stored: AutoAcceptStored | undefined, nowSecs: number): AutoAcceptStatus {
  if (!stored || !stored.enabled) return DEFAULT_AUTO_ACCEPT;
  const expiresAt = stored.expiresAt ?? null;
  const remaining = stored.remaining ?? null;
  const limit = stored.limit ?? null;
  if (expiresAt !== null && expiresAt <= nowSecs) return DEFAULT_AUTO_ACCEPT;
  if (remaining !== null && remaining <= 0) return DEFAULT_AUTO_ACCEPT;
  return { active: true, expiresAt, remaining, limit };
}

export function formatAutoAcceptDetail(status: AutoAcceptStatus): string {
  if (!status.active) return "OFF";
  const parts: string[] = [];
  if (status.remaining !== null) {
    parts.push(status.limit !== null ? `${status.remaining}/${status.limit} left` : `${status.remaining} left`);
  }
  if (status.expiresAt !== null) {
    parts.push(`ends <t:${status.expiresAt}:R>`);
  }
  return parts.length > 0 ? `ON (${parts.join(" · ")})` : "ON (no limit)";
}

function clip(text: string, max: number): string {
  const chars = [...text];
  return chars.length <= max ? text : `${chars.slice(0, max - 1).join("")}…`;
}

function pausedDetail(ks: KillSwitch): string {
  const parts = [ks.belowBuild !== null ? `< ${ks.belowBuild}` : "all builds"];
  if (ks.channel) parts.push(ks.channel);
  if (ks.belowPack !== undefined) parts.push(`pack < ${ks.belowPack}`);
  if (ks.expiresAt !== null) parts.push(`lifts <t:${ks.expiresAt}:R>`);
  return parts.join(" · ");
}

export function switchesByScope(config: ClientConfigPayload): Map<string, KillSwitch> {
  return new Map(config.killSwitches.map((ks) => [ks.scope, ks]));
}

function versionLines(p: VersionPolicy): string {
  const latest =
    p.latestVersion || p.latestBuild !== null ? `${p.latestVersion ?? "?"}${p.latestBuild !== null ? ` (${p.latestBuild})` : ""}` : "not set";
  return [
    `Min build: ${p.minBuild ?? "none"}`,
    `Latest: ${latest}`,
    `Offline read: ${p.allowOfflineRead ? "allowed" : "blocked"}`,
    `Sideload: ${p.sideloadUrl}`,
    ...(p.note ? [`Note: ${escapeDiscordMarkdown(p.note)}`] : []),
  ].join("\n");
}

function switchLines(config: ClientConfigPayload): string {
  const byScope = switchesByScope(config);
  const lines = GLOBAL_ORDER.map((scope) => {
    const ks = byScope.get(scope);
    return ks ? `🔴 \`${scope}\` ${ks.mode ?? "paused"} (${pausedDetail(ks)})` : `🟢 \`${scope}\` active`;
  });
  const others = config.killSwitches.filter((ks) => !isGlobalScope(ks.scope));
  lines.push(...(others.length === 0 ? ["No pages paused."] : others.map((ks) => `⏸️ \`${ks.scope}\` ${ks.mode ?? "paused"} (${pausedDetail(ks)})`)));
  return lines.join("\n");
}

function accessFlagLines(flags: AccessFlagsSnapshot, autoAccept: AutoAcceptStatus): string {
  const serverInviteDetail = flags.serverInviteOnly
    ? "ON (server features)"
    : flags.inviteOnly
      ? "OFF (covered by invite_only)"
      : "OFF";
  return [
    `${flags.inviteOnly ? "🔒" : "🔓"} \`${INVITE_ONLY_FLAG}\` ${flags.inviteOnly ? "ON (whole app)" : "OFF"}`,
    `${flags.serverInviteOnly ? "🔒" : "🔓"} \`${SERVER_INVITE_ONLY_FLAG}\` ${serverInviteDetail}`,
    `${flags.serverFeatures ? "🟢" : "🔴"} \`${SERVER_FEATURES_FLAG}\` ${flags.serverFeatures ? "ON" : "OFF"}`,
    `${autoAccept.active ? "⚡" : "⚪"} \`auto_accept\` ${formatAutoAcceptDetail(autoAccept)}`,
  ].join("\n");
}

function noticeLines(config: ClientConfigPayload): string {
  if (config.notices.length === 0) return "None.";
  return config.notices
    .map((n) => `• **[${n.severity}]** ${escapeDiscordMarkdown(clip(n.title, 80))} — \`${n.id}\` rev ${n.revision}${n.expiresAt !== null ? ` · ends <t:${n.expiresAt}:R>` : ""}`)
    .join("\n");
}

/** `/control status`: plain-text summary of client config, flags, auto-accept, and latest release. */
export function controlStatusText(
  config: ClientConfigPayload,
  accessFlags: AccessFlagsSnapshot = DEFAULT_ACCESS_FLAGS,
  autoAccept: AutoAcceptStatus = DEFAULT_AUTO_ACCEPT,
  release: ReleaseSummaryView | null = null,
): string {
  return [
    "**Version policy**",
    versionLines(config.versionPolicy),
    "",
    "**Release**",
    formatReleaseControlStatus(release),
    "",
    "**Kill-switches**",
    switchLines(config),
    "",
    "**Access & invite flags**",
    accessFlagLines(accessFlags, autoAccept),
    "",
    `**Active notices (${config.notices.length})**`,
    noticeLines(config),
  ].join("\n");
}

// ---- slash input parsing ------------------------------------------------------------------

export type Parsed<T> = { ok: true; value: T } | { ok: false; error: string };

/** Blank is unlimited (null); otherwise a positive whole number up to MAX_AUTO_ACCEPT_COUNT. */
export function parseOptionalCount(raw: string | undefined): Parsed<number | null> {
  const text = raw?.trim() ?? "";
  if (!text) return { ok: true, value: null };
  if (!/^\d{1,6}$/.test(text)) {
    return { ok: false, error: `Count must be a whole number between 1 and ${MAX_AUTO_ACCEPT_COUNT}.` };
  }
  const n = Number(text);
  if (n < 1 || n > MAX_AUTO_ACCEPT_COUNT) {
    return { ok: false, error: `Count must be a whole number between 1 and ${MAX_AUTO_ACCEPT_COUNT}.` };
  }
  return { ok: true, value: n };
}

/** Blank is no expiry; otherwise a duration like `30m`, `6h`, `2d` (bare number = hours, decimals allowed, up to 90 days) from `nowSecs`. */
export function parseExpiry(raw: string | undefined, nowSecs: number): Parsed<number | null> {
  const text = raw?.trim().toLowerCase() ?? "";
  if (!text) return { ok: true, value: null };
  const m = /^(\d+(?:\.\d+)?)\s*([mhd]?)$/.exec(text);
  const secs = m ? Number(m[1]) * UNIT_SECS[m[2] || "h"] : NaN;
  if (!(secs > 0) || secs > MAX_EXPIRY_SECS) {
    return { ok: false, error: "Expiry must be like 30m, 6h or 2d (bare number = hours), up to 90d." };
  }
  return { ok: true, value: nowSecs + Math.max(60, Math.round(secs)) };
}
