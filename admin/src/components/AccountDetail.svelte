<script lang="ts" module>
  import type { FeedbackStatus } from "../lib/types";

  const FEEDBACK_TONE: Record<FeedbackStatus, string> = {
    open: "warn",
    replied: "info",
    planned: "accent",
    resolved: "ok",
  };

  function secs(n: number | null): string {
    if (n === null) return "—";
    if (n % 86400 === 0) return `${n / 86400}d`;
    if (n % 3600 === 0) return `${n / 3600}h`;
    if (n % 60 === 0) return `${n / 60}m`;
    return `${n}s`;
  }
</script>

<script lang="ts">
  import { confirmAction } from "../lib/confirm.svelte";
  import { callAdmin, toasts, useQuery } from "../lib/convex.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import { CHANNEL_LABEL, HEALTH_LABEL, HEALTH_TONE, isSha256, packLabel, shortSha, SLOT_LABEL } from "../lib/packs";
  import { hrefFor } from "../lib/route.svelte";
  import { PACK_CHANNELS, type AccountActionResult, type AdminAccountDetail, type AdminScriptPackHistory, type PackChannel } from "../lib/types";
  import CopyChip from "./CopyChip.svelte";
  import Icon from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import Picker from "./Picker.svelte";
  import PushDialog, { type PushTarget } from "./PushDialog.svelte";

  interface Props {
    regno: string;
  }

  let { regno }: Props = $props();

  const q = useQuery<AdminAccountDetail | null>("accountDetail", () => ({ regno }));
  let busy = $state<string | null>(null);
  let pushTarget = $state<PushTarget | null>(null);

  async function clearSession(a: AdminAccountDetail) {
    const ok = await confirmAction({
      title: `Clear the session for ${a.regno}?`,
      body: "Drops the cached VTOP session and evicts the MCP server's cached sessions for every access key on this account.",
      details: [
        a.hasSession ? `Session saved ${formatRelative(a.sessionSavedAt)} via ${a.sessionSource ?? "unknown"}` : "No session cached right now",
        `${a.keys.length} access key${a.keys.length === 1 ? "" : "s"} to evict`,
      ],
      confirmLabel: "Clear session",
      tone: "danger",
    });
    if (!ok) return;
    busy = "clear";
    const res = await callAdmin<AccountActionResult>("accountClearSession", { regno: a.regno });
    busy = null;
    if (res) res.ok ? toasts.ok(`Cleared the session for ${res.regno}`) : toasts.err(`No account for ${res.regno}`);
  }

  async function unlink(a: AdminAccountDetail, d: AdminAccountDetail["devices"][number]) {
    const ok = await confirmAction({
      title: `Unlink ${d.label ?? "this phone"}?`,
      body: `The phone is signed out of ${a.regno} and has to link again.`,
      details: [`Platform: ${d.platform}`, `Last seen: ${formatRelative(d.seenAt ?? d.linkedAt)}`],
      confirmLabel: "Unlink phone",
      tone: "danger",
    });
    if (!ok) return;
    busy = `unlink:${d.deviceId}`;
    const res = await callAdmin<AccountActionResult>("accountUnlinkDevice", { regno: a.regno, deviceId: d.deviceId });
    busy = null;
    if (res) res.ok ? toasts.ok(`Unlinked ${d.label ?? "phone"}`) : toasts.err("That phone is no longer linked.");
  }

  async function revoke(a: AdminAccountDetail, k: AdminAccountDetail["keys"][number]) {
    const ok = await confirmAction({
      title: `Revoke "${k.label}"?`,
      body: `The ${k.kind === "browser" ? "extension" : "MCP client"} using this key loses access to ${a.regno} right away.`,
      details: [`Last used: ${formatRelative(k.lastUsedAt)}`, `Seen from ${k.ipCount} IP${k.ipCount === 1 ? "" : "s"}`],
      confirmLabel: "Revoke key",
      tone: "danger",
    });
    if (!ok) return;
    busy = `revoke:${k.id}`;
    const res = await callAdmin<AccountActionResult>("accountRevokeKey", { regno: a.regno, keyId: k.id });
    busy = null;
    if (res) res.ok ? toasts.ok(`Revoked "${k.label}"`) : toasts.err("That key is already gone.");
  }

  function openPush(a: AdminAccountDetail, deviceId: string | null) {
    pushTarget = { regno: a.regno, deviceId, devices: a.devices };
  }

  // ---------- Script pack ----------
  async function setChannel(a: AdminAccountDetail, ch: PackChannel) {
    const current = a.packChannel ?? "stable";
    if (ch === current) return;
    const ok = await confirmAction({
      title: `Move ${a.regno} to ${CHANNEL_LABEL[ch]}?`,
      body:
        ch === "stable"
          ? "Their phones follow the stable pack again on the next config sync."
          : `Their phones take ${ch} packs on the next config sync${a.packPin ? ", but the pin on this account still wins" : ""}.`,
      details: [`From ${CHANNEL_LABEL[current]}`, `To ${CHANNEL_LABEL[ch]}`],
      confirmLabel: `Move to ${CHANNEL_LABEL[ch]}`,
      tone: ch === "dev" ? "warn" : "accent",
    });
    if (!ok) return;
    busy = "channel";
    await callAdmin("setAccountPackChannel", { regnos: [a.regno], channel: ch }, `${a.regno} on ${ch}`);
    busy = null;
  }

  let pinOpen = $state(false);
  let pinChannel = $state<string>("stable");
  let pinPick = $state("");
  let pinVersion = $state("");
  let pinSha = $state("");
  let pinNote = $state("");

  const pinHistoryQ = useQuery<AdminScriptPackHistory>("scriptPackHistory", () =>
    pinOpen ? { channel: pinChannel, limit: 30 } : null,
  );
  const pinItems = $derived([
    { value: "", label: "Enter by hand" },
    ...(pinHistoryQ.data?.items ?? []).map((it) => ({
      value: it.id,
      label: `v${it.version} · ${shortSha(it.archiveSha256)} · ${it.status}`,
    })),
  ]);
  const pinVersionNum = $derived(/^\d+$/.test(pinVersion.trim()) ? Number(pinVersion.trim()) : null);
  const pinShaClean = $derived(pinSha.trim().toLowerCase());
  const pinValid = $derived(pinVersionNum !== null && pinVersionNum >= 1 && isSha256(pinShaClean));

  function openPin(a: AdminAccountDetail) {
    const pin = a.packPin;
    pinChannel = pin?.channel ?? a.packChannel ?? "stable";
    pinPick = "";
    pinVersion = pin ? String(pin.version) : "";
    pinSha = pin?.sha256 ?? "";
    pinNote = pin?.note ?? "";
    pinOpen = true;
  }

  function pickPinned(id: string) {
    const it = pinHistoryQ.data?.items.find((x) => x.id === id);
    if (!it) return;
    pinVersion = String(it.version);
    pinSha = it.archiveSha256;
  }

  async function savePin(a: AdminAccountDetail) {
    if (!pinValid || pinVersionNum === null) {
      toasts.err("Enter a pack version and its 64-character SHA-256.");
      return;
    }
    const ch = PACK_CHANNELS.find((c) => c === pinChannel) ?? "stable";
    busy = "pin";
    const res = await callAdmin(
      "setAccountPackPin",
      { regno: a.regno, channel: ch, version: pinVersionNum, sha256: pinShaClean, ...(pinNote.trim() ? { note: pinNote.trim() } : {}) },
      `Pinned ${a.regno} to v${pinVersionNum}`,
    );
    busy = null;
    if (res !== null) pinOpen = false;
  }

  async function clearPin(a: AdminAccountDetail) {
    const ok = await confirmAction({
      title: `Remove the pack pin on ${a.regno}?`,
      body: `Their phones follow the ${a.packChannel ?? "stable"} channel's live pack again on the next config sync.`,
      details: a.packPin ? [`Pinned to v${a.packPin.version} · ${shortSha(a.packPin.sha256)}`, `Set by ${a.packPin.setBy} ${formatRelative(a.packPin.setAt)}`] : [],
      confirmLabel: "Remove pin",
      tone: "warn",
    });
    if (!ok) return;
    busy = "unpin";
    const res = await callAdmin("clearAccountPackPin", { regno: a.regno }, `Removed the pin on ${a.regno}`);
    busy = null;
    if (res !== null) pinOpen = false;
  }
