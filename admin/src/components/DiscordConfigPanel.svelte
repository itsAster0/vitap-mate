<script lang="ts" module>
  type SingleKey = "reviewChannelId" | "updatesChannelId" | "updatesRoleId" | "feedbackChannelId" | "communityChannelId" | "communityRoleId";

  const FIELDS: Array<{ key: SingleKey; label: string; hint: string; role?: boolean }> = [
    { key: "reviewChannelId", label: "Invite review channel", hint: "Where invite requests land for approval." },
    { key: "updatesChannelId", label: "Updates channel", hint: "Release announcements." },
    { key: "updatesRoleId", label: "Updates role", hint: "Pinged on each release.", role: true },
    { key: "feedbackChannelId", label: "Feedback channel", hint: "Mirror of every feedback thread." },
    { key: "communityChannelId", label: "Community channel", hint: "Community project submissions." },
    { key: "communityRoleId", label: "Community maker role", hint: "Granted to students when their community project is approved.", role: true },
  ];

  const SNOWFLAKE = /^\d{17,20}$/;
</script>

<script lang="ts">
  import { confirmAction } from "../lib/confirm.svelte";
  import { callAdmin, toasts, useQuery } from "../lib/convex.svelte";
  import { formatDateTime, formatRelative } from "../lib/format";
  import type { AdminDiscordConfig, BackfillCommunityRolesResult, DiscordPanelKind, PostDiscordPanelResult } from "../lib/types";
  import CopyChip from "./CopyChip.svelte";
  import Icon from "./Icon.svelte";

  const q = useQuery<AdminDiscordConfig>("discordConfig");

  let form = $state<Record<SingleKey, string>>({
    reviewChannelId: "",
    updatesChannelId: "",
    updatesRoleId: "",
    feedbackChannelId: "",
    communityChannelId: "",
    communityRoleId: "",
  });
  let requestIds = $state<string[]>([]);
  let newRequestId = $state("");
  let loadedAt = $state<number | null | undefined>(undefined);
  let saving = $state(false);
  let postChannel = $state("");
  let posting = $state<DiscordPanelKind | null>(null);
  let backfilling = $state(false);
  let backfillResult = $state<Extract<BackfillCommunityRolesResult, { ok: true }> | null>(null);

  // Reload the form when the server copy changes, not on every keystroke.
  $effect(() => {
    const d = q.data;
    if (!d || d.updatedAt === loadedAt) return;
    loadedAt = d.updatedAt;
    for (const f of FIELDS) form[f.key] = d[f.key] ?? "";
    requestIds = [...d.requestChannelIds];
  });

  const invalid = $derived(FIELDS.filter((f) => form[f.key].trim() !== "" && !SNOWFLAKE.test(form[f.key].trim())).map((f) => f.key));
  const newIdInvalid = $derived(newRequestId.trim() !== "" && !SNOWFLAKE.test(newRequestId.trim()));
  const postInvalid = $derived(postChannel.trim() !== "" && !SNOWFLAKE.test(postChannel.trim()));
  const dirty = $derived.by(() => {
    const d = q.data;
    if (!d) return false;
    return (
      FIELDS.some((f) => form[f.key].trim() !== (d[f.key] ?? "")) ||
      requestIds.length !== d.requestChannelIds.length ||
      requestIds.some((id, i) => id !== d.requestChannelIds[i])
    );
  });

  const fallbackFor = (key: SingleKey): string | null =>
    key === "updatesChannelId" || key === "updatesRoleId" || key === "feedbackChannelId" || key === "communityRoleId"
      ? (q.data?.envFallbacks[key] ?? null)
      : null;

  const activeCommunityRole = $derived(q.data?.communityRoleId ?? q.data?.envFallbacks.communityRoleId ?? null);
  const communityRoleDirty = $derived(q.data ? form.communityRoleId.trim() !== (q.data.communityRoleId ?? "") : false);

  function addRequest() {
    const id = newRequestId.trim();
    if (!SNOWFLAKE.test(id)) {
      toasts.err("Channel IDs are 17–20 digits.");
      return;
    }
    if (requestIds.includes(id)) {
      toasts.err("That channel is already listed.");
      return;
    }
    if (requestIds.length >= 20) {
      toasts.err("At most 20 request channels.");
      return;
    }
    requestIds = [...requestIds, id];
    newRequestId = "";
  }

  function reset() {
    const d = q.data;
    if (!d) return;
    for (const f of FIELDS) form[f.key] = d[f.key] ?? "";
    requestIds = [...d.requestChannelIds];
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (invalid.length > 0) {
      toasts.err("Discord IDs are 17–20 digits.");
      return;
    }
    saving = true;
    const args: Record<string, unknown> = { requestChannelIds: requestIds };
    for (const f of FIELDS) args[f.key] = form[f.key].trim() || null;
    await callAdmin("setDiscordConfig", args, "Discord wiring saved");
    saving = false;
  }

  async function post(kind: DiscordPanelKind) {
    const channelId = postChannel.trim();
    if (!SNOWFLAKE.test(channelId)) {
      toasts.err("Enter a 17–20 digit channel ID.");
      return;
    }
    const invite = kind === "invite";
    const ok = await confirmAction({
      title: invite ? "Post the invite request panel?" : "Post the community submit button?",
      body: `The bot posts a new message in channel ${channelId}. Students can use it right away.`,
      details: invite
        ? ["Adds a Request invite button", "Adds the channel to invite request channels"]
        : ["Adds an Add your project button for community submissions"],
      confirmLabel: "Post panel",
      tone: "accent",
    });
    if (!ok) return;
    posting = kind;
    const res = await callAdmin<PostDiscordPanelResult>("postDiscordPanel", { kind, channelId });
    posting = null;
    if (!res) return;
    if (res.ok) toasts.ok(`Posted${res.messageId ? ` (message ${res.messageId})` : ""}`);
    else toasts.err(res.error ?? "Discord refused the post.");
  }

  async function backfillRoles() {
    if (!activeCommunityRole) return;
    const ok = await confirmAction({
      title: "Backfill Community maker role?",
      body: `Assigns role ${activeCommunityRole} to every student with an approved community project.`,
      details: ["Covers live & draft non-hidden projects plus approved applications", "Safe to run again — Discord skips members who already have the role"],
      confirmLabel: "Backfill role",
      tone: "accent",
    });
    if (!ok) return;
    backfilling = true;
    backfillResult = null;
    const res = await callAdmin<BackfillCommunityRolesResult>("communityBackfillRoles", {});
    backfilling = false;
    if (!res) return;
    if (res.ok) {
      backfillResult = res;
      if (res.failed.length === 0) toasts.ok(`Assigned role to ${res.assigned}/${res.total} makers`);
      else toasts.err(`Assigned ${res.assigned}/${res.total} makers (${res.failed.length} failed)`);
    } else {
      toasts.err(res.error);
    }
  }
