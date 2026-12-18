<script lang="ts" module>
  import type { NoticeSkip, UpdateStatus } from "../lib/clientConfig";

  const SKIP_LABEL: Record<NoticeSkip, string> = {
    scheduled: "not started yet",
    expired: "expired",
    "below-build": "build too new",
    "min-build": "build too old",
    channel: "other channel",
  };

  const UPDATE: Record<UpdateStatus, { label: string; tone: "danger" | "warn" | "ok"; body: string }> = {
    required: { label: "Required update", tone: "danger", body: "Below the hard minimum: the app blocks until it updates." },
    optional: { label: "Optional update", tone: "warn", body: "Below the latest build: the app offers an update." },
    current: { label: "Up to date", tone: "ok", body: "No update prompt." },
  };
</script>

<script lang="ts">
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { Toggle, ToggleGroup } from "@ui-sdk/svelte/toggle";
  import {
    allNoticesOf,
    fromLocalInput,
    SCOPE_MODE_LABEL,
    SCOPE_MODE_TONE,
    simulateConfig,
    toLocalInput,
  } from "../lib/clientConfig";
  import { formatDateTime, formatRelative } from "../lib/format";
  import { CHANNEL_LABEL, configuredPacks } from "../lib/packs";
  import { PACK_CHANNELS, type AdminOverview, type NoticeChannel, type PackChannel } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { data }: { data: AdminOverview } = $props();

  const CHANNELS: NoticeChannel[] = ["play", "sideload", "debug"];
  const FALLBACK_BUILD = 26121401;

  let open = $state(false);
  let buildInput = $state("");
  let channel = $state<NoticeChannel>("play");
  let packChannel = $state<PackChannel>("stable");
  let packInput = $state("");
  // "now", "custom", or the id of a scheduled notice whose start time to jump to.
  let timeMode = $state("now");
  let customTime = $state("");
  let clock = $state(Math.floor(Date.now() / 1000));

  $effect(() => {
    if (!open) return;
    clock = Math.floor(Date.now() / 1000);
    const t = window.setInterval(() => (clock = Math.floor(Date.now() / 1000)), 30_000);
    return () => window.clearInterval(t);
  });

  const defaultBuild = $derived(data.config.versionPolicy.latestBuild ?? FALLBACK_BUILD);
  const build = $derived.by(() => {
    const t = buildInput.trim();
    if (!t) return defaultBuild;
    const n = Number(t);
    return Number.isInteger(n) && n > 0 ? n : null;
  });

  const scheduled = $derived(allNoticesOf(data).filter((n) => n.startsAt !== null && n.startsAt > clock));

  const simTime = $derived.by(() => {
    if (timeMode === "custom") return fromLocalInput(customTime) ?? clock;
    const n = scheduled.find((x) => x.id === timeMode);
    return n?.startsAt ?? clock;
  });

  $effect(() => {
    if (timeMode !== "now" && timeMode !== "custom" && !scheduled.some((n) => n.id === timeMode)) timeMode = "now";
  });

  // Blank pack version = whatever the chosen channel serves now (0 when nothing is published).
  const defaultPack = $derived(configuredPacks(data.config)[packChannel]?.version ?? 0);
  const packVersion = $derived.by(() => {
    const t = packInput.trim();
    if (!t) return defaultPack;
    const n = Number(t);
    return Number.isInteger(n) && n >= 0 ? n : null;
  });
  const hasPackRules = $derived(data.config.killSwitches.some((k) => k.belowPack != null || k.channel));

  const result = $derived(
    build === null || packVersion === null ? null : simulateConfig(data, build, channel, simTime, { version: packVersion, channel: packChannel }),
  );
  const vp = $derived(data.config.versionPolicy);

  function setTimeMode(next: string | undefined) {
    if (!next) return;
    if (next === "custom" && !customTime) customTime = toLocalInput(clock + 3600);
    timeMode = next;
  }
</script>

