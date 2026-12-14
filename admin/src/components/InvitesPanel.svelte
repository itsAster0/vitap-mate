<script lang="ts">
  import { flip } from "svelte/animate";
  import { fade } from "svelte/transition";
  import { callAdmin, toasts, useQuery } from "../lib/convex.svelte";
  import { nearEnd, PAGE_STEP } from "../lib/infinite";
  import { confirmAction } from "../lib/confirm.svelte";
  import { formatDateTime, formatRelative, parseDurationToUnix } from "../lib/format";
  import { hrefFor } from "../lib/route.svelte";
  import type { AdminInvitesData } from "../lib/types";
  import DurationPicker from "./DurationPicker.svelte";
  import Icon from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import PageHeader from "./PageHeader.svelte";
  import Switch from "./Switch.svelte";

  let search = $state("");
  let lookupInput = $state("");
  let lookupTarget = $state("");
  let busy = $state<string | null>(null);

  let limit = $state(PAGE_STEP);
  // Row count a page was last requested at, so one intersection can't bump twice.
  let requestedAt = -1;
  let tableEl = $state<HTMLElement>();

  function setSearch(v: string) {
    if (v.trim() !== search.trim()) {
      limit = PAGE_STEP;
      requestedAt = -1;
    }
    search = v;
  }

  const q = useQuery<AdminInvitesData>("invites", () => ({
    limit,
    ...(search.trim() ? { search: search.trim() } : {}),
    ...(lookupTarget ? { lookupRegno: lookupTarget } : {}),
  }));

  function loadMore() {
    const d = q.data;
    if (q.loading || !d?.hasMore || requestedAt === d.invites.length) return;
    requestedAt = d.invites.length;
    limit += PAGE_STEP;
  }

  // ---------- Invite gate ----------
  let gateMsg = $state("");
  let gateDiscordUrl = $state("");
  let gateSynced = $state(false);

  $effect(() => {
    const d = q.data;
    if (d && !gateSynced) {
      gateMsg = d.flags.inviteMessage ?? "";
      gateDiscordUrl = d.flags.discordUrl ?? "";
      gateSynced = true;
    }
  });

  const gateDirty = $derived(
    !!q.data && (gateMsg !== (q.data.flags.inviteMessage ?? "") || gateDiscordUrl !== (q.data.flags.discordUrl ?? "")),
  );

  async function saveInviteGate(e: SubmitEvent) {
    e.preventDefault();
    if (!q.data) return;
    busy = "gate";
    const res = await callAdmin(
      "setInviteOnly",
      { enabled: q.data.flags.inviteOnly, message: gateMsg, discordUrl: gateDiscordUrl },
      "Invite gate saved",
    );
    if (res) gateSynced = false;
    busy = null;
  }

  async function toggleInviteOnly(enabled: boolean) {
    busy = "gate:toggle";
    await callAdmin("setInviteOnly", { enabled }, `Invite-only ${enabled ? "enabled" : "disabled"}`);
    busy = null;
  }

  // ---------- Auto-accept ----------
  let aaOpen = $state(false);
  let aaDuration = $state("24h");
  let aaCount = $state("");

  const aaState = $derived.by(() => {
    const a = q.data?.autoAccept;
    if (!a) return null;
    if (a.active) return { tone: "ok", label: "Active" } as const;
    if (a.enabled && a.expired) return { tone: "warn", label: "Expired" } as const;
    if (a.enabled && a.exhausted) return { tone: "warn", label: "Cap reached" } as const;
    return { tone: "neutral", label: "Off" } as const;
  });

  async function enableAutoAccept() {
    let expiresAt: number | null = null;
    if (aaDuration.trim()) {
      expiresAt = parseDurationToUnix(aaDuration);
      if (!expiresAt) {
        toasts.err("Duration must look like 30m, 6h, or 2d.");
        return;
      }
    }
    const count = aaCount.trim() ? Number(aaCount.trim()) : null;
    if (count !== null && (!Number.isInteger(count) || count < 1)) {
      toasts.err("Count must be a positive integer.");
      return;
    }
    busy = "aa:on";
    const res = await callAdmin(
      "setAutoAccept",
      { ...(q.data?.guildId ? { guildId: q.data.guildId } : {}), enabled: true, expiresAt, count },
      "Auto-accept enabled",
    );
    busy = null;
    if (res !== null) aaOpen = false;
  }

  async function disableAutoAccept() {
    busy = "aa:off";
    await callAdmin(
      "setAutoAccept",
      { ...(q.data?.guildId ? { guildId: q.data.guildId } : {}), enabled: false },
      "Auto-accept disabled",
    );
    busy = null;
  }

  // ---------- Requests ----------
  async function decideRequest(requestId: string, decision: "approved" | "denied", regno: string) {
    busy = `req:${requestId}`;
    await callAdmin("decideInviteRequest", { requestId, decision }, `${decision === "approved" ? "Approved" : "Denied"} ${regno}`);
    busy = null;
  }

  // ---------- Allowlist ----------
  let bulkOpen = $state(false);
  let bulkRegnos = $state("");
  let bulkNote = $state("");

  const bulkList = $derived(
    Array.from(
      new Set(
        bulkRegnos
          .split(/[\s,;]+/)
          .map((s) => s.trim().toUpperCase())
          .filter(Boolean),
      ),
    ),
  );

  function openBulk(prefill = "") {
    bulkRegnos = prefill;
    bulkNote = "";
    bulkOpen = true;
  }

  async function submitBulkAllow() {
    if (bulkList.length === 0) {
      toasts.err("Enter at least one registration number.");
      return;
    }
    busy = "allow";
    const res = (await callAdmin("allowRegnos", {
      regnos: bulkList,
      ...(bulkNote.trim() ? { note: bulkNote.trim() } : {}),
    })) as { added?: string[]; alreadyInvited?: string[] } | null;
    busy = null;
    if (res) {
      const added = res.added?.length ?? 0;
      const already = res.alreadyInvited?.length ?? 0;
      toasts.ok(`Allowed ${added} regno${added === 1 ? "" : "s"}${already ? `, ${already} already invited` : ""}`);
      bulkOpen = false;
    }
  }

  async function revoke(regno: string) {
    const ok = await confirmAction({
      title: `Revoke ${regno}?`,
      body: "Removes the invite and unlinks every phone signed in with this regno right away.",
      confirmLabel: "Revoke & unlink",
      tone: "danger",
    });
    if (!ok) return;
    busy = `revoke:${regno}`;
    await callAdmin("revokeRegno", { regno }, `Revoked ${regno}`);
    busy = null;
  }

  async function allowOne(regno: string) {
    busy = `allow:${regno}`;
    await callAdmin("allowRegnos", { regnos: [regno] }, `Invited ${regno}`);
    busy = null;
  }

  function runLookup(e: SubmitEvent) {
    e.preventDefault();
    lookupTarget = lookupInput.trim().toUpperCase();
  }

  function clearLookup() {
    lookupInput = "";
    lookupTarget = "";
  }
