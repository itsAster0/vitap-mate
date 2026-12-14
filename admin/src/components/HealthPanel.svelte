<script lang="ts" module>
  import type { AdminAuditEntry, AdminSystemHealth, SweepKind } from "../lib/types";

  type Tone = "ok" | "warn" | "danger" | "info" | "accent" | "neutral";

  const ENV_LABEL: Record<Exclude<keyof AdminSystemHealth["env"], "proxyUrl">, string> = {
    engine: "Engine",
    verifier: "Verifier",
    proxy: "Proxy",
    firebase: "Firebase",
    play: "Google Play",
    github: "GitHub",
    discordBot: "Discord bot",
    discordGuild: "Discord guild",
  };
  const ENV_KEYS = Object.keys(ENV_LABEL) as Array<keyof typeof ENV_LABEL>;

  const COUNT_LABEL: Record<keyof AdminSystemHealth["counts"], string> = {
    accounts: "Accounts",
    devices: "Devices",
    accessKeys: "Access keys",
    mailboxes: "Mailboxes",
    feedbackThreads: "Feedback threads",
    releases: "Releases",
    invites: "Invites",
    auditLog: "Audit log",
  };
  const COUNT_KEYS = Object.keys(COUNT_LABEL) as Array<keyof AdminSystemHealth["counts"]>;

  const SWEEPS: Array<{ kind: SweepKind; label: string; body: string }> = [
    {
      kind: "fiveMinutes",
      label: "5-minute sweep",
      body: "Deletes expired proof tickets, pairings, OAuth requests and codes, feedback logs, admin sign-in codes and old session requests.",
    },
    {
      kind: "quarter",
      label: "Quarter-hour sweep",
      body: "Clears expired OTP inbox rows and mailbox confirmations, due account cleanups, expired demo phones, stale OAuth clients, old invite requests and audit rows.",
    },
  ];

  const PROBE_ORDER = ["engine", "verifier", "proxy", "vtop"];
  const PROBE_LABEL: Record<string, string> = {
    engine: "vtop-engine",
    verifier: "vtop-verifier",
    proxy: "Proxy Worker",
    vtop: "VIT-AP VTOP",
  };

  function actionTone(action: string): Tone {
    if (/revoke|unlink|clear|kill_switch\.set|remove/.test(action)) return "danger";
    if (/^ci\.|^releases\.|publish/.test(action)) return "accent";
    if (/allow|auto_accept/.test(action)) return "ok";
    if (/sweep|test_push|send_push/.test(action)) return "info";
    return "neutral";
  }

  function dayLabel(at: number): string {
    const d = new Date(at * 1000);
    const today = new Date();
    const yesterday = new Date(today.getTime() - 86_400_000);
    if (d.toDateString() === today.toDateString()) return "Today";
    if (d.toDateString() === yesterday.toDateString()) return "Yesterday";
    return d.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
  }

  function groupByDay(rows: AdminAuditEntry[]): Array<{ day: string; rows: AdminAuditEntry[] }> {
    const out: Array<{ day: string; rows: AdminAuditEntry[] }> = [];
    for (const r of rows) {
      const day = dayLabel(r.at);
      const last = out.at(-1);
      if (last && last.day === day) last.rows.push(r);
      else out.push({ day, rows: [r] });
    }
    return out;
  }

  const pct = (part: number, total: number) => (total > 0 ? Math.round((part / total) * 100) : 0);
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { Input, InputClear, InputGroup } from "@ui-sdk/svelte/input";
  import { Meter, MeterIndicator, MeterTrack } from "@ui-sdk/svelte/meter";
  import { Tabs, TabsIndicator, TabsList, TabsPanel, TabsTab } from "@ui-sdk/svelte/tabs";
  import { Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/svelte/tooltip";
  import { confirmAction } from "../lib/confirm.svelte";
  import { callAdmin, toasts, useQuery } from "../lib/convex.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import { router } from "../lib/route.svelte";
  import type { AdminProbeResult } from "../lib/types";
  import DiscordConfigPanel from "./DiscordConfigPanel.svelte";
  import Icon from "./Icon.svelte";
  import PageHeader from "./PageHeader.svelte";

  type Tab = "live" | "audit" | "discord";
  const TABS: Tab[] = ["live", "audit", "discord"];
  const tabFromParam = (p: string | null): Tab => TABS.find((t) => t === p) ?? "live";

  let tab = $state<Tab>(tabFromParam(router.param));
  let probes = $state<AdminProbeResult | null>(null);
  let probing = $state(false);
  let sweeping = $state<SweepKind | null>(null);
  let auditLimit = $state(80);
  let auditSearch = $state("");

  const healthQ = useQuery<AdminSystemHealth>("systemHealth");
  const auditQ = useQuery<AdminAuditEntry[]>("auditLog", () => (tab === "audit" ? { limit: auditLimit } : null));

  const probeCards = $derived(
    PROBE_ORDER.map((id) => ({ id, label: PROBE_LABEL[id], result: probes?.services.find((s) => s.id === id) ?? null })),
  );

  const auditRows = $derived.by(() => {
    const rows = auditQ.data ?? [];
    const needle = auditSearch.trim().toLowerCase();
    if (!needle) return rows;
    return rows.filter((r) =>
      [r.action, r.summary, r.target ?? "", r.actorName ?? "", r.actor, r.details ?? ""].some((s) => s.toLowerCase().includes(needle)),
    );
  });
  const auditGroups = $derived(groupByDay(auditRows));

  async function runProbes() {
    probing = true;
    const res = await callAdmin<AdminProbeResult>("probeServices", {});
    probing = false;
    if (res) probes = res;
  }

  async function runSweep(s: (typeof SWEEPS)[number]) {
    const ok = await confirmAction({
      title: `Run the ${s.label.toLowerCase()} now?`,
      body: s.body,
      details: ["Runs the same cleanup the cron runs, once, right now.", "The run is written to the audit log."],
      confirmLabel: `Run ${s.label.toLowerCase()}`,
      tone: "warn",
    });
    if (!ok) return;
    sweeping = s.kind;
    const res = await callAdmin<{ ok: true; kind: string }>("runSweep", { kind: s.kind });
    sweeping = null;
    if (res) toasts.ok(`Ran the ${s.label.toLowerCase()}`);
  }

  // `#/system/audit` and `#/system/discord` deep-link a tab (the command palette uses them).
  $effect(() => {
    tab = tabFromParam(router.param);
  });

  function setTab(v: string | null) {
    const next = TABS.find((t) => t === v);
    if (!next) return;
    tab = next;
    router.go("system", next === "live" ? null : next);
  }

  onMount(() => {
    void runProbes();
  });
</script>

{#snippet stat(label: string, value: number, tone: Tone = "neutral", hint: string | null = null)}
  <div class="stat {tone}">
    <span class="stat-label">{label}</span>
    <span class="stat-value num">{value.toLocaleString()}</span>
    {#if hint}<span class="stat-hint faint">{hint}</span>{/if}
  </div>
{/snippet}

<PageHeader icon="activity" title="System" subtitle="Service probes, live queues, error spikes and every admin action.">
  {#if healthQ.data}
    {@const missing = ENV_KEYS.filter((k) => !healthQ.data?.env[k]).length}
    <span class="pill {missing > 0 ? 'warn' : 'ok'}">
      <Icon name={missing > 0 ? "alert" : "check"} size={11} />{missing > 0 ? `${missing} not configured` : "All configured"}
    </span>
  {/if}
</PageHeader>

<Tabs class="health-tabs" bind:value={() => tab, setTab}>
  <TabsList class="ui-tabs-list" aria-label="System view">
    <TabsTab class="ui-tabs-tab" value="live"><Icon name="activity" size={13} />Live health</TabsTab>
    <TabsTab class="ui-tabs-tab" value="audit"><Icon name="history" size={13} />Audit log</TabsTab>
    <TabsTab class="ui-tabs-tab" value="discord"><Icon name="discord" size={13} />Discord</TabsTab>
    <TabsIndicator class="ui-tabs-indicator" />
  </TabsList>

  <TabsPanel value="live" class="stack panel">
    <section class="card">
      <header class="card-head">
        <div>
          <h3><span class="card-title-icon"><Icon name="server" size={14} /></span>Service probes</h3>
          <div class="sub">
            {#if probes}Probed <span title={formatDateTime(probes.probedAt)}>{formatRelative(probes.probedAt)}</span>{:else}Pinging each service from Convex…{/if}
          </div>
        </div>
        <button type="button" class="sm" disabled={probing} onclick={runProbes}>
          <Icon name="refresh" size={12} class={probing ? "spin" : ""} />{probing ? "Probing…" : "Run probes"}
        </button>
      </header>
      <div class="probe-grid">
        {#each probeCards as p (p.id)}
          {@const r = p.result}
          {@const tone = !r ? "neutral" : !r.configured ? "warn" : r.ok ? "ok" : "danger"}
          <div class="probe {tone}" aria-busy={probing && !r}>
            <div class="row between nowrap">
              <span class="row nowrap probe-name"><span class="dot {tone === 'neutral' ? '' : tone}" class:pulse={tone === "ok"}></span>{r?.label ?? p.label}</span>
              <span class="pill square {tone}">
                {#if !r}{probing ? "Probing" : "Not run"}{:else if !r.configured}Not configured{:else if r.ok}Up{:else}Down{/if}
              </span>
            </div>
            <div class="probe-metrics">
              <div><span class="faint small">HTTP</span><span class="mono">{r?.status ?? "—"}</span></div>
              <div>
                <span class="faint small">Latency</span>
                <span class="num">{r?.latencyMs !== null && r?.latencyMs !== undefined ? `${r.latencyMs} ms` : "—"}</span>
              </div>
            </div>
            {#if r?.error}<div class="probe-err mono small" title={r.error}>{r.error}</div>{/if}
          </div>
        {/each}
      </div>
    </section>

    {#if healthQ.loading && !healthQ.data}
      <div class="skeleton" style="height: 64px;"></div>
      <div class="pipe-grid">
        {#each [1, 2, 3, 4] as n (n)}<div class="skeleton" style="height: 180px;"></div>{/each}
      </div>
    {:else if healthQ.error && !healthQ.data}
      <div class="banner danger"><Icon name="alert-circle" size={14} /><span>{healthQ.error}</span></div>
    {:else if healthQ.data}
      {@const h = healthQ.data}
      {@const sr = h.queues.sessionRequests}
      {@const si = h.queues.signIns24h}
      {@const pt = h.queues.proofTickets}
      {@const failRate = pct(si.failed, si.total)}

      <section class="card">
        <header class="card-head">
          <h3><span class="card-title-icon"><Icon name="shield" size={14} /></span>Environment</h3>
          {#if h.env.proxyUrl}<span class="mono faint small truncate">{h.env.proxyUrl}</span>{/if}
        </header>
        <div class="env">
          {#each ENV_KEYS as k (k)}
            <span class="pill {h.env[k] ? 'ok' : 'warn'}">
              <Icon name={h.env[k] ? "check" : "x"} size={11} />{ENV_LABEL[k]}
            </span>
          {/each}
        </div>
      </section>

      <div class="pipe-grid">
        <section class="card">
          <header class="card-head">
            <h3><span class="card-title-icon"><Icon name="key" size={14} /></span>Session requests</h3>
            {#if sr.error > 0}<span class="count danger">{sr.error} errors</span>{/if}
          </header>
          <div class="stats">
            {@render stat("Pending", sr.pending, sr.pending > 0 ? "warn" : "neutral")}
            {@render stat("Success", sr.success, "ok")}
            {@render stat("Error", sr.error, sr.error > 0 ? "danger" : "neutral")}
            {@render stat("Expired", sr.expired)}
          </div>
          <div class="split-line faint small">
            <span><Icon name="globe" size={11} /> Extension <span class="num">{sr.viaExtension}</span></span>
            <span><Icon name="terminal" size={11} /> MCP <span class="num">{sr.viaMcp}</span></span>
          </div>
          {#if sr.recentErrors.length > 0}
            <ul class="errs">
              {#each sr.recentErrors as e (e.requestId)}
                <li>
                  <span class="pill square danger mono">{e.code}</span>
                  <span class="grow truncate small" title={e.message}>{e.message}</span>
                  {#if e.via}<span class="faint small">{e.via}</span>{/if}
                  <span class="faint small num" title={formatDateTime(e.at)}>{formatRelative(e.at)}</span>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="card">
          <header class="card-head">
            <h3><span class="card-title-icon"><Icon name="history" size={14} /></span>VTOP sign-ins · 24h</h3>
            <span class="pill {failRate >= 25 ? 'danger' : failRate >= 10 ? 'warn' : 'ok'}">{failRate}% failed</span>
          </header>
          <div class="stats">
            {@render stat("Total", si.total)}
            {@render stat("OK", si.ok, "ok")}
            {@render stat("Failed", si.failed, si.failed > 0 ? "danger" : "neutral")}
          </div>
          <div class="pad meters">
            <Meter class="ui-meter {pct(si.serverFailed, si.serverTotal) >= 25 ? 'danger' : 'info'}" value={pct(si.serverFailed, si.serverTotal)} aria-label="Server sign-in failure rate">
              <div class="row between small"><span class="faint">Server · {si.serverFailed}/{si.serverTotal} failed</span><span class="num">{pct(si.serverFailed, si.serverTotal)}%</span></div>
              <MeterTrack class="ui-meter-track"><MeterIndicator class="ui-meter-indicator" /></MeterTrack>
            </Meter>
            <Meter class="ui-meter {pct(si.phoneFailed, si.phoneTotal) >= 25 ? 'danger' : 'info'}" value={pct(si.phoneFailed, si.phoneTotal)} aria-label="Phone sign-in failure rate">
              <div class="row between small"><span class="faint">Phone · {si.phoneFailed}/{si.phoneTotal} failed</span><span class="num">{pct(si.phoneFailed, si.phoneTotal)}%</span></div>
              <MeterTrack class="ui-meter-track"><MeterIndicator class="ui-meter-indicator" /></MeterTrack>
            </Meter>
          </div>
          {#if si.topReasons.length > 0}
            <ul class="errs">
              {#each si.topReasons as r (r.reason)}
                <li><span class="grow truncate small mono" title={r.reason}>{r.reason}</span><span class="count danger">{r.count}</span></li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="card">
          <header class="card-head">
            <h3><span class="card-title-icon"><Icon name="zap" size={14} /></span>Logins &amp; proofs</h3>
          </header>
          <div class="stats">
            {@render stat("Active logins", h.queues.activeLogins.total, h.queues.activeLogins.total > 0 ? "info" : "neutral")}
            {@render stat("Starting", h.queues.activeLogins.starting)}
            {@render stat("Waiting OTP", h.queues.activeLogins.waitingOtp, h.queues.activeLogins.waitingOtp > 0 ? "warn" : "neutral")}
            {@render stat("Checking OTP", h.queues.activeLogins.checkingOtp)}
          </div>
          <div class="stats">
            {@render stat("Tickets open", pt.open, pt.open > 0 ? "warn" : "neutral")}
            {@render stat("Taken", pt.taken)}
            {@render stat("Proved", pt.proved, "ok")}
            {@render stat("Failed", pt.failed, pt.failed > 0 ? "danger" : "neutral")}
          </div>
          {#if Object.keys(pt.failureCodes).length > 0}
            <div class="codes">
              {#each Object.entries(pt.failureCodes).sort((a, b) => b[1] - a[1]) as [code, n] (code)}
                <span class="pill square danger mono">{code} · {n}</span>
              {/each}
            </div>
          {/if}
        </section>

        <section class="card">
          <header class="card-head">
            <h3><span class="card-title-icon"><Icon name="layers" size={14} /></span>Other queues</h3>
          </header>
          <div class="stats">
            {@render stat("Pairings", h.queues.pairings)}
            {@render stat("OAuth requests", h.queues.oauthRequests)}
            {@render stat("OTP inbox", h.queues.otpInbox, h.queues.otpInbox > 20 ? "warn" : "neutral")}
            {@render stat("Unlinked devices", h.queues.unlinkedDevices)}
            {@render stat("Demo devices", h.queues.demoDevices)}
          </div>
          <div class="sweeps">
            {#each SWEEPS as s (s.kind)}
              <div class="sweep">
                <div class="grow">
                  <strong>{s.label}</strong>
                  <p class="faint small">{s.body}</p>
                </div>
                <button type="button" class="sm" disabled={sweeping !== null} onclick={() => runSweep(s)}>
                  <Icon name={sweeping === s.kind ? "refresh" : "play"} size={12} class={sweeping === s.kind ? "spin" : ""} />Run
                </button>
              </div>
            {/each}
          </div>
        </section>
      </div>

      <div class="pipe-grid">
        <section class="card">
          <header class="card-head">
            <h3><span class="card-title-icon"><Icon name="terminal" size={14} /></span>MCP OAuth clients</h3>
            <span class="count">{h.oauthClients.length}</span>
          </header>
          {#if h.oauthClients.length === 0}
            <div class="empty small-empty"><p>No MCP clients registered.</p></div>
          {:else}
            <div class="table-wrap">
              <table>
                <thead>
                  <tr><th>Client</th><th class="r">Redirects</th><th class="r">Registered</th><th class="r">Last used</th></tr>
                </thead>
                <tbody>
                  {#each h.oauthClients as c (c.clientId)}
                    <tr>
                      <td>
                        <div class="client">
                          <span class="truncate">{c.name}</span>
                          <span class="mono faint small truncate">{c.clientId}</span>
                        </div>
                      </td>
                      <td class="r num">{c.redirectCount}</td>
                      <td class="r faint small" title={formatDateTime(c.createdAt)}>{formatRelative(c.createdAt)}</td>
                      <td class="r small" title={formatDateTime(c.usedAt)}>{formatRelative(c.usedAt)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </section>

        <section class="card">
          <header class="card-head">
            <h3><span class="card-title-icon"><Icon name="database" size={14} /></span>Table rows</h3>
          </header>
          <dl class="kv pad">
            {#each COUNT_KEYS as k (k)}
              <dt>{COUNT_LABEL[k]}</dt>
              <dd class="num">{h.counts[k].toLocaleString()}</dd>
            {/each}
          </dl>
        </section>
      </div>
    {/if}
  </TabsPanel>

  <TabsPanel value="audit" class="panel">
    <section class="card">
      <header class="card-head audit-head">
        <h3><span class="card-title-icon"><Icon name="history" size={14} /></span>Admin actions</h3>
        <InputGroup class="ui-input-group audit-search">
          <Icon name="search" size={14} />
          <Input type="search" placeholder="Filter by action, target or actor" aria-label="Filter audit log" bind:value={auditSearch} />
          <InputClear class="ui-input-clear" aria-label="Clear filter"><Icon name="x" size={12} /></InputClear>
        </InputGroup>
      </header>

      {#if auditQ.loading && !auditQ.data}
        <div class="pad stack-sm">
          {#each [1, 2, 3, 4, 5] as n (n)}<div class="skeleton" style="height: 44px;"></div>{/each}
        </div>
      {:else if auditQ.error && !auditQ.data}
        <div class="pad"><div class="banner danger"><Icon name="alert-circle" size={14} /><span>{auditQ.error}</span></div></div>
      {:else if auditRows.length === 0}
        <div class="empty">
          <span class="empty-icon"><Icon name="history" size={18} /></span>
          <strong>{auditSearch ? "No matching actions" : "No admin actions yet"}</strong>
          <p>{auditSearch ? "Try a different filter." : "Changes made here or from Discord show up as they happen."}</p>
        </div>
      {:else}
        <div class="timeline">
          {#each auditGroups as g (g.day)}
            <div class="day">
              <div class="day-label section-label">{g.day}</div>
              <ol class="events">
                {#each g.rows as e (e.id)}
                  {@const tone = actionTone(e.action)}
                  <li class="event">
                    <span class="rail"><span class="dot {tone === 'neutral' ? '' : tone}"></span></span>
                    <div class="grow ev-main">
                      <div class="row ev-top">
                        <span class="pill square {tone} mono">{e.action}</span>
                        {#if e.target}<span class="mono small ev-target truncate">{e.target}</span>{/if}
                        <span class="grow"></span>
                        <Tooltip>
                          <TooltipTrigger class="ev-time faint small num" aria-label={formatDateTime(e.at)}>{formatRelative(e.at)}</TooltipTrigger>
                          <TooltipContent class="ui-tooltip" sideOffset={6}>{new Date(e.at * 1000).toLocaleString()}</TooltipContent>
                        </Tooltip>
                      </div>
                      <div class="ev-summary">{e.summary}</div>
                      {#if e.details}<pre class="ev-details mono">{e.details}</pre>{/if}
                      <div class="faint small row nowrap ev-actor">
                        <Icon name={e.source === "discord" ? "discord" : "globe"} size={11} />
                        <span class="truncate">{e.actorName ?? e.actor}</span>
                        {#if e.actorName}<span class="mono">{e.actor}</span>{/if}
                      </div>
                    </div>
                  </li>
                {/each}
              </ol>
            </div>
          {/each}
        </div>
        {#if auditQ.data && auditQ.data.length >= auditLimit && auditLimit < 200}
          <div class="more">
            <button type="button" class="sm ghost" onclick={() => (auditLimit = 200)}><Icon name="chevron-down" size={12} />Load up to 200</button>
          </div>
        {/if}
      {/if}
    </section>
  </TabsPanel>

  <TabsPanel value="discord" class="panel">
    {#if tab === "discord"}<DiscordConfigPanel />{/if}
  </TabsPanel>
</Tabs>

<style>
  :global(.health-tabs) {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  :global(.health-tabs .panel) {
    min-width: 0;
  }
  .probe-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 12px;
    padding: 14px 16px 16px;
  }
  .probe {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--surface-2);
  }
  .probe.ok {
    border-color: var(--ok-line);
  }
  .probe.danger {
    border-color: var(--danger-line);
    background: linear-gradient(180deg, var(--danger-soft), var(--surface-2) 70%);
  }
  .probe.warn {
    border-color: var(--warn-line);
  }
  .probe-name {
    font-weight: 500;
  }
  .probe-metrics {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .probe-metrics > div {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .probe-metrics .mono,
  .probe-metrics .num {
    font-size: 15px;
    font-weight: 600;
  }
  .probe-err {
    color: var(--danger-fg);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .env {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 14px 16px;
  }
  .pipe-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
    align-items: start;
  }
  .stats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(96px, 1fr));
    border-bottom: 1px solid var(--hairline);
  }
  .stat {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 12px 16px;
  }
  .stat-label {
    font-size: 11.5px;
    color: var(--text-3);
  }
  .stat-value {
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .stat-hint {
    font-size: 11px;
  }
  .stat.ok .stat-value {
    color: var(--ok-fg);
  }
  .stat.warn .stat-value {
    color: var(--warn-fg);
  }
  .stat.danger .stat-value {
    color: var(--danger-fg);
  }
  .stat.info .stat-value {
    color: var(--info-fg);
  }
  .split-line {
    display: flex;
    gap: 16px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--hairline);
  }
  .split-line > span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .pad {
    padding: 12px 16px;
  }
  .meters {
    display: flex;
    flex-direction: column;
    gap: 12px;
    border-bottom: 1px solid var(--hairline);
  }
  .errs {
    list-style: none;
    margin: 0;
    padding: 6px 0;
  }
  .errs li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 16px;
    min-width: 0;
  }
  .codes {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 12px 16px;
  }
  .sweeps {
    display: flex;
    flex-direction: column;
  }
  .sweep {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--hairline);
  }
  .sweep:last-child {
    border-bottom: none;
  }
  .sweep strong {
    font-weight: 500;
    font-size: 12.5px;
  }
  .sweep p {
    margin-top: 2px;
  }
  .small-empty {
    padding: 22px 16px;
  }
  .table-wrap {
    overflow-x: auto;
  }
  .r {
    text-align: right;
  }
  .client {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    max-width: 260px;
  }
  .audit-head {
    flex-wrap: wrap;
  }
  :global(.audit-search) {
    width: min(320px, 100%);
  }
  .timeline {
    padding: 6px 16px 16px;
  }
  .day-label {
    padding: 14px 0 8px;
  }
  .events {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .event {
    display: flex;
    gap: 12px;
  }
  .rail {
    position: relative;
    display: flex;
    justify-content: center;
    width: 12px;
    flex-shrink: 0;
    padding-top: 14px;
  }
  .rail::before {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    width: 1px;
    background: var(--hairline);
  }
  .rail .dot {
    position: relative;
  }
  .ev-main {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    padding: 8px 0 12px;
    border-bottom: 1px solid var(--hairline);
  }
  .event:last-child .ev-main {
    border-bottom: none;
  }
  .ev-top {
    gap: 8px;
    min-width: 0;
  }
  .ev-target {
    color: var(--text-2);
    max-width: 260px;
  }
  :global(.ev-time) {
    height: auto;
    padding: 0;
    border: none;
    background: transparent;
    box-shadow: none;
  }
  :global(.ev-time:hover:not(:disabled)) {
    background: transparent;
    color: var(--text-2);
  }
  .ev-summary {
    font-size: 13px;
  }
  .ev-details {
    margin: 2px 0 0;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--bg-sunken);
    font-size: 11.5px;
    color: var(--text-2);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 160px;
    overflow: auto;
  }
  .ev-actor {
    gap: 5px;
  }
  .more {
    display: flex;
    justify-content: center;
    padding: 0 16px 16px;
  }
  @media (max-width: 1100px) {
    .probe-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .pipe-grid {
      grid-template-columns: 1fr;
    }
  }
  @media (max-width: 560px) {
    .probe-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
