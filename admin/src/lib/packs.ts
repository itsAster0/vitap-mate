import type {
  PackChannel,
  PackErrorKind,
  PackErrorPhase,
  PackHealth,
  PackSlot,
  PublishScriptPackArgs,
  ScriptPackConfig,
} from "./types";

export type Tone = "ok" | "warn" | "danger" | "info" | "accent" | "neutral";

export const CHANNEL_LABEL: Record<PackChannel, string> = { dev: "Dev", preview: "Preview", stable: "Stable" };
export const CHANNEL_TONE: Record<PackChannel, Tone> = { dev: "info", preview: "warn", stable: "accent" };

export const HEALTH_LABEL: Record<PackHealth, string> = {
  confirmed: "Confirmed",
  pending: "Pending",
  rolled_back: "Rolled back",
  safe_mode: "Safe mode",
};
export const HEALTH_TONE: Record<PackHealth, Tone> = {
  confirmed: "ok",
  pending: "warn",
  rolled_back: "danger",
  safe_mode: "danger",
};

export const SLOT_LABEL: Record<PackSlot, string> = {
  embedded: "Embedded",
  slot_a: "Slot A",
  slot_b: "Slot B",
  dev_override: "Dev override",
};

export const PHASE_LABEL: Record<PackErrorPhase, string> = {
  compile: "Compile",
  init: "Init",
  view: "View",
  update: "Update",
  parse: "Parse",
  diff: "Diff",
  theme: "Theme",
  lower: "Lower",
  budget: "Budget",
  oom: "Out of memory",
};
/** `parse` failures usually mean VTOP's HTML changed rather than a script bug. */
export const PHASE_TONE: Record<PackErrorPhase, Tone> = {
  compile: "danger",
  init: "danger",
  view: "danger",
  update: "danger",
  parse: "warn",
  diff: "danger",
  theme: "neutral",
  lower: "danger",
  budget: "warn",
  oom: "danger",
};
export const ERROR_KIND_LABEL: Record<PackErrorKind, string> = {
  lua_error: "Lua error",
  prop_error: "Prop error",
  budget_exceeded: "Budget exceeded",
  oom: "Out of memory",
  parse_error: "Parse error",
  ir_limit: "IR limit",
  timeout: "Timeout",
};

export const ROLLOUT_PRESETS = [10, 25, 50, 100] as const;

export const shortSha = (sha: string | null | undefined): string => (sha ? sha.slice(0, 8) : "—");
export const packLabel = (version: number, sha: string): string => `v${version} · ${shortSha(sha)}`;

export const isSha256 = (s: string): boolean => /^[0-9a-f]{64}$/.test(s);
/** A search box value that reads as a pack hash prefix rather than a regno. */
export const isShaPrefix = (s: string): boolean => /^[0-9a-f]{6,64}$/i.test(s.trim()) && /[a-f]/i.test(s.trim());

