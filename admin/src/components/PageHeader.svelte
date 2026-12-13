<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  let {
    icon,
    title,
    subtitle,
    children,
  }: { icon: IconName; title: string; subtitle: string; children?: Snippet } = $props();
</script>

<header class="page-head">
  <div class="ph-title">
    <span class="ph-icon"><Icon name={icon} size={17} /></span>
    <div class="grow">
      <h1>{title}</h1>
      <p>{subtitle}</p>
    </div>
  </div>
  {#if children}
    <div class="ph-actions">{@render children()}</div>
  {/if}
</header>

<style>
  .page-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
    padding-bottom: 18px;
    margin-bottom: 20px;
    border-bottom: 1px solid var(--hairline);
  }
  .ph-title {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .ph-icon {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 9px;
    background: linear-gradient(180deg, var(--surface-3), var(--surface-2));
    border: 1px solid var(--border);
    color: var(--text-2);
    box-shadow: var(--shadow-sm);
    flex-shrink: 0;
  }
  h1 {
    font-size: 18px;
    letter-spacing: -0.02em;
    line-height: 1.25;
  }
  p {
    font-size: 12.5px;
    color: var(--text-3);
    margin-top: 1px;
  }
  .ph-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
</style>
