<script lang="ts" module>
  import type { PlayTrackName } from "../lib/types";

  type Tone = "ok" | "warn" | "danger" | "info" | "accent" | "neutral";

  const TRACK_LABEL: Record<PlayTrackName, string> = {
    internal: "Internal",
    friends: "Friends",
    alpha: "Alpha",
    beta: "Beta",
    production: "Production",
  };

  const STATE: Record<string, { label: string; tone: Tone }> = {
    DRAFT: { label: "Draft", tone: "neutral" },
    NOT_SENT_FOR_REVIEW: { label: "Not sent", tone: "neutral" },
    IN_REVIEW: { label: "In review", tone: "warn" },
    APPROVED_NOT_PUBLISHED: { label: "Approved", tone: "info" },
    NOT_APPROVED: { label: "Rejected", tone: "danger" },
    PUBLISHED: { label: "Published", tone: "ok" },
    UNKNOWN: { label: "Unknown", tone: "neutral" },
  };

  const STATUS: Record<string, { label: string; tone: Tone }> = {
    completed: { label: "Completed", tone: "ok" },
    inProgress: { label: "Rolling out", tone: "warn" },
    halted: { label: "Halted", tone: "danger" },
    draft: { label: "Draft", tone: "neutral" },
  };

  // Play refreshes slowly; re-fetch on open only when the cached matrix is this old.
  const STALE_SECS = 600;
</script>

