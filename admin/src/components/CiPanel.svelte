<script lang="ts" module>
  import type { CiWorkflowRun } from "../lib/types";
  import type { IconName } from "./Icon.svelte";

  const POLL_MS = 15_000;
  const ACTIVE = new Set(["queued", "in_progress", "waiting", "requested", "pending"]);

  function runState(run: CiWorkflowRun): { label: string; tone: "ok" | "warn" | "danger" | "neutral" | "info"; icon: IconName } {
    if (run.status === "queued" || run.status === "waiting" || run.status === "requested" || run.status === "pending") {
      return { label: "Queued", tone: "neutral", icon: "clock" };
    }
    if (run.status === "in_progress") return { label: "Running", tone: "info", icon: "refresh" };
    switch (run.conclusion) {
      case "success":
        return { label: "Success", tone: "ok", icon: "check-circle" };
      case "failure":
      case "timed_out":
      case "startup_failure":
        return { label: run.conclusion === "failure" ? "Failed" : run.conclusion.replace(/_/g, " "), tone: "danger", icon: "x-circle" };
      case "cancelled":
        return { label: "Cancelled", tone: "neutral", icon: "ban" };
      default:
        return { label: run.conclusion ?? run.status, tone: "warn", icon: "alert-circle" };
    }
  }

  const isoSecs = (iso: string) => Math.floor(Date.parse(iso) / 1000);
</script>

<script lang="ts">
  import { Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/svelte/tooltip";
  import { onMount } from "svelte";
  import { callAdmin } from "../lib/convex.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import type { AdminCiStatus } from "../lib/types";
  import CiTriggerDialog from "./CiTriggerDialog.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    highestVersionCode: number | null;
  }

  let { highestVersionCode }: Props = $props();

  let status = $state<AdminCiStatus | null>(null);
  let loading = $state(false);
  let triggerOpen = $state(false);

  const ready = $derived(status && status.ok && status.configured ? status : null);
  const active = $derived(ready?.runs.some((r) => ACTIVE.has(r.status)) ?? false);
  const behindPlay = $derived(
    ready?.mainVersion && highestVersionCode !== null ? ready.mainVersion.versionCode <= highestVersionCode : false,
  );

  async function load() {
    loading = true;
    const res = await callAdmin<AdminCiStatus>("ciStatus", {});
    loading = false;
    if (res) status = res;
  }

  onMount(() => {
    void load();
  });

  $effect(() => {
    if (!active) return;
    const id = window.setInterval(() => {
      if (!loading) void load();
    }, POLL_MS);
    return () => window.clearInterval(id);
  });

  function afterTrigger() {
    // GitHub takes a moment to list a freshly dispatched run.
    window.setTimeout(() => void load(), 4000);
  }
</script>

