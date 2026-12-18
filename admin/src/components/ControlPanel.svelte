<script lang="ts">
  import { Field, FieldDescription, FieldLabel } from "@ui-sdk/svelte/field";
  import { Toggle, ToggleGroup } from "@ui-sdk/svelte/toggle";
  import { onMount } from "svelte";
  import {
    allNoticesOf,
    fromLocalInput,
    modeOf,
    SCOPE_MODE_HINT,
    SCOPE_MODE_LABEL,
    SCOPE_MODE_TONE,
    toLocalInput,
  } from "../lib/clientConfig";
  import { callAdmin, toasts } from "../lib/convex.svelte";
  import { confirmAction } from "../lib/confirm.svelte";
  import { formatDateTime, formatRelative, parseDurationToUnix } from "../lib/format";
  import { router } from "../lib/route.svelte";
  import { CHANNEL_LABEL } from "../lib/packs";
  import {
    PACK_CHANNELS,
    SCOPE_MODES,
    type AdminClientNotice,
    type AdminOverview,
    type KillSwitch,
    type NoticeChannel,
    type NoticeSeverity,
    type ScopeMode,
  } from "../lib/types";
  import ConfigSimulator from "./ConfigSimulator.svelte";
  import DurationPicker from "./DurationPicker.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import PageHeader from "./PageHeader.svelte";
  import NoticePreview from "./NoticePreview.svelte";
  import Picker, { type PickerGroup, type PickerOption } from "./Picker.svelte";
  import PlaybookStrip from "./PlaybookStrip.svelte";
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
      const ok = await confirmAction({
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
  let ksMode = $state<ScopeMode>("paused");
  let ksBelowBuild = $state("");
  let ksBelowPack = $state("");
  // "" means every pack channel.
  let ksChannel = $state("");
  let ksDuration = $state("");
  let ksTitle = $state("");
  let ksMessage = $state("");
  let ksNoticeId = $state("");

  function openKillSwitch(scope?: string) {
    const target = scope ?? data.knownScopes.global[0] ?? data.knownScopes.pages[0] ?? "";
    const existing = activeSwitches.get(target);
    ksScope = target;
    ksMode = existing ? modeOf(existing) : "paused";
    ksBelowBuild = existing?.belowBuild?.toString() ?? "";
    ksBelowPack = existing?.belowPack?.toString() ?? "";
    ksChannel = existing?.channel ?? "";
    ksDuration = "";
    ksTitle = existing?.title ?? "";
    ksMessage = existing?.message ?? "";
    ksNoticeId = existing?.noticeId ?? "";
    prefillSource = null;
    ksOpen = true;
  }

  async function enableKillSwitch() {
    const belowBuild = parseIntOrNull(ksBelowBuild);
    if (Number.isNaN(belowBuild)) {
      toasts.err("Below build must be an integer.");
      return;
    }
    const belowPack = parseIntOrNull(ksBelowPack);
    if (Number.isNaN(belowPack) || (belowPack !== null && belowPack < 1)) {
      toasts.err("Below pack must be a whole number from 1.");
      return;
    }
    const channel = PACK_CHANNELS.find((c) => c === ksChannel) ?? null;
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
        // Sent only when degraded, so plain pauses keep their old shape.
        ...(ksMode !== "paused" ? { mode: ksMode } : {}),
        belowBuild,
        belowPack,
        channel,
        title: ksTitle.trim() || null,
        message: ksMessage.trim() || null,
        noticeId: ksNoticeId.trim() || null,
        expiresAt,
      },
      ksMode === "paused" ? `Paused ${ksScope}` : `${SCOPE_MODE_LABEL[ksMode]}: ${ksScope}`,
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
  const notices = $derived(allNoticesOf(data));
  const scheduledCount = $derived(notices.filter((n) => n.scheduled).length);

  let noticeOpen = $state(false);
  let editingNotice = $state<AdminClientNotice | null>(null);
  let noticeId = $state("");
  let noticeSeverity = $state<NoticeSeverity>("warning");
  let noticeTitle = $state("");
  let noticeShort = $state("");
  let noticeBody = $state("");
  let noticeMinBuild = $state("");
  let noticeBelowBuild = $state("");
  let noticeKeepExpiry = $state(false);
  let noticeDuration = $state("");
  let noticeStartsAt = $state("");
  let noticeDismissible = $state(true);
  let noticeChannels = $state<NoticeChannel[]>([...CHANNELS]);
  let noticeActionLabel = $state("");
  let noticeActionUrl = $state("");
  let noticeScopes = $state<string[]>([]);

  const scopeChoices = $derived(
    Array.from(new Set([...data.knownScopes.global, ...data.knownScopes.pages, ...noticeScopes])),
  );

  function openNotice(n?: AdminClientNotice) {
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
    noticeStartsAt = toLocalInput(n?.startsAt ?? null);
    noticeDismissible = n?.dismissible ?? true;
    noticeChannels = n?.channels ? [...n.channels] : [...CHANNELS];
    noticeActionLabel = n?.actionLabel ?? "";
    noticeActionUrl = n?.actionUrl ?? "";
    noticeScopes = n ? [...n.affectedScopes] : [];
    prefillSource = null;
    noticeOpen = true;
  }

  function noticeItems(current: string): PickerOption[] {
    const items = [{ value: "", label: "None" }, ...notices.map((n) => ({ value: n.id, label: `${n.id} — ${n.title}` }))];
    if (current && !notices.some((n) => n.id === current)) items.push({ value: current, label: `${current} (not active)` });
    return items;
  }

  const scopeItems = $derived<PickerGroup[]>(
    (["global", "pages"] as const).map((k) => ({
      type: "group",
      label: k === "global" ? "Global" : "Pages",
      items: data.knownScopes[k].map((sc) => ({ value: sc, label: `${sc}${activeSwitches.has(sc) ? "  · paused" : ""}` })),
    })),
  );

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
    const startsAt = fromLocalInput(noticeStartsAt);
    if (noticeStartsAt.trim() && startsAt === null) {
      toasts.err("Start time is not a valid date.");
      return;
    }
    if (startsAt !== null && expiresAt !== null && startsAt >= expiresAt) {
      toasts.err("Start time must be before the expiry.");
      return;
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
        startsAt,
        expiresAt,
      },
      editingNotice ? `Updated notice ${id}` : startsAt !== null && startsAt > Date.now() / 1000 ? "Notice scheduled" : "Notice published",
    );
    busy = null;
    if (res) noticeOpen = false;
  }

  async function deleteNotice(n: AdminClientNotice) {
    const ok = await confirmAction({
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

  // ---------- Handoff from other panels (feedback escalation) ----------
  let prefillSource = $state<string | null>(null);

  onMount(() => {
    const p = router.takePrefill();
    if (!p) return;
    if (p.kind === "notice") {
      openNotice();
      noticeSeverity = p.severity;
      noticeTitle = p.title.slice(0, 80);
      noticeShort = p.shortMessage.slice(0, 160);
      noticeBody = p.body ?? "";
      noticeBelowBuild = p.belowBuild?.toString() ?? "";
      noticeScopes = [...p.scopes];
    } else {
      openKillSwitch(p.scope || undefined);
      if (p.mode) ksMode = p.mode;
      ksBelowBuild = p.belowBuild?.toString() ?? ksBelowBuild;
      if (p.belowPack !== undefined) ksBelowPack = p.belowPack?.toString() ?? "";
      if (p.channel !== undefined) ksChannel = p.channel ?? "";
      ksTitle = p.title;
      ksMessage = p.message;
    }
    prefillSource = p.source;
  });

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

  <PlaybookStrip {data} />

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
                {@const mode = ks ? modeOf(ks) : null}
                <div class="ks-tile" class:paused={mode === "paused"} class:degraded={mode !== null && mode !== "paused"}>
                  <span class="dot {mode === null ? 'ok' : mode === 'paused' ? 'danger' : 'warn'}"></span>
                  <div class="grow ks-text">
                    <div class="mono ks-scope truncate" title={scope}>
                      {#if scope.startsWith("page:")}<span class="faint">page:</span>{scope.slice(5)}{:else}{scope}{/if}
                      {#if mode && mode !== "paused"}<span class="pill square {SCOPE_MODE_TONE[mode]} mode-pill">{SCOPE_MODE_LABEL[mode]}</span>{/if}
                    </div>
                    <div class="ks-meta truncate" title={ks?.message ?? undefined}>
                      {#if ks}
                        {SCOPE_MODE_LABEL[modeOf(ks)]}{#if ks.belowBuild} · &lt;{ks.belowBuild}{/if}{#if ks.belowPack} · pack &lt;v{ks.belowPack}{/if}{#if ks.channel} · {ks.channel} only{/if}{#if ks.expiresAt} · ends {formatRelative(ks.expiresAt)}{/if}{#if ks.title || ks.message} · {ks.title ?? ks.message}{/if}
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
        <span class="pill neutral num">{notices.length - scheduledCount} live</span>
        {#if scheduledCount > 0}<span class="pill info num"><Icon name="clock" size={11} />{scheduledCount} scheduled</span>{/if}
        <button type="button" class="sm" onclick={() => openNotice()}>
          <Icon name="plus" size={12} />
          New
        </button>
      </div>
    </div>

    {#if notices.length === 0}
      <div class="empty">
        <span class="empty-icon"><Icon name="megaphone" size={18} /></span>
        <strong>No notices live</strong>
        <p>Publish one to warn students about an outage, a VTOP change or a required update.</p>
        <button type="button" class="sm primary" onclick={() => openNotice()}><Icon name="plus" size={12} />Create notice</button>
      </div>
    {:else}
      <ul class="notices">
        {#each notices as n (n.id)}
          <li class="notice sev-{sevTone(n.severity)}" class:scheduled={n.scheduled}>
            <span class="n-icon"><Icon name={sevIcon(n.severity)} size={15} /></span>
            <div class="grow n-main">
              <div class="row nowrap n-top">
                <strong class="truncate">{n.title}</strong>
                <span class="pill square {sevTone(n.severity)}">{n.severity}</span>
                {#if !n.dismissible}<span class="pill square neutral">sticky</span>{/if}
                {#if n.scheduled && n.startsAt}
                  <span class="pill info" title={formatDateTime(n.startsAt)}><Icon name="clock" size={11} />Scheduled · starts {formatRelative(n.startsAt)}</span>
                {/if}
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

  <ConfigSimulator {data} />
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
    <Field class="field">
      <FieldLabel>Linked notice <span class="opt">Optional</span></FieldLabel>
      <Picker bind:value={vpNoticeId} items={noticeItems(vpNoticeId)} />
    </Field>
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
  {#if prefillSource}
    <div class="banner info"><Icon name="inbox" size={14} /><span>Prefilled from {prefillSource}. Check the scope and build before pausing.</span></div>
  {/if}
  <div class="form-section">
    <Field class="field">
      <FieldLabel>Scope</FieldLabel>
      <Picker bind:value={ksScope} mono items={scopeItems} />
      {#if activeSwitches.has(ksScope)}
        <FieldDescription class="hint">Already has a rule. Saving replaces its settings.</FieldDescription>
      {/if}
    </Field>
    <Field class="field">
      <FieldLabel>Mode</FieldLabel>
      <Picker
        bind:value={() => ksMode, (v) => (ksMode = SCOPE_MODES.find((m) => m === v) ?? "paused")}
        items={SCOPE_MODES.map((m) => ({ value: m, label: SCOPE_MODE_LABEL[m] }))}
      />
      <FieldDescription class="hint">{SCOPE_MODE_HINT[ksMode]}</FieldDescription>
    </Field>
    <div class="form-grid">
      <div class="field">
        <label for="ks-below">Only builds below <span class="opt">Blank = all</span></label>
        <input id="ks-below" class="mono" inputmode="numeric" placeholder="All builds" bind:value={ksBelowBuild} />
      </div>
      <div class="field">
        <label for="ks-below-pack">Only packs below <span class="opt">Blank = all</span></label>
        <input id="ks-below-pack" class="mono" inputmode="numeric" placeholder="All packs" bind:value={ksBelowPack} />
      </div>
      <Field class="field span-2">
        <FieldLabel>Pack channel</FieldLabel>
        <Picker bind:value={ksChannel} items={[{ value: "", label: "All channels" }, ...PACK_CHANNELS.map((c) => ({ value: c, label: CHANNEL_LABEL[c] }))]} />
        <FieldDescription class="hint">With a pack threshold, publishing a fixed pack resumes the scope without a new app build.</FieldDescription>
      </Field>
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
    <Field class="field">
      <FieldLabel>Linked notice <span class="opt">Optional</span></FieldLabel>
      <Picker bind:value={ksNoticeId} items={noticeItems(ksNoticeId)} />
    </Field>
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
    <button type="submit" class={ksMode === "paused" ? "danger-solid" : "primary"} disabled={busy === "ks:add" || !ksScope}>
      <Icon name={ksMode === "paused" ? "pause" : "sliders"} size={12} />
      {ksMode === "paused" ? "Pause scope" : `Set ${SCOPE_MODE_LABEL[ksMode].toLowerCase()}`}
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
  {#if prefillSource}
    <div class="banner info"><Icon name="inbox" size={14} /><span>Prefilled from {prefillSource}. Edit the wording before publishing.</span></div>
  {/if}
  <div class="form-section">
    <span class="section-label">Content</span>
    <div class="field">
      <span class="label">Severity</span>
      <ToggleGroup
        class="seg full"
        aria-label="Severity"
        deselectable={false}
        bind:value={() => [noticeSeverity], (next) => (noticeSeverity = SEVERITIES.find((s) => s.id === next[0])?.id ?? noticeSeverity)}
      >
        {#each SEVERITIES as s (s.id)}
          <Toggle type="button" class="sev-btn sev-{sevTone(s.id)}" value={s.id}>
            <Icon name={s.icon} size={13} />
            {s.label}
          </Toggle>
        {/each}
      </ToggleGroup>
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
  </div>

  <div class="form-section">
    <span class="section-label">Live preview</span>
    <NoticePreview
      severity={noticeSeverity}
      title={noticeTitle}
      shortMessage={noticeShort}
      body={noticeBody}
      dismissible={noticeDismissible}
      actionLabel={noticeActionLabel}
      belowBuild={noticeBelowBuild.trim() !== ""}
    />
  </div>

  <div class="form-section">
    <span class="section-label">Targeting</span>
    <div class="field">
      <span class="label">Channels</span>
      <ToggleGroup
        class="chips"
        aria-label="Channels"
        multiple
        bind:value={() => noticeChannels, (next) => (noticeChannels = CHANNELS.filter((c) => next.includes(c)))}
      >
        {#each CHANNELS as c (c)}
          <Toggle type="button" class="chip" value={c}>
            {#if noticeChannels.includes(c)}<Icon name="check" size={12} />{/if}
            {c}
          </Toggle>
        {/each}
      </ToggleGroup>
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
      <ToggleGroup class="chips scope-chips" aria-label="Affected scopes" multiple bind:value={noticeScopes}>
        {#each scopeChoices as s (s)}
          <Toggle type="button" class="chip mono" value={s}>{s}</Toggle>
        {/each}
      </ToggleGroup>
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
      <label for="n-start">Start time <span class="opt">Blank = immediately</span></label>
      <div class="row nowrap">
        <input id="n-start" type="datetime-local" class="start-input" bind:value={noticeStartsAt} />
        {#if noticeStartsAt}
          {@const at = fromLocalInput(noticeStartsAt)}
          <span class="hint grow">{at ? (at > Date.now() / 1000 ? `Starts ${formatRelative(at)}` : "Already started") : "Invalid date"}</span>
          <button type="button" class="sm ghost" onclick={() => (noticeStartsAt = "")}>Clear</button>
        {/if}
      </div>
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
  .ks-tile.degraded {
    background: linear-gradient(90deg, var(--warn-soft), transparent 90%), var(--surface-2);
    border-color: var(--warn-line);
  }
  .ks-tile.degraded .ks-meta {
    color: var(--warn-fg);
  }
  .mode-pill {
    margin-left: 6px;
    font-family: var(--sans);
    vertical-align: 1px;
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
  :global(.sev-info) {
    --sev: var(--info);
    --sev-soft: var(--info-soft);
    --sev-line: var(--info-line);
  }
  :global(.sev-warn) {
    --sev: var(--warn);
    --sev-soft: var(--warn-soft);
    --sev-line: var(--warn-line);
  }
  :global(.sev-danger) {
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
  :global(.sev-btn) {
    gap: 6px;
  }
  :global(.sev-btn[aria-pressed="true"]) {
    color: var(--sev) !important;
    background: var(--sev-soft) !important;
    border-color: var(--sev-line) !important;
  }
  .notice.scheduled {
    background: repeating-linear-gradient(135deg, transparent 0 8px, rgba(90, 169, 247, 0.03) 8px 16px);
  }
  .notice.scheduled::before {
    opacity: 0.45;
  }
  .start-input {
    max-width: 240px;
    height: 30px;
  }
  :global(.scope-chips) {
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
