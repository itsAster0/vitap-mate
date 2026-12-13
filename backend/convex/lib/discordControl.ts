// Pure builders for the Discord Control Panel (`/control`): the panel embed and its components,
// the kill-switch / notice / version-policy modals, and parsers for what the modals send back.
// Every custom_id starts with `ctl:`; `discord.ts` checks the admin and guild on each one.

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
  NOTICE_SEVERITIES,
  type NoticeSeverity,
  type VersionPolicy,
} from "./clientConfig";
import { type DiscordMessageData, escapeDiscordMarkdown } from "./discordVerify";
import { type ReleaseSummaryView, formatReleaseControlStatus } from "./releaseFormat";

export const CTL = {
  togglePrefix: "ctl:toggle:",
  flagPrefix: "ctl:flag:",
  autoAccept: "ctl:auto_accept",
  pageSelect: "ctl:page_select",
  noticeAdd: "ctl:notice_add",
  noticeManage: "ctl:notice_manage",
  noticeRemove: "ctl:notice_remove",
  versionPolicy: "ctl:version_policy",
  refresh: "ctl:refresh",
  releasePromoteMenuPrefix: "ctl:release_promote_menu:",
  releasePromoteRunPrefix: "ctl:release_promote:",
  releaseAnnouncePrefix: "ctl:release_announce:",
  releaseSkipPrefix: "ctl:release_skip:",
  releaseCheck: "ctl:release_check",
  killSwitchModalPrefix: "ctl:modal:ks:",
  noticeAddModal: "ctl:modal:notice_add",
  versionPolicyModal: "ctl:modal:version_policy",
  autoAcceptModal: "ctl:modal:auto_accept",
} as const;

export const CONTROL_ACCESS_FLAGS = [INVITE_ONLY_FLAG, SERVER_INVITE_ONLY_FLAG, SERVER_FEATURES_FLAG] as const;
export type ControlAccessFlag = (typeof CONTROL_ACCESS_FLAGS)[number];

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

export const isControlAccessFlag = (key: string): key is ControlAccessFlag =>
  (CONTROL_ACCESS_FLAGS as readonly string[]).includes(key);

const COLOR_OK = 0x57f287;
const COLOR_PAUSED = 0xed4245;
const COLOR_PAGES_PAUSED = 0xfee75c;
const MAX_FIELD = 1024;
export const MAX_EXPIRY_SECS = 90 * 86_400;
const UNIT_SECS: Record<string, number> = { m: 60, h: 3600, d: 86_400 };

const GLOBAL_LABELS: Record<(typeof KNOWN_GLOBAL_SCOPES)[number], string> = {
  vtop_login: "VTOP login",
  vtop_all: "All VTOP",
  vtop_writes: "VTOP writes",
  background_sync: "Background sync",
  vitian_backup: "Vitian backup",
};

/** Row 1 order (login first: the switch most likely needed in a hurry). */
const GLOBAL_ORDER = ["vtop_login", "vtop_all", "vtop_writes", "background_sync", "vitian_backup"] as const;

export const isGlobalScope = (scope: string): scope is (typeof KNOWN_GLOBAL_SCOPES)[number] =>
  (KNOWN_GLOBAL_SCOPES as readonly string[]).includes(scope);
export const isPageScope = (scope: string): boolean => (KNOWN_PAGE_SCOPES as readonly string[]).includes(scope);

function scopeLabel(scope: string): string {
  if (isGlobalScope(scope)) return GLOBAL_LABELS[scope];
  return scope.startsWith("page:") ? scope.slice("page:".length).replace(/_/g, " ") : scope;
}

function clip(text: string, max: number): string {
  const chars = [...text];
  return chars.length <= max ? text : `${chars.slice(0, max - 1).join("")}…`;
}

function pausedDetail(ks: KillSwitch): string {
  const parts = [ks.belowBuild !== null ? `< ${ks.belowBuild}` : "all builds"];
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
    return ks ? `🔴 \`${scope}\` paused (${pausedDetail(ks)})` : `🟢 \`${scope}\` active`;
  });
  const others = config.killSwitches.filter((ks) => !isGlobalScope(ks.scope));
  lines.push(...(others.length === 0 ? ["No pages paused."] : others.map((ks) => `⏸️ \`${ks.scope}\` paused (${pausedDetail(ks)})`)));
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

