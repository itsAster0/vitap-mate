// Thin Discord REST API wrapper for posting review/panel messages and DMs.
// Uses a short 3 s timeout and always restricts `allowed_mentions` so no
// `@everyone` or role ping can ever be triggered.

import { isDiscordSnowflake } from "./discordVerify";
import { parseObject, str } from "./util";

const DEFAULT_DISCORD_API_URL = "https://discord.com/api/v10";
const DEFAULT_DISCORD_TIMEOUT_MS = 8_000;

export type DiscordApiResult =
  | { ok: true; messageId: string }
  | { ok: false; status?: number; timedOut?: boolean; retryAfterMs?: number; error: string };

function isTimeoutError(e: unknown): boolean {
  return e instanceof Error && (e.name === "TimeoutError" || e.name === "AbortError");
}

function apiBase(): string {
  const override = (process.env.DISCORD_API_URL ?? "").trim().replace(/\/+$/, "");
  return override || DEFAULT_DISCORD_API_URL;
}

function botToken(): string {
  return (process.env.DISCORD_BOT_TOKEN ?? "").trim();
}

function safePayload(payload: Record<string, unknown>): Record<string, unknown> {
  const existing = payload.allowed_mentions;
  const allowedMentions =
    existing && typeof existing === "object" && !Array.isArray(existing)
      ? { ...(existing as Record<string, unknown>), parse: [] }
      : { parse: [] };
  return { ...payload, allowed_mentions: allowedMentions };
}

export type DiscordFileAttachment = {
  filename: string;
  contentType: string;
  content: string;
};

/** Posts a message to a Discord channel (`POST /channels/{id}/messages`). Never throws. */
export async function postChannelMessage(
  channelId: string,
  payload: Record<string, unknown>,
  opts?: { timeoutMs?: number; files?: DiscordFileAttachment[] },
): Promise<DiscordApiResult> {
  const token = botToken();
  if (!token) return { ok: false, error: "DISCORD_BOT_TOKEN is not configured" };
  if (!isDiscordSnowflake(channelId)) return { ok: false, error: "Invalid Discord channel id" };
  const files = opts?.files?.filter((f) => f.content.length > 0) ?? [];
  try {
    let headers: Record<string, string>;
    let body: BodyInit;
    if (files.length > 0) {
      const form = new FormData();
      const attachments = files.map((file, id) => ({ id, filename: file.filename }));
      form.append("payload_json", JSON.stringify(safePayload({ ...payload, attachments })));
      files.forEach((file, index) => {
        form.append(`files[${index}]`, new Blob([file.content], { type: file.contentType }), file.filename);
      });
      headers = { authorization: `Bot ${token}` };
      body = form;
    } else {
      headers = { authorization: `Bot ${token}`, "content-type": "application/json" };
      body = JSON.stringify(safePayload(payload));
    }
    const res = await fetch(`${apiBase()}/channels/${channelId}/messages`, {
      method: "POST",
      headers,
      body,
      signal: AbortSignal.timeout(opts?.timeoutMs ?? DEFAULT_DISCORD_TIMEOUT_MS),
    });
    const text = await res.text();
    if (!res.ok) {
      return { ok: false, status: res.status, error: `Discord API returned ${res.status}` };
    }
    const parsed = parseObject(text);
    const messageId = str(parsed?.id) ?? "";
    return { ok: true, messageId };
  } catch (e) {
    const msg = e instanceof Error ? e.message : "Discord API request failed";
    return { ok: false, timedOut: isTimeoutError(e), error: msg };
  }
}

/** Posts an ephemeral follow-up message to an interaction webhook (`POST /webhooks/{appId}/{token}`). Never throws. */
export async function postInteractionFollowup(
  applicationId: string,
  interactionToken: string,
  content: string,
  opts?: { timeoutMs?: number },
): Promise<DiscordApiResult> {
  if (!isDiscordSnowflake(applicationId) || !interactionToken.trim()) {
    return { ok: false, error: "Invalid interaction webhook coordinates" };
  }
  try {
    const res = await fetch(
      `${apiBase()}/webhooks/${applicationId}/${encodeURIComponent(interactionToken)}`,
      {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(safePayload({ content, flags: 64 })),
        signal: AbortSignal.timeout(opts?.timeoutMs ?? DEFAULT_DISCORD_TIMEOUT_MS),
      },
    );
    const text = await res.text();
    if (!res.ok) return { ok: false, status: res.status, error: `Discord webhook returned ${res.status}` };
    const parsed = parseObject(text);
    return { ok: true, messageId: str(parsed?.id) ?? "" };
  } catch (e) {
    const msg = e instanceof Error ? e.message : "Discord webhook request failed";
    return { ok: false, timedOut: isTimeoutError(e), error: msg };
  }
}

/** Edits an existing channel message (`PATCH /channels/{id}/messages/{msgId}`). Never throws. */
export async function editChannelMessage(
  channelId: string,
  messageId: string,
  payload: Record<string, unknown>,
  opts?: { timeoutMs?: number },
): Promise<DiscordApiResult> {
  const token = botToken();
  if (!token) return { ok: false, error: "DISCORD_BOT_TOKEN is not configured" };
  if (!isDiscordSnowflake(channelId) || !isDiscordSnowflake(messageId)) {
    return { ok: false, error: "Invalid Discord channel or message id" };
  }
  try {
    const res = await fetch(`${apiBase()}/channels/${channelId}/messages/${messageId}`, {
      method: "PATCH",
      headers: {
        authorization: `Bot ${token}`,
        "content-type": "application/json",
      },
      body: JSON.stringify(safePayload(payload)),
      signal: AbortSignal.timeout(opts?.timeoutMs ?? DEFAULT_DISCORD_TIMEOUT_MS),
    });
    const text = await res.text();
    if (!res.ok) {
      return { ok: false, status: res.status, error: `Discord API returned ${res.status}` };
    }
    const parsed = parseObject(text);
    return { ok: true, messageId: str(parsed?.id) ?? messageId };
  } catch (e) {
    const msg = e instanceof Error ? e.message : "Discord API edit failed";
    return { ok: false, timedOut: isTimeoutError(e), error: msg };
  }
}

