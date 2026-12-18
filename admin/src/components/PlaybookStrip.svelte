<script lang="ts" module>
  import type { IconName } from "./Icon.svelte";
  import type { NoticeSeverity, ScopeMode } from "../lib/types";

  type PresetId = "maintenance" | "login" | "parser";

  interface Preset {
    id: PresetId;
    name: string;
    icon: IconName;
    tone: "warn" | "danger";
    blurb: string;
    severity: NoticeSeverity;
    /** Outages keep saved data on screen; a broken parser stops outright. */
    mode: ScopeMode;
    noticeId: (scope: string) => string;
    scopes: (scope: string) => string[];
    title: (label: string) => string;
    message: (label: string) => string;
  }

  const PRESETS: Preset[] = [
    {
      id: "maintenance",
      name: "VTOP Maintenance",
      icon: "wrench",
      tone: "warn",
      blurb: "Holds vtop_all on saved data with a sticky warning.",
      severity: "warning",
      mode: "cache_only",
      noticeId: () => "vtop-maintenance",
      scopes: () => ["vtop_all"],
      title: () => "VTOP is under maintenance",
      message: () => "VIT-AP is working on VTOP. Saved pages still open; new data loads once it's back.",
    },
    {
      id: "login",
      name: "VTOP Login Outage",
      icon: "lock",
      tone: "danger",
      blurb: "Holds vtop_login on saved data with a sticky danger notice.",
      severity: "danger",
      mode: "cache_only",
      noticeId: () => "vtop-login-outage",
      scopes: () => ["vtop_login"],
      title: () => "VTOP sign-in is down",
      message: () => "VTOP isn't letting anyone sign in right now. Saved pages still open; try again later.",
    },
    {
      id: "parser",
      name: "Broken Page Parser",
      icon: "file",
      tone: "warn",
      blurb: "Pauses one page and links a warning.",
      severity: "warning",
      mode: "paused",
      noticeId: (scope) => `parser-${scope.replace(/^page:/, "").replace(/_/g, "-")}`,
      scopes: (scope) => [scope],
      title: (label) => `${label} is temporarily unavailable`,
      message: (label) => `VTOP changed the ${label.toLowerCase()} page. A fix is on the way; saved data still shows.`,
    },
  ];

  const pageLabel = (scope: string) => {
    const clean = scope.replace(/^page:/, "").replace(/_/g, " ");
    return clean.charAt(0).toUpperCase() + clean.slice(1);
  };
</script>

