<script lang="ts" module>
  import type { IconName } from "./Icon.svelte";
  import type { AdminRelease } from "../lib/types";

  type StepState = "done" | "current" | "failed" | "skipped" | "upcoming";
  interface Step {
    label: string;
    sub: string;
    state: StepState;
    icon: IconName;
    /** 0–1 rollout progress shown under a staged Published step. */
    progress?: number;
  }

  const PRESETS = [10, 25, 50, 100] as const;

  const PLAY_LABEL: Record<string, string> = {
    DRAFT: "Draft",
    NOT_SENT_FOR_REVIEW: "Not sent for review",
    IN_REVIEW: "In review",
    APPROVED_NOT_PUBLISHED: "Approved, not published",
    NOT_APPROVED: "Rejected",
    PUBLISHED: "Published",
    NOT_FOUND: "Not on track",
    UNKNOWN: "Unknown",
  };

  const playLabel = (s: string | null | undefined) => (s ? (PLAY_LABEL[s] ?? s) : "Not polled");

  /** Maps Play's lifecycle + our announce status onto the four-step tracker. */
  function lifecycle(rel: AdminRelease): Step[] {
    const ps = rel.playState ?? "";
    const published = ps === "PUBLISHED";
    const approved = published || ps === "APPROVED_NOT_PUBLISHED";
    const staged = published && rel.rolloutFraction !== null && rel.rolloutFraction < 1;
    const pct = rel.rolloutFraction !== null ? Math.round(rel.rolloutFraction * 100) : 100;

    const review: Step = approved
      ? { label: "Reviewed", sub: "Approved", state: "done", icon: "check" }
      : ps === "IN_REVIEW"
        ? { label: "In review", sub: "Google is reviewing", state: "current", icon: "eye" }
        : ps === "NOT_APPROVED"
          ? { label: "Rejected", sub: "Not approved", state: "failed", icon: "x" }
          : { label: "Review", sub: playLabel(ps || null), state: "upcoming", icon: "eye" };

    const live: Step = staged
      ? { label: "Staged rollout", sub: `${pct}% of users`, state: "current", icon: "activity", progress: rel.rolloutFraction ?? 0 }
      : published
        ? { label: "Published", sub: "100% of users", state: "done", icon: "check" }
        : ps === "APPROVED_NOT_PUBLISHED"
          ? { label: "Publish", sub: "Waiting to go live", state: "current", icon: "clock" }
          : { label: "Publish", sub: rel.track, state: "upcoming", icon: "globe" };

    const final: Step =
      rel.status === "announced"
        ? { label: "Announced", sub: rel.announcedBy === "auto" ? "Automatically" : rel.announcedBy ? `By ${rel.announcedBy}` : "Done", state: "done", icon: "check" }
        : rel.status === "skipped"
          ? { label: "Skipped", sub: "Not tracked", state: "skipped", icon: "minus" }
          : { label: "Announce", sub: published ? "Ready" : "After publish", state: published ? "current" : "upcoming", icon: "megaphone" };

    return [{ label: "Registered", sub: "Pending", state: "done", icon: "check" }, review, live, final];
  }
</script>

