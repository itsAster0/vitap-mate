<script lang="ts">
  import { toasts } from "../lib/convex.svelte";
  import Icon from "./Icon.svelte";

  /** `display` shows a shorter text (like an 8-character hash) while the full `value` is copied. */
  let { value, label, title, display }: { value: string; label?: string; title?: string; display?: string } = $props();
  let copied = $state(false);
  let timer: number | undefined;

  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      copied = true;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => (copied = false), 1400);
    } catch {
      toasts.err("Clipboard is unavailable in this browser.");
    }
  }
</script>

<button type="button" class="copy-chip" class:copied title={title ?? `Copy ${value}`} onclick={copy}>
  {#if label}<span class="cc-label">{label}</span>{/if}
  <span class="mono cc-value">{display ?? value}</span>
  <Icon name={copied ? "check" : "copy"} size={12} />
</button>

<style>
  .copy-chip {
    height: 24px;
    padding: 0 8px;
    gap: 6px;
    border-radius: 6px;
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    box-shadow: none;
    color: var(--text-3);
    font-size: 11.5px;
  }
  .copy-chip:hover:not(:disabled) {
    background: var(--surface-2);
    color: var(--text-2);
  }
  .cc-label {
    color: var(--text-3);
  }
  .cc-value {
    color: var(--text);
    font-size: 11.5px;
  }
  .copy-chip.copied {
    border-color: var(--ok-line);
    color: var(--ok);
  }
</style>