/** The persistent Control Panel message. */
export function controlPanelMessage(
  config: ClientConfigPayload,
  accessFlags: AccessFlagsSnapshot = DEFAULT_ACCESS_FLAGS,
  autoAccept: AutoAcceptStatus = DEFAULT_AUTO_ACCEPT,
  release: ReleaseSummaryView | null = null,
): DiscordMessageData {
  const byScope = switchesByScope(config);
  const anyGlobalPaused = GLOBAL_ORDER.some((s) => byScope.has(s)) || !accessFlags.serverFeatures;
  const color = anyGlobalPaused ? COLOR_PAUSED : config.killSwitches.length > 0 ? COLOR_PAGES_PAUSED : COLOR_OK;
  const embed: Record<string, unknown> = {
    title: "Vitap Mate Control Panel",
    color,
    fields: [
      { name: "Version policy", value: clip(versionLines(config.versionPolicy), MAX_FIELD) },
      { name: "Release", value: clip(formatReleaseControlStatus(release), MAX_FIELD) },
      { name: "Kill-switches", value: clip(switchLines(config), MAX_FIELD) },
      { name: "Access & invite flags", value: clip(accessFlagLines(accessFlags, autoAccept), MAX_FIELD) },
      { name: `Active notices (${config.notices.length})`, value: clip(noticeLines(config), MAX_FIELD) },
    ],
    footer: { text: "Pause & Auto-accept open a form; resume and access flags are one tap." },
  };
  if (config.updatedAt > 0) embed.timestamp = new Date(config.updatedAt * 1000).toISOString();
  const components: Array<Record<string, unknown>> = [
      {
        type: 1,
        components: GLOBAL_ORDER.map((scope) => {
          const paused = byScope.has(scope);
          return {
            type: 2,
            style: paused ? 3 : 2,
            label: `${paused ? "Resume" : "Pause"} ${GLOBAL_LABELS[scope]}`,
            custom_id: `${CTL.togglePrefix}${scope}`,
          };
        }),
      },
      {
        type: 1,
        components: [
          {
            type: 3,
            custom_id: CTL.pageSelect,
            placeholder: "Pause or resume a page…",
            min_values: 1,
            max_values: 1,
            options: KNOWN_PAGE_SCOPES.map((scope) => {
              const ks = byScope.get(scope);
              return {
                label: scopeLabel(scope),
                value: scope,
                description: clip(ks ? `Paused (${ks.belowBuild !== null ? `< ${ks.belowBuild}` : "all builds"}) · pick to resume` : "Active · pick to pause", 100),
                emoji: { name: ks ? "⏸️" : "🟢" },
              };
            }),
          },
        ],
      },
      {
        type: 1,
        components: [
          { type: 2, style: 1, label: "Add notice", custom_id: CTL.noticeAdd },
          { type: 2, style: 2, label: "Manage notices", custom_id: CTL.noticeManage },
          { type: 2, style: 2, label: "Version policy", custom_id: CTL.versionPolicy },
          { type: 2, style: 2, label: "Refresh", custom_id: CTL.refresh },
        ],
      },
      {
        type: 1,
        components: [
          {
            type: 2,
            style: accessFlags.inviteOnly ? 1 : 2,
            label: `Invite-only: ${accessFlags.inviteOnly ? "ON" : "OFF"}`,
            custom_id: `${CTL.flagPrefix}${INVITE_ONLY_FLAG}`,
          },
          {
            type: 2,
            style: accessFlags.serverInviteOnly ? 1 : 2,
            label: `Server invite: ${accessFlags.serverInviteOnly ? "ON" : "OFF"}`,
            custom_id: `${CTL.flagPrefix}${SERVER_INVITE_ONLY_FLAG}`,
          },
          {
            type: 2,
            style: accessFlags.serverFeatures ? 3 : 4,
            label: `Server features: ${accessFlags.serverFeatures ? "ON" : "OFF"}`,
            custom_id: `${CTL.flagPrefix}${SERVER_FEATURES_FLAG}`,
          },
          {
            type: 2,
            style: autoAccept.active ? 3 : 2,
            label: `Auto-accept: ${autoAccept.active ? "ON" : "OFF"}`,
            custom_id: CTL.autoAccept,
          },
        ],
      },
  ];
  if (release?.status === "pending") {
    components.push({
      type: 1,
      components: [
        {
          type: 2,
          style: 1,
          label: "Promote…",
          custom_id: `${CTL.releasePromoteMenuPrefix}${release.versionCode}`,
        },
        {
          type: 2,
          style: 3,
          label: clip(`Announce ${release.versionName}`, 80),
          custom_id: `${CTL.releaseAnnouncePrefix}${release.versionCode}`,
        },
        {
          type: 2,
          style: 2,
          label: "Check Play",
          custom_id: CTL.releaseCheck,
        },
        {
          type: 2,
          style: 4,
          label: clip(`Skip ${release.versionName}`, 80),
          custom_id: `${CTL.releaseSkipPrefix}${release.versionCode}`,
        },
      ],
    });
  } else if (
    release?.status === "announced" &&
    release.rolloutFraction !== null &&
    release.rolloutFraction < 1
  ) {
    components.push({
      type: 1,
      components: [
        {
          type: 2,
          style: 1,
          label: clip(`Widen ${release.versionName} → 100%`, 80),
          custom_id: `${CTL.releasePromoteRunPrefix}${release.versionCode}:widen:1`,
        },
        {
          type: 2,
          style: 2,
          label: "Check Play",
          custom_id: CTL.releaseCheck,
        },
      ],
    });
  }
  return {
    embeds: [embed],
    components,
    allowed_mentions: { parse: [] },
  };
}

