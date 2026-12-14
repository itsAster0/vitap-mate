<script lang="ts">
  import { Toggle, ToggleGroup } from "@ui-sdk/svelte/toggle";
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
  const NONE = "none";
</script>

<div class="dp">
  <ToggleGroup
    class="chips"
    aria-label={label}
    deselectable={false}
    bind:value={() => [value === "" ? NONE : value], (next) => next[0] !== undefined && (value = next[0] === NONE ? "" : next[0])}
  >
    <Toggle type="button" class="chip" value={NONE}>{noneLabel}</Toggle>
    {#each presets as p (p)}
      <Toggle type="button" class="chip mono" value={p}>{p}</Toggle>
    {/each}
  </ToggleGroup>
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
