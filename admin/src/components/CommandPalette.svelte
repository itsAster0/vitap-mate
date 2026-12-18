<script lang="ts" module>
  import type { IconName } from "./Icon.svelte";

  type Op = { value: string; label: string; icon: IconName; keywords: string[] };

  const OPS: Op[] = [
    { value: "op:refresh-tracks", label: "Refresh Google Play tracks", icon: "layers", keywords: ["play", "matrix", "release"] },
    { value: "op:poll-play", label: "Poll Google Play", icon: "refresh", keywords: ["release", "watcher", "announce"] },
    { value: "op:publish-pack", label: "Publish script pack", icon: "package", keywords: ["luau", "ota", "script", "channel", "upload"] },
    { value: "op:pack-rollbacks", label: "Script pack rollbacks", icon: "rotate-ccw", keywords: ["luau", "ota", "safe mode", "crash"] },
    { value: "op:pack-crashes", label: "Script pack crashes", icon: "alert-circle", keywords: ["luau", "error", "crash", "quarantine", "vtop", "parse", "telemetry"] },
    { value: "op:pack-cohorts", label: "Script pack cohorts", icon: "users", keywords: ["preview", "dev", "pin", "channel"] },
    { value: "op:probes", label: "Run service probes", icon: "server", keywords: ["health", "engine", "verifier", "proxy", "ping"] },
    { value: "op:discord", label: "Jump to Discord wiring", icon: "discord", keywords: ["channel", "role", "bot", "panel"] },
    { value: "op:audit", label: "Jump to audit log", icon: "history", keywords: ["history", "actions", "log"] },
  ];

  const REGNO = /^\d{2}[A-Z]{3}\d{1,5}$/;
  const SHORT_ID = /^FB[A-Z0-9]{2,8}$/;
</script>

<script lang="ts">
  import {
    Command,
    CommandEmpty,
    CommandGroup,
    CommandGroupLabel,
    CommandInput,
    CommandItem,
    CommandItemIcon,
    CommandItemText,
    CommandList,
    CommandSeparator,
  } from "@ui-sdk/svelte/command";
  import { Dialog, DialogBackdrop, DialogContent, DialogTitle } from "@ui-sdk/svelte/dialog";
  import { callAdmin, toasts } from "../lib/convex.svelte";
  import { isShaPrefix } from "../lib/packs";
  import { NAV_ITEMS, paletteDialog } from "../lib/nav";
  import { router, type SectionId } from "../lib/route.svelte";
  import type { AdminProbeResult, RefreshPlayTracksResult } from "../lib/types";
  import Icon from "./Icon.svelte";

  let open = $state(false);
  let query = $state("");

  const needle = $derived(query.trim().toUpperCase());
  const regno = $derived(REGNO.test(needle) ? needle : null);
  const shortId = $derived(SHORT_ID.test(needle) ? needle : null);
  const shaPrefix = $derived(!regno && !shortId && isShaPrefix(query) ? query.trim().toLowerCase() : null);

  $effect(() => {
    if (!open) query = "";
  });

  async function run(value: string) {
    paletteDialog.close();
    if (value.startsWith("nav:")) {
      router.go(value.slice(4) as SectionId);
    } else if (value.startsWith("acct:")) {
      router.go("accounts", value.slice(5));
    } else if (value.startsWith("fb:")) {
      router.go("feedback", value.slice(3));
    } else if (value.startsWith("sha:")) {
      router.searchAccounts(value.slice(4));
    } else if (value === "op:publish-pack") {
      router.go("packs", "publish");
    } else if (value === "op:pack-rollbacks") {
      router.go("packs", "rollbacks");
    } else if (value === "op:pack-crashes") {
      router.go("packs", "crashes");
    } else if (value === "op:pack-cohorts") {
      router.go("packs", "cohorts");
    } else if (value === "op:discord") {
      router.go("system", "discord");
    } else if (value === "op:audit") {
      router.go("system", "audit");
    } else if (value === "op:refresh-tracks") {
      const res = await callAdmin<RefreshPlayTracksResult>("refreshPlayTracks", {});
      if (!res) return;
      if (!res.ok) toasts.err(res.error);
      else if (!res.configured) toasts.err("Google Play isn't configured on Convex.");
      else toasts.ok(`Play tracks refreshed · highest build ${res.highestVersionCode ?? "—"}`);
    } else if (value === "op:poll-play") {
      const res = await callAdmin<{ checked?: number; announced?: number; updated?: number; configured?: boolean }>("releasePollPlay", {});
      if (!res) return;
      if (res.configured === false) toasts.err("PLAY_SERVICE_ACCOUNT_JSON is not configured on Convex.");
      else toasts.ok(`Polled Play: checked ${res.checked ?? 0}, announced ${res.announced ?? 0}, updated ${res.updated ?? 0}`);
    } else if (value === "op:probes") {
      const res = await callAdmin<AdminProbeResult>("probeServices", {});
      if (!res) return;
      const live = res.services.filter((s) => s.configured);
      const down = live.filter((s) => !s.ok);
      if (down.length > 0) toasts.err(`Down: ${down.map((s) => s.label).join(", ")}`);
      else toasts.ok(`All ${live.length} configured services are up`);
    }
  }
</script>