</script>

{#snippet spin(key: string, icon: "bell" | "unlink" | "trash" | "x-circle")}
  <Icon name={busy === key ? "refresh" : icon} size={12} class={busy === key ? "spin" : ""} />
{/snippet}

{#if q.loading && !q.data}
  <div class="stack">
    <div class="skeleton" style="height: 96px;"></div>
    <div class="skeleton" style="height: 220px;"></div>
    <div class="skeleton" style="height: 160px;"></div>
  </div>
{:else if q.error && q.data === undefined}
  <div class="banner danger"><Icon name="alert-circle" size={14} /><span>{q.error}</span></div>
{:else if !q.data}
  <div class="card empty">
    <span class="empty-icon"><Icon name="x-circle" size={18} /></span>
    <strong>No account for <span class="mono">{regno}</span></strong>
    <p>The student hasn't signed in to the app with this registration number.</p>
  </div>
{:else}
  {@const a = q.data}
  <div class="stack">
    <header class="card head">
      <div class="head-id">
        <h2 class="mono regno">{a.regno}</h2>
        <CopyChip value={a.regno} title="Copy registration number" />
        {#if a.credentialsRejectedAt !== null}
          <span class="pill danger"><Icon name="alert" size={11} />VTOP rejected credentials {formatRelative(a.credentialsRejectedAt)}</span>
        {/if}
      </div>
      <div class="head-sub faint small">
        Joined <span title={formatDateTime(a.createdAt)}>{formatRelative(a.createdAt)}</span>
        · updated <span title={formatDateTime(a.updatedAt)}>{formatRelative(a.updatedAt)}</span>
        {#if a.semesterId}· semester <span class="mono">{a.semesterId}</span>{/if}
      </div>
      <div class="head-act">
        <button type="button" class="sm danger" disabled={busy !== null} onclick={() => clearSession(a)}>
          {@render spin("clear", "x-circle")}Clear session &amp; evict MCP cache
        </button>
      </div>
      <div class="pack-strip">
        <span class="section-label"><Icon name="package" size={11} />Script pack</span>
        <div class="chips" role="group" aria-label="Pack channel">
          {#each PACK_CHANNELS as c (c)}
            <button type="button" class="chip" aria-pressed={(a.packChannel ?? "stable") === c} disabled={busy !== null} onclick={() => setChannel(a, c)}>
              {CHANNEL_LABEL[c]}
            </button>
          {/each}
        </div>
        {#if a.activePack}
          <CopyChip value={a.activePack.sha256} display={packLabel(a.activePack.version, a.activePack.sha256)} title="Copy active pack SHA-256" />
          <span class="pill {HEALTH_TONE[a.activePack.health]}"><span class="dot {HEALTH_TONE[a.activePack.health]}"></span>{HEALTH_LABEL[a.activePack.health]}</span>
          <span class="faint small">{SLOT_LABEL[a.activePack.slot]} · {formatRelative(a.activePack.updatedAt)}</span>
        {:else}
          <span class="faint small">No phone has reported a pack</span>
        {/if}
        <span class="spacer"></span>
        {#if a.packPin}
          <span class="pill warn" title={a.packPin.note ?? `Set by ${a.packPin.setBy}`}><Icon name="pin" size={10} />Pinned {packLabel(a.packPin.version, a.packPin.sha256)}</span>
        {/if}
        <button type="button" class="sm" disabled={busy !== null} onclick={() => openPin(a)}>
          <Icon name="pin" size={12} />{a.packPin ? "Edit pin…" : "Pin pack…"}
        </button>
      </div>
    </header>

    <div class="grid2">
      <section class="card">
        <header class="card-head"><h3><span class="card-title-icon"><Icon name="shield" size={14} /></span>Overview</h3></header>
        <dl class="kv pad">
          <dt>Invite</dt>
          <dd>
            {#if a.invite}
              <span class="pill ok">Invited</span>
              <span class="faint small">{a.invite.note ?? formatRelative(a.invite.createdAt)}</span>
            {:else}
              <span class="pill neutral">Not on allowlist</span>
            {/if}
          </dd>
          <dt>Vault</dt>
          <dd>
            {#if a.hasVault}
              <span class="pill accent">Saved {formatRelative(a.vaultSavedAt)}</span>{#if a.vaultGmail}<span class="pill info">+ Gmail</span>{/if}
            {:else}<span class="faint">None</span>{/if}
          </dd>
          <dt>Session</dt>
          <dd>
            {#if a.hasSession}
              <span class="pill ok">Cached {formatRelative(a.sessionSavedAt)}</span>
              <span class="faint small mono">{a.sessionSource ?? ""}</span>
            {:else}<span class="faint">None</span>{/if}
          </dd>
          <dt>Cache session</dt>
          <dd>{a.settings.cacheSession ? "On" : "Off"}</dd>
          <dt>Always use vault</dt>
          <dd>{a.settings.alwaysUseVault ? "On" : "Off"}</dd>
          <dt>Phone wait</dt>
          <dd class="num">{secs(a.settings.phoneWaitSecs)}</dd>
          <dt>Vault TTL</dt>
          <dd class="num">{a.settings.vaultTtlSecs === null ? "Forever" : secs(a.settings.vaultTtlSecs)}</dd>
        </dl>
      </section>

      <section class="card">
        <header class="card-head">
          <h3><span class="card-title-icon"><Icon name="mail" size={14} /></span>OTP mailbox</h3>
          {#if a.mailbox}
            {@const confirmed = a.mailbox.confirmed ?? (a.mailbox.confirmedAt !== null || a.mailbox.lastOtpAt !== null)}
            <span
              class="pill {confirmed ? 'ok' : 'warn'}"
              title="Confirmed: Gmail forwarding verified or already received OTPs. Unconfirmed: forwarding address registered in app, not verified in Gmail yet."
              >{confirmed ? "Confirmed" : "Unconfirmed"}</span
            >
          {/if}
        </header>
        {#if a.mailbox}
          <dl class="kv pad">
            <dt>Created</dt>
            <dd title={formatDateTime(a.mailbox.createdAt)}>{formatRelative(a.mailbox.createdAt)}</dd>
            <dt>Confirmed</dt>
            <dd title={formatDateTime(a.mailbox.confirmedAt)}>{formatRelative(a.mailbox.confirmedAt)}</dd>
            <dt>Last OTP</dt>
            <dd title={formatDateTime(a.mailbox.lastOtpAt)}>{formatRelative(a.mailbox.lastOtpAt)}</dd>
            <dt>Pending confirmation</dt>
            <dd>
              {#if a.mailbox.hasPendingConfirmation}
                <span class="pill warn">Waiting since {formatRelative(a.mailbox.confirmationAt)}</span>
              {:else}<span class="faint">No</span>{/if}
            </dd>
            <dt>Subscribed phones</dt>
            <dd class="num">{a.mailbox.subscriberCount}</dd>
          </dl>
        {:else}
          <div class="empty small-empty"><p>No forwarding mailbox set up.</p></div>
        {/if}
      </section>
    </div>

    <section class="card">
      <header class="card-head">
        <h3><span class="card-title-icon"><Icon name="smartphone" size={14} /></span>Linked phones</h3>
        <span class="count">{a.devices.length}</span>
        {#if a.devices.some((d) => d.hasFcmToken)}
          <button type="button" class="sm push-all" disabled={busy !== null} onclick={() => openPush(a, null)}>
            <Icon name="bell" size={12} />Send push
          </button>
        {/if}
      </header>
      {#if a.devices.length === 0}
        <div class="empty small-empty"><p>No phones linked.</p></div>
      {:else}
        <ul class="list">
          {#each a.devices as d (d.deviceId)}
            <li class="item">
              <span class="item-icon"><Icon name="smartphone" size={14} /></span>
              <div class="grow item-main">
                <div class="row nowrap">
                  <strong class="truncate">{d.label ?? "Unnamed phone"}</strong>
                  <span class="pill square neutral">{d.platform}</span>
                  {#if d.hasFcmToken}
                    <span class="pill ok"><Icon name="bell" size={10} />FCM</span>
                  {:else}
                    <span class="pill neutral">No FCM</span>
                  {/if}
                </div>
                <div class="faint small">
                  Seen <span title={formatDateTime(d.seenAt)}>{formatRelative(d.seenAt)}</span>
                  · linked <span title={formatDateTime(d.linkedAt)}>{formatRelative(d.linkedAt)}</span>
                  · <span class="mono">{d.deviceId.slice(0, 8)}</span>
                  {#if d.installHash}
                    · <CopyChip value={d.installHash} display={`hash:${d.installHash.slice(0, 8)}`} title="Copy user+device install hash" />
                  {/if}
                </div>
                {#if d.pack}
                  {@const p = d.pack}
                  <div class="row dev-pack">
                    <CopyChip value={p.sha256} display={packLabel(p.version, p.sha256)} title="Copy pack SHA-256" />
                    <span class="pill square neutral">{SLOT_LABEL[p.slot]}</span>
                    <span class="pill {HEALTH_TONE[p.health]}">{HEALTH_LABEL[p.health]}{#if p.health === "pending" && p.pendingAttempts > 0}&nbsp;· {p.pendingAttempts} boot{p.pendingAttempts === 1 ? "" : "s"}{/if}</span>
                    <span class="faint small">{p.channel} · engine {p.engineVersion} · api {p.api} · <span title={formatDateTime(p.reportedAt)}>{formatRelative(p.reportedAt)}</span></span>
                  </div>
                  {#if p.quarantined && p.quarantined.length > 0}
                    <div class="quarantine-note small" title="These entries crashed on this phone and now run the baseline screen">
                      <Icon name="ban" size={11} />
                      <span>Quarantined:</span>
                      {#each p.quarantined as entry (entry)}<span class="pill square warn mono">{entry}</span>{/each}
                    </div>
                  {/if}
                  {#if p.lastRollback}
                    <div class="rollback-note small">
                      <Icon name="rotate-ccw" size={11} />
                      Rolled back from <span class="mono">{packLabel(p.lastRollback.fromVersion, p.lastRollback.fromSha256)}</span>
                      <span class="faint" title={formatDateTime(p.lastRollback.at)}>{formatRelative(p.lastRollback.at)}</span>:
                      <span class="mono">{p.lastRollback.reason}</span>
                    </div>
                  {/if}
                {/if}
              </div>
              <div class="item-acts">
                <button type="button" class="sm" disabled={busy !== null || !d.hasFcmToken} onclick={() => openPush(a, d.deviceId)}>
                  <Icon name="bell" size={12} />Send push
                </button>
                <button type="button" class="sm danger" disabled={busy !== null} onclick={() => unlink(a, d)}>
                  {@render spin(`unlink:${d.deviceId}`, "unlink")}Unlink
                </button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <section class="card">
      <header class="card-head">
        <h3><span class="card-title-icon"><Icon name="key" size={14} /></span>Access keys</h3>
        <span class="count">{a.keys.length}</span>
      </header>
      {#if a.keys.length === 0}
        <div class="empty small-empty"><p>No extension or MCP keys.</p></div>
      {:else}
        <ul class="list">
          {#each a.keys as k (k.id)}
            <li class="item">
              <span class="item-icon"><Icon name={k.kind === "browser" ? "globe" : "terminal"} size={14} /></span>
              <div class="grow item-main">
                <div class="row nowrap">
                  <strong class="truncate">{k.label}</strong>
                  <span class="pill square {k.kind === 'browser' ? 'info' : 'accent'}">{k.kind === "browser" ? "Extension" : "MCP"}</span>
                  {#if k.outings}<span class="pill warn">outings</span>{/if}
                  {#if k.session}<span class="pill warn">session</span>{/if}
                </div>
                <div class="faint small">
                  Used <span title={formatDateTime(k.lastUsedAt)}>{k.lastUsedAt ? formatRelative(k.lastUsedAt) : "never"}</span>
                  · {k.ipCount} IP{k.ipCount === 1 ? "" : "s"}
                  · created <span title={formatDateTime(k.createdAt)}>{formatRelative(k.createdAt)}</span>
                </div>
                {#if k.recentUses.length > 0}
                  <div class="uses">
                    {#each k.recentUses as u, i (`${u.at}:${u.via}:${i}`)}
                      <span class="pill square neutral" title={formatDateTime(u.at)}>
                        <Icon name={u.via === "extension" ? "globe" : "terminal"} size={10} />{formatRelative(u.at)}
                      </span>
                    {/each}
                  </div>
                {/if}
              </div>
              <div class="item-acts">
                <button type="button" class="sm danger" disabled={busy !== null} onclick={() => revoke(a, k)}>
                  {@render spin(`revoke:${k.id}`, "trash")}Revoke
                </button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <div class="grid2">
      <section class="card">
        <header class="card-head">
          <h3><span class="card-title-icon"><Icon name="history" size={14} /></span>VTOP sign-ins</h3>
          <span class="faint small">Last {a.signIns.length}</span>
        </header>
        {#if a.signIns.length === 0}
          <div class="empty small-empty"><p>No sign-ins recorded.</p></div>
        {:else}
          <ul class="list">
            {#each a.signIns as s, i (`${s.at}:${s.by}:${i}`)}
              <li class="item compact">
                <span class="dot {s.ok ? 'ok' : 'danger'}"></span>
                <div class="grow item-main">
                  <div class="row nowrap">
                    <strong>{s.ok ? "Signed in" : "Failed"}</strong>
                    <span class="pill square neutral">{s.by}</span>
                  </div>
                  {#if s.reason}<div class="small mono reason">{s.reason}</div>{/if}
                </div>
                <span class="faint small num" title={formatDateTime(s.at)}>{formatRelative(s.at)}</span>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <section class="card">
        <header class="card-head">
          <h3><span class="card-title-icon"><Icon name="inbox" size={14} /></span>Feedback</h3>
          <span class="count">{a.feedbackThreads.length}</span>
        </header>
        {#if a.feedbackThreads.length === 0}
          <div class="empty small-empty"><p>No feedback from this student.</p></div>
        {:else}
          <ul class="list">
            {#each a.feedbackThreads as t (t.shortId)}
              <li>
                <a class="item fb" href={hrefFor("feedback", t.shortId)}>
                  <span class="dot {FEEDBACK_TONE[t.status]}"></span>
                  <div class="grow item-main">
                    <span class="truncate fb-title">{t.title}</span>
                    <span class="faint small"><span class="mono">{t.shortId}</span> · {t.category} · {t.messageCount} msg</span>
                  </div>
                  <span class="faint small num" title={formatDateTime(t.updatedAt)}>{formatRelative(t.updatedAt)}</span>
                </a>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    </div>
  </div>
{/if}

<PushDialog target={pushTarget} onclose={() => (pushTarget = null)} />

{#if q.data}
  {@const a = q.data}
  <Overlay
    open={pinOpen}
    variant="modal"
    width={480}
    title="Pin {a.regno} to a pack"
    subtitle="A pin wins over the account's channel until you remove it."
    icon="pin"
    tone="warn"
    onclose={() => (pinOpen = false)}
    onsubmit={() => savePin(a)}
  >
    <div class="form-grid">
      <div class="field">
        <span class="label">Channel</span>
        <Picker bind:value={pinChannel} items={PACK_CHANNELS.map((c) => ({ value: c, label: CHANNEL_LABEL[c] }))} onchange={() => (pinPick = "")} />
      </div>
      <div class="field">
        <span class="label">From history <span class="opt">Optional</span></span>
        <Picker bind:value={pinPick} mono items={pinItems} onchange={pickPinned} />
      </div>
      <div class="field">
        <label for="pin-ver">Version</label>
        <input id="pin-ver" class="mono" inputmode="numeric" bind:value={pinVersion} />
      </div>
      <div class="field span-2">
        <label for="pin-sha">Archive SHA-256</label>
        <input id="pin-sha" class="mono" spellcheck="false" aria-invalid={pinSha.trim() !== "" && !isSha256(pinShaClean)} bind:value={pinSha} />
        {#if pinSha.trim() !== "" && !isSha256(pinShaClean)}<span class="hint err">64 hex characters.</span>{/if}
      </div>
      <div class="field span-2">
        <label for="pin-note">Note <span class="opt">Optional</span></label>
        <input id="pin-note" maxlength="200" placeholder="Why this account is pinned" bind:value={pinNote} />
      </div>
    </div>
    {#if a.packPin}
      <span class="hint">Pinned now to <span class="mono">{packLabel(a.packPin.version, a.packPin.sha256)}</span> by {a.packPin.setBy} {formatRelative(a.packPin.setAt)}.</span>
    {/if}
    {#snippet footer()}
      {#if a.packPin}
        <button type="button" class="danger" disabled={busy !== null} onclick={() => clearPin(a)}>
          {@render spin("unpin", "x-circle")}Remove pin
        </button>
      {/if}
      <span class="spacer"></span>
      <button type="button" onclick={() => (pinOpen = false)}>Cancel</button>
      <button type="submit" class="primary" disabled={busy !== null || !pinValid}>
        <Icon name={busy === "pin" ? "refresh" : "pin"} size={12} class={busy === "pin" ? "spin" : ""} />Pin pack
      </button>
    {/snippet}
  </Overlay>
{/if}

<style>
  .head {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 6px 16px;
    padding: 16px;
  }
  .head-id {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .regno {
    font-size: 18px;
    letter-spacing: -0.02em;
  }
  .head-sub {
    grid-column: 1;
  }
  .head-act {
    grid-column: 2;
    grid-row: 1 / span 2;
    align-self: center;
  }
  .pack-strip {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin-top: 8px;
    padding-top: 12px;
    border-top: 1px solid var(--hairline);
  }
  .pack-strip .section-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .pack-strip .chips {
    gap: 4px;
  }
  .pack-strip .chip {
    height: 24px;
    padding: 0 8px;
  }
  .dev-pack {
    gap: 6px;
    margin-top: 3px;
  }
  .quarantine-note {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 4px;
    padding: 5px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--warn-line);
    background: var(--warn-soft);
    color: var(--warn-fg);
  }
  .rollback-note {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 4px;
    padding: 5px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--danger-line);
    background: var(--danger-soft);
    color: var(--danger-fg);
  }
  .err {
    color: var(--danger-fg);
  }
  .grid2 {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
  }
  .pad {
    padding: 4px 16px 8px;
  }
  .kv dd {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 6px;
  }
  .small-empty {
    padding: 22px 16px;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--hairline);
  }
  .list > li:last-child .item,
  .list > .item:last-child {
    border-bottom: none;
  }
  .item.compact {
    padding: 8px 16px;
  }
  .item-icon {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    flex-shrink: 0;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-2);
  }
  .item-main {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .item-main strong {
    font-weight: 500;
  }
  .item-acts {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }
  .uses {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-top: 2px;
  }
  .reason {
    color: var(--danger-fg);
    word-break: break-word;
  }
  .fb {
    color: inherit;
  }
  .fb:hover {
    text-decoration: none;
    background: var(--surface-hover);
  }
  .fb-title {
    font-weight: 500;
  }
  .push-all {
    margin-left: auto;
  }
  @media (max-width: 1100px) {
    .grid2 {
      grid-template-columns: 1fr;
    }
  }
  @media (max-width: 640px) {
    .head {
      grid-template-columns: 1fr;
    }
    .head-act {
      grid-column: 1;
      grid-row: auto;
    }
    .item {
      flex-wrap: wrap;
    }
    .item-acts {
      width: 100%;
      justify-content: flex-end;
    }
  }
</style>
