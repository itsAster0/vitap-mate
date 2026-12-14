<script lang="ts">
  import { Toast, ToastClose, ToastProgress, ToastRegion, ToastTitle } from "@ui-sdk/svelte/toast";
  import { toaster } from "../lib/convex.svelte";
  import Icon from "./Icon.svelte";
</script>

<ToastRegion {toaster} side="bottom" align="end" expanded aria-label="Notifications" class="toast-region">
  {#snippet children(item)}
    <Toast class="toast">
      <span class="t-icon">
        <Icon name={item.type === "success" ? "check-circle" : "alert-circle"} size={16} />
      </span>
      <ToastTitle class="t-text" />
      <ToastClose type="button" class="ghost icon sm t-close" aria-label="Dismiss">
        <Icon name="x" size={13} />
      </ToastClose>
      <ToastProgress class="t-timer" />
    </Toast>
  {/snippet}
</ToastRegion>

<style>
  :global(.toast-region) {
    position: fixed;
    z-index: 1000;
    inset: auto 20px 20px auto;
    width: min(380px, calc(100vw - 40px));
    margin: 0;
    padding: 0;
    overflow: visible;
    border: 0;
    background: transparent;
  }
  :global(.toast-region [data-slot="toast-list"]) {
    display: flex;
    flex-direction: column-reverse;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  :global(.toast) {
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
    color: var(--text);
    font-size: 13px;
    line-height: 1.45;
    overflow: hidden;
    transition:
      opacity 0.2s var(--ease-out),
      translate 0.24s var(--ease-out);
  }
  :global(.toast:is([data-starting-style], [data-ending-style])) {
    opacity: 0;
    translate: 24px 0;
  }
  .t-icon {
    display: inline-flex;
    margin-top: 1px;
  }
  :global(.toast[data-type="success"]) .t-icon {
    color: var(--ok);
  }
  :global(.toast[data-type="error"]) .t-icon {
    color: var(--danger);
  }
  :global(.t-text) {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: inherit;
    font-weight: 400;
    word-break: break-word;
    padding-top: 0.5px;
  }
  :global(.t-close) {
    margin: -3px 0;
    color: var(--text-3);
  }
  :global(.t-timer) {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 2px;
    width: 100%;
    transform-origin: left;
    opacity: 0.55;
    animation: drain var(--toast-duration) linear forwards;
  }
  :global(.t-timer[data-paused]) {
    animation-play-state: paused;
  }
  :global(.toast[data-type="success"] .t-timer) {
    background: var(--ok);
  }
  :global(.toast[data-type="error"] .t-timer) {
    background: var(--danger);
  }
  @keyframes -global-drain {
    from {
      transform: scaleX(1);
    }
    to {
      transform: scaleX(0);
    }
  }
  @media (max-width: 560px) {
    :global(.toast-region) {
      inset: auto 12px 12px 12px;
      width: auto;
    }
  }
</style>
