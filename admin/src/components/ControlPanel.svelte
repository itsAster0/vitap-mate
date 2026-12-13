<script lang="ts">
  import { callAdmin, toasts } from "../lib/convex.svelte";
  import { dialog } from "../lib/dialog.svelte";
  import { formatDateTime, formatRelative, parseDurationToUnix } from "../lib/format";
  import type { AdminOverview, ClientNotice, KillSwitch, NoticeChannel, NoticeSeverity } from "../lib/types";
  import DurationPicker from "./DurationPicker.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import PageHeader from "./PageHeader.svelte";
  import Switch from "./Switch.svelte";

  let { data }: { data: AdminOverview } = $props();

  let busy = $state<string | null>(null);

  const CHANNELS: NoticeChannel[] = ["play", "sideload", "debug"];
  const SEVERITIES: Array<{ id: NoticeSeverity; label: string; icon: IconName }> = [
    { id: "info", label: "Info", icon: "info" },
    { id: "warning", label: "Warning", icon: "alert-circle" },
    { id: "danger", label: "Danger", icon: "alert" },
  ];

  const parseIntOrNull = (s: string): number | null => {
    const t = s.trim();
    if (!t) return null;
    const n = Number(t);
    return Number.isInteger(n) ? n : NaN;
  };
  const hostOf = (url: string) => {
    try {
      return new URL(url).host;
    } catch {
      return url;
    }
  };

  // ---------- KPIs ----------
  const kpis = $derived<Array<{ label: string; value: number; icon: IconName; tone?: "warn" | "accent" }>>([
    { label: "Accounts", value: data.counts.accounts, icon: "users" },
    { label: "Linked phones", value: data.counts.linkedDevices, icon: "smartphone" },
    { label: "Invited regnos", value: data.counts.invites, icon: "ticket" },
    { label: "Pending invites", value: data.counts.pendingInvites, icon: "user-plus", tone: "warn" },
    { label: "Open feedback", value: data.counts.openFeedback, icon: "inbox", tone: "accent" },
    { label: "Community queue", value: data.counts.pendingApps, icon: "grid", tone: "warn" },
    { label: "Pending releases", value: data.counts.pendingReleases, icon: "rocket", tone: "warn" },
  ]);

  // ---------- Flags ----------
  const flags = $derived([
    {
      key: "invite_only",
      title: "App invite-only",
      desc: "Blocks uninvited accounts from using the app.",
      on: data.flags.inviteOnly,
      tone: "warn" as const,
    },
    {
      key: "server_invite_only",
      title: "Server invite-only",
      desc: "Limits server features (OTP, sync, MCP) to invited accounts.",
      on: data.flags.serverInviteOnly,
      tone: "warn" as const,
    },
    {
      key: "server_features",
      title: "Server features",
      desc: "Master switch for every server-backed feature in the app.",
      on: data.flags.serverFeatures,
      tone: "ok" as const,
    },
  ]);

  async function toggleFlag(key: string, enabled: boolean) {
    if (key === "server_features" && !enabled) {
      const ok = await dialog.confirm({
        title: "Turn off server features?",
        body: "Every phone loses OTP auto-fill, sync and other server-backed features until this is back on.",
        confirmLabel: "Turn off",
        tone: "danger",
      });
      if (!ok) return;
    }
    busy = `flag:${key}`;
    await callAdmin("setFlag", { key, enabled }, `${key} ${enabled ? "enabled" : "disabled"}`);
    busy = null;
  }

  // ---------- Version policy ----------
  let vpOpen = $state(false);
  let vpMinBuild = $state("");
  let vpLatestBuild = $state("");
  let vpLatestVersion = $state("");
  let vpAllowOffline = $state(true);
  let vpPlayUrl = $state("");
  let vpSideloadUrl = $state("");
  let vpNoticeId = $state("");
  let vpNote = $state("");

  function openVersionPolicy() {
    const vp = data.config.versionPolicy;
    vpMinBuild = vp.minBuild?.toString() ?? "";
    vpLatestBuild = vp.latestBuild?.toString() ?? "";
    vpLatestVersion = vp.latestVersion ?? "";
    vpAllowOffline = vp.allowOfflineRead;
    vpPlayUrl = vp.playUrl;
    vpSideloadUrl = vp.sideloadUrl;
    vpNoticeId = vp.noticeId ?? "";
    vpNote = vp.note ?? "";
    vpOpen = true;
  }

  async function saveVersionPolicy() {
    const minBuild = parseIntOrNull(vpMinBuild);
    const latestBuild = parseIntOrNull(vpLatestBuild);
    if (Number.isNaN(minBuild) || Number.isNaN(latestBuild)) {
      toasts.err("Build numbers must be integers.");
      return;
    }
    busy = "version";
    const res = await callAdmin(
      "setVersionPolicy",
      {
        minBuild,
        latestBuild,
        latestVersion: vpLatestVersion.trim() || null,
        allowOfflineRead: vpAllowOffline,
        playUrl: vpPlayUrl.trim() || null,
        sideloadUrl: vpSideloadUrl.trim() || null,
        noticeId: vpNoticeId.trim() || null,
        note: vpNote.trim() || null,
      },
      "Version policy saved",
    );
    busy = null;
    if (res) vpOpen = false;
  }

  // ---------- Kill-switches ----------
  const activeSwitches = $derived(new Map<string, KillSwitch>(data.config.killSwitches.map((k) => [k.scope, k])));
  const scopeGroups = $derived.by(() => {
    const known = new Set([...data.knownScopes.global, ...data.knownScopes.pages]);
    const other = data.config.killSwitches.map((k) => k.scope).filter((s) => !known.has(s));
    return [
      { label: "Global", hint: "App-wide capabilities", scopes: data.knownScopes.global },
      { label: "Pages", hint: "VTOP page parsers", scopes: data.knownScopes.pages },
      ...(other.length ? [{ label: "Other", hint: "Active scopes not in the known list", scopes: other }] : []),
    ];
  });
  const pausedGlobal = $derived(data.knownScopes.global.filter((s) => activeSwitches.has(s)).length);
  const pausedPages = $derived(data.knownScopes.pages.filter((s) => activeSwitches.has(s)).length);

  let ksOpen = $state(false);
  let ksScope = $state("");
  let ksBelowBuild = $state("");
  let ksDuration = $state("");
  let ksTitle = $state("");
  let ksMessage = $state("");
  let ksNoticeId = $state("");

  function openKillSwitch(scope?: string) {
    const target = scope ?? data.knownScopes.global[0] ?? data.knownScopes.pages[0] ?? "";
    const existing = activeSwitches.get(target);
    ksScope = target;
    ksBelowBuild = existing?.belowBuild?.toString() ?? "";
    ksDuration = "";
    ksTitle = existing?.title ?? "";
    ksMessage = existing?.message ?? "";
    ksNoticeId = existing?.noticeId ?? "";
    ksOpen = true;
  }

  async function enableKillSwitch() {
    const belowBuild = parseIntOrNull(ksBelowBuild);
    if (Number.isNaN(belowBuild)) {
      toasts.err("Below build must be an integer.");
      return;
    }
    let expiresAt: number | null = null;
    if (ksDuration.trim()) {
      expiresAt = parseDurationToUnix(ksDuration);
      if (!expiresAt) {
        toasts.err("Duration must look like 30m, 6h, or 2d.");
        return;
      }
    }
    busy = "ks:add";
    const res = await callAdmin(
      "setKillSwitch",
      {
        scope: ksScope,
        belowBuild,
        title: ksTitle.trim() || null,
        message: ksMessage.trim() || null,
        noticeId: ksNoticeId.trim() || null,
        expiresAt,
      },
      `Paused ${ksScope}`,
    );
    busy = null;
    if (res) ksOpen = false;
  }

  async function setScopeRunning(scope: string, running: boolean) {
    busy = `ks:${scope}`;
    if (running) await callAdmin("clearKillSwitch", { scope }, `Resumed ${scope}`);
    else await callAdmin("setKillSwitch", { scope }, `Paused ${scope}`);
    busy = null;
  }

  // ---------- Notices ----------
  let noticeOpen = $state(false);
  let editingNotice = $state<ClientNotice | null>(null);
  let noticeId = $state("");
  let noticeSeverity = $state<NoticeSeverity>("warning");
  let noticeTitle = $state("");
  let noticeShort = $state("");
  let noticeBody = $state("");
  let noticeMinBuild = $state("");
  let noticeBelowBuild = $state("");
  let noticeKeepExpiry = $state(false);
  let noticeDuration = $state("");
  let noticeDismissible = $state(true);
  let noticeChannels = $state<NoticeChannel[]>([...CHANNELS]);
  let noticeActionLabel = $state("");
  let noticeActionUrl = $state("");
  let noticeScopes = $state<string[]>([]);

  const scopeChoices = $derived(
    Array.from(new Set([...data.knownScopes.global, ...data.knownScopes.pages, ...noticeScopes])),
  );

  function openNotice(n?: ClientNotice) {
    editingNotice = n ?? null;
    noticeId = n?.id ?? "";
    noticeSeverity = n?.severity ?? "warning";
    noticeTitle = n?.title ?? "";
    noticeShort = n?.shortMessage ?? "";
    noticeBody = n && n.body !== n.shortMessage ? n.body : "";
    noticeMinBuild = n?.minBuild?.toString() ?? "";
    noticeBelowBuild = n?.belowBuild?.toString() ?? "";
    noticeKeepExpiry = !!n?.expiresAt;
    noticeDuration = "";
    noticeDismissible = n?.dismissible ?? true;
    noticeChannels = n?.channels ? [...n.channels] : [...CHANNELS];
    noticeActionLabel = n?.actionLabel ?? "";
    noticeActionUrl = n?.actionUrl ?? "";
    noticeScopes = n ? [...n.affectedScopes] : [];
    noticeOpen = true;
  }

  function toggleIn<T>(list: T[], item: T): T[] {
    return list.includes(item) ? list.filter((x) => x !== item) : [...list, item];
  }

  async function saveNotice() {
    if (!noticeTitle.trim() || !noticeShort.trim()) {
      toasts.err("Title and banner message are required.");
      return;
    }
    if (noticeChannels.length === 0) {
      toasts.err("Select at least one channel.");
      return;
    }
    let expiresAt: number | null = null;
    if (noticeKeepExpiry && editingNotice?.expiresAt) {
      expiresAt = editingNotice.expiresAt;
    } else if (noticeDuration.trim()) {
      expiresAt = parseDurationToUnix(noticeDuration);
      if (!expiresAt) {
        toasts.err("Expiry must look like 30m, 6h, or 2d.");
        return;
      }
    }
    const minBuild = parseIntOrNull(noticeMinBuild);
    const belowBuild = parseIntOrNull(noticeBelowBuild);
    if (Number.isNaN(minBuild) || Number.isNaN(belowBuild)) {
      toasts.err("Build bounds must be integers.");
      return;
    }
    const id = noticeId.trim();
    busy = "notice:save";
    const res = await callAdmin(
      "upsertNotice",
      {
        ...(id ? { noticeId: id } : {}),
        severity: noticeSeverity,
        title: noticeTitle,
        shortMessage: noticeShort,
        ...(noticeBody.trim() ? { body: noticeBody } : {}),
        minBuild,
        belowBuild,
        channels: noticeChannels.length === CHANNELS.length ? null : CHANNELS.filter((c) => noticeChannels.includes(c)),
        dismissible: noticeDismissible,
        actionLabel: noticeActionLabel.trim() || null,
        actionUrl: noticeActionUrl.trim() || null,
        affectedScopes: noticeScopes,
        expiresAt,
      },
      editingNotice ? `Updated notice ${id}` : "Notice published",
    );
    busy = null;
    if (res) noticeOpen = false;
  }

  async function deleteNotice(n: ClientNotice) {
    const ok = await dialog.confirm({
      title: `Take down "${n.title}"?`,
      body: `Notice ${n.id} disappears from every phone on its next sync.`,
      confirmLabel: "Take down",
      tone: "danger",
    });
    if (!ok) return;
    busy = `notice:${n.id}`;
    await callAdmin("removeNotice", { noticeId: n.id }, `Removed notice ${n.id}`);
    busy = null;
  }

  const sevTone = (s: NoticeSeverity) => (s === "danger" ? "danger" : s === "warning" ? "warn" : "info");
  const sevIcon = (s: NoticeSeverity): IconName => (s === "danger" ? "alert" : s === "warning" ? "alert-circle" : "info");
