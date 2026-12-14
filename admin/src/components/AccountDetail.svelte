<script lang="ts" module>
  import type { FeedbackStatus } from "../lib/types";

  const PUSH_OUTCOME: Record<string, string> = {
    sent: "Test push sent.",
    no_fcm_token: "This phone has no FCM token.",
    device_not_found: "That phone is no longer linked to this account.",
    token_invalid: "FCM rejected the token, so it was cleared.",
  };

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
  import { hrefFor } from "../lib/route.svelte";
  import type { AccountActionResult, AccountTestPushResult, AdminAccountDetail } from "../lib/types";
  import CopyChip from "./CopyChip.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    regno: string;
  }

  let { regno }: Props = $props();

  const q = useQuery<AdminAccountDetail | null>("accountDetail", () => ({ regno }));
  let busy = $state<string | null>(null);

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

  async function testPush(a: AdminAccountDetail, d: AdminAccountDetail["devices"][number]) {
    busy = `push:${d.deviceId}`;
    const res = await callAdmin<AccountTestPushResult>("accountTestPush", { regno: a.regno, deviceId: d.deviceId });
    busy = null;
    if (!res) return;
    const text = PUSH_OUTCOME[res.outcome] ?? `Push result: ${res.outcome}`;
    if (res.ok) toasts.ok(text);
    else toasts.err(text);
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
                </div>
              </div>
              <div class="item-acts">
                <button type="button" class="sm" disabled={busy !== null || !d.hasFcmToken} onclick={() => testPush(a, d)}>
                  {@render spin(`push:${d.deviceId}`, "bell")}Test push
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
