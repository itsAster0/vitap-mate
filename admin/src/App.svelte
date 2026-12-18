<script lang="ts">
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { DialogShortcut, DialogTrigger } from "@ui-sdk/svelte/dialog";
  import { fade } from "svelte/transition";
  import AccountsPanel from "./components/AccountsPanel.svelte";
  import AnalyticsPanel from "./components/AnalyticsPanel.svelte";
  import CommandPalette from "./components/CommandPalette.svelte";
  import CommunityCms from "./components/CommunityCms.svelte";
  import ConfirmHost from "./components/ConfirmHost.svelte";
  import ControlPanel from "./components/ControlPanel.svelte";
  import Emblem from "./components/Emblem.svelte";
  import FeedbackInbox from "./components/FeedbackInbox.svelte";
  import HealthPanel from "./components/HealthPanel.svelte";
  import Icon from "./components/Icon.svelte";
  import InvitesPanel from "./components/InvitesPanel.svelte";
  import ReleasesPanel from "./components/ReleasesPanel.svelte";
  import ScriptPacksPanel from "./components/ScriptPacksPanel.svelte";
  import Toast from "./components/Toast.svelte";
  import { auth } from "./lib/auth.svelte";
  import { useQuery } from "./lib/convex.svelte";
  import { NAV_GROUPS, NAV_ITEMS, paletteDialog } from "./lib/nav";
  import { router, type SectionId } from "./lib/route.svelte";
  import type { AdminOverview, AdminScriptPacksOverview } from "./lib/types";


  const active = $derived(router.section);
  let navOpen = $state(false);
  let serverInput = $state(auth.serverUrl);
  let showServer = $state(false);

  const overviewQ = useQuery<AdminOverview>("overview");
  // Same subscription the Script Packs panel opens, so the badge costs nothing extra.
  const packsQ = useQuery<AdminScriptPacksOverview>("scriptPacksOverview");

  function go(id: SectionId) {
    navOpen = false;
    router.go(id);
  }

  function badgeFor(id: SectionId): { n: number; tone: "warn" | "danger" | "accent" } | null {
    const d = overviewQ.data;
    if (!d) return null;
    const map: Partial<Record<SectionId, { n: number; tone: "warn" | "danger" | "accent" }>> = {
      control: { n: d.config.killSwitches.length, tone: "danger" },
      community: { n: d.counts.pendingApps, tone: "warn" },
      invites: { n: d.counts.pendingInvites, tone: "warn" },
      feedback: { n: d.counts.openFeedback, tone: "accent" },
      releases: { n: d.counts.pendingReleases, tone: "warn" },
      packs: {
        n: (packsQ.data?.alerts.length ?? 0) + (packsQ.data?.autoFrozen?.length ?? 0) + (packsQ.data?.errorAlerts?.length ?? 0),
        tone: "danger",
      },
    };
    const badge = map[id];
    return badge && badge.n > 0 ? badge : null;
  }

  const connection = $derived.by(() => {
    if (overviewQ.error) return { tone: "danger", label: "Disconnected" } as const;
    if (overviewQ.data) return { tone: "ok", label: "Live" } as const;
    return { tone: "warn", label: "Connecting" } as const;
  });

  const serverHost = $derived.by(() => {
    try {
      return new URL(auth.serverUrl).host;
    } catch {
      return auth.serverUrl;
    }
  });

  function signIn(e: SubmitEvent) {
    e.preventDefault();
    if (serverInput.trim() && serverInput.trim() !== auth.serverUrl) auth.setServerUrl(serverInput);
    auth.startLogin();
  }

  function onKeydown(e: KeyboardEvent) {
    if (!auth.session || e.metaKey || e.ctrlKey || e.altKey) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) return;
    if (document.querySelector("[aria-modal='true'], dialog[open]")) return;
    const item = NAV_ITEMS.find((i) => i.key === e.key);
    if (item) {
      e.preventDefault();
      go(item.id);
    }
  }
</script>

<svelte:window onkeydown={onKeydown} onhashchange={() => router.sync()} />

