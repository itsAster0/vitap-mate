// Discord messages of the feedback channel (feedback.ts): the thread's card, the
// notice for a new student reply, the reply modal, and the `fb:*` custom ids.

import type { Doc } from "../_generated/dataModel";
import { DISCORD_COLOR, type DiscordMessageData, escapeDiscordMarkdown, isDiscordSnowflake } from "./discordVerify";

export type FeedbackThread = Doc<"feedbackThreads">;
export type FeedbackStatus = FeedbackThread["status"];
/** What the buttons and `/feedback status` can set; `replied` comes only from a reply. */
export type SettableStatus = Exclude<FeedbackStatus, "replied">;

/** Characters of a short id, without the ones that look alike (0/O, 1/I). 32 of them, so a random
 * byte's low five bits pick one evenly. */
export const SHORT_ID_ALPHABET = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
export const MAX_FEEDBACK_BODY = 2000;

export const FEEDBACK_STATUSES = ["open", "replied", "planned", "resolved"] as const satisfies readonly FeedbackStatus[];
const SETTABLE: readonly string[] = ["open", "planned", "resolved"] satisfies SettableStatus[];

export const isFeedbackStatus = (s: string | undefined): s is FeedbackStatus => (FEEDBACK_STATUSES as readonly string[]).includes(s ?? "");
export const isSettableStatus = (s: string | undefined): s is SettableStatus => SETTABLE.includes(s ?? "");

export const STATUS_LABEL: Record<FeedbackStatus, string> = { open: "Open", replied: "Replied", planned: "Planned", resolved: "Resolved" };
const CATEGORY_LABEL: Record<FeedbackThread["category"], string> = { bug: "Bug", feature: "Feature request", vtop: "VTOP issue", other: "Other" };
const STATUS_COLOR: Record<FeedbackStatus, number> = {
  open: DISCORD_COLOR.pending,
  replied: 0x99aab5,
  planned: 0xfee75c,
  resolved: DISCORD_COLOR.approved,
};

/** A thread as its card shows it. */
export type FeedbackCard = Pick<FeedbackThread, "shortId" | "category" | "title" | "status" | "diagnostics" | "hasLogs" | "discordChannelId" | "discordMessageId" | "messageCount" | "createdAt"> & {
  regno: string;
  /** The message the thread started with. */
  opening: string;
  /** The latest messages after it, oldest first. */
  recent: Array<{ sender: "student" | "dev"; body: string }>;
};

/** How many messages after the first a card shows. With the budgets below, the embed stays inside
 * Discord's 6000 characters. */
export const CARD_RECENT = 3;
const OPENING_CHARS = 2600;
const RECENT_CHARS = 600;
const DIAGNOSTICS_CHARS = 400;

/** `text` cut to `max` code points. */
export function clip(text: string, max: number): string {
  const chars = [...text];
  return chars.length <= max ? text : `${chars.slice(0, max - 1).join("")}…`;
}

/** Student text with its markdown escaped, at most `max` long and never cut inside an escape. */
export function escaped(text: string, max: number): string {
  let out = "";
  for (const ch of text) {
    const next = escapeDiscordMarkdown(ch);
    if (out.length + next.length >= max) return `${out}…`;
    out += next;
  }
  return out;
}

