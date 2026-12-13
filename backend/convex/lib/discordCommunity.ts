// Discord messages and forms for Community projects (community.ts): the student's forms and
// replies, the post with the "Add your project" button, and the `prj:*` custom ids.

import { type Kind, MAX_DESCRIPTION, MAX_LINE, MAX_LINK } from "./community";
import { clip } from "./discordFeedback";
import { DISCORD_COLOR, type DiscordMessageData, ephemeral, escapeDiscordMarkdown, truncateDiscordMessage } from "./discordVerify";

export const PRJ = { open: "prj:open", pick: "prj:pick", form: "prj:form", more: "prj:more" } as const;

/** What a `prj:*` button, menu or form asks for; null when it is none of ours. */
export type ApplyId = { kind: "open" } | { kind: "pick" } | { kind: "form"; projectId: string | null } | { kind: "more"; applicationId: string };

export function parseApplyId(customId: string): ApplyId | null {
  if (customId === PRJ.open) return { kind: "open" };
  if (customId === PRJ.pick) return { kind: "pick" };
  if (customId === PRJ.form) return { kind: "form", projectId: null };
  const [prefix, what, id, ...rest] = customId.split(":");
  if (prefix !== "prj" || !id || rest.length > 0) return null;
  if (what === "form") return { kind: "form", projectId: id };
  if (what === "more") return { kind: "more", applicationId: id };
  return null;
}

/** What /project knows about one student. */
export type Mine = {
  open: boolean;
  projects: Array<{ id: string; name: string; description: string; url: string; kind: Kind }>;
  applications: Array<{
    id: string;
    name: string;
    change: boolean;
    status: "pending" | "approved" | "declined";
    reason: string | null;
    iconNote: string | null;
  }>;
};

export const CLOSED = "We're not taking new projects right now.";

export type Refusal = "closed" | "gone" | "not_yours" | "decided" | "too_many" | "busy_user" | "busy" | "unchanged";
export const REFUSAL: Record<Refusal, string> = {
  closed: CLOSED,
  gone: "That project is no longer on the page.",
  not_yours: "You can only change your own projects and applications.",
  decided: "This one has already been decided.",
  too_many: "You already have 2 projects waiting. Please wait until we've looked at them.",
  busy_user: "You've sent a lot of projects recently. Please try again later.",
  busy: "We're getting a lot of projects right now. Please try again later.",
  unchanged: "Nothing changed.",
};

const KIND_LABEL: Record<Kind, string> = { app: "App", website: "Website", tool: "Tool" };
const ICON_HELP = "PNG, JPG or WebP. Square, 128 to 1024 px, up to 512 KB.";
const ICON_KEEP_HELP = "Leave empty to keep the current one. PNG, JPG or WebP, square, 128 to 1024 px.";
const FILE_TYPES = [".png", ".jpg", ".jpeg", ".webp"];

const esc = escapeDiscordMarkdown;
/** One part of a form: a Label holding one input. */
const part = (label: string, component: Record<string, unknown>, description?: string) => ({ type: 18, label, ...(description ? { description } : {}), component });
const textInput = (customId: string, style: 1 | 2, max: number, required: boolean, value?: string, placeholder?: string) => ({
  type: 4,
  custom_id: customId,
  style,
  max_length: max,
  required,
  ...(value === undefined ? {} : { value }),
  ...(placeholder === undefined ? {} : { placeholder }),
});
const iconInput = (description: string) =>
  part("Icon (optional)", { type: 19, custom_id: "icon", required: false, min_values: 0, max_values: 1, file_types: FILE_TYPES }, description);

export type FormFields = { name: string; description: string; url: string; kind: Kind };

/** The form for a new project, or, with `projectId`, filled in to change that one. */
export function applyForm(values?: FormFields, projectId?: string): Response {
  const change = projectId !== undefined;
  return Response.json({
    type: 9,
    data: {
      custom_id: change ? `${PRJ.form}:${projectId}` : PRJ.form,
      title: change ? clip(`Change ${values?.name ?? "your project"}`, 45) : "Add your project",
      components: [
        part("Name", textInput("name", 1, MAX_LINE, true, values?.name)),
        part("What does it do?", textInput("description", 2, MAX_DESCRIPTION, true, values?.description)),
        part("Link", textInput("url", 1, MAX_LINK, true, values?.url, "https://…")),
        part("Type", {
          type: 3,
          custom_id: "kind",
          required: true,
          min_values: 1,
          max_values: 1,
          options: (Object.keys(KIND_LABEL) as Kind[]).map((k) => ({ label: KIND_LABEL[k], value: k, ...(values?.kind === k ? { default: true } : {}) })),
        }),
        iconInput(change ? ICON_KEEP_HELP : ICON_HELP),
      ],
    },
  });
}