<script lang="ts">
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { Tabs, TabsIndicator, TabsList, TabsPanel, TabsTab } from "@ui-sdk/svelte/tabs";
  import { Toggle, ToggleGroup } from "@ui-sdk/svelte/toggle";
  import { callAdmin, toasts, useQuery } from "../lib/convex.svelte";
  import { confirmAction } from "../lib/confirm.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import type { AdminPlayTracks } from "../lib/types";
  import CiPanel from "./CiPanel.svelte";
  import CopyChip from "./CopyChip.svelte";
  import GuidesViewer from "./GuidesViewer.svelte";
  import Icon from "./Icon.svelte";
  import PageHeader from "./PageHeader.svelte";
  import PlayTrackMatrix from "./PlayTrackMatrix.svelte";

  type PromoteAction = "testing" | "production" | "widen";

  const q = useQuery<AdminRelease[]>("releases");
  const playQ = useQuery<AdminPlayTracks>("playTracks");
  let busy = $state<string | null>(null);
  let tab = $state<"play" | "guides">("play");
  let rolloutInputs = $state<Record<number, string>>({});
  let expanded = $state<Record<number, boolean>>({});

  const counts = $derived.by(() => {
    const c = { pending: 0, announced: 0, skipped: 0 };
    for (const r of q.data ?? []) c[r.status]++;
    return c;
  });

  /** Effective rollout % for an action: the typed/preset value, else 10% for production and 100% for widen. */
  function pctFor(rel: AdminRelease, action: Exclude<PromoteAction, "testing">): number {
    const raw = rolloutInputs[rel.versionCode]?.trim();
    return raw ? Number(raw) : action === "widen" ? 100 : 10;
  }

  async function pollNow() {
    busy = "poll";
    const res = (await callAdmin("releasePollPlay", {})) as {
      checked?: number;
      announced?: number;
      updated?: number;
      configured?: boolean;
    } | null;
    if (res) {
      if (res.configured === false) toasts.err("PLAY_SERVICE_ACCOUNT_JSON is not configured on Convex.");
      else toasts.ok(`Polled Play: checked ${res.checked ?? 0}, announced ${res.announced ?? 0}, updated ${res.updated ?? 0}`);
    }
    busy = null;
  }

  async function promote(rel: AdminRelease, action: PromoteAction) {
    let rollout: number | undefined;
    if (action !== "testing") {
      const pct = pctFor(rel, action);
      if (!Number.isFinite(pct) || pct <= 0 || pct > 100) {
        toasts.err("Rollout percentage must be between 1 and 100.");
        return;
      }
      rollout = pct / 100;
    }
    const pctLabel = `${Math.round((rollout ?? 0) * 100)}%`;
    const name = `v${rel.versionName} (${rel.versionCode})`;
    const ok = await confirmAction(
      action === "testing"
        ? {
            title: `Promote ${name} to testing?`,
            body: "Copies this build to the closed/open testing tracks on Google Play.",
            confirmLabel: "Promote to testing",
            tone: "accent",
          }
        : action === "production"
          ? {
              title: `Promote ${name} to production?`,
              body: "Starts a staged production rollout. Play refuses if production already has a release in review.",
              details: [`Rollout: ${pctLabel} of users`, `Current Play state: ${playLabel(rel.playState)}`],
              confirmLabel: `Roll out to ${pctLabel}`,
              tone: "warn",
            }
          : {
              title: `Widen ${name} to ${pctLabel}?`,
              body: "Raises the production rollout. Rollouts can't be narrowed again from here.",
              details: [
                `From: ${rel.rolloutFraction !== null ? `${Math.round(rel.rolloutFraction * 100)}%` : "unknown"}`,
                `To: ${pctLabel}`,
              ],
              confirmLabel: `Widen to ${pctLabel}`,
              tone: "warn",
            },
    );
    if (!ok) return;

    busy = `promote:${rel.versionCode}:${action}`;
    const res = (await callAdmin("releasePromote", {
      versionCode: rel.versionCode,
      action,
      ...(rollout !== undefined ? { rollout } : {}),
    })) as { ok: boolean; message: string } | null;
    if (res) {
      if (res.ok) toasts.ok(res.message.replace(/\*\*/g, ""));
      else toasts.err(res.message.replace(/\*\*/g, ""));
    }
    busy = null;
  }

  async function announce(rel: AdminRelease) {
    const ok = await confirmAction({
      title: `Announce v${rel.versionName} now?`,
      body: "Posts the changelog without waiting for the Play watcher.",
      details: ["Discord release card", "GitHub release", "versionPolicy update prompt"],
      confirmLabel: "Announce",
      tone: "accent",
    });
    if (!ok) return;
    busy = `announce:${rel.versionCode}`;
    const res = (await callAdmin("releaseAnnounce", { versionCode: rel.versionCode })) as {
      ok?: boolean;
      alreadyAnnounced?: boolean;
      errors?: string[];
    } | null;
    if (res?.ok) {
      toasts.ok(res.alreadyAnnounced ? "Already announced." : `Announced ${rel.versionName}`);
    } else if (res?.errors?.length) {
      toasts.err(res.errors.join("; "));
    }
    busy = null;
  }

  async function skip(rel: AdminRelease) {
    const ok = await confirmAction({
      title: `Skip v${rel.versionName}?`,
      body: "The Play watcher stops tracking this build and it will never be announced automatically.",
      confirmLabel: "Skip release",
      tone: "danger",
    });
    if (!ok) return;
    busy = `skip:${rel.versionCode}`;
    await callAdmin("releaseSkip", { versionCode: rel.versionCode }, `Skipped ${rel.versionName}`);
    busy = null;
  }

  const statusTone = (s: AdminRelease["status"]) => (s === "announced" ? "ok" : s === "pending" ? "warn" : "neutral");