</script>

<PageHeader icon="ticket" title="Invites & Access" subtitle="Who can use the app and the server features.">
  <button type="button" class="primary" disabled={!q.data} onclick={() => openBulk()}>
    <Icon name="user-plus" size={14} />
    Allow regnos
  </button>
</PageHeader>

{#if q.loading && !q.data}
  <div class="stack">
    <div class="duo">
      <div class="skeleton" style="height: 210px;"></div>
      <div class="skeleton" style="height: 210px;"></div>
    </div>
    <div class="skeleton" style="height: 140px;"></div>
  </div>
{:else if q.error && !q.data}
  <div class="banner danger"><Icon name="alert-circle" size={15} /><span>{q.error}</span></div>
{:else if q.data}
  {@const data = q.data}
  <div class="stack">
    <div class="duo">
      <!-- Invite gate -->
      <form class="card gate" onsubmit={saveInviteGate}>
        <div class="card-head">
          <div>
            <h2><span class="card-title-icon"><Icon name="lock" size={15} /></span>Invite gate</h2>
            <div class="sub">Uninvited students see this screen instead of the app.</div>
          </div>
          <div class="row nowrap">
            <span class="pill {data.flags.inviteOnly ? 'warn' : 'neutral'}">{data.flags.inviteOnly ? "Gated" : "Open"}</span>
            <Switch
              checked={data.flags.inviteOnly}
              label="Invite-only"
              tone="warn"
              busy={busy === "gate:toggle"}
              onchange={toggleInviteOnly}
            />
          </div>
        </div>
        <div class="card-pad stack-sm">
          <div class="field">
            <label for="inv-url">Discord invite URL <span class="opt">Gate & Community page</span></label>
            <input id="inv-url" type="url" placeholder="https://discord.gg/…" bind:value={gateDiscordUrl} />
          </div>
          <div class="field">
            <label for="inv-msg">Gate message <span class="opt">Optional</span></label>
            <input id="inv-msg" placeholder="Default message" bind:value={gateMsg} />
          </div>
          <div class="row end gate-foot">
            {#if data.flags.serverInviteOnly}
              <span class="faint small grow"><Icon name="shield" size={12} class="inline-icon" /> Server invite-only is on too</span>
            {/if}
            {#if gateDirty}
              <button type="button" class="ghost sm" onclick={() => (gateSynced = false)}>Discard</button>
            {/if}
            <button type="submit" class="sm primary" disabled={busy === "gate" || !gateDirty}>Save</button>
          </div>
        </div>
      </form>

      <!-- Auto-accept -->
      <section class="card">
        <div class="card-head">
          <div>
            <h2><span class="card-title-icon"><Icon name="zap" size={15} /></span>Discord auto-accept</h2>
            <div class="sub">Approve Discord invite requests automatically.</div>
          </div>
          {#if aaState}
            <span class="pill {aaState.tone}">
              <span class="dot {aaState.tone === 'neutral' ? '' : aaState.tone}" class:pulse={aaState.tone === "ok"}></span>{aaState.label}
            </span>
          {/if}
        </div>
        <div class="card-pad stack-sm">
          {#if !data.guildId}
            <div class="banner warn"><Icon name="alert" size={14} /><span>No Discord server is configured, so auto-accept can't be turned on.</span></div>
          {/if}
          {#if data.autoAccept.active || data.autoAccept.enabled}
            {@const a = data.autoAccept}
            <div class="aa-stats">
              <div class="aa-stat">
                <span class="section-label">Remaining</span>
                {#if a.remaining !== null && a.limit !== null}
                  <div class="aa-num num">{a.remaining}<span class="faint"> / {a.limit}</span></div>
                  <div class="meter {a.remaining === 0 ? 'warn' : 'ok'}">
                    <span style:width="{a.limit > 0 ? Math.max(0, Math.min(100, (a.remaining / a.limit) * 100)) : 0}%"></span>
                  </div>
                {:else}
                  <div class="aa-num">Unlimited</div>
                {/if}
              </div>
              <div class="aa-stat">
                <span class="section-label">{a.expired ? "Expired" : "Expires"}</span>
                {#if a.expiresAt}
                  <div class="aa-num num" title={formatDateTime(a.expiresAt)}>{formatRelative(a.expiresAt)}</div>
                  <div class="faint small">{formatDateTime(a.expiresAt)}</div>
                {:else}
                  <div class="aa-num">Never</div>
                {/if}
              </div>
            </div>
            {#if a.enabledBy}<div class="faint small">Turned on by {a.enabledBy}</div>{/if}
          {:else}
            <p class="faint small aa-off">Requests wait in the queue below for manual review.</p>
          {/if}
          <div class="row end">
            {#if data.autoAccept.active}
              <button type="button" class="sm danger" disabled={busy === "aa:off"} onclick={disableAutoAccept}>Turn off</button>
            {/if}
            <button type="button" class="sm {data.autoAccept.active ? '' : 'primary'}" disabled={!data.guildId} onclick={() => (aaOpen = true)}>
              <Icon name="sliders" size={12} />
              {data.autoAccept.active ? "Adjust…" : "Turn on…"}
            </button>
          </div>
        </div>
      </section>
    </div>

    <!-- Pending requests -->
    <section class="card" class:attention={data.pendingRequests.length > 0}>
      <div class="card-head">
        <div>
          <h2>
            <span class="card-title-icon"><Icon name="discord" size={15} /></span>Pending Discord requests
            {#if data.pendingRequests.length > 0}<span class="count warn">{data.pendingRequests.length}</span>{/if}
          </h2>
        </div>
      </div>
      {#if data.pendingRequests.length === 0}
        <div class="empty slim">
          <Icon name="check-circle" size={18} />
          <span>No one is waiting.</span>
        </div>
      {:else}
        <ul class="reqs">
          {#each data.pendingRequests as req (req.requestId)}
            <li class="req" animate:flip={{ duration: 200 }} out:fade={{ duration: 150 }}>
              <span class="avatar">{req.discordUsername.slice(0, 1).toUpperCase()}</span>
              <div class="grow req-main">
                <div class="row nowrap">
                  <a class="regno-link req-regno" href={hrefFor("accounts", req.regno)} title="Open {req.regno} in Accounts">{req.regno}</a>
                  <span class="muted truncate">{req.discordUsername}</span>
                  <span class="mono faint small truncate req-uid">{req.discordUserId}</span>
                </div>
                {#if req.note}<div class="req-note">“{req.note}”</div>{/if}
              </div>
              <span class="faint small num req-time" title={formatDateTime(req.createdAt)}>{formatRelative(req.createdAt)}</span>
              <div class="row nowrap">
                <button type="button" class="sm danger" disabled={busy === `req:${req.requestId}`} onclick={() => decideRequest(req.requestId, "denied", req.regno)}>
                  Deny
                </button>
                <button type="button" class="sm ok" disabled={busy === `req:${req.requestId}`} onclick={() => decideRequest(req.requestId, "approved", req.regno)}>
                  <Icon name="check" size={12} />Approve
                </button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <div class="lists">
      <!-- Lookup -->
      <section class="card lookup">
        <div class="card-head">
          <h2><span class="card-title-icon"><Icon name="search" size={15} /></span>Regno lookup</h2>
        </div>
        <div class="card-pad stack-sm">
          <form class="row nowrap" onsubmit={runLookup}>
            <div class="input-icon grow">
              <Icon name="hash" size={13} />
              <input class="mono" placeholder="22BCE0001" aria-label="Registration number" bind:value={lookupInput} />
            </div>
            <button type="submit" class="primary" disabled={!lookupInput.trim()}>Check</button>
          </form>

          {#if data.lookup}
            {@const l = data.lookup}
            <div class="lk" in:fade={{ duration: 150 }}>
              <div class="row between nowrap">
                <a class="regno-link lk-regno" href={hrefFor("accounts", l.regno)} title="Open {l.regno} in Accounts">{l.regno}</a>
                <button type="button" class="ghost icon sm" aria-label="Clear lookup" onclick={clearLookup}><Icon name="x" size={13} /></button>
              </div>
              <div class="lk-chips">
                <span class="lk-chip {l.invited ? 'ok' : 'off'}">
                  <Icon name={l.invited ? "check-circle" : "x-circle"} size={13} />{l.invited ? "Invited" : "Not invited"}
                </span>
                <span class="lk-chip {l.hasAccount ? 'ok' : 'off'}">
                  <Icon name="user" size={13} />{l.hasAccount ? "Has account" : "No account"}
                </span>
                <span class="lk-chip {l.deviceCount > 0 ? 'ok' : 'off'}">
                  <Icon name="smartphone" size={13} /><span class="num">{l.deviceCount}</span> phone{l.deviceCount === 1 ? "" : "s"}
                </span>
              </div>
              {#if l.invitedAt || l.inviteNote}
                <dl class="kv">
                  {#if l.invitedAt}<dt>Invited</dt><dd>{formatDateTime(l.invitedAt)}</dd>{/if}
                  {#if l.inviteNote}<dt>Note</dt><dd title={l.inviteNote}>{l.inviteNote}</dd>{/if}
                </dl>
              {/if}
              {#if l.pendingRequest}
                <div class="banner warn">
                  <Icon name="discord" size={14} />
                  <span>Pending Discord request from <strong>{l.pendingRequest.discordUsername}</strong> · {formatRelative(l.pendingRequest.createdAt)}</span>
                </div>
              {/if}
              <div class="row end">
                {#if l.invited}
                  <button type="button" class="sm danger" disabled={busy === `revoke:${l.regno}`} onclick={() => revoke(l.regno)}>Revoke & unlink</button>
                {:else}
                  <button type="button" class="sm ok" disabled={busy === `allow:${l.regno}`} onclick={() => allowOne(l.regno)}>
                    <Icon name="user-plus" size={12} />Allow
                  </button>
                {/if}
              </div>
            </div>
          {:else if lookupTarget}
            <div class="banner danger"><Icon name="alert-circle" size={14} /><span><span class="mono">{lookupTarget}</span> isn't a valid registration number.</span></div>
          {:else}
            <p class="faint small">Check invite, account and phone status for one student.</p>
          {/if}
        </div>
      </section>

      <!-- Allowlist -->
      <section class="card allow">
        <div class="card-head">
          <h2>
            <span class="card-title-icon"><Icon name="users" size={15} /></span>Allowlist
            <span class="count">{data.totalInvites.toLocaleString()}</span>
          </h2>
          <div class="input-icon allow-search">
            <Icon name="search" size={13} />
            <input type="search" placeholder="Filter regno or note" aria-label="Filter allowlist" bind:value={() => search, setSearch} />
          </div>
        </div>
        {#if data.invites.length === 0}
          <div class="empty">
            <span class="empty-icon"><Icon name="users" size={18} /></span>
            <strong>{search.trim() ? "No matches" : "Allowlist is empty"}</strong>
            <p>{search.trim() ? "Try a different regno or note." : "Allow regnos to let students past the invite gate."}</p>
          </div>
        {:else}
          <div class="table-wrap" bind:this={tableEl}>
            <table>
              <thead>
                <tr><th>Regno</th><th>Note</th><th>Added</th><th></th></tr>
              </thead>
              <tbody>
                {#each data.invites as inv (inv.regno)}
                  <tr>
                    <td><a class="regno-link" href={hrefFor("accounts", inv.regno)} title="Open {inv.regno} in Accounts">{inv.regno}</a></td>
                    <td class="muted note-cell truncate" title={inv.note ?? undefined}>{inv.note ?? "—"}</td>
                    <td class="faint num" title={formatDateTime(inv.createdAt)}>{formatRelative(inv.createdAt)}</td>
                    <td style="text-align: right;">
                      <button type="button" class="ghost icon sm del" title="Revoke" aria-label="Revoke {inv.regno}" disabled={busy === `revoke:${inv.regno}`} onclick={() => revoke(inv.regno)}>
                        <Icon name="trash" size={13} />
                      </button>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
            {#if data.hasMore}
              <div class="table-foot faint small" {@attach nearEnd(tableEl, !q.loading, loadMore)}>
                {#if q.loading}
                  Loading more…
                {:else}
                  <button type="button" class="link-btn small" onclick={loadMore}>Load more</button>
                {/if}
              </div>
            {:else}
              <div class="table-foot faint small">Showing all {(data.matchedInvites ?? data.invites.length).toLocaleString()}</div>
            {/if}
          </div>
        {/if}
      </section>
    </div>
  </div>

  <!-- Auto-accept drawer -->
  <Overlay
    open={aaOpen}
    variant="modal"
    title={data.autoAccept.active ? "Adjust auto-accept" : "Turn on auto-accept"}
    subtitle="Discord invite requests are approved until the time or count runs out, whichever comes first."
    icon="zap"
    width={460}
    onclose={() => (aaOpen = false)}
    onsubmit={enableAutoAccept}
  >
    <div class="field">
      <span class="label">Run for</span>
      <DurationPicker id="aa-dur" label="Run for" noneLabel="No limit" presets={["2h", "6h", "24h", "3d", "7d"]} bind:value={aaDuration} />
    </div>
    <div class="field">
      <label for="aa-count">Max approvals <span class="opt">Blank = unlimited</span></label>
      <input id="aa-count" class="mono" inputmode="numeric" placeholder="Unlimited" bind:value={aaCount} />
    </div>
    {#snippet footer()}
      <button type="button" onclick={() => (aaOpen = false)}>Cancel</button>
      <button type="submit" class="primary" disabled={busy === "aa:on" || !data.guildId}>
        {data.autoAccept.active ? "Update" : "Turn on"}
      </button>
    {/snippet}
  </Overlay>

  <!-- Bulk allow drawer -->
  <Overlay
    open={bulkOpen}
    title="Allow regnos"
    subtitle="Paste registration numbers separated by commas, spaces or new lines."
    icon="user-plus"
    onclose={() => (bulkOpen = false)}
    onsubmit={submitBulkAllow}
  >
    <div class="field">
      <label for="bulk-reg">Registration numbers <span class="opt num">{bulkList.length} unique</span></label>
      <textarea id="bulk-reg" class="mono" rows="7" placeholder={"22BCE0001\n22BCE0002, 23BEC0420"} bind:value={bulkRegnos}></textarea>
    </div>
    {#if bulkList.length > 0}
      <div class="bulk-preview">
        {#each bulkList.slice(0, 60) as r (r)}
          <span class="pill square neutral mono">{r}</span>
        {/each}
        {#if bulkList.length > 60}<span class="faint small">+{bulkList.length - 60} more</span>{/if}
      </div>
    {/if}
    <div class="field">
      <label for="bulk-note">Note <span class="opt">Optional</span></label>
      <input id="bulk-note" placeholder="Beta batch 3" bind:value={bulkNote} />
    </div>
    {#snippet footer()}
      <span class="hint grow"><kbd>⌘</kbd> <kbd>↵</kbd> to allow</span>
      <button type="button" onclick={() => (bulkOpen = false)}>Cancel</button>
      <button type="submit" class="primary" disabled={busy === "allow" || bulkList.length === 0}>
        Allow {bulkList.length || ""} regno{bulkList.length === 1 ? "" : "s"}
      </button>
    {/snippet}
  </Overlay>
{/if}

<style>
  .duo {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
  }
  .lists {
    display: grid;
    grid-template-columns: minmax(280px, 360px) minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }
  @media (max-width: 960px) {
    .duo,
    .lists {
      grid-template-columns: 1fr;
    }
  }
  .gate-foot {
    padding-top: 6px;
  }
  .gate-foot :global(.inline-icon) {
    display: inline;
    vertical-align: -2px;
  }

  .aa-stats {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 1px;
    border-radius: var(--radius-sm);
    overflow: hidden;
    border: 1px solid var(--hairline);
    background: var(--hairline);
  }
  .aa-stat {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px;
    background: var(--bg-sunken);
  }
  .aa-num {
    font-size: 18px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .aa-num .faint {
    font-size: 13px;
    font-weight: 400;
  }
  .aa-off {
    padding: 14px 0;
  }

  .attention {
    border-color: var(--warn-line);
  }
  .empty.slim {
    flex-direction: row;
    padding: 18px;
    font-size: 12.5px;
  }
  .empty.slim :global(svg) {
    color: var(--ok);
  }
  .reqs {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .req {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 11px 16px;
    border-bottom: 1px solid var(--hairline);
  }
  .req:last-child {
    border-bottom: none;
  }
  .avatar {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--discord) 30%, var(--surface-3));
    border: 1px solid rgba(88, 101, 242, 0.4);
    color: #dfe2ff;
    font-weight: 600;
    font-size: 12px;
    flex-shrink: 0;
  }
  .req-main {
    min-width: 0;
  }
  .req-regno {
    font-size: 12.5px;
    font-weight: 600;
  }
  .req-uid {
    font-size: 11px;
  }
  .req-note {
    font-size: 12px;
    color: var(--text-2);
    margin-top: 2px;
    font-style: italic;
  }
  .req-time {
    white-space: nowrap;
  }
  @media (max-width: 640px) {
    .req {
      flex-wrap: wrap;
    }
    .req-uid,
    .req-time {
      display: none;
    }
  }

  .lk {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-sunken);
  }
  .lk-regno {
    font-size: 14px;
    font-weight: 600;
  }
  .lk-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .lk-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 9px;
    border-radius: 6px;
    font-size: 12px;
    font-weight: 500;
    border: 1px solid var(--border);
  }
  .lk-chip.ok {
    background: var(--ok-soft);
    border-color: var(--ok-line);
    color: var(--ok-fg);
  }
  .lk-chip.off {
    background: var(--surface-2);
    color: var(--text-3);
  }

  .allow-search {
    width: 220px;
  }
  .allow-search input {
    height: 28px;
  }
  .table-wrap {
    max-height: 480px;
    overflow: auto;
  }
  .note-cell {
    max-width: 260px;
  }
  .del:hover:not(:disabled) {
    color: var(--danger-fg);
  }
  .table-foot {
    padding: 10px 16px;
    border-top: 1px solid var(--hairline);
    text-align: center;
  }
  .link-btn {
    height: auto;
    padding: 2px 6px;
    border: none;
    background: transparent;
    box-shadow: none;
    color: var(--text-3);
  }
  .link-btn:hover:not(:disabled) {
    background: transparent;
    color: var(--text);
    text-decoration: underline;
  }

  .bulk-preview {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    max-height: 150px;
    overflow-y: auto;
    padding: 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--surface);
  }
</style>
