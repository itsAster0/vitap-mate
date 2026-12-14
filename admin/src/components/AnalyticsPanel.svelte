<script lang="ts" module>
  import type { AdminAnalytics, AnalyticsWindow, FeedbackCategory } from "../lib/types";

  type AdoptionKey = Exclude<keyof AdminAnalytics["adoption"], "totalAccounts" | "totalKeys">;

  const ADOPTION: Array<{ key: AdoptionKey; label: string; of: "accounts" | "keys"; tone: string }> = [
    { key: "mailboxConfirmed", label: "OTP mailbox confirmed", of: "accounts", tone: "ok" },
    { key: "mailboxSetup", label: "OTP mailbox set up", of: "accounts", tone: "info" },
    { key: "hasVault", label: "Vault saved", of: "accounts", tone: "accent" },
    { key: "cacheSession", label: "Cache session on", of: "accounts", tone: "accent" },
    { key: "hasExtensionKey", label: "Browser extension key", of: "accounts", tone: "info" },
    { key: "hasMcpKey", label: "MCP key", of: "accounts", tone: "info" },
    { key: "activeKeys30d", label: "Keys used in 30d", of: "keys", tone: "ok" },
  ];

  const CATEGORY: Record<FeedbackCategory, { label: string; tone: string }> = {
    bug: { label: "Bug", tone: "danger" },
    vtop: { label: "VTOP", tone: "warn" },
    feature: { label: "Feature", tone: "accent" },
    other: { label: "Other", tone: "info" },
  };
  const CATEGORIES = Object.keys(CATEGORY) as FeedbackCategory[];

  const pct = (part: number, total: number) => (total > 0 ? Math.round((part / total) * 100) : 0);
</script>

<script lang="ts">
  import { Meter, MeterIndicator, MeterTrack } from "@ui-sdk/svelte/meter";
  import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/svelte/segmented-control";
  import { useQuery } from "../lib/convex.svelte";
  import DailyChart from "./DailyChart.svelte";
  import Icon from "./Icon.svelte";
  import PageHeader from "./PageHeader.svelte";

  let days = $state<AnalyticsWindow>(30);
  const q = useQuery<AdminAnalytics>("analytics", () => ({ days }));

  function setDays(v: string | null) {
    if (v === "30" || v === "90") days = v === "90" ? 90 : 30;
  }

  const signupPoints = $derived(q.data?.dailySignups.map((d) => ({ day: d.day, values: [d.count] })) ?? []);
  const clickPoints = $derived(
    q.data?.communityClicks.daily.map((d) => ({ day: d.day, values: [d.clicks, d.sourceClicks] })) ?? [],
  );
  const windowSignups = $derived(q.data?.dailySignups.reduce((a, d) => a + d.count, 0) ?? 0);
  const windowClicks = $derived(q.data?.communityClicks.daily.reduce((a, d) => a + d.clicks + d.sourceClicks, 0) ?? 0);
  const feedbackTotal = $derived(q.data ? CATEGORIES.reduce((a, c) => a + (q.data?.feedbackByCategory[c] ?? 0), 0) : 0);
  const buildMax = $derived(Math.max(1, ...(q.data?.feedbackByBuild.map((b) => b.total) ?? [])));
</script>

