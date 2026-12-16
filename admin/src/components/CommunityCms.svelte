<script lang="ts">
  import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/svelte/collapsible";
  import { Field, FieldLabel } from "@ui-sdk/svelte/field";
  import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/svelte/tabs";
  import { Toggle, ToggleGroup } from "@ui-sdk/svelte/toggle";
  import { slide } from "svelte/transition";
  import { callAdmin, toasts, useQuery } from "../lib/convex.svelte";
  import { confirmAction, promptText } from "../lib/confirm.svelte";
  import { fileToBase64, formatRelative } from "../lib/format";
  import type {
    AdminCommunityData,
    CommunityApplication,
    CommunityKind,
    CommunityProject,
    CommunitySection,
    SectionSort,
    SortDir,
  } from "../lib/types";
  import CopyChip from "./CopyChip.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import PageHeader from "./PageHeader.svelte";
  import Picker from "./Picker.svelte";
  import Switch from "./Switch.svelte";

  const q = useQuery<AdminCommunityData>("community");
  let busy = $state<string | null>(null);
  const TABS = ["projects", "applications", "settings"] as const;
  const SORTS: SectionSort[] = ["manual", "popular", "upvotes"];
  const SIZES = [
    { id: "card", label: "Card" },
    { id: "wide", label: "Wide" },
    { id: "big", label: "Featured" },
  ] as const;
  let tab = $state<(typeof TABS)[number]>("projects");
  let showDiff = $state(false);

  const KINDS: Array<{ id: CommunityKind; label: string; icon: IconName }> = [
    { id: "app", label: "App", icon: "app" },
    { id: "website", label: "Website", icon: "globe" },
    { id: "tool", label: "Tool", icon: "wrench" },
  ];
  const kindIcon = (k: CommunityKind | undefined): IconName => KINDS.find((x) => x.id === k)?.icon ?? "app";
  const hostOf = (url: string) => {
    try {
      return new URL(url).host.replace(/^www\./, "");
    } catch {
      return url;
    }
  };
  const tintStyle = (tint: string | null) => (tint && /^#[0-9a-f]{6}$/i.test(tint) ? tint : null);

  async function editChange(change: Record<string, unknown>, okMsg?: string) {
    busy = "edit";
    const res = await callAdmin("communityEdit", { change }, okMsg);
    busy = null;
    return res;
  }

  // ---------- Publish / preview ----------
  async function publishDraft() {
    const d = q.data;
    if (!d) return;
    const ok = await confirmAction({
      title: `Publish ${d.unpublishedChanges.length} change${d.unpublishedChanges.length === 1 ? "" : "s"}?`,
      body: "The draft replaces the live Community page on every phone.",
      details: d.unpublishedChanges,
      confirmLabel: "Publish to live",
    });
    if (!ok) return;
    busy = "publish";
    const res = (await callAdmin("communityPublish", { revision: d.draftRevision })) as {
      ok: boolean;
      reason?: string;
    } | null;
    if (res?.ok) toasts.ok("Community page published");
    else if (res && !res.ok) toasts.err(`Publish refused: ${res.reason}`);
    busy = null;
  }

  async function refreshRanks() {
    busy = "ranks";
    const res = await callAdmin<{ changed: boolean }>("communityRefreshRanks", {});
    if (res) toasts.ok(res.changed ? "Rankings updated from the latest clicks" : "Rankings already up to date");
    busy = null;
  }

  // ---------- Click analytics ----------
  type Stats = AdminCommunityData["clickStats"][string] | undefined;
  const totalOf = (cs: Stats) => (cs?.clicks ?? 0) + (cs?.sourceClicks ?? 0);
  const clickTip = (cs: Stats) =>
    cs
      ? `Tracked clicks\nMain: ${cs.clicks}\nSource: ${cs.sourceClicks}\n7d: ${cs.last7d}\n30d: ${cs.last30d}`
      : "No tracked clicks yet";

  /** Rank (1-based) of each project in this live section's auto order, mirroring how phones sort
   * it: clicks follow `liveClickRanks`, upvotes follow live counts, manual order breaks ties. The
   * featured top project is lifted out of its section on phones, so it never takes a number here. */
  function sectionRanks(d: AdminCommunityData, live: CommunitySection): Map<string, number> {
    const asc = live.sortDir === "asc";
    const shown = live.projects.filter((p) => !p.hidden && p.id !== d.live.topId).map((p, idx) => ({ id: p.id, idx }));
    let key: (id: string) => number;
    if (live.sort === "popular") {
      const pos = new Map(d.liveClickRanks.map((id, i) => [id, i]));
      key = (id) => {
        const r = pos.get(id);
        if (r === undefined) return asc ? -1 : Number.POSITIVE_INFINITY;
        return asc ? pos.size - 1 - r : r;
      };
    } else if (live.sort === "upvotes") {
      key = (id) => (asc ? 1 : -1) * Math.max(0, Math.floor(d.voteCounts[id] ?? 0));
    } else {
      return new Map();
    }
    const ordered = shown.map((x) => ({ ...x, k: key(x.id) })).sort((a, b) => a.k - b.k || a.idx - b.idx);
    return new Map(ordered.map((x, i) => [x.id, i + 1]));
  }

  const SPARK_DAYS = 14;
  const DAY_MS = 86_400_000;
  const IST_MS = 19_800_000;

  /** Last 14 IST days ending today, zero-filled, so gaps read as quiet days rather than vanish. */
  function sparkDays(cs: Stats) {
    const byDay = new Map((cs?.daily ?? []).map((d) => [d.day, d]));
    const today = Date.now() + IST_MS;
    return Array.from({ length: SPARK_DAYS }, (_, i) => {
      const day = new Date(today - (SPARK_DAYS - 1 - i) * DAY_MS).toISOString().slice(0, 10);
      const d = byDay.get(day);
      return { day, clicks: d?.clicks ?? 0, sourceClicks: d?.sourceClicks ?? 0 };
    });
  }
  const shortDay = (day: string) =>
    new Date(`${day}T00:00:00Z`).toLocaleDateString(undefined, { month: "short", day: "numeric", timeZone: "UTC" });

  async function startPreview() {
    busy = "preview";
    const res = (await callAdmin("communityStartPreview", {})) as { code: string } | null;
    if (res) toasts.ok(`Preview code ${res.code} is valid for 1 hour`);
    busy = null;
  }

  // ---------- Sections ----------
  async function addSection() {
    const title = await promptText({
      title: "New section",
      body: "Sections group projects on the Community page.",
      input: { label: "Section title", placeholder: "Untitled", optional: true, maxlength: 40 },
      confirmLabel: "Add section",
    });
    if (title === null) return;
    await editChange({ op: "addSection", title: title.trim() || null }, "Section added");
  }

  async function renameSection(sectionId: string, currentTitle: string | null) {
    const next = await promptText({
      title: "Rename section",
      input: { label: "Section title", value: currentTitle ?? "", placeholder: "Untitled", optional: true, maxlength: 40 },
      confirmLabel: "Rename",
    });
    if (next === null) return;
    await editChange({ op: "renameSection", sectionId, title: next.trim() || null }, "Section renamed");
  }

  async function removeSection(sectionId: string, title: string | null) {
    const ok = await confirmAction({
      title: `Delete "${title ?? "Untitled"}"?`,
      body: "The section is empty. This only changes the draft.",
      confirmLabel: "Delete section",
      tone: "danger",
    });
    if (ok) await editChange({ op: "removeSection", sectionId }, "Section removed");
  }

  const SORT_LABEL: Record<Exclude<SectionSort, "manual">, string> = { popular: "clicks", upvotes: "upvotes" };

  async function setSort(sec: CommunitySection, sort: SectionSort, sortDir: SortDir = sec.sortDir ?? "desc") {
    if ((sec.sort ?? "manual") === sort && (sec.sortDir ?? "desc") === sortDir) return;
    const dir = sort === "manual" ? undefined : sortDir;
    await editChange(
      { op: "sortSection", sectionId: sec.id, sort, ...(dir ? { sortDir: dir } : {}) },
      sort === "manual"
        ? "Section back to manual order in draft"
        : `Section will order by ${SORT_LABEL[sort]}, ${dir === "asc" ? "lowest" : "highest"} first, once published`,
    );
  }

  // ---------- Project drawer (add + edit) ----------
  let projOpen = $state(false);
  let editing = $state<CommunityProject | null>(null);
  let fName = $state("");
  let fMaker = $state("");
  let fDesc = $state("");
  let fKind = $state<CommunityKind>("app");
  let fUrl = $state("");
  let fSourceUrl = $state("");
  let fSectionId = $state("");
  let fColor = $state<"theme" | "icon">("theme");

  // Keep the drawer in sync with live edits to the project being edited (size, section, icon).
  const editingLive = $derived.by(() => {
    if (!editing || !q.data) return null;
    for (const s of q.data.draft.sections) {
      const p = s.projects.find((x) => x.id === editing!.id);
      if (p) return { project: p, sectionId: s.id };
    }
    return null;
  });

  function openAddProject() {
    editing = null;
    fName = "";
    fMaker = "";
    fDesc = "";
    fKind = "app";
    fUrl = "";
    fSourceUrl = "";
    fSectionId = "";
    projOpen = true;
  }

  function openEditProject(p: CommunityProject) {
    editing = p;
    fName = p.name;
    fMaker = p.maker;
    fDesc = p.description;
    fKind = p.kind;
    fUrl = p.url;
    fSourceUrl = p.sourceUrl ?? "";
    fColor = p.color;
    projOpen = true;
  }

  async function saveProject() {
    if (!fName.trim() || !fMaker.trim() || !fDesc.trim() || !fUrl.trim()) {
      toasts.err("Name, maker, description and URL are required.");
      return;
    }
    busy = "project";
    let res: unknown;
    if (editing) {
      res = await callAdmin(
        "communityEdit",
        {
          change: {
            op: "patch",
            id: editing.id,
            patch: {
              name: fName,
              maker: fMaker,
              description: fDesc,
              kind: fKind,
              url: fUrl,
              sourceUrl: fSourceUrl.trim() || null,
              color: fColor,
            },
          },
        },
        "Project updated in draft",
      );
    } else {
      res = await callAdmin(
        "communityAddProject",
        {
          name: fName,
          maker: fMaker,
          description: fDesc,
          kind: fKind,
          url: fUrl,
          sourceUrl: fSourceUrl.trim() || null,
          ...(fSectionId ? { sectionId: fSectionId } : {}),
        },
        `Added ${fName} to draft`,
      );
    }
    busy = null;
    if (res) projOpen = false;
  }

  async function removeProject(p: CommunityProject) {
    const ok = await confirmAction({
      title: `Remove ${p.name}?`,
      body: "Deletes the project and its upvotes from the draft. This can't be undone.",
      confirmLabel: "Remove project",
      tone: "danger",
    });
    if (!ok) return;
    const res = await editChange({ op: "remove", id: p.id }, `Removed ${p.name}`);
    if (res && editing?.id === p.id) projOpen = false;
  }

  // ---------- Icon upload (click or drop) ----------
  let previews = $state<Record<string, string>>({});
  let dragOver = $state<string | null>(null);

  async function uploadIcon(projectId: string, file: File | undefined) {
    if (!file) return;
    if (!/^image\/(png|jpeg|webp)$/.test(file.type)) {
      toasts.err("Icon must be a PNG, JPG or WebP image.");
      return;
    }
    if (file.size > 512 * 1024) {
      toasts.err("Icon must be 512 KB or smaller (128–1024 px square).");
      return;
    }
    const url = URL.createObjectURL(file);
    previews[projectId] = url;
    busy = `icon:${projectId}`;
    try {
      const base64 = await fileToBase64(file);
      await callAdmin("communityUploadIcon", { target: { project: projectId }, base64 }, "Icon uploaded to draft");
    } catch (e) {
      toasts.err(e instanceof Error ? e.message : "Failed to read file.");
    }
    busy = null;
    delete previews[projectId];
    URL.revokeObjectURL(url);
  }

  function onFilePick(projectId: string, e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    void uploadIcon(projectId, file);
  }

  function onDrop(projectId: string, e: DragEvent) {
    e.preventDefault();
    dragOver = null;
    void uploadIcon(projectId, e.dataTransfer?.files?.[0]);
  }

  // ---------- Applications ----------
  async function approveApp(app: CommunityApplication) {
    busy = `app:${app.id}`;
    const res = (await callAdmin("communityDecideApp", { id: app.id, decision: "approved" })) as {
      ok: boolean;
      reason?: string;
    } | null;
    if (res?.ok) toasts.ok("Approved into draft");
    else if (res && !res.ok) toasts.err(`Could not approve: ${res.reason}`);
    busy = null;
  }

  async function declineApp(app: CommunityApplication) {
    const reason = await promptText({
      title: `Decline ${app.fields.name ?? "this application"}?`,
      body: `${app.discordUsername} gets a Discord DM with the reason, if you give one.`,
      input: { label: "Reason", placeholder: "e.g. Link is broken", optional: true, multiline: true, maxlength: 300 },
      confirmLabel: "Decline",
      tone: "danger",
    });
    if (reason === null) return;
    busy = `app:${app.id}`;
    const res = (await callAdmin("communityDecideApp", {
      id: app.id,
      decision: "declined",
      ...(reason.trim() ? { reason: reason.trim() } : {}),
    })) as { ok: boolean; reason?: string } | null;
    if (res?.ok) toasts.ok("Application declined");
    else if (res && !res.ok) toasts.err(`Could not decline: ${res.reason}`);
    busy = null;
  }

  // ---------- Page settings ----------
  let pageTitle = $state("");
  let applyTitle = $state("");
  let applyBody = $state("");
  let settingsSynced = $state(false);

  $effect(() => {
    const d = q.data;
    if (d && !settingsSynced) {
      pageTitle = d.draft.title;
      applyTitle = d.draft.apply.title;
      applyBody = d.draft.apply.body;
      settingsSynced = true;
    }
  });

  const copyDirty = $derived(
    !!q.data &&
      (pageTitle !== q.data.draft.title || applyTitle !== q.data.draft.apply.title || applyBody !== q.data.draft.apply.body),
  );

  async function savePageWords(e: SubmitEvent) {
    e.preventDefault();
    busy = "words";
    const res = await callAdmin(
      "communityEdit",
      { change: { op: "words", title: pageTitle, applyTitle, applyBody } },
      "Page copy updated in draft",
    );
    if (res) settingsSynced = false;
    busy = null;
  }
</script>

<PageHeader icon="grid" title="Community" subtitle="Curate student projects. Edit the draft, preview it on a phone, then publish.">
  <button type="button" disabled={busy !== null || !q.data} onclick={addSection}>
    <Icon name="folder-plus" size={14} />
    Section
  </button>
  <button type="button" class="primary" disabled={!q.data} onclick={openAddProject}>
    <Icon name="plus" size={14} />
    Add project
  </button>
</PageHeader>

{#if q.loading && !q.data}
  <div class="stack">
    <div class="skeleton" style="height: 58px;"></div>
    <div class="skeleton" style="height: 36px; width: 360px;"></div>
    <div class="skeleton" style="height: 260px;"></div>
  </div>
{:else if q.error && !q.data}
  <div class="banner danger"><Icon name="alert-circle" size={15} /><span>{q.error}</span></div>
{:else if q.data}
  {@const data = q.data}
  {@const pending = data.unpublishedChanges.length}
  {@const totalProjects = data.draft.sections.reduce((n, s) => n + s.projects.length, 0)}

  <!-- Draft / live status bar -->
  <Collapsible bind:open={showDiff}>
    {#snippet render({ props })}
      <section {...props} class="status-bar card" class:dirty={pending > 0}>
        <div class="sb-main">
          <span class="sb-icon">
            <Icon name={pending > 0 ? "git-branch" : "check-circle"} size={16} />
          </span>
          <div class="grow" style="min-width: 0;">
            <div class="sb-title">
              {#if pending > 0}
                {pending} unpublished change{pending === 1 ? "" : "s"} in draft
              {:else}
                Live matches draft
              {/if}
            </div>
            <div class="sb-revs">
              <span>Live <span class="mono">r{data.liveRevision}</span></span>
              <Icon name="arrow-left" size={11} />
              <span>Draft <span class="mono">r{data.draftRevision}</span></span>
              {#if pending > 0}
                <CollapsibleTrigger type="button" class="cms-diff-toggle">
                  {showDiff ? "Hide" : "Show"} changes
                  <Icon name={showDiff ? "chevron-up" : "chevron-down"} size={12} />
                </CollapsibleTrigger>
              {/if}
            </div>
          </div>
          <div class="row nowrap sb-actions">
            {#if data.live.sections.some((s) => s.sort === "popular")}
              <button type="button" class="sm" disabled={busy !== null} onclick={refreshRanks} title="Re-rank click-ordered sections from the latest clicks now instead of waiting for the 15-minute refresh">
                <Icon name="refresh" size={13} class={busy === "ranks" ? "spin" : ""} />
                Refresh rankings
              </button>
            {/if}
            {#if data.preview}
              <CopyChip label="Preview" value={data.preview.code} title="Copy preview code (expires {formatRelative(data.preview.expiresAt)})" />
            {/if}
            <button type="button" class="sm" disabled={busy !== null} onclick={startPreview} title="Generate a 1-hour preview code for the app">
              <Icon name="eye" size={13} />
              {data.preview ? "New code" : "Preview code"}
            </button>
            <button type="button" class="sm primary" disabled={busy !== null || pending === 0} onclick={publishDraft}>
              <Icon name="upload" size={13} />
              Publish
            </button>
          </div>
        </div>
        {#if pending > 0}
          <CollapsiblePanel class="cms-diff-panel">
            <ul class="diff">
              {#each data.unpublishedChanges as c, i (i)}
                <li><span class="diff-mark">~</span>{c}</li>
              {/each}
            </ul>
          </CollapsiblePanel>
        {/if}
      </section>
    {/snippet}
  </Collapsible>

  <!-- Tabs -->
  <Tabs bind:value={() => tab, (v) => (tab = TABS.find((t) => t === v) ?? tab)}>
    <TabsList class="cms-tabs" aria-label="Community page">
      <TabsTab value="projects">
        Projects <span class="count">{totalProjects}</span>
      </TabsTab>
      <TabsTab value="applications">
        Applications
        {#if data.pendingApplications.length > 0}
          <span class="count warn">{data.pendingApplications.length}</span>
        {/if}
      </TabsTab>
      <TabsTab value="settings">Page settings</TabsTab>
    </TabsList>

    <TabsPanel value="projects">
      {#if data.draft.sections.length === 0}
        <div class="card empty">
          <span class="empty-icon"><Icon name="grid" size={18} /></span>
          <strong>No sections yet</strong>
          <p>Add a section, then fill it with student projects.</p>
          <button type="button" class="sm primary" onclick={addSection}><Icon name="folder-plus" size={12} />Add section</button>
        </div>
      {:else}
        <div class="stack">
          {#each data.draft.sections as sec, secIdx (sec.id)}
            {@const sort = sec.sort ?? "manual"}
            {@const dir = sec.sortDir ?? "desc"}
            {@const auto = sort !== "manual"}
            {@const liveSec = data.live.sections.find((s) => s.id === sec.id)}
            {@const liveSort = liveSec?.sort ?? "manual"}
            {@const liveDir = liveSec?.sortDir ?? "desc"}
            {@const liveMatches = auto && liveSort === sort && liveDir === dir}
            {@const ranks = liveSec && liveSort !== "manual" && liveSort === sort ? sectionRanks(data, liveSec) : new Map<string, number>()}
            {@const tieTip = sort === "upvotes" ? "Tie-breaker order for projects with equal upvotes" : "Tie-breaker order for projects without clicks"}
            <section class="section">
              <header class="sec-head">
                <div class="row nowrap grow" style="min-width: 0;">
                  <h3 class="truncate">{sec.title ?? "Untitled section"}</h3>
                  <span class="count">{sec.projects.length}</span>
                  <span class="mono faint sec-id">{sec.id}</span>
                </div>
                <div class="row nowrap sort-ctl">
                  <ToggleGroup
                    class="seg xs"
                    aria-label="Order of {sec.title ?? 'Untitled section'}"
                    deselectable={false}
                    disabled={busy !== null}
                    value={[sort]}
                    onValueChange={(next, details) => {
                      details.cancel();
                      const picked = SORTS.find((x) => x === next[0]);
                      if (picked) setSort(sec, picked);
                    }}
                  >
                    <Toggle type="button" value="manual" title="Order exactly as arranged here">Manual</Toggle>
                    <Toggle type="button" value="popular" title="Order the live section by tracked clicks"><Icon name="trending-up" size={12} />Clicks</Toggle>
                    <Toggle type="button" value="upvotes" title="Order the live section by student upvotes"><Icon name="thumbs-up" size={12} />Upvotes</Toggle>
                  </ToggleGroup>
                  {#if auto}
                    {@const nextDir = dir === "desc" ? "asc" : "desc"}
                    <button
                      type="button"
                      class="sm dir-btn"
                      disabled={busy !== null}
                      title={dir === "desc"
                        ? `Highest ${SORT_LABEL[sort]} first. Click for lowest first`
                        : `Lowest ${SORT_LABEL[sort]} first. Click for highest first`}
                      aria-label="Sort direction: {dir === 'desc' ? 'descending' : 'ascending'}. Switch to {nextDir === 'desc' ? 'descending' : 'ascending'}"
                      onclick={() => setSort(sec, sort, nextDir)}
                      transition:slide={{ axis: "x", duration: 140 }}
                    >
                      <Icon name={dir === "desc" ? "arrow-down" : "arrow-up"} size={12} />{dir === "desc" ? "Desc" : "Asc"}
                    </button>
                  {/if}
                </div>
                <div class="row nowrap sec-actions">
                  <button type="button" class="ghost icon sm" title="Move up" aria-label="Move section up" disabled={secIdx === 0 || busy !== null} onclick={() => editChange({ op: "moveSection", sectionId: sec.id, by: -1 })}>
                    <Icon name="arrow-up" size={14} />
                  </button>
                  <button type="button" class="ghost icon sm" title="Move down" aria-label="Move section down" disabled={secIdx === data.draft.sections.length - 1 || busy !== null} onclick={() => editChange({ op: "moveSection", sectionId: sec.id, by: 1 })}>
                    <Icon name="arrow-down" size={14} />
                  </button>
                  <button type="button" class="ghost icon sm" title="Rename" aria-label="Rename section" disabled={busy !== null} onclick={() => renameSection(sec.id, sec.title)}>
                    <Icon name="pencil" size={13} />
                  </button>
                  {#if sec.projects.length === 0}
                    <button type="button" class="ghost icon sm del" title="Delete empty section" aria-label="Delete section" disabled={busy !== null} onclick={() => removeSection(sec.id, sec.title)}>
                      <Icon name="trash" size={13} />
                    </button>
                  {/if}
                </div>
              </header>

              {#if auto}
                {@const which = dir === "desc" ? "highest" : "lowest"}
                <div class="sort-note" transition:slide={{ duration: 160 }}>
                  <Icon name={sort === "upvotes" ? "thumbs-up" : "trending-up"} size={13} />
                  <span>
                    {#if sort === "popular"}
                      {#if liveMatches}
                        Live order follows clicks, {which} first, refreshed every 15 min and on publish.
                      {:else}
                        Ordering by clicks, {which} first, starts once you publish; it then refreshes every 15 min.
                      {/if}
                      {dir === "asc" ? "Projects without clicks come first." : "Projects without clicks come last."}
                      Featured stays pinned; the order below breaks ties.
                    {:else}
                      {#if liveMatches}
                        Live order follows student upvotes, {which} first, and updates the moment votes change.
                      {:else}
                        Ordering by upvotes, {which} first, starts once you publish; it then follows votes live.
                      {/if}
                      Featured stays pinned; the order below breaks ties between equal counts.
                    {/if}
                  </span>
                </div>
              {/if}

              {#if sec.projects.length === 0}
                <div class="sec-empty">Empty section. Add a project or move one here.</div>
              {:else}
                <div class="proj-grid">
                  {#each sec.projects as p, pIdx (p.id)}
                    {@const isTop = data.draft.topId === p.id}
                    {@const tint = tintStyle(p.tint)}
                    {@const preview = previews[p.id]}
                    {@const cs = data.clickStats[p.id]}
                    {@const rank = ranks.get(p.id)}
                    <article class="proj" class:wide={p.size === "wide" || isTop} class:top={isTop} class:hidden-proj={p.hidden} style:--tint={tint}>
                      <div class="proj-head">
                        <label
                          class="icon-drop"
                          class:over={dragOver === p.id}
                          class:uploading={busy === `icon:${p.id}`}
                          title="Click or drop an image to replace the icon"
                          ondragover={(e) => {
                            e.preventDefault();
                            dragOver = p.id;
                          }}
                          ondragleave={() => (dragOver = null)}
                          ondrop={(e) => onDrop(p.id, e)}
                        >
                          {#if preview}
                            <img src={preview} alt="" />
                          {:else if p.icon}
                            <img src="{data.iconBase}{p.icon}" alt="" />
                          {:else}
                            <span class="icon-ph">{p.name.slice(0, 1).toUpperCase()}</span>
                          {/if}
                          <span class="icon-over"><Icon name={busy === `icon:${p.id}` ? "refresh" : "upload"} size={14} class={busy === `icon:${p.id}` ? "spin" : ""} /></span>
                          <input type="file" accept="image/png,image/jpeg,image/webp" aria-label="Upload icon for {p.name}" onchange={(e) => onFilePick(p.id, e)} />
                        </label>
                        <div class="grow" style="min-width: 0;">
                          <div class="row nowrap proj-title">
                            {#if rank}<span class="rank num" title="Live {liveSort === 'upvotes' ? 'upvote' : 'click'} rank in this section ({liveDir === 'asc' ? 'lowest' : 'highest'} first)">#{rank}</span>{/if}
                            <strong class="truncate">{p.name}</strong>
                            {#if isTop}<span class="pill accent square"><Icon name="star" size={10} />Featured</span>{/if}
                          </div>
                          <div class="proj-by truncate">by {p.maker}</div>
                        </div>
                        <div class="proj-metrics">
                          <div class="votes clicks" class:quiet={totalOf(cs) === 0} title={clickTip(cs)}>
                            <Icon name="external" size={11} />
                            <span class="num">{totalOf(cs)}</span>
                          </div>
                          <div class="votes" title="Upvotes">
                            <Icon name="arrow-up" size={12} />
                            <span class="num">{data.voteCounts[p.id] ?? 0}</span>
                          </div>
                        </div>
                      </div>

                      <p class="proj-desc">{p.description}</p>

                      <div class="proj-tags">
                        <span class="pill square neutral"><Icon name={kindIcon(p.kind)} size={11} />{p.kind}</span>
                        {#if !isTop}<span class="pill square neutral">{p.size}</span>{/if}
                        {#if p.color === "icon"}<span class="pill square neutral"><span class="swatch"></span>tint</span>{/if}
                        {#if cs && cs.last7d > 0}
                          <span class="pill square info" title="{cs.last7d} clicks in the last 7 days">
                            <Icon name="trending-up" size={11} />+{cs.last7d} 7d
                          </span>
                        {/if}
                        {#if p.hidden}<span class="pill square danger"><Icon name="eye-off" size={11} />Hidden</span>{/if}
                        {#if p.until}<span class="pill square warn"><Icon name="clock" size={11} />until {formatRelative(p.until)}</span>{/if}
                      </div>

                      <footer class="proj-foot">
                        <a class="proj-link truncate" href={p.url} target="_blank" rel="noreferrer">
                          <Icon name="link" size={12} />{hostOf(p.url)}
                        </a>
                        {#if p.sourceUrl}
                          <a class="proj-link" href={p.sourceUrl} target="_blank" rel="noreferrer" title="Source code"><Icon name="github" size={12} /></a>
                        {/if}
                        <span class="spacer"></span>
                        <div class="row nowrap proj-actions">
                          <div class="reorder" class:tiebreak={auto} title={auto ? tieTip : undefined}>
                            {#if auto}<span class="tb-label">Tie-breaker</span>{/if}
                            <button type="button" class="ghost icon sm" title={auto ? "Move up in tie-breaker order" : "Move up"} aria-label="Move {p.name} up" disabled={pIdx === 0 || busy !== null} onclick={() => editChange({ op: "move", id: p.id, by: -1 })}>
                              <Icon name="arrow-up" size={13} />
                            </button>
                            <button type="button" class="ghost icon sm" title={auto ? "Move down in tie-breaker order" : "Move down"} aria-label="Move {p.name} down" disabled={pIdx === sec.projects.length - 1 || busy !== null} onclick={() => editChange({ op: "move", id: p.id, by: 1 })}>
                              <Icon name="arrow-down" size={13} />
                            </button>
                          </div>
                          <button type="button" class="ghost icon sm" title={p.hidden ? "Show" : "Hide"} aria-label={p.hidden ? `Show ${p.name}` : `Hide ${p.name}`} disabled={busy !== null} onclick={() => editChange({ op: "hide", id: p.id, hidden: !p.hidden }, p.hidden ? `${p.name} shown` : `${p.name} hidden`)}>
                            <Icon name={p.hidden ? "eye" : "eye-off"} size={13} />
                          </button>
                          {#if p.hidden}
                            <button type="button" class="ghost icon sm del" title="Remove" aria-label="Remove {p.name}" disabled={busy !== null} onclick={() => removeProject(p)}>
                              <Icon name="trash" size={13} />
                            </button>
                          {/if}
                          <button type="button" class="sm" onclick={() => openEditProject(p)}>
                            <Icon name="pencil" size={12} />Edit
                          </button>
                        </div>
                      </footer>
                    </article>
                  {/each}
                </div>
              {/if}
            </section>
          {/each}
        </div>
      {/if}
    </TabsPanel>
    <TabsPanel value="applications">
      <div class="stack">
        {#if data.pendingApplications.length === 0}
          <div class="card empty">
            <span class="empty-icon"><Icon name="inbox" size={18} /></span>
            <strong>Queue is clear</strong>
            <p>
              {data.draft.apply.open ? "New student submissions will appear here." : "Applications are closed. Open them in Page settings."}
            </p>
          </div>
        {:else}
          <div class="apps">
            {#each data.pendingApplications as app (app.id)}
              <article class="card app">
                <div class="app-head">
                  {#if app.icon}
                    <img class="app-icon" src="{data.iconBase}{app.icon}" alt="" />
                  {:else}
                    <span class="app-icon ph"><Icon name={kindIcon(app.fields.kind)} size={18} /></span>
                  {/if}
                  <div class="grow" style="min-width: 0;">
                    <div class="row nowrap">
                      <strong class="truncate">{app.fields.name ?? app.projectName ?? `Update to ${app.projectId}`}</strong>
                      <span class="pill square {app.projectId ? 'info' : 'ok'}">{app.projectId ? "Edit" : "New"}</span>
                      {#if app.fields.kind}<span class="pill square neutral">{app.fields.kind}</span>{/if}
                    </div>
                    <div class="app-meta">
                      {#if app.fields.maker}<span>by {app.fields.maker}</span>{/if}
                      <span><Icon name="discord" size={11} />{app.discordUsername}</span>
                      <span>{formatRelative(app.createdAt)}</span>
                    </div>
                  </div>
                </div>
                {#if app.fields.description}<p class="app-desc">{app.fields.description}</p>{/if}
                <div class="app-links">
                  {#if app.fields.url}<a href={app.fields.url} target="_blank" rel="noreferrer"><Icon name="link" size={12} />{hostOf(app.fields.url)}</a>{/if}
                  {#if app.fields.sourceUrl}<a href={app.fields.sourceUrl} target="_blank" rel="noreferrer"><Icon name="github" size={12} />Source</a>{/if}
                  {#if app.projectId}<span class="mono faint">→ {app.projectId}</span>{/if}
                </div>
                {#if app.iconNote}
                  <div class="banner warn"><Icon name="image" size={14} /><span>{app.iconNote}</span></div>
                {/if}
                <div class="app-foot">
                  <span class="mono faint small truncate">{app.discordUserId}</span>
                  <span class="spacer"></span>
                  <button type="button" class="sm danger" disabled={busy !== null} onclick={() => declineApp(app)}>
                    <Icon name="x" size={12} />Decline
                  </button>
                  <button type="button" class="sm ok" disabled={busy !== null} onclick={() => approveApp(app)}>
                    <Icon name="check" size={12} />Approve to draft
                  </button>
                </div>
              </article>
            {/each}
          </div>
        {/if}

        {#if data.recentApplications.length > 0}
          <section class="card">
            <div class="card-head">
              <h3><span class="card-title-icon"><Icon name="history" size={15} /></span>Recent decisions</h3>
            </div>
            <div class="table-wrap">
              <table>
                <thead>
                  <tr><th>Project</th><th>Student</th><th>Decision</th><th style="text-align: right;">When</th></tr>
                </thead>
                <tbody>
                  {#each data.recentApplications as a (a.id)}
                    <tr>
                      <td><strong>{a.fields.name ?? a.projectName ?? a.projectId ?? "—"}</strong></td>
                      <td class="muted">{a.discordUsername}</td>
                      <td>
                        <span class="pill {a.status === 'approved' ? 'ok' : 'danger'}">{a.status}</span>
                        {#if a.reason}<span class="faint small"> {a.reason}</span>{/if}
                      </td>
                      <td class="faint num" style="text-align: right;">{formatRelative(a.decidedAt)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          </section>
        {/if}
      </div>
    </TabsPanel>
    <TabsPanel value="settings">
      <div class="settings">
        <section class="card">
          <div class="card-head">
            <h3><span class="card-title-icon"><Icon name="eye" size={15} /></span>Visibility</h3>
          </div>
          <ul class="set-list">
            <li>
              <div class="grow">
                <div class="set-title">Show on More screen <span class="pill square neutral">draft</span></div>
                <div class="hint">Adds a Community entry to the app's More tab once published.</div>
              </div>
              <Switch checked={data.draft.showOnMore} label="Show on More screen" disabled={busy !== null} onchange={(on) => editChange({ op: "showOnMore", on }, "Show on More updated in draft")} />
            </li>
            <li>
              <div class="grow">
                <div class="set-title">Student applications <span class="pill square warn">live</span></div>
                <div class="hint">Takes effect immediately. Students can submit projects from the app.</div>
              </div>
              <Switch checked={data.draft.apply.open} label="Student applications open" tone="ok" disabled={busy !== null} onchange={(open) => editChange({ op: "applyOpen", open }, open ? "Applications opened" : "Applications closed")} />
            </li>
            <li>
              <div class="grow">
                <div class="set-title">Featured project</div>
                <div class="hint">
                  {#if data.draft.topId}
                    <span class="mono">{data.draft.topId}</span> is pinned at the top.
                  {:else}
                    None. Set one from a project's Edit drawer.
                  {/if}
                </div>
              </div>
              {#if data.draft.topId}
                <button type="button" class="sm" disabled={busy !== null} onclick={() => editChange({ op: "noTop" }, "Cleared featured project")}>Clear</button>
              {/if}
            </li>
          </ul>
        </section>

        <form class="card" onsubmit={savePageWords}>
          <div class="card-head">
            <h3><span class="card-title-icon"><Icon name="file" size={15} /></span>Page copy</h3>
            <span class="pill square neutral">draft</span>
          </div>
          <div class="card-pad stack">
            <div class="field">
              <label for="pw-t">Page title</label>
              <input id="pw-t" required bind:value={pageTitle} />
            </div>
            <div class="field">
              <label for="pw-at">Apply card title</label>
              <input id="pw-at" required bind:value={applyTitle} />
            </div>
            <div class="field">
              <label for="pw-ab">Apply card line</label>
              <textarea id="pw-ab" rows="2" required bind:value={applyBody}></textarea>
            </div>
            <div class="row end">
              {#if copyDirty}
                <button type="button" class="ghost sm" onclick={() => (settingsSynced = false)}>Discard</button>
              {/if}
              <button type="submit" class="primary" disabled={busy === "words" || !copyDirty}>Save copy</button>
            </div>
          </div>
        </form>
      </div>
    </TabsPanel>
  </Tabs>

  <!-- Project drawer -->
  <Overlay
    open={projOpen}
    title={editing ? `Edit ${editing.name}` : "Add project"}
    subtitle={editing ? "Changes land in the draft until you publish." : "Adds straight to the draft, skipping the application queue."}
    icon={editing ? "pencil" : "plus"}
    width={540}
    onclose={() => (projOpen = false)}
    onsubmit={saveProject}
  >
    {#if editing && editingLive}
      {@const live = editingLive.project}
      {@const isTop = data.draft.topId === live.id}
      <div class="form-section">
        <span class="section-label">Icon & layout <span class="faint">· applies instantly</span></span>
        <div class="layout-row">
          <label
            class="icon-drop big"
            class:over={dragOver === `d:${live.id}`}
            class:uploading={busy === `icon:${live.id}`}
            ondragover={(e) => {
              e.preventDefault();
              dragOver = `d:${live.id}`;
            }}
            ondragleave={() => (dragOver = null)}
            ondrop={(e) => onDrop(live.id, e)}
          >
            {#if previews[live.id]}
              <img src={previews[live.id]} alt="" />
            {:else if live.icon}
              <img src="{data.iconBase}{live.icon}" alt="" />
            {:else}
              <span class="icon-ph">{live.name.slice(0, 1).toUpperCase()}</span>
            {/if}
            <span class="icon-over"><Icon name={busy === `icon:${live.id}` ? "refresh" : "upload"} size={16} class={busy === `icon:${live.id}` ? "spin" : ""} /></span>
            <input type="file" accept="image/png,image/jpeg,image/webp" aria-label="Upload icon" onchange={(e) => onFilePick(live.id, e)} />
          </label>
          <div class="stack-sm grow">
            <div class="hint">Drop or click to upload. Square PNG, JPG or WebP, 128–1024 px (best 512×512), ≤512 KB, solid background with edge padding.</div>
            <ToggleGroup
              class="seg"
              aria-label="Card size"
              deselectable={false}
              disabled={busy !== null}
              value={[isTop ? "big" : live.size]}
              onValueChange={(next, details) => {
                details.cancel();
                const size = SIZES.find((x) => x.id === next[0])?.id;
                if (size) editChange({ op: "size", id: live.id, size });
              }}
            >
              {#each SIZES as s (s.id)}
                <Toggle type="button" value={s.id}>
                  {#if s.id === "big"}<Icon name="star" size={11} />{/if}{s.label}
                </Toggle>
              {/each}
            </ToggleGroup>
          </div>
        </div>
        {#if data.draft.sections.length > 1}
          <Field class="field">
            <FieldLabel>Section</FieldLabel>
            <Picker
              value={editingLive.sectionId}
              items={data.draft.sections.map((s) => ({ value: s.id, label: s.title ?? "Untitled section" }))}
              disabled={busy !== null}
              onchange={(sectionId) => editChange({ op: "section", id: live.id, sectionId }, "Moved project")}
            />
          </Field>
        {/if}
      </div>
    {/if}

    <div class="form-section">
      <span class="section-label">Details</span>
      <div class="form-grid">
        <div class="field">
          <label for="pf-name">Name</label>
          <input id="pf-name" required maxlength="40" bind:value={fName} />
        </div>
        <div class="field">
          <label for="pf-maker">Maker</label>
          <input id="pf-maker" required maxlength="40" bind:value={fMaker} />
        </div>
      </div>
      <div class="field">
        <span class="label">Kind</span>
        <ToggleGroup
          class="seg full"
          aria-label="Kind"
          deselectable={false}
          bind:value={() => [fKind], (next) => (fKind = KINDS.find((k) => k.id === next[0])?.id ?? fKind)}
        >
          {#each KINDS as k (k.id)}
            <Toggle type="button" value={k.id}><Icon name={k.icon} size={13} />{k.label}</Toggle>
          {/each}
        </ToggleGroup>
      </div>
      <div class="field">
        <label for="pf-desc">Description <span class="opt num">{fDesc.length}/300</span></label>
        <textarea id="pf-desc" rows="3" required maxlength="300" bind:value={fDesc}></textarea>
      </div>
    </div>

    <div class="form-section">
      <span class="section-label">Links</span>
      <div class="field">
        <label for="pf-url">URL <span class="opt">https</span></label>
        <input id="pf-url" type="url" required placeholder="https://…" bind:value={fUrl} />
      </div>
      <div class="field">
        <label for="pf-src">Source URL <span class="opt">Optional</span></label>
        <input id="pf-src" type="url" placeholder="https://github.com/…" bind:value={fSourceUrl} />
      </div>
    </div>

    {#if editingLive}
      {@const live = editingLive.project}
      {@const cs = data.clickStats[live.id]}
      {@const days = sparkDays(cs)}
      {@const peak = Math.max(1, ...days.map((d) => d.clicks + d.sourceClicks))}
      {@const sum14 = days.reduce((n, d) => n + d.clicks + d.sourceClicks, 0)}
      <div class="form-section">
        <span class="section-label">
          Analytics & tracked redirects
          <span class="faint">· {cs?.lastClickedAt ? `last click ${formatRelative(cs.lastClickedAt)}` : "no clicks yet"}</span>
        </span>
        <div class="kpis">
          <div class="kpi" title={clickTip(cs)}>
            <span class="kpi-label">Total</span>
            <strong class="num">{totalOf(cs)}</strong>
          </div>
          <div class="kpi">
            <span class="kpi-label">7 days</span>
            <strong class="num">{cs?.last7d ?? 0}</strong>
          </div>
          <div class="kpi">
            <span class="kpi-label">30 days</span>
            <strong class="num">{cs?.last30d ?? 0}</strong>
          </div>
          <div class="kpi">
            <span class="kpi-label">Source</span>
            <strong class="num">{cs?.sourceClicks ?? 0}</strong>
          </div>
        </div>
        <figure class="spark">
          <figcaption>
            <span>Last 14 days <span class="faint num">· {sum14}</span></span>
            <span class="legend">
              <span><i class="sw main"></i>Main</span>
              <span><i class="sw src"></i>Source</span>
            </span>
          </figcaption>
          <svg viewBox="0 0 {SPARK_DAYS * 10} 48" preserveAspectRatio="none" role="img" aria-label="Clicks per day over the last 14 days, {sum14} in total">
            {#each days as d, i (d.day)}
              {@const mainH = (d.clicks / peak) * 46}
              {@const srcH = (d.sourceClicks / peak) * 46}
              <g>
                <title>{shortDay(d.day)}: {d.clicks} main, {d.sourceClicks} source</title>
                <rect class="hit" x={i * 10} y="0" width="10" height="48" />
                {#if mainH + srcH === 0}
                  <rect class="bar zero" x={i * 10 + 1.5} y="47" width="7" height="1" />
                {:else}
                  <rect class="bar main" x={i * 10 + 1.5} y={48 - mainH} width="7" height={mainH} />
                  <rect class="bar src" x={i * 10 + 1.5} y={48 - mainH - srcH} width="7" height={srcH} />
                {/if}
              </g>
            {/each}
          </svg>
          <div class="spark-axis faint">
            <span>{shortDay(days[0].day)}</span>
            <span>Today</span>
          </div>
        </figure>
        <div class="redirects">
          <CopyChip label="Link" value="{data.redirectBase}{live.id}" title="Copy the tracked redirect to the project URL" />
          {#if live.sourceUrl}
            <CopyChip label="Source" value="{data.redirectBase}{live.id}/source" title="Copy the tracked redirect to the source URL" />
          {/if}
        </div>
        <div class="hint">
          Redirects count a click, then forward with <span class="mono">utm_source=vitap_mate&amp;utm_medium=community</span> added automatically.
        </div>
      </div>
    {/if}

    {#if editing}
      <div class="form-section">
        <span class="section-label">Card colour</span>
        <ToggleGroup
          class="seg"
          aria-label="Card colour"
          deselectable={false}
          bind:value={() => [fColor], (next) => (fColor = next[0] === "icon" ? "icon" : next[0] === "theme" ? "theme" : fColor)}
        >
          <Toggle type="button" value="theme">App theme</Toggle>
          <Toggle type="button" value="icon">Icon tint</Toggle>
        </ToggleGroup>
      </div>
    {:else if data.draft.sections.length > 0}
      <div class="form-section">
        <Field class="field">
          <FieldLabel>Section</FieldLabel>
          <Picker
            bind:value={fSectionId}
            items={[{ value: "", label: "Last section" }, ...data.draft.sections.map((s) => ({ value: s.id, label: s.title ?? "Untitled section" }))]}
          />
        </Field>
      </div>
    {/if}

    {#snippet footer()}
      {#if editing && editingLive?.project.hidden}
        <button type="button" class="danger" disabled={busy !== null} onclick={() => editing && removeProject(editing)}>
          <Icon name="trash" size={12} />Remove
        </button>
      {/if}
      <span class="spacer"></span>
      <button type="button" onclick={() => (projOpen = false)}>Cancel</button>
      <button type="submit" class="primary" disabled={busy === "project"}>{editing ? "Save changes" : "Add to draft"}</button>
    {/snippet}
  </Overlay>
{/if}

<style>
  /* Status bar */
  .status-bar {
    position: sticky;
    top: 12px;
    z-index: 20;
    margin-bottom: 16px;
    overflow: hidden;
    background: rgba(17, 18, 22, 0.9);
    backdrop-filter: blur(10px);
  }
  .status-bar.dirty {
    border-color: var(--warn-line);
    background: linear-gradient(90deg, rgba(241, 169, 59, 0.08), rgba(17, 18, 22, 0.92) 60%);
  }
  .sb-main {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 11px 12px 11px 14px;
    flex-wrap: wrap;
  }
  .sb-icon {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    background: var(--ok-soft);
    border: 1px solid var(--ok-line);
    color: var(--ok);
    flex-shrink: 0;
  }
  .dirty .sb-icon {
    background: var(--warn-soft);
    border-color: var(--warn-line);
    color: var(--warn);
  }
  .sb-title {
    font-weight: 600;
    font-size: 13px;
  }
  .sb-revs {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-3);
    margin-top: 1px;
  }
  .sb-revs .mono {
    font-size: 11px;
    color: var(--text-2);
  }
  :global(.cms-diff-toggle) {
    height: 20px;
    padding: 0 6px;
    margin-left: 6px;
    gap: 3px;
    font-size: 11.5px;
    background: transparent;
    border: none;
    box-shadow: none;
    color: var(--warn-fg);
  }
  :global(.cms-diff-toggle:hover:not(:disabled)) {
    background: var(--warn-soft);
  }
  .diff {
    list-style: none;
    margin: 0;
    padding: 10px 14px 12px 56px;
    border-top: 1px solid var(--hairline);
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12.5px;
    color: var(--text-2);
    max-height: 220px;
    overflow-y: auto;
  }
  :global(.cms-diff-panel) {
    height: var(--collapsible-panel-height);
    overflow: hidden;
    transition: height 0.18s var(--ease-out);
  }
  :global(.cms-diff-panel:is([data-starting-style], [data-ending-style])) {
    height: 0;
  }
  .diff-mark {
    display: inline-block;
    width: 14px;
    color: var(--warn);
    font-family: var(--mono);
  }

  /* Tabs */
  :global(.cms-tabs) {
    display: flex;
    gap: 4px;
    margin-bottom: 16px;
    border-bottom: 1px solid var(--hairline);
  }
  :global(.cms-tabs > button) {
    position: relative;
    height: 36px;
    padding: 0 10px;
    background: transparent;
    border: none;
    border-radius: 6px 6px 0 0;
    box-shadow: none;
    color: var(--text-3);
    font-weight: 500;
  }
  :global(.cms-tabs > button:hover:not(:disabled)) {
    background: transparent;
    color: var(--text);
  }
  :global(.cms-tabs > button[data-selected]) {
    color: var(--text);
  }
  :global(.cms-tabs > button[data-selected]::after) {
    content: "";
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: -1px;
    height: 2px;
    border-radius: 2px;
    background: var(--accent);
  }

  /* Sections */
  .sec-head {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 2px 10px;
  }
  .sec-head h3 {
    font-size: 14px;
  }
  .sec-id {
    font-size: 11px;
  }
  .sec-actions {
    opacity: 0.6;
    transition: opacity 0.15s;
  }
  .section:hover .sec-actions,
  .sec-actions:focus-within {
    opacity: 1;
  }
  .sec-empty {
    padding: 22px;
    border-radius: var(--radius);
    border: 1px dashed var(--border);
    text-align: center;
    color: var(--text-3);
    font-size: 12.5px;
  }
  .del:hover:not(:disabled) {
    color: var(--danger-fg);
  }

  /* Project cards */
  .proj-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: 12px;
  }
  .proj {
    --tint: var(--accent);
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 14px 10px;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    background: var(--surface);
    box-shadow: var(--shadow);
    transition:
      border-color 0.15s,
      transform 0.15s;
  }
  .proj:hover {
    border-color: var(--border-strong);
  }
  .proj.wide {
    grid-column: span 2;
  }
  @media (max-width: 680px) {
    .proj.wide {
      grid-column: auto;
    }
  }
  .proj.top {
    border-color: var(--accent-line);
    background:
      radial-gradient(ellipse 80% 120% at 0% 0%, color-mix(in srgb, var(--tint) 14%, transparent), transparent 60%),
      var(--surface);
  }
  .proj.hidden-proj {
    border-style: dashed;
    background: var(--bg-sunken);
  }
  .proj.hidden-proj > :not(.proj-foot) {
    opacity: 0.55;
  }
  .proj-head {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .proj-title {
    min-width: 0;
  }
  .proj-by {
    font-size: 12px;
    color: var(--text-3);
  }
  .votes {
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
    min-width: 34px;
    padding: 4px 6px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-2);
    font-size: 12px;
    font-weight: 600;
  }
  .proj-desc {
    font-size: 12.5px;
    color: var(--text-2);
    line-height: 1.5;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .proj-tags {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .swatch {
    width: 8px;
    height: 8px;
    border-radius: 2px;
    background: var(--tint);
  }
  .proj-foot {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: auto;
    padding-top: 8px;
    border-top: 1px solid var(--hairline);
  }
  .proj-link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--text-3);
    min-width: 0;
  }
  .proj-link:hover {
    color: var(--text);
    text-decoration: none;
  }
  .proj-actions {
    gap: 2px;
  }
  .proj-metrics {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }
  .votes.clicks {
    color: var(--info-fg);
    border-color: var(--info-line);
    background: var(--info-soft);
  }
  .votes.clicks.quiet {
    color: var(--text-3);
    border-color: var(--border);
    background: var(--surface-2);
  }
  .rank {
    flex-shrink: 0;
    padding: 1px 5px;
    border-radius: 5px;
    font-size: 11px;
    font-weight: 700;
    color: var(--accent-fg);
    background: var(--accent-soft);
    border: 1px solid var(--accent-line);
  }

  /* Auto ordering */
  .sort-ctl {
    gap: 4px;
  }
  .dir-btn {
    /* matches the outer height of the xs segmented control beside it */
    height: 28px;
    padding: 0 8px;
    gap: 4px;
    font-size: 11.5px;
    white-space: nowrap;
    overflow: hidden;
  }
  :global(.seg.xs > button) {
    height: 22px;
    padding: 0 8px;
    gap: 4px;
    font-size: 11.5px;
  }
  .sort-note {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin: 0 0 10px;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--accent-line);
    background: var(--accent-soft);
    color: var(--text-2);
    font-size: 12px;
    line-height: 1.45;
  }
  .sort-note > :global(svg) {
    margin-top: 2px;
    color: var(--accent-fg);
  }
  .reorder {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  .reorder.tiebreak {
    padding-left: 6px;
    border-radius: 6px;
    border: 1px dashed var(--border);
    opacity: 0.7;
  }
  .reorder.tiebreak:hover,
  .reorder.tiebreak:focus-within {
    opacity: 1;
  }
  .tb-label {
    font-size: 10.5px;
    color: var(--text-3);
    white-space: nowrap;
  }

  /* Drawer analytics */
  .kpis {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px;
  }
  .kpi {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-sunken);
    border: 1px solid var(--hairline);
  }
  .kpi-label {
    font-size: 11px;
    color: var(--text-3);
  }
  .kpi strong {
    font-size: 16px;
    line-height: 1.2;
  }
  .spark {
    margin: 0;
    padding: 10px 10px 8px;
    border-radius: var(--radius-sm);
    background: var(--bg-sunken);
    border: 1px solid var(--hairline);
  }
  .spark figcaption {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 8px;
    font-size: 11.5px;
    color: var(--text-2);
  }
  .legend {
    display: inline-flex;
    gap: 10px;
    color: var(--text-3);
  }
  .legend span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .sw {
    width: 8px;
    height: 8px;
    border-radius: 2px;
  }
  .sw.main,
  .bar.main {
    background: var(--info);
    fill: var(--info);
  }
  .sw.src,
  .bar.src {
    background: var(--accent);
    fill: var(--accent);
  }
  .spark svg {
    display: block;
    width: 100%;
    height: 48px;
  }
  .bar.zero {
    fill: var(--border);
  }
  .hit {
    fill: transparent;
  }
  .spark g:hover .hit {
    fill: var(--surface-2);
  }
  .spark-axis {
    display: flex;
    justify-content: space-between;
    margin-top: 4px;
    font-size: 10.5px;
  }
  .redirects {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  /* Icon dropzone */
  .icon-drop {
    position: relative;
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    border-radius: 11px;
    overflow: hidden;
    flex-shrink: 0;
    cursor: pointer;
    background: color-mix(in srgb, var(--tint) 22%, var(--surface-3));
    border: 1px solid var(--border);
    transition:
      border-color 0.15s,
      box-shadow 0.15s;
  }
  .icon-drop.big {
    width: 72px;
    height: 72px;
    border-radius: 16px;
  }
  .icon-drop img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .icon-ph {
    font-weight: 700;
    font-size: 17px;
    color: var(--text);
  }
  .icon-drop.big .icon-ph {
    font-size: 26px;
  }
  .icon-over {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: rgba(8, 9, 12, 0.6);
    color: #fff;
    opacity: 0;
    transition: opacity 0.15s;
  }
  .icon-drop:hover .icon-over,
  .icon-drop.over .icon-over,
  .icon-drop.uploading .icon-over,
  .icon-drop:focus-within .icon-over {
    opacity: 1;
  }
  .icon-drop.over {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .icon-drop input {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    pointer-events: none;
  }
  .layout-row {
    display: flex;
    align-items: center;
    gap: 16px;
  }

  /* Applications */
  .apps {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(360px, 1fr));
    gap: 12px;
  }
  .app {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
  }
  .app-head {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .app-icon {
    width: 40px;
    height: 40px;
    border-radius: 10px;
    object-fit: cover;
    border: 1px solid var(--border);
    flex-shrink: 0;
  }
  .app-icon.ph {
    display: grid;
    place-items: center;
    background: var(--surface-3);
    color: var(--text-2);
  }
  .app-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    font-size: 12px;
    color: var(--text-3);
    margin-top: 2px;
  }
  .app-meta span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .app-desc {
    font-size: 12.5px;
    color: var(--text-2);
  }
  .app-links {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
    font-size: 12px;
  }
  .app-links a {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .app-foot {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 10px;
    margin-top: auto;
    border-top: 1px solid var(--hairline);
  }
  .table-wrap {
    overflow-x: auto;
  }

  /* Settings */
  .settings {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(360px, 1fr));
    gap: 16px;
    align-items: start;
  }
  .set-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .set-list li {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px 16px;
    border-bottom: 1px solid var(--hairline);
  }
  .set-list li:last-child {
    border-bottom: none;
  }
  .set-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 500;
  }
</style>
