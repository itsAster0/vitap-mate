<script lang="ts">
  import {
    AlertDialog,
    AlertDialogBackdrop,
    AlertDialogClose,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogTitle,
  } from "@ui-sdk/svelte/alert-dialog";
  import type { DialogContentState } from "@ui-sdk/svelte/dialog";
  import { Field, FieldLabel } from "@ui-sdk/svelte/field";
  import { Input } from "@ui-sdk/svelte/input";
  import { Textarea } from "@ui-sdk/svelte/textarea";
  import { confirmAction, type ConfirmRequest } from "../lib/confirm.svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  const ICONS: Record<NonNullable<ConfirmRequest["tone"]>, IconName> = {
    accent: "info",
    ok: "check-circle",
    warn: "alert-circle",
    danger: "alert",
  };

  function submitPrompt(e: SubmitEvent, blocked: boolean) {
    e.preventDefault();
    if (!blocked) confirmAction.controller.close({ returnValue: "confirm" });
  }

  function onTextareaKeydown(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      (e.currentTarget as HTMLTextAreaElement).form?.requestSubmit();
    }
  }
</script>

<AlertDialog controller={confirmAction.controller}>
  <AlertDialogBackdrop class="ui-backdrop" />
  <AlertDialogContent class="ui-dialog confirm" initialFocus="[data-prompt-input], [data-slot='alert-dialog-close']">
    {#snippet children(state: DialogContentState<ConfirmRequest>)}
      {const req = $derived(state.payload)}
      {const tone = $derived(req?.tone ?? "accent")}
      {const input = $derived(req?.input)}
      {const blocked = $derived(!!input && !input.optional && !input.answer.value.trim())}
      <div class="cf-head">
        <span class="cf-icon {tone}"><Icon name={input ? "pencil" : ICONS[tone]} size={16} /></span>
        <div class="grow">
          <AlertDialogTitle class="ui-dialog-title">{req?.title ?? ""}</AlertDialogTitle>
          {#if req?.body}
            <AlertDialogDescription class="ui-dialog-desc">{req.body}</AlertDialogDescription>
          {/if}
        </div>
      </div>
      {#if req?.details && req.details.length > 0}
        <ul class="cf-details">
          {#each req.details as d}
            <li>{d}</li>
          {/each}
        </ul>
      {/if}
      {#if req?.warning}
        <div class="banner warn"><Icon name="alert" size={14} /><span>{req.warning}</span></div>
      {/if}
      <form class="cf-form" onsubmit={(e) => submitPrompt(e, blocked)}>
        {#if input}
          <Field class="field">
            <FieldLabel class="label">
              <span>{input.label}</span>
              {#if input.optional}<span class="opt">Optional</span>{/if}
            </FieldLabel>
            {#if input.multiline}
              <Textarea
                rows={3}
                placeholder={input.placeholder}
                maxlength={input.maxlength}
                data-prompt-input
                onkeydown={onTextareaKeydown}
                bind:value={input.answer.value}
              />
            {:else}
              <Input placeholder={input.placeholder} maxlength={input.maxlength} data-prompt-input bind:value={input.answer.value} />
            {/if}
          </Field>
        {/if}
        <div class="ui-dialog-foot">
          {#if input}<span class="hint grow"><kbd>esc</kbd> to cancel</span>{/if}
          <AlertDialogClose type="button">{req?.cancelLabel ?? "Cancel"}</AlertDialogClose>
          {#if input}
            <button type="submit" class={tone === "danger" ? "danger-solid" : "primary"} disabled={blocked}>
              {req?.confirmLabel ?? "Confirm"}
            </button>
          {:else}
            <AlertDialogClose type="button" value="confirm" class={tone === "danger" ? "danger-solid" : "primary"}>
              {req?.confirmLabel ?? "Confirm"}
            </AlertDialogClose>
          {/if}
        </div>
      </form>
    {/snippet}
  </AlertDialogContent>
</AlertDialog>

<style>
  :global(.ui-dialog.confirm) {
    width: min(440px, calc(100vw - 32px));
  }
  .cf-head {
    display: flex;
    align-items: flex-start;
    gap: 12px;
  }
  .cf-icon {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 8px;
    flex-shrink: 0;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-2);
  }
  .cf-icon.accent {
    background: var(--accent-soft);
    border-color: var(--accent-line);
    color: var(--accent-fg);
  }
  .cf-icon.ok {
    background: var(--ok-soft);
    border-color: var(--ok-line);
    color: var(--ok-fg);
  }
  .cf-icon.warn {
    background: var(--warn-soft);
    border-color: var(--warn-line);
    color: var(--warn-fg);
  }
  .cf-icon.danger {
    background: var(--danger-soft);
    border-color: var(--danger-line);
    color: var(--danger-fg);
  }
  .cf-details {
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
  .cf-details li::marker {
    color: var(--text-3);
  }
  .cf-form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
</style>
