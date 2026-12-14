<script lang="ts" module>
  import type { PickerOption } from "./Picker.svelte";

  export interface PushTarget {
    regno: string;
    /** Pre-selected deviceId, or `null` to target all FCM-enabled phones on the account. */
    deviceId: string | null;
    devices: Array<{ deviceId: string; label: string | null; platform: string; hasFcmToken: boolean }>;
  }

  const DEFAULT_TITLE = "Vitap Mate";
  const DEFAULT_BODY = "Test push notification from Vitap Mate.";
  const ALL_DEVICES = "__all__";

  const OPEN_ROUTES: PickerOption[] = [
    { value: "", label: "None (open app)" },
    { value: "inbox", label: "Changes / Inbox" },
    { value: "feedback", label: "Feedback" },
    { value: "community", label: "Community" },
    { value: "updates", label: "Updates / About" },
    { value: "settings", label: "Settings" },
    { value: "timetable", label: "Timetable" },
    { value: "attendance", label: "Attendance" },
    { value: "marks", label: "Marks" },
    { value: "exams", label: "Exams" },
    { value: "outing", label: "Outing" },
    { value: "mess", label: "Mess" },
  ];

  const PUSH_OUTCOME: Record<string, string> = {
    sent: "Push notification sent.",
    off: "FCM is off on the server (FIREBASE_CREDENTIALS_JSON is not configured).",
    no_fcm_token: "No FCM token is registered for this phone.",
    device_not_found: "That phone is no longer linked to this account.",
    account_not_found: "Account not found.",
    no_devices: "No phones are linked to this account.",
    token_invalid: "FCM rejected the token, so it was cleared.",
    failed: "FCM failed to deliver the push. Check Convex logs for details.",
  };
</script>

<script lang="ts">
  import { Field, FieldDescription, FieldLabel } from "@ui-sdk/svelte/field";
  import { Input } from "@ui-sdk/svelte/input";
  import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/svelte/segmented-control";
  import { Textarea } from "@ui-sdk/svelte/textarea";
  import { callAdmin, toasts } from "../lib/convex.svelte";
  import type { AccountSendPushResult } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Overlay from "./Overlay.svelte";
  import Picker from "./Picker.svelte";

  interface Props {
    target: PushTarget | null;
    onclose: () => void;
  }

  let { target, onclose }: Props = $props();

  let shownFor = $state<PushTarget | null>(null);
  let selectedDevice = $state(ALL_DEVICES);
  let title = $state(DEFAULT_TITLE);
  let body = $state(DEFAULT_BODY);
  let openRoute = $state("");
  let tag = $state("");
  let delivery = $state<"notification" | "data">("notification");
  let busy = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    if (target && target !== shownFor) {
      shownFor = target;
      const fcm = target.devices.filter((d) => d.hasFcmToken);
      selectedDevice = target.deviceId ?? (fcm.length === 1 ? fcm[0]!.deviceId : ALL_DEVICES);
      title = DEFAULT_TITLE;
      body = DEFAULT_BODY;
      openRoute = "";
      tag = "";
      delivery = "notification";
      busy = false;
      error = null;
    }
  });

  const shown = $derived(target ?? shownFor);
  const fcmDevices = $derived((shown?.devices ?? []).filter((d) => d.hasFcmToken));
  const targetOptions = $derived<PickerOption[]>([
    ...(fcmDevices.length > 1 ? [{ value: ALL_DEVICES, label: `All FCM phones (${fcmDevices.length})` }] : []),
    ...fcmDevices.map((d) => ({
      value: d.deviceId,
      label: `${d.label ?? "Unnamed phone"} (${d.platform} · ${d.deviceId.slice(0, 8)})`,
    })),
  ]);
  const selectedDeviceObj = $derived(fcmDevices.find((d) => d.deviceId === selectedDevice) ?? null);
  const subtitle = $derived(
    shown
      ? selectedDeviceObj
        ? `${shown.regno} · ${selectedDeviceObj.label ?? "Unnamed phone"} (${selectedDeviceObj.deviceId.slice(0, 8)})`
        : `${shown.regno} · ${fcmDevices.length} FCM-enabled phone${fcmDevices.length === 1 ? "" : "s"}`
      : "",
  );
  const canSubmit = $derived(!busy && fcmDevices.length > 0 && title.trim().length > 0 && body.trim().length > 0);

  async function submit() {
    if (!shown || !canSubmit) return;
    busy = true;
    error = null;
    const trimmedTitle = title.trim();
    const trimmedBody = body.trim();
    const trimmedOpen = openRoute.trim();
    const trimmedTag = tag.trim();
    const res = await callAdmin<AccountSendPushResult>("accountSendPush", {
      regno: shown.regno,
      ...(selectedDevice !== ALL_DEVICES ? { deviceId: selectedDevice } : {}),
      title: trimmedTitle,
      body: trimmedBody,
      ...(trimmedOpen ? { open: trimmedOpen } : {}),
      ...(trimmedTag ? { tag: trimmedTag } : {}),
      ...(delivery === "data" ? { dataOnly: true } : {}),
    });
    busy = false;
    if (!res) return;
    if (res.ok) {
      const msg =
        res.total > 1
          ? res.outcome === "partial"
            ? `Push sent to ${res.sent} of ${res.total} phones (some failed).`
            : `Push sent to ${res.sent} phones.`
          : PUSH_OUTCOME.sent;
      toasts.ok(msg);
      onclose();
    } else {
      error = PUSH_OUTCOME[res.outcome] ?? `Push result: ${res.outcome}`;
    }
  }
