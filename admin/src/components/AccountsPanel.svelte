<script lang="ts" module>
  import type { AccountFilter, AccountPackFilter } from "../lib/types";

  const FILTER_LABEL: Record<AccountFilter, string> = {
    all: "All",
    active7d: "Active 7d",
    vault: "Vault",
    mailbox: "Mailbox",
    keys: "Keys",
    rejected: "Rejected",
  };

  const PACK_FILTER_LABEL: Record<AccountPackFilter, string> = {
    all: "All",
    stable: "Stable",
    preview: "Preview",
    dev: "Dev",
    pinned: "Pinned",
    unhealthy: "Unhealthy",
  };
</script>

<script lang="ts">
  import { Input, InputClear, InputGroup } from "@ui-sdk/svelte/input";
  import { Toggle, ToggleGroup } from "@ui-sdk/svelte/toggle";
  import { useQuery } from "../lib/convex.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import { nearEnd, PAGE_STEP } from "../lib/infinite";
  import { CHANNEL_TONE, HEALTH_LABEL, HEALTH_TONE, packLabel } from "../lib/packs";
  import { router } from "../lib/route.svelte";
  import { ACCOUNT_FILTERS, ACCOUNT_PACK_FILTERS, type AdminAccountsList } from "../lib/types";
  import AccountDetail from "./AccountDetail.svelte";
  import Icon from "./Icon.svelte";
  import PageHeader from "./PageHeader.svelte";

  interface Props {
    /** Account to open, from `#/accounts/<regno>`. */
    regno?: string | null;
  }

  let { regno = null }: Props = $props();

  let filter = $state<AccountFilter>("all");
  let packFilter = $state<AccountPackFilter>("all");
  let searchInput = $state("");
  let search = $state("");

  // A hand-off from Script Packs or the palette (a pack hash) sets the search without a debounce.
  $effect(() => {
    if (router.accountSearch === null) return;
    const handed = router.takeAccountSearch() ?? "";
    resetPaging();
    searchInput = handed;
    search = handed;
  });

  // Debounce so each keystroke doesn't open a new live subscription.
  $effect(() => {
    const next = searchInput.trim();
    const t = window.setTimeout(() => {
      if (next !== search) resetPaging();
      search = next;
    }, 220);
    return () => window.clearTimeout(t);
  });

  let limit = $state(PAGE_STEP);
  // Row count a page was last requested at, so one intersection can't bump twice.
  let requestedAt = -1;
  let rowsEl = $state<HTMLElement>();

  function resetPaging() {
    limit = PAGE_STEP;
    requestedAt = -1;
  }

  const q = useQuery<AdminAccountsList>("accounts", () => ({
    filter,
    limit,
    ...(search ? { search } : {}),
    ...(packFilter !== "all" ? { packChannel: packFilter } : {}),
  }));

  function loadMore() {
    const d = q.data;
    if (q.loading || !d?.hasMore || requestedAt === d.accounts.length) return;
    requestedAt = d.accounts.length;
    limit += PAGE_STEP;
  }

  const selected = $derived(regno?.trim().toUpperCase() || null);

  function open(next: string | null) {
    router.go("accounts", next);
  }

  function setPackFilter(v: AccountPackFilter) {
    if (v === packFilter) return;
    resetPaging();
    packFilter = v;
  }

  function setFilter(v: string | null) {
    const match = ACCOUNT_FILTERS.find((f) => f === v);
    if (match && match !== filter) {
      resetPaging();
      filter = match;
    }
  }
</script>

