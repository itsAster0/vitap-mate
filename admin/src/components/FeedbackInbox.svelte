<script lang="ts" module>
  import type { IconName } from "./Icon.svelte";
  import type { FeedbackCategory, FeedbackStatus } from "../lib/types";

  type Tone = "warn" | "accent" | "info" | "ok" | "danger" | "neutral";

  const STATUS: Record<FeedbackStatus, { label: string; tone: Tone }> = {
    open: { label: "Open", tone: "warn" },
    replied: { label: "Replied", tone: "accent" },
    planned: { label: "Planned", tone: "info" },
    resolved: { label: "Resolved", tone: "ok" },
  };

  const CATEGORY: Record<FeedbackCategory, { label: string; tone: Tone; icon: IconName }> = {
    bug: { label: "Bug", tone: "danger", icon: "alert-circle" },
    feature: { label: "Feature", tone: "accent", icon: "star" },
    vtop: { label: "VTOP", tone: "info", icon: "globe" },
    other: { label: "Other", tone: "neutral", icon: "message" },
  };

  const FILTERS = ["all", "open", "replied", "planned", "resolved"] as const;
  const REPLY_STATUSES = ["replied", "planned", "resolved"] as const;

  const LOG_LEVEL = /"level"\s*:\s*"(ERROR|WARN|INFO|DEBUG|TRACE)"/i;

  function dayKey(unixSecs: number): string {
    return new Date(unixSecs * 1000).toDateString();
  }

  function dayLabel(unixSecs: number): string {
    const d = new Date(unixSecs * 1000);
    const today = new Date();
    const yesterday = new Date(today);
    yesterday.setDate(today.getDate() - 1);
    if (d.toDateString() === today.toDateString()) return "Today";
    if (d.toDateString() === yesterday.toDateString()) return "Yesterday";
    return d.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
  }

  function timeOnly(unixSecs: number): string {
    return new Date(unixSecs * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  }
</script>

<script lang="ts">
  import { tick } from "svelte";
  import { fade } from "svelte/transition";
  import { callAdmin, toasts, useQuery } from "../lib/convex.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import type { AdminFeedbackList, AdminFeedbackThread } from "../lib/types";
  import CopyChip from "./CopyChip.svelte";
  import Icon from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import PageHeader from "./PageHeader.svelte";

  type ReplyStatus = (typeof REPLY_STATUSES)[number];

  let statusFilter = $state<FeedbackStatus | "all">("open");
  let searchInput = $state("");
  let search = $state("");
  let selectedShortId = $state<string | null>(null);
  let drafts = $state<Record<string, string>>({});
  let replyStatus = $state<ReplyStatus>("replied");
  let busy = $state<string | null>(null);
  let diagOpen = $state(false);
  let logsOpen = $state(false);
  let logFilter = $state("");

  let searchEl = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLElement | null>(null);
  let transcriptEl = $state<HTMLElement | null>(null);
  let composerEl = $state<HTMLTextAreaElement | null>(null);

  // Debounce so each keystroke doesn't open a new live subscription.
  $effect(() => {
    const next = searchInput.trim();
    const t = window.setTimeout(() => (search = next), 220);
    return () => window.clearTimeout(t);
  });

  const listQ = useQuery<AdminFeedbackList>("feedbackList", () => ({
    ...(statusFilter !== "all" ? { status: statusFilter } : {}),
    ...(search ? { search } : {}),
  }));

  const threadQ = useQuery<AdminFeedbackThread | null>("feedbackThread", () =>
    selectedShortId ? { shortId: selectedShortId } : null,
  );

  const threads = $derived(listQ.data?.threads ?? []);
  const counts = $derived(listQ.data?.counts);
  const total = $derived(counts ? counts.open + counts.replied + counts.planned + counts.resolved : 0);
  const needsReply = $derived(threads.filter((t) => t.lastSender === "student" && t.status !== "resolved").length);

  $effect(() => {
    if (threads.length > 0 && !selectedShortId) selectedShortId = threads[0].shortId;
  });

  // Keep the newest message in view when switching threads or when a message arrives.
  $effect(() => {
    void selectedShortId;
    const n = threadQ.data?.messages.length ?? 0;
    if (n === 0) return;
    void tick().then(() => transcriptEl?.scrollTo({ top: transcriptEl.scrollHeight }));
  });

  function select(shortId: string) {
    if (shortId === selectedShortId) return;
    selectedShortId = shortId;
    diagOpen = false;
    logsOpen = false;
    logFilter = "";
    replyStatus = "replied";
  }

  // The open thread stays open across filter changes, like a mail client.
  function setFilter(st: FeedbackStatus | "all") {
    statusFilter = st;
  }

  const draft = $derived(selectedShortId ? (drafts[selectedShortId] ?? "") : "");

  async function sendReply() {
    const shortId = selectedShortId;
    const body = draft.trim();
    if (!shortId || !body || busy === "reply") return;
    busy = "reply";
    const res = (await callAdmin(
      "feedbackReply",
      { shortId, body, status: replyStatus },
      `Replied to ${shortId}`,
    )) as { ok?: boolean; reason?: string } | null;
    if (res?.ok) {
      drafts[shortId] = "";
      replyStatus = "replied";
    } else if (res && !res.ok) {
      toasts.err(`Could not reply: ${res.reason}`);
    }
    busy = null;
  }

  function onComposerKeydown(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void sendReply();
    }
  }

  async function setStatus(status: "open" | "planned" | "resolved") {
    if (!selectedShortId) return;
    busy = `status:${status}`;
    await callAdmin("feedbackSetStatus", { shortId: selectedShortId, status }, `${selectedShortId} marked ${status}`);
    busy = null;
  }

  function downloadLogs(shortId: string, content: string) {
    const blob = new Blob([content], { type: "application/x-ndjson" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `feedback-${shortId}-logs.jsonl`;
    a.click();
    URL.revokeObjectURL(url);
  }

  async function copyLogs(content: string) {
    try {
      await navigator.clipboard.writeText(content);
      toasts.ok("Logs copied");
    } catch {
      toasts.err("Clipboard is unavailable in this browser.");
    }
  }

  const logLines = $derived.by(() => {
    const content = threadQ.data?.logs?.content ?? "";
    if (!content) return [];
    return content
      .split("\n")
      .map((text, i) => ({ n: i + 1, text, level: (LOG_LEVEL.exec(text)?.[1] ?? "").toUpperCase() }))
      .filter((l) => l.text.trim());
  });
  const visibleLogLines = $derived.by(() => {
    const f = logFilter.trim().toLowerCase();
    return f ? logLines.filter((l) => l.text.toLowerCase().includes(f)) : logLines;
  });

  const diagSummary = $derived.by(() => {
    const d = threadQ.data?.diagnostics;
    if (!d) return [];
    return [
      d.appVersion ? `v${d.appVersion}${d.buildNumber ? ` (${d.buildNumber})` : ""}` : null,
      d.deviceModel ?? null,
      d.androidSdk ? `SDK ${d.androidSdk}` : null,
      d.route ?? null,
    ].filter((x): x is string => !!x);
  });

  // j / k move through the list, / focuses search — same guards as the App's nav keys.
  function onWindowKeydown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) return;
    if (document.querySelector("[aria-modal='true']")) return;
    if (e.key === "/") {
      e.preventDefault();
      searchEl?.focus();
    } else if ((e.key === "j" || e.key === "k") && threads.length > 0) {
      e.preventDefault();
      const i = threads.findIndex((x) => x.shortId === selectedShortId);
      const next = e.key === "j" ? Math.min(threads.length - 1, i + 1) : Math.max(0, i - 1);
      select(threads[next].shortId);
      void tick().then(() =>
        listEl?.querySelector<HTMLElement>(`[data-id="${threads[next].shortId}"]`)?.scrollIntoView({ block: "nearest" }),
      );
    } else if (e.key === "r" && selectedShortId) {
      e.preventDefault();
      composerEl?.focus();
    }
  }
