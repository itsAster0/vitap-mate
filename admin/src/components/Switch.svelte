<script lang="ts">
  let {
    checked,
    label,
    disabled = false,
    busy = false,
    tone = "accent",
    size = "md",
    onchange,
  }: {
    checked: boolean;
    label: string;
    disabled?: boolean;
    busy?: boolean;
    tone?: "accent" | "ok" | "warn" | "danger";
    size?: "sm" | "md";
    onchange: (next: boolean) => void;
  } = $props();
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  aria-busy={busy}
  class="switch {size} tone-{tone}"
  class:on={checked}
  class:busy
  disabled={disabled || busy}
  onclick={() => onchange(!checked)}
>
  <span class="thumb"></span>
</button>

<style>
  .switch {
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
  .switch.sm {
    --w: 28px;
    --h: 16px;
  }
  .switch:hover:not(:disabled) {
    background: #262a33;
    border-color: rgba(255, 255, 255, 0.22);
  }
  .switch:active:not(:disabled) {
    transform: none;
  }
  .thumb {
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
  .switch:active:not(:disabled) .thumb {
    width: calc(var(--h) - var(--pad) * 2 + 2px);
  }
  .switch.on .thumb {
    transform: translateX(calc(var(--w) - var(--h)));
    background: #fff;
  }
  .switch.on:active:not(:disabled) .thumb {
    transform: translateX(calc(var(--w) - var(--h) - 4px));
  }
  .switch.on.tone-accent {
    background: var(--accent);
    border-color: rgba(160, 152, 255, 0.6);
  }
  .switch.on.tone-ok {
    background: #2fb877;
    border-color: rgba(61, 214, 140, 0.6);
  }
  .switch.on.tone-warn {
    background: #d9902a;
    border-color: rgba(241, 169, 59, 0.6);
  }
  .switch.on.tone-danger {
    background: #db4a50;
    border-color: rgba(240, 86, 92, 0.6);
  }
  .switch.busy {
    opacity: 0.7;
    cursor: progress;
  }
  .switch:disabled:not(.busy) {
    opacity: 0.4;
  }
</style>
