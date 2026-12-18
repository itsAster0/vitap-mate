<script lang="ts">
  import { Toggle, ToggleGroup } from "@ui-sdk/svelte/toggle";
  import { confirmAction } from "../lib/confirm.svelte";
  import { callAdmin, toasts } from "../lib/convex.svelte";
  import {
    applyBundle,
    archiveMismatch,
    CHANNEL_LABEL,
    emptyDraft,
    formatBytes,
    hashArchive,
    MAX_ARCHIVE_BYTES,
    ROLLOUT_PRESETS,
    shortSha,
    validateDraft,
    type DraftErrors,
    type PackDraft,
  } from "../lib/packs";
  import { errorMessage } from "../lib/format";
  import { PACK_CHANNELS, type PackChannel, type PresignScriptPackUploadResult, type ScriptPackConfig } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";

  interface Props {
    open: boolean;
    /** Channel preselected when the dialog opens. */
    channel: PackChannel;
    live: Partial<Record<PackChannel, ScriptPackConfig | null>>;
    onclose: () => void;
  }

  let { open, channel, live, onclose }: Props = $props();

  let draft = $state<PackDraft>(emptyDraft("dev"));
  let bundle = $state("");
  let bundleNote = $state<{ tone: "ok" | "warn" | "danger"; text: string } | null>(null);
  let showErrors = $state(false);
  let busy = $state(false);
  let wasOpen = false;

  type Upload =
    | { phase: "idle" }
    | { phase: "hashing" | "presigning" | "uploading"; name: string }
    | { phase: "done"; name: string }
    | { phase: "info" | "danger"; name: string; text: string };
  let upload = $state<Upload>({ phase: "idle" });
  let dragOver = $state(false);
  // Bumped on every pick and on open, so a slow upload never writes into a newer one or a reopened dialog.
  let uploadSeq = 0;
  const uploading = $derived(upload.phase === "hashing" || upload.phase === "presigning" || upload.phase === "uploading");

  $effect(() => {
    if (open && !wasOpen) {
      draft = emptyDraft(channel);
      bundle = "";
      bundleNote = null;
      showErrors = false;
      busy = false;
      upload = { phase: "idle" };
      dragOver = false;
      uploadSeq++;
    }
    wasOpen = open;
  });

  const checked = $derived(validateDraft(draft));
  const errors = $derived<DraftErrors>(checked.errors);
  const current = $derived(live[draft.channel] ?? null);
  const versionNum = $derived(Number(draft.version.trim()));
  const sameSha = $derived(!!current && current.archiveSha256 === draft.archiveSha256.trim().toLowerCase());
  const notNewer = $derived(!!current && Number.isInteger(versionNum) && versionNum > 0 && versionNum <= current.version && !sameSha);
  const isStable = $derived(draft.channel === "stable");

  /** A field's error, once the admin has typed into it or tried to publish. */
  function err(key: keyof PackDraft): string | null {
    const e = errors[key];
    if (!e) return null;
    return showErrors || String(draft[key]).trim() !== "" ? e : null;
  }

  function fillFromBundle() {
    if (!bundle.trim()) {
      bundleNote = { tone: "warn", text: "Paste the JSON that pack_build --sign printed." };
      return;
    }
    try {
      const res = applyBundle(draft, bundle);
      draft = res.draft;
      bundleNote = res.warning
        ? { tone: "warn", text: res.warning }
        : { tone: "ok", text: `Filled ${res.filled.length} field${res.filled.length === 1 ? "" : "s"}. Check the URL and rollout.` };
    } catch (e) {
      bundleNote = { tone: "danger", text: errorMessage(e) === "Something went wrong." ? "That isn't valid JSON." : errorMessage(e) };
    }
  }

  async function uploadArchive(file: File | undefined) {
    if (!file || uploading) return;
    const seq = ++uploadSeq;
    const stale = () => seq !== uploadSeq;
    const name = file.name;
    upload = { phase: "hashing", name };
    let archiveSha256: string;
    let archiveBytes: number;
    try {
      ({ archiveSha256, archiveBytes } = await hashArchive(file));
    } catch (e) {
      if (!stale()) upload = { phase: "danger", name, text: errorMessage(e) };
      return;
    }
    if (stale()) return;
    draft = { ...draft, archiveSha256, archiveBytes: String(archiveBytes) };

    // The signature covers the manifest, so a disagreeing archive would be refused by every phone.
    const off = archiveMismatch(draft.manifestJson, archiveSha256, archiveBytes);
    if (off.length > 0) {
      upload = { phase: "danger", name, text: `This archive's ${off.join(" and ")} doesn't match the pasted manifest. Not uploaded: pick the archive that was signed, or rebuild.` };
      return;
    }

    upload = { phase: "presigning", name };
    const res = await callAdmin<PresignScriptPackUploadResult>("presignScriptPackUpload", { archiveSha256, archiveBytes });
    if (stale()) return;
    if (res === null) {
      upload = { phase: "danger", name, text: "Couldn't get an upload URL. SHA-256 and size are filled in; paste your CDN URL by hand." };
      return;
    }
    if (!res.configured) {
      upload = { phase: "info", name, text: "Bucket upload not configured on server yet — SHA-256 & size filled in; paste your CDN URL manually." };
      return;
    }

    upload = { phase: "uploading", name };
    try {
      const put = await fetch(res.uploadUrl, { method: "PUT", headers: res.headers, body: file });
      if (!put.ok) throw new Error(`The bucket answered HTTP ${put.status}.`);
    } catch (e) {
      if (stale()) return;
      const why = e instanceof TypeError ? "Network or CORS error reaching the bucket." : errorMessage(e);
      upload = { phase: "danger", name, text: `${why} SHA-256 and size are filled in; retry or paste your CDN URL by hand.` };
      return;
    }
    if (stale()) return;
    draft = { ...draft, url: res.publicUrl };
    upload = { phase: "done", name };
    toasts.ok("Uploaded to bucket (60s CDN cache)");
  }

  function onArchivePick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    void uploadArchive(file);
  }

  function onArchiveDrop(e: DragEvent) {
    e.preventDefault();
    dragOver = false;
    void uploadArchive(e.dataTransfer?.files?.[0]);
  }

  async function submit() {
    if (uploading) {
      toasts.err("Wait for the archive upload to finish.");
      return;
    }
    const { args } = checked;
    if (!args) {
      showErrors = true;
      toasts.err("Fix the highlighted fields first.");
      return;
    }
    const ok = await confirmAction({
      title: `Publish v${args.version} to ${CHANNEL_LABEL[args.channel]}?`,
      body: isStable
        ? "Every stable phone in the rollout downloads this pack on its next config sync. A bad pack rolls phones back, but only after it fails to boot."
        : `Phones on the ${args.channel} channel pick it up on their next config sync.`,
      details: [
        `Pack v${args.version} · ${shortSha(args.archiveSha256)} · ${formatBytes(args.archiveBytes)}`,
        `api ${args.api} · minEngine ${args.minEngine}`,
        `Rollout ${args.rolloutPct}%`,
        current ? `Replaces v${current.version} · ${shortSha(current.archiveSha256)}` : "First pack on this channel",
      ],
      warning: notNewer ? `v${args.version} isn't newer than the live v${current?.version}.` : undefined,
      confirmLabel: `Publish to ${CHANNEL_LABEL[args.channel]}`,
      tone: isStable ? "danger" : "accent",
    });
    if (!ok) return;
    busy = true;
    const res = await callAdmin("publishScriptPack", { ...args }, `Published v${args.version} to ${args.channel}`);
    busy = false;
    if (res !== null) onclose();
  }