<Collapsible class="card sim" bind:open>
  <CollapsibleTrigger type="button" class="sim-toggle">
    <span class="card-title-icon"><Icon name="smartphone" size={15} /></span>
    <span class="grow sim-head">
      <span class="sim-title">Config simulator</span>
      <span class="sub">See exactly what one phone gets: update prompt, banners and scope rules.</span>
    </span>
    <Icon name="chevron-down" size={14} class="sim-chev" />
  </CollapsibleTrigger>
  <CollapsiblePanel class="sim-panel">
    <div class="sim-body">
      <div class="sim-inputs">
        <div class="field">
          <label for="sim-build">Build code <span class="opt">Blank = {defaultBuild}</span></label>
          <input id="sim-build" class="mono" inputmode="numeric" placeholder={String(defaultBuild)} aria-invalid={build === null} bind:value={buildInput} />
        </div>
        <div class="field">
          <span class="label">Channel</span>
          <ToggleGroup
            class="seg"
            aria-label="Install channel"
            deselectable={false}
            bind:value={() => [channel], (next) => (channel = CHANNELS.find((c) => c === next[0]) ?? channel)}
          >
            {#each CHANNELS as c (c)}
              <Toggle type="button" value={c}>{c}</Toggle>
            {/each}
          </ToggleGroup>
        </div>
        <div class="field">
          <label for="sim-pack">Script pack <span class="opt">Blank = v{defaultPack}</span></label>
          <input id="sim-pack" class="mono" inputmode="numeric" placeholder={String(defaultPack)} aria-invalid={packVersion === null} bind:value={packInput} />
        </div>
        <div class="field">
          <span class="label">Pack channel {#if hasPackRules}<span class="opt">Used by a switch</span>{/if}</span>
          <ToggleGroup
            class="seg"
            aria-label="Pack channel"
            deselectable={false}
            bind:value={() => [packChannel], (next) => (packChannel = PACK_CHANNELS.find((c) => c === next[0]) ?? packChannel)}
          >
            {#each PACK_CHANNELS as c (c)}
              <Toggle type="button" value={c}>{CHANNEL_LABEL[c]}</Toggle>
            {/each}
          </ToggleGroup>
        </div>
        <div class="field sim-time">
          <span class="label">Simulate time <span class="opt" title={formatDateTime(simTime)}>{simTime === clock ? "now" : formatRelative(simTime)}</span></span>
          <ToggleGroup class="chips" aria-label="Simulate time" deselectable={false} bind:value={() => [timeMode], (next) => setTimeMode(next[0])}>
            <Toggle type="button" class="chip" value="now">Now</Toggle>
            {#each scheduled as n (n.id)}
              <Toggle type="button" class="chip mono" value={n.id} title="When {n.id} starts · {formatDateTime(n.startsAt)}">
                <Icon name="clock" size={11} />{n.id}
              </Toggle>
            {/each}
            <Toggle type="button" class="chip" value="custom">Custom…</Toggle>
          </ToggleGroup>
          {#if timeMode === "custom"}
            <input type="datetime-local" class="sim-dt" aria-label="Custom time" bind:value={customTime} />
          {/if}
        </div>
      </div>

      {#if !result}
        <div class="banner warn">
          <Icon name="alert-circle" size={14} />
          <span>{build === null ? "Build code must be a positive whole number." : "Pack version must be a whole number."}</span>
        </div>
      {:else}
        {@const up = UPDATE[result.update]}
        <div class="sim-out">
          <div class="out-block">
            <span class="section-label">Update</span>
            <div class="update {up.tone}">
              <span class="pill {up.tone}"><span class="dot {up.tone}"></span>{up.label}</span>
              <span class="small faint">{up.body}</span>
            </div>
            <div class="faint small mono">
              min {vp.minBuild ?? "—"} · latest {vp.latestBuild ?? "—"}{vp.latestVersion ? ` (v${vp.latestVersion})` : ""}
            </div>
          </div>

          <div class="out-block">
            <span class="section-label">Banners <span class="count">{result.notices.length}</span></span>
            {#if result.notices.length === 0}
              <span class="faint small">No notice reaches this phone.</span>
            {:else}
              <ul class="out-list">
                {#each result.notices as n (n.id)}
                  {@const tone = n.severity === "danger" ? "danger" : n.severity === "warning" ? "warn" : "info"}
                  <li>
                    <span class="dot {tone}"></span>
                    <span class="grow truncate" title={n.shortMessage}>{n.title}</span>
                    <span class="mono faint small">{n.id}</span>
                    {#if !n.dismissible}<span class="pill square neutral">sticky</span>{/if}
                  </li>
                {/each}
              </ul>
            {/if}
            {#if result.skipped.length > 0}
              <details class="skipped">
                <summary class="faint small">{result.skipped.length} filtered out</summary>
                <ul class="out-list">
                  {#each result.skipped as s (s.notice.id)}
                    <li class="faint">
                      <span class="mono small grow truncate">{s.notice.id}</span>
                      <span class="small">{SKIP_LABEL[s.reason]}</span>
                    </li>
                  {/each}
                </ul>
              </details>
            {/if}
          </div>

          <div class="out-block">
            <span class="section-label">Scope rules <span class="count {result.paused.length > 0 ? 'danger' : ''}">{result.paused.length}</span></span>
            {#if result.paused.length === 0}
              <span class="faint small">Everything runs.</span>
            {:else}
              <ul class="out-list">
                {#each result.paused as ks (ks.scope)}
                  {@const mode = result.modes[ks.scope.trim()] ?? "paused"}
                  <li>
                    <span class="dot {mode === 'paused' ? 'danger' : 'warn'}"></span>
                    <span class="mono small grow truncate">{ks.scope}</span>
                    <span class="pill square {SCOPE_MODE_TONE[mode]}" title="Effective mode on this phone">{SCOPE_MODE_LABEL[mode]}</span>
                    {#if ks.belowPack}<span class="faint small mono">pack &lt;v{ks.belowPack}</span>{/if}
                    {#if ks.channel}<span class="faint small">{ks.channel}</span>{/if}
                    {#if ks.expiresAt}<span class="faint small">ends {formatRelative(ks.expiresAt)}</span>{/if}
                  </li>
                {/each}
              </ul>
            {/if}
            {#if result.spared.length > 0}
              <details class="skipped">
                <summary class="faint small">{result.spared.length} spared by the pack</summary>
                <ul class="out-list">
                  {#each result.spared as sp (sp.ks.scope + sp.reason)}
                    <li class="faint">
                      <span class="mono small grow truncate">{sp.ks.scope}</span>
                      <span class="small">
                        {sp.reason === "pack-version" ? `pack v${packVersion} ≥ v${sp.ks.belowPack}` : `${sp.ks.channel} only`}
                      </span>
                    </li>
                  {/each}
                </ul>
              </details>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </CollapsiblePanel>
</Collapsible>

<style>
  :global(.sim) {
    overflow: hidden;
  }
  :global(.sim-toggle) {
    width: 100%;
    height: auto;
    justify-content: flex-start;
    gap: 10px;
    padding: 14px 16px;
    background: transparent;
    border: none;
    border-radius: 0;
    box-shadow: none;
    text-align: left;
  }
  :global(.sim-toggle:hover:not(:disabled)) {
    background: var(--surface-hover);
  }
  :global(.sim-chev) {
    color: var(--text-3);
    transition: rotate 0.2s var(--ease-out);
  }
  :global(.sim[data-open] .sim-chev) {
    rotate: 180deg;
  }
  .sim-head {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sim-title {
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }
  .sub {
    font-size: 12px;
    font-weight: 400;
    color: var(--text-3);
  }
  :global(.sim-panel) {
    height: var(--collapsible-panel-height);
    overflow: hidden;
    transition: height 0.22s var(--ease-out);
  }
  :global(.sim-panel:is([data-starting-style], [data-ending-style])) {
    height: 0;
  }
  .sim-body {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 14px 16px 16px;
    border-top: 1px solid var(--hairline);
  }
  .sim-inputs {
    display: grid;
    grid-template-columns: minmax(140px, 180px) auto minmax(110px, 150px) auto;
    gap: 14px;
    align-items: start;
  }
  .sim-time {
    grid-column: 1 / -1;
  }
  .sim-dt {
    max-width: 240px;
    height: 30px;
  }
  .sim-time {
    gap: 8px;
  }
  .sim-out {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
  }
  .out-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--surface-2);
    min-width: 0;
  }
  .out-block .section-label {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .update {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
  }
  .out-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .out-list li {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-size: 12.5px;
  }
  .skipped summary {
    cursor: pointer;
    margin-bottom: 6px;
  }
  @media (max-width: 1020px) {
    .sim-inputs,
    .sim-out {
      grid-template-columns: 1fr;
    }
  }
</style>
