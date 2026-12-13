<script lang="ts" module>
  // Stack of open overlays so Escape only closes the topmost one.
  let stack: number[] = [];
  let nextId = 1;
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import { fade, fly, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon, { type IconName } from "./Icon.svelte";

  let {
    open,
    variant = "drawer",
    title,
    subtitle,
    icon,
    tone = "accent",
    width,
    onclose,
    onsubmit,
    children,
    footer,
  }: {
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
  } = $props();

  const id = nextId++;
  const titleId = `ov-title-${id}`;
  let panel = $state<HTMLElement | null>(null);

  $effect(() => {
    if (!open) return;
    stack = [...stack, id];
    const previouslyFocused = document.activeElement as HTMLElement | null;
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    queueMicrotask(() => {
      const target =
        panel?.querySelector<HTMLElement>("[data-autofocus]") ??
        panel?.querySelector<HTMLElement>("input:not([type=hidden]):not([readonly]), textarea, select") ??
        panel?.querySelector<HTMLElement>("button.primary, button.danger-solid") ??
        panel;
      target?.focus();
    });
    return () => {
      stack = stack.filter((x) => x !== id);
      document.body.style.overflow = prevOverflow;
      previouslyFocused?.focus?.();
    };
  });

  function onKeydown(e: KeyboardEvent) {
    if (!open || stack[stack.length - 1] !== id) return;
    if (e.key === "Escape") {
      e.preventDefault();
      onclose();
    } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && onsubmit) {
      e.preventDefault();
      onsubmit();
    } else if (e.key === "Tab" && panel) {
      const focusables = Array.from(
        panel.querySelectorAll<HTMLElement>(
          'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])',
        ),
      );
      if (focusables.length === 0) return;
      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  }

  function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    onsubmit?.();
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#snippet inner()}
  <header class="ov-head">
    {#if icon}
      <span class="ov-icon tone-{tone}"><Icon name={icon} size={16} /></span>
    {/if}
    <div class="grow">
      <h2 id={titleId}>{title}</h2>
      {#if subtitle}<p class="ov-sub">{subtitle}</p>{/if}
    </div>
    <button type="button" class="ghost icon sm" aria-label="Close" onclick={onclose}>
      <Icon name="x" size={15} />
    </button>
  </header>
  <div class="ov-body">
    {@render children()}
  </div>
  {#if footer}
    <footer class="ov-foot">
      {@render footer()}
    </footer>
  {/if}
{/snippet}

{#if open}
  <div class="ov-root {variant}">
    <button
      type="button"
      class="scrim"
      aria-label="Close"
      tabindex="-1"
      onclick={onclose}
      transition:fade={{ duration: 160 }}
    ></button>
    {#if variant === "drawer"}
      <div
        bind:this={panel}
        class="ov-panel drawer"
        style:width={width ? `${width}px` : undefined}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabindex="-1"
        transition:fly={{ x: 40, duration: 260, easing: cubicOut, opacity: 0 }}
      >
        {#if onsubmit}
          <form class="ov-form" onsubmit={handleSubmit}>{@render inner()}</form>
        {:else}
          {@render inner()}
        {/if}
      </div>
    {:else}
      <div
        bind:this={panel}
        class="ov-panel modal"
        style:width={width ? `${width}px` : undefined}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabindex="-1"
        transition:scale={{ start: 0.96, duration: 180, easing: cubicOut, opacity: 0 }}
      >
        {#if onsubmit}
          <form class="ov-form" onsubmit={handleSubmit}>{@render inner()}</form>
        {:else}
          {@render inner()}
        {/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .ov-root {
    position: fixed;
    inset: 0;
    z-index: 900;
    display: flex;
  }
  .ov-root.modal {
    align-items: center;
    justify-content: center;
    padding: 20px;
  }
  .ov-root.drawer {
    justify-content: flex-end;
  }
  .scrim {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    padding: 0;
    border: none;
    border-radius: 0;
    box-shadow: none;
    background: rgba(4, 5, 8, 0.62);
    backdrop-filter: blur(3px);
    cursor: default;
  }
  .scrim:hover:not(:disabled) {
    background: rgba(4, 5, 8, 0.62);
  }
  .scrim:active:not(:disabled) {
    transform: none;
  }
  .ov-panel {
    position: relative;
    display: flex;
    flex-direction: column;
    background: var(--overlay);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-lg);
    outline: none;
  }
  .ov-panel.drawer {
    width: 520px;
    max-width: 100vw;
    height: 100%;
    border-width: 0 0 0 1px;
  }
  .ov-panel.modal {
    width: 440px;
    max-width: 100%;
    max-height: calc(100vh - 40px);
    border-radius: var(--radius-lg);
    overflow: hidden;
  }
  .ov-form {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
  }
  .ov-head {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 16px 16px 14px 20px;
    border-bottom: 1px solid var(--hairline);
  }
  .modal .ov-head {
    border-bottom: none;
    padding-bottom: 4px;
  }
  .ov-head h2 {
    font-size: 15px;
    line-height: 1.35;
    padding-top: 3px;
  }
  .ov-sub {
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
  .modal .ov-body {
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