</script>

{#if q.loading && !q.data}
  <div class="stack">
    <div class="skeleton" style="height: 64px;"></div>
    <div class="skeleton" style="height: 320px;"></div>
  </div>
{:else if q.error && !q.data}
  <div class="banner danger"><Icon name="alert-circle" size={14} /><span>{q.error}</span></div>
{:else if q.data}
  {@const d = q.data}
  <div class="stack">
    <section class="card">
      <header class="card-head">
        <div>
          <h3><span class="card-title-icon"><Icon name="discord" size={14} /></span>Bot &amp; guild</h3>
          <div class="sub">
            {#if d.updatedAt}Wiring saved <span title={formatDateTime(d.updatedAt)}>{formatRelative(d.updatedAt)}</span>{:else}Not saved yet: the bot uses env fallbacks.{/if}
          </div>
        </div>
        <span class="pill {d.botConfigured ? 'ok' : 'warn'}">
          <Icon name={d.botConfigured ? "check" : "x"} size={11} />{d.botConfigured ? "Bot token set" : "No bot token"}
        </span>
      </header>
      <dl class="kv pad">
        <dt>Guild</dt>
        <dd>{#if d.guildId}<CopyChip value={d.guildId} title="Copy guild ID" />{:else}<span class="faint">Not configured</span>{/if}</dd>
        <dt>DISCORD_GUILD_ID</dt>
        <dd class="mono">{d.envGuildId ?? "—"}</dd>
      </dl>
    </section>

    <form class="card" onsubmit={save}>
      <header class="card-head">
        <div>
          <h3><span class="card-title-icon"><Icon name="hash" size={14} /></span>Channels &amp; roles</h3>
          <div class="sub">Right-click a channel or role in Discord with Developer Mode on, then Copy ID.</div>
        </div>
        {#if dirty}<span class="pill warn">Unsaved</span>{/if}
      </header>

      <div class="dc-body">
        <div class="field">
          <span class="label">Invite request channels <span class="opt num">{requestIds.length}/20</span></span>
          {#if requestIds.length > 0}
            <ul class="id-chips">
              {#each requestIds as id (id)}
                <li class="id-chip">
                  <Icon name="hash" size={11} /><span class="mono">{id}</span>
                  <button type="button" class="ghost icon sm" aria-label="Remove channel {id}" onclick={() => (requestIds = requestIds.filter((x) => x !== id))}>
                    <Icon name="x" size={11} />
                  </button>
                </li>
              {/each}
            </ul>
          {:else}
            <span class="hint">No request channels: students can't request invites in Discord.</span>
          {/if}
          <div class="row nowrap">
            <input
              class="mono grow"
              inputmode="numeric"
              placeholder="Channel ID"
              aria-label="New invite request channel ID"
              aria-invalid={newIdInvalid}
              bind:value={newRequestId}
              onkeydown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  addRequest();
                }
              }}
            />
            <button type="button" class="sm" disabled={!newRequestId.trim()} onclick={addRequest}><Icon name="plus" size={12} />Add</button>
          </div>
        </div>

        <div class="form-grid">
          {#each FIELDS as f (f.key)}
            {@const fb = fallbackFor(f.key)}
            <div class="field">
              <label for="dc-{f.key}">{f.label} <span class="opt">{f.role ? "Role" : "Channel"}</span></label>
              <input
                id="dc-{f.key}"
                class="mono"
                inputmode="numeric"
                placeholder={fb ? `${fb} (env)` : "Not set"}
                aria-invalid={invalid.includes(f.key)}
                bind:value={form[f.key]}
              />
              <span class="hint" class:bad={invalid.includes(f.key)}>
                {#if invalid.includes(f.key)}Must be 17–20 digits.{:else if !form[f.key].trim() && fb}Unset: uses the env value {fb}.{:else}{f.hint}{/if}
              </span>
            </div>
          {/each}
        </div>
      </div>

      <footer class="dc-foot">
        <span class="hint grow">Blank fields clear the saved value.</span>
        <button type="button" disabled={!dirty || saving} onclick={reset}>Reset</button>
        <button type="submit" class="primary" disabled={!dirty || saving || invalid.length > 0}>
          <Icon name={saving ? "refresh" : "check"} size={13} class={saving ? "spin" : ""} />Save wiring
        </button>
      </footer>
    </form>

    <section class="card">
      <header class="card-head">
        <div>
          <h3><span class="card-title-icon"><Icon name="send" size={14} /></span>Post bot panels</h3>
          <div class="sub">Posts a fresh message with buttons the bot handles.</div>
        </div>
      </header>
      <div class="dc-body">
        <div class="field">
          <label for="dc-post">Channel ID</label>
          <input id="dc-post" class="mono" inputmode="numeric" placeholder="123456789012345678" aria-invalid={postInvalid} bind:value={postChannel} />
          {#if postInvalid}<span class="hint bad">Must be 17–20 digits.</span>{/if}
          {#if requestIds.length > 0 || form.communityChannelId}
            <div class="chips">
              {#each requestIds as id (id)}
                <button type="button" class="chip mono" onclick={() => (postChannel = id)}>request · {id}</button>
              {/each}
              {#if SNOWFLAKE.test(form.communityChannelId.trim())}
                <button type="button" class="chip mono" onclick={() => (postChannel = form.communityChannelId.trim())}>community · {form.communityChannelId.trim()}</button>
              {/if}
            </div>
          {/if}
        </div>
        <div class="row">
          <button type="button" disabled={!d.botConfigured || posting !== null || !postChannel.trim()} onclick={() => post("invite")}>
            <Icon name={posting === "invite" ? "refresh" : "ticket"} size={13} class={posting === "invite" ? "spin" : ""} />Post Invite Request Panel
          </button>
          <button type="button" disabled={!d.botConfigured || posting !== null || !postChannel.trim()} onclick={() => post("community")}>
            <Icon name={posting === "community" ? "refresh" : "grid"} size={13} class={posting === "community" ? "spin" : ""} />Post Community Submit Button
          </button>
        </div>
        {#if !d.botConfigured}<span class="hint">Set DISCORD_BOT_TOKEN on Convex to post panels.</span>{/if}
      </div>
    </section>

    <section class="card">
      <header class="card-head">
        <div>
          <h3><span class="card-title-icon"><Icon name="user-check" size={14} /></span>Community maker role</h3>
          <div class="sub">Backfill the saved maker role onto everyone who already has an approved project.</div>
        </div>
        {#if activeCommunityRole}<span class="pill ok"><span class="mono">{activeCommunityRole}</span></span>{/if}
      </header>
      <div class="dc-body">
        <div class="row">
          <button
            type="button"
            disabled={!d.botConfigured || !activeCommunityRole || communityRoleDirty || backfilling}
            onclick={backfillRoles}
          >
            <Icon name={backfilling ? "refresh" : "users"} size={13} class={backfilling ? "spin" : ""} />
            {backfilling ? "Backfilling…" : "Backfill existing makers"}
          </button>
          {#if communityRoleDirty}
            <span class="hint">Save wiring first so backfill uses the new role ID.</span>
          {:else if !activeCommunityRole}
            <span class="hint">Set and save a Community maker role ID above first.</span>
          {:else if !d.botConfigured}
            <span class="hint">Set DISCORD_BOT_TOKEN on Convex to assign roles.</span>
          {/if}
        </div>
        {#if backfillResult}
          <div class="banner {backfillResult.failed.length > 0 ? 'warn' : 'ok'}">
            <Icon name={backfillResult.failed.length > 0 ? "alert-circle" : "check-circle"} size={14} />
            <span>
              Assigned role <span class="mono">{backfillResult.roleId}</span> to <strong>{backfillResult.assigned}/{backfillResult.total}</strong> makers
              {#if backfillResult.failed.length > 0}
                ({backfillResult.failed.length} failed: {backfillResult.failed.map((f) => `${f.discordUserId} — ${f.error}`).join("; ")})
              {/if}
            </span>
          </div>
        {/if}
      </div>
    </section>
  </div>
{/if}

<style>
  .pad {
    padding: 12px 16px;
  }
  .dc-body {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 14px 16px 16px;
  }
  .id-chips {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .id-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 2px 0 9px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-2);
    font-size: 11.5px;
  }
  .id-chip button {
    width: 22px;
    height: 22px;
    border-radius: 999px;
  }
  .hint.bad {
    color: var(--danger-fg);
  }
  input[aria-invalid="true"] {
    border-color: var(--danger-line);
  }
  .dc-foot {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 16px;
    border-top: 1px solid var(--hairline);
  }
</style>
