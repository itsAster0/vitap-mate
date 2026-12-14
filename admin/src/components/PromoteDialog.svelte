<script lang="ts" module>
  export interface PromoteTarget {
    versionCode: number;
    releaseName: string | null;
    mode: "promote" | "widen";
    /** Current production rollout, for widen. */
    currentFraction: number | null;
  }

  const PRESETS = ["5", "10", "20", "50", "100"] as const;
</script>

<script lang="ts">
  import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/svelte/dialog";
  import { Field, FieldDescription, FieldLabel } from "@ui-sdk/svelte/field";
  import { Input } from "@ui-sdk/svelte/input";
  import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/svelte/segmented-control";
  import { callAdmin, toasts } from "../lib/convex.svelte";
  import type { PlayPromoteAction, PlayPromoteResult } from "../lib/types";
  import Icon from "./Icon.svelte";

  interface Props {
    target: PromoteTarget | null;
    inGuide: boolean;
    productionLocked: boolean;
    onclose: () => void;
  }

  let { target, inGuide, productionLocked, onclose }: Props = $props();

  let destination = $state<"testing" | "production">("testing");
  let pct = $state("20");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let shownFor = $state<PromoteTarget | null>(null);

  $effect(() => {
    if (target && target !== shownFor) {
      shownFor = target;
      destination = "testing";
      pct = target.mode === "widen" ? "100" : "20";
      error = null;
      busy = false;
    }
  });

  const shown = $derived(target ?? shownFor);
  const action = $derived<PlayPromoteAction>(shown?.mode === "widen" ? "widen" : destination);
  const usesRollout = $derived(action !== "testing");
  const pctNum = $derived(Number(pct));
  const pctValid = $derived(Number.isFinite(pctNum) && pctNum > 0 && pctNum <= 100);
  const currentPct = $derived(shown?.currentFraction != null ? Math.round(shown.currentFraction * 100) : null);
  const blockedByReview = $derived(productionLocked && action !== "testing");
  const narrowing = $derived(action === "widen" && currentPct !== null && pctValid && pctNum <= currentPct);
  const canSubmit = $derived(!busy && !blockedByReview && (!usesRollout || pctValid));
  const name = $derived(shown ? `${shown.releaseName ?? "build"} (${shown.versionCode})` : "");

  const confirmLabel = $derived(
    action === "testing" ? "Promote to testing" : action === "production" ? `Roll out to ${pctValid ? pctNum : "—"}%` : `Widen to ${pctValid ? pctNum : "—"}%`,
  );

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!shown || !canSubmit) return;
    busy = true;
    error = null;
    const res = await callAdmin<PlayPromoteResult>("playPromoteAny", {
      versionCode: shown.versionCode,
      action,
      ...(usesRollout ? { rollout: pctNum / 100 } : {}),
    });
    busy = false;
    if (!res) return;
    if (res.ok) {
      toasts.ok(res.message);
      onclose();
    } else {
      error = res.message;
    }
  }
</script>

<Dialog open={target !== null} onOpenChange={(open) => !open && onclose()}>
  <DialogBackdrop class="ui-backdrop" />
  <DialogContent class="ui-dialog">
    <div>
      <DialogTitle class="ui-dialog-title">
        {shown?.mode === "widen" ? `Widen ${name}` : `Promote ${name}`}
      </DialogTitle>
      <DialogDescription class="ui-dialog-desc">
        {shown?.mode === "widen"
          ? "Raises the staged production rollout on Google Play."
          : "Copies this internal build to another Google Play track."}
      </DialogDescription>
    </div>

    <form class="stack" onsubmit={submit}>
      {#if shown?.mode === "promote"}
        <Field>
          <FieldLabel class="label">Destination</FieldLabel>
          <SegmentedControl class="ui-seg full" bind:value={() => destination, (v) => v && (destination = v === "production" ? "production" : "testing")}>
            <SegmentedControlIndicator class="ui-seg-indicator" />
            <SegmentedControlItem class="ui-seg-item" value="testing"><Icon name="users" size={12} />Testing</SegmentedControlItem>
            <SegmentedControlItem class="ui-seg-item" value="production"><Icon name="globe" size={12} />Production</SegmentedControlItem>
          </SegmentedControl>
          <FieldDescription class="hint">
            {destination === "testing" ? "Friends, alpha and beta testing tracks, at 100%." : "Starts a staged production rollout."}
          </FieldDescription>
        </Field>
      {/if}

      {#if usesRollout}
        <Field>
          <FieldLabel class="label">
            <span>Rollout</span>
            {#if currentPct !== null}<span class="opt num">Now {currentPct}%</span>{/if}
          </FieldLabel>
          <div class="rollout">
            <SegmentedControl
              class="ui-seg"
              aria-label="Rollout preset"
              bind:value={() => ((PRESETS as readonly string[]).includes(pct) ? pct : null), (v) => v && (pct = v)}
            >
              <SegmentedControlIndicator class="ui-seg-indicator" />
              {#each PRESETS as p (p)}
                <SegmentedControlItem class="ui-seg-item num" value={p}>{p}%</SegmentedControlItem>
              {/each}
            </SegmentedControl>
            <label class="pct">
              <Input type="number" min="1" max="100" step="1" inputmode="numeric" aria-label="Custom rollout percentage" bind:value={pct} />
              <span class="pct-suffix">%</span>
            </label>
          </div>
          {#if !pctValid}
            <span class="hint err">Enter a percentage from 1 to 100.</span>
          {/if}
        </Field>
      {/if}

      {#if !inGuide}
        <div class="banner warn">
          <Icon name="alert" size={14} />
          <span>
            Build <span class="mono">{shown?.versionCode}</span> isn't in <span class="mono">/guides/updates.json</span>. Students on it
            won't see release notes or an update prompt until the guide is deployed.
          </span>
        </div>
      {/if}
      {#if blockedByReview}
        <div class="banner danger">
          <Icon name="lock" size={14} />
          <span>Production has a release in review. Google cancels in-flight reviews on new edits, so production changes are locked.</span>
        </div>
      {/if}
      {#if narrowing}
        <div class="banner warn">
          <Icon name="alert-circle" size={14} />
          <span>{pctNum}% is not above the current {currentPct}% rollout.</span>
        </div>
      {/if}
      {#if error}
        <div class="banner danger" role="alert"><Icon name="alert-circle" size={14} /><span>{error}</span></div>
      {/if}

      <div class="ui-dialog-foot">
        <DialogClose type="button">Cancel</DialogClose>
        <button type="submit" class={action === "testing" ? "primary" : "ok"} disabled={!canSubmit}>
          <Icon name={busy ? "refresh" : action === "widen" ? "maximize" : "arrow-right"} size={13} class={busy ? "spin" : ""} />
          {busy ? "Working…" : confirmLabel}
        </button>
      </div>
    </form>
  </DialogContent>
</Dialog>

<style>
  .rollout {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .pct {
    position: relative;
    display: flex;
    align-items: center;
    width: 84px;
  }
  .pct :global(input) {
    height: 32px;
    padding-right: 24px;
    text-align: right;
    appearance: textfield;
  }
  .pct :global(input::-webkit-outer-spin-button),
  .pct :global(input::-webkit-inner-spin-button) {
    -webkit-appearance: none;
    margin: 0;
  }
  .pct-suffix {
    position: absolute;
    right: 9px;
    font-size: 12px;
    color: var(--text-3);
    pointer-events: none;
  }
  .err {
    color: var(--danger-fg);
  }
</style>
