<script lang="ts">
  import { parseDurationToUnix } from "../lib/format";

  let {
    value = $bindable(""),
    presets = ["30m", "1h", "6h", "24h", "7d"],
    noneLabel = "Never",
    label,
    id,
  }: {
    value?: string;
    presets?: string[];
    noneLabel?: string;
    label: string;
    id: string;
  } = $props();

  const isPreset = $derived(value === "" || presets.includes(value));
  const invalid = $derived(value.trim() !== "" && parseDurationToUnix(value) === null);
</script>

<div class="dp" role="group" aria-label={label}>
  <div class="chips">
    <button type="button" class="chip" aria-pressed={value === ""} onclick={() => (value = "")}>{noneLabel}</button>
    {#each presets as p (p)}
      <button type="button" class="chip mono" aria-pressed={value === p} onclick={() => (value = p)}>{p}</button>
    {/each}
  </div>
  <input
    {id}
    type="text"
    class="mono custom"
    class:active={!isPreset}
    class:invalid
    placeholder="Custom, e.g. 90m · 12h · 3d"
    aria-label="{label} (custom)"
    aria-invalid={invalid}
    bind:value
  />
</div>

<style>
  .dp {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .custom {
    max-width: 220px;
    height: 30px;
  }
  .custom.active {
    border-color: var(--accent-line);
  }
  .custom.invalid {
    border-color: var(--danger-line);
  }
</style>