{#snippet kpi(label: string, value: string, sub: string | null = null, tone: string = "")}
  <div class="kpi {tone}">
    <span class="kpi-label">{label}</span>
    <span class="kpi-value num">{value}</span>
    {#if sub}<span class="kpi-sub faint">{sub}</span>{/if}
  </div>
{/snippet}

<PageHeader icon="bar-chart" title="Analytics" subtitle="Sign-ups, active phones, adoption and where feedback comes from.">
  <SegmentedControl class="ui-seg" aria-label="Time window" bind:value={() => String(days), setDays}>
    <SegmentedControlIndicator class="ui-seg-indicator" />
    <SegmentedControlItem class="ui-seg-item" value="30">30 days</SegmentedControlItem>
    <SegmentedControlItem class="ui-seg-item" value="90">90 days</SegmentedControlItem>
  </SegmentedControl>
</PageHeader>

<div class="analytics">
{#if q.loading && !q.data}
  <div class="stack">
    <div class="skeleton" style="height: 92px;"></div>
    <div class="grid2">
      <div class="skeleton" style="height: 260px;"></div>
      <div class="skeleton" style="height: 260px;"></div>
    </div>
    <div class="skeleton" style="height: 240px;"></div>
  </div>
{:else if q.error && !q.data}
  <div class="banner danger"><Icon name="alert-circle" size={14} /><span>{q.error}</span></div>
{:else if q.data}
  {@const a = q.data}
  {@const s = a.summary}
  <div class="stack" class:stale={q.loading}>
    <section class="card kpis">
      {@render kpi("Accounts", s.totalAccounts.toLocaleString(), `${s.unlinkedDevices} unlinked · ${s.demoDevices} demo phones`)}
      {@render kpi("New in 7d", `+${s.newAccounts7d}`, null, s.newAccounts7d > 0 ? "ok" : "")}
      {@render kpi("New in 30d", `+${s.newAccounts30d}`, null, s.newAccounts30d > 0 ? "ok" : "")}
      {@render kpi("Active accounts", `${s.activeAccounts7d} / ${s.activeAccounts30d}`, "7d / 30d")}
      {@render kpi("Active phones", `${s.activeLinked7d} / ${s.activeLinked30d}`, `7d / 30d of ${s.linkedDevices} linked`)}
      {@render kpi("Push reach", `${s.fcmRate}%`, `${s.fcmDevices} of ${s.linkedDevices} phones have FCM`, s.fcmRate >= 80 ? "ok" : s.fcmRate >= 50 ? "warn" : "danger")}
    </section>

    <div class="grid2">
      <section class="card">
        <header class="card-head">
          <div>
            <h3><span class="card-title-icon"><Icon name="user-plus" size={14} /></span>New accounts</h3>
            <div class="sub">Per day, last {a.windowDays} days (IST)</div>
          </div>
          <span class="pill accent num">+{windowSignups}</span>
        </header>
        <div class="chart-pad">
          <DailyChart label="New accounts per day" series={[{ label: "Accounts", tone: "accent" }]} points={signupPoints} />
        </div>
      </section>

      <section class="card">
        <header class="card-head">
          <div>
            <h3><span class="card-title-icon"><Icon name="grid" size={14} /></span>Community clicks</h3>
            <div class="sub">
              {a.communityClicks.last7d.toLocaleString()} in 7d · {a.communityClicks.last30d.toLocaleString()} in 30d ·
              {(a.communityClicks.totalClicks + a.communityClicks.totalSourceClicks).toLocaleString()} all time
            </div>
          </div>
          <span class="pill info num">{windowClicks.toLocaleString()}</span>
        </header>
        <div class="chart-pad">
          <DailyChart
            label="Community clicks per day"
            series={[
              { label: "Opens", tone: "accent" },
              { label: "Source", tone: "info" },
            ]}
            points={clickPoints}
          />
        </div>
      </section>
    </div>

    <section class="card">
      <header class="card-head">
        <h3><span class="card-title-icon"><Icon name="trending-up" size={14} /></span>Feature adoption</h3>
        <span class="faint small">{a.adoption.totalAccounts.toLocaleString()} accounts · {a.adoption.totalKeys.toLocaleString()} keys</span>
      </header>
      <div class="adoption">
        {#each ADOPTION as row (row.key)}
          {@const total = row.of === "keys" ? a.adoption.totalKeys : a.adoption.totalAccounts}
          {@const value = a.adoption[row.key]}
          {@const p = pct(value, total)}
          <Meter class="ui-meter {row.tone}" value={p} aria-label={row.label} aria-valuetext="{value} of {total} ({p}%)">
            <div class="row between nowrap small">
              <span>{row.label}</span>
              <span class="faint num">{value.toLocaleString()} / {total.toLocaleString()} · <strong class="pct">{p}%</strong></span>
            </div>
            <MeterTrack class="ui-meter-track"><MeterIndicator class="ui-meter-indicator" /></MeterTrack>
          </Meter>
        {/each}
      </div>
    </section>

    <div class="grid2">
      <section class="card">
        <header class="card-head">
          <h3><span class="card-title-icon"><Icon name="inbox" size={14} /></span>Feedback by category</h3>
          <span class="count">{feedbackTotal}</span>
        </header>
        {#if feedbackTotal === 0}
          <div class="empty small-empty"><p>No feedback yet.</p></div>
        {:else}
          <div class="pad">
            <div class="stacked" aria-hidden="true">
              {#each CATEGORIES as c (c)}
                {#if a.feedbackByCategory[c] > 0}
                  <span class="seg-fill {CATEGORY[c].tone}" style:flex-grow={a.feedbackByCategory[c]}></span>
                {/if}
              {/each}
            </div>
            <dl class="kv cats">
              {#each CATEGORIES as c (c)}
                <dt><span class="swatch {CATEGORY[c].tone}"></span>{CATEGORY[c].label}</dt>
                <dd class="num">{a.feedbackByCategory[c]} <span class="faint">· {pct(a.feedbackByCategory[c], feedbackTotal)}%</span></dd>
              {/each}
            </dl>
          </div>
        {/if}
      </section>

      <section class="card">
        <header class="card-head">
          <h3><span class="card-title-icon"><Icon name="git-commit" size={14} /></span>Feedback by build</h3>
          <span class="faint small">Newest {a.feedbackByBuild.length}</span>
        </header>
        {#if a.feedbackByBuild.length === 0}
          <div class="empty small-empty"><p>No feedback with build info yet.</p></div>
        {:else}
          <div class="table-wrap">
            <table>
              <thead>
                <tr><th>Build</th><th class="bar-col">Threads</th><th class="r">Open</th><th class="r">Bugs</th></tr>
              </thead>
              <tbody>
                {#each a.feedbackByBuild as b (b.buildCode ?? "unknown")}
                  <tr>
                    <td>
                      <span class="mono">{b.buildCode ?? "Unknown"}</span>
                      {#if b.appVersion}<span class="faint small"> · v{b.appVersion}</span>{/if}
                    </td>
                    <td class="bar-col">
                      <span class="mini">
                        <span class="mini-track"><span class="mini-fill" style:width="{(b.total / buildMax) * 100}%"></span></span>
                        <span class="num">{b.total}</span>
                      </span>
                    </td>
                    <td class="r num">{#if b.open > 0}<span class="count warn">{b.open}</span>{:else}<span class="faint">0</span>{/if}</td>
                    <td class="r num">{#if b.bugs > 0}<span class="count danger">{b.bugs}</span>{:else}<span class="faint">0</span>{/if}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </section>
    </div>
  </div>
{/if}
</div>

<style>
  .analytics {
    min-width: 0;
  }
  :global(.analytics .stale) {
    opacity: 0.7;
    transition: opacity 0.15s;
  }
  :global(.analytics .kpis) {
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
  }
  :global(.analytics .kpi) {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 14px 16px;
    border-right: 1px solid var(--hairline);
    min-width: 0;
  }
  :global(.analytics .kpi:last-child) {
    border-right: none;
  }
  :global(.analytics .kpi-label) {
    font-size: 11.5px;
    color: var(--text-3);
  }
  :global(.analytics .kpi-value) {
    font-size: 22px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  :global(.analytics .kpi-sub) {
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  :global(.analytics .kpi.ok .kpi-value) {
    color: var(--ok-fg);
  }
  :global(.analytics .kpi.warn .kpi-value) {
    color: var(--warn-fg);
  }
  :global(.analytics .kpi.danger .kpi-value) {
    color: var(--danger-fg);
  }
  :global(.analytics .grid2) {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
    align-items: start;
  }
  :global(.analytics .chart-pad) {
    padding: 16px 16px 14px;
  }
  .adoption {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px 28px;
    padding: 16px;
  }
  :global(.analytics .pct) {
    color: var(--text);
    font-weight: 600;
  }
  .pad {
    padding: 16px;
  }
  :global(.analytics .small-empty) {
    padding: 22px 16px;
  }
  .stacked {
    display: flex;
    gap: 2px;
    height: 10px;
    border-radius: 999px;
    overflow: hidden;
    margin-bottom: 8px;
  }
  .seg-fill {
    flex-basis: 0;
    min-width: 4px;
  }
  .seg-fill.danger,
  .swatch.danger {
    background: var(--danger);
  }
  .seg-fill.warn,
  .swatch.warn {
    background: var(--warn);
  }
  .seg-fill.accent,
  .swatch.accent {
    background: var(--accent);
  }
  .seg-fill.info,
  .swatch.info {
    background: var(--info);
  }
  .swatch {
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 2px;
    margin-right: 8px;
  }
  .cats dt {
    display: flex;
    align-items: center;
  }
  :global(.analytics .table-wrap) {
    overflow-x: auto;
  }
  :global(.analytics .r) {
    text-align: right;
  }
  .bar-col {
    width: 45%;
  }
  .mini {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .mini-track {
    flex: 1;
    height: 6px;
    border-radius: 999px;
    background: var(--surface-3);
    overflow: hidden;
  }
  .mini-fill {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--accent);
  }
  @media (max-width: 1180px) {
    :global(.analytics .kpis) {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
    :global(.analytics .kpi:nth-child(3n)) {
      border-right: none;
    }
    :global(.analytics .kpi:nth-child(-n + 3)) {
      border-bottom: 1px solid var(--hairline);
    }
  }
  @media (max-width: 960px) {
    :global(.analytics .grid2),
    .adoption {
      grid-template-columns: 1fr;
    }
  }
  @media (max-width: 560px) {
    :global(.analytics .kpis) {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    :global(.analytics .kpi:nth-child(3n)) {
      border-right: 1px solid var(--hairline);
    }
    :global(.analytics .kpi:nth-child(2n)) {
      border-right: none;
    }
    :global(.analytics .kpi:nth-child(-n + 4)) {
      border-bottom: 1px solid var(--hairline);
    }
  }
</style>