export type ParsedReleasePromote = {
  versionCode: number;
  action: "testing" | "production" | "widen";
  rollout: number;
};

/** Parses `ctl:release_promote:<versionCode>:<action>:<rollout>`. */
export function parseReleasePromoteId(customId: string): ParsedReleasePromote | null {
  if (!customId.startsWith(CTL.releasePromoteRunPrefix)) return null;
  const parts = customId.slice(CTL.releasePromoteRunPrefix.length).split(":");
  if (parts.length !== 3) return null;
  const [rawCode, action, rawRollout] = parts;
  if (!/^\d{1,12}$/.test(rawCode)) return null;
  if (action !== "testing" && action !== "production" && action !== "widen") return null;
  const rollout = Number(rawRollout);
  if (!Number.isFinite(rollout) || rollout <= 0 || rollout > 1) return null;
  return { versionCode: Number(rawCode), action, rollout };
}

/** Ephemeral promotion & rollout picker for a pending release. */
export function releasePromoteMenu(release: ReleaseSummaryView): DiscordMessageData {
  return {
    flags: 64,
    content: [
      `Promote **${escapeDiscordMarkdown(release.versionName)}** (\`${release.versionCode}\`) on Google Play:`,
      "• **Testing** promotes `internal` → `friends`, `alpha`, `beta`.",
      "• **Prod 20% / Prod 100%** promotes `internal` → testing tracks → `production`.",
      "• **Widen → 100%** expands an already-published staged rollout.",
      "_Automatically refuses if production currently has a release `IN_REVIEW`._",
    ].join("\n"),
    components: [
      {
        type: 1,
        components: [
          {
            type: 2,
            style: 2,
            label: "Testing",
            custom_id: `${CTL.releasePromoteRunPrefix}${release.versionCode}:testing:1`,
          },
          {
            type: 2,
            style: 1,
            label: "Prod 20%",
            custom_id: `${CTL.releasePromoteRunPrefix}${release.versionCode}:production:0.2`,
          },
          {
            type: 2,
            style: 3,
            label: "Prod 100%",
            custom_id: `${CTL.releasePromoteRunPrefix}${release.versionCode}:production:1`,
          },
          {
            type: 2,
            style: 2,
            label: "Widen → 100%",
            custom_id: `${CTL.releasePromoteRunPrefix}${release.versionCode}:widen:1`,
          },
        ],
      },
    ],
    allowed_mentions: { parse: [] },
  };
}

/** `/control status`: the same facts as plain text. */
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

type TextInput = { id: string; label: string; style?: 1 | 2; required?: boolean; value?: string; placeholder?: string; maxLength?: number };

function modal(customId: string, title: string, inputs: TextInput[]): Response {
  return Response.json({
    type: 9,
    data: {
      custom_id: customId,
      title: clip(title, 45),
      components: inputs.map((input) => ({
        type: 1,
        components: [
          {
            type: 4,
            custom_id: input.id,
            label: input.label,
            style: input.style ?? 1,
            required: input.required ?? false,
            ...(input.maxLength ? { max_length: input.maxLength } : {}),
            ...(input.placeholder ? { placeholder: input.placeholder } : {}),
            ...(input.value ? { value: input.value } : {}),
          },
        ],
      })),
    },
  });
}

export function killSwitchModal(scope: string): Response {
  return modal(`${CTL.killSwitchModalPrefix}${scope}`, `Pause ${scopeLabel(scope)}`, [
    { id: "below_build", label: "Below build (blank = all builds)", placeholder: "e.g. 3002607", maxLength: 12 },
    { id: "expires", label: "Expires in (blank = no expiry)", placeholder: "e.g. 30m, 6h or 2d", maxLength: 10 },
    { id: "title", label: "Title (optional)", maxLength: 100 },
    { id: "message", label: "Message (optional)", style: 2, maxLength: 500 },
  ]);
}