</script>

{#snippet spinOr(key: string, icon: IconName)}
  <Icon name={busy === key ? "refresh" : icon} size={12} class={busy === key ? "spin" : ""} />
{/snippet}

<PageHeader icon="rocket" title="Releases" subtitle="Google Play tracks, CI runs and the builds the Play watcher tracks.">
  {#if q.data && q.data.length > 0}
    <span class="pill {counts.pending > 0 ? 'warn' : 'neutral'}"><span class="num">{counts.pending}</span> pending</span>
  {/if}
  <button type="button" class="primary" disabled={busy === "poll"} onclick={pollNow}>
    <Icon name="refresh" size={14} class={busy === "poll" ? "spin" : ""} />
    {busy === "poll" ? "Polling…" : "Poll Google Play"}
  </button>
</PageHeader>

<Tabs class="rel-tabs" bind:value={() => tab, (v) => (tab = v === "guides" ? "guides" : "play")}>
  <TabsList class="ui-tabs-list" aria-label="Releases view">
    <TabsTab class="ui-tabs-tab" value="play"><Icon name="rocket" size={13} />Play &amp; Releases</TabsTab>
    <TabsTab class="ui-tabs-tab" value="guides"><Icon name="file" size={13} />Deployed Guides</TabsTab>
    <TabsIndicator class="ui-tabs-indicator" />
  </TabsList>

  <TabsPanel value="play">
    <div class="stack top">
      <PlayTrackMatrix data={playQ.data} error={playQ.error} />
      <CiPanel highestVersionCode={playQ.data?.snapshot?.highestVersionCode ?? null} />
    </div>

    <div class="tracked-head">
      <h2 class="section-label">Tracked releases</h2>
      <span class="faint small">Registered by CI and checked on Google Play every 10 minutes.</span>
    </div>

    {#if q.loading && !q.data}
      <div class="stack">
        <div class="skeleton" style="height: 260px;"></div>
        <div class="skeleton" style="height: 200px;"></div>
      </div>
    {:else if q.error && !q.data}
      <div class="banner danger"><Icon name="alert-circle" size={15} /><span>{q.error}</span></div>
    {:else if !q.data || q.data.length === 0}
      <div class="card">
        <div class="empty">
          <span class="empty-icon"><Icon name="rocket" size={18} /></span>
          <strong>No releases yet</strong>
          <p>CI registers each build through <span class="mono">/internal/releases/register</span>; it shows up here right away.</p>
        </div>
      </div>
    {:else}
      <div class="stack">
        {#each q.data as rel, idx (rel.versionCode)}
          {@const steps = lifecycle(rel)}
          {@const isOpen = expanded[rel.versionCode] ?? idx === 0}
          {@const itemCount = rel.sections.reduce((n, s) => n + s.items.length, 0)}
          <article class="card rel" class:muted-card={rel.status === "skipped"}>
            <header class="rel-head">
              <div class="rel-id">
                <h2 class="rel-ver">v{rel.versionName}</h2>
                <CopyChip value={String(rel.versionCode)} label="code" title="Copy versionCode" />
                <span class="pill square neutral"><Icon name="layers" size={11} />{rel.track}</span>
                <span class="pill {statusTone(rel.status)}">
                  <span class="dot {statusTone(rel.status) === 'neutral' ? '' : statusTone(rel.status)}" class:pulse={rel.status === "pending"}></span>
                  {rel.status === "pending" ? "Pending" : rel.status === "announced" ? "Announced" : "Skipped"}
                </span>
              </div>
              <div class="rel-links">
                {#if rel.lastCheckedAt}
                  <span class="faint small num" title="Last Play check · {formatDateTime(rel.lastCheckedAt)}">
                    <Icon name="clock" size={12} class="inline-icon" /> {formatRelative(rel.lastCheckedAt)}
                  </span>
                {/if}
                {#if rel.githubReleaseUrl}
                  <a class="gh" href={rel.githubReleaseUrl} target="_blank" rel="noreferrer">
                    <Icon name="github" size={13} />GitHub<Icon name="external" size={11} />
                  </a>
                {/if}
              </div>
            </header>

            <!-- Lifecycle -->
            <ol class="steps">
              {#each steps as s, i (i)}
                <li class="step {s.state}">
                  <span class="step-track">
                    <span class="step-mark">
                      {#if s.state === "current"}<span class="step-pulse"></span>{/if}
                      <Icon name={s.state === "done" ? "check" : s.icon} size={12} stroke={2.2} />
                    </span>
                    <span class="step-line"></span>
                  </span>
                  <span class="step-text">
                    <span class="step-label">{s.label}</span>
                    <span class="step-sub truncate">{s.sub}</span>
                    {#if s.progress !== undefined}
                      <span class="meter warn step-meter"><span style:width="{Math.round(s.progress * 100)}%"></span></span>
                    {/if}
                  </span>
                </li>
              {/each}
            </ol>

            <div class="rel-body">
              <div class="row play-row">
                <span class="faint small">Google Play</span>
                <span class="mono small">{rel.playState ?? "—"}</span>
                {#if rel.rolloutFraction !== null}
                  <span class="faint small num">· {Math.round(rel.rolloutFraction * 100)}% rollout</span>
                {/if}
                {#if rel.announcedAt}
                  <span class="spacer"></span>
                  <span class="faint small" title={formatDateTime(rel.announcedAt)}>Announced {formatRelative(rel.announcedAt)}</span>
                {/if}
              </div>

              {#if rel.summary}
                <p class="summary">{rel.summary}</p>
              {/if}

              {#if rel.lastError}
                <div class="banner danger"><Icon name="alert-circle" size={14} /><span class="mono small err">{rel.lastError}</span></div>
              {/if}

              {#if rel.sections.length > 0}
                <Collapsible class="rel-log" bind:open={() => isOpen, (open) => (expanded[rel.versionCode] = open)}>
                  <CollapsibleTrigger type="button" class="rel-log-toggle">
                    <Icon name="chevron-right" size={13} class="rel-log-chev" />
                    <Icon name="file" size={13} />
                    Changelog
                    <span class="count">{itemCount}</span>
                  </CollapsibleTrigger>
                  <CollapsiblePanel class="rel-log-panel">
                    <div class="sections">
                      {#each rel.sections as sec, si (si)}
                        <section class="sec">
                          <h3 class="section-label">{sec.title}</h3>
                          <ul>
                            {#each sec.items as item, ii (ii)}
                              <li>{item}</li>
                            {/each}
                          </ul>
                        </section>
                      {/each}
                    </div>
                  </CollapsiblePanel>
                </Collapsible>
              {/if}
            </div>

            <!-- Controls -->
            <footer class="rel-foot">
              <div class="ctl">
                <span class="section-label">Rollout</span>
                <ToggleGroup
                  class="chips"
                  aria-label="Rollout preset"
                  deselectable={false}
                  bind:value={() => [rolloutInputs[rel.versionCode]?.trim() ?? ""], (next) => next[0] !== undefined && (rolloutInputs[rel.versionCode] = next[0])}
                >
                  {#each PRESETS as p (p)}
                    <Toggle type="button" class="chip mono" value={String(p)}>{p}%</Toggle>
                  {/each}
                </ToggleGroup>
                <label class="pct">
                  <input
                    type="number"
                    min="1"
                    max="100"
                    placeholder="—"
                    aria-label="Custom rollout percentage"
                    value={rolloutInputs[rel.versionCode] ?? ""}
                    oninput={(e) => (rolloutInputs[rel.versionCode] = e.currentTarget.value)}
                  />
                  <span class="pct-suffix">%</span>
                </label>
              </div>
              <div class="ctl actions">
                <button type="button" class="sm" disabled={busy !== null} onclick={() => promote(rel, "testing")}>
                  {@render spinOr(`promote:${rel.versionCode}:testing`, "arrow-right")}Testing
                </button>
                <button type="button" class="sm ok" disabled={busy !== null} onclick={() => promote(rel, "production")}>
                  {@render spinOr(`promote:${rel.versionCode}:production`, "arrow-right")}Production
                  <span class="num btn-pct">{pctFor(rel, "production")}%</span>
                </button>
                <button type="button" class="sm" disabled={busy !== null} onclick={() => promote(rel, "widen")}>
                  {@render spinOr(`promote:${rel.versionCode}:widen`, "maximize")}Widen
                  <span class="num btn-pct">{pctFor(rel, "widen")}%</span>
                </button>
                {#if rel.status === "pending"}
                  <span class="vsep"></span>
                  <button type="button" class="sm ghost danger-ghost" disabled={busy !== null} onclick={() => skip(rel)}>
                    {#if busy === `skip:${rel.versionCode}`}<Icon name="refresh" size={12} class="spin" />{/if}Skip
                  </button>
                  <button type="button" class="sm primary" disabled={busy !== null} onclick={() => announce(rel)}>
                    {@render spinOr(`announce:${rel.versionCode}`, "megaphone")}Announce now
                  </button>
                {/if}
              </div>
            </footer>
          </article>
        {/each}
      </div>
    {/if}
  </TabsPanel>

  <TabsPanel value="guides">
    {#if tab === "guides"}<GuidesViewer latestPlayBuild={playQ.data?.snapshot?.highestVersionCode ?? null} />{/if}
  </TabsPanel>
</Tabs>

<style>
  :global(.rel-tabs) {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .top {
    margin-bottom: 28px;
  }
  .tracked-head {
    display: flex;
    align-items: baseline;
    gap: 10px;
    flex-wrap: wrap;
    margin-bottom: 12px;
  }
  .rel {
    overflow: hidden;
  }
  .muted-card {
    opacity: 0.72;
  }
  .muted-card:hover {
    opacity: 1;
  }
  .rel-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 14px 16px;
    border-bottom: 1px solid var(--hairline);
  }
  .rel-id {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .rel-ver {
    font-size: 16px;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
    margin-right: 2px;
  }
  .rel-links {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .rel-links :global(.inline-icon) {
    display: inline;
    vertical-align: -2px;
  }
  .gh {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 9px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-2);
    font-size: 12px;
    font-weight: 500;
  }
  .gh:hover {
    text-decoration: none;
    color: var(--text);
    border-color: var(--border-strong);
  }

  /* ---------- Lifecycle tracker ---------- */
  .steps {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    list-style: none;
    margin: 0;
    padding: 16px 16px 14px;
    gap: 0;
    background: var(--bg-sunken);
    border-bottom: 1px solid var(--hairline);
  }
  .step {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }
  .step-track {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  /* Connector to the next step */
  .step-line {
    flex: 1;
    height: 1px;
    margin-right: 6px;
    background: var(--border);
  }
  .step.done .step-line {
    background: var(--ok-line);
  }
  .step:last-child .step-line {
    visibility: hidden;
  }
  .step-mark {
    position: relative;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    flex-shrink: 0;
    border: 1px solid var(--border-strong);
    background: var(--surface);
    color: var(--text-3);
  }
  .step.done .step-mark {
    background: var(--ok-soft);
    border-color: var(--ok-line);
    color: var(--ok);
  }
  .step.current .step-mark {
    background: var(--warn-soft);
    border-color: var(--warn-line);
    color: var(--warn-fg);
  }
  .step.failed .step-mark {
    background: var(--danger-soft);
    border-color: var(--danger-line);
    color: var(--danger-fg);
  }
  .step.skipped .step-mark {
    background: var(--surface-3);
    color: var(--text-2);
  }
  .step-pulse {
    position: absolute;
    inset: -4px;
    border-radius: 50%;
    border: 1px solid var(--warn-line);
    animation: dot-pulse 2.4s var(--ease-in-out) infinite;
  }
  .step-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
    padding-right: 12px;
  }
  .step-label {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-3);
  }
  .step.done .step-label,
  .step.current .step-label {
    color: var(--text);
  }
  .step.failed .step-label {
    color: var(--danger-fg);
  }
  .step-sub {
    font-size: 11.5px;
    color: var(--text-3);
  }
  .step-meter {
    margin-top: 6px;
    height: 4px;
    max-width: 140px;
  }
  @media (max-width: 720px) {
    .steps {
      grid-template-columns: 1fr 1fr;
      row-gap: 14px;
    }
    .step:nth-child(2) .step-line {
      visibility: hidden;
    }
  }

  /* ---------- Body ---------- */
  .rel-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 16px;
  }
  .play-row {
    gap: 6px;
  }
  .summary {
    font-size: 13px;
    color: var(--text-2);
    line-height: 1.55;
  }
  .err {
    word-break: break-word;
  }
  :global(.rel-log) {
    border: 1px solid var(--hairline);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }
  :global(.rel-log-toggle) {
    width: 100%;
    justify-content: flex-start;
    gap: 7px;
    height: 34px;
    padding: 0 10px;
    border: none;
    border-radius: 0;
    box-shadow: none;
    background: var(--surface);
    color: var(--text-2);
    font-size: 12.5px;
  }
  :global(.rel-log-toggle:hover:not(:disabled)) {
    background: var(--surface-hover);
    color: var(--text);
  }
  :global(.rel-log-toggle:active:not(:disabled)) {
    transform: none;
  }
  :global(.rel-log-toggle .rel-log-chev) {
    color: var(--text-3);
    transition: transform 0.15s var(--ease-out);
  }
  :global(.rel-log-toggle[data-open] .rel-log-chev) {
    transform: rotate(90deg);
  }
  :global(.rel-log-panel) {
    height: var(--collapsible-panel-height);
    overflow: hidden;
    transition: height 0.2s var(--ease-out);
  }
  :global(.rel-log-panel:is([data-starting-style], [data-ending-style])) {
    height: 0;
  }
  .sections {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 14px 20px;
    padding: 12px 14px 14px 34px;
    border-top: 1px solid var(--hairline);
    background: var(--bg-sunken);
  }
  .sec ul {
    margin: 6px 0 0;
    padding-left: 16px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .sec li {
    font-size: 12.5px;
    color: var(--text-2);
    line-height: 1.5;
  }
  .sec li::marker {
    color: var(--text-3);
  }

  /* ---------- Controls ---------- */
  .rel-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 10px 16px;
    border-top: 1px solid var(--hairline);
    background: var(--surface-2);
  }
  .ctl {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .ctl :global(.chips) {
    gap: 4px;
  }
  .ctl :global(.chip) {
    height: 24px;
    padding: 0 8px;
  }
  .pct {
    position: relative;
    display: flex;
    align-items: center;
    width: 72px;
  }
  .pct input {
    height: 26px;
    padding: 0 22px 0 8px;
    font-size: 12px;
    text-align: right;
    -moz-appearance: textfield;
    appearance: textfield;
  }
  .pct input::-webkit-outer-spin-button,
  .pct input::-webkit-inner-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }
  .pct-suffix {
    position: absolute;
    right: 8px;
    font-size: 12px;
    color: var(--text-3);
    pointer-events: none;
  }
  .btn-pct {
    font-size: 11px;
    opacity: 0.7;
    margin-left: 1px;
  }
  .vsep {
    width: 1px;
    height: 18px;
    background: var(--border);
    margin: 0 2px;
  }
  .danger-ghost:hover:not(:disabled) {
    color: var(--danger-fg);
    background: var(--danger-soft);
  }
</style>
