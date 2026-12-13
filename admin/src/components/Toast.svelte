<script lang="ts">
  import { flip } from "svelte/animate";
  import { cubicOut } from "svelte/easing";
  import { fly } from "svelte/transition";
  import { toasts } from "../lib/convex.svelte";
  import Icon from "./Icon.svelte";

  function dismiss(id: number) {
    toasts.items = toasts.items.filter((t) => t.id !== id);
  }
</script>

<div class="toast-stack" aria-live="polite" aria-relevant="additions">
  {#each toasts.items as item (item.id)}
    <div
      class="toast {item.kind}"
      role={item.kind === "error" ? "alert" : "status"}
      animate:flip={{ duration: 220, easing: cubicOut }}
      in:fly={{ x: 24, duration: 240, easing: cubicOut }}
      out:fly={{ x: 24, duration: 180, easing: cubicOut }}
    >
      <span class="t-icon">
        <Icon name={item.kind === "ok" ? "check-circle" : "alert-circle"} size={16} />
      </span>
      <span class="t-text">{item.text}</span>
      <button type="button" class="ghost icon sm t-close" aria-label="Dismiss" onclick={() => dismiss(item.id)}>
        <Icon name="x" size={13} />
      </button>
      <span class="t-timer"></span>
    </div>
  {/each}
</div>

<style>
  .toast-stack {
    position: fixed;
    right: 20px;
    bottom: 20px;
    z-index: 1000;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    width: min(380px, calc(100vw - 40px));
    pointer-events: none;
  }
  .toast {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    width: 100%;
    padding: 11px 8px 11px 12px;
    border-radius: var(--radius);
    background: rgba(24, 26, 32, 0.92);
    backdrop-filter: blur(12px) saturate(1.4);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-lg);
    font-size: 13px;
    line-height: 1.45;
    overflow: hidden;
    pointer-events: auto;
  }
  .t-icon {
    display: inline-flex;
    margin-top: 1px;
  }
  .toast.ok .t-icon {
    color: var(--ok);
  }
  .toast.error .t-icon {
    color: var(--danger);
  }
  .t-text {
    flex: 1;
    min-width: 0;
    word-break: break-word;
    padding-top: 0.5px;
  }
  .t-close {
    margin: -3px 0 -3px 0;
    color: var(--text-3);
  }
  .t-timer {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 2px;
    width: 100%;
    transform-origin: left;
    opacity: 0.55;
    animation: drain 4.5s linear forwards;
  }
  .toast.ok .t-timer {
    background: var(--ok);
  }
  .toast.error .t-timer {
    background: var(--danger);
  }
  @keyframes drain {
    from {
      transform: scaleX(1);
    }
    to {
      transform: scaleX(0);
    }
  }
  @media (max-width: 560px) {
    .toast-stack {
      right: 12px;
      left: 12px;
      bottom: 12px;
      width: auto;
    }
  }
</style>