{#if !auth.session}
  <main class="login-shell">
    <div class="login-glow" aria-hidden="true"></div>
    <div class="login-card card" in:fade={{ duration: 220 }}>
      <div class="login-brand">
        <Emblem size={44} />
        <div>
          <h1>Vitap Mate</h1>
          <p>Admin console</p>
        </div>
      </div>

      <p class="login-copy">
        Run flags, releases, invites and student feedback. Sign in with the Discord account set as admin on
        the backend.
      </p>

      {#if auth.authError}
        <div class="banner danger" role="alert">
          <Icon name="alert-circle" size={15} />
          <span>{auth.authError}</span>
        </div>
      {/if}

      {#if auth.exchanging}
        <div class="exchanging">
          <Icon name="refresh" size={15} class="spin" />
          <span>Completing Discord sign-in…</span>
        </div>
      {:else}
        <form class="stack-sm" onsubmit={signIn}>
          <button type="submit" class="discord-btn lg">
            <Icon name="discord" size={18} />
            <span>Continue with Discord</span>
          </button>

          <Collapsible class="server-box" bind:open={showServer}>
            <CollapsibleTrigger type="button" class="server-toggle">
              <Icon name="server" size={13} />
              <span class="faint">Backend</span>
              <span class="mono truncate grow srv-host">{serverHost}</span>
              <Icon name={showServer ? "chevron-up" : "chevron-down"} size={13} />
            </CollapsibleTrigger>
            <CollapsiblePanel class="srv-panel">
              <div class="field srv-field">
                <label for="srv-url">Convex backend URL</label>
                <input id="srv-url" class="mono" type="url" required bind:value={serverInput} placeholder="https://vmate.aster0.dev" />
                <span class="hint">Saved locally. Used for sign-in and all live queries.</span>
              </div>
            </CollapsiblePanel>
          </Collapsible>
        </form>
      {/if}

      <div class="login-foot">
        <Icon name="lock" size={12} />
        <span>Access is limited to the Discord user set as admin on the backend.</span>
      </div>
    </div>
  </main>
{:else}
  <div class="app-shell">
    <header class="mobile-bar">
      <button type="button" class="ghost icon" aria-label="Open navigation" onclick={() => (navOpen = true)}>
        <Icon name="menu" size={18} />
      </button>
      <div class="row nowrap">
        <Emblem size={22} />
        <strong>Vitap Mate</strong>
      </div>
      <div class="row nowrap">
        <DialogTrigger controller={paletteDialog} type="button" class="ghost icon" aria-label="Search and run commands">
          <Icon name="search" size={17} />
        </DialogTrigger>
        <span class="dot {connection.tone}" class:pulse={connection.tone === "ok"} title={connection.label}></span>
      </div>
    </header>

    {#if navOpen}
      <button
        type="button"
        class="nav-scrim"
        aria-label="Close navigation"
        tabindex="-1"
        onclick={() => (navOpen = false)}
        transition:fade={{ duration: 150 }}
      ></button>
    {/if}

    <aside class="sidebar" class:open={navOpen}>
      <div class="sb-brand">
        <Emblem size={28} />
        <div class="grow">
          <div class="sb-name">Vitap Mate</div>
          <div class="sb-tag">Admin console</div>
        </div>
      </div>

      <div class="sb-conn" title={auth.serverUrl}>
        <span class="dot {connection.tone}" class:pulse={connection.tone === "ok"}></span>
        <span class="sb-conn-label">{connection.label}</span>
        <span class="mono truncate grow sb-host">{serverHost}</span>
      </div>

      <DialogTrigger controller={paletteDialog} shortcut="mod+k" type="button" class="sb-search">
        <Icon name="search" size={14} />
        <span class="grow sb-search-label">Search or jump to…</span>
        <DialogShortcut class="kbd" />
      </DialogTrigger>

      <nav class="nav" aria-label="Sections">
        {#each NAV_GROUPS as group (group.label)}
          <div class="nav-group">
            <div class="nav-group-label">{group.label}</div>
            {#each group.items as item (item.id)}
              {@const badge = badgeFor(item.id)}
              <button
                type="button"
                class="nav-item"
                class:active={active === item.id}
                aria-current={active === item.id ? "page" : undefined}
                onclick={() => go(item.id)}
              >
                <Icon name={item.icon} size={16} />
                <span class="grow nav-label">{item.label}</span>
                {#if badge}
                  <span class="count {badge.tone}">{badge.n}</span>
                {:else}
                  <span class="nav-key">{item.key}</span>
                {/if}
              </button>
            {/each}
          </div>
        {/each}
      </nav>

      <div class="sb-user">
        <span class="avatar">{auth.session.user.username.slice(0, 1).toUpperCase()}</span>
        <div class="grow" style="min-width: 0;">
          <div class="truncate sb-username">{auth.session.user.username}</div>
          <div class="mono truncate faint sb-uid">{auth.session.user.id}</div>
        </div>
        <button type="button" class="ghost icon sm" title="Sign out" aria-label="Sign out" onclick={() => auth.logout()}>
          <Icon name="logout" size={15} />
        </button>
      </div>
    </aside>

    <main class="content" class:wide={active === "feedback" || active === "accounts"}>
      {#if overviewQ.error}
        <div class="banner danger conn-error" role="alert">
          <Icon name="alert-circle" size={15} />
          <span class="grow">{overviewQ.error}</span>
        </div>
      {/if}

      {#key active}
        <div class="page" in:fade={{ duration: 160 }}>
          {#if active === "control"}
            {#if overviewQ.data}
              <ControlPanel data={overviewQ.data} />
            {:else}
              <div class="boot">
                <div class="skeleton" style="height: 56px;"></div>
                <div class="skeleton" style="height: 84px;"></div>
                <div class="boot-grid">
                  <div class="skeleton" style="height: 220px;"></div>
                  <div class="skeleton" style="height: 220px;"></div>
                </div>
              </div>
            {/if}
          {:else if active === "community"}
            <CommunityCms />
          {:else if active === "invites"}
            <InvitesPanel />
          {:else if active === "feedback"}
            <FeedbackInbox shortId={router.param} />
          {:else if active === "accounts"}
            <AccountsPanel regno={router.param} />
          {:else if active === "releases"}
            <ReleasesPanel />
          {:else if active === "packs"}
            <ScriptPacksPanel overview={overviewQ.data} param={router.param} />
          {:else if active === "analytics"}
            <AnalyticsPanel />
          {:else if active === "system"}
            <HealthPanel />
          {/if}
        </div>
      {/key}
    </main>
  </div>
{/if}

{#if auth.session}<CommandPalette />{/if}
<ConfirmHost />
<Toast />

<style>
  /* ---------- Login ---------- */
  .login-shell {
    position: relative;
    min-height: 100vh;
    display: grid;
    place-items: center;
    padding: 24px;
    overflow: hidden;
    background-image:
      linear-gradient(var(--hairline) 1px, transparent 1px),
      linear-gradient(90deg, var(--hairline) 1px, transparent 1px);
    background-size: 44px 44px;
    background-position: center center;
  }
  .login-shell::after {
    content: "";
    position: absolute;
    inset: 0;
    background: radial-gradient(ellipse 60% 55% at 50% 45%, transparent 0%, var(--bg) 75%);
    pointer-events: none;
  }
  .login-glow {
    position: absolute;
    width: 560px;
    height: 360px;
    left: 50%;
    top: 38%;
    transform: translate(-50%, -50%);
    background: radial-gradient(closest-side, rgba(124, 114, 255, 0.2), transparent);
    filter: blur(20px);
    pointer-events: none;
  }
  .login-card {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: 400px;
    padding: 28px;
    display: flex;
    flex-direction: column;
    gap: 18px;
    background: linear-gradient(180deg, rgba(23, 25, 31, 0.92), rgba(17, 18, 22, 0.96));
    backdrop-filter: blur(10px);
    border-color: var(--border-strong);
    box-shadow: var(--shadow-lg);
  }
  .login-brand {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .login-brand h1 {
    font-size: 19px;
    letter-spacing: -0.025em;
  }
  .login-brand p {
    font-size: 12.5px;
    color: var(--text-3);
  }
  .login-copy {
    font-size: 13px;
    color: var(--text-2);
    line-height: 1.55;
  }
  .discord-btn {
    width: 100%;
    gap: 10px;
    background: linear-gradient(180deg, #6974f4, #4f5be3);
    border-color: rgba(150, 160, 255, 0.45);
    color: #fff;
    font-weight: 600;
    box-shadow:
      0 1px 0 rgba(255, 255, 255, 0.2) inset,
      0 6px 18px -6px rgba(88, 101, 242, 0.6);
  }
  .discord-btn:hover:not(:disabled) {
    background: linear-gradient(180deg, #7580f6, #5965ea);
    border-color: rgba(170, 178, 255, 0.6);
  }
  .exchanging {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    height: 40px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-2);
  }
  :global(.server-box) {
    border: 1px solid var(--hairline);
    border-radius: var(--radius-sm);
    transition:
      border-color 0.15s,
      background 0.15s;
  }
  :global(.server-box[data-open]) {
    border-color: var(--border);
    background: var(--bg-sunken);
  }
  :global(.server-toggle) {
    width: 100%;
    height: 32px;
    justify-content: flex-start;
    gap: 8px;
    padding: 0 10px;
    background: transparent;
    border: none;
    box-shadow: none;
    color: var(--text-3);
    font-size: 12px;
  }
  :global(.server-toggle:hover:not(:disabled)) {
    background: transparent;
    color: var(--text-2);
  }
  .srv-host {
    text-align: left;
    color: var(--text-2);
    font-size: 11.5px;
  }
  :global(.srv-panel) {
    height: var(--collapsible-panel-height);
    overflow: hidden;
    transition: height 0.2s var(--ease-out);
  }
  :global(.srv-panel:is([data-starting-style], [data-ending-style])) {
    height: 0;
  }
  .srv-field {
    padding: 4px 10px 12px;
  }
  .login-foot {
    display: flex;
    align-items: center;
    gap: 7px;
    padding-top: 14px;
    border-top: 1px solid var(--hairline);
    font-size: 11.5px;
    color: var(--text-3);
  }

  /* ---------- Shell ---------- */
  .app-shell {
    display: grid;
    grid-template-columns: 244px minmax(0, 1fr);
    min-height: 100vh;
  }
  .sidebar {
    position: sticky;
    top: 0;
    height: 100vh;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px 12px 12px;
    background: var(--bg-sunken);
    border-right: 1px solid var(--hairline);
    z-index: 50;
  }
  .sb-brand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 2px 6px;
  }
  .sb-name {
    font-weight: 600;
    font-size: 13.5px;
    letter-spacing: -0.01em;
  }
  .sb-tag {
    font-size: 11.5px;
    color: var(--text-3);
  }
  .sb-conn {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 2px;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--surface);
    font-size: 11.5px;
  }
  .sb-conn .dot {
    width: 6px;
    height: 6px;
  }
  .sb-conn-label {
    color: var(--text-2);
    font-weight: 500;
  }
  .sb-host {
    text-align: right;
    color: var(--text-3);
    font-size: 11px;
  }
  :global(.sb-search) {
    height: 32px;
    margin: 0 2px;
    justify-content: flex-start;
    gap: 8px;
    padding: 0 6px 0 10px;
    background: var(--surface);
    border: 1px solid var(--hairline);
    box-shadow: none;
    color: var(--text-3);
    font-weight: 400;
    font-size: 12.5px;
  }
  :global(.sb-search:hover:not(:disabled)) {
    background: var(--surface-hover);
    border-color: var(--border);
    color: var(--text-2);
  }
  .sb-search-label {
    text-align: left;
  }
  .nav {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow-y: auto;
    padding-top: 4px;
  }
  .nav-group {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .nav-group-label {
    padding: 0 10px 6px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-3);
  }
  .nav-item {
    position: relative;
    width: 100%;
    height: 32px;
    justify-content: flex-start;
    gap: 10px;
    padding: 0 8px 0 10px;
    background: transparent;
    border: 1px solid transparent;
    box-shadow: none;
    color: var(--text-2);
    font-weight: 500;
  }
  .nav-item:hover:not(:disabled) {
    background: var(--surface-hover);
    border-color: transparent;
    color: var(--text);
  }
  .nav-item.active {
    background: var(--surface-2);
    border-color: var(--border);
    color: var(--text);
    box-shadow: var(--shadow-sm);
  }
  .nav-item.active::before {
    content: "";
    position: absolute;
    left: -13px;
    top: 8px;
    bottom: 8px;
    width: 2px;
    border-radius: 0 2px 2px 0;
    background: var(--accent);
  }
  .nav-item.active :global(svg) {
    color: var(--accent-fg);
  }
  .nav-label {
    text-align: left;
  }
  .nav-key {
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--text-3);
    opacity: 0;
    transition: opacity 0.15s;
  }
  .nav-item:hover .nav-key {
    opacity: 1;
  }
  .sb-user {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 6px 2px;
    border-top: 1px solid var(--hairline);
  }
  .avatar {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: linear-gradient(135deg, #4a4f9e, #2b2e59);
    border: 1px solid var(--border-strong);
    color: #dfe0ff;
    font-weight: 600;
    font-size: 12px;
    flex-shrink: 0;
  }
  .sb-username {
    font-weight: 500;
    font-size: 12.5px;
  }
  .sb-uid {
    font-size: 10.5px;
  }

  .content {
    min-width: 0;
    width: 100%;
    max-width: 1240px;
    margin: 0 auto;
    padding: 24px 32px 48px;
  }
  .content.wide {
    max-width: 1440px;
  }
  .conn-error {
    margin-bottom: 16px;
  }
  .boot {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .boot-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
  }

  .mobile-bar,
  .nav-scrim {
    display: none;
  }

  @media (max-width: 880px) {
    .app-shell {
      grid-template-columns: 1fr;
    }
    .mobile-bar {
      position: sticky;
      top: 0;
      z-index: 40;
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      height: 52px;
      padding: 0 12px;
      background: rgba(11, 12, 15, 0.86);
      backdrop-filter: blur(10px);
      border-bottom: 1px solid var(--hairline);
    }
    .sidebar {
      position: fixed;
      left: 0;
      top: 0;
      bottom: 0;
      width: 264px;
      transform: translateX(-100%);
      transition: transform 0.25s var(--ease-out);
      box-shadow: var(--shadow-lg);
      z-index: 60;
    }
    .sidebar.open {
      transform: translateX(0);
    }
    .nav-scrim {
      display: block;
      position: fixed;
      inset: 0;
      z-index: 55;
      width: 100%;
      height: 100%;
      border: none;
      border-radius: 0;
      background: rgba(4, 5, 8, 0.6);
      box-shadow: none;
    }
    .content {
      padding: 18px 16px 40px;
    }
    .boot-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
