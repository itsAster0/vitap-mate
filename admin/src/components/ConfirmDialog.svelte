<script lang="ts">
  import { dialog } from "../lib/dialog.svelte";
  import Overlay from "./Overlay.svelte";
  import type { IconName } from "./Icon.svelte";

  let value = $state("");
  let shownId = $state(0);
  // Keeps the last dialog's content on screen while the outro transition runs.
  let last = $state<typeof dialog.current>(null);

  $effect(() => {
    const next = dialog.current;
    if (next && next.id !== shownId) {
      shownId = next.id;
      value = next.input?.value ?? "";
      last = next;
    }
  });

  const cur = $derived(dialog.current ?? last);
  const tone = $derived(cur?.tone ?? "accent");
  const icon = $derived<IconName>(
    tone === "danger" ? "alert" : tone === "warn" ? "alert-circle" : cur?.input ? "pencil" : "info",
  );
  const blocked = $derived(!!cur?.input && !cur.input.optional && !value.trim());

  function submit() {
    if (!dialog.current || !cur || blocked) return;
    dialog.settle(cur.input ? value : "ok");
  }
</script>

<Overlay
  open={!!dialog.current}
  variant="modal"
  title={cur?.title ?? ""}
  subtitle={cur?.body}
  {icon}
  {tone}
  width={cur?.input?.multiline ? 480 : 420}
  onclose={() => dialog.settle(null)}
  onsubmit={submit}
>
  {#if cur?.details && cur.details.length > 0}
    <ul class="details">
      {#each cur.details as d, i (i)}
        <li>{d}</li>
      {/each}
    </ul>
  {/if}
  {#if cur?.input}
    <div class="field">
      <label for="dlg-input">
        <span>{cur.input.label}</span>
        {#if cur.input.optional}<span class="opt">Optional</span>{/if}
      </label>
      {#if cur.input.multiline}
        <textarea
          id="dlg-input"
          rows="3"
          placeholder={cur.input.placeholder}
          maxlength={cur.input.maxlength}
          bind:value
          data-autofocus
        ></textarea>
      {:else}
        <input
          id="dlg-input"
          type="text"
          placeholder={cur.input.placeholder}
          maxlength={cur.input.maxlength}
          bind:value
          data-autofocus
        />
      {/if}
    </div>
  {/if}

  {#snippet footer()}
    <span class="hint grow"><kbd>esc</kbd> to cancel</span>
    <button type="button" onclick={() => dialog.settle(null)}>{cur?.cancelLabel ?? "Cancel"}</button>
    <button type="submit" class={tone === "danger" ? "danger-solid" : "primary"} disabled={blocked}>
      {cur?.confirmLabel ?? "Confirm"}
    </button>
  {/snippet}
</Overlay>

<style>
  .details {
    margin: 0;
    padding: 10px 12px 10px 28px;
    border-radius: var(--radius-sm);
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    max-height: 200px;
    overflow-y: auto;
    font-size: 12.5px;
    color: var(--text-2);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .details li::marker {
    color: var(--text-3);
  }
</style>