</script>

{#snippet fieldErr(key: keyof PackDraft)}
  {@const e = err(key)}
  {#if e}<span class="hint err">{e}</span>{/if}
{/snippet}

<Overlay
  {open}
  title="Publish script pack"
  subtitle="A signed archive goes live on one channel. Paste the build bundle or fill the fields by hand."
  icon="package"
  tone={isStable ? "danger" : "accent"}
  width={600}
  {onclose}
  onsubmit={submit}
>
  <div class="form-section">
    <span class="section-label">Channel</span>
    <ToggleGroup
      class="seg full"
      aria-label="Channel"
      deselectable={false}
      bind:value={() => [draft.channel], (next) => (draft.channel = PACK_CHANNELS.find((c) => c === next[0]) ?? draft.channel)}
    >
      {#each PACK_CHANNELS as c (c)}
        <Toggle type="button" value={c}>{CHANNEL_LABEL[c]}</Toggle>
      {/each}
    </ToggleGroup>
    <span class="hint">
      {#if current}
        Live now: <span class="mono">v{current.version} · {shortSha(current.archiveSha256)}</span> at {current.rolloutPct}%.
      {:else}
        Nothing live on {draft.channel}; phones run the pack built into the app.
      {/if}
    </span>
  </div>

  <div class="form-section">
    <span class="section-label">Build bundle</span>
    <div class="field">
      <label for="pp-bundle">Paste JSON <span class="opt">pack_build --sign output, or a manifest</span></label>
      <textarea id="pp-bundle" class="mono" rows="4" spellcheck="false" placeholder={'{"manifestJson":"…","signatureB64":"…","url":"https://…"}'} bind:value={bundle}></textarea>
    </div>
    <div class="row">
      <button type="button" class="sm" onclick={fillFromBundle}><Icon name="download" size={12} />Fill from JSON</button>
      {#if bundleNote}<span class="small note {bundleNote.tone}">{bundleNote.text}</span>{/if}
    </div>
  </div>

  <div class="form-section">
    <span class="section-label">Archive</span>
    <label
      class="drop"
      class:over={dragOver}
      class:busy={uploading}
      ondragover={(e) => {
        e.preventDefault();
        dragOver = true;
      }}
      ondragleave={() => (dragOver = false)}
      ondrop={onArchiveDrop}
    >
      <Icon name={uploading ? "refresh" : "upload"} size={16} class={uploading ? "spin" : ""} />
      <span class="drop-text">
        {#if upload.phase === "hashing"}
          Hashing <span class="mono">{upload.name}</span>…
        {:else if upload.phase === "presigning"}
          Asking the server for an upload URL…
        {:else if upload.phase === "uploading"}
          Uploading <span class="mono">{upload.name}</span> to the bucket…
        {:else}
          <strong>Upload <span class="mono">.tar.gz</span> archive to Railway Bucket</strong>
          <span class="hint">Drop it here or click to pick · up to {formatBytes(MAX_ARCHIVE_BYTES)} · fills SHA-256, size and URL</span>
        {/if}
      </span>
      <input type="file" accept=".tar.gz,.tgz,application/gzip" aria-label="Upload .tar.gz archive to Railway Bucket" disabled={uploading} onchange={onArchivePick} />
    </label>
    {#if upload.phase === "done"}
      <div class="row">
        <span class="pill ok square"><Icon name="check-circle" size={11} />Uploaded to bucket (60s CDN cache)</span>
        <span class="small mono truncate">{upload.name}</span>
      </div>
    {:else if upload.phase === "info" || upload.phase === "danger"}
      <span class="small note {upload.phase}">{upload.text}</span>
    {/if}
  </div>

  <div class="form-section">
    <span class="section-label">Pack</span>
    <div class="form-grid">
      <div class="field">
        <label for="pp-version">Version</label>
        <input id="pp-version" class="mono" inputmode="numeric" placeholder={current ? String(current.version + 1) : "1"} aria-invalid={!!err("version")} bind:value={draft.version} />
        {@render fieldErr("version")}
      </div>
      <div class="field">
        <label for="pp-bytes">Archive size <span class="opt">{draft.archiveBytes && !errors.archiveBytes ? formatBytes(Number(draft.archiveBytes)) : "bytes"}</span></label>
        <input id="pp-bytes" class="mono" inputmode="numeric" aria-invalid={!!err("archiveBytes")} bind:value={draft.archiveBytes} />
        {@render fieldErr("archiveBytes")}
      </div>
      <div class="field">
        <label for="pp-api">API level</label>
        <input id="pp-api" class="mono" inputmode="numeric" aria-invalid={!!err("api")} bind:value={draft.api} />
        {@render fieldErr("api")}
      </div>
      <div class="field">
        <label for="pp-engine">Minimum engine</label>
        <input id="pp-engine" class="mono" inputmode="numeric" aria-invalid={!!err("minEngine")} bind:value={draft.minEngine} />
        {@render fieldErr("minEngine")}
      </div>
      <div class="field span-2">
        <label for="pp-sha">Archive SHA-256</label>
        <input id="pp-sha" class="mono" spellcheck="false" aria-invalid={!!err("archiveSha256")} bind:value={draft.archiveSha256} />
        {@render fieldErr("archiveSha256")}
      </div>
      <div class="field span-2">
        <label for="pp-content">Content SHA-256 <span class="opt">Optional</span></label>
        <input id="pp-content" class="mono" spellcheck="false" aria-invalid={!!err("contentSha256")} bind:value={draft.contentSha256} />
        {@render fieldErr("contentSha256")}
      </div>
      <div class="field span-2">
        <label for="pp-url">Archive URL</label>
        <input id="pp-url" type="url" class="mono" placeholder="https://…/pack.tar.gz" aria-invalid={!!err("url")} bind:value={draft.url} />
        {@render fieldErr("url")}
      </div>
    </div>
  </div>

  <div class="form-section">
    <span class="section-label">Signature</span>
    <div class="field">
      <label for="pp-manifest">Manifest JSON <span class="opt">Exact signed bytes</span></label>
      <textarea id="pp-manifest" class="mono" rows="4" spellcheck="false" aria-invalid={!!err("manifestJson")} bind:value={draft.manifestJson}></textarea>
      {@render fieldErr("manifestJson")}
    </div>
    <div class="field">
      <label for="pp-sig">Signature <span class="opt">Base64</span></label>
      <textarea id="pp-sig" class="mono" rows="2" spellcheck="false" aria-invalid={!!err("signatureB64")} bind:value={draft.signatureB64}></textarea>
      {@render fieldErr("signatureB64")}
    </div>
  </div>

  <div class="form-section">
    <span class="section-label">Rollout</span>
    <div class="row">
      <div class="chips" role="group" aria-label="Rollout preset">
        {#each ROLLOUT_PRESETS as p (p)}
          <button type="button" class="chip mono" aria-pressed={draft.rolloutPct.trim() === String(p)} onclick={() => (draft.rolloutPct = String(p))}>{p}%</button>
        {/each}
      </div>
      <label class="pct">
        <input type="number" min="0" max="100" aria-label="Rollout percentage" aria-invalid={!!err("rolloutPct")} bind:value={
          () => draft.rolloutPct,
          (v) => (draft.rolloutPct = v == null ? "" : String(v))
        } />
        <span class="pct-suffix">%</span>
      </label>
    </div>
    {@render fieldErr("rolloutPct")}
    <div class="field">
      <label for="pp-pin">Pin channel to SHA-256 <span class="opt">Optional · phones refuse any other archive</span></label>
      <input id="pp-pin" class="mono" spellcheck="false" aria-invalid={!!err("pinnedSha256")} bind:value={draft.pinnedSha256} />
      {@render fieldErr("pinnedSha256")}
    </div>
    <div class="field">
      <label for="pp-notes">Notes <span class="opt">Optional · kept in history</span></label>
      <textarea id="pp-notes" rows="2" bind:value={draft.notes}></textarea>
    </div>
  </div>

  {#if sameSha}
    <div class="banner warn"><Icon name="alert-circle" size={14} /><span>This archive is already live on {draft.channel}. Publishing again only changes its rollout and notes.</span></div>
  {:else if notNewer}
    <div class="banner warn"><Icon name="alert-circle" size={14} /><span>v{versionNum} isn't newer than the live v{current?.version}. Phones only move forward unless you roll back.</span></div>
  {/if}
  {#if isStable}
    <div class="banner danger"><Icon name="alert" size={14} /><span>Stable reaches every student not on preview or dev. Try the pack on preview first.</span></div>
  {/if}

  {#snippet footer()}
    <span class="hint grow"><kbd>⌘</kbd> <kbd>↵</kbd> to publish</span>
    <button type="button" onclick={onclose}>Cancel</button>
    <button type="submit" class={isStable ? "danger-solid" : "primary"} disabled={busy || uploading}>
      <Icon name={busy ? "refresh" : "upload"} size={13} class={busy ? "spin" : ""} />
      {busy ? "Publishing…" : `Publish to ${CHANNEL_LABEL[draft.channel]}`}
    </button>
  {/snippet}
</Overlay>

<style>
  .err {
    color: var(--danger-fg);
  }
  .note.ok {
    color: var(--ok-fg);
  }
  .note.warn {
    color: var(--warn-fg);
  }
  .note.danger {
    color: var(--danger-fg);
  }
  .note.info {
    color: var(--info-fg);
  }
  .drop {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 16px;
    border: 1px dashed var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    color: var(--text-2);
    cursor: pointer;
    transition:
      border-color 0.15s,
      box-shadow 0.15s,
      background 0.15s;
  }
  .drop:hover,
  .drop:focus-within {
    border-color: var(--accent-line);
  }
  .drop.over {
    border-color: var(--accent);
    background: var(--accent-soft);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .drop.busy {
    cursor: progress;
  }
  .drop-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    font-size: 12.5px;
  }
  .drop-text strong {
    color: var(--text);
    font-weight: 500;
  }
  .drop input {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    pointer-events: none;
  }
  textarea.mono {
    font-size: 11.5px;
    word-break: break-all;
  }
  .pct {
    position: relative;
    display: flex;
    align-items: center;
    width: 84px;
  }
  .pct input {
    height: 28px;
    padding: 0 22px 0 8px;
    text-align: right;
    appearance: textfield;
  }
  .pct input::-webkit-outer-spin-button,
  .pct input::-webkit-inner-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }
  .pct-suffix {
    position: absolute;
    right: 8px;
    font-size: 12px;
    color: var(--text-3);
    pointer-events: none;
  }
</style>
