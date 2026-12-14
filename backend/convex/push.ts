// Firebase Cloud Messaging pushes: high-priority wake-up data messages and
// reusable user-visible notifications. The OAuth token is minted from the
// service account with Web Crypto (RS256) and cached while the isolate lives.
// Without FIREBASE_CREDENTIALS_JSON nothing is sent: an open app still sees its
// requests and mail through live queries.

import { v } from "convex/values";
import { internal } from "./_generated/api";
import { internalAction, internalMutation, internalQuery } from "./_generated/server";
import { badRequest } from "./lib/errors";
import { type GoogleServiceAccount, clearGoogleTokenCache, googleAccessToken, parseServiceAccount } from "./lib/googleAuth";
import { deviceFcmToken, deviceRow } from "./lib/identity";
import { logError, logWarn, now } from "./lib/util";

/** An OAuth scope name, not an address. */
const SCOPE = "https://www.googleapis.com/auth/firebase.messaging";
/** Google's FCM v1 API origin; tests override with `FCM_URL` (unset or empty uses this). */
const GOOGLE_FCM_URL = "https://fcm.googleapis.com";
/** Timeout for Google OAuth token exchange and FCM message sends. */
export const FCM_TIMEOUT_MS = 10_000;
/** Retry delays for a transient failure: total 20 s, well inside the 120 s session request TTL. */
export const RETRY_DELAYS_MS = [5_000, 15_000] as const;

/** Android notification channel for general / admin push notifications (`PushService.kt`). */
export const GENERAL_CHANNEL_ID = "general";
export const DEFAULT_PUSH_TITLE = "Vitap Mate";
export const DEFAULT_PUSH_BODY = "Test push notification from Vitap Mate.";
export const MAX_PUSH_TITLE_LEN = 120;
export const MAX_PUSH_BODY_LEN = 1000;
export const MAX_PUSH_TAG_LEN = 64;
export const MAX_PUSH_OPEN_LEN = 64;

export type ServiceAccount = GoogleServiceAccount;

export type FcmNotification = {
  title: string;
  body: string;
  channelId?: string;
  tag?: string;
};

export type FcmOptions = {
  notification?: FcmNotification;
  ttlSecs?: number;
};

export type NotificationPushInput = {
  title?: string;
  body?: string;
  /** Optional in-app screen route (`MainActivity.OPEN`, e.g. `inbox`, `feedback`, `updates`). */
  open?: string;
  /** Optional notification tag: replaces an earlier notification carrying the same tag. */
  tag?: string;
  /** When true, omits the FCM `notification` block so the app handles delivery via `onMessageReceived`. */
  dataOnly?: boolean;
  /** Optional FCM TTL in seconds (defaults to 86400s for notifications). */
  ttlSecs?: number;
};

/** How long FCM keeps a push for a phone that is offline. Wake-ups expire in two minutes;
 * feedback replies and general notifications are still news a day later. */
const ttlOf = (kind: unknown, ttlSecs?: number) => {
  if (typeof ttlSecs === "number" && Number.isFinite(ttlSecs) && ttlSecs > 0) {
    return `${Math.trunc(ttlSecs)}s`;
  }
  return kind === "feedback_reply" || kind === "notification" ? "86400s" : "120s";
};

/** The FCM message: data values are strings only, with an optional OS-displayed notification block. */
export function message(token: string, data: Record<string, unknown>, opts?: FcmOptions) {
  const strings = Object.fromEntries(
    Object.entries(data).map(([key, value]) => [key, typeof value === "string" ? value : JSON.stringify(value)]),
  );
  const notif = opts?.notification;
  const androidNotif = notif
    ? {
        ...(notif.channelId ? { channel_id: notif.channelId } : {}),
        ...(notif.tag ? { tag: notif.tag } : {}),
      }
    : null;
  return {
    message: {
      token,
      data: strings,
      ...(notif ? { notification: { title: notif.title, body: notif.body } } : {}),
      android: {
        priority: "HIGH",
        ttl: ttlOf(data.kind, opts?.ttlSecs),
        ...(androidNotif && Object.keys(androidNotif).length > 0 ? { notification: androidNotif } : {}),
      },
    },
  };
}

/** Validates and builds a reusable user-visible push payload (FCM `notification` + `data`). */
export function buildNotificationPush(input: NotificationPushInput = {}): {
  title: string;
  body: string;
  open: string | null;
  tag: string | null;
  dataOnly: boolean;
  data: Record<string, string>;
  opts: FcmOptions;
} {
  const title = (input.title ?? "").trim() || DEFAULT_PUSH_TITLE;
  const body = (input.body ?? "").trim() || DEFAULT_PUSH_BODY;
  const open = (input.open ?? "").trim() || null;
  const tag = (input.tag ?? "").trim() || null;
  const dataOnly = input.dataOnly === true;

  if (title.length > MAX_PUSH_TITLE_LEN) badRequest(`Title must be ${MAX_PUSH_TITLE_LEN} characters or fewer.`);
  if (body.length > MAX_PUSH_BODY_LEN) badRequest(`Message must be ${MAX_PUSH_BODY_LEN} characters or fewer.`);
  if (tag && tag.length > MAX_PUSH_TAG_LEN) badRequest(`Tag must be ${MAX_PUSH_TAG_LEN} characters or fewer.`);
  if (open && (open.length > MAX_PUSH_OPEN_LEN || /\s/.test(open))) {
    badRequest(`Open route must be ${MAX_PUSH_OPEN_LEN} characters or fewer without whitespace.`);
  }

  const data: Record<string, string> = {
    kind: "notification",
    at: String(now()),
    title,
    body,
    ...(open ? { open } : {}),
    ...(tag ? { tag } : {}),
  };
  const opts: FcmOptions = {
    ...(dataOnly
      ? {}
      : {
          notification: {
            title,
            body,
            channelId: GENERAL_CHANNEL_ID,
            ...(tag ? { tag } : {}),
          },
        }),
    ...(input.ttlSecs !== undefined ? { ttlSecs: input.ttlSecs } : {}),
  };
  return { title, body, open, tag, dataOnly, data, opts };
}

