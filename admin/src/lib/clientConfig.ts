import type { Tone } from "./packs";
import type {
  AdminClientNotice,
  AdminOverview,
  ClientNotice,
  KillSwitch,
  NoticeChannel,
  NoticeSeverity,
  PackChannel,
  ScopeMode,
} from "./types";

export const SCOPE_MODE_LABEL: Record<ScopeMode, string> = {
  paused: "Paused",
  cache_only: "Cache only",
  background_off: "Background off",
  route_direct: "Direct route",
  route_proxy: "Proxy route",
  backup_first: "VITian backup first",
};

export const SCOPE_MODE_HINT: Record<ScopeMode, string> = {
  paused: "Stops the scope; students see the message and saved data.",
  cache_only: "Shows saved data only and sends nothing to VTOP for this scope.",
  background_off: "Loads when the student opens it, but skips background sync.",
  route_direct: "Forces the direct VTOP route and skips the proxy.",
  route_proxy: "Forces the proxy route and skips direct.",
  backup_first: "Serves the VITian backup first and asks VTOP after.",
};

export const SCOPE_MODE_TONE: Record<ScopeMode, Tone> = {
  paused: "danger",
  cache_only: "warn",
  background_off: "info",
  route_direct: "accent",
  route_proxy: "accent",
  backup_first: "info",
};

/** A switch without a mode predates graduated modes and pauses its scope. */
export const modeOf = (ks: Pick<KillSwitch, "mode">): ScopeMode => ks.mode ?? "paused";

// Mirrors ROUTE_SCOPES in rust/vmate-domain/src/client_config.rs.
const ROUTE_SCOPES: Record<string, string> = {
  attendance: "page:attendance",
  timetable: "page:timetable",
  marks: "page:marks",
  exams: "page:exams",
  grades: "page:grade_history",
  calendar: "page:academic_calendar",
  outing: "page:outing_general",
  biometric: "page:biometric",
  coursepage: "page:course_page",
  profile: "page:profile",
};

export function routeToScope(route: string | null | undefined): string | null {
  if (!route) return null;
  return ROUTE_SCOPES[route.trim().toLowerCase()] ?? null;
}

/** `screens/attendance.luau` → `page:attendance`, when the entry names a known page scope. */
export function entryToPageScope(entry: string, pages: readonly string[]): string | null {
  const base = entry.split("/").pop()?.replace(/\.luau?$/, "").trim().toLowerCase() ?? "";
  if (!base) return null;
  const routed = routeToScope(base);
  if (routed && pages.includes(routed)) return routed;
  return pages.find((p) => p === `page:${base}`) ?? pages.find((p) => p.slice(5).startsWith(base)) ?? null;
}

const SEVERITY_RANK: Record<NoticeSeverity, number> = { info: 0, warning: 1, danger: 2 };

export type UpdateStatus = "required" | "optional" | "current";

export type NoticeSkip =
  | "scheduled"
  | "expired"
  | "below-build"
  | "min-build"
  | "channel";

export interface SimulatedConfig {
  update: UpdateStatus;
  notices: AdminClientNotice[];
  skipped: Array<{ notice: AdminClientNotice; reason: NoticeSkip }>;
  /** Every switch that applies to this phone, one per scope; `modeOf` gives how it degrades. */
  paused: KillSwitch[];
  /** Effective mode per matching scope. */
  modes: Record<string, ScopeMode>;
  /** Switches this phone escapes only because of its script pack (version or channel). */
  spared: Array<{ ks: KillSwitch; reason: "pack-version" | "pack-channel" }>;
}

/** The script pack one simulated phone runs. */
export interface SimulatedPack {
  version: number;
  channel: PackChannel;
}

const asAdmin = (n: ClientNotice | AdminClientNotice): AdminClientNotice =>
  "startsAt" in n ? n : { ...n, startsAt: null, scheduled: false };

export const allNoticesOf = (data: AdminOverview): AdminClientNotice[] => data.allNotices ?? data.config.notices.map(asAdmin);

const expired = (expiresAt: number | null, now: number) => expiresAt !== null && now >= expiresAt;
const matchesBelow = (below: number | null, build: number) => below === null || (build > 0 && build < below);
const matchesMin = (min: number | null, build: number) => min === null || (build > 0 && build >= min);

function skipReason(n: AdminClientNotice, build: number, channel: NoticeChannel, now: number): NoticeSkip | null {
  if (n.startsAt !== null && now < n.startsAt) return "scheduled";
  if (expired(n.expiresAt, now)) return "expired";
  if (!matchesBelow(n.belowBuild, build)) return "below-build";
  if (!matchesMin(n.minBuild, build)) return "min-build";
  if (n.channels && n.channels.length > 0 && !n.channels.includes(channel)) return "channel";
  return null;
}

// Mirrors `kill_switch_blocked` in rust/vmate-domain/src/pack_state.rs: no threshold pauses every pack.
const matchesPack = (below: number | null | undefined, version: number) => below == null || version < below;
const matchesPackChannel = (only: PackChannel | null | undefined, channel: PackChannel) => !only || only === channel;

/** What one phone sees, following `evaluate_client_config` (the server also hides notices before `startsAt`). */
export function simulateConfig(
  data: AdminOverview,
  build: number,
  channel: NoticeChannel,
  now: number,
  pack: SimulatedPack = { version: 0, channel: "stable" },
): SimulatedConfig {
  const vp = data.config.versionPolicy;
  const required = vp.minBuild !== null && build > 0 && build < vp.minBuild;
  const optional = vp.latestBuild !== null && build > 0 && build < vp.latestBuild;

  const notices: AdminClientNotice[] = [];
  const skipped: SimulatedConfig["skipped"] = [];
  for (const n of allNoticesOf(data)) {
    if (!n.id.trim() || !n.title.trim()) continue;
    const reason = skipReason(n, build, channel, now);
    if (reason) skipped.push({ notice: n, reason });
    else notices.push(n);
  }
  notices.sort(
    (a, b) =>
      SEVERITY_RANK[b.severity] - SEVERITY_RANK[a.severity] || b.updatedAt - a.updatedAt || a.id.localeCompare(b.id),
  );

  const seen = new Set<string>();
  const spared: SimulatedConfig["spared"] = [];
  const paused = data.config.killSwitches.filter((ks) => {
    const scope = ks.scope.trim();
    if (!scope || expired(ks.expiresAt, now) || !matchesBelow(ks.belowBuild, build) || seen.has(scope)) return false;
    if (!matchesPackChannel(ks.channel, pack.channel)) {
      spared.push({ ks, reason: "pack-channel" });
      return false;
    }
    if (!matchesPack(ks.belowPack, pack.version)) {
      spared.push({ ks, reason: "pack-version" });
      return false;
    }
    seen.add(scope);
    return true;
  });

  const modes: Record<string, ScopeMode> = {};
  for (const ks of paused) modes[ks.scope.trim()] = modeOf(ks);

  return { update: required ? "required" : optional ? "optional" : "current", notices, skipped, paused, modes, spared };
}

/** Unix seconds → value for `<input type="datetime-local">`, in local time. */
export function toLocalInput(unixSecs: number | null): string {
  if (!unixSecs) return "";
  const d = new Date(unixSecs * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function fromLocalInput(value: string): number | null {
  if (!value.trim()) return null;
  const ms = new Date(value).getTime();
  return Number.isFinite(ms) ? Math.floor(ms / 1000) : null;
}