<section class="card" aria-labelledby="ci-title">
  <header class="card-head">
    <div class="grow">
      <h2 id="ci-title"><span class="card-title-icon"><Icon name="github" size={15} /></span>GitHub Actions</h2>
      <div class="sub">
        {#if ready}
          <span class="mono">{ready.repo}</span> · <span class="mono">android-release.yml</span>
          {#if active}<span class="live"><span class="dot info pulse"></span>polling every 15s</span>{/if}
        {:else}
          App Release workflow runs
        {/if}
      </div>
    </div>
    <div class="row nowrap">
      <Tooltip>
        <TooltipTrigger class="ghost icon sm" aria-label="Refresh runs" disabled={loading} onclick={load}>
          <Icon name="refresh" size={14} class={loading ? "spin" : ""} />
        </TooltipTrigger>
        <TooltipContent class="ui-tooltip" sideOffset={6}>Refresh runs</TooltipContent>
      </Tooltip>
      <button type="button" class="sm primary" disabled={!ready} onclick={() => (triggerOpen = true)}>
        <Icon name="play" size={12} />Run workflow
      </button>
    </div>
  </header>

  {#if !status}
    <div class="pad stack-sm">
      <div class="skeleton" style="height: 40px;"></div>
      <div class="skeleton" style="height: 120px;"></div>
    </div>
  {:else if !status.ok}
    <div class="pad"><div class="banner danger"><Icon name="alert-circle" size={14} /><span>{status.error}</span></div></div>
  {:else if !status.configured}
    <div class="empty">
      <span class="empty-icon"><Icon name="github" size={18} /></span>
      <strong>GitHub isn't connected</strong>
      <p>Set <span class="mono">GITHUB_TOKEN</span> and <span class="mono">GITHUB_REPO</span> on Convex to see and start release runs.</p>
    </div>
  {:else}
    {@const s = status}
    <div class="pad version">
      <div class="vbox">
        <span class="section-label">main · app/module.yaml</span>
        {#if s.mainVersion}
          <span class="vval"><span class="mono">v{s.mainVersion.versionName}</span><span class="faint mono">({s.mainVersion.versionCode})</span></span>
        {:else}
          <span class="faint">Couldn't read the version</span>
        {/if}
      </div>
      <div class="vbox">
        <span class="section-label">Highest on Play</span>
        <span class="vval mono">{highestVersionCode ?? "—"}</span>
      </div>
      {#if behindPlay}
        <span class="pill warn"><Icon name="alert-circle" size={11} />Bump versionCode before a versioned upload</span>
      {:else if s.mainVersion && highestVersionCode !== null}
        <span class="pill ok"><Icon name="check" size={11} />Ahead of Play</span>
      {/if}
    </div>

    {#each s.warnings as w (w)}
      <div class="pad warn-row"><div class="banner warn"><Icon name="alert" size={14} /><span>{w}</span></div></div>
    {/each}

    {#if s.runs.length === 0}
      <div class="empty">
        <span class="empty-icon"><Icon name="activity" size={18} /></span>
        <strong>No runs yet</strong>
        <p>Runs of the App Release workflow show up here.</p>
      </div>
    {:else}
      <ul class="runs">
        {#each s.runs as run (run.id)}
          {@const st = runState(run)}
          <li class="run">
            <span class="run-state pill {st.tone}">
              <Icon name={st.icon} size={11} class={run.status === "in_progress" ? "spin" : ""} />{st.label}
            </span>
            <div class="run-main">
              <span class="run-title truncate" title={run.commitTitle ?? run.name}>{run.commitTitle ?? run.name}</span>
              <span class="run-meta">
                <span class="mono"><Icon name="git-commit" size={11} class="inl" />{run.headSha.slice(0, 7)}</span>
                <span class="mono"><Icon name="git-branch" size={11} class="inl" />{run.headBranch}</span>
                <span class="faint">{run.event.replace(/_/g, " ")}</span>
              </span>
            </div>
            <span class="faint small num run-time" title={formatDateTime(isoSecs(run.createdAt))}>{formatRelative(isoSecs(run.createdAt))}</span>
            <a class="logs" href={run.htmlUrl} target="_blank" rel="noreferrer">Logs<Icon name="external" size={11} /></a>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<CiTriggerDialog
  bind:open={triggerOpen}
  mainVersion={ready?.mainVersion ?? null}
  {highestVersionCode}
  ontriggered={afterTrigger}
/>

<style>
  .pad {
    padding: 14px 16px;
  }
  .live {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: 8px;
    color: var(--info-fg);
  }
  .live .dot {
    width: 6px;
    height: 6px;
  }
  .version {
    display: flex;
    align-items: center;
    gap: 24px;
    flex-wrap: wrap;
    border-bottom: 1px solid var(--hairline);
  }
  .vbox {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .vval {
    display: inline-flex;
    gap: 6px;
    align-items: baseline;
    font-size: 14px;
  }
  .vval .mono {
    font-size: 13.5px;
  }
  .warn-row {
    padding-bottom: 0;
  }
  .runs {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .run {
    display: grid;
    grid-template-columns: 104px minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 12px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--hairline);
  }
  .run:last-child {
    border-bottom: none;
  }
  .run-state {
    justify-self: start;
  }
  .run-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .run-title {
    font-size: 13px;
    font-weight: 500;
  }
  .run-meta {
    display: flex;
    gap: 12px;
    flex-wrap: wrap;
    font-size: 11.5px;
    color: var(--text-2);
  }
  .run-meta .mono {
    font-size: 11px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .logs {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
  }
  @media (max-width: 640px) {
    .run {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    .run-state {
      grid-column: 1 / -1;
    }
    .run-time {
      display: none;
    }
  }
</style>
