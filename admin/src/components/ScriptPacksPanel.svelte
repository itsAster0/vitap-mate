<script lang="ts" module>
  import type { CohortFilter, PackChannel, PackErrorPhase } from "../lib/types";

  const TABS = ["fleet", "history", "rollbacks", "crashes", "cohorts"] as const;
  type Tab = (typeof TABS)[number];

  /** Channels in rollout order: a pack proves itself on dev, then preview, then stable. */
  const ORDER: PackChannel[] = ["dev", "preview", "stable"];
  const CHANNEL_FILTERS: Array<PackChannel | "all"> = ["all", ...ORDER];
  const COHORTS: CohortFilter[] = ["preview", "dev", "pinned"];
  const PHASE_FILTERS: Array<PackErrorPhase | "all"> = ["all", "parse", "view", "update", "compile", "theme", "lower", "budget", "oom"];

  const HISTORY_TONE = { active: "ok", superseded: "neutral", rolled_back: "danger", cleared: "warn" } as const;
  const HISTORY_LABEL = { active: "Active", superseded: "Superseded", rolled_back: "Rolled back", cleared: "Cleared" } as const;
</script>

<script lang="ts">
  import { Input, InputClear, InputGroup } from "@ui-sdk/svelte/input";
  import { Tabs, TabsIndicator, TabsList, TabsPanel, TabsTab } from "@ui-sdk/svelte/tabs";
  import { entryToPageScope } from "../lib/clientConfig";
  import { confirmAction, promptText } from "../lib/confirm.svelte";
  import { callAdmin, toasts, useQuery } from "../lib/convex.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import {
    CHANNEL_LABEL,
    CHANNEL_TONE,
    configuredPacks,
    ERROR_KIND_LABEL,
    formatBytes,
    HEALTH_LABEL,
    HEALTH_TONE,
    isSha256,
    PHASE_LABEL,
    PHASE_TONE,
    prettyJson,
    ROLLOUT_PRESETS,
    shortSha,
    SLOT_LABEL,
  } from "../lib/packs";
  import { hrefFor, router } from "../lib/route.svelte";
  import type {
    AdminOverview,
    AdminScriptPackCohorts,
    AdminScriptPackErrors,
    AdminScriptPackHistory,
    AdminScriptPackRollbacks,
    AdminScriptPacksOverview,
    ScriptPackAlert,
    ScriptPackChannelStats,
    ScriptPackConfig,
    ScriptPackErrorAlert,
    ScriptPackHistoryItem,
  } from "../lib/types";
  import CopyChip from "./CopyChip.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import PageHeader from "./PageHeader.svelte";
  import Picker from "./Picker.svelte";
  import PublishPackDialog from "./PublishPackDialog.svelte";

  interface Props {
    overview: AdminOverview | undefined;
    /** `#/packs/<tab>`, or `#/packs/publish` to open the publish dialog. */
    param: string | null;
  }

  let { overview, param }: Props = $props();

  const q = useQuery<AdminScriptPacksOverview>("scriptPacksOverview");
  let busy = $state<string | null>(null);

  const tab = $derived<Tab>(TABS.find((t) => t === param) ?? "fleet");
  function setTab(next: string | null) {
    const t = TABS.find((x) => x === next);
    if (t) router.go("packs", t === "fleet" ? null : t);
  }

  // ---------- Publish ----------
  let publishOpen = $state(false);
  let publishChannel = $state<PackChannel>("dev");
  function openPublish(ch: PackChannel) {
    publishChannel = ch;
    publishOpen = true;
  }
  $effect(() => {
    if (param === "publish") {
      openPublish("dev");
      router.go("packs");
    }
  });

  /** Live pack per channel: the overview's stats first, the client config as a fallback while it loads. */
  const live = $derived.by(() => {
    const fromConfig = overview ? configuredPacks(overview.config) : {};
    const out: Partial<Record<PackChannel, ScriptPackConfig | null>> = {};
    for (const ch of ORDER) out[ch] = q.data?.channels[ch]?.active ?? fromConfig[ch] ?? null;
    return out;
  });

  const stats = (ch: PackChannel): ScriptPackChannelStats | null => q.data?.channels[ch] ?? null;

  // ---------- Channel actions ----------
  async function setRollout(ch: PackChannel, pack: ScriptPackConfig, pct: number) {
    if (pct === pack.rolloutPct) return;
    const widening = pct > pack.rolloutPct;
    const ok = await confirmAction({
      title: `${widening ? "Widen" : "Narrow"} ${CHANNEL_LABEL[ch]} v${pack.version} to ${pct}%?`,
      body: widening
        ? "More phones on this channel download the pack on their next config sync."
        : "Phones outside the new percentage stop being offered this pack. Phones that already installed it keep it until a newer pack or a rollback.",
      details: [`From ${pack.rolloutPct}%`, `To ${pct}%`, `Pack ${shortSha(pack.archiveSha256)}`],
      confirmLabel: `${widening ? "Widen" : "Narrow"} to ${pct}%`,
      tone: ch === "stable" ? "danger" : "warn",
    });
    if (!ok) return;
    busy = `rollout:${ch}`;
    await callAdmin("setScriptPackRollout", { channel: ch, rolloutPct: pct }, `${CHANNEL_LABEL[ch]} at ${pct}%`);
    busy = null;
  }

  function widenTarget(pack: ScriptPackConfig): number {
    return ROLLOUT_PRESETS.find((p) => p > pack.rolloutPct) ?? 100;
  }

  /** Rolls a channel back to its previous pack, to a chosen history entry, or clears it (embedded pack). */
  async function rollback(
    ch: PackChannel,
    opts: { clear?: boolean; target?: ScriptPackHistoryItem; alert?: ScriptPackAlert; extra?: string[] } = {},
  ) {
    const pack = live[ch];
    const what = opts.clear
      ? "Clear"
      : opts.target
        ? `Revert to v${opts.target.version}`
        : "Roll back";
    const note = await promptText({
      title: opts.clear
        ? `Clear the ${CHANNEL_LABEL[ch]} pack?`
        : opts.target
          ? `Revert ${CHANNEL_LABEL[ch]} to v${opts.target.version}?`
          : `Roll back ${CHANNEL_LABEL[ch]}?`,
      body: opts.clear
        ? "Phones on this channel drop the downloaded pack and boot the one built into the app on their next sync."
        : opts.target
          ? "This history entry becomes the live pack on the channel again."
          : "The previous pack on this channel becomes live again. Phones that installed the current one switch back on their next sync.",
      details: [
        pack ? `Live now: v${pack.version} · ${shortSha(pack.archiveSha256)} at ${pack.rolloutPct}%` : "Nothing live on this channel",
        ...(opts.target ? [`Target: v${opts.target.version} · ${shortSha(opts.target.archiveSha256)}`] : []),
        ...(opts.alert ? [`${opts.alert.rollbacks} rollbacks on ${opts.alert.devices} phones (${opts.alert.ratePct}%)`, `Top reason: ${opts.alert.topReason}`] : []),
        ...(opts.extra ?? []),
      ],
      confirmLabel: what,
      tone: ch === "stable" || opts.clear ? "danger" : "warn",
      input: { label: "Note", optional: true, placeholder: "Why, for the history", maxlength: 200 },
    });
    if (note === null) return;
    busy = `rollback:${ch}`;
    await callAdmin(
      "rollbackScriptPack",
      {
        channel: ch,
        ...(opts.target ? { targetHistoryId: opts.target.id } : {}),
        ...(opts.clear ? { clear: true } : {}),
        ...(note.trim() ? { note: note.trim() } : {}),
      },
      opts.clear ? `Cleared ${ch}` : `Rolled back ${ch}`,
    );
    busy = null;
  }

  // ---------- History ----------
  let historyChannel = $state<PackChannel | "all">("all");
  const historyQ = useQuery<AdminScriptPackHistory>("scriptPackHistory", () =>
    tab === "history" ? { limit: 60, ...(historyChannel !== "all" ? { channel: historyChannel } : {}) } : null,
  );
  let inspect = $state<ScriptPackHistoryItem | null>(null);

  // ---------- Rollbacks ----------
  let rollbackChannel = $state<PackChannel | "all">("all");
  const rollbacksQ = useQuery<AdminScriptPackRollbacks>("scriptPackRollbacks", () =>
    tab === "rollbacks" ? { limit: 100, ...(rollbackChannel !== "all" ? { channel: rollbackChannel } : {}) } : null,
  );

  // ---------- Crashes ----------
  let crashChannel = $state<PackChannel | "all">("all");
  let crashPhase = $state<PackErrorPhase | "all">("all");
  let crashSearchInput = $state("");
  let crashSearch = $state("");
  $effect(() => {
    const next = crashSearchInput.trim();
    const t = window.setTimeout(() => (crashSearch = next), 220);
    return () => window.clearTimeout(t);
  });
  // A banner's "Inspect errors" lands here with its entry and channel.
  $effect(() => {
    if (tab !== "crashes") return;
    const f = router.takeCrashFilter();
    if (!f) return;
    crashChannel = f.channel ?? "all";
    crashPhase = "all";
    crashSearchInput = crashSearch = f.entry ?? "";
  });
  const crashesQ = useQuery<AdminScriptPackErrors>("scriptPackErrors", () => {
    if (tab !== "crashes") return null;
    const term = crashSearch.toLowerCase();
    return {
      limit: 100,
      ...(crashChannel !== "all" ? { channel: crashChannel } : {}),
      ...(crashPhase !== "all" ? { phase: crashPhase } : {}),
      // Exact matches go to the server; anything partial filters the rows below.
      ...(isSha256(term) ? { sha256: term } : /\.luau?$/.test(term) ? { entry: crashSearch } : {}),
    };
  });
  const crashMatch = (r: { entry: string; sha256: string; message: string }) => {
    const term = crashSearch.toLowerCase();
    return !term || r.entry.toLowerCase().includes(term) || r.sha256.startsWith(term) || r.message.toLowerCase().includes(term);
  };
  const crashGroups = $derived(crashesQ.data?.groups.filter(crashMatch) ?? []);
  const crashEvents = $derived(crashesQ.data?.events.filter(crashMatch) ?? []);

  /** Hands a prefilled `cache_only` rule for the broken page to the Control Panel. */
  function holdOnSavedData(al: ScriptPackErrorAlert) {
    const scope = entryToPageScope(al.entry, overview?.knownScopes.pages ?? []);
    const name = (scope ?? al.entry).replace(/^page:/, "").replace(/^.*\//, "").replace(/\.luau?$/, "").replace(/_/g, " ");
    const label = name.charAt(0).toUpperCase() + name.slice(1);
    router.handoff({
      kind: "killSwitch",
      source: `the VTOP breakage alert on ${al.entry}`,
      scope: scope ?? "",
      mode: "cache_only",
      belowBuild: null,
      // A fixed pack (any later version) lifts the rule without a new app build.
      belowPack: al.version + 1,
      channel: null,
      title: `${label} shows saved data for now`,
      message: `VTOP changed the ${label.toLowerCase()} page. Your saved data still shows while a fix rolls out.`,
    });
  }

  const errorAlertKey = (al: ScriptPackErrorAlert) => `${al.kind}:${al.channel}:${al.sha256}:${al.entry}`;

  // ---------- Cohorts ----------
  let cohortFilter = $state<CohortFilter>("preview");
  let cohortSearchInput = $state("");
  let cohortSearch = $state("");
  $effect(() => {
    const next = cohortSearchInput.trim();
    const t = window.setTimeout(() => (cohortSearch = next), 220);
    return () => window.clearTimeout(t);
  });
  const cohortsQ = useQuery<AdminScriptPackCohorts>("scriptPackCohorts", () =>
    tab === "cohorts" ? { channel: cohortFilter, limit: 200, ...(cohortSearch ? { search: cohortSearch } : {}) } : null,
  );

  let assignText = $state("");
  let assignChannel = $state<string>("preview");
  const assignRegnos = $derived(
    Array.from(new Set(assignText.toUpperCase().split(/[\s,;]+/).map((s) => s.trim()).filter(Boolean))),
  );

  async function assign(regnos: string[], ch: PackChannel, label?: string) {
    if (regnos.length === 0) {
      toasts.err("Add at least one regno.");
      return false;
    }
    const ok = await confirmAction({
      title: label ?? `Move ${regnos.length} account${regnos.length === 1 ? "" : "s"} to ${CHANNEL_LABEL[ch]}?`,
      body:
        ch === "stable"
          ? "Their phones follow the stable pack again on the next config sync."
          : `Their phones start taking ${ch} packs on the next config sync. Pins still win over the channel.`,
      details: regnos.length <= 6 ? regnos : [...regnos.slice(0, 5), `…and ${regnos.length - 5} more`],
      confirmLabel: `Move to ${CHANNEL_LABEL[ch]}`,
      tone: ch === "dev" ? "warn" : "accent",
    });
    if (!ok) return false;
    busy = `assign:${ch}`;
    const res = await callAdmin("setAccountPackChannel", { regnos, channel: ch }, `Moved ${regnos.length} to ${ch}`);
    busy = null;
    return res !== null;
  }

  async function bulkAssign() {
    const ch = ORDER.find((c) => c === assignChannel) ?? "preview";
    if (await assign(assignRegnos, ch)) assignText = "";
  }

  async function clearPin(regno: string) {
    const ok = await confirmAction({
      title: `Remove the pack pin on ${regno}?`,
      body: "The account follows its channel's live pack again.",
      confirmLabel: "Remove pin",
      tone: "warn",
    });
    if (!ok) return;
    busy = `unpin:${regno}`;
    await callAdmin("clearAccountPackPin", { regno }, `Removed the pin on ${regno}`);
    busy = null;
  }

  // ---------- Derived summary ----------
  const totals = $derived.by(() => {
    const d = q.data;
    if (!d) return null;
    let cohorts = 0;
    for (const ch of ORDER) if (ch !== "stable") cohorts += d.channels[ch]?.cohortCount ?? 0;
    return {
      reported: d.totalReportedDevices,
      unhealthy: d.totalUnhealthyDevices,
      cohorts,
      errors24h: d.totalErrors24h ?? 0,
      quarantined: d.quarantinedDevices ?? 0,
    };
  });

  function segments(s: ScriptPackChannelStats): Array<{ key: string; n: number; tone: string; label: string }> {
    return [
      { key: "confirmed", n: s.confirmedCount, tone: "ok", label: HEALTH_LABEL.confirmed },
      { key: "pending", n: s.pendingCount, tone: "warn", label: HEALTH_LABEL.pending },
      { key: "rolled_back", n: s.rolledBackCount, tone: "danger", label: HEALTH_LABEL.rolled_back },
      { key: "safe_mode", n: s.safeModeCount, tone: "safe", label: HEALTH_LABEL.safe_mode },
    ];
  }

  const pct = (n: number, of: number) => (of > 0 ? Math.max(0, Math.min(100, (n / of) * 100)) : 0);
  const channelIcon: Record<PackChannel, IconName> = { dev: "terminal", preview: "eye", stable: "shield" };
</script>

{#snippet spinOr(key: string, icon: IconName, size = 12)}
  <Icon name={busy === key ? "refresh" : icon} {size} class={busy === key ? "spin" : ""} />
{/snippet}

{#snippet channelFilter(value: PackChannel | "all", onpick: (v: PackChannel | "all") => void)}
  <div class="chips" role="group" aria-label="Channel">
    {#each CHANNEL_FILTERS as c (c)}
      <button type="button" class="chip" aria-pressed={value === c} onclick={() => onpick(c)}>
        {c === "all" ? "All channels" : CHANNEL_LABEL[c]}
      </button>
    {/each}
  </div>
{/snippet}

<PageHeader icon="package" title="Script Packs" subtitle="Signed Luau packs per channel: rollout, fleet health, rollbacks and cohorts.">
  {#if totals}
    <span class="pill neutral"><span class="num">{totals.reported.toLocaleString()}</span> phones reporting</span>
    {#if (q.data?.anonymousReportedDevices ?? 0) > 0}
      <span class="pill info"><span class="num">{(q.data?.anonymousReportedDevices ?? 0).toLocaleString()}</span> anonymous</span>
    {/if}
    {#if totals.unhealthy > 0}
      <span class="pill danger"><span class="dot danger pulse"></span><span class="num">{totals.unhealthy}</span> unhealthy</span>
    {/if}
    {#if totals.errors24h > 0}
      <a class="pill danger kpi-link" href={hrefFor("packs", "crashes")} title="Script errors reported in the last 24 hours">
        <Icon name="alert-circle" size={11} /><span class="num">{totals.errors24h.toLocaleString()}</span> errors / 24h
      </a>
    {/if}
    {#if totals.quarantined > 0}
      <span class="pill warn" title="Phones running at least one entry on the baseline after it crashed">
        <Icon name="ban" size={11} /><span class="num">{totals.quarantined.toLocaleString()}</span> quarantined
      </span>
    {/if}
  {/if}
  <button type="button" class="primary" onclick={() => openPublish("dev")}>
    <Icon name="upload" size={14} />
    Publish pack
  </button>
</PageHeader>

<div class="stack">
  {#if q.error && !q.data}
    <div class="banner danger"><Icon name="alert-circle" size={15} /><span>{q.error}</span></div>
  {/if}

  <!-- Auto-frozen rollouts -->
  {#each q.data?.autoFrozen ?? [] as fz (`${fz.channel}:${fz.sha256}`)}
    {@const pack = live[fz.channel] ?? null}
    <div class="alert-banner freeze" role="alert">
      <span class="alert-icon"><Icon name="pause" size={16} /></span>
      <div class="grow alert-text">
        <strong>{CHANNEL_LABEL[fz.channel]} v{fz.version} was frozen at 0% automatically</strong>
        <span class="small">
          No new phones get this pack until you resume or roll back ·
          <span class="mono">{shortSha(fz.sha256)}</span> ·
          <span title={formatDateTime(fz.frozenAt)}>{formatRelative(fz.frozenAt)}</span>
        </span>
        <span class="mono small reason">{fz.reason}</span>
      </div>
      <button type="button" class="sm danger-solid" disabled={busy !== null} onclick={() => rollback(fz.channel, { extra: [`Auto-frozen: ${fz.reason}`] })}>
        {@render spinOr(`rollback:${fz.channel}`, "rotate-ccw")}Roll back
      </button>
      {#if pack && pack.archiveSha256 === fz.sha256}
        <button type="button" class="sm" disabled={busy !== null} onclick={() => setRollout(fz.channel, pack, 10)}>
          {@render spinOr(`rollout:${fz.channel}`, "play")}Resume 10%
        </button>
      {/if}
    </div>
  {/each}

  <!-- VTOP breakage and crash spikes -->
  {#each q.data?.errorAlerts ?? [] as al (errorAlertKey(al))}
    {@const vtop = al.kind === "vtop_parse_spike"}
    <div class="alert-banner" class:vtop role="alert">
      <span class="alert-icon"><Icon name={vtop ? "globe" : "zap"} size={16} /></span>
      <div class="grow alert-text">
        {#if vtop}
          <strong>
            VTOP HTML likely changed on <span class="mono">{al.entry}</span>
            ({al.uniqueInstalls} phone{al.uniqueInstalls === 1 ? "" : "s"}, {al.totalHits} error{al.totalHits === 1 ? "" : "s"})
          </strong>
        {:else}
          <strong>Crash spike in <span class="mono">{al.entry}</span> on {CHANNEL_LABEL[al.channel]} v{al.version}</strong>
        {/if}
        <span class="small">
          {#if !vtop}{al.uniqueInstalls} phone{al.uniqueInstalls === 1 ? "" : "s"} · {al.totalHits} hit{al.totalHits === 1 ? "" : "s"} ·{/if}
          <span class="mono">{CHANNEL_LABEL[al.channel]} v{al.version} · {shortSha(al.sha256)}</span> ·
          <span title={formatDateTime(al.lastAt)}>last {formatRelative(al.lastAt)}</span>
        </span>
        <code class="msg">{al.topMessage}</code>
      </div>
      {#if vtop}
        <button type="button" class="sm primary" onclick={() => holdOnSavedData(al)} title="Open a prefilled cache-only rule in the Control Panel">
          <Icon name="sliders" size={12} />Set <span class="mono">cache_only</span>…
        </button>
      {:else}
        <button
          type="button"
          class="sm danger-solid"
          disabled={busy !== null}
          onclick={() => rollback(al.channel, { extra: [`${al.totalHits} errors on ${al.uniqueInstalls} phones in ${al.entry}`, `Top error: ${al.topMessage}`] })}
        >
          {@render spinOr(`rollback:${al.channel}`, "rotate-ccw")}Roll back
        </button>
      {/if}
      <button type="button" class="sm" onclick={() => router.inspectCrashes({ entry: al.entry, channel: al.channel })}>
        <Icon name="search" size={12} />Inspect errors
      </button>
    </div>
  {/each}

  <!-- Rollback alerts -->
  {#each q.data?.alerts ?? [] as al (`${al.channel}:${al.sha256}`)}
    <div class="alert-banner" role="alert">
      <span class="alert-icon"><Icon name="alert" size={16} /></span>
      <div class="grow alert-text">
        <strong>
          {CHANNEL_LABEL[al.channel]} v{al.version} is rolling back on {al.ratePct}% of phones
        </strong>
        <span class="small">
          {al.rollbacks} rollback{al.rollbacks === 1 ? "" : "s"} across {al.devices} phone{al.devices === 1 ? "" : "s"} ·
          <span class="mono">{shortSha(al.sha256)}</span> · top reason <span class="mono">{al.topReason}</span>
        </span>
      </div>
      <button type="button" class="sm danger-solid" disabled={busy !== null} onclick={() => rollback(al.channel, { alert: al })}>
        {@render spinOr(`rollback:${al.channel}`, "rotate-ccw")}Roll back {al.channel}
      </button>
      <button type="button" class="sm danger" disabled={busy !== null} onclick={() => rollback(al.channel, { clear: true, alert: al })}>
        <Icon name="x-circle" size={12} />Clear
      </button>
    </div>
  {/each}

  <!-- Channel track matrix -->
  <section class="card" aria-labelledby="packs-matrix">
    <header class="card-head">
      <div>
        <h2 id="packs-matrix"><span class="card-title-icon"><Icon name="layers" size={15} /></span>Channels</h2>
        <div class="sub">Each channel serves one signed pack to a share of its phones. Pins on single accounts override it.</div>
      </div>
    </header>
    <div class="matrix">
      {#each ORDER as ch (ch)}
        {@const pack = live[ch] ?? null}
        {@const s = stats(ch)}
        <article class="track ch-{ch}">
          <header class="track-head">
            <span class="track-name"><Icon name={channelIcon[ch]} size={13} />{CHANNEL_LABEL[ch]}</span>
            {#if s && ch !== "stable"}
              <span class="faint small num" title="Accounts assigned to this channel">{s.cohortCount} accounts</span>
            {:else if s}
              <span class="faint small num">{s.deviceCount} phones</span>
            {/if}
          </header>

          {#if pack}
            <div class="ver-row">
              <span class="ver num">v{pack.version}</span>
              <CopyChip value={pack.archiveSha256} display={shortSha(pack.archiveSha256)} title="Copy full archive SHA-256" />
              {#if s && s.rollbacks24h > 0}
                <span class="pill danger" title="Rollbacks in the last 24 hours"><Icon name="rotate-ccw" size={10} />{s.rollbacks24h} / 24h</span>
              {/if}
            </div>
            <dl class="facts">
              <div><dt>API</dt><dd class="mono">{pack.api}</dd></div>
              <div><dt>Min engine</dt><dd class="mono">{pack.minEngine}</dd></div>
              <div><dt>Size</dt><dd class="num">{formatBytes(pack.archiveBytes)}</dd></div>
            </dl>
            {#if pack.pinnedSha256}
              <div class="faint small row nowrap"><Icon name="pin" size={11} />Pinned to <span class="mono">{shortSha(pack.pinnedSha256)}</span></div>
            {/if}

            <div class="rollout">
              <div class="row between small">
                <span class="faint">Rollout</span>
                <span class="num">{pack.rolloutPct}%</span>
              </div>
              <span class="meter {ch === 'stable' ? 'warn' : ''}"><span style:width="{pack.rolloutPct}%"></span></span>
              <div class="chips" role="group" aria-label="{CHANNEL_LABEL[ch]} rollout">
                {#each ROLLOUT_PRESETS as p (p)}
                  <button
                    type="button"
                    class="chip mono"
                    aria-pressed={pack.rolloutPct === p}
                    disabled={busy !== null}
                    onclick={() => setRollout(ch, pack, p)}>{p}%</button
                  >
                {/each}
              </div>
            </div>
          {:else}
            <div class="no-pack">
              <Icon name="package" size={16} />
              <span class="small">Nothing published. Phones run the pack built into the app.</span>
            </div>
          {/if}

          {#if s && s.deviceCount > 0}
            <div class="health">
              <div class="row between small">
                <span class="faint">Fleet health</span>
                <span class="num faint">{s.deviceCount} phones</span>
              </div>
              <div class="hbar" role="img" aria-label="{s.confirmedCount} confirmed, {s.pendingCount} pending, {s.rolledBackCount} rolled back, {s.safeModeCount} in safe mode">
                {#each segments(s) as seg (seg.key)}
                  {#if seg.n > 0}<span class="seg-{seg.tone}" style:width="{pct(seg.n, s.deviceCount)}%" title="{seg.label}: {seg.n}"></span>{/if}
                {/each}
              </div>
              <div class="legend">
                {#each segments(s) as seg (seg.key)}
                  <span class:faint={seg.n === 0}><span class="sw seg-{seg.tone}"></span>{seg.label} <span class="num">{seg.n}</span></span>
                {/each}
              </div>
            </div>
          {:else if q.data}
            <span class="faint small">No phones on this channel have reported yet.</span>
          {:else if q.loading}
            <div class="skeleton" style="height: 44px;"></div>
          {/if}

          <footer class="acts">
            <button type="button" class="sm {ch === 'stable' ? '' : 'primary'}" disabled={busy !== null} onclick={() => openPublish(ch)}>
              <Icon name="upload" size={12} />Publish
            </button>
            {#if pack && pack.rolloutPct < 100}
              <button type="button" class="sm" disabled={busy !== null} onclick={() => setRollout(ch, pack, widenTarget(pack))}>
                {@render spinOr(`rollout:${ch}`, "maximize")}Widen <span class="num faint">{widenTarget(pack)}%</span>
              </button>
            {/if}
            {#if pack}
              <span class="spacer"></span>
              <button type="button" class="sm ghost icon danger-ghost" title="Roll back {ch}" aria-label="Roll back {ch}" disabled={busy !== null} onclick={() => rollback(ch)}>
                {@render spinOr(`rollback:${ch}`, "rotate-ccw", 13)}
              </button>
              <button type="button" class="sm ghost icon danger-ghost" title="Clear {ch} (embedded pack)" aria-label="Clear {ch}" disabled={busy !== null} onclick={() => rollback(ch, { clear: true })}>
                <Icon name="x-circle" size={13} />
              </button>
            {/if}
          </footer>
        </article>
      {/each}
    </div>
  </section>

  <Tabs class="packs-tabs" bind:value={() => tab, (v) => setTab(typeof v === "string" ? v : null)}>
    <TabsList class="ui-tabs-list" aria-label="Script pack views">
      <TabsTab class="ui-tabs-tab" value="fleet"><Icon name="activity" size={13} />Fleet &amp; Adoption</TabsTab>
      <TabsTab class="ui-tabs-tab" value="history"><Icon name="history" size={13} />Pack History</TabsTab>
      <TabsTab class="ui-tabs-tab" value="rollbacks">
        <Icon name="rotate-ccw" size={13} />Rollbacks
        {#if q.data && q.data.alerts.length > 0}<span class="count danger">{q.data.alerts.length}</span>{/if}
      </TabsTab>
      <TabsTab class="ui-tabs-tab" value="crashes">
        <Icon name="alert-circle" size={13} />Crashes
        {#if (q.data?.errorAlerts?.length ?? 0) > 0}<span class="count danger">{q.data?.errorAlerts?.length}</span>{/if}
      </TabsTab>
      <TabsTab class="ui-tabs-tab" value="cohorts"><Icon name="users" size={13} />Cohorts</TabsTab>
      <TabsIndicator class="ui-tabs-indicator" />
    </TabsList>

    <!-- Fleet & adoption -->
    <TabsPanel value="fleet">
      {#if !q.data}
        <div class="skeleton" style="height: 220px;"></div>
      {:else}
        <div class="fleet">
          {#each ORDER as ch (ch)}
            {@const s = q.data.channels[ch]}
            {@const activeSha = s?.active?.archiveSha256 ?? null}
            <section class="card">
              <header class="card-head">
                <div>
                  <h3><span class="pill square {CHANNEL_TONE[ch]}">{CHANNEL_LABEL[ch]}</span> Installed packs</h3>
                  <div class="sub">{s?.deviceCount ?? 0} phones reporting. Pick a hash to list its accounts.</div>
                </div>
              </header>
              {#if !s || s.bySha.length === 0}
                <div class="empty small-empty"><p>No reports from {ch} phones yet.</p></div>
              {:else}
                <ul class="sha-list">
                  {#each s.bySha as row (row.sha256)}
                    <li>
                      <button type="button" class="sha-row" title="Show accounts on {row.sha256}" onclick={() => router.searchAccounts(row.sha256.slice(0, 12))}>
                        <span class="sha-id">
                          <span class="mono">v{row.version}</span>
                          <span class="mono faint">{shortSha(row.sha256)}</span>
                          {#if row.sha256 === activeSha}<span class="pill square ok">live</span>{/if}
                        </span>
                        <span class="sha-bar">
                          <span class="sha-ok" style:width="{pct(row.confirmed, s.deviceCount)}%"></span>
                          <span class="sha-bad" style:width="{pct(row.unhealthy, s.deviceCount)}%"></span>
                          <span class="sha-rest" style:width="{pct(row.count - row.confirmed - row.unhealthy, s.deviceCount)}%"></span>
                        </span>
                        <span class="sha-n num">
                          {row.count}
                          {#if row.unhealthy > 0}<span class="bad">· {row.unhealthy} bad</span>{/if}
                        </span>
                        <Icon name="arrow-right" size={12} class="sha-go" />
                      </button>
                    </li>
                  {/each}
                </ul>
              {/if}
            </section>
          {/each}
        </div>
      {/if}
    </TabsPanel>

    <!-- History -->
    <TabsPanel value="history">
      <section class="card">
        <header class="card-head">
          <div>
            <h3><span class="card-title-icon"><Icon name="history" size={14} /></span>Published packs</h3>
            <div class="sub">Every publish, newest first. Revert puts an older pack back on its channel.</div>
          </div>
          {@render channelFilter(historyChannel, (v) => (historyChannel = v))}
        </header>
        {#if historyQ.loading && !historyQ.data}
          <div class="pad"><div class="skeleton" style="height: 160px;"></div></div>
        {:else if historyQ.error && !historyQ.data}
          <div class="pad"><div class="banner danger"><Icon name="alert-circle" size={14} /><span>{historyQ.error}</span></div></div>
        {:else if !historyQ.data || historyQ.data.items.length === 0}
          <div class="empty"><span class="empty-icon"><Icon name="package" size={18} /></span><strong>No packs published</strong><p>Publish one to start the history.</p></div>
        {:else}
          <div class="table-wrap">
            <table>
              <thead>
                <tr><th>Pack</th><th>Channel</th><th>API / engine</th><th>Size</th><th>Rollout</th><th>Status</th><th>Published</th><th></th></tr>
              </thead>
              <tbody>
                {#each historyQ.data.items as it (it.id)}
                  <tr class:dim={it.status === "superseded"}>
                    <td>
                      <div class="row nowrap">
                        <strong class="num">v{it.version}</strong>
                        <CopyChip value={it.archiveSha256} display={shortSha(it.archiveSha256)} title="Copy archive SHA-256" />
                      </div>
                      {#if it.notes}<div class="faint small note-cell truncate" title={it.notes}>{it.notes}</div>{/if}
                    </td>
                    <td><span class="pill square {CHANNEL_TONE[it.channel]}">{CHANNEL_LABEL[it.channel]}</span></td>
                    <td class="mono">{it.api} / {it.minEngine}</td>
                    <td class="num">{formatBytes(it.archiveBytes)}</td>
                    <td class="num">{it.rolloutPct}%</td>
                    <td><span class="pill {HISTORY_TONE[it.status]}">{HISTORY_LABEL[it.status]}</span></td>
                    <td class="small">
                      <span title={formatDateTime(it.publishedAt)}>{formatRelative(it.publishedAt)}</span>
                      <div class="faint truncate by">{it.publishedBy}</div>
                    </td>
                    <td>
                      <div class="row nowrap end">
                        <button type="button" class="sm ghost" onclick={() => (inspect = it)}><Icon name="eye" size={12} />Manifest</button>
                        {#if it.status !== "active"}
                          <button type="button" class="sm" disabled={busy !== null} onclick={() => rollback(it.channel, { target: it })}>
                            <Icon name="rotate-ccw" size={12} />Revert
                          </button>
                        {/if}
                      </div>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </section>
    </TabsPanel>

    <!-- Rollbacks -->
    <TabsPanel value="rollbacks">
      <div class="stack">
        <div class="row between">
          <span class="faint small">Phones roll back on their own when a new pack fails to boot. Same pack + reason groups into one incident.</span>
          {@render channelFilter(rollbackChannel, (v) => (rollbackChannel = v))}
        </div>
        {#if rollbacksQ.loading && !rollbacksQ.data}
          <div class="skeleton" style="height: 180px;"></div>
        {:else if rollbacksQ.error && !rollbacksQ.data}
          <div class="banner danger"><Icon name="alert-circle" size={14} /><span>{rollbacksQ.error}</span></div>
        {:else if !rollbacksQ.data || (rollbacksQ.data.groups.length === 0 && rollbacksQ.data.events.length === 0)}
          <div class="card empty"><span class="empty-icon"><Icon name="check-circle" size={18} /></span><strong>No rollbacks</strong><p>Every pack booted where it landed.</p></div>
        {:else}
          {#if rollbacksQ.data.groups.length > 0}
            <div class="incidents">
              {#each rollbacksQ.data.groups as g (`${g.channel}:${g.fromSha256}:${g.reason}`)}
                <article class="incident">
                  <header class="row nowrap">
                    <span class="pill square {CHANNEL_TONE[g.channel]}">{CHANNEL_LABEL[g.channel]}</span>
                    <strong class="num">v{g.fromVersion}</strong>
                    <CopyChip value={g.fromSha256} display={shortSha(g.fromSha256)} title="Copy SHA-256" />
                    <span class="spacer"></span>
                    <span class="count danger">{g.count}</span>
                  </header>
                  <p class="mono reason">{g.reason}</p>
                  <span class="faint small" title={formatDateTime(g.lastAt)}>Last {formatRelative(g.lastAt)}</span>
                </article>
              {/each}
            </div>
          {/if}
          {#if rollbacksQ.data.events.length > 0}
            <section class="card">
              <header class="card-head"><h3><span class="card-title-icon"><Icon name="list" size={14} /></span>Recent rollbacks</h3></header>
              <div class="table-wrap">
                <table>
                  <thead>
                    <tr><th>When</th><th>Account</th><th>Phone</th><th>Channel</th><th>From → to</th><th>Reason</th><th>Engine</th></tr>
                  </thead>
                  <tbody>
                    {#each rollbacksQ.data.events as e (e.id)}
                      <tr>
                        <td class="small num" title={formatDateTime(e.at)}>{formatRelative(e.at)}</td>
                        <td>
                          {#if e.regno}
                            <a class="regno-link mono" href={hrefFor("accounts", e.regno)}>{e.regno}</a>
                          {:else if e.installHash}
                            <CopyChip value={e.installHash} display={`anon:${e.installHash.slice(0, 8)}`} title="Anonymous install hash (not linked to regno yet)" />
                          {:else}
                            <span class="faint">—</span>
                          {/if}
                        </td>
                        <td class="small"><span class="mono">{e.deviceId.slice(0, 8)}</span> <span class="faint">{e.platform}</span></td>
                        <td><span class="pill square {CHANNEL_TONE[e.channel]}">{CHANNEL_LABEL[e.channel]}</span></td>
                        <td class="mono small nowrap-cell">
                          v{e.fromVersion} <span class="faint">{shortSha(e.fromSha256)}</span> → v{e.toVersion} <span class="faint">{shortSha(e.toSha256)}</span>
                        </td>
                        <td class="mono small reason-cell">{e.reason}</td>
                        <td class="mono small">{e.engineVersion}</td>
                      </tr>
                    {/each}
                  </tbody>
                </table>
              </div>
            </section>
          {/if}
        {/if}
      </div>
    </TabsPanel>

    <!-- Crashes -->
    <TabsPanel value="crashes">
      <div class="stack">
        <div class="crash-tools">
          {@render channelFilter(crashChannel, (v) => (crashChannel = v))}
          <div class="chips" role="group" aria-label="Phase">
            {#each PHASE_FILTERS as ph (ph)}
              <button type="button" class="chip" aria-pressed={crashPhase === ph} onclick={() => (crashPhase = ph)}>
                {ph === "all" ? "All phases" : PHASE_LABEL[ph]}
              </button>
            {/each}
          </div>
          <InputGroup class="ui-input-group crash-search">
            <Icon name="search" size={14} />
            <Input type="search" placeholder="Entry, SHA or message" aria-label="Filter errors" bind:value={crashSearchInput} />
            <InputClear class="ui-input-clear" aria-label="Clear filter"><Icon name="x" size={12} /></InputClear>
          </InputGroup>
        </div>
        <span class="faint small">
          Scripts that throw fall back to the baseline screen for that entry. Same pack, entry, phase and message group into one card.
        </span>
        {#if crashesQ.loading && !crashesQ.data}
          <div class="skeleton" style="height: 180px;"></div>
        {:else if crashesQ.error && !crashesQ.data}
          <div class="banner danger"><Icon name="alert-circle" size={14} /><span>{crashesQ.error}</span></div>
        {:else if crashGroups.length === 0 && crashEvents.length === 0}
          <div class="card empty">
            <span class="empty-icon"><Icon name="check-circle" size={18} /></span>
            <strong>No script errors</strong>
            <p>{crashSearch || crashChannel !== "all" || crashPhase !== "all" ? "Nothing matches these filters." : "Every entry ran cleanly."}</p>
          </div>
        {:else}
          {#if crashGroups.length > 0}
            <div class="incidents crash-cards">
              {#each crashGroups as g (`${g.channel}:${g.sha256}:${g.entry}:${g.phase}:${g.errorKind}:${g.message}`)}
                <article class="incident crash">
                  <header class="crash-head">
                    <span class="mono crash-entry truncate" title={g.entry}>{g.entry}</span>
                    <span class="spacer"></span>
                    <span class="count danger" title="Total hits">{g.totalHits}</span>
                  </header>
                  <div class="row wrap-row">
                    <span class="pill square {PHASE_TONE[g.phase]}">{PHASE_LABEL[g.phase]}</span>
                    <span class="pill square neutral">{ERROR_KIND_LABEL[g.errorKind]}</span>
                    <span class="pill square {CHANNEL_TONE[g.channel]}">{CHANNEL_LABEL[g.channel]}</span>
                    <span class="mono small">v{g.version}</span>
                    <CopyChip value={g.sha256} display={shortSha(g.sha256)} title="Copy pack SHA-256" />
                  </div>
                  <pre class="code wrap crash-msg">{g.message}</pre>
                  <footer class="row wrap-row small">
                    <span><Icon name="smartphone" size={11} class="inline" /> <span class="num">{g.uniqueInstalls}</span> phone{g.uniqueInstalls === 1 ? "" : "s"}</span>
                    <span class="faint">·</span>
                    <span><span class="num">{g.totalHits}</span> hit{g.totalHits === 1 ? "" : "s"}</span>
                    {#if g.quarantinedCount > 0}
                      <span class="pill warn"><Icon name="ban" size={10} />{g.quarantinedCount} quarantined</span>
                    {/if}
                    <span class="spacer"></span>
                    <span class="faint" title={formatDateTime(g.lastAt)}>Last {formatRelative(g.lastAt)}</span>
                  </footer>
                </article>
              {/each}
            </div>
          {/if}
          {#if crashEvents.length > 0}
            <section class="card">
              <header class="card-head"><h3><span class="card-title-icon"><Icon name="list" size={14} /></span>Recent errors</h3></header>
              <div class="table-wrap">
                <table>
                  <thead>
                    <tr><th>When</th><th>Account</th><th>Phone</th><th>Entry</th><th>Phase / kind</th><th>Message</th><th>Hits</th><th>Engine</th></tr>
                  </thead>
                  <tbody>
                    {#each crashEvents as e (e.id)}
                      <tr>
                        <td class="small num" title={formatDateTime(e.at)}>{formatRelative(e.at)}</td>
                        <td>
                          {#if e.regno}
                            <a class="regno-link mono" href={hrefFor("accounts", e.regno)}>{e.regno}</a>
                          {:else if e.installHash}
                            <CopyChip value={e.installHash} display={`anon:${e.installHash.slice(0, 8)}`} title="Anonymous install hash (not linked to regno yet)" />
                          {:else}
                            <span class="faint">—</span>
                          {/if}
                        </td>
                        <td class="small nowrap-cell"><span class="mono">{e.deviceId.slice(0, 8)}</span> <span class="faint">{e.platform}</span></td>
                        <td class="small">
                          <div class="mono">{e.entry}</div>
                          <div class="faint mono">{CHANNEL_LABEL[e.channel]} v{e.version} · {shortSha(e.sha256)}</div>
                        </td>
                        <td class="small">
                          <div class="row nowrap">
                            <span class="pill square {PHASE_TONE[e.phase]}">{PHASE_LABEL[e.phase]}</span>
                            <span class="faint">{ERROR_KIND_LABEL[e.errorKind]}</span>
                          </div>
                        </td>
                        <td class="mono small reason-cell">{e.message}</td>
                        <td class="num small">
                          {e.count}
                          {#if e.quarantined}<span class="pill warn q-badge" title="This entry now runs on the baseline on this phone">quarantined</span>{/if}
                        </td>
                        <td class="mono small">{e.engineVersion}</td>
                      </tr>
                    {/each}
                  </tbody>
                </table>
              </div>
            </section>
          {/if}
        {/if}
      </div>
    </TabsPanel>

    <!-- Cohorts -->
    <TabsPanel value="cohorts">
      <div class="cohorts">
        <section class="card">
          <header class="card-head">
            <div>
              <h3><span class="card-title-icon"><Icon name="users" size={14} /></span>Accounts off stable</h3>
              <div class="sub">Who tests preview and dev packs, and who is pinned to one pack.</div>
            </div>
            <div class="chips" role="group" aria-label="Cohort">
              {#each COHORTS as c (c)}
                <button type="button" class="chip" aria-pressed={cohortFilter === c} onclick={() => (cohortFilter = c)}>
                  {c === "pinned" ? "Pinned" : CHANNEL_LABEL[c]}
                  {#if q.data && c !== "pinned"}<span class="num chip-n">{q.data.channels[c]?.cohortCount ?? 0}</span>{/if}
                </button>
              {/each}
            </div>
          </header>
          <div class="cohort-tools">
            <InputGroup class="ui-input-group">
              <Icon name="search" size={14} />
              <Input type="search" placeholder="Filter by regno" aria-label="Filter cohort" bind:value={cohortSearchInput} />
              <InputClear class="ui-input-clear" aria-label="Clear filter"><Icon name="x" size={12} /></InputClear>
            </InputGroup>
            {#if cohortFilter !== "pinned" && cohortsQ.data && cohortsQ.data.items.length > 0}
              <button
                type="button"
                class="sm"
                disabled={busy !== null}
                onclick={() => {
                  const regnos = cohortsQ.data?.items.map((r) => r.regno) ?? [];
                  void assign(regnos, "stable", `Move all ${regnos.length} shown accounts back to Stable?`);
                }}
              >
                <Icon name="rotate-ccw" size={12} />Reset shown to stable
              </button>
            {/if}
          </div>
          {#if cohortsQ.loading && !cohortsQ.data}
            <div class="pad"><div class="skeleton" style="height: 140px;"></div></div>
          {:else if cohortsQ.error && !cohortsQ.data}
            <div class="pad"><div class="banner danger"><Icon name="alert-circle" size={14} /><span>{cohortsQ.error}</span></div></div>
          {:else if !cohortsQ.data || cohortsQ.data.items.length === 0}
            <div class="empty"><span class="empty-icon"><Icon name="users" size={18} /></span><strong>Nobody here</strong><p>Assign regnos on the right to start a cohort.</p></div>
          {:else}
            <div class="table-wrap">
              <table>
                <thead><tr><th>Account</th><th>Channel</th><th>Pin</th><th>Active pack</th><th>Phones</th><th></th></tr></thead>
                <tbody>
                  {#each cohortsQ.data.items as r (r.regno)}
                    <tr>
                      <td><a class="regno-link mono" href={hrefFor("accounts", r.regno)}>{r.regno}</a></td>
                      <td><span class="pill square {CHANNEL_TONE[r.packChannel]}">{CHANNEL_LABEL[r.packChannel]}</span></td>
                      <td class="small">
                        {#if r.packPin}
                          <span class="mono" title={r.packPin.note ?? undefined}><Icon name="pin" size={10} class="inline" /> v{r.packPin.version} · {shortSha(r.packPin.sha256)}</span>
                        {:else}<span class="faint">—</span>{/if}
                      </td>
                      <td class="small">
                        {#if r.activePack}
                          <div class="row nowrap">
                            <CopyChip value={r.activePack.sha256} display="v{r.activePack.version} · {shortSha(r.activePack.sha256)}" title="Copy SHA-256" />
                            <span class="pill {HEALTH_TONE[r.activePack.health]}">{HEALTH_LABEL[r.activePack.health]}</span>
                          </div>
                          <div class="faint">{SLOT_LABEL[r.activePack.slot]} · {formatRelative(r.activePack.updatedAt)}</div>
                        {:else}<span class="faint">Not reported</span>{/if}
                      </td>
                      <td class="num">{r.deviceCount}</td>
                      <td>
                        <div class="row nowrap end">
                          {#if r.packPin}
                            <button type="button" class="sm ghost" disabled={busy !== null} onclick={() => clearPin(r.regno)}>
                              {@render spinOr(`unpin:${r.regno}`, "x")}Unpin
                            </button>
                          {/if}
                          {#if r.packChannel !== "stable"}
                            <button type="button" class="sm" disabled={busy !== null} onclick={() => assign([r.regno], "stable")}>To stable</button>
                          {/if}
                        </div>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </section>

        <section class="card assign">
          <header class="card-head"><h3><span class="card-title-icon"><Icon name="user-plus" size={14} /></span>Assign accounts</h3></header>
          <div class="assign-body">
            <div class="field">
              <label for="pk-assign">Regnos <span class="opt num">{assignRegnos.length} parsed</span></label>
              <textarea id="pk-assign" class="mono" rows="6" placeholder="22BCE7001, 22BCE7002&#10;23MIS7010" bind:value={assignText}></textarea>
              <span class="hint">Separate with commas, spaces or new lines.</span>
            </div>
            <div class="field">
              <span class="label">Channel</span>
              <Picker bind:value={assignChannel} items={ORDER.map((c) => ({ value: c, label: CHANNEL_LABEL[c] }))} />
            </div>
            <button type="button" class="primary" disabled={busy !== null || assignRegnos.length === 0} onclick={bulkAssign}>
              {@render spinOr(`assign:${assignChannel}`, "users", 13)}Move {assignRegnos.length || ""} to {CHANNEL_LABEL[ORDER.find((c) => c === assignChannel) ?? "preview"]}
            </button>
          </div>
        </section>
      </div>
    </TabsPanel>
  </Tabs>
</div>

<PublishPackDialog open={publishOpen} channel={publishChannel} {live} onclose={() => (publishOpen = false)} />

<Overlay
  open={inspect !== null}
  title={inspect ? `v${inspect.version} on ${CHANNEL_LABEL[inspect.channel]}` : "Pack"}
  subtitle={inspect ? `Published ${formatDateTime(inspect.publishedAt)} by ${inspect.publishedBy}` : undefined}
  icon="file"
  width={620}
  onclose={() => (inspect = null)}
>
  {#if inspect}
    <dl class="kv">
      <dt>Archive SHA-256</dt><dd><CopyChip value={inspect.archiveSha256} display={shortSha(inspect.archiveSha256)} /></dd>
      {#if inspect.contentSha256}<dt>Content SHA-256</dt><dd><CopyChip value={inspect.contentSha256} display={shortSha(inspect.contentSha256)} /></dd>{/if}
      <dt>Signing key</dt><dd class="mono">{inspect.keyId}</dd>
      <dt>URL</dt><dd class="mono truncate url-cell"><a href={inspect.url} target="_blank" rel="noreferrer">{inspect.url}</a></dd>
      {#if inspect.pinnedSha256}<dt>Pinned</dt><dd class="mono">{shortSha(inspect.pinnedSha256)}</dd>{/if}
      <dt>Status</dt><dd><span class="pill {HISTORY_TONE[inspect.status]}">{HISTORY_LABEL[inspect.status]}</span></dd>
    </dl>
    <div class="form-section">
      <div class="row between">
        <span class="section-label">Manifest</span>
        <CopyChip value={inspect.manifestJson} display="Copy exact bytes" title="Copy the signed manifest bytes" />
      </div>
      <pre class="code">{prettyJson(inspect.manifestJson)}</pre>
    </div>
    <div class="form-section">
      <div class="row between">
        <span class="section-label">Signature</span>
        <CopyChip value={inspect.signatureB64} display="Copy" title="Copy signature" />
      </div>
      <pre class="code wrap">{inspect.signatureB64}</pre>
    </div>
    {#if inspect.notes}<p class="small muted">{inspect.notes}</p>{/if}
  {/if}
  {#snippet footer()}
    {#if inspect && inspect.status !== "active"}
      {@const target = inspect}
      <button
        type="button"
        class="danger"
        disabled={busy !== null}
        onclick={() => {
          inspect = null;
          void rollback(target.channel, { target });
        }}><Icon name="rotate-ccw" size={12} />Revert channel to this pack</button
      >
    {/if}
    <span class="spacer"></span>
    <button type="button" onclick={() => (inspect = null)}>Close</button>
  {/snippet}
</Overlay>

<style>
  .pad {
    padding: 14px 16px;
  }
  .small-empty {
    padding: 22px 16px;
  }

  /* ---------- Alerts ---------- */
  .alert-banner {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    padding: 12px 14px;
    border-radius: var(--radius);
    border: 1px solid var(--danger-line);
    background: linear-gradient(90deg, var(--danger-soft), transparent 80%), var(--surface);
  }
  .alert-icon {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 8px;
    background: var(--danger-soft);
    border: 1px solid var(--danger-line);
    color: var(--danger-fg);
    flex-shrink: 0;
  }
  .alert-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .alert-text strong {
    color: var(--danger-fg);
    font-weight: 600;
  }
  .alert-text .small {
    color: var(--text-2);
  }

  .alert-banner.freeze,
  .alert-banner.vtop {
    border-color: var(--warn-line);
    background: linear-gradient(90deg, var(--warn-soft), transparent 80%), var(--surface);
  }
  .alert-banner.freeze .alert-icon,
  .alert-banner.vtop .alert-icon {
    background: var(--warn-soft);
    border-color: var(--warn-line);
    color: var(--warn-fg);
  }
  .alert-banner.freeze .alert-text strong,
  .alert-banner.vtop .alert-text strong {
    color: var(--warn-fg);
  }
  .alert-text .msg {
    margin-top: 4px;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--bg-sunken);
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--text-2);
    white-space: pre-wrap;
    word-break: break-word;
  }
  .alert-text .reason {
    font-size: 11.5px;
  }
  .kpi-link {
    text-decoration: none;
  }

  /* ---------- Crashes ---------- */
  .crash-tools {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
  }
  .crash-tools :global(.crash-search) {
    flex: 1;
    min-width: 220px;
  }
  .crash-cards {
    grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
  }
  .crash-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .crash-entry {
    font-size: 13px;
    font-weight: 600;
    min-width: 0;
  }
  .wrap-row {
    flex-wrap: wrap;
    gap: 6px;
  }
  .crash-msg {
    max-height: 140px;
    color: var(--danger-fg);
  }
  .q-badge {
    margin-left: 4px;
  }

  /* ---------- Matrix ---------- */
  .matrix {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
    padding: 14px 16px;
  }
  @media (max-width: 1000px) {
    .matrix {
      grid-template-columns: 1fr;
    }
  }
  .track {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
    padding: 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--bg-sunken);
  }
  .track.ch-stable {
    border-color: var(--accent-line);
    background: linear-gradient(180deg, var(--accent-soft), transparent 55%), var(--bg-sunken);
  }
  .track-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .track-name {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-2);
  }
  .ver-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .ver {
    font-size: 22px;
    font-weight: 600;
    letter-spacing: -0.03em;
    line-height: 1;
  }
  .facts {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
    margin: 0;
  }
  .facts > div {
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--surface);
  }
  .facts dt {
    font-size: 10.5px;
    color: var(--text-3);
  }
  .facts dd {
    margin: 0;
    font-size: 12.5px;
  }
  .rollout,
  .health {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .rollout .chips {
    gap: 4px;
  }
  .rollout .chip {
    height: 24px;
    padding: 0 8px;
  }
  .no-pack {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px;
    border-radius: var(--radius-sm);
    border: 1px dashed var(--border);
    color: var(--text-3);
  }
  .hbar {
    display: flex;
    height: 8px;
    border-radius: 999px;
    overflow: hidden;
    background: var(--surface-3);
  }
  .hbar > span {
    height: 100%;
  }
  .seg-ok {
    background: var(--ok);
  }
  .seg-warn {
    background: var(--warn);
  }
  .seg-danger {
    background: var(--danger);
  }
  .seg-safe {
    background: repeating-linear-gradient(135deg, var(--danger) 0 3px, #8f2f33 3px 6px);
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    font-size: 11px;
    color: var(--text-2);
  }
  .legend > span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .sw {
    width: 8px;
    height: 8px;
    border-radius: 2px;
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: auto;
    padding-top: 10px;
    border-top: 1px solid var(--hairline);
  }
  .danger-ghost:hover:not(:disabled) {
    color: var(--danger-fg);
    background: var(--danger-soft);
  }

  /* ---------- Tabs ---------- */
  :global(.packs-tabs) {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .fleet {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 16px;
    align-items: start;
  }
  @media (max-width: 1100px) {
    .fleet {
      grid-template-columns: 1fr;
    }
  }
  .fleet h3 {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .sha-list {
    list-style: none;
    margin: 0;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sha-row {
    width: 100%;
    height: auto;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    grid-template-areas: "id n go" "bar bar bar";
    gap: 6px 8px;
    padding: 8px 10px;
    border: 1px solid transparent;
    background: transparent;
    box-shadow: none;
    text-align: left;
  }
  .sha-row:hover:not(:disabled) {
    background: var(--surface-hover);
    border-color: var(--hairline);
  }
  .sha-id {
    grid-area: id;
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .sha-n {
    grid-area: n;
    font-size: 12px;
    color: var(--text-2);
  }
  .sha-n .bad {
    color: var(--danger-fg);
  }
  .sha-row :global(.sha-go) {
    grid-area: go;
    color: var(--text-3);
    opacity: 0;
    transition: opacity 0.15s;
  }
  .sha-row:hover :global(.sha-go) {
    opacity: 1;
  }
  .sha-bar {
    grid-area: bar;
    display: flex;
    height: 5px;
    border-radius: 999px;
    overflow: hidden;
    background: var(--surface-3);
  }
  .sha-ok {
    background: var(--ok);
  }
  .sha-bad {
    background: var(--danger);
  }
  .sha-rest {
    background: var(--warn);
  }
  .table-wrap {
    overflow-x: auto;
  }
  tr.dim td {
    opacity: 0.72;
  }
  .note-cell {
    max-width: 260px;
    margin-top: 3px;
  }
  .by {
    max-width: 140px;
  }
  .nowrap-cell {
    white-space: nowrap;
  }
  .reason-cell {
    color: var(--danger-fg);
    max-width: 280px;
    word-break: break-word;
  }
  .incidents {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: 10px;
  }
  .incident {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: var(--radius);
    border: 1px solid var(--danger-line);
    background: linear-gradient(180deg, var(--danger-soft), transparent 70%), var(--surface);
  }
  .reason {
    color: var(--danger-fg);
    word-break: break-word;
    font-size: 12px;
  }
  .cohorts {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 300px;
    gap: 16px;
    align-items: start;
  }
  @media (max-width: 1000px) {
    .cohorts {
      grid-template-columns: 1fr;
    }
  }
  .cohort-tools {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--hairline);
  }
  .cohort-tools :global(.ui-input-group) {
    flex: 1;
  }
  .assign-body {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 14px 16px 16px;
  }
  td :global(.inline) {
    display: inline;
    vertical-align: -1px;
  }
  .code {
    margin: 0;
    padding: 10px 12px;
    max-height: 320px;
    overflow: auto;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--bg-sunken);
    font-family: var(--mono);
    font-size: 11.5px;
    line-height: 1.55;
    color: var(--text-2);
  }
  .code.wrap {
    white-space: pre-wrap;
    word-break: break-all;
  }
  .url-cell {
    max-width: 380px;
  }
</style>