export function feedbackCard(thread: FeedbackCard): DiscordMessageData {
  const { shortId, status, diagnostics: d } = thread;
  const fields = [
    { name: "Student", value: `\`${thread.regno}\``, inline: true },
    { name: "Category", value: CATEGORY_LABEL[thread.category], inline: true },
    { name: "Status", value: STATUS_LABEL[status], inline: true },
    ...(d
      ? [{ name: "Diagnostics", value: escaped(`App ${d.appVersion} (${d.buildCode}) · ${d.platform} ${d.osVersion} · ${d.route}`, DIAGNOSTICS_CHARS), inline: false }]
      : []),
    ...thread.recent.map((m) => ({ name: m.sender === "dev" ? "You" : "Student", value: escaped(m.body, RECENT_CHARS), inline: false })),
  ];
  const button = (style: number, label: string, customId: string, disabled = false) => ({ type: 2, style, label, custom_id: customId, ...(disabled ? { disabled } : {}) });
  return {
    embeds: [
      {
        title: `${shortId} · ${escaped(thread.title, 240)}`,
        description: escaped(thread.opening, OPENING_CHARS),
        color: STATUS_COLOR[status],
        fields,
        footer: {
          text: `${thread.messageCount} message${thread.messageCount === 1 ? "" : "s"}${thread.hasLogs ? " · Logs attached" : ""}`,
        },
        timestamp: new Date(thread.createdAt * 1000).toISOString(),
      },
    ],
    components: [
      {
        type: 1,
        components: [
          button(1, "Reply", `fb:reply:${shortId}`),
          button(2, "Planned", `fb:status:${shortId}:planned`, status === "planned"),
          button(3, "Resolved", `fb:status:${shortId}:resolved`, status === "resolved"),
          ...(status === "resolved" ? [button(2, "Reopen", `fb:status:${shortId}:open`)] : []),
        ],
      },
    ],
    allowed_mentions: { parse: [] },
  };
}

/** A student's new reply at the bottom of the channel, where an edit of the card would go
 * unnoticed. Pings the admin, and answers the card when it is in the same channel. */
export function feedbackReplyNotice(thread: FeedbackCard, channelId: string): Record<string, unknown> {
  const adminId = (process.env.DISCORD_ADMIN_USER_ID ?? "").trim();
  const ping = isDiscordSnowflake(adminId);
  const body = thread.recent.filter((m) => m.sender === "student").at(-1)?.body ?? thread.opening;
  return {
    content: `${ping ? `<@${adminId}> ` : ""}New reply on **${thread.shortId}** from \`${thread.regno}\``,
    embeds: [{ title: escaped(thread.title, 240), description: escaped(body, 4000), color: STATUS_COLOR[thread.status] }],
    components: [{ type: 1, components: [{ type: 2, style: 1, label: "Reply", custom_id: `fb:reply:${thread.shortId}` }] }],
    ...(thread.discordMessageId && thread.discordChannelId === channelId
      ? { message_reference: { message_id: thread.discordMessageId, fail_if_not_exists: false } }
      : {}),
    allowed_mentions: { parse: [], ...(ping ? { users: [adminId] } : {}) },
  };
}

export function feedbackReplyModal(shortId: string, title: string): Response {
  return Response.json({
    type: 9,
    data: {
      custom_id: `fb:reply_modal:${shortId}`,
      title: clip(`${shortId}: ${title}`, 45),
      components: [
        {
          type: 1,
          components: [
            {
              type: 4,
              custom_id: "body",
              label: "Reply to the student",
              style: 2,
              placeholder: "They get a notification and see this in the app.",
              min_length: 1,
              max_length: MAX_FEEDBACK_BODY,
              required: true,
            },
          ],
        },
      ],
    },
  });
}

/** What an `fb:*` button or modal asks for; null when it is none of ours. */
export type FeedbackAction =
  | { kind: "open_reply"; shortId: string }
  | { kind: "submit_reply"; shortId: string }
  | { kind: "status"; shortId: string; status: SettableStatus };

export function parseFeedbackAction(customId: string): FeedbackAction | null {
  const [prefix, action, shortId, status, ...rest] = customId.split(":");
  if (prefix !== "fb" || !shortId || rest.length > 0) return null;
  if (action === "status") return isSettableStatus(status) ? { kind: "status", shortId, status } : null;
  if (status !== undefined) return null;
  if (action === "reply") return { kind: "open_reply", shortId };
  if (action === "reply_modal") return { kind: "submit_reply", shortId };
  return null;
}