<script lang="ts">
  import { callAdmin, toasts } from "../lib/convex.svelte";
  import { confirmAction } from "../lib/confirm.svelte";
  import { allNoticesOf, modeOf, SCOPE_MODE_HINT, SCOPE_MODE_LABEL, SCOPE_MODE_TONE } from "../lib/clientConfig";
  import { formatDateTime, formatRelative, parseDurationToUnix } from "../lib/format";
  import { CHANNEL_LABEL } from "../lib/packs";
  import { PACK_CHANNELS, SCOPE_MODES, type AdminOverview, type KillSwitch } from "../lib/types";
  import DurationPicker from "./DurationPicker.svelte";
  import Icon from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import Picker from "./Picker.svelte";

  let { data }: { data: AdminOverview } = $props();

  let active = $state<Preset | null>(null);
  let pageScope = $state("");
  let mode = $state<ScopeMode>("paused");
  let belowBuild = $state("");
  let belowPack = $state("");
  // "" means every pack channel.
  let packChannel = $state("");
  let duration = $state("2h");
  let title = $state("");
  let message = $state("");
  let busy = $state<string | null>(null);

  const pageItems = $derived(data.knownScopes.pages.map((s) => ({ value: s, label: s })));
  const scope = $derived(active?.id === "parser" ? pageScope : "");
  const label = $derived(pageLabel(pageScope));

  // A running playbook is a notice that kill-switches link to.
  const running = $derived.by(() => {
    const notices = new Map(allNoticesOf(data).map((n) => [n.id, n]));
    const groups = new Map<string, KillSwitch[]>();
    for (const ks of data.config.killSwitches) {
      if (!ks.noticeId) continue;
      groups.set(ks.noticeId, [...(groups.get(ks.noticeId) ?? []), ks]);
    }
    return [...groups].map(([noticeId, switches]) => ({
      noticeId,
      scopes: switches.map((k) => k.scope),
      belowPack: switches.find((k) => k.belowPack)?.belowPack ?? null,
      channel: switches.find((k) => k.channel)?.channel ?? null,
      mode: modeOf(switches[0] ?? {}),
      notice: notices.get(noticeId) ?? null,
    }));
  });

  function start(p: Preset) {
    active = p;
    pageScope = data.knownScopes.pages[0] ?? "";
    mode = p.mode;
    belowBuild = "";
    belowPack = "";
    packChannel = "";
    duration = "2h";
    title = p.title(pageLabel(pageScope));
    message = p.message(pageLabel(pageScope));
  }

  function pickPage(next: string) {
    if (!active) return;
    title = active.title(pageLabel(next));
    message = active.message(pageLabel(next));
  }

  async function apply() {
    const p = active;
    if (!p) return;
    if (p.id === "parser" && !pageScope) {
      toasts.err("Pick a page scope.");
      return;
    }
    if (!title.trim() || !message.trim()) {
      toasts.err("Title and message are required.");
      return;
    }
    let below: number | null = null;
    if (belowBuild.trim()) {
      below = Number(belowBuild.trim());
      if (!Number.isInteger(below) || below <= 0) {
        toasts.err("Below build must be a positive whole number.");
        return;
      }
    }
    let bp: number | null = null;
    if (belowPack.trim()) {
      bp = Number(belowPack.trim());
      if (!Number.isInteger(bp) || bp <= 0) {
        toasts.err("Below pack must be a positive whole number.");
        return;
      }
    }
    const channel = PACK_CHANNELS.find((c) => c === packChannel) ?? null;
    let expiresAt: number | null = null;
    if (duration.trim()) {
      expiresAt = parseDurationToUnix(duration);
      if (!expiresAt) {
        toasts.err("Duration must look like 30m, 6h, or 2d.");
        return;
      }
    }
    busy = "apply";
    const res = await callAdmin<{ noticeId: string; scopes: string[] }>(
      "applyPlaybook",
      {
        name: p.name,
        scopes: p.scopes(scope),
        ...(mode !== "paused" ? { mode } : {}),
        belowBuild: below,
        // Sent only when set, so playbooks that ignore packs keep their old shape.
        ...(bp !== null ? { belowPack: bp } : {}),
        ...(channel ? { channel } : {}),
        expiresAt,
        notice: {
          noticeId: p.noticeId(scope),
          severity: p.severity,
          title: title.trim(),
          shortMessage: message.trim(),
          dismissible: false,
        },
      },
      `${p.name} playbook applied`,
    );
    busy = null;
    if (res) active = null;
  }

  async function clear(r: (typeof running)[number]) {
    const ok = await confirmAction({
      title: `Clear ${r.noticeId}?`,
      body: "Resumes its scopes and takes the linked notice down on every phone.",
      details: r.scopes.map((s) => `Resume ${s}`),
      confirmLabel: "Clear playbook",
      tone: "ok",
    });
    if (!ok) return;
    busy = `clear:${r.noticeId}`;
    await callAdmin("clearPlaybook", { scopes: r.scopes, noticeId: r.noticeId }, `Cleared ${r.noticeId}`);
    busy = null;
  }
</script>