<PageHeader icon="users" title="Accounts" subtitle="Every student account, its phones, keys and mailbox. Secrets never leave the server.">
  {#if q.data}
    <span class="pill neutral"><span class="num">{q.data.summary.all}</span> accounts</span>
  {/if}
</PageHeader>

<div class="split" class:has-detail={selected !== null}>
  <aside class="card list-pane" aria-label="Accounts">
    <div class="list-tools">
      <InputGroup class="ui-input-group">
        <Icon name="search" size={14} />
        <Input type="search" placeholder="Search regno, semester, pack SHA or install hash" aria-label="Search accounts by regno, semester, pack SHA or install hash prefix" bind:value={searchInput} />
        <InputClear class="ui-input-clear" aria-label="Clear search"><Icon name="x" size={12} /></InputClear>
      </InputGroup>
      <ToggleGroup class="chips compact" aria-label="Filter accounts" deselectable={false} bind:value={() => [filter], (next) => setFilter(next[0] ?? null)}>
        {#each ACCOUNT_FILTERS as f (f)}
          <Toggle type="button" class="chip" value={f}>
            {FILTER_LABEL[f]}
            {#if q.data}<span class="num chip-n" class:danger={f === "rejected" && q.data.summary[f] > 0}>{q.data.summary[f]}</span>{/if}
          </Toggle>
        {/each}
      </ToggleGroup>
      <div class="chips compact pack-chips" role="group" aria-label="Filter by script pack">
        <span class="pack-chips-label"><Icon name="package" size={11} />Pack</span>
        {#each ACCOUNT_PACK_FILTERS as f (f)}
          <button type="button" class="chip" class:unhealthy={f === "unhealthy"} aria-pressed={packFilter === f} onclick={() => setPackFilter(f)}>
            {PACK_FILTER_LABEL[f]}
          </button>
        {/each}
      </div>
    </div>

    <div class="rows" bind:this={rowsEl}>
      {#if q.loading && !q.data}
        {#each [1, 2, 3, 4, 5, 6] as n (n)}<div class="skeleton row-skel"></div>{/each}
      {:else if q.error && !q.data}
        <div class="banner danger"><Icon name="alert-circle" size={14} /><span>{q.error}</span></div>
      {:else if !q.data || q.data.accounts.length === 0}
        <div class="empty">
          <span class="empty-icon"><Icon name="users" size={18} /></span>
          <strong>No accounts</strong>
          <p>{search ? "Try a different regno, semester or pack SHA." : "Nothing matches these filters."}</p>
        </div>
      {:else}
        {#each q.data.accounts as a (a.regno)}
          <button
            type="button"
            class="acc"
            class:selected={selected === a.regno}
            aria-current={selected === a.regno ? "true" : undefined}
            onclick={() => open(a.regno)}
          >
            <span class="dot {a.credentialsRejectedAt !== null ? 'danger' : a.active7d ? 'ok' : ''}"></span>
            <span class="acc-main">
              <span class="acc-line">
                <span class="mono acc-regno">{a.regno}</span>
                <span class="faint small num" title={formatDateTime(a.latestSeenAt ?? a.createdAt)}>
                  {a.latestSeenAt ? formatRelative(a.latestSeenAt) : "never seen"}
                </span>
              </span>
              <span class="acc-tags">
                <span class="tag"><Icon name="smartphone" size={10} />{a.deviceCount}</span>
                {#if a.hasVault}<span class="tag accent">vault</span>{/if}
                {#if a.hasMailbox}<span class="tag {a.mailboxConfirmed ? 'ok' : 'warn'}">mail</span>{/if}
                {#if a.keyCount > 0}<span class="tag info"><Icon name="key" size={10} />{a.keyCount}</span>{/if}
                {#if a.credentialsRejectedAt !== null}<span class="tag danger">rejected</span>{/if}
                {#if a.openFeedbackCount > 0}<span class="tag warn"><Icon name="message" size={10} />{a.openFeedbackCount}</span>{/if}
                {#if a.activePack}
                  <span class="tag mono {HEALTH_TONE[a.activePack.health] === 'ok' ? CHANNEL_TONE[a.activePack.channel] : HEALTH_TONE[a.activePack.health]}" title="{a.activePack.channel} pack · {HEALTH_LABEL[a.activePack.health]}{a.packPin ? ' · pinned' : ''}">
                    {#if a.packPin}<Icon name="pin" size={9} />{/if}{packLabel(a.activePack.version, a.activePack.sha256)}
                  </span>
                {:else if a.packPin}
                  <span class="tag mono warn" title="Pinned, not reported yet"><Icon name="pin" size={9} />{packLabel(a.packPin.version, a.packPin.sha256)}</span>
                {/if}
                {#if a.packChannel && a.packChannel !== "stable"}<span class="tag {CHANNEL_TONE[a.packChannel]}">{a.packChannel}</span>{/if}
                {#if a.semesterId}<span class="faint mono sem truncate">{a.semesterId}</span>{/if}
              </span>
            </span>
          </button>
        {/each}
        {#if q.data.hasMore}
          <div class="list-end" {@attach nearEnd(rowsEl, !q.loading, loadMore)}>
            {#if q.loading}
              <span class="faint small">Loading more…</span>
            {:else}
              <button type="button" class="link-btn small" onclick={loadMore}>Load more</button>
            {/if}
          </div>
        {:else}
          <div class="list-end faint small">
            All {q.data.accounts.length.toLocaleString()} {q.data.accounts.length === 1 ? "account" : "accounts"} loaded
          </div>
        {/if}
      {/if}
    </div>
  </aside>

  <section class="detail-pane">
    {#if selected}
      <button type="button" class="sm ghost back" onclick={() => open(null)}><Icon name="arrow-left" size={13} />All accounts</button>
      {#key selected}
        <AccountDetail regno={selected} />
      {/key}
    {:else}
      <div class="card empty fill">
        <span class="empty-icon"><Icon name="user" size={18} /></span>
        <strong>No account selected</strong>
        <p>Pick an account to see its phones, access keys, mailbox and sign-ins.</p>
      </div>
    {/if}
  </section>
</div>

<style>
  .split {
    display: grid;
    grid-template-columns: minmax(300px, 380px) minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }
  .list-pane {
    position: sticky;
    top: 16px;
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 140px);
    overflow: hidden;
  }
  .list-tools {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border-bottom: 1px solid var(--hairline);
  }
  .rows {
    overflow-y: auto;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .list-end {
    display: flex;
    justify-content: center;
    padding: 10px 0 6px;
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
  .row-skel {
    height: 52px;
  }
  .acc {
    height: auto;
    width: 100%;
    justify-content: flex-start;
    align-items: flex-start;
    gap: 10px;
    padding: 9px 10px;
    border: 1px solid transparent;
    background: transparent;
    box-shadow: none;
    text-align: left;
    white-space: normal;
  }
  .acc:hover:not(:disabled) {
    background: var(--surface-hover);
    border-color: transparent;
  }
  .acc.selected,
  .acc.selected:hover:not(:disabled) {
    background: var(--surface-2);
    border-color: var(--border);
  }
  .acc .dot {
    margin-top: 6px;
  }
  .acc-main {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
    flex: 1;
  }
  .acc-line {
    display: flex;
    justify-content: space-between;
    gap: 8px;
  }
  .acc-regno {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text);
  }
  .acc-tags {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .tag {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    height: 17px;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 10.5px;
    font-weight: 500;
    background: var(--surface-3);
    color: var(--text-2);
  }
  .tag.ok {
    background: var(--ok-soft);
    color: var(--ok-fg);
  }
  .tag.warn {
    background: var(--warn-soft);
    color: var(--warn-fg);
  }
  .tag.danger {
    background: var(--danger-soft);
    color: var(--danger-fg);
  }
  .tag.info {
    background: var(--info-soft);
    color: var(--info-fg);
  }
  .tag.accent {
    background: var(--accent-soft);
    color: var(--accent-fg);
  }
  .tag.mono {
    font-size: 10.5px;
  }
  .pack-chips {
    align-items: center;
  }
  .pack-chips-label {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin-right: 2px;
    font-size: 11px;
    color: var(--text-3);
  }
  .chip.unhealthy[aria-pressed="true"] {
    border-color: var(--danger-line);
    background: var(--danger-soft);
    color: var(--danger-fg);
  }
  .sem {
    font-size: 10.5px;
    max-width: 120px;
  }
  .detail-pane {
    min-width: 0;
  }
  .fill {
    min-height: 360px;
  }
  .back {
    display: none;
    margin-bottom: 10px;
  }
  @media (max-width: 960px) {
    .split {
      grid-template-columns: 1fr;
    }
    .list-pane {
      position: static;
      max-height: none;
    }
    .rows {
      max-height: 60vh;
    }
    .split.has-detail .list-pane {
      display: none;
    }
    .split:not(.has-detail) .detail-pane {
      display: none;
    }
    .back {
      display: inline-flex;
    }
  }
</style>
