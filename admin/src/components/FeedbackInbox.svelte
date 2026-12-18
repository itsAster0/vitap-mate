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
  const SET_STATUSES = ["open", "planned", "resolved"] as const;

  const LOG_LEVEL = /"level"\s*:\s*"(ERROR|WARN|INFO|DEBUG|TRACE)"/i;

  const TEMPLATES: Array<{ id: string; label: string; text: string }> = [
    {
      id: "vtop-down",
      label: "VTOP is currently down",
      text: "VTOP itself is down right now, so the app can't load anything new. Pages you've already opened still work, and everything comes back once VIT-AP brings VTOP back up.",
    },
    {
      id: "fixed-next",
      label: "Fixed in next release",
      text: "Thanks for reporting this! It's fixed, and the fix ships in the next update.",
    },
    {
      id: "logs",
      label: "Please attach logs & steps",
      text: "Could you send this again from the app with logs attached, and list the steps that lead to the problem? That helps us find it quickly.",
    },
    {
      id: "details",
      label: "Needs more details",
      text: "Thanks! Could you share a bit more: which screen you were on, what you expected, and what happened instead?",
    },
    {
      id: "planned",
      label: "Planned for a future update",
      text: "Good idea, thanks! It's on the list for a future update.",
    },
  ];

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
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { Menu, MenuContent, MenuGroup, MenuGroupLabel, MenuItem, MenuItemIcon, MenuTrigger } from "@ui-sdk/svelte/menu";
  import { Toggle, ToggleGroup } from "@ui-sdk/svelte/toggle";
  import { tick } from "svelte";
  import { routeToScope } from "../lib/clientConfig";
  import { callAdmin, toasts, useQuery } from "../lib/convex.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import { HEALTH_LABEL, HEALTH_TONE, shortSha } from "../lib/packs";
  import { hrefFor, router } from "../lib/route.svelte";
  import type { AdminFeedbackList, AdminFeedbackThread, FeedbackDiagnostics } from "../lib/types";
  import CopyChip from "./CopyChip.svelte";
  import Icon from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import PageHeader from "./PageHeader.svelte";

  type ReplyStatus = (typeof REPLY_STATUSES)[number];

  interface Props {
    /** Thread to open, from `#/feedback/<shortId>`. */
    shortId?: string | null;
  }

  let { shortId: targetShortId = null }: Props = $props();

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

  type ListThread = AdminFeedbackList["threads"][number];
  const clusterKey = (t: ListThread) => (t.diagnostics ? `${t.diagnostics.buildCode}|${t.diagnostics.route || "—"}` : null);
  const clusterable = (t: ListThread) => t.status === "open" && (t.category === "bug" || t.category === "vtop");

  let cluster = $state<string | null>(null);

  const allThreads = $derived(listQ.data?.threads ?? []);
  // Two or more open bug/VTOP reports from one build and screen usually share a cause.
  const clusters = $derived.by(() => {
    const groups = new Map<string, { key: string; build: number; route: string; count: number }>();
    for (const t of allThreads) {
      const key = clusterKey(t);
      if (!key || !t.diagnostics || !clusterable(t)) continue;
      const g = groups.get(key) ?? { key, build: t.diagnostics.buildCode, route: t.diagnostics.route || "—", count: 0 };
      g.count++;
      groups.set(key, g);
    }
    return [...groups.values()].filter((g) => g.count > 1).sort((a, b) => b.count - a.count || b.build - a.build).slice(0, 8);
  });
  const threads = $derived(cluster ? allThreads.filter((t) => clusterable(t) && clusterKey(t) === cluster) : allThreads);

  $effect(() => {
    if (cluster && !clusters.some((c) => c.key === cluster)) cluster = null;
  });
  const counts = $derived(listQ.data?.counts);
  const total = $derived(counts ? counts.open + counts.replied + counts.planned + counts.resolved : 0);
  const needsReply = $derived(threads.filter((t) => t.lastSender === "student" && t.status !== "resolved").length);

  $effect(() => {
    const target = targetShortId?.trim().toUpperCase();
    if (target && target !== selectedShortId) select(target, false);
  });

  $effect(() => {
    if (threads.length > 0 && !selectedShortId && !targetShortId) selectedShortId = threads[0].shortId;
  });

  // Keep the newest message in view when switching threads or when a message arrives.
  $effect(() => {
    void selectedShortId;
    const n = threadQ.data?.messages.length ?? 0;
    if (n === 0) return;
    void tick().then(() => transcriptEl?.scrollTo({ top: transcriptEl.scrollHeight }));
  });

  function select(shortId: string, updateHash = true) {
    if (shortId === selectedShortId) return;
    selectedShortId = shortId;
    if (updateHash) router.go("feedback", shortId);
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

  function insertTemplate(id: string) {
    const tpl = TEMPLATES.find((x) => x.id === id);
    const shortId = selectedShortId;
    if (!tpl || !shortId) return;
    const current = (drafts[shortId] ?? "").trimEnd();
    drafts[shortId] = current ? `${current}\n\n${tpl.text}` : tpl.text;
    void tick().then(() => {
      composerEl?.focus();
      composerEl?.setSelectionRange(composerEl.value.length, composerEl.value.length);
    });
  }

  /** `stable · v12 · ab12cd34 · Confirmed`, from whichever pack fields the phone sent. */
  function packSummary(d: FeedbackDiagnostics | null | undefined): string | null {
    if (!d || (d.packVersion == null && !d.packSha256)) return null;
    return [
      d.packChannel,
      d.packVersion != null ? `v${d.packVersion}` : null,
      d.packSha256 ? shortSha(d.packSha256) : null,
      d.packHealth ? HEALTH_LABEL[d.packHealth] : null,
    ]
      .filter(Boolean)
      .join(" · ");
  }

  function escalate(kind: string, thread: AdminFeedbackThread) {
    const d = thread.diagnostics;
    const scope = routeToScope(d?.route);
    // `belowBuild` is exclusive, so +1 keeps the reporter's build in range.
    const belowBuild = d?.buildCode ? d.buildCode + 1 : null;
    const source = `feedback ${thread.shortId}`;
    if (kind === "notice") {
      router.handoff({
        kind: "notice",
        source,
        severity: thread.category === "bug" || thread.category === "vtop" ? "warning" : "info",
        title: thread.title,
        shortMessage: scope && d?.route
          ? `We know about a problem with ${d.route.charAt(0).toUpperCase()}${d.route.slice(1)} and are working on a fix.`
          : "We know about this problem and are working on a fix.",
        belowBuild,
        scopes: scope ? [scope] : [],
      });
    } else if (kind === "pause") {
      router.handoff({
        kind: "killSwitch",
        source,
        scope: scope ?? (thread.category === "vtop" ? "vtop_all" : ""),
        belowBuild,
        // Like `belowBuild`, +1 keeps the reporter's pack paused; a fixed pack above it resumes.
        ...(d?.packVersion != null ? { belowPack: d.packVersion + 1 } : {}),
        ...(d?.packChannel ? { channel: d.packChannel } : {}),
        title: thread.title,
        message: "",
      });
    }
  }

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
      d.appVersion ? `v${d.appVersion} (${d.buildCode})` : String(d.buildCode),
      packSummary(d) ? `pack ${packSummary(d)}` : null,
      [d.platform, d.osVersion].filter(Boolean).join(" ") || null,
      d.route || null,
    ].filter((x): x is string => !!x);
  });

  // j / k move through the list, / focuses search — same guards as the App's nav keys.
  function onWindowKeydown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) return;
    if (document.querySelector("[aria-modal='true'], dialog[open]")) return;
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
      <ToggleGroup
        class="chips compact fb-filters"
        aria-label="Filter by status"
        deselectable={false}
        bind:value={() => [statusFilter], (next) => setFilter(FILTERS.find((f) => f === next[0]) ?? statusFilter)}
      >
        {#each FILTERS as st (st)}
          <Toggle type="button" class="chip" value={st}>
            {#if st !== "all"}<span class="dot {STATUS[st].tone}"></span>{/if}
            {st === "all" ? "All" : STATUS[st].label}
            {#if counts}
              <span class="num chip-n">{st === "all" ? total : counts[st]}</span>
            {/if}
          </Toggle>
        {/each}
      </ToggleGroup>
    </div>

    {#if clusters.length > 0}
      <div class="clusters">
        <span class="section-label cl-label"><Icon name="layers" size={11} />Repeats</span>
        <ToggleGroup class="chips cl-chips" aria-label="Filter by open bug cluster" bind:value={() => (cluster ? [cluster] : []), (next) => (cluster = next[0] ?? null)}>
          {#each clusters as c (c.key)}
            <Toggle type="button" class="chip cl-chip" value={c.key} title="{c.count} open bug/VTOP reports from build {c.build} on {c.route}">
              <span class="mono">{c.build}</span><span class="faint">·</span><span class="truncate cl-route">{c.route}</span><span class="count danger">{c.count}</span>
            </Toggle>
          {/each}
        </ToggleGroup>
        {#if cluster}
          <button type="button" class="ghost sm cl-clear" onclick={() => (cluster = null)}><Icon name="x" size={11} />Clear</button>
        {/if}
      </div>
    {/if}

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
            <a class="acct-link" href={hrefFor("accounts", thread.regno)} title="Open {thread.regno} in Accounts">
              <Icon name="user" size={12} />Account
            </a>
            <span class="pill {STATUS[thread.status].tone}"><span class="dot {STATUS[thread.status].tone}"></span>{STATUS[thread.status].label}</span>
            <span class="pill square {cat.tone}"><Icon name={cat.icon} size={11} />{cat.label}</span>
          </div>
          <div class="row nowrap d-actions">
          <Menu onAction={(value) => escalate(value, thread)}>
            <MenuTrigger type="button" class="sm esc-trigger"><Icon name="zap" size={12} />Escalate<Icon name="chevron-down" size={12} /></MenuTrigger>
            <MenuContent class="ui-select-content esc-menu" sideOffset={4} align="end">
              <MenuGroup>
                <MenuGroupLabel class="ui-select-group-label">
                  Prefill from {thread.diagnostics ? `build ${thread.diagnostics.buildCode}${thread.diagnostics.route ? ` · ${thread.diagnostics.route}` : ""}` : "this thread"}
                </MenuGroupLabel>
                <MenuItem class="ui-select-item" value="notice">
                  <MenuItemIcon><Icon name="megaphone" size={13} /></MenuItemIcon>Create notice
                </MenuItem>
                <MenuItem class="ui-select-item" value="pause">
                  <MenuItemIcon><Icon name="power" size={13} /></MenuItemIcon>Pause scope
                </MenuItem>
              </MenuGroup>
            </MenuContent>
          </Menu>
          <ToggleGroup
            class="seg fb-status"
            aria-label="Set status"
            deselectable={false}
            disabled={busy !== null}
            value={[thread.status]}
            onValueChange={(next, details) => {
              details.cancel();
              const status = SET_STATUSES.find((st) => st === next[0]);
              if (status) setStatus(status);
            }}
          >
            <Toggle type="button" value="open"><Icon name="refresh" size={12} />Reopen</Toggle>
            <Toggle type="button" value="planned"><Icon name="flag" size={12} />Planned</Toggle>
            <Toggle type="button" class="seg-ok" value="resolved"><Icon name="check" size={12} />Resolve</Toggle>
          </ToggleGroup>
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
        <Collapsible class="diag" bind:open={diagOpen}>
          <div class="diag-bar">
            {#if thread.diagnostics}
              <CollapsibleTrigger type="button" class="diag-toggle">
                <Icon name="chevron-right" size={13} class="diag-chev" />
                <Icon name="cpu" size={13} />
                <span class="diag-label">Diagnostics</span>
                <span class="mono diag-sum truncate">{diagSummary.join(" · ") || "—"}</span>
              </CollapsibleTrigger>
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
          {#if thread.diagnostics}
            {@const d = thread.diagnostics}
            <CollapsiblePanel class="diag-panel">
              <div class="diag-grid">
                {#each [["App version", d.appVersion ? `v${d.appVersion}` : null], ["Build", d.buildCode], ["Platform", d.platform], ["OS version", d.osVersion], ["Route", d.route]] as [k, v] (k)}
                  <div class="diag-cell">
                    <span class="section-label">{k}</span>
                    <span class="mono" class:faint={v == null}>{v ?? "—"}</span>
                  </div>
                {/each}
              </div>
              {#if d.packVersion != null || d.packSha256}
                <div class="diag-pack">
                  <span class="section-label">Script pack</span>
                  {#if d.packChannel}<span class="pill square neutral">{d.packChannel}</span>{/if}
                  {#if d.packSha256}
                    <CopyChip value={d.packSha256} display="{d.packVersion != null ? `v${d.packVersion} · ` : ''}{shortSha(d.packSha256)}" title="Copy pack SHA-256" />
                  {:else if d.packVersion != null}
                    <span class="mono">v{d.packVersion}</span>
                  {/if}
                  {#if d.packHealth}<span class="pill {HEALTH_TONE[d.packHealth]}">{HEALTH_LABEL[d.packHealth]}</span>{/if}
                  {#if d.packSha256}
                    <button type="button" class="sm ghost" onclick={() => router.searchAccounts(d.packSha256!.slice(0, 12))}>
                      <Icon name="users" size={12} />Accounts on this pack
                    </button>
                  {/if}
                </div>
              {/if}
            </CollapsiblePanel>
          {/if}
        </Collapsible>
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
                  {#if msg.sender === "dev"}
                    <strong>You</strong>
                  {:else}
                    <a class="regno-link author" href={hrefFor("accounts", thread.regno)}>{thread.regno}</a>
                  {/if}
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
          <Menu onAction={insertTemplate}>
            <MenuTrigger type="button" class="sm ghost tpl-trigger"><Icon name="file" size={12} />Templates</MenuTrigger>
            <MenuContent class="ui-select-content tpl-menu" side="top" align="start" sideOffset={6}>
              <MenuGroup>
                <MenuGroupLabel class="ui-select-group-label">Insert a canned reply</MenuGroupLabel>
                {#each TEMPLATES as t (t.id)}
                  <MenuItem class="ui-select-item tpl-item" value={t.id} label={t.label}>
                    <span class="tpl-label">{t.label}</span>
                    <span class="tpl-text">{t.text}</span>
                  </MenuItem>
                {/each}
              </MenuGroup>
            </MenuContent>
          </Menu>
          <span class="faint small">Then mark</span>
          <ToggleGroup
            class="seg fb-reply"
            aria-label="Status after reply"
            deselectable={false}
            bind:value={() => [replyStatus], (next) => (replyStatus = REPLY_STATUSES.find((st) => st === next[0]) ?? replyStatus)}
          >
            {#each REPLY_STATUSES as s (s)}
              <Toggle type="button" value={s}><span class="dot {STATUS[s].tone}"></span>{STATUS[s].label}</Toggle>
            {/each}
          </ToggleGroup>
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
  :global(.fb-filters) .dot {
    width: 6px;
    height: 6px;
    box-shadow: none;
  }
  .clusters {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--hairline);
    background: var(--bg-sunken);
  }
  .cl-label {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  :global(.cl-chips) {
    min-width: 0;
  }
  :global(.cl-chip) {
    height: 24px;
    gap: 5px;
    padding: 0 4px 0 9px;
    max-width: 100%;
    font-size: 11.5px;
  }
  .cl-route {
    max-width: 120px;
  }
  .cl-clear {
    height: 24px;
    gap: 4px;
    padding: 0 8px;
  }
  :global(.esc-menu),
  :global(.tpl-menu) {
    min-width: 200px;
  }
  :global(.tpl-menu) {
    width: min(380px, calc(100vw - 32px));
  }
  :global(.tpl-item) {
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 7px 8px;
  }
  .tpl-label {
    font-weight: 500;
    color: var(--text);
  }
  .tpl-text {
    font-size: 11.5px;
    color: var(--text-3);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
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
  .d-actions {
    gap: 8px;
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
  :global(:is(.fb-status, .fb-reply) > button) {
    gap: 5px;
  }
  :global(.fb-status > button[aria-pressed="true"]) {
    cursor: default;
  }
  :global(.fb-status > button[data-disabled][aria-pressed="true"]) {
    opacity: 1;
  }
  :global(.fb-status > button.seg-ok[aria-pressed="true"]) {
    background: var(--ok-soft);
    border-color: var(--ok-line);
    color: var(--ok-fg);
  }
  :global(.seg) .dot {
    width: 6px;
    height: 6px;
    box-shadow: none;
  }

  .acct-link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--accent-line);
    background: var(--accent-soft);
    color: var(--accent-fg);
    font-size: 11.5px;
    font-weight: 500;
  }
  .acct-link:hover {
    text-decoration: none;
    background: rgba(124, 114, 255, 0.2);
  }
  .author {
    font-weight: 600;
  }
  :global(.diag) {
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
  :global(.diag-toggle) {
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
  :global(.diag-toggle:hover:not(:disabled)) {
    background: var(--surface-2);
    border-color: transparent;
  }
  .diag-toggle.static {
    display: inline-flex;
    align-items: center;
  }
  :global(.diag-toggle .diag-chev) {
    color: var(--text-3);
    transition: transform 0.15s var(--ease-out);
  }
  :global(.diag-toggle[data-open] .diag-chev) {
    transform: rotate(90deg);
  }
  :global(.diag-panel) {
    height: var(--collapsible-panel-height);
    overflow: hidden;
    transition: height 0.18s var(--ease-out);
  }
  :global(.diag-panel:is([data-starting-style], [data-ending-style])) {
    height: 0;
  }
  .diag-label {
    font-weight: 500;
    color: var(--text);
  }
  .diag-sum {
    color: var(--text-3);
    font-size: 11.5px;
  }
  .diag-pack {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin: -4px 12px 12px;
  }
  .diag-pack .section-label {
    margin-right: 2px;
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