export function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) return "—";
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(2)} MB`;
}

export function prettyJson(raw: string): string {
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

/** Every channel's live pack, from the multi-channel map or the legacy single `scriptPack`. */
export function configuredPacks(config: {
  scriptPack?: ScriptPackConfig | null;
  scriptPacks?: Partial<Record<PackChannel, ScriptPackConfig | null>>;
}): Partial<Record<PackChannel, ScriptPackConfig>> {
  const out: Partial<Record<PackChannel, ScriptPackConfig>> = {};
  for (const [ch, pack] of Object.entries(config.scriptPacks ?? {})) if (pack) out[ch as PackChannel] = pack;
  if (config.scriptPack && !out[config.scriptPack.channel]) out[config.scriptPack.channel] = config.scriptPack;
  return out;
}

// ---- Publish form ------------------------------------------------------------------------------

export interface PackDraft {
  channel: PackChannel;
  version: string;
  api: string;
  minEngine: string;
  archiveSha256: string;
  contentSha256: string;
  archiveBytes: string;
  url: string;
  manifestJson: string;
  signatureB64: string;
  rolloutPct: string;
  pinnedSha256: string;
  notes: string;
}

export const emptyDraft = (channel: PackChannel): PackDraft => ({
  channel,
  version: "",
  api: "",
  minEngine: "",
  archiveSha256: "",
  contentSha256: "",
  archiveBytes: "",
  url: "",
  manifestJson: "",
  signatureB64: "",
  rolloutPct: channel === "stable" ? "10" : "100",
  pinnedSha256: "",
  notes: "",
});

type Json = Record<string, unknown>;
const isObj = (v: unknown): v is Json => typeof v === "object" && v !== null && !Array.isArray(v);
const str = (v: unknown): string | null => (typeof v === "string" ? v : typeof v === "number" ? String(v) : null);
const pick = (src: Json, ...keys: string[]): string | null => {
  for (const k of keys) {
    const s = str(src[k]);
    if (s !== null && s !== "") return s;
  }
  return null;
};

/**
 * Fills a draft from pasted JSON: a `pack_build --sign` bundle (`manifestJson` + `signatureB64` and
 * friends) or a bare manifest. A bare manifest is kept byte for byte, since the signature covers it.
 */
export function applyBundle(draft: PackDraft, raw: string): { draft: PackDraft; filled: string[]; warning: string | null } {
  const text = raw.trim();
  const parsed: unknown = JSON.parse(text);
  if (!isObj(parsed)) throw new Error("Paste a JSON object.");

  let manifestText: string | null = null;
  let warning: string | null = null;
  if (typeof parsed.manifestJson === "string") manifestText = parsed.manifestJson;
  else if (typeof parsed.manifest === "string") manifestText = parsed.manifest;
  else if (isObj(parsed.manifest)) {
    manifestText = JSON.stringify(parsed.manifest);
    warning = "The manifest came as an object and was re-serialised. Check it matches the bytes that were signed.";
  } else if ("packId" in parsed && "archiveSha256" in parsed) manifestText = text;

  let manifest: Json = {};
  if (manifestText) {
    try {
      const m: unknown = JSON.parse(manifestText);
      if (isObj(m)) manifest = m;
    } catch {
      warning = "The bundle's manifest isn't valid JSON.";
    }
  }
  // Top-level bundle fields win; the manifest fills whatever the bundle leaves out.
  const both = (...keys: string[]) => pick(parsed, ...keys) ?? pick(manifest, ...keys);

  const next = { ...draft };
  const filled: string[] = [];
  const set = (key: keyof Omit<PackDraft, "channel">, value: string | null) => {
    if (value === null) return;
    next[key] = value;
    filled.push(key);
  };
  const ch = pick(parsed, "channel");
  if (ch === "dev" || ch === "preview" || ch === "stable") {
    next.channel = ch;
    filled.push("channel");
  }
  set("version", both("version"));
  set("api", both("api"));
  set("minEngine", both("minEngine", "min_engine"));
  set("archiveSha256", both("archiveSha256", "sha256")?.toLowerCase() ?? null);
  set("contentSha256", both("contentSha256")?.toLowerCase() ?? null);
  set("archiveBytes", both("archiveBytes", "bytes"));
  set("url", pick(parsed, "url", "archiveUrl"));
  set("manifestJson", manifestText);
  set("signatureB64", pick(parsed, "signatureB64", "signature", "sig"));
  set("rolloutPct", pick(parsed, "rolloutPct"));
  set("pinnedSha256", pick(parsed, "pinnedSha256")?.toLowerCase() ?? null);
  set("notes", pick(parsed, "notes"));
  return { draft: next, filled, warning };
}

const int = (s: string, min: number, max = Number.MAX_SAFE_INTEGER): number | null => {
  const t = s.trim();
  if (!/^\d+$/.test(t)) return null;
  const n = Number(t);
  return n >= min && n <= max ? n : null;
};

export type DraftErrors = Partial<Record<keyof PackDraft, string>>;

/** Checks a draft the way phones will: numbers, hashes, https URL, and a manifest that agrees. */
export function validateDraft(d: PackDraft): { args: PublishScriptPackArgs | null; errors: DraftErrors } {
  const errors: DraftErrors = {};
  const version = int(d.version, 1, 2 ** 32 - 1);
  if (version === null) errors.version = "A whole number from 1.";
  const api = int(d.api, 0, 2 ** 32 - 1);
  if (api === null) errors.api = "A whole number.";
  const minEngine = int(d.minEngine, 0, 2 ** 32 - 1);
  if (minEngine === null) errors.minEngine = "A whole number.";
  const archiveBytes = int(d.archiveBytes, 1);
  if (archiveBytes === null) errors.archiveBytes = "Size in bytes, above 0.";
  const archiveSha256 = d.archiveSha256.trim().toLowerCase();
  if (!isSha256(archiveSha256)) errors.archiveSha256 = "64 lowercase hex characters.";
  const contentSha256 = d.contentSha256.trim().toLowerCase();
  if (contentSha256 && !isSha256(contentSha256)) errors.contentSha256 = "64 hex characters, or blank.";
  const pinnedSha256 = d.pinnedSha256.trim().toLowerCase();
  if (pinnedSha256 && !isSha256(pinnedSha256)) errors.pinnedSha256 = "64 hex characters, or blank.";
  const rolloutPct = int(d.rolloutPct, 0, 100);
  if (rolloutPct === null) errors.rolloutPct = "0 to 100.";

  const url = d.url.trim();
  try {
    if (new URL(url).protocol !== "https:") errors.url = "Must be an https URL.";
  } catch {
    errors.url = "Must be an https URL.";
  }

  const signatureB64 = d.signatureB64.replace(/\s+/g, "");
  if (!signatureB64 || !/^[A-Za-z0-9+/_-]+={0,2}$/.test(signatureB64)) errors.signatureB64 = "Base64 signature from pack_sign.";

  const manifestJson = d.manifestJson.trim();
  let manifest: Json | null = null;
  try {
    const m: unknown = JSON.parse(manifestJson);
    if (isObj(m)) manifest = m;
    else errors.manifestJson = "Must be a JSON object.";
  } catch {
    errors.manifestJson = "Not valid JSON.";
  }
  if (manifest) {
    const mismatches: string[] = [];
    const check = (key: string, value: number | string | null) => {
      if (value !== null && key in manifest! && String(manifest![key]) !== String(value)) mismatches.push(key);
    };
    check("version", version);
    check("api", api);
    check("minEngine", minEngine);
    check("archiveSha256", archiveSha256 || null);
    check("archiveBytes", archiveBytes);
    if (mismatches.length > 0) errors.manifestJson = `Disagrees with the fields on ${mismatches.join(", ")}.`;
    if (manifest.keyId === "unsigned") errors.manifestJson = "This manifest says keyId \"unsigned\". Build with --key-id.";
  }

  if (Object.keys(errors).length > 0) return { args: null, errors };
  return {
    args: {
      channel: d.channel,
      version: version!,
      api: api!,
      minEngine: minEngine!,
      archiveSha256,
      ...(contentSha256 ? { contentSha256 } : {}),
      archiveBytes: archiveBytes!,
      url,
      manifestJson,
      signatureB64,
      rolloutPct: rolloutPct!,
      ...(pinnedSha256 ? { pinnedSha256 } : {}),
      ...(d.notes.trim() ? { notes: d.notes.trim() } : {}),
    },
    errors,
  };
}

/** Phones refuse bigger archives, so the bucket upload does too. */
export const MAX_ARCHIVE_BYTES = 4 * 1024 * 1024;

/** Reads a picked archive once: its size, gzip magic and SHA-256 (hex), all in the browser. */
export async function hashArchive(file: File): Promise<{ archiveSha256: string; archiveBytes: number }> {
  if (file.size < 1 || file.size > MAX_ARCHIVE_BYTES) throw new Error(`Archives must be 1 byte to ${formatBytes(MAX_ARCHIVE_BYTES)}; this one is ${formatBytes(file.size)}.`);
  const buf = await file.arrayBuffer();
  const head = new Uint8Array(buf, 0, Math.min(2, buf.byteLength));
  if (head[0] !== 0x1f || head[1] !== 0x8b) throw new Error("That isn't a gzip file. Pick the .tar.gz that pack_build wrote.");
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", buf));
  return { archiveSha256: Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join(""), archiveBytes: buf.byteLength };
}

/** Which of the archive's hash and size a pasted manifest disagrees with, if any. */
export function archiveMismatch(manifestJson: string, archiveSha256: string, archiveBytes: number): string[] {
  let m: unknown;
  try {
    m = JSON.parse(manifestJson);
  } catch {
    return [];
  }
  if (!isObj(m)) return [];
  const out: string[] = [];
  if ("archiveSha256" in m && String(m.archiveSha256).toLowerCase() !== archiveSha256) out.push("SHA-256");
  if ("archiveBytes" in m && String(m.archiveBytes) !== String(archiveBytes)) out.push("size");
  return out;
}