<Dialog controller={paletteDialog} bind:open>
  <DialogBackdrop class="ui-backdrop" />
  <DialogContent class="palette">
    <DialogTitle class="sr-only">Command palette</DialogTitle>
    <Command bind:query onAction={(value) => void run(value)} loop>
      <div class="pal-search">
        <Icon name="search" size={15} />
        <CommandInput class="pal-input" aria-label="Search sections and commands" placeholder="Jump to a section, regno, pack SHA or FB thread…" />
        <span class="kbd">esc</span>
      </div>
      <CommandEmpty class="pal-empty">No matches. Try a section name, a regno like 22BCE7001, or FBXXXX.</CommandEmpty>
      <CommandList class="pal-list">
        {#if regno || shortId || shaPrefix}
          <CommandGroup>
            <CommandGroupLabel class="pal-group">Open</CommandGroupLabel>
            {#if regno}
              <CommandItem class="pal-item" value="acct:{regno}" label={query}>
                <CommandItemIcon class="pal-icon"><Icon name="user" size={14} /></CommandItemIcon>
                <span class="grow">Inspect account <span class="mono">{regno}</span></span>
                <Icon name="arrow-right" size={13} class="pal-go" />
              </CommandItem>
            {/if}
            {#if shaPrefix}
              <CommandItem class="pal-item" value="sha:{shaPrefix}" label={query}>
                <CommandItemIcon class="pal-icon"><Icon name="package" size={14} /></CommandItemIcon>
                <span class="grow">Accounts on pack <span class="mono">{shaPrefix.slice(0, 12)}</span></span>
                <Icon name="arrow-right" size={13} class="pal-go" />
              </CommandItem>
            {/if}
            {#if shortId}
              <CommandItem class="pal-item" value="fb:{shortId}" label={query}>
                <CommandItemIcon class="pal-icon"><Icon name="message" size={14} /></CommandItemIcon>
                <span class="grow">Open feedback <span class="mono">{shortId}</span></span>
                <Icon name="arrow-right" size={13} class="pal-go" />
              </CommandItem>
            {/if}
          </CommandGroup>
          <CommandSeparator class="pal-sep" />
        {/if}
        <CommandGroup>
          <CommandGroupLabel class="pal-group">Go to</CommandGroupLabel>
          {#each NAV_ITEMS as item (item.id)}
            <CommandItem class="pal-item" value="nav:{item.id}" label={item.label} keywords={[item.id]}>
              <CommandItemIcon class="pal-icon"><Icon name={item.icon} size={14} /></CommandItemIcon>
              <CommandItemText class="grow pal-text">{item.label}</CommandItemText>
              <span class="kbd">{item.key}</span>
            </CommandItem>
          {/each}
        </CommandGroup>
        <CommandSeparator class="pal-sep" />
        <CommandGroup>
          <CommandGroupLabel class="pal-group">Operations</CommandGroupLabel>
          {#each OPS as op (op.value)}
            <CommandItem class="pal-item" value={op.value} label={op.label} keywords={op.keywords}>
              <CommandItemIcon class="pal-icon"><Icon name={op.icon} size={14} /></CommandItemIcon>
              <CommandItemText class="grow pal-text">{op.label}</CommandItemText>
            </CommandItem>
          {/each}
        </CommandGroup>
      </CommandList>
      <footer class="pal-foot">
        <span><span class="kbd">↑</span><span class="kbd">↓</span> move</span>
        <span><span class="kbd">↵</span> run</span>
        <span class="grow"></span>
        <span class="faint">{router.section}</span>
      </footer>
    </Command>
  </DialogContent>
</Dialog>

<style>
  :global(.palette) {
    margin: 12vh auto auto;
    width: min(580px, calc(100vw - 32px));
    max-height: min(560px, calc(100dvh - 24vh));
    display: flex;
    flex-direction: column;
    padding: 0;
    overflow: hidden;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-strong);
    background: var(--overlay);
    color: var(--text);
    box-shadow: var(--shadow-lg);
    outline: none;
    transition:
      opacity 0.16s var(--ease-out),
      scale 0.16s var(--ease-out);
  }
  :global(.palette:is([data-starting-style], [data-ending-style])) {
    opacity: 0;
    scale: 0.97;
  }
  :global(.palette [data-slot="command"]) {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
  }
  .pal-search {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 14px;
    height: 50px;
    border-bottom: 1px solid var(--hairline);
    color: var(--text-3);
  }
  :global(.pal-input) {
    flex: 1;
    height: 100%;
    padding: 0;
    border: none;
    background: transparent;
    box-shadow: none;
    font-size: 14px;
    color: var(--text);
  }
  :global(.pal-input:focus) {
    outline: none;
    box-shadow: none;
  }
  :global(.pal-list) {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 6px;
  }
  :global(.pal-empty) {
    padding: 22px 16px;
    font-size: 12.5px;
    color: var(--text-3);
    text-align: center;
  }
  :global(.pal-empty:not([data-empty])) {
    display: none;
  }
  :global(.pal-group) {
    padding: 8px 8px 4px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-3);
  }
  :global(.pal-sep) {
    height: 1px;
    margin: 6px 4px;
    background: var(--hairline);
  }
  :global(.pal-item) {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 34px;
    padding: 0 10px;
    border-radius: 7px;
    font-size: 13px;
    color: var(--text-2);
    cursor: pointer;
  }
  :global(.pal-item[data-highlighted]) {
    background: var(--surface-3);
    color: var(--text);
  }
  :global(.pal-item[data-pending]) {
    opacity: 0.6;
  }
  :global(.pal-icon) {
    display: inline-flex;
    color: var(--text-3);
  }
  :global(.pal-item[data-highlighted] .pal-icon) {
    color: var(--accent-fg);
  }
  :global(.pal-text mark) {
    background: transparent;
    color: var(--accent-fg);
    font-weight: 600;
  }
  :global(.pal-go) {
    color: var(--text-3);
  }
  .pal-foot {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 14px;
    border-top: 1px solid var(--hairline);
    background: var(--surface);
    font-size: 11.5px;
    color: var(--text-3);
  }
  .pal-foot > span {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
</style>