<section class="card">
  <div class="card-head">
    <div>
      <h2><span class="card-title-icon"><Icon name="zap" size={15} /></span>Incident playbooks</h2>
      <div class="sub">One click pauses the scope and publishes a linked notice. Clear undoes both.</div>
    </div>
    {#if running.length > 0}
      <span class="pill danger"><span class="dot danger pulse"></span>{running.length} running</span>
    {/if}
  </div>

  <div class="pb-grid">
    {#each PRESETS as p (p.id)}
      <button type="button" class="pb tone-{p.tone}" onclick={() => start(p)}>
        <span class="pb-icon"><Icon name={p.icon} size={15} /></span>
        <span class="grow pb-text">
          <span class="pb-name">{p.name}</span>
          <span class="pb-blurb">{p.blurb}</span>
        </span>
        <Icon name="chevron-right" size={14} class="pb-chev" />
      </button>
    {/each}
  </div>

  {#if running.length > 0}
    <ul class="running">
      {#each running as r (r.noticeId)}
        <li>
          <span class="dot danger"></span>
          <div class="grow run-main">
            <div class="row nowrap">
              <strong class="truncate">{r.notice?.title ?? r.noticeId}</strong>
              <span class="mono faint small">{r.noticeId}</span>
            </div>
            <div class="faint small run-meta">
              {#if r.mode !== "paused"}<span class="pill square {SCOPE_MODE_TONE[r.mode]}">{SCOPE_MODE_LABEL[r.mode]}</span>{/if}
              <span class="mono">{r.scopes.join(", ")}</span>
              {#if r.belowPack}<span class="mono"> · pack &lt;v{r.belowPack}</span>{/if}
              {#if r.channel}<span> · {r.channel} only</span>{/if}
              {#if r.notice?.expiresAt}<span title={formatDateTime(r.notice.expiresAt)}> · ends {formatRelative(r.notice.expiresAt)}</span>{/if}
              {#if !r.notice}<span> · notice already gone</span>{/if}
            </div>
          </div>
          <button type="button" class="sm ok" disabled={busy !== null} onclick={() => clear(r)}>
            <Icon name={busy === `clear:${r.noticeId}` ? "refresh" : "play"} size={12} class={busy === `clear:${r.noticeId}` ? "spin" : ""} />
            Clear playbook
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<Overlay
  open={active !== null}
  variant="modal"
  width={480}
  title={active?.name ?? "Playbook"}
  subtitle="Applies at once: the notice goes live and the scope pauses on every matching phone."
  icon={active?.icon ?? "zap"}
  tone={active?.tone ?? "warn"}
  onclose={() => (active = null)}
  onsubmit={apply}
>
  {#if active}
    {#if active.id === "parser"}
      <div class="form-grid">
        <div class="field">
          <span class="label">Page scope</span>
          <Picker bind:value={pageScope} mono items={pageItems} onchange={pickPage} />
        </div>
        <div class="field">
          <label for="pb-below">Only builds below <span class="opt">Optional</span></label>
          <input id="pb-below" class="mono" inputmode="numeric" placeholder="All builds" bind:value={belowBuild} />
        </div>
        <div class="field">
          <label for="pb-below-pack">Only packs below <span class="opt">Optional</span></label>
          <input id="pb-below-pack" class="mono" inputmode="numeric" placeholder="All packs" bind:value={belowPack} />
        </div>
        <div class="field">
          <span class="label">Pack channel</span>
          <Picker bind:value={packChannel} items={[{ value: "", label: "All channels" }, ...PACK_CHANNELS.map((c) => ({ value: c, label: CHANNEL_LABEL[c] }))]} />
        </div>
      </div>
      <span class="hint">Set “Only packs below” to the fixed pack's version: publishing it resumes the page without a new build.</span>
    {/if}
    <div class="field">
      <span class="label">Mode</span>
      <Picker
        bind:value={() => mode, (v) => (mode = SCOPE_MODES.find((m) => m === v) ?? "paused")}
        items={SCOPE_MODES.map((m) => ({ value: m, label: SCOPE_MODE_LABEL[m] }))}
      />
      <span class="hint">{SCOPE_MODE_HINT[mode]}</span>
    </div>
    <div class="pb-summary">
      <span class="faint small">{mode === "paused" ? "Pauses" : SCOPE_MODE_LABEL[mode]}</span>
      {#each active.scopes(scope) as s (s)}<span class="pill square {SCOPE_MODE_TONE[mode]} mono">{s}</span>{/each}
      <span class="faint small">· notice</span>
      <span class="pill square neutral mono">{active.noticeId(scope)}</span>
    </div>
    <div class="field">
      <label for="pb-title">Notice title</label>
      <input id="pb-title" maxlength="80" bind:value={title} />
    </div>
    <div class="field">
      <label for="pb-msg">Banner message <span class="opt num">{message.length}/160</span></label>
      <textarea id="pb-msg" rows="2" maxlength="160" bind:value={message}></textarea>
    </div>
    <div class="field">
      <span class="label">Auto-clear after</span>
      <DurationPicker id="pb-dur" label="Auto-clear after" noneLabel="Manual" presets={["30m", "1h", "2h", "6h", "24h"]} bind:value={duration} />
    </div>
    {#if label && active.id === "parser"}<span class="hint">Students see “{label}” as the page name.</span>{/if}
  {/if}
  {#snippet footer()}
    <button type="button" onclick={() => (active = null)}>Cancel</button>
    <button type="submit" class="danger-solid" disabled={busy === "apply"}>
      <Icon name={busy === "apply" ? "refresh" : "zap"} size={12} class={busy === "apply" ? "spin" : ""} />
      Apply playbook
    </button>
  {/snippet}
</Overlay>

<style>
  .pb-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
    padding: 14px 16px;
  }
  .pb {
    height: auto;
    justify-content: flex-start;
    gap: 10px;
    padding: 10px 10px 10px 12px;
    border-radius: 8px;
    background: var(--surface-2);
    border: 1px solid var(--hairline);
    box-shadow: none;
    text-align: left;
  }
  .pb:hover:not(:disabled) {
    background: var(--surface-hover);
    border-color: var(--border);
  }
  .pb-icon {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 7px;
    border: 1px solid;
    flex-shrink: 0;
  }
  .tone-warn .pb-icon {
    background: var(--warn-soft);
    border-color: var(--warn-line);
    color: var(--warn-fg);
  }
  .tone-danger .pb-icon {
    background: var(--danger-soft);
    border-color: var(--danger-line);
    color: var(--danger-fg);
  }
  .pb-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .pb-name {
    font-weight: 500;
    font-size: 13px;
    color: var(--text);
  }
  .pb-blurb {
    font-size: 11.5px;
    font-weight: 400;
    color: var(--text-3);
  }
  .pb :global(.pb-chev) {
    color: var(--text-3);
  }
  .running {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--hairline);
  }
  .running li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--hairline);
    background: linear-gradient(90deg, rgba(240, 86, 92, 0.07), transparent 60%);
  }
  .running li:last-child {
    border-bottom: none;
  }
  .run-main {
    min-width: 0;
  }
  .run-meta {
    margin-top: 2px;
  }
  .pb-summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 10px 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--bg-sunken);
  }
  @media (max-width: 900px) {
    .pb-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