/** Opens a DM channel with `userId` and sends `payload`. Fails gracefully without throwing when
 * the user has DMs closed or the bot token is absent. */
export async function sendDm(
  userId: string,
  payload: Record<string, unknown>,
  opts?: { timeoutMs?: number },
): Promise<DiscordApiResult> {
  const token = botToken();
  if (!token) return { ok: false, error: "DISCORD_BOT_TOKEN is not configured" };
  if (!isDiscordSnowflake(userId)) return { ok: false, error: "Invalid Discord user id" };
  const timeoutMs = opts?.timeoutMs ?? DEFAULT_DISCORD_TIMEOUT_MS;
  try {
    const dmRes = await fetch(`${apiBase()}/users/@me/channels`, {
      method: "POST",
      headers: {
        authorization: `Bot ${token}`,
        "content-type": "application/json",
      },
      body: JSON.stringify({ recipient_id: userId }),
      signal: AbortSignal.timeout(timeoutMs),
    });
    if (!dmRes.ok) {
      return { ok: false, status: dmRes.status, error: `Could not open DM channel (${dmRes.status})` };
    }
    const parsed = parseObject(await dmRes.text());
    const dmChannelId = str(parsed?.id) ?? "";
    if (!isDiscordSnowflake(dmChannelId)) {
      return { ok: false, error: "Invalid DM channel id from Discord" };
    }
    return await postChannelMessage(dmChannelId, payload, { timeoutMs });
  } catch (e) {
    const msg = e instanceof Error ? e.message : "Discord DM request failed";
    return { ok: false, timedOut: isTimeoutError(e), error: msg };
  }
}

/** Assigns (`PUT`) or removes (`DELETE`) a guild role on a member. Never throws. */
async function updateGuildMemberRole(
  method: "PUT" | "DELETE",
  guildId: string,
  userId: string,
  roleId: string,
  opts?: { timeoutMs?: number },
): Promise<DiscordApiResult> {
  const token = botToken();
  if (!token) return { ok: false, error: "DISCORD_BOT_TOKEN is not configured" };
  if (!isDiscordSnowflake(guildId) || !isDiscordSnowflake(userId) || !isDiscordSnowflake(roleId)) {
    return { ok: false, error: "Invalid Discord guild, user, or role id" };
  }
  try {
    const res = await fetch(`${apiBase()}/guilds/${guildId}/members/${userId}/roles/${roleId}`, {
      method,
      headers: { authorization: `Bot ${token}` },
      signal: AbortSignal.timeout(opts?.timeoutMs ?? DEFAULT_DISCORD_TIMEOUT_MS),
    });
    if (!res.ok) {
      const retryHeader = res.status === 429 ? Number(res.headers.get("retry-after") ?? "") : Number.NaN;
      const retryAfterMs = Number.isFinite(retryHeader) && retryHeader > 0 ? Math.ceil(retryHeader * 1000) : undefined;
      return {
        ok: false,
        status: res.status,
        ...(retryAfterMs !== undefined ? { retryAfterMs } : {}),
        error: `Discord role ${method} returned ${res.status}`,
      };
    }
    return { ok: true, messageId: "" };
  } catch (e) {
    const msg = e instanceof Error ? e.message : "Discord role request failed";
    return { ok: false, timedOut: isTimeoutError(e), error: msg };
  }
}

export function addGuildMemberRole(
  guildId: string,
  userId: string,
  roleId: string,
  opts?: { timeoutMs?: number },
): Promise<DiscordApiResult> {
  return updateGuildMemberRole("PUT", guildId, userId, roleId, opts);
}

export function removeGuildMemberRole(
  guildId: string,
  userId: string,
  roleId: string,
  opts?: { timeoutMs?: number },
): Promise<DiscordApiResult> {
  return updateGuildMemberRole("DELETE", guildId, userId, roleId, opts);
}

/** Publishes a message in a Discord Announcement (News) channel to follower servers
 * (`POST /channels/{id}/messages/{msgId}/crosspost`). Never throws. */
export async function crosspostChannelMessage(
  channelId: string,
  messageId: string,
  opts?: { timeoutMs?: number },
): Promise<DiscordApiResult> {
  const token = botToken();
  if (!token) return { ok: false, error: "DISCORD_BOT_TOKEN is not configured" };
  if (!isDiscordSnowflake(channelId) || !isDiscordSnowflake(messageId)) {
    return { ok: false, error: "Invalid Discord channel or message id" };
  }
  try {
    const res = await fetch(`${apiBase()}/channels/${channelId}/messages/${messageId}/crosspost`, {
      method: "POST",
      headers: { authorization: `Bot ${token}` },
      signal: AbortSignal.timeout(opts?.timeoutMs ?? DEFAULT_DISCORD_TIMEOUT_MS),
    });
    if (!res.ok) {
      return { ok: false, status: res.status, error: `Discord crosspost returned ${res.status}` };
    }
    return { ok: true, messageId };
  } catch (e) {
    const msg = e instanceof Error ? e.message : "Discord crosspost failed";
    return { ok: false, timedOut: isTimeoutError(e), error: msg };
  }
}