</script>

<svelte:window onkeydown={onWindowKeydown} />

<PageHeader icon="inbox" title="Feedback" subtitle="Bug reports, feature requests and VTOP issues sent from the app.">
  {#if counts}
    <span class="pill {needsReply > 0 ? 'accent' : 'neutral'}">
      <span class="dot {needsReply > 0 ? 'accent' : ''}"></span>
      <span class="num">{needsReply}</span> awaiting reply
    </span>
  {/if}
  <span class="hint keys"><kbd>j</kbd><kbd>k</kbd> move · <kbd>/</kbd> search · <kbd>r</kbd> reply</span>
</PageHeader>

<div class="inbox">
  <!-- ───────── Thread list ───────── -->
  <aside class="card list-pane">
    <div class="list-head">
      <div class="input-icon">
        <Icon name="search" size={13} />
        <input
          bind:this={searchEl}
          type="search"
          placeholder="Search ID, regno or title"
          aria-label="Search feedback"
          bind:value={searchInput}
        />
      </div>
      <div class="chips filters" role="group" aria-label="Filter by status">
        {#each FILTERS as st (st)}
          <button type="button" class="chip" aria-pressed={statusFilter === st} onclick={() => setFilter(st)}>
            {#if st !== "all"}<span class="dot {STATUS[st].tone}"></span>{/if}
            {st === "all" ? "All" : STATUS[st].label}
            {#if counts}
              <span class="num chip-n">{st === "all" ? total : counts[st]}</span>
            {/if}
          </button>
        {/each}
      </div>
    </div>

    <div class="threads" bind:this={listEl}>
      {#if listQ.loading && !listQ.data}
        {#each { length: 6 }, i}
          <div class="t-skel"><div class="skeleton" style="height: 58px;"></div></div>
        {/each}
      {:else if listQ.error && !listQ.data}
        <div class="list-msg"><div class="banner danger"><Icon name="alert-circle" size={14} /><span>{listQ.error}</span></div></div>
      {:else if threads.length === 0}
        <div class="empty">
          <span class="empty-icon"><Icon name="inbox" size={18} /></span>
          <strong>{search ? "No matches" : statusFilter === "all" ? "No feedback yet" : `Nothing ${STATUS[statusFilter].label.toLowerCase()}`}</strong>
          <p>{search ? "Try a different ID, regno or title." : "New threads from the app show up here live."}</p>
        </div>
      {:else}
        {#each threads as t (t.shortId)}
          {@const awaiting = t.lastSender === "student" && t.status !== "resolved"}
          <button
            type="button"
            class="t-row"
            class:selected={selectedShortId === t.shortId}
            class:awaiting
            data-id={t.shortId}
            aria-current={selectedShortId === t.shortId ? "true" : undefined}
            onclick={() => select(t.shortId)}
          >
            <span class="t-dot dot {STATUS[t.status].tone}" title={STATUS[t.status].label}></span>
            <span class="t-main">
              <span class="t-line">
                <span class="t-title truncate">{t.title}</span>
                <span class="t-time num" title={formatDateTime(t.updatedAt)}>{formatRelative(t.updatedAt)}</span>
              </span>
              <span class="t-preview truncate">
                {#if t.lastSender === "dev"}
                  <span class="t-you">You:</span>
                {/if}
                {t.lastMessagePreview}
              </span>
              <span class="t-meta">
                <span class="mono t-id">{t.shortId}</span>
                <span class="mono faint">{t.regno}</span>
                <span class="tag {CATEGORY[t.category].tone}">{CATEGORY[t.category].label}</span>
                <span class="spacer"></span>
                {#if t.hasLogs}<span class="t-ico" title="Logs attached"><Icon name="terminal" size={11} /></span>{/if}
                {#if t.lastSender === "dev" && t.unreadForStudent}
                  <span class="t-ico" title="Student hasn't seen your reply"><Icon name="eye-off" size={11} /></span>
                {/if}
                <span class="t-ico num" title="{t.messageCount} messages"><Icon name="message" size={11} />{t.messageCount}</span>
                {#if awaiting}<span class="unread" title="Awaiting your reply"></span>{/if}
              </span>
            </span>
          </button>
        {/each}
      {/if}
    </div>
  </aside>

  <!-- ───────── Thread detail ───────── -->
  <section class="card detail-pane">
    {#if !selectedShortId}
      <div class="empty fill">
        <span class="empty-icon"><Icon name="message" size={18} /></span>
        <strong>No thread selected</strong>
        <p>Pick a thread on the left to read it and reply.</p>
      </div>
    {:else if threadQ.loading && !threadQ.data}
      <div class="d-skel">
        <div class="skeleton" style="height: 22px; width: 40%;"></div>
        <div class="skeleton" style="height: 16px; width: 65%;"></div>
        <div class="skeleton" style="height: 34px;"></div>
        <div class="skeleton" style="height: 80px; width: 70%;"></div>
        <div class="skeleton" style="height: 60px; width: 55%; align-self: flex-end;"></div>
      </div>
    {:else if !threadQ.data}
      <div class="empty fill">
        <span class="empty-icon"><Icon name="x-circle" size={18} /></span>
        <strong>Thread not found</strong>
        <p><span class="mono">{selectedShortId}</span> may have been deleted.</p>
      </div>
    {:else}
      {@const thread = threadQ.data}
      {@const cat = CATEGORY[thread.category]}
      <header class="d-head">
        <div class="d-top">
          <div class="row d-ids">
            <CopyChip value={thread.shortId} title="Copy thread ID" />
            <CopyChip value={thread.regno} label="regno" title="Copy registration number" />
            <span class="pill {STATUS[thread.status].tone}"><span class="dot {STATUS[thread.status].tone}"></span>{STATUS[thread.status].label}</span>
            <span class="pill square {cat.tone}"><Icon name={cat.icon} size={11} />{cat.label}</span>
          </div>
          <div class="seg" role="group" aria-label="Set status">
            <button
              type="button"
              aria-pressed={thread.status === "open"}
              disabled={busy !== null || thread.status === "open"}
              onclick={() => setStatus("open")}
            >
              <Icon name="refresh" size={12} />Reopen
            </button>
            <button
              type="button"
              aria-pressed={thread.status === "planned"}
              disabled={busy !== null || thread.status === "planned"}
              onclick={() => setStatus("planned")}
            >
              <Icon name="flag" size={12} />Planned
            </button>
            <button
              type="button"
              class="seg-ok"
              aria-pressed={thread.status === "resolved"}
              disabled={busy !== null || thread.status === "resolved"}
              onclick={() => setStatus("resolved")}
            >
              <Icon name="check" size={12} />Resolve
            </button>
          </div>
        </div>
        <h2 class="d-title">{thread.title}</h2>
        <div class="d-sub faint small num">
          Opened <span title={formatDateTime(thread.createdAt)}>{formatRelative(thread.createdAt)}</span>
          · Updated <span title={formatDateTime(thread.updatedAt)}>{formatRelative(thread.updatedAt)}</span>
          · {thread.messages.length} message{thread.messages.length === 1 ? "" : "s"}
          {#if thread.unreadForStudent}· <span class="muted">unseen by student</span>{/if}
        </div>
      </header>

      {#if thread.diagnostics || thread.logs}
        <div class="diag" class:open={diagOpen}>
          <div class="diag-bar">
            {#if thread.diagnostics}
              <button type="button" class="diag-toggle" aria-expanded={diagOpen} onclick={() => (diagOpen = !diagOpen)}>
                <Icon name="chevron-right" size={13} class="diag-chev" />
                <Icon name="cpu" size={13} />
                <span class="diag-label">Diagnostics</span>
                <span class="mono diag-sum truncate">{diagSummary.join(" · ") || "—"}</span>
              </button>
            {:else}
              <span class="diag-toggle static faint small"><Icon name="cpu" size={13} />No diagnostics</span>
            {/if}
            {#if thread.logs}
              <button type="button" class="sm" onclick={() => (logsOpen = true)}>
                <Icon name="terminal" size={12} />Logs
                <span class="count">{logLines.length}</span>
              </button>
            {:else if thread.hasLogs}
              <span class="faint small" title="Logs were attached but have expired">Logs expired</span>
            {/if}
          </div>
          {#if diagOpen && thread.diagnostics}
            {@const d = thread.diagnostics}
            <div class="diag-grid" transition:fade={{ duration: 120 }}>
              {#each [["App version", d.appVersion ? `v${d.appVersion}` : null], ["Build", d.buildNumber], ["Channel", d.channel], ["Device", d.deviceModel], ["Android SDK", d.androidSdk], ["Route", d.route], ["Screen", d.screen]] as [k, v] (k)}
                <div class="diag-cell">
                  <span class="section-label">{k}</span>
                  <span class="mono" class:faint={v == null}>{v ?? "—"}</span>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/if}

      <div class="transcript" bind:this={transcriptEl}>
        {#each thread.messages as msg, i (msg.id)}
          {@const prev = i > 0 ? thread.messages[i - 1] : null}
          {@const newDay = !prev || dayKey(msg.createdAt) !== dayKey(prev.createdAt)}
          {@const grouped = !!prev && !newDay && prev.sender === msg.sender && msg.createdAt - prev.createdAt < 600}
          {#if newDay}
            <div class="day"><span>{dayLabel(msg.createdAt)}</span></div>
          {/if}
          <div class="msg {msg.sender}" class:grouped>
            {#if msg.sender === "student"}
              <span class="avatar" class:hidden={grouped}>{thread.regno.slice(0, 2)}</span>
            {/if}
            <div class="msg-col">
              {#if !grouped}
                <div class="msg-meta">
                  <strong>{msg.sender === "dev" ? "You" : thread.regno}</strong>
                  <span class="faint num" title={formatDateTime(msg.createdAt)}>{timeOnly(msg.createdAt)}</span>
                </div>
              {/if}
              <div class="bubble">{msg.body}</div>
            </div>
          </div>
        {/each}
      </div>

      <form
        class="composer"
        onsubmit={(e) => {
          e.preventDefault();
          void sendReply();
        }}
      >
        <textarea
          bind:this={composerEl}
          rows="3"
          placeholder="Reply to {thread.regno} — sent as a push notification and mirrored to the Discord card"
          aria-label="Reply"
          value={draft}
          oninput={(e) => (drafts[thread.shortId] = e.currentTarget.value)}
          onkeydown={onComposerKeydown}
        ></textarea>
        <div class="composer-foot">
          <span class="faint small">Then mark</span>
          <div class="seg" role="group" aria-label="Status after reply">
            {#each REPLY_STATUSES as s (s)}
              <button type="button" aria-pressed={replyStatus === s} onclick={() => (replyStatus = s)}>
                <span class="dot {STATUS[s].tone}"></span>{STATUS[s].label}
              </button>
            {/each}
          </div>
          <span class="spacer"></span>
          <span class="hint"><kbd>⌘</kbd> <kbd>↵</kbd></span>
          <button type="submit" class="primary" disabled={busy === "reply" || !draft.trim()}>
            <Icon name={busy === "reply" ? "refresh" : "send"} size={13} class={busy === "reply" ? "spin" : ""} />
            {busy === "reply" ? "Sending…" : "Send reply"}
          </button>
        </div>
      </form>

      {#if thread.logs}
        {@const logs = thread.logs}
        <Overlay
          open={logsOpen}
          title="App logs · {thread.shortId}"
          subtitle="{logLines.length} lines · expires {formatRelative(logs.expiresAt)}"
          icon="terminal"
          width={760}
          onclose={() => (logsOpen = false)}
        >
          <div class="row nowrap">
            <div class="input-icon grow">
              <Icon name="filter" size={13} />
              <input type="search" placeholder="Filter lines" aria-label="Filter log lines" bind:value={logFilter} data-autofocus />
            </div>
            <button type="button" onclick={() => copyLogs(logs.content)}><Icon name="copy" size={13} />Copy</button>
            <button type="button" onclick={() => downloadLogs(thread.shortId, logs.content)}><Icon name="download" size={13} />.jsonl</button>
          </div>
          <div class="log-view mono">
            {#each visibleLogLines as l (l.n)}
              <div class="log-line lv-{l.level.toLowerCase() || 'none'}"><span class="log-n num">{l.n}</span><span class="log-t">{l.text}</span></div>
            {:else}
              <div class="faint small log-empty">No lines match “{logFilter}”.</div>
            {/each}
          </div>
          {#snippet footer()}
            <span class="hint grow">{visibleLogLines.length} of {logLines.length} lines</span>
            <button type="button" onclick={() => (logsOpen = false)}>Close</button>
          {/snippet}
        </Overlay>
      {/if}
    {/if}
  </section>
</div>

<style>
  .keys {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .keys kbd + kbd {
    margin-left: 1px;
  }
  @media (max-width: 960px) {
    .keys {
      display: none;
    }
  }

  .inbox {
    display: grid;
    grid-template-columns: minmax(300px, 380px) minmax(0, 1fr);
    gap: 16px;
    height: max(560px, calc(100vh - 170px));
  }
  @media (max-width: 960px) {
    .inbox {
      grid-template-columns: 1fr;
      height: auto;
    }
    .list-pane {
      max-height: 420px;
    }
    .detail-pane {
      min-height: 640px;
    }
  }

  /* ---------- List ---------- */
  .list-pane,
  .detail-pane {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden;
  }
  .list-head {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border-bottom: 1px solid var(--hairline);
  }
  .filters {
    gap: 4px;
  }
  .filters .chip {
    height: 24px;
    padding: 0 8px;
    gap: 5px;
    font-size: 11.5px;
  }
  .filters .dot {
    width: 6px;
    height: 6px;
    box-shadow: none;
  }
  .chip-n {
    color: var(--text-3);
    font-size: 11px;
  }
  .chip[aria-pressed="true"] .chip-n {
    color: var(--accent-fg);
    opacity: 0.8;
  }
  .threads {
    flex: 1;
    overflow-y: auto;
    min-height: 0;
  }
  .t-skel {
    padding: 8px 12px;
  }
  .list-msg {
    padding: 12px;
  }

  .t-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    width: 100%;
    height: auto;
    padding: 11px 12px 11px 14px;
    border: none;
    border-bottom: 1px solid var(--hairline);
    border-radius: 0;
    background: transparent;
    box-shadow: none;
    text-align: left;
    white-space: normal;
    font-weight: 400;
    position: relative;
  }
  .t-row:hover:not(:disabled) {
    background: var(--surface-hover);
    border-color: var(--hairline);
  }
  .t-row:active:not(:disabled) {
    transform: none;
  }
  .t-row.selected,
  .t-row.selected:hover:not(:disabled) {
    background: var(--accent-soft);
  }
  .t-row.selected::before {
    content: "";
    position: absolute;
    left: 0;
    top: 8px;
    bottom: 8px;
    width: 2px;
    border-radius: 0 2px 2px 0;
    background: var(--accent);
  }
  .t-dot {
    margin-top: 6px;
    width: 6px;
    height: 6px;
  }
  .t-main {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    flex: 1;
  }
  .t-line {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .t-title {
    flex: 1;
    font-size: 13px;
    color: var(--text-2);
    font-weight: 500;
  }
  .t-row.awaiting .t-title {
    color: var(--text);
    font-weight: 600;
  }
  .t-time {
    font-size: 11px;
    color: var(--text-3);
    white-space: nowrap;
  }
  .t-preview {
    display: block;
    font-size: 12px;
    color: var(--text-3);
  }
  .t-row.awaiting .t-preview {
    color: var(--text-2);
  }
  .t-you {
    color: var(--text-2);
    font-weight: 500;
  }
  .t-meta {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-top: 2px;
    font-size: 11px;
    min-width: 0;
  }
  .t-meta .mono {
    font-size: 11px;
  }
  .t-id {
    color: var(--text-2);
  }
  .t-ico {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--text-3);
  }
  .unread {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .tag {
    display: inline-flex;
    align-items: center;
    height: 16px;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 10.5px;
    font-weight: 500;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-2);
  }
  .tag.danger {
    background: var(--danger-soft);
    border-color: var(--danger-line);
    color: var(--danger-fg);
  }
  .tag.accent {
    background: var(--accent-soft);
    border-color: var(--accent-line);
    color: var(--accent-fg);
  }
  .tag.info {
    background: var(--info-soft);
    border-color: var(--info-line);
    color: var(--info-fg);
  }

  /* ---------- Detail ---------- */
  .empty.fill {
    flex: 1;
  }
  .d-skel {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 20px;
  }
  .d-head {
    padding: 14px 18px 14px;
    border-bottom: 1px solid var(--hairline);
  }
  .d-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .d-ids {
    gap: 6px;
  }
  .d-title {
    margin-top: 10px;
    font-size: 16px;
    line-height: 1.35;
    letter-spacing: -0.015em;
  }
  .d-sub {
    margin-top: 3px;
  }
  .seg > button {
    gap: 5px;
  }
  .seg > button:disabled {
    opacity: 1;
    cursor: default;
  }
  .seg > button:disabled:not([aria-pressed="true"]) {
    opacity: 0.45;
  }
  .seg > button.seg-ok[aria-pressed="true"] {
    background: var(--ok-soft);
    border-color: var(--ok-line);
    color: var(--ok-fg);
  }
  .seg .dot {
    width: 6px;
    height: 6px;
    box-shadow: none;
  }

  .diag {
    border-bottom: 1px solid var(--hairline);
    background: var(--bg-sunken);
  }
  .diag-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 12px 6px 8px;
    min-height: 40px;
  }
  .diag-toggle {
    flex: 1;
    min-width: 0;
    justify-content: flex-start;
    gap: 7px;
    height: 28px;
    padding: 0 8px;
    background: transparent;
    border-color: transparent;
    box-shadow: none;
    color: var(--text-2);
    font-size: 12px;
  }
  .diag-toggle:hover:not(:disabled) {
    background: var(--surface-2);
    border-color: transparent;
  }
  .diag-toggle.static {
    display: inline-flex;
    align-items: center;
  }
  .diag-toggle :global(.diag-chev) {
    color: var(--text-3);
    transition: transform 0.15s var(--ease-out);
  }
  .diag.open .diag-toggle :global(.diag-chev) {
    transform: rotate(90deg);
  }
  .diag-label {
    font-weight: 500;
    color: var(--text);
  }
  .diag-sum {
    color: var(--text-3);
    font-size: 11.5px;
  }
  .diag-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
    gap: 1px;
    margin: 0 12px 12px;
    border: 1px solid var(--hairline);
    border-radius: var(--radius-sm);
    overflow: hidden;
    background: var(--hairline);
  }
  .diag-cell {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 8px 10px;
    background: var(--surface);
    min-width: 0;
  }
  .diag-cell .section-label {
    font-size: 10px;
  }
  .diag-cell .mono {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .transcript {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 18px 18px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .day {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 12px 0 8px;
    color: var(--text-3);
    font-size: 11px;
    font-weight: 500;
  }
  .day::before,
  .day::after {
    content: "";
    flex: 1;
    height: 1px;
    background: var(--hairline);
  }
  .msg {
    display: flex;
    gap: 10px;
    max-width: 82%;
    margin-top: 10px;
  }
  .msg.grouped {
    margin-top: 0;
  }
  .msg.student {
    align-self: flex-start;
  }
  .msg.dev {
    align-self: flex-end;
    flex-direction: row-reverse;
  }
  .msg-col {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .msg.dev .msg-col {
    align-items: flex-end;
  }
  .msg-meta {
    display: flex;
    align-items: baseline;
    gap: 8px;
    font-size: 11.5px;
    padding: 0 2px;
  }
  .msg-meta strong {
    font-weight: 600;
    color: var(--text-2);
  }
  .msg.student .msg-meta strong {
    font-family: var(--mono);
    font-size: 11.5px;
  }
  .avatar {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    margin-top: 2px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--surface-3);
    border: 1px solid var(--border);
    color: var(--text-2);
    font-family: var(--mono);
    font-size: 10.5px;
    font-weight: 600;
  }
  .avatar.hidden {
    visibility: hidden;
    height: 0;
  }
  .bubble {
    padding: 9px 12px;
    border-radius: 12px;
    font-size: 13px;
    line-height: 1.55;
    white-space: pre-wrap;
    word-break: break-word;
    margin-top: 2px;
  }
  .msg.student .bubble {
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-top-left-radius: 4px;
  }
  .msg.student.grouped .bubble {
    border-top-left-radius: 12px;
  }
  .msg.dev .bubble {
    background: linear-gradient(180deg, rgba(124, 114, 255, 0.2), rgba(124, 114, 255, 0.13));
    border: 1px solid var(--accent-line);
    color: #e6e4ff;
    border-top-right-radius: 4px;
  }
  .msg.dev.grouped .bubble {
    border-top-right-radius: 12px;
  }

  .composer {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-top: 1px solid var(--hairline);
    background: var(--surface);
  }
  .composer textarea {
    min-height: 72px;
    max-height: 240px;
    background: var(--bg-sunken);
    border-radius: var(--radius);
    padding: 10px 12px;
    line-height: 1.5;
  }
  .composer-foot {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  /* ---------- Logs ---------- */
  .log-view {
    flex: 1;
    min-height: 240px;
    overflow: auto;
    padding: 6px 0;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-sunken);
    font-size: 11.5px;
    line-height: 1.6;
  }
  .log-line {
    display: flex;
    gap: 12px;
    padding: 0 12px 0 0;
    border-left: 2px solid transparent;
  }
  .log-line:hover {
    background: rgba(255, 255, 255, 0.025);
  }
  .log-n {
    flex-shrink: 0;
    width: 44px;
    text-align: right;
    color: var(--text-3);
    user-select: none;
    opacity: 0.7;
  }
  .log-t {
    white-space: pre-wrap;
    word-break: break-all;
    color: var(--text-2);
  }
  .lv-error {
    border-left-color: var(--danger);
    background: rgba(240, 86, 92, 0.05);
  }
  .lv-error .log-t {
    color: var(--danger-fg);
  }
  .lv-warn {
    border-left-color: var(--warn);
  }
  .lv-warn .log-t {
    color: var(--warn-fg);
  }
  .lv-debug .log-t,
  .lv-trace .log-t {
    color: var(--text-3);
  }
  .log-empty {
    padding: 12px;
  }
</style>
