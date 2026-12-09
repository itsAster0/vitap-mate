// Pure Discord interaction verification, validation, and response builders.
// Uses Web Crypto Ed25519 (matching `lib/vm1.ts`), zero external dependencies.

import { hashesEqual, hexToBytes } from "./crypto";
import { accountId } from "./util";

export const DISCORD_MAX_SKEW_SECS = 300;
export const AUTO_ACCEPT_DECIDED_BY = "auto";

export const DISCORD_COLOR = {
  pending: 0x5865f2,
  approved: 0x57f287,
  denied: 0xed4245,
} as const;

export type RequestCardStatus = "pending" | "approved" | "denied";

export type DiscordAllowedMentions = {
  parse: string[];
  users?: string[];
  roles?: string[];
};

export type DiscordMessageData = {
  content?: string;
  embeds?: Array<Record<string, unknown>>;
  components?: Array<Record<string, unknown>>;
  flags?: number;
  allowed_mentions?: DiscordAllowedMentions;
};

const utf8 = new TextEncoder();

/** Verifies Discord's Ed25519 interaction signature over `utf8(timestamp) || rawBody` within
 * `±DISCORD_MAX_SKEW_SECS` of `nowSecs`. */
export async function verifyDiscordSignature(params: {
  publicKeyHex: string;
  signatureHex: string;
  timestamp: string;
  body: Uint8Array;
  nowSecs: number;
}): Promise<boolean> {
  const pub = params.publicKeyHex.trim();
  const sig = params.signatureHex.trim();
  const ts = params.timestamp.trim();
  if (!/^[0-9a-fA-F]{64}$/.test(pub) || !/^[0-9a-fA-F]{128}$/.test(sig) || !/^\d{1,12}$/.test(ts)) {
    return false;
  }
  if (Math.abs(params.nowSecs - Number(ts)) > DISCORD_MAX_SKEW_SECS) return false;
  try {
    const key = await crypto.subtle.importKey("raw", new Uint8Array(hexToBytes(pub)), { name: "Ed25519" }, false, ["verify"]);
    const tsBytes = utf8.encode(ts);
    const message = new Uint8Array(tsBytes.length + params.body.length);
    message.set(tsBytes, 0);
    message.set(params.body, tsBytes.length);
    return await crypto.subtle.verify({ name: "Ed25519" }, key, new Uint8Array(hexToBytes(sig)), message);
  } catch {
    return false;
  }
}

/** Whether `s` is a valid Discord snowflake id (17–20 decimal digits). */
export function isDiscordSnowflake(s: string): boolean {
  return /^\d{17,20}$/.test(s);
}

/** Whether `raw` looks like a VIT-AP student registration number (6–20 uppercase alphanumerics
 * containing at least one letter and one digit; rejects casual chat words). */
export function isStudentRequestRegno(raw: string): boolean {
  const normalized = accountId(raw);
  return /^(?=.*[A-Z])(?=.*\d)[0-9A-Z]{6,20}$/.test(normalized);
}

/** Single-owner admin check against `DISCORD_ADMIN_USER_ID`; fails closed when unset or malformed. */
export function isDiscordAdmin(userId: string | null | undefined): boolean {
  const adminId = (process.env.DISCORD_ADMIN_USER_ID ?? "").trim();
  if (!isDiscordSnowflake(adminId) || !userId || !isDiscordSnowflake(userId)) return false;
  return hashesEqual(adminId, userId);
}

/** Guild guard: requires a valid guild snowflake; when `DISCORD_GUILD_ID` is set, requires an
 * exact match. */
export function isAllowedGuild(guildId: string | null | undefined): boolean {
  if (!guildId || !isDiscordSnowflake(guildId)) return false;
  const configured = (process.env.DISCORD_GUILD_ID ?? "").trim();
  if (!configured) return true;
  if (!isDiscordSnowflake(configured)) return false;
  return hashesEqual(configured, guildId);
}

// ---- Discord interaction response builders --------------------------------------------------

export const DISCORD_MAX_CONTENT_CHARS = 2000;

/** Escapes Discord markdown metacharacters (including `[text](url)` masked links) in untrusted
 * user-provided text shown inside embeds or admin summaries. */