</script>

<PageHeader icon="sliders" title="Control Panel" subtitle="Runtime config, pushed live to every subscribed phone.">
  <button type="button" onclick={() => openKillSwitch()}>
    <Icon name="power" size={14} />
    Kill-switch
  </button>
  <button type="button" class="primary" onclick={() => openNotice()}>
    <Icon name="plus" size={14} />
    New notice
  </button>
</PageHeader>

<div class="stack">
  <!-- KPI strip -->
  <section class="kpis card" aria-label="Key numbers">
    {#each kpis as k (k.label)}
      <div class="kpi" class:hot={k.tone && k.value > 0} data-tone={k.tone}>
        <div class="kpi-label">
          <Icon name={k.icon} size={13} />
          <span>{k.label}</span>
        </div>
        <div class="kpi-value num">{k.value.toLocaleString()}</div>
      </div>
    {/each}
  </section>

  <div class="split">
    <!-- Flags -->
    <section class="card">
      <div class="card-head">
        <div>
          <h2><span class="card-title-icon"><Icon name="flag" size={15} /></span>Feature flags</h2>
        </div>
        <span class="pill neutral">Live</span>
      </div>
      <ul class="flag-list">
        {#each flags as f (f.key)}
          <li class="flag">
            <div class="grow">
              <div class="flag-title">
                {f.title}
                <span class="mono faint flag-key">{f.key}</span>
              </div>
              <div class="flag-desc">{f.desc}</div>
            </div>
            <span class="flag-state" class:on={f.on}>{f.on ? "On" : "Off"}</span>
            <Switch
              checked={f.on}
              label={f.title}
              tone={f.tone}
              busy={busy === `flag:${f.key}`}
              onchange={(next) => toggleFlag(f.key, next)}
            />
          </li>
        {/each}
      </ul>
      {#if !data.flags.serverFeatures}
        <div class="card-note">
          <div class="banner danger">
            <Icon name="alert" size={14} />
            <span>Server features are off. Phones run in offline-only mode.</span>
          </div>
        </div>
      {/if}
    </section>

    <!-- Version policy -->
    <section class="card">
      <div class="card-head">
        <h2><span class="card-title-icon"><Icon name="shield" size={15} /></span>Version policy</h2>
        <button type="button" class="sm" onclick={openVersionPolicy}>
          <Icon name="pencil" size={12} />
          Edit
        </button>
      </div>
      <div class="vp">
        <div class="vp-hero">
          <div>
            <div class="section-label">Latest</div>
            <div class="vp-big">
              {data.config.versionPolicy.latestVersion ? `v${data.config.versionPolicy.latestVersion}` : "—"}
              <span class="mono faint">#{data.config.versionPolicy.latestBuild ?? "—"}</span>
            </div>
          </div>
          <div class="vp-min">
            <div class="section-label">Hard minimum</div>
            <div class="vp-big mono">{data.config.versionPolicy.minBuild ?? "None"}</div>
          </div>
        </div>
        <dl class="kv">
          <dt>Offline reads below min</dt>
          <dd>
            {#if data.config.versionPolicy.allowOfflineRead}
              <span class="pill ok">Allowed</span>
            {:else}
              <span class="pill danger">Blocked</span>
            {/if}
          </dd>
          <dt>Play Store</dt>
          <dd>
            {#if data.config.versionPolicy.playUrl}
              <a href={data.config.versionPolicy.playUrl} target="_blank" rel="noreferrer">{hostOf(data.config.versionPolicy.playUrl)}</a>
            {:else}<span class="faint">—</span>{/if}
          </dd>
          <dt>Sideload</dt>
          <dd>
            {#if data.config.versionPolicy.sideloadUrl}
              <a href={data.config.versionPolicy.sideloadUrl} target="_blank" rel="noreferrer">{hostOf(data.config.versionPolicy.sideloadUrl)}</a>
            {:else}<span class="faint">—</span>{/if}
          </dd>
          <dt>Linked notice</dt>
          <dd class="mono">{data.config.versionPolicy.noticeId ?? "—"}</dd>
          {#if data.latestRelease}
            <dt>Newest on Play</dt>
            <dd>
              <span class="mono">v{data.latestRelease.versionName}</span>
              <span class="faint">· {data.latestRelease.track} · {data.latestRelease.playState ?? "—"}</span>
              {#if data.latestRelease.rolloutFraction !== null}
                <span class="faint">· {Math.round(data.latestRelease.rolloutFraction * 100)}%</span>
              {/if}
            </dd>
          {/if}
        </dl>
        {#if data.config.versionPolicy.note}
          <p class="vp-note">{data.config.versionPolicy.note}</p>
        {/if}
      </div>
    </section>
  </div>

  <!-- Kill-switches -->
  <section class="card">
    <div class="card-head">
      <div>
        <h2><span class="card-title-icon"><Icon name="power" size={15} /></span>Kill-switches</h2>
        <div class="sub">Pause a capability or page parser on every phone. Switch off to pause.</div>
      </div>
      <div class="row nowrap">
        {#if data.config.killSwitches.length > 0}
          <span class="pill danger"><span class="dot danger"></span>{data.config.killSwitches.length} paused</span>
        {:else}
          <span class="pill ok"><span class="dot ok"></span>All running</span>
        {/if}
        <button type="button" class="sm" onclick={() => openKillSwitch()}>
          <Icon name="sliders" size={12} />
          Configure…
        </button>
      </div>
    </div>

    <div class="ks-body">
      {#each scopeGroups as group (group.label)}
        <div class="ks-group">
          <div class="ks-group-head">
            <span class="section-label">{group.label}</span>
            <span class="faint small">{group.hint}</span>
            <span class="spacer"></span>
            {#if group.label === "Global" && pausedGlobal > 0}
              <span class="count danger">{pausedGlobal}</span>
            {:else if group.label === "Pages" && pausedPages > 0}
              <span class="count danger">{pausedPages}</span>
            {/if}
          </div>
          {#if group.scopes.length === 0}
            <div class="faint small">No scopes.</div>
          {:else}
            <div class="ks-grid">
              {#each group.scopes as scope (scope)}
                {@const ks = activeSwitches.get(scope)}
                <div class="ks-tile" class:paused={!!ks}>
                  <span class="dot {ks ? 'danger' : 'ok'}"></span>
                  <div class="grow ks-text">
                    <div class="mono ks-scope truncate" title={scope}>
                      {#if scope.startsWith("page:")}<span class="faint">page:</span>{scope.slice(5)}{:else}{scope}{/if}
                    </div>
                    <div class="ks-meta truncate" title={ks?.message ?? undefined}>
                      {#if ks}
                        Paused{#if ks.belowBuild} · &lt;{ks.belowBuild}{/if}{#if ks.expiresAt} · ends {formatRelative(ks.expiresAt)}{/if}{#if ks.title || ks.message} · {ks.title ?? ks.message}{/if}
                      {:else}
                        Running
                      {/if}
                    </div>
                  </div>
                  <button
                    type="button"
                    class="ghost icon sm ks-cfg"
                    title="Configure {scope}"
                    aria-label="Configure {scope}"
                    onclick={() => openKillSwitch(scope)}
                  >
                    <Icon name="more" size={14} />
                  </button>
                  <Switch
                    size="sm"
                    checked={!ks}
                    tone="ok"
                    label="{scope} running"
                    busy={busy === `ks:${scope}`}
                    onchange={(running) => setScopeRunning(scope, running)}
                  />
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  </section>

  <!-- Notices -->
  <section class="card">
    <div class="card-head">
      <div>
        <h2><span class="card-title-icon"><Icon name="megaphone" size={15} /></span>Client notices</h2>
        <div class="sub">Banners shown in the app, filtered by build and channel.</div>
      </div>
      <div class="row nowrap">
        <span class="pill neutral num">{data.config.notices.length} active</span>
        <button type="button" class="sm" onclick={() => openNotice()}>
          <Icon name="plus" size={12} />
          New
        </button>
      </div>
    </div>

    {#if data.config.notices.length === 0}
      <div class="empty">
        <span class="empty-icon"><Icon name="megaphone" size={18} /></span>
        <strong>No notices live</strong>
        <p>Publish one to warn students about an outage, a VTOP change or a required update.</p>
        <button type="button" class="sm primary" onclick={() => openNotice()}><Icon name="plus" size={12} />Create notice</button>
      </div>
    {:else}
      <ul class="notices">
        {#each data.config.notices as n (n.id)}
          <li class="notice sev-{sevTone(n.severity)}">
            <span class="n-icon"><Icon name={sevIcon(n.severity)} size={15} /></span>
            <div class="grow n-main">
              <div class="row nowrap n-top">
                <strong class="truncate">{n.title}</strong>
                <span class="pill square {sevTone(n.severity)}">{n.severity}</span>
                {#if !n.dismissible}<span class="pill square neutral">sticky</span>{/if}
              </div>
              <div class="n-msg">{n.shortMessage}</div>
              <div class="n-meta">
                <span class="mono">{n.id}<span class="faint"> · r{n.revision}</span></span>
                <span><Icon name="smartphone" size={11} />{n.channels ? n.channels.join(", ") : "all channels"}</span>
                {#if n.minBuild || n.belowBuild}
                  <span class="mono">[{n.minBuild ?? "0"}, {n.belowBuild ?? "∞"})</span>
                {/if}
                {#if n.affectedScopes.length > 0}
                  <span class="mono truncate" title={n.affectedScopes.join(", ")}>{n.affectedScopes.join(", ")}</span>
                {/if}
                {#if n.expiresAt}
                  <span title={formatDateTime(n.expiresAt)}><Icon name="clock" size={11} />ends {formatRelative(n.expiresAt)}</span>
                {/if}
                <span class="faint">updated {formatRelative(n.updatedAt)}</span>
              </div>
            </div>
            <div class="row nowrap n-actions">
              <button type="button" class="ghost icon sm" title="Edit" aria-label="Edit {n.id}" onclick={() => openNotice(n)}>
                <Icon name="pencil" size={14} />
              </button>
              <button
                type="button"
                class="ghost icon sm n-del"
                title="Take down"
                aria-label="Take down {n.id}"
                disabled={busy === `notice:${n.id}`}
                onclick={() => deleteNotice(n)}
              >
                <Icon name="trash" size={14} />
              </button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

<!-- Version policy drawer -->
<Overlay
  open={vpOpen}
  title="Edit version policy"
  subtitle="Controls update prompts and the hard block for old builds."
  icon="shield"
  onclose={() => (vpOpen = false)}
  onsubmit={saveVersionPolicy}
>
  <div class="form-section">
    <span class="section-label">Builds</span>
    <div class="form-grid">
      <div class="field">
        <label for="vp-latest">Latest build</label>
        <input id="vp-latest" class="mono" inputmode="numeric" placeholder="3002700" bind:value={vpLatestBuild} />
      </div>
      <div class="field">
        <label for="vp-ver">Latest version name</label>
        <input id="vp-ver" class="mono" placeholder="3.2.7" bind:value={vpLatestVersion} />
      </div>
      <div class="field span-2">
        <label for="vp-min">Minimum build <span class="opt">Hard block below</span></label>
        <input id="vp-min" class="mono" inputmode="numeric" placeholder="None" bind:value={vpMinBuild} />
      </div>
    </div>
    <div class="switch-row">
      <div class="grow">
        <div class="sr-title">Allow offline reads below minimum</div>
        <div class="hint">Blocked builds can still open cached pages.</div>
      </div>
      <Switch checked={vpAllowOffline} label="Allow offline reads" onchange={(v) => (vpAllowOffline = v)} />
    </div>
  </div>
  <div class="form-section">
    <span class="section-label">Links</span>
    <div class="field">
      <label for="vp-play">Play Store URL</label>
      <input id="vp-play" type="url" bind:value={vpPlayUrl} />
    </div>
    <div class="field">
      <label for="vp-sideload">Sideload URL</label>
      <input id="vp-sideload" type="url" bind:value={vpSideloadUrl} />
    </div>
  </div>
  <div class="form-section">
    <span class="section-label">Context</span>
    <div class="field">
      <label for="vp-notice">Linked notice <span class="opt">Optional</span></label>
      <select id="vp-notice" bind:value={vpNoticeId}>
        <option value="">None</option>
        {#each data.config.notices as n (n.id)}
          <option value={n.id}>{n.id} — {n.title}</option>
        {/each}
        {#if vpNoticeId && !data.config.notices.some((n) => n.id === vpNoticeId)}
          <option value={vpNoticeId}>{vpNoticeId} (not active)</option>
        {/if}
      </select>
    </div>
    <div class="field">
      <label for="vp-note">Internal note <span class="opt">Optional</span></label>
      <textarea id="vp-note" rows="2" bind:value={vpNote}></textarea>
    </div>
  </div>
  {#snippet footer()}
    <span class="hint grow"><kbd>⌘</kbd> <kbd>↵</kbd> to save</span>
    <button type="button" onclick={() => (vpOpen = false)}>Cancel</button>
    <button type="submit" class="primary" disabled={busy === "version"}>Save policy</button>
  {/snippet}
</Overlay>

<!-- Kill-switch drawer -->
<Overlay
  open={ksOpen}
  title="Configure kill-switch"
  subtitle="Pause a scope for some builds, with an optional message and auto-expiry."
  icon="power"
  tone="danger"
  onclose={() => (ksOpen = false)}
  onsubmit={enableKillSwitch}
>
  <div class="form-section">
    <div class="field">
      <label for="ks-scope">Scope</label>
      <select id="ks-scope" class="mono" bind:value={ksScope}>
        <optgroup label="Global">
          {#each data.knownScopes.global as s (s)}
            <option value={s}>{s}{activeSwitches.has(s) ? "  · paused" : ""}</option>
          {/each}
        </optgroup>
        <optgroup label="Pages">
          {#each data.knownScopes.pages as s (s)}
            <option value={s}>{s}{activeSwitches.has(s) ? "  · paused" : ""}</option>
          {/each}
        </optgroup>
      </select>
      {#if activeSwitches.has(ksScope)}
        <span class="hint">Already paused. Saving replaces its settings.</span>
      {/if}
    </div>
    <div class="field">
      <label for="ks-below">Only builds below <span class="opt">Blank = all builds</span></label>
      <input id="ks-below" class="mono" inputmode="numeric" placeholder="All builds" bind:value={ksBelowBuild} />
    </div>
    <div class="field">
      <span class="label">Auto-resume after</span>
      <DurationPicker id="ks-dur" label="Auto-resume after" noneLabel="Manual" bind:value={ksDuration} />
    </div>
  </div>
  <div class="form-section">
    <span class="section-label">Shown to students</span>
    <div class="field">
      <label for="ks-title">Title <span class="opt">Optional</span></label>
      <input id="ks-title" bind:value={ksTitle} />
    </div>
    <div class="field">
      <label for="ks-msg">Message <span class="opt">Optional</span></label>
      <textarea id="ks-msg" rows="2" placeholder="VTOP changed this page; a fix is on the way." bind:value={ksMessage}></textarea>
    </div>
    <div class="field">
      <label for="ks-nid">Linked notice <span class="opt">Optional</span></label>
      <select id="ks-nid" bind:value={ksNoticeId}>
        <option value="">None</option>
        {#each data.config.notices as n (n.id)}
          <option value={n.id}>{n.id} — {n.title}</option>
        {/each}
        {#if ksNoticeId && !data.config.notices.some((n) => n.id === ksNoticeId)}
          <option value={ksNoticeId}>{ksNoticeId} (not active)</option>
        {/if}
      </select>
    </div>
  </div>
  {#snippet footer()}
    {#if activeSwitches.has(ksScope)}
      <button
        type="button"
        class="ok"
        disabled={busy !== null}
        onclick={async () => {
          await setScopeRunning(ksScope, true);
          ksOpen = false;
        }}
      >
        <Icon name="play" size={12} />
        Resume
      </button>
    {/if}
    <span class="spacer"></span>
    <button type="button" onclick={() => (ksOpen = false)}>Cancel</button>
    <button type="submit" class="danger-solid" disabled={busy === "ks:add" || !ksScope}>
      <Icon name="pause" size={12} />
      Pause scope
    </button>
  {/snippet}
</Overlay>

<!-- Notice drawer -->
<Overlay
  open={noticeOpen}
  title={editingNotice ? "Edit notice" : "New notice"}
  subtitle={editingNotice ? `Saving bumps ${editingNotice.id} to r${editingNotice.revision + 1}, so dismissed copies reappear.` : "Shown as a banner in the app."}
  icon="megaphone"
  width={560}
  onclose={() => (noticeOpen = false)}
  onsubmit={saveNotice}
>
  <div class="form-section">
    <span class="section-label">Content</span>
    <div class="field">
      <span class="label">Severity</span>
      <div class="seg full" role="group" aria-label="Severity">
        {#each SEVERITIES as s (s.id)}
          <button type="button" class="sev-btn sev-{sevTone(s.id)}" aria-pressed={noticeSeverity === s.id} onclick={() => (noticeSeverity = s.id)}>
            <Icon name={s.icon} size={13} />
            {s.label}
          </button>
        {/each}
      </div>
    </div>
    <div class="field">
      <label for="n-title">Title</label>
      <input id="n-title" required maxlength="80" bind:value={noticeTitle} />
    </div>
    <div class="field">
      <label for="n-short">Banner message <span class="opt num">{noticeShort.length}/160</span></label>
      <input id="n-short" required maxlength="160" bind:value={noticeShort} />
    </div>
    <div class="field">
      <label for="n-body">Full body <span class="opt">Defaults to the banner message</span></label>
      <textarea id="n-body" rows="3" bind:value={noticeBody}></textarea>
    </div>
    <div class="preview sev-{sevTone(noticeSeverity)}" aria-label="Preview">
      <span class="n-icon"><Icon name={sevIcon(noticeSeverity)} size={15} /></span>
      <div class="grow">
        <strong>{noticeTitle || "Notice title"}</strong>
        <div class="n-msg">{noticeShort || "Banner message shown to students."}</div>
      </div>
      {#if noticeActionLabel}<span class="pv-action">{noticeActionLabel}</span>{/if}
      {#if noticeDismissible}<Icon name="x" size={13} class="faint" />{/if}
    </div>
  </div>

  <div class="form-section">
    <span class="section-label">Targeting</span>
    <div class="field">
      <span class="label">Channels</span>
      <div class="chips">
        {#each CHANNELS as c (c)}
          <button type="button" class="chip" aria-pressed={noticeChannels.includes(c)} onclick={() => (noticeChannels = toggleIn(noticeChannels, c))}>
            {#if noticeChannels.includes(c)}<Icon name="check" size={12} />{/if}
            {c}
          </button>
        {/each}
      </div>
    </div>
    <div class="form-grid">
      <div class="field">
        <label for="n-min">Min build <span class="opt">Inclusive</span></label>
        <input id="n-min" class="mono" inputmode="numeric" placeholder="Any" bind:value={noticeMinBuild} />
      </div>
      <div class="field">
        <label for="n-below">Below build <span class="opt">Exclusive</span></label>
        <input id="n-below" class="mono" inputmode="numeric" placeholder="Any" bind:value={noticeBelowBuild} />
      </div>
    </div>
    <div class="field">
      <span class="label">Affected scopes <span class="opt num">{noticeScopes.length} selected</span></span>
      <div class="chips scope-chips">
        {#each scopeChoices as s (s)}
          <button type="button" class="chip mono" aria-pressed={noticeScopes.includes(s)} onclick={() => (noticeScopes = toggleIn(noticeScopes, s))}>
            {s}
          </button>
        {/each}
      </div>
    </div>
  </div>

  <div class="form-section">
    <span class="section-label">Behaviour</span>
    <div class="switch-row">
      <div class="grow">
        <div class="sr-title">Dismissible</div>
        <div class="hint">Students can close the banner until the next revision.</div>
      </div>
      <Switch checked={noticeDismissible} label="Dismissible" onchange={(v) => (noticeDismissible = v)} />
    </div>
    <div class="field">
      <span class="label">Expires</span>
      {#if editingNotice?.expiresAt && noticeKeepExpiry}
        <div class="keep-expiry">
          <Icon name="clock" size={13} />
          <span class="grow">Keeps current expiry: {formatDateTime(editingNotice.expiresAt)} ({formatRelative(editingNotice.expiresAt)})</span>
          <button type="button" class="sm" onclick={() => (noticeKeepExpiry = false)}>Change</button>
        </div>
      {:else}
        <DurationPicker id="n-dur" label="Expires after" presets={["1h", "6h", "24h", "3d", "7d"]} bind:value={noticeDuration} />
      {/if}
    </div>
    <div class="form-grid">
      <div class="field">
        <label for="n-alabel">Action label <span class="opt">Optional</span></label>
        <input id="n-alabel" placeholder="Open status" bind:value={noticeActionLabel} />
      </div>
      <div class="field">
        <label for="n-aurl">Action URL <span class="opt">https</span></label>
        <input id="n-aurl" type="url" placeholder="https://…" bind:value={noticeActionUrl} />
      </div>
    </div>
    <div class="field">
      <label for="n-id">Notice ID <span class="opt">{editingNotice ? "Fixed" : "Blank = auto"}</span></label>
      <input id="n-id" class="mono" placeholder="vtop-outage" readonly={!!editingNotice} bind:value={noticeId} />
    </div>
  </div>

  {#snippet footer()}
    <span class="hint grow"><kbd>⌘</kbd> <kbd>↵</kbd> to publish</span>
    <button type="button" onclick={() => (noticeOpen = false)}>Cancel</button>
    <button type="submit" class="primary" disabled={busy === "notice:save"}>
      <Icon name="send" size={13} />
      {editingNotice ? "Update notice" : "Publish notice"}
    </button>
  {/snippet}
</Overlay>

<style>
  /* KPI strip */
  .kpis {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(132px, 1fr));
    overflow: hidden;
  }
  .kpi {
    position: relative;
    padding: 14px 16px 13px;
    border-right: 1px solid var(--hairline);
    margin-right: -1px;
  }
  .kpi-label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-3);
    white-space: nowrap;
  }
  .kpi-value {
    margin-top: 6px;
    font-size: 22px;
    font-weight: 600;
    letter-spacing: -0.03em;
    line-height: 1.1;
  }
  .kpi.hot[data-tone="warn"] .kpi-value {
    color: var(--warn-fg);
  }
  .kpi.hot[data-tone="accent"] .kpi-value {
    color: var(--accent-fg);
  }
  .kpi.hot::after {
    content: "";
    position: absolute;
    top: 15px;
    right: 14px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--warn);
  }
  .kpi.hot[data-tone="accent"]::after {
    background: var(--accent);
  }

  .split {
    display: grid;
    grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr);
    gap: 16px;
  }
  @media (max-width: 1020px) {
    .split {
      grid-template-columns: 1fr;
    }
  }

  /* Flags */
  .flag-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .flag {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px 16px;
    border-bottom: 1px solid var(--hairline);
  }
  .flag:last-child {
    border-bottom: none;
  }
  .flag-title {
    font-weight: 500;
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex-wrap: wrap;
  }
  .flag-key {
    font-size: 11px;
  }
  .flag-desc {
    font-size: 12px;
    color: var(--text-3);
    margin-top: 2px;
  }
  .flag-state {
    font-size: 11.5px;
    color: var(--text-3);
    width: 22px;
    text-align: right;
  }
  .flag-state.on {
    color: var(--text);
  }
  .card-note {
    padding: 0 16px 14px;
  }

  /* Version policy */
  .vp {
    padding: 14px 16px 12px;
  }
  .vp-hero {
    display: flex;
    gap: 16px;
    padding: 12px 14px;
    margin-bottom: 6px;
    border-radius: var(--radius-sm);
    background: var(--bg-sunken);
    border: 1px solid var(--hairline);
  }
  .vp-hero > div {
    flex: 1;
  }
  .vp-min {
    border-left: 1px solid var(--hairline);
    padding-left: 16px;
  }
  .vp-big {
    margin-top: 4px;
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
  }
  .vp-big .mono {
    font-size: 12px;
    font-weight: 400;
    margin-left: 4px;
  }
  .vp-big.mono {
    font-family: var(--mono);
    font-size: 16px;
  }
  .vp-note {
    margin-top: 8px;
    font-size: 12px;
    color: var(--text-2);
    padding: 8px 10px;
    border-left: 2px solid var(--border-strong);
  }

  /* Kill-switches */
  .ks-body {
    padding: 14px 16px 16px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .ks-group-head {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 10px;
  }
  .ks-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
    gap: 8px;
  }
  .ks-tile {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 10px 9px 12px;
    border-radius: 8px;
    border: 1px solid var(--hairline);
    background: var(--surface-2);
    transition:
      border-color 0.15s,
      background 0.15s;
  }
  .ks-tile:hover {
    border-color: var(--border);
  }
  .ks-tile.paused {
    background: linear-gradient(90deg, rgba(240, 86, 92, 0.09), rgba(240, 86, 92, 0.03));
    border-color: var(--danger-line);
  }
  .ks-text {
    min-width: 0;
  }
  .ks-scope {
    font-size: 12px;
  }
  .ks-meta {
    font-size: 11px;
    color: var(--text-3);
    margin-top: 1px;
  }
  .ks-tile.paused .ks-meta {
    color: var(--danger-fg);
  }
  .ks-cfg {
    opacity: 0;
    transition: opacity 0.15s;
  }
  .ks-tile:hover .ks-cfg,
  .ks-cfg:focus-visible {
    opacity: 1;
  }
  @media (hover: none) {
    .ks-cfg {
      opacity: 1;
    }
  }

  /* Notices */
  .notices {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .notice {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 14px 16px 14px 18px;
    border-bottom: 1px solid var(--hairline);
  }
  .notice:last-child {
    border-bottom: none;
  }
  .notice::before {
    content: "";
    position: absolute;
    left: 0;
    top: 12px;
    bottom: 12px;
    width: 3px;
    border-radius: 0 3px 3px 0;
    background: var(--sev);
  }
  .sev-info {
    --sev: var(--info);
    --sev-soft: var(--info-soft);
    --sev-line: var(--info-line);
  }
  .sev-warn {
    --sev: var(--warn);
    --sev-soft: var(--warn-soft);
    --sev-line: var(--warn-line);
  }
  .sev-danger {
    --sev: var(--danger);
    --sev-soft: var(--danger-soft);
    --sev-line: var(--danger-line);
  }
  .n-icon {
    display: inline-flex;
    margin-top: 2px;
    color: var(--sev);
  }
  .n-main {
    min-width: 0;
  }
  .n-top {
    min-width: 0;
  }
  .n-msg {
    color: var(--text-2);
    font-size: 12.5px;
    margin-top: 2px;
  }
  .n-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 14px;
    margin-top: 8px;
    font-size: 11.5px;
    color: var(--text-3);
    min-width: 0;
  }
  .n-meta > span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
  }
  .n-meta .mono {
    font-size: 11px;
  }
  .n-actions {
    opacity: 0.55;
    transition: opacity 0.15s;
  }
  .notice:hover .n-actions,
  .n-actions:focus-within {
    opacity: 1;
  }
  .n-del:hover:not(:disabled) {
    color: var(--danger-fg);
  }

  /* Drawer bits */
  .switch-row {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--surface);
  }
  .sr-title {
    font-weight: 500;
    font-size: 13px;
  }
  .sev-btn {
    gap: 6px;
  }
  .sev-btn[aria-pressed="true"] {
    color: var(--sev) !important;
    background: var(--sev-soft) !important;
    border-color: var(--sev-line) !important;
  }
  .preview {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 11px 12px;
    border-radius: 10px;
    background: var(--sev-soft);
    border: 1px solid var(--sev-line);
    font-size: 12.5px;
  }
  .pv-action {
    align-self: center;
    font-size: 12px;
    font-weight: 600;
    color: var(--sev);
  }
  .scope-chips {
    max-height: 132px;
    overflow-y: auto;
    padding: 2px;
  }
  .keep-expiry {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-sunken);
    font-size: 12.5px;
    color: var(--text-2);
  }
</style>