export type SendOutcome = "sent" | "token_invalid" | "failed" | "off";

export async function sendFcm(token: string, data: Record<string, unknown>, opts?: FcmOptions): Promise<SendOutcome> {
  const json = process.env.FIREBASE_CREDENTIALS_JSON;
  if (!json) return "off";
  const account = parseServiceAccount(json);
  if (!account || !account.project_id) {
    logError({}, "fcm: FIREBASE_CREDENTIALS_JSON is not valid service account JSON");
    return "off";
  }
  let access: string;
  try {
    access = await googleAccessToken(account, SCOPE, { timeoutMs: FCM_TIMEOUT_MS });
  } catch (e) {
    logError({}, "fcm: no access token", e);
    return "failed";
  }
  const base = (process.env.FCM_URL?.trim() || GOOGLE_FCM_URL).replace(/\/+$/, "");
  let response: Response;
  try {
    response = await fetch(`${base}/v1/projects/${account.project_id}/messages:send`, {
      method: "POST",
      headers: { authorization: `Bearer ${access}`, "content-type": "application/json" },
      body: JSON.stringify(message(token, data, opts)),
      signal: AbortSignal.timeout(FCM_TIMEOUT_MS),
    });
  } catch (e) {
    logWarn({}, `fcm: send error: ${e instanceof Error ? e.name : "unknown"}`);
    return "failed";
  }
  if (response.status === 200) return "sent";
  if (response.status === 401) {
    // Drop the cached OAuth token so the next try mints a fresh one instead of failing until expiry.
    clearGoogleTokenCache(account.client_email, SCOPE);
    logWarn({}, "fcm: send answered 401; cleared cached access token");
    return "failed";
  }
  if (response.status === 404) return "token_invalid";
  const bodyText = await response.text().catch(() => "");
  if (response.status === 400 && bodyText.includes("UNREGISTERED")) return "token_invalid";
  logWarn({}, `fcm: send answered ${response.status}${bodyText ? ` (${bodyText.slice(0, 200).replace(/\s+/g, " ")})` : ""}`);
  return "failed";
}

/** Reusable helper for sending a user-visible notification directly to a known FCM token. */
export async function sendNotification(
  token: string,
  input: NotificationPushInput = {},
): Promise<{ outcome: SendOutcome; title: string; body: string; open: string | null; tag: string | null; dataOnly: boolean }> {
  const built = buildNotificationPush(input);
  const outcome = await sendFcm(token, built.data, built.opts);
  return { outcome, title: built.title, body: built.body, open: built.open, tag: built.tag, dataOnly: built.dataOnly };
}

const fcmNotificationArg = v.object({
  title: v.string(),
  body: v.string(),
  channelId: v.optional(v.string()),
  tag: v.optional(v.string()),
});

export const send = internalAction({
  args: {
    deviceId: v.string(),
    data: v.any(),
    attempt: v.number(),
    notification: v.optional(fcmNotificationArg),
    ttlSecs: v.optional(v.number()),
  },
  handler: async (ctx, { deviceId, data, attempt, notification, ttlSecs }) => {
    const token = await ctx.runQuery(internal.push.tokenOf, { deviceId });
    if (!token) return;
    const opts: FcmOptions | undefined = notification || ttlSecs !== undefined ? { notification, ttlSecs } : undefined;
    const outcome = await sendFcm(token, data as Record<string, unknown>, opts);
    if (outcome === "token_invalid") {
      console.log("fcm: token is gone, cleared");
      await ctx.runMutation(internal.push.clearToken, { deviceId, token });
    } else if (outcome === "failed" && attempt < RETRY_DELAYS_MS.length) {
      await ctx.scheduler.runAfter(RETRY_DELAYS_MS[attempt], internal.push.send, {
        deviceId,
        data,
        attempt: attempt + 1,
        ...(notification ? { notification } : {}),
        ...(ttlSecs !== undefined ? { ttlSecs } : {}),
      });
    } else if (outcome === "failed") {
      logError({}, `fcm: send failed after ${attempt + 1} tries`);
    }
  },
});

export const tokenOf = internalQuery({
  args: { deviceId: v.string() },
  handler: async (ctx, { deviceId }) => deviceFcmToken(await deviceRow(ctx, deviceId)),
});

/** Google says the token is dead: stop sending to it until the app sends a new one (unless it
 * already has). */
export const clearToken = internalMutation({
  args: { deviceId: v.string(), token: v.string() },
  handler: async (ctx, { deviceId, token }) => {
    const device = await deviceRow(ctx, deviceId);
    if (device && deviceFcmToken(device) === token) await ctx.db.patch(device._id, { fcmToken: undefined });
  },
});
