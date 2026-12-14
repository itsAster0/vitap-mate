import type { NoticeSeverity } from "./types";

export const SECTIONS = [
  "control",
  "releases",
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
      belowBuild: number | null;
      title: string;
      message: string;
    };

class Router {
  section = $state<SectionId>("control");
  param = $state<string | null>(null);
  prefill = $state<ControlPrefill | null>(null);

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

  /** Returns the pending prefill once, so a remount doesn't reopen the editor. */
  takePrefill(): ControlPrefill | null {
    const p = this.prefill;
    this.prefill = null;
    return p;
  }
}

export const router = new Router();
