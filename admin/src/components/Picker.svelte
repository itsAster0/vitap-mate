<script lang="ts" module>
  export type PickerOption = { value: string; label: string };
  export type PickerGroup = { type: "group"; label: string; items: PickerOption[] };
</script>

<script lang="ts">
  import {
    Select,
    SelectContent,
    SelectGroup,
    SelectGroupLabel,
    SelectItem,
    SelectItemIndicator,
    SelectTrigger,
    SelectValue,
  } from "@ui-sdk/svelte/select";
  import Icon from "./Icon.svelte";

  interface Props {
    value: string;
    items: Array<PickerOption | PickerGroup>;
    placeholder?: string;
    disabled?: boolean;
    mono?: boolean;
    onchange?: (value: string) => void;
  }

  let { value = $bindable(), items, placeholder, disabled = false, mono = false, onchange }: Props = $props();

  // Callers use "" for "none"; keep it out of the select, which treats an empty value as no selection.
  const NONE = "\u0000none";
  const wrap = (v: string) => (v === "" ? NONE : v);
  const option = (o: PickerOption) => ({ value: wrap(o.value), label: o.label });
  const data = $derived(items.map((it) => ("type" in it ? { ...it, items: it.items.map(option) } : option(it))));
</script>

{#snippet itemRow(o: PickerOption)}
  <SelectItem class="ui-select-item{mono ? ' mono' : ''}" value={o.value} label={o.label}>
    <span class="truncate grow">{o.label}</span>
    <SelectItemIndicator class="ui-select-check"><Icon name="check" size={13} /></SelectItemIndicator>
  </SelectItem>
{/snippet}

<Select
  items={data}
  {placeholder}
  {disabled}
  bind:value={
    () => wrap(value),
    (next) => {
      if (next === null) return;
      value = next === NONE ? "" : next;
      onchange?.(value);
    }
  }
>
  <SelectTrigger type="button" class="ui-select-trigger{mono ? ' mono' : ''}">
    <SelectValue class="truncate grow" />
    <Icon name="chevron-down" size={13} />
  </SelectTrigger>
  <SelectContent class="ui-select-content" sideOffset={4}>
    {#each data as it ("type" in it ? `group:${it.label}` : it.value)}
      {#if "type" in it}
        <SelectGroup>
          <SelectGroupLabel class="ui-select-group-label">{it.label}</SelectGroupLabel>
          {#each it.items as o (o.value)}
            {@render itemRow(o)}
          {/each}
        </SelectGroup>
      {:else}
        {@render itemRow(it)}
      {/if}
    {/each}
  </SelectContent>
</Select>