<script lang="ts">
  import { Meter, MeterIndicator, MeterTrack } from "@ui-sdk/svelte/meter";
  import { Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/svelte/tooltip";
  import { confirmAction } from "../lib/confirm.svelte";
  import { callAdmin, toasts } from "../lib/convex.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import { PLAY_TRACKS, type AdminPlayTracks, type PlayRolloutResult, type PlayTrackRelease, type RefreshPlayTracksResult } from "../lib/types";
  import Icon from "./Icon.svelte";
  import PromoteDialog, { type PromoteTarget } from "./PromoteDialog.svelte";

  interface Props {
    data: AdminPlayTracks | undefined;
    error: string | null;
  }

  let { data, error }: Props = $props();

  let refreshing = $state(false);
  let busy = $state<string | null>(null);
  let promoteTarget = $state<PromoteTarget | null>(null);

  const snapshot = $derived(data?.snapshot ?? null);
  const guide = $derived(new Set(data?.updatesGuideCodes ?? []));
  const inReview = $derived(snapshot?.productionInReview ?? null);
  const tracks = $derived(
    PLAY_TRACKS.map((name) => ({
      name,
      snap: snapshot?.tracks.find((t) => t.track === name) ?? null,
    })),
  );

  async function refresh(quiet = false) {
    refreshing = true;
    const res = await callAdmin<RefreshPlayTracksResult>("refreshPlayTracks", {});
    refreshing = false;
    if (!res) return;
    if (!res.ok) toasts.err(res.error);
    else if (!res.configured) toasts.err("PLAY_SERVICE_ACCOUNT_JSON is not configured on Convex.");
    else if (!quiet) toasts.ok("Play tracks refreshed.");
  }

  let autoChecked = false;
  $effect(() => {
    if (autoChecked || !data) return;
    autoChecked = true;
    const age = data.snapshot ? Math.floor(Date.now() / 1000) - data.snapshot.fetchedAt : Infinity;
    if (data.playConfigured && age > STALE_SECS) void refresh(true);
  });

  const pctOf = (f: number | null) => (f === null ? null : Math.round(f * 100));

  async function rolloutControl(rel: PlayTrackRelease, code: number, action: "halt" | "resume") {
    const pct = pctOf(rel.rolloutFraction);
    const ok = await confirmAction(
      action === "halt"
        ? {
            title: `Halt the rollout of ${code}?`,
            body: "Stops new users from getting this build. Users who already updated keep it.",
            details: [`Current rollout: ${pct ?? "?"}%`, rel.releaseName ? `Release: ${rel.releaseName}` : `Build ${code}`],
            confirmLabel: "Halt rollout",
            tone: "danger",
          }
        : {
            title: `Resume the rollout of ${code}?`,
            body: "Google Play continues delivering this build at its staged percentage.",
            details: [`Rollout: ${pct ?? "?"}%`],
            confirmLabel: "Resume rollout",
            tone: "warn",
          },
    );
    if (!ok) return;
    busy = `${action}:${code}`;
    const res = await callAdmin<PlayRolloutResult>("playRolloutControl", { versionCode: code, action });
    busy = null;
    if (!res) return;
    if (res.ok) toasts.ok(res.message);
    else toasts.err(res.message);
  }

  function openPromote(rel: PlayTrackRelease, code: number, mode: PromoteTarget["mode"]) {
    promoteTarget = { versionCode: code, releaseName: rel.releaseName, mode, currentFraction: rel.rolloutFraction };
  }
</script>

<section class="card matrix" aria-labelledby="matrix-title">
  <header class="card-head">
    <div>
      <h2 id="matrix-title"><span class="card-title-icon"><Icon name="layers" size={15} /></span>Google Play tracks</h2>
      <div class="sub">
        {#if snapshot}
          Fetched <span title={formatDateTime(snapshot.fetchedAt)}>{formatRelative(snapshot.fetchedAt)}</span>
          {#if snapshot.highestVersionCode !== null}· highest code <span class="mono">{snapshot.highestVersionCode}</span>{/if}
        {:else}
          Not fetched yet
        {/if}
      </div>
    </div>
    <button type="button" class="sm" disabled={refreshing || !data?.playConfigured} onclick={() => refresh()}>
      <Icon name="refresh" size={13} class={refreshing ? "spin" : ""} />{refreshing ? "Refreshing…" : "Refresh"}
    </button>
  </header>

  {#if error && !data}
    <div class="pad"><div class="banner danger"><Icon name="alert-circle" size={14} /><span>{error}</span></div></div>
  {:else if !data}
    <div class="grid pad">
      {#each PLAY_TRACKS as t (t)}<div class="skeleton" style="height: 120px;"></div>{/each}
    </div>
  {:else if !data.playConfigured}
    <div class="empty">
      <span class="empty-icon"><Icon name="lock" size={18} /></span>
      <strong>Google Play isn't connected</strong>
      <p>Set <span class="mono">PLAY_SERVICE_ACCOUNT_JSON</span> on Convex to read and control tracks from here.</p>
    </div>
  {:else}
    {#if inReview}
      <div class="pad lock">
        <div class="banner warn">
          <Icon name="lock" size={14} />
          <span>
            Production has <strong>{inReview.releaseName ?? `code ${inReview.versionCode ?? "?"}`}</strong> in review. Promoting, widening,
            halting and resuming are locked until Google finishes, because a new edit cancels the review.
          </span>
        </div>
      </div>
    {/if}
    {#if !snapshot}
      <div class="empty">
        <span class="empty-icon"><Icon name="layers" size={18} /></span>
        <strong>{refreshing ? "Reading Google Play…" : "No snapshot yet"}</strong>
        <p>Refresh to read all five tracks.</p>
      </div>
    {:else}
      <div class="grid pad">
        {#each tracks as { name, snap } (name)}
          <article class="track" class:prod={name === "production"}>
            <header class="track-head">
              <span class="track-name">{TRACK_LABEL[name]}</span>
              <span class="count">{snap?.releases.length ?? 0}</span>
            </header>
            {#if snap?.error}
              <div class="banner danger small"><Icon name="alert-circle" size={13} /><span>{snap.error}</span></div>
            {:else if !snap || snap.releases.length === 0}
              <p class="faint small none">No releases</p>
            {:else}
              {#each snap.releases as rel, ri (`${rel.versionCodes.join(",")}:${rel.status}:${ri}`)}
                {@const state = STATE[rel.state] ?? { label: rel.state, tone: "neutral" }}
                {@const status = rel.status ? (STATUS[rel.status] ?? { label: rel.status, tone: "neutral" }) : null}
                {@const code = rel.versionCodes.length > 0 ? Math.max(...rel.versionCodes) : null}
                {@const pct = pctOf(rel.rolloutFraction)}
                <div class="rel">
                  <div class="rel-top">
                    <span class="rel-name truncate" title={rel.releaseName ?? undefined}>{rel.releaseName ?? "Unnamed"}</span>
                  </div>
                  <div class="codes">
                    {#each rel.versionCodes as vc (vc)}
                      <Tooltip>
                        <TooltipTrigger class="code-chip {guide.has(vc) ? 'in' : 'out'}" aria-label="Build {vc}">
                          <Icon name={guide.has(vc) ? "check" : "alert-circle"} size={10} stroke={2.2} />{vc}
                        </TooltipTrigger>
                        <TooltipContent class="ui-tooltip" sideOffset={6}>
                          {guide.has(vc) ? "Listed in /guides/updates.json" : "Missing from /guides/updates.json"}
                        </TooltipContent>
                      </Tooltip>
                    {/each}
                  </div>
                  <div class="row tags">
                    <span class="pill {state.tone}">{state.label}</span>
                    {#if status}<span class="pill square {status.tone}">{status.label}</span>{/if}
                  </div>
                  {#if pct !== null && pct < 100}
                    <Meter class="ui-meter warn" value={pct} aria-label="Rollout of {code ?? 'build'}">
                      <div class="row between small">
                        <span class="faint">Rollout</span><span class="num">{pct}%</span>
                      </div>
                      <MeterTrack class="ui-meter-track"><MeterIndicator class="ui-meter-indicator" /></MeterTrack>
                    </Meter>
                  {/if}
                  {#if code !== null}
                    <div class="acts">
                      {#if name === "internal"}
                        <button type="button" class="sm" disabled={busy !== null} onclick={() => openPromote(rel, code, "promote")}>
                          <Icon name="arrow-right" size={12} />Promote…
                        </button>
                      {:else if name === "production" && rel.status === "inProgress"}
                        <button type="button" class="sm" disabled={busy !== null || !!inReview} onclick={() => openPromote(rel, code, "widen")}>
                          <Icon name="maximize" size={12} />Widen…
                        </button>
                        <button
                          type="button"
                          class="sm danger"
                          disabled={busy !== null || !!inReview}
                          onclick={() => rolloutControl(rel, code, "halt")}
                        >
                          <Icon name={busy === `halt:${code}` ? "refresh" : "pause"} size={12} class={busy === `halt:${code}` ? "spin" : ""} />Halt
                        </button>
                      {:else if name === "production" && rel.status === "halted"}
                        <button
                          type="button"
                          class="sm ok"
                          disabled={busy !== null || !!inReview}
                          onclick={() => rolloutControl(rel, code, "resume")}
                        >
                          <Icon name={busy === `resume:${code}` ? "refresh" : "play"} size={12} class={busy === `resume:${code}` ? "spin" : ""} />Resume
                        </button>
                      {/if}
                    </div>
                  {/if}
                </div>
              {/each}
            {/if}
          </article>
        {/each}
      </div>
    {/if}
  {/if}
</section>

<PromoteDialog
  target={promoteTarget}
  inGuide={promoteTarget ? guide.has(promoteTarget.versionCode) : true}
  productionLocked={!!inReview}
  onclose={() => (promoteTarget = null)}
/>

<style>
  .pad {
    padding: 14px 16px;
  }
  .lock {
    padding-bottom: 0;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 10px;
  }
  @media (max-width: 1180px) {
    .grid {
      grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    }
  }
  .track {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
    padding: 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--hairline);
    background: var(--bg-sunken);
  }
  .track.prod {
    border-color: var(--accent-line);
    background: linear-gradient(180deg, var(--accent-soft), transparent 60%), var(--bg-sunken);
  }
  .track-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .track-name {
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-2);
  }
  .none {
    padding: 6px 0;
  }
  .rel {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 9px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--surface);
  }
  .rel-name {
    font-weight: 500;
    font-size: 12.5px;
  }
  .codes {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .codes :global(.code-chip) {
    height: 20px;
    padding: 0 6px;
    gap: 4px;
    border-radius: 5px;
    font-family: var(--mono);
    font-size: 11px;
    box-shadow: none;
  }
  .codes :global(.code-chip.in) {
    background: var(--ok-soft);
    border-color: var(--ok-line);
    color: var(--ok-fg);
  }
  .codes :global(.code-chip.out) {
    background: var(--warn-soft);
    border-color: var(--warn-line);
    color: var(--warn-fg);
  }
  .tags {
    gap: 4px;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding-top: 2px;
  }
  .banner.small {
    padding: 7px 9px;
    font-size: 11.5px;
  }
</style>