export function noticeAddModal(): Response {
  return modal(CTL.noticeAddModal, "Add notice", [
    { id: "title", label: "Title", required: true, maxLength: 100 },
    { id: "message", label: "Message", style: 2, required: true, maxLength: 200 },
    { id: "severity", label: "Severity (info | warning | danger)", value: "info", maxLength: 10 },
    { id: "below_build", label: "Below build (blank = all builds)", placeholder: "e.g. 3002607", maxLength: 12 },
    { id: "expires", label: 'Expires in (+ "sticky" = no dismiss)', placeholder: "e.g. 30m, 6h, 2d or 2d sticky", maxLength: 20 },
  ]);
}

export function versionPolicyModal(p: VersionPolicy): Response {
  return modal(CTL.versionPolicyModal, "Version policy", [
    { id: "min_build", label: "Min build (blank = none)", value: p.minBuild?.toString(), maxLength: 12 },
    { id: "latest_build", label: "Latest build (blank = none)", value: p.latestBuild?.toString(), maxLength: 12 },
    { id: "latest_version", label: "Latest version (blank = none)", value: p.latestVersion ?? undefined, maxLength: 32 },
    { id: "sideload_url", label: "Sideload URL (blank = default)", value: p.sideloadUrl, maxLength: 2048 },
    { id: "note", label: "Note (blank = none)", style: 2, value: p.note ?? undefined, maxLength: 500 },
  ]);
}

export function autoAcceptModal(): Response {
  return modal(CTL.autoAcceptModal, "Enable Auto-accept", [
    { id: "duration", label: "Duration (blank = no time limit)", placeholder: "e.g. 30m, 6h or 2d", maxLength: 16 },
    { id: "count", label: "Max requests (blank = unlimited)", placeholder: "e.g. 10 or 50", maxLength: 6 },
  ]);
}

/** Ephemeral picker for removing an active notice. */
export function noticeRemoveMenu(config: ClientConfigPayload): DiscordMessageData {
  return {
    content: "Pick a notice to remove:",
    flags: 64,
    components: [
      {
        type: 1,
        components: [
          {
            type: 3,
            custom_id: CTL.noticeRemove,
            placeholder: "Remove a notice…",
            min_values: 1,
            max_values: 1,
            options: config.notices.slice(0, 25).map((n) => ({
              label: clip(n.title, 100),
              value: n.id,
              description: clip(`[${n.severity}] ${n.id} · rev ${n.revision}`, 100),
            })),
          },
        ],
      },
    ],
    allowed_mentions: { parse: [] },
  };
}

// ---- modal input parsing ------------------------------------------------------------------

export type Parsed<T> = { ok: true; value: T } | { ok: false; error: string };

/** Blank is null; otherwise a positive whole build number. */
export function parseOptionalBuild(raw: string | undefined, what: string): Parsed<number | null> {
  const text = raw?.trim() ?? "";
  if (!text) return { ok: true, value: null };
  if (!/^\d{1,15}$/.test(text) || Number(text) < 1) return { ok: false, error: `${what} must be a positive whole number.` };
  return { ok: true, value: Number(text) };
}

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

export function parseSeverity(raw: string | undefined): Parsed<NoticeSeverity> {
  const text = (raw?.trim() || "info").toLowerCase();
  return (NOTICE_SEVERITIES as readonly string[]).includes(text)
    ? { ok: true, value: text as NoticeSeverity }
    : { ok: false, error: "Severity must be info, warning or danger." };
}

/** The notice modal's last field: a duration and/or the word `sticky` (not dismissible). */
export function parseNoticeExpiry(raw: string | undefined, nowSecs: number): Parsed<{ expiresAt: number | null; dismissible: boolean }> {
  const tokens = (raw ?? "").trim().toLowerCase().split(/[\s,]+/).filter(Boolean);
  const sticky = tokens.includes("sticky");
  const rest = tokens.filter((t) => t !== "sticky");
  if (rest.length > 1) return { ok: false, error: 'Expiry takes a duration and optionally the word "sticky".' };
  const expiry = parseExpiry(rest[0], nowSecs);
  if (!expiry.ok) return expiry;
  return { ok: true, value: { expiresAt: expiry.value, dismissible: !sticky } };
}
