<script lang="ts">
  import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/svelte/dialog";
  import type { Snippet } from "svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  interface Props {
    open: boolean;
    variant?: "drawer" | "modal";
    title: string;
    subtitle?: string;
    icon?: IconName;
    tone?: "accent" | "danger" | "warn" | "ok";
    width?: number;
    onclose: () => void;
    /** When set, body and footer are wrapped in a <form> so Enter / ⌘↵ submit. */
    onsubmit?: () => void;
    children: Snippet;
    footer?: Snippet;
  }

  let { open, variant = "drawer", title, subtitle, icon, tone = "accent", width, onclose, onsubmit, children, footer }: Props = $props();

  let frame = $state<HTMLElement | null>(null);

  function initialFocus(): HTMLElement | null | undefined {
    return (
      frame?.querySelector<HTMLElement>("[data-autofocus]") ??
      frame?.querySelector<HTMLElement>("input:not([type=hidden]):not([readonly]), textarea, select") ??
      frame?.querySelector<HTMLElement>("button.primary, button.danger-solid") ??
      frame
    );
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && onsubmit && frame instanceof HTMLFormElement) {
      e.preventDefault();
      frame.requestSubmit();
    }
  }

  function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    onsubmit?.();
  }
</script>

<Dialog
  {open}
  onOpenChange={(next) => {
    if (!next) onclose();
  }}
>
  <DialogBackdrop class="ui-backdrop" />
  <DialogContent
    class="ov-panel {variant}"
    style={width ? `width: min(${width}px, 100vw)` : undefined}
    {initialFocus}
    onkeydown={onKeydown}
  >
    <svelte:element this={onsubmit ? "form" : "div"} class="ov-frame" tabindex="-1" bind:this={frame} onsubmit={onsubmit ? handleSubmit : undefined}>
      <header class="ov-head">
        {#if icon}
          <span class="ov-icon tone-{tone}"><Icon name={icon} size={16} /></span>
        {/if}
        <div class="grow">
          <DialogTitle class="ov-title">{title}</DialogTitle>
          {#if subtitle}<DialogDescription class="ov-sub">{subtitle}</DialogDescription>{/if}
        </div>
        <DialogClose type="button" class="ghost icon sm" aria-label="Close">
          <Icon name="x" size={15} />
        </DialogClose>
      </header>
      <div class="ov-body">
        {@render children()}
      </div>
      {#if footer}
        <footer class="ov-foot">
          {@render footer()}
        </footer>
      {/if}
    </svelte:element>
  </DialogContent>
</Dialog>

<style>
  :global(.ov-panel) {
    display: flex;
    flex-direction: column;
    padding: 0;
    color: var(--text);
    background: var(--overlay);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-lg);
    outline: none;
    overflow: hidden;
  }
  :global(.ov-panel.drawer) {
    inset: 0 0 0 auto;
    margin: 0;
    width: 520px;
    max-width: 100vw;
    height: 100dvh;
    max-height: none;
    border-width: 0 0 0 1px;
    transition:
      opacity 0.2s var(--ease-out),
      translate 0.26s var(--ease-out);
  }
  :global(.ov-panel.drawer:is([data-starting-style], [data-ending-style])) {
    opacity: 0;
    translate: 40px 0;
  }
  :global(.ov-panel.modal) {
    margin: auto;
    width: 440px;
    max-width: calc(100vw - 40px);
    max-height: calc(100dvh - 40px);
    border-radius: var(--radius-lg);
    transition:
      opacity 0.18s var(--ease-out),
      scale 0.18s var(--ease-out);
  }
  :global(.ov-panel.modal:is([data-starting-style], [data-ending-style])) {
    opacity: 0;
    scale: 0.96;
  }
  .ov-frame {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
    outline: none;
  }
  .ov-head {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 16px 16px 14px 20px;
    border-bottom: 1px solid var(--hairline);
  }
  :global(.ov-panel.modal) .ov-head {
    border-bottom: none;
    padding-bottom: 4px;
  }
  :global(.ov-title) {
    font-size: 15px;
    line-height: 1.35;
    padding-top: 3px;
  }
  :global(.ov-sub) {
    margin-top: 3px;
    font-size: 12.5px;
    color: var(--text-2);
    line-height: 1.5;
  }
  .ov-icon {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    flex-shrink: 0;
    border: 1px solid;
  }
  .ov-icon.tone-accent {
    background: var(--accent-soft);
    border-color: var(--accent-line);
    color: var(--accent-fg);
  }
  .ov-icon.tone-danger {
    background: var(--danger-soft);
    border-color: var(--danger-line);
    color: var(--danger-fg);
  }
  .ov-icon.tone-warn {
    background: var(--warn-soft);
    border-color: var(--warn-line);
    color: var(--warn-fg);
  }
  .ov-icon.tone-ok {
    background: var(--ok-soft);
    border-color: var(--ok-line);
    color: var(--ok-fg);
  }
  .ov-body {
    flex: 1;
    overflow-y: auto;
    padding: 18px 20px 20px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  :global(.ov-panel.modal) .ov-body {
    padding: 12px 20px 18px;
    gap: 14px;
  }
  .ov-foot {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 16px;
    border-top: 1px solid var(--hairline);
    background: var(--surface);
  }
</style>