</script>

<Overlay
  open={target !== null}
  variant="modal"
  width={500}
  icon="bell"
  title="Send push notification"
  {subtitle}
  {onclose}
  onsubmit={submit}
>
  {#if fcmDevices.length > 1}
    <Field>
      <FieldLabel class="label">Target phone</FieldLabel>
      <Picker bind:value={selectedDevice} items={targetOptions} />
    </Field>
  {/if}

  <Field>
    <FieldLabel class="label">
      <span>Title</span>
      <span class="opt num">{title.trim().length}/120</span>
    </FieldLabel>
    <Input data-autofocus maxlength={120} placeholder={DEFAULT_TITLE} bind:value={title} />
  </Field>

  <Field>
    <FieldLabel class="label">
      <span>Message</span>
      <span class="opt num">{body.trim().length}/1000</span>
    </FieldLabel>
    <Textarea rows={3} maxlength={1000} placeholder={DEFAULT_BODY} bind:value={body} />
  </Field>

  <Field>
    <FieldLabel class="label"><span>Open screen on tap</span><span class="opt">Optional</span></FieldLabel>
    <Picker bind:value={openRoute} items={OPEN_ROUTES} />
    <FieldDescription class="hint">Deep-links the student straight to a screen when they tap the notification.</FieldDescription>
  </Field>

  <details class="adv">
    <summary class="adv-sum">Advanced options</summary>
    <div class="adv-body">
      <Field>
        <FieldLabel class="label"><span>Notification tag</span><span class="opt">Optional</span></FieldLabel>
        <Input class="mono" maxlength={64} placeholder="e.g. maintenance" bind:value={tag} />
        <FieldDescription class="hint">Replaces an earlier notification with the same tag on the phone.</FieldDescription>
      </Field>

      <Field>
        <FieldLabel class="label">Delivery payload</FieldLabel>
        <SegmentedControl
          class="ui-seg full"
          bind:value={() => delivery, (v) => v && (delivery = v === "data" ? "data" : "notification")}
        >
          <SegmentedControlIndicator class="ui-seg-indicator" />
          <SegmentedControlItem class="ui-seg-item" value="notification">Notification + data</SegmentedControlItem>
          <SegmentedControlItem class="ui-seg-item" value="data">Data-only</SegmentedControlItem>
        </SegmentedControl>
        <FieldDescription class="hint">
          {delivery === "notification"
            ? "Shown by Android in the background (works on older builds too) and by the app in foreground."
            : "Omits FCM notification block; wakes PushService directly (requires updated app build)."}
        </FieldDescription>
      </Field>
    </div>
  </details>

  {#if error}
    <div class="banner danger" role="alert">
      <Icon name="alert-circle" size={14} />
      <span>{error}</span>
    </div>
  {/if}

  {#snippet footer()}
    <button type="button" onclick={onclose} disabled={busy}>Cancel</button>
    <button type="submit" class="primary" disabled={!canSubmit}>
      <Icon name={busy ? "refresh" : "send"} size={13} class={busy ? "spin" : ""} />
      {busy ? "Sending…" : "Send push"}
    </button>
  {/snippet}
</Overlay>

<style>
  .adv {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .adv-sum {
    padding: 8px 12px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-2);
    cursor: pointer;
    user-select: none;
  }
  .adv-sum:hover {
    color: var(--text);
  }
  .adv-body {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 4px 12px 12px;
    border-top: 1px solid var(--hairline);
  }
</style>
