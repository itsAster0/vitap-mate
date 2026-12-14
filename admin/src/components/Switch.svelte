<script lang="ts">
  import { Switch, SwitchThumb } from "@ui-sdk/svelte/switch";

  interface Props {
    checked: boolean;
    label: string;
    disabled?: boolean;
    busy?: boolean;
    tone?: "accent" | "ok" | "warn" | "danger";
    size?: "sm" | "md";
    onchange: (next: boolean) => void;
  }

  let { checked, label, disabled = false, busy = false, tone = "accent", size = "md", onchange }: Props = $props();
</script>

<!-- The parent owns `checked` (often after a server round trip), so the switch never flips on its own. -->
<Switch
  class="vm-switch {size} tone-{tone}"
  data-busy={busy || undefined}
  aria-label={label}
  aria-busy={busy}
  {checked}
  disabled={disabled || busy}
  onCheckedChange={(next, details) => {
    details.cancel();
    onchange(next);
  }}
>
  <SwitchThumb class="vm-switch-thumb" />
</Switch>

<style>
  :global(.vm-switch) {
    --w: 34px;
    --h: 20px;
    --pad: 2px;
    position: relative;
    flex-shrink: 0;
    width: var(--w);
    height: var(--h);
    padding: 0;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    background: var(--surface-3);
    box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.4);
    transition:
      background 0.2s var(--ease-out),
      border-color 0.2s;
  }
  :global(.vm-switch.sm) {
    --w: 28px;
    --h: 16px;
  }
  :global(.vm-switch:hover:not(:disabled)) {
    background: #262a33;
    border-color: rgba(255, 255, 255, 0.22);
  }
  :global(.vm-switch:active:not(:disabled)) {
    transform: none;
  }
  :global(.vm-switch-thumb) {
    position: absolute;
    top: var(--pad);
    left: var(--pad);
    width: calc(var(--h) - var(--pad) * 2 - 2px);
    height: calc(var(--h) - var(--pad) * 2 - 2px);
    border-radius: 50%;
    background: #d6d8df;
    box-shadow:
      0 1px 2px rgba(0, 0, 0, 0.45),
      0 0 0 0.5px rgba(0, 0, 0, 0.2);
    transition:
      transform 0.22s var(--ease-out),
      background 0.2s,
      width 0.15s;
  }
  :global(.vm-switch:active:not(:disabled) .vm-switch-thumb) {
    width: calc(var(--h) - var(--pad) * 2 + 2px);
  }
  :global(.vm-switch-thumb[data-checked]) {
    transform: translateX(calc(var(--w) - var(--h)));
    background: #fff;
  }
  :global(.vm-switch:active:not(:disabled) .vm-switch-thumb[data-checked]) {
    transform: translateX(calc(var(--w) - var(--h) - 4px));
  }
  :global(.vm-switch.tone-accent[data-checked]) {
    background: var(--accent);
    border-color: rgba(160, 152, 255, 0.6);
  }
  :global(.vm-switch.tone-ok[data-checked]) {
    background: #2fb877;
    border-color: rgba(61, 214, 140, 0.6);
  }
  :global(.vm-switch.tone-warn[data-checked]) {
    background: #d9902a;
    border-color: rgba(241, 169, 59, 0.6);
  }
  :global(.vm-switch.tone-danger[data-checked]) {
    background: #db4a50;
    border-color: rgba(240, 86, 92, 0.6);
  }
  :global(.vm-switch[data-busy]) {
    opacity: 0.7;
    cursor: progress;
  }
  :global(.vm-switch[data-disabled]:not([data-busy])) {
    opacity: 0.4;
  }
</style>
