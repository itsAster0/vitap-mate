// Pure formatting helpers for release announcements (Discord embed)
// and the Control Panel release status summary.

import { type DiscordMessageData, escapeDiscordMarkdown, isDiscordSnowflake } from "./discordVerify";

export const RELEASE_EMBED_COLOR = 0x10b981; // emerald green (matches 3.2.7 embed)
const MAX_FIELD_CHARS = 1024;
const MAX_DESC_CHARS = 4096;

export type ReleaseSection = {
  title: string;
  items: string[];
};

export type ReleaseSummaryView = {
  versionCode: number;
  versionName: string;
  track: string;
  status: "pending" | "announced" | "skipped";
  playState: string | null;
  rolloutFraction: number | null;
  lastCheckedAt: number | null;
  lastError: string | null;
  announcedAt: number | null;
};

export type ReleaseAnnouncementInput = {
  versionCode: number;
  versionName: string;
  summary: string;
  sections: ReleaseSection[];
  rolloutFraction?: number | null;
  githubReleaseUrl?: string | null;
  updatesRoleId?: string | null;
};

function clip(text: string, max: number): string {
  const chars = [...text];
  return chars.length <= max ? text : `${chars.slice(0, Math.max(0, max - 1)).join("")}…`;
}

function rolloutHeadline(fraction: number | null | undefined): string {
  if (fraction == null) return "Now rolling out on Google Play.";
  const pct = Math.round(fraction * 100);
  if (pct >= 100) return "Now rolling out to everyone (100%) on Google Play.";
  if (pct <= 0) return "Now rolling out on Google Play.";
  return `Now rolling out to ${pct}% of users on Google Play.`;
}

function formatBullets(items: string[], maxChars: number): string {
  const lines: string[] = [];
  let len = 0;
  for (let i = 0; i < items.length; i++) {
    const line = `- ${items[i].trim()}`;
    const sep = lines.length > 0 ? 1 : 0;
    const remaining = items.length - i;
    const overflowNote = `\n- …and ${remaining} more`;
    if (len + sep + line.length + (remaining > 1 ? overflowNote.length : 0) > maxChars) {
      if (lines.length === 0) {
        lines.push(clip(line, maxChars));
      } else {
        lines.push(`- …and ${remaining} more`);
      }
      break;
    }
    lines.push(line);
    len += sep + line.length;
  }
  return lines.join("\n");
}

/** Builds the Discord `#◆・app-updates` message payload (embed + optional opt-in role ping). */
export function buildDiscordReleasePayload(input: ReleaseAnnouncementInput): DiscordMessageData {
  const descriptionParts = [rolloutHeadline(input.rolloutFraction)];
  const summary = input.summary.trim();
  if (summary) descriptionParts.push(summary);
  if (input.githubReleaseUrl) {
    descriptionParts.push(`[GitHub Release](${input.githubReleaseUrl})`);
  }

  const fields = input.sections
    .filter((s) => s.items.length > 0)
    .slice(0, 10)
    .map((s) => ({
      name: clip(s.title, 256),
      value: formatBullets(s.items, MAX_FIELD_CHARS),
      inline: false,
    }));

  const embed: Record<string, unknown> = {
    title: `Vitap Mate ${input.versionName} (build ${input.versionCode})`,
    description: clip(descriptionParts.join("\n\n"), MAX_DESC_CHARS),
    color: RELEASE_EMBED_COLOR,
    fields,
    footer: { text: "Feedback in #app-chat · Bugs in #bug-reports" },
  };

  const roleId = input.updatesRoleId?.trim() ?? "";
  if (roleId && isDiscordSnowflake(roleId)) {
    return {
      content: `<@&${roleId}>`,
      embeds: [embed],
      allowed_mentions: { parse: [], roles: [roleId] },
    };
  }
  return {
    embeds: [embed],
    allowed_mentions: { parse: [] },
  };
}

/** One-to-two line status summary shown in the Discord Control Panel embed. */
export function formatReleaseControlStatus(release: ReleaseSummaryView | null): string {
  if (!release) return "No tracked release.";
  const badge = release.status === "pending" ? "⏳" : release.status === "announced" ? "✅" : "⏭️";
  const pct =
    release.rolloutFraction !== null ? ` (${Math.round(release.rolloutFraction * 100)}%)` : "";
  const lines = [
    `${badge} **${escapeDiscordMarkdown(release.versionName)}** (\`${release.versionCode}\`) · \`${release.track}\` · **${release.status}**`,
  ];
  const meta: string[] = [];
  if (release.playState) meta.push(`Play: \`${release.playState}\`${pct}`);
  if (release.lastCheckedAt) meta.push(`checked <t:${release.lastCheckedAt}:R>`);
  if (release.announcedAt) meta.push(`announced <t:${release.announcedAt}:R>`);
  if (meta.length > 0) lines.push(meta.join(" · "));
  if (release.lastError && release.status === "pending") {
    lines.push(`Last error: ${escapeDiscordMarkdown(clip(release.lastError, 160))}`);
  }
  return lines.join("\n");
}
