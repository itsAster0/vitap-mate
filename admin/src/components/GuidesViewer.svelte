<script lang="ts" module>
  import type { GuideItem } from "../lib/types";

  const itemText = (it: GuideItem) => (typeof it === "string" ? it : it.text);
</script>

<script lang="ts">
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { useQuery } from "../lib/convex.svelte";
  import type { AdminGuidesData } from "../lib/types";
  import CopyChip from "./CopyChip.svelte";
  import Icon from "./Icon.svelte";

  let { latestPlayBuild }: { latestPlayBuild: number | null } = $props();

  const q = useQuery<AdminGuidesData>("guides");
  let expanded = $state<Record<number, boolean>>({});

  const releases = $derived(q.data?.updates.releases ?? []);
  const steps = $derived(q.data?.forwarding.blocks ?? []);
  const newest = $derived(releases.reduce((max, r) => Math.max(max, r.code), 0));
  const hasLatest = $derived(latestPlayBuild === null || releases.some((r) => r.code === latestPlayBuild));
</script>

{#if q.loading && !q.data}
  <div class="stack">
    <div class="skeleton" style="height: 56px;"></div>
    <div class="skeleton" style="height: 280px;"></div>
  </div>
{:else if q.error && !q.data}
  <div class="banner danger"><Icon name="alert-circle" size={14} /><span>{q.error}</span></div>
{:else if q.data}
  <div class="stack">
    {#if latestPlayBuild !== null}
      {#if hasLatest}
        <div class="banner info">
          <Icon name="check-circle" size={14} />
          <span>Build <span class="mono">{latestPlayBuild}</span>, the newest on Google Play, has an entry in updates.json.</span>
        </div>
      {:else}
        <div class="banner warn">
          <Icon name="alert" size={14} />
          <span>
            Build <span class="mono">{latestPlayBuild}</span> is on Google Play but has no entry in updates.json: phones on it see no “What's new”. Newest
            entry is <span class="mono">{newest || "—"}</span>.
          </span>
        </div>
      {/if}
    {/if}

    <section class="card">
      <header class="card-head">
        <div>
          <h3><span class="card-title-icon"><Icon name="megaphone" size={14} /></span>What's new · guides/updates.json</h3>
          <div class="sub">The release notes the app shows after an update, as deployed with Convex.</div>
        </div>
        <span class="count">{releases.length}</span>
      </header>
      {#if releases.length === 0}
        <div class="empty"><p>No releases in the deployed guide.</p></div>
      {:else}
        <ul class="g-list">
          {#each releases as r, i (r.code)}
            {@const isOpen = expanded[r.code] ?? i === 0}
            {@const itemCount = (r.sections ?? []).reduce((n, s) => n + s.items.length, 0)}
            <li class="g-rel" class:latest={r.code === latestPlayBuild}>
              <Collapsible bind:open={() => isOpen, (o) => (expanded[r.code] = o)}>
                <CollapsibleTrigger type="button" class="g-toggle">
                  <Icon name="chevron-right" size={13} class="g-chev" />
                  <strong class="g-ver">v{r.version}</strong>
                  <span class="mono faint small">{r.code}</span>
                  {#if r.code === latestPlayBuild}<span class="pill ok"><span class="dot ok"></span>Newest on Play</span>{/if}
                  <span class="grow"></span>
                  <span class="faint small num">{itemCount} item{itemCount === 1 ? "" : "s"}</span>
                </CollapsibleTrigger>
                <CollapsiblePanel class="g-panel">
                  <div class="g-body">
                    <div class="row"><CopyChip value={String(r.code)} label="code" title="Copy versionCode" /></div>
                    {#if r.summary}<p class="g-summary">{r.summary}</p>{/if}
                    {#each r.sections ?? [] as sec, si (si)}
                      <section>
                        <h4 class="section-label">{sec.title}</h4>
                        <ul class="g-items">
                          {#each sec.items as item, ii (ii)}<li>{itemText(item)}</li>{/each}
                        </ul>
                      </section>
                    {/each}
                  </div>
                </CollapsiblePanel>
              </Collapsible>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <section class="card">
      <header class="card-head">
        <div>
          <h3><span class="card-title-icon"><Icon name="mail" size={14} /></span>Forwarding setup · guides/forwarding.json</h3>
          <div class="sub">{q.data.forwarding.title ?? "Untitled"}{q.data.forwarding.subtitle ? ` · ${q.data.forwarding.subtitle}` : ""}</div>
        </div>
        <span class="count">{steps.filter((b) => b.type === "step").length} steps</span>
      </header>
      <ol class="g-steps">
        {#each steps as b, i (i)}
          {#if b.type === "step"}
            <li class="g-step">
              <span class="g-num num">{b.step ?? "·"}</span>
              <div class="grow g-step-main">
                <strong>{b.title ?? "Untitled step"}</strong>
                {#if b.body}<p>{b.body}</p>{/if}
                {#if b.callout}<div class="banner warn g-callout"><Icon name="alert-circle" size={13} /><span>{b.callout.text}</span></div>{/if}
                {#if b.image}<span class="mono faint small"><Icon name="image" size={11} /> {b.image}{b.caption ? ` · ${b.caption}` : ""}</span>{/if}
              </div>
            </li>
          {:else if b.text}
            <li class="g-note"><div class="banner info"><Icon name="info" size={13} /><span>{b.text}</span></div></li>
          {/if}
        {/each}
      </ol>
    </section>
  </div>
{/if}

<style>
  .g-list,
  .g-steps {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .g-rel {
    border-bottom: 1px solid var(--hairline);
  }
  .g-rel:last-child {
    border-bottom: none;
  }
  .g-rel.latest {
    background: linear-gradient(90deg, var(--ok-soft), transparent 50%);
  }
  :global(.g-toggle) {
    width: 100%;
    height: 42px;
    justify-content: flex-start;
    gap: 8px;
    padding: 0 16px;
    background: transparent;
    border: none;
    border-radius: 0;
    box-shadow: none;
  }
  :global(.g-toggle:hover:not(:disabled)) {
    background: var(--surface-hover);
  }
  :global(.g-chev) {
    color: var(--text-3);
    transition: rotate 0.18s var(--ease-out);
  }
  :global(.g-toggle[data-open] .g-chev) {
    rotate: 90deg;
  }
  .g-ver {
    font-variant-numeric: tabular-nums;
  }
  :global(.g-panel) {
    height: var(--collapsible-panel-height);
    overflow: hidden;
    transition: height 0.2s var(--ease-out);
  }
  :global(.g-panel:is([data-starting-style], [data-ending-style])) {
    height: 0;
  }
  .g-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 2px 16px 16px 37px;
  }
  .g-summary {
    font-size: 13px;
    color: var(--text-2);
  }
  .g-body h4 {
    margin-bottom: 6px;
  }
  .g-items {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12.5px;
    color: var(--text-2);
  }
  .g-steps {
    padding: 6px 0;
  }
  .g-step {
    display: flex;
    gap: 12px;
    padding: 10px 16px;
  }
  .g-num {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 1px solid var(--accent-line);
    background: var(--accent-soft);
    color: var(--accent-fg);
    font-size: 11.5px;
    font-weight: 600;
    flex-shrink: 0;
  }
  .g-step-main {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .g-step-main strong {
    font-weight: 500;
  }
  .g-step-main p {
    font-size: 12.5px;
    color: var(--text-2);
    line-height: 1.5;
  }
  .g-step-main .mono {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .g-callout {
    margin-top: 2px;
  }
  .g-note {
    padding: 6px 16px;
  }
</style>
