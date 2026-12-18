import type { NoticeSeverity, PackChannel, ScopeMode } from "./types";

export const SECTIONS = [
  "control",
  "releases",
  "packs",
  "analytics",
  "system",
  "feedback",
  "accounts",
  "invites",
  "community",
] as const;
export type SectionId = (typeof SECTIONS)[number];

function parse(hash: string): { section: SectionId; param: string | null } {
  const [head = "", ...rest] = hash.replace(/^#\/?/, "").split("/");
  const section = (SECTIONS as readonly string[]).includes(head) ? (head as SectionId) : "control";
  const raw = rest.join("/").trim();
  return { section, param: raw ? decodeURIComponent(raw) : null };
}

export function hrefFor(section: SectionId, param?: string | null): string {
  return param ? `#/${section}/${encodeURIComponent(param)}` : `#/${section}`;
}

/** Fields another panel hands to the Control Panel, which opens the matching editor prefilled. */
export type ControlPrefill =
  | {
      kind: "notice";
      source: string;
      title: string;
      shortMessage: string;
      body?: string;
      severity: NoticeSeverity;
      belowBuild: number | null;
      scopes: string[];
    }
  | {
      kind: "killSwitch";
      source: string;
      scope: string;
      /** Defaults to `paused`. */
      mode?: ScopeMode;
      belowBuild: number | null;
      belowPack?: number | null;
      channel?: PackChannel | null;
      title: string;
      message: string;
    };

class Router {
  section = $state<SectionId>("control");
  param = $state<string | null>(null);
  prefill = $state<ControlPrefill | null>(null);
  /** Filters another panel hands to the Script Packs crash inspector. */
  crashFilter = $state<{ entry?: string; channel?: PackChannel } | null>(null);
  /** Search text another panel hands to the Accounts list, such as a pack hash. */
  accountSearch = $state<string | null>(null);

  constructor() {
    this.sync();
  }

  sync() {
    const next = parse(window.location.hash);
    this.section = next.section;
    this.param = next.param;
  }

  /** Replaces the hash so selection changes inside a panel don't pile up history entries. */
  go(section: SectionId, param: string | null = null) {
    const hash = hrefFor(section, param);
    if (window.location.hash !== hash) history.replaceState(null, "", hash);
    this.section = section;
    this.param = param;
  }

  handoff(prefill: ControlPrefill) {
    this.prefill = prefill;
    this.go("control");
  }

  /** Opens the Accounts list searching for `text` (a regno or pack SHA prefix). */
  searchAccounts(text: string) {
    this.accountSearch = text;
    this.go("accounts");
  }

  /** Opens the Script Packs crash inspector filtered to one entry. */
  inspectCrashes(filter: { entry?: string; channel?: PackChannel }) {
    this.crashFilter = filter;
    this.go("packs", "crashes");
  }

  takeCrashFilter(): { entry?: string; channel?: PackChannel } | null {
    const f = this.crashFilter;
    this.crashFilter = null;
    return f;
  }

  takeAccountSearch(): string | null {
    const s = this.accountSearch;
    this.accountSearch = null;
    return s;
  }

  /** Returns the pending prefill once, so a remount doesn't reopen the editor. */
  takePrefill(): ControlPrefill | null {
    const p = this.prefill;
    this.prefill = null;
    return p;
  }
}

export const router = new Router();