/** The second form: who made it, a source code link and an icon. Every part is optional. */
export function moreForm(applicationId: string): Response {
  return Response.json({
    type: 9,
    data: {
      custom_id: `${PRJ.more}:${applicationId}`,
      title: "Add more",
      components: [
        part("Name to show", textInput("maker", 1, MAX_LINE, false), "Who made it, as it should show in the app."),
        part("Source code link", textInput("sourceUrl", 1, MAX_LINK, false, undefined, "https://…")),
        iconInput(ICON_HELP),
      ],
    },
  });
}

const iconLine = (note: string | null) => (note === null ? "" : `\nThe icon wasn't used: ${note} You can send another with Add more.`);

/** The answer to a sent form, with the "Add more" button. */
export function received(r: { applicationId: string; name: string; maker: string; iconNote: string | null }): Response {
  return Response.json({
    type: 4,
    data: {
      content: truncateDiscordMessage(
        `Got it! We'll look at ${esc(r.name)} and message you.\nIt will show as made by **${esc(r.maker)}**. Press Add more to change that or to add a source code link.${iconLine(r.iconNote)}`,
      ),
      flags: 64,
      components: [{ type: 1, components: [{ type: 2, style: 2, label: "Add more", custom_id: `${PRJ.more}:${r.applicationId}` }] }],
      allowed_mentions: { parse: [] },
    },
  });
}

export const added = (iconNote: string | null): Response => ephemeral(`Saved. We'll look at it with the rest.${iconLine(iconNote)}`);

/** A refused form: why, and what was typed, to copy. A form can't answer a form, so this is the
 * only way to give the text back. */
export function typedBack(reason: string, typed: Array<[string, string]>): Response {
  // A zero-width space after each backtick keeps the text inside the block.
  const lines = typed.filter(([, value]) => value.trim() !== "").map(([label, value]) => `${label}: ${value.replace(/`/g, "`​")}`);
  return ephemeral(lines.length === 0 ? reason : `${reason}\nHere is what you sent, to copy:\n\`\`\`\n${lines.join("\n")}\n\`\`\``);
}

export function kindLabel(kind: string): string {
  return Object.hasOwn(KIND_LABEL, kind) ? KIND_LABEL[kind as Kind] : kind;
}

/** The student's projects and applications, and a menu to add or change one. */
export function statusMessage(mine: Mine): Response {
  const lines: string[] = [];
  if (mine.projects.length > 0) lines.push(`On the page: ${mine.projects.map((p) => `**${esc(p.name)}**`).join(", ")}`);
  for (const a of mine.applications) {
    const what = a.change ? `Changes to **${esc(a.name)}**` : `**${esc(a.name)}**`;
    const state = a.status === "pending" ? "Waiting" : a.status === "approved" ? "Accepted" : `Not accepted${a.reason ? `: ${esc(a.reason)}` : ""}`;
    lines.push(`${what}: ${state}${a.status === "pending" && a.iconNote ? ` (icon not used: ${a.iconNote})` : ""}`);
  }
  if (!mine.open) lines.push(CLOSED);
  // A menu holds 25 options.
  const options = [
    ...(mine.open ? [{ label: "Add another project", value: "new" }] : []),
    ...mine.projects.slice(0, 24).map((p) => ({ label: clip(`Change ${p.name}`, 100), value: p.id })),
  ];
  return Response.json({
    type: 4,
    data: {
      content: truncateDiscordMessage(lines.join("\n")),
      flags: 64,
      components: options.length === 0 ? [] : [{ type: 1, components: [{ type: 3, custom_id: PRJ.pick, placeholder: "What would you like to do?", options }] }],
      allowed_mentions: { parse: [] },
    },
  });
}

/** The public post that opens the form. */
export function addPost(): DiscordMessageData {
  return {
    embeds: [
      {
        title: "Add your project",
        description: "Made an app, website or tool for VIT-AP students? Send it in and it could show up in Vitap Mate.",
        color: DISCORD_COLOR.pending,
      },
    ],
    components: [{ type: 1, components: [{ type: 2, style: 1, label: "Add your project", custom_id: PRJ.open }] }],
    allowed_mentions: { parse: [] },
  };
}
