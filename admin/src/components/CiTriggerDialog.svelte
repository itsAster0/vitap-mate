<script lang="ts">
  import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/svelte/dialog";
  import { Field, FieldDescription, FieldLabel } from "@ui-sdk/svelte/field";
  import { Input } from "@ui-sdk/svelte/input";
  import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/svelte/segmented-control";
  import { Switch, SwitchThumb } from "@ui-sdk/svelte/switch";
  import { Tabs, TabsIndicator, TabsList, TabsPanel, TabsTab } from "@ui-sdk/svelte/tabs";
  import { Textarea } from "@ui-sdk/svelte/textarea";
  import { callAdmin, toasts } from "../lib/convex.svelte";
  import type { CiTrack, CiTriggerArgs, CiTriggerResult } from "../lib/types";
  import Icon from "./Icon.svelte";

  type Mode = "test" | "release";

  interface Props {
    open: boolean;
    mainVersion: { versionName: string; versionCode: number } | null;
    highestVersionCode: number | null;
    ontriggered: () => void;
  }

  let { open = $bindable(), mainVersion, highestVersionCode, ontriggered }: Props = $props();

  let mode = $state<Mode>("test");
  let track = $state<CiTrack>("internal");
  let upload = $state(true);
  let rollout = $state("0.2");
  let ref = $state("main");
  let testerNote = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    if (!open) return;
    mode = "test";
    track = "internal";
    upload = true;
    rollout = "0.2";
    ref = "main";
    testerNote = "";
    error = null;
  });

  const rolloutNum = $derived(Number(rollout));
  const rolloutValid = $derived(Number.isFinite(rolloutNum) && rolloutNum > 0 && rolloutNum <= 1);
  const refValid = $derived(/^[a-zA-Z0-9._/-]+$/.test(ref.trim() || "main"));
  const staleVersion = $derived(
    mode === "release" && upload && mainVersion !== null && highestVersionCode !== null && mainVersion.versionCode <= highestVersionCode,
  );
  const needsRollout = $derived(mode === "release" && upload && track === "production");
  const canSubmit = $derived(
    !busy && refValid && !(mode === "test" && track === "production") && (!needsRollout || rolloutValid),
  );

  function setMode(next: Mode) {
    mode = next;
    if (next === "test" && track === "production") track = "internal";
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!canSubmit) return;
    const args: CiTriggerArgs =
      mode === "test"
        ? { ref: ref.trim() || "main", upload: true, track, testBuild: true, ...(testerNote.trim() ? { testerNote: testerNote.trim() } : {}) }
        : { ref: ref.trim() || "main", upload, track, testBuild: false, ...(needsRollout ? { rollout: String(rolloutNum) } : {}) };
    busy = true;
    error = null;
    const res = await callAdmin<CiTriggerResult>("ciTriggerRelease", { ...args });
    busy = false;
    if (!res) return;
    if (!res.ok) {
      error = res.error;
      return;
    }
    if (!res.configured) {
      error = "GITHUB_TOKEN and GITHUB_REPO aren't configured on Convex.";
      return;
    }
    toasts.ok(`Triggered ${res.workflow} on ${res.ref}`);
    open = false;
    ontriggered();
  }
</script>

