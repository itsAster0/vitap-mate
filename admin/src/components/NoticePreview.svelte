<script lang="ts">
  import type { NoticeSeverity } from "../lib/types";
  import Icon, { type IconName } from "./Icon.svelte";

  interface Props {
    severity: NoticeSeverity;
    title: string;
    shortMessage: string;
    body: string;
    dismissible: boolean;
    actionLabel: string;
    belowBuild: boolean;
  }

  let { severity, title, shortMessage, body, dismissible, actionLabel, belowBuild }: Props = $props();

  const tone = $derived(severity === "danger" ? "danger" : severity === "warning" ? "warn" : "info");
  const icon = $derived<IconName>(severity === "danger" ? "alert" : severity === "warning" ? "alert-circle" : "info");
  // The app swaps the action for an update button when the notice targets old builds.
  const action = $derived(belowBuild ? "Update" : actionLabel.trim());
  const fullBody = $derived(body.trim() || shortMessage.trim());
</script>

<figure class="phone" aria-label="Preview on a phone">
  <div class="status-bar" aria-hidden="true">
    <span class="num">9:41</span>
    <span class="notch"></span>
    <span class="bars"><i></i><i></i><i></i></span>
  </div>
  <div class="screen">
    <div class="app-bar" aria-hidden="true">
      <span class="ab-title">Timetable</span>
      <span class="ab-dot"></span>
    </div>

    <div class="banner-card sev-{tone}">
      <span class="bc-icon"><Icon name={icon} size={16} /></span>
      <div class="grow bc-text">
        <strong class:placeholder={!title.trim()}>{title.trim() || "Notice title"}</strong>
        <p class:placeholder={!shortMessage.trim()}>{shortMessage.trim() || "Banner message shown to students."}</p>
      </div>
      {#if dismissible}
        <span class="bc-close" title="Dismissible"><Icon name="x" size={13} /></span>
      {/if}
    </div>

    <div class="sheet">
      <span class="grabber" aria-hidden="true"></span>
      <div class="sheet-head sev-{tone}">
        <span class="bc-icon"><Icon name={icon} size={15} /></span>
        <strong class="truncate">{title.trim() || "Notice title"}</strong>
      </div>
      <p class="sheet-body" class:placeholder={!fullBody}>{fullBody || "The full body shows here when a student opens the banner."}</p>
      <div class="sheet-actions sev-{tone}">
        {#if dismissible}<span class="sa-ghost">Dismiss</span>{/if}
        {#if action}<span class="sa-primary">{action}</span>{:else}<span class="sa-ghost">OK</span>{/if}
      </div>
    </div>
  </div>
  <figcaption class="faint small">
    {dismissible ? "Dismissible until the next revision" : "Sticky: students can't close it"}
  </figcaption>
</figure>

<style>
  .phone {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: center;
  }
  .status-bar,
  .screen {
    width: min(300px, 100%);
  }
  .status-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 26px;
    padding: 0 16px;
    border: 1px solid var(--border);
    border-bottom: none;
    border-radius: 22px 22px 0 0;
    background: var(--bg-sunken);
    font-size: 10.5px;
    color: var(--text-2);
  }
  .notch {
    width: 54px;
    height: 12px;
    border-radius: 999px;
    background: #000;
  }
  .bars {
    display: inline-flex;
    gap: 2px;
    align-items: flex-end;
  }
  .bars i {
    width: 3px;
    border-radius: 1px;
    background: var(--text-2);
  }
  .bars i:nth-child(1) {
    height: 5px;
  }
  .bars i:nth-child(2) {
    height: 7px;
  }
  .bars i:nth-child(3) {
    height: 9px;
  }
  .screen {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 10px 10px 12px;
    border: 1px solid var(--border);
    border-top: none;
    border-radius: 0 0 22px 22px;
    background: var(--bg-sunken);
  }
  .app-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 2px 4px;
  }
  .ab-title {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .ab-dot {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--surface-3);
  }
  .banner-card {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 11px 10px 11px 12px;
    border-radius: 14px;
    background: var(--sev-soft);
    border: 1px solid var(--sev-line);
  }
  .bc-icon {
    display: inline-flex;
    margin-top: 1px;
    color: var(--sev);
  }
  .bc-text {
    min-width: 0;
  }
  .bc-text strong {
    display: block;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  .bc-text p {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .bc-close {
    display: inline-flex;
    color: var(--text-3);
  }
  .placeholder {
    color: var(--text-3) !important;
    font-style: italic;
  }
  .sheet {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px 12px 12px;
    border-radius: 16px;
    background: var(--surface-2);
    border: 1px solid var(--border);
  }
  .grabber {
    align-self: center;
    width: 32px;
    height: 4px;
    border-radius: 999px;
    background: var(--border-strong);
  }
  .sheet-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-size: 13px;
  }
  .sheet-body {
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-2);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 120px;
    overflow-y: auto;
  }
  .sheet-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  .sheet-actions span {
    display: inline-flex;
    align-items: center;
    height: 28px;
    padding: 0 12px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 600;
  }
  .sa-ghost {
    color: var(--sev);
  }
  .sa-primary {
    background: var(--sev);
    color: #0b0c0f;
  }
</style>