export function escapeDiscordMarkdown(text: string): string {
  return text.replace(/[\\*_~`|\[\]()>#]/g, "\\$&");
}

/** Caps Discord message `content` to stay strictly within Discord's 2000-character limit without
 * splitting UTF-16 surrogate pairs. */
export function truncateDiscordMessage(content: string, maxChars = DISCORD_MAX_CONTENT_CHARS): string {
  if (content.length <= maxChars) return content;
  const suffix = "… (truncated)";
  const budget = Math.max(0, maxChars - suffix.length);
  const chars = [...content];
  return `${chars.slice(0, budget).join("")}${suffix}`;
}

export function pong(): Response {
  return Response.json({ type: 1 });
}

export function ephemeral(content: string): Response {
  return Response.json({
    type: 4,
    data: {
      content: truncateDiscordMessage(content),
      flags: 64,
      allowed_mentions: { parse: [] },
    },
  });
}

export function channelMessage(data: DiscordMessageData): Response {
  return Response.json({
    type: 4,
    data: {
      allowed_mentions: { parse: [] },
      ...data,
    },
  });
}

export function updateMessage(data: DiscordMessageData): Response {
  return Response.json({
    type: 7,
    data: {
      allowed_mentions: { parse: [] },
      ...data,
    },
  });
}

export function openRequestModal(): Response {
  return Response.json({
    type: 9,
    data: {
      custom_id: "inv:submit_modal",
      title: "Request Vitap Mate Invite",
      components: [
        {
          type: 1,
          components: [
            {
              type: 4,
              custom_id: "regno",
              label: "VIT-AP Registration Number",
              style: 1,
              placeholder: "e.g. 22BCE0001",
              min_length: 6,
              max_length: 20,
              required: true,
            },
          ],
        },
        {
          type: 1,
          components: [
            {
              type: 4,
              custom_id: "note",
              label: "Note (optional)",
              style: 2,
              placeholder: "Optional message for the reviewer",
              max_length: 200,
              required: false,
            },
          ],
        },
      ],
    },
  });
}

export function requestCard(params: {
  requestId: string;
  regno: string;
  discordUserId: string;
  discordUsername: string;
  note?: string | null;
  status: RequestCardStatus;
  decidedBy?: string | null;
}): DiscordMessageData {
  const title =
    params.status === "pending"
      ? "Invite Request"
      : params.status === "approved"
        ? "Invite Approved"
        : "Invite Denied";
  const statusLabel =
    params.status === "pending" ? "Pending" : params.status === "approved" ? "Approved" : "Denied";
  const fields: Array<{ name: string; value: string; inline?: boolean }> = [
    { name: "Registration Number", value: `\`${params.regno}\``, inline: true },
    { name: "Student", value: `<@${params.discordUserId}> (${escapeDiscordMarkdown(params.discordUsername)})`, inline: true },
    { name: "Status", value: statusLabel, inline: true },
  ];
  const trimmedNote = params.note?.trim();
  if (trimmedNote) {
    const safeNote = escapeDiscordMarkdown([...trimmedNote].slice(0, 200).join(""));
    fields.push({ name: "Note", value: safeNote.slice(0, 1024), inline: false });
  }
  if (params.decidedBy && params.status !== "pending") {
    const reviewer = params.decidedBy === AUTO_ACCEPT_DECIDED_BY ? "Auto-accept" : `<@${params.decidedBy}>`;
    fields.push({ name: "Reviewed By", value: reviewer, inline: true });
  }
  const components =
    params.status === "pending"
      ? [
          {
            type: 1,
            components: [
              { type: 2, style: 3, label: "Approve", custom_id: `inv:approve:${params.requestId}` },
              { type: 2, style: 4, label: "Deny", custom_id: `inv:deny:${params.requestId}` },
            ],
          },
        ]
      : [];
  return {
    embeds: [
      {
        title,
        color: DISCORD_COLOR[params.status],
        fields,
      },
    ],
    components,
    allowed_mentions: { parse: [] },
  };
}

export function panelMessage(): DiscordMessageData {
  return {
    embeds: [
      {
        title: "Vitap Mate Invite Requests",
        description:
          "Click **Request Invite** below (or run `/request`) and enter your VIT-AP registration number to request access.\n\nDepending on current access settings, an invite covers the Play Store app and/or hosted server features (Connected apps, mail forwarding, Data saver, push notifications and VITian backup).",
        color: DISCORD_COLOR.pending,
      },
    ],
    components: [
      {
        type: 1,
        components: [{ type: 2, style: 1, label: "Request Invite", custom_id: "inv:open_modal" }],
      },
    ],
    allowed_mentions: { parse: [] },
  };
}