<Dialog bind:open>
  <DialogBackdrop class="ui-backdrop" />
  <DialogContent class="ui-dialog wide">
    <div>
      <DialogTitle class="ui-dialog-title">Run App Release workflow</DialogTitle>
      <DialogDescription class="ui-dialog-desc">
        Dispatches <span class="mono">android-release.yml</span> on GitHub Actions.
      </DialogDescription>
    </div>

    <form class="stack" onsubmit={submit}>
      <Tabs class="ci-tabs" bind:value={() => mode, (v) => v && setMode(v === "release" ? "release" : "test")}>
        <TabsList class="ui-tabs-list" aria-label="Build type">
          <TabsTab class="ui-tabs-tab" value="test"><Icon name="zap" size={13} />Zero-commit test build</TabsTab>
          <TabsTab class="ui-tabs-tab" value="release"><Icon name="rocket" size={13} />Versioned release</TabsTab>
          <TabsIndicator class="ui-tabs-indicator" />
        </TabsList>

        <TabsPanel value="test" class="ci-panel">
          <p class="hint">
            Bumps <span class="mono">versionCode</span> inside the runner only, so nothing is committed. Uploads to internal or testing.
          </p>
          <Field>
            <FieldLabel class="label">Track</FieldLabel>
            <SegmentedControl class="ui-seg full" bind:value={() => track, (v) => v && (track = v === "testing" ? "testing" : "internal")}>
              <SegmentedControlIndicator class="ui-seg-indicator" />
              <SegmentedControlItem class="ui-seg-item" value="internal">Internal</SegmentedControlItem>
              <SegmentedControlItem class="ui-seg-item" value="testing">Testing</SegmentedControlItem>
              <SegmentedControlItem class="ui-seg-item" value="production" disabled>
                <Icon name="lock" size={11} />Production
              </SegmentedControlItem>
            </SegmentedControl>
            <FieldDescription class="hint">Test builds can never go to production.</FieldDescription>
          </Field>
          <Field>
            <FieldLabel class="label"><span>Tester note</span><span class="opt">Optional</span></FieldLabel>
            <Textarea rows={3} maxlength={400} placeholder="What should testers check?" bind:value={testerNote} />
            <FieldDescription class="hint">Used as the Play changelog for this build.</FieldDescription>
          </Field>
        </TabsPanel>

        <TabsPanel value="release" class="ci-panel">
          <p class="hint">
            Builds <span class="mono">{mainVersion ? `v${mainVersion.versionName} (${mainVersion.versionCode})` : "the version"}</span> from
            <span class="mono">app/module.yaml</span>.
          </p>
          <label class="switch-row">
            <span class="grow">
              <span class="sw-label">Upload to Google Play</span>
              <span class="hint">Off builds the signed AAB and APKs only.</span>
            </span>
            <Switch class="ui-switch" bind:checked={upload}><SwitchThumb class="ui-switch-thumb" /></Switch>
          </label>
          {#if upload}
            <Field>
              <FieldLabel class="label">Track</FieldLabel>
              <SegmentedControl
                class="ui-seg full"
                bind:value={() => track, (v) => v && (track = v === "production" ? "production" : v === "testing" ? "testing" : "internal")}
              >
                <SegmentedControlIndicator class="ui-seg-indicator" />
                <SegmentedControlItem class="ui-seg-item" value="internal">Internal</SegmentedControlItem>
                <SegmentedControlItem class="ui-seg-item" value="testing">Testing</SegmentedControlItem>
                <SegmentedControlItem class="ui-seg-item" value="production">Production</SegmentedControlItem>
              </SegmentedControl>
            </Field>
            {#if track === "production"}
              <Field>
                <FieldLabel class="label">Rollout fraction</FieldLabel>
                <Input class="mono" inputmode="decimal" bind:value={rollout} placeholder="0.2" />
                <FieldDescription class="hint">Between 0 and 1. 0.2 is 20% of users.</FieldDescription>
                {#if !rolloutValid}<span class="hint err">Enter a fraction above 0 and at most 1.</span>{/if}
              </Field>
            {/if}
          {/if}
          {#if staleVersion && mainVersion}
            <div class="banner danger">
              <Icon name="alert" size={14} />
              <span>
                <span class="mono">main</span> is at versionCode <span class="mono">{mainVersion.versionCode}</span>, but Google Play already has
                <span class="mono">{highestVersionCode}</span>. Play rejects the upload unless you bump <span class="mono">app/module.yaml</span> first.
              </span>
            </div>
          {/if}
        </TabsPanel>
      </Tabs>

      <Field>
        <FieldLabel class="label">Git ref</FieldLabel>
        <Input class="mono" bind:value={ref} placeholder="main" autocomplete="off" spellcheck={false} />
        {#if !refValid}<span class="hint err">Use letters, numbers, dots, dashes, slashes or underscores.</span>{/if}
      </Field>

      {#if error}
        <div class="banner danger" role="alert"><Icon name="alert-circle" size={14} /><span>{error}</span></div>
      {/if}

      <div class="ui-dialog-foot">
        <DialogClose type="button">Cancel</DialogClose>
        <button type="submit" class="primary" disabled={!canSubmit}>
          <Icon name={busy ? "refresh" : "play"} size={13} class={busy ? "spin" : ""} />
          {busy ? "Dispatching…" : mode === "test" ? `Build test → ${track}` : upload ? `Release → ${track}` : "Build only"}
        </button>
      </div>
    </form>
  </DialogContent>
</Dialog>

<style>
  :global(.ci-tabs) {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  :global(.ci-panel) {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .switch-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-sunken);
    cursor: pointer;
  }
  .switch-row .grow {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sw-label {
    font-size: 13px;
    font-weight: 500;
  }
  .err {
    color: var(--danger-fg);
  }
</style>
