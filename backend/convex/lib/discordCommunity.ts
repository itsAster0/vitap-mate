// Discord messages and forms for Community projects (community.ts): the student's forms and
// replies, the post with the "Add your project" button, the owner's review cards, and the `prj:*`
// and `cp:*` custom ids.

import {
  type Kind,
  MAX_APPLY_LINE,
  MAX_DESCRIPTION,
  MAX_LINE,
  MAX_LINK,
  MAX_PROJECTS,
  MAX_REASON,
  MAX_SECTIONS,
  MAX_WAITING,
  type Page,
  type Project,
  type Section,
  findProject,
  indiaDate,
  publicPage,
  unpublished,
} from "./community";
import { clip, escaped } from "./discordFeedback";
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
  /** Applications still waiting; at `MAX_WAITING` no new project is offered. */
  waiting: number;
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
  too_many: `You already have ${MAX_WAITING} projects waiting. Please wait until we've looked at them.`,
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

/** Whether /project may offer a new project. */
export const canAddNew = (mine: Mine): boolean => mine.open && mine.waiting < MAX_WAITING;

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
  else if (!canAddNew(mine)) lines.push(REFUSAL.too_many);
  // A menu holds 25 options.
  const options = [
    ...(canAddNew(mine) ? [{ label: "Add another project", value: "new" }] : []),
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

// ---- Owner ids (`cp:*`) ----------------------------------------------------------------------

/** What a control on a project's screen does; `open` brings the screen up from a review card. */
export const PROJECT_ACTIONS = ["size", "section", "color", "up", "down", "text", "links", "icon", "until", "hide", "show", "remove", "open"] as const;
export type ProjectAction = (typeof PROJECT_ACTIONS)[number];

/** The buttons of the sections screen that act on one section. */
export const SECTION_ACTIONS = ["rename", "up", "down", "remove"] as const;
/** The page settings that change by one press or form. */
export const SETTING_ACTIONS = ["words", "notop", "more:on", "more:off", "apply:open", "apply:close"] as const;

/** A review card's button or form. Its Publish is `cardPublish`, which names the card so it can
 * be redrawn. */
export type ReviewId = { kind: "ok" | "no" | "edit"; id: string };
/** Every owner button, menu and form. Ids name projects, never places, so an old screen acts on
 * the page as it is now. */
export type CpId =
  | { kind: "pick" | "refresh" | "waiting" | "sections" | "settings" | "preview" }
  | { kind: "section"; id: null; action: "pick" | "add" }
  | { kind: "section"; id: string; action: (typeof SECTION_ACTIONS)[number] }
  | { kind: "setting"; action: (typeof SETTING_ACTIONS)[number] }
  | { kind: "page"; page: number }
  | { kind: "publish"; revision: number }
  | { kind: "cardPublish"; id: string; revision: number }
  | { kind: "project"; id: string; action: ProjectAction }
  | ReviewId;

export const isReviewId = (id: CpId): id is ReviewId => id.kind === "ok" || id.kind === "no" || id.kind === "edit";

export function cpId(id: CpId): string {
  switch (id.kind) {
    case "pick":
    case "refresh":
    case "waiting":
    case "sections":
    case "settings":
    case "preview":
      return `cp:${id.kind}`;
    case "section":
      return id.id === null ? `cp:s:${id.action}` : `cp:s:${id.id}:${id.action}`;
    case "setting":
      return `cp:g:${id.action}`;
    case "page":
      return `cp:page:${id.page}`;
    case "publish":
      return `cp:publish:${id.revision}`;
    case "cardPublish":
      return `cp:pub:${id.id}:${id.revision}`;
    case "project":
      return `cp:p:${id.id}:${id.action}`;
    default:
      return `cp:${id.kind}:${id.id}`;
  }
}

const ID_PART = /^[\w-]{1,40}$/;
const PAGE_NUMBER = /^[1-9]\d{0,5}$/;
const REVISION = /^(0|[1-9]\d{0,14})$/;
const isAction = (s: string): s is ProjectAction => (PROJECT_ACTIONS as readonly string[]).includes(s);

/** Reads an id `cpId` wrote; null for anything else. */
export function parseCpId(customId: string): CpId | null {
  const [prefix, kind, a, b, ...rest] = customId.split(":");
  if (prefix !== "cp" || rest.length > 0) return null;
  if (kind === "pick" || kind === "refresh" || kind === "waiting" || kind === "sections" || kind === "settings" || kind === "preview") return a === undefined ? { kind } : null;
  if (kind === "s") {
    if (b === undefined) return a === "pick" || a === "add" ? { kind: "section", id: null, action: a } : null;
    return ID_PART.test(a ?? "") && (SECTION_ACTIONS as readonly string[]).includes(b) ? { kind: "section", id: a as string, action: b as (typeof SECTION_ACTIONS)[number] } : null;
  }
  if (kind === "g") {
    const action = b === undefined ? a : `${a}:${b}`;
    return (SETTING_ACTIONS as readonly string[]).includes(action ?? "") ? { kind: "setting", action: action as (typeof SETTING_ACTIONS)[number] } : null;
  }
  if (kind === "p") return b !== undefined && ID_PART.test(a ?? "") && isAction(b) ? { kind: "project", id: a, action: b } : null;
  if (kind === "pub") return ID_PART.test(a ?? "") && REVISION.test(b ?? "") ? { kind: "cardPublish", id: a as string, revision: Number(b) } : null;
  if (a === undefined || b !== undefined) return null;
  if (kind === "page") return PAGE_NUMBER.test(a) ? { kind, page: Number(a) } : null;
  if (kind === "publish") return REVISION.test(a) ? { kind, revision: Number(a) } : null;
  if (kind === "ok" || kind === "no" || kind === "edit") return ID_PART.test(a) ? { kind, id: a } : null;
  return null;
}

// ---- Reviewing (owner only) -------------------------------------------------------------------

export const REVIEW_TEXT = {
  full: `The page is full: it holds at most ${MAX_PROJECTS} projects. Remove one, then approve this again.`,
  notFound: "That application is no longer here.",
  oldPanel: "Run /community panel for a new one.",
} as const;

export type ApplicationFields = { name?: string; maker?: string; description?: string; kind?: Kind; url?: string; sourceUrl?: string };
type Shown = Pick<Project, "name" | "maker" | "description" | "kind" | "url" | "sourceUrl">;

/** One application as its card shows it. */
export type ReviewView = {
  id: string;
  status: "pending" | "approved" | "declined";
  discordUserId: string;
  discordUsername: string;
  /** Everything for a new project; only the parts that differ for a change. */
  fields: ApplicationFields;
  /** A new project, a change with the project as the draft has it now, or a change to a project
   * removed meanwhile. */
  target: { kind: "new" } | { kind: "change"; was: Shown } | { kind: "gone" };
  iconUrl: string | null;
  iconNote: string | null;
  reason: string | null;
  notified: boolean | null;
  /** Once approved: the project in the draft, and the draft's revision for Publish. */
  approved: { projectId: string; revision: number; publishable: boolean } | null;
};

const FIELD_ORDER = ["name", "maker", "description", "kind", "url", "sourceUrl"] as const;
const FIELD_LABEL: Record<(typeof FIELD_ORDER)[number], string> = {
  name: "Name",
  maker: "Maker",
  description: "Description",
  kind: "Type",
  url: "Link",
  sourceUrl: "Source code",
};
const button = (style: number, label: string, customId: string, disabled?: boolean) => ({
  type: 2,
  style,
  label,
  custom_id: customId,
  ...(disabled === undefined ? {} : { disabled }),
});
const STATUS_COLOR = { pending: DISCORD_COLOR.pending, approved: DISCORD_COLOR.approved, declined: DISCORD_COLOR.denied } as const;

export function reviewName(view: ReviewView): string {
  return view.fields.name ?? (view.target.kind === "change" ? view.target.was.name : "a removed project");
}

const hostOf = (url: string): string => {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
};
/** One shown value, escaped. A field holds 1,024 characters, so a change's new value (up to 300
 * characters, 600 escaped) and its old one cut to 300 fit together. */
function shown(key: (typeof FIELD_ORDER)[number], value: string | null | undefined, max: number): string {
  if (value === null || value === undefined) return "None";
  return escaped(key === "kind" ? kindLabel(value) : value, max);
}

/** The review card: everything for a new project, only what changes for a change, and Approve,
 * Decline and Edit while it waits. */
export function reviewCard(view: ReviewView): DiscordMessageData {
  const { fields, target } = view;
  const name = escaped(reviewName(view), 200);
  const rows: Array<{ name: string; value: string; inline?: boolean }> = [];
  if (target.kind === "change") {
    for (const key of FIELD_ORDER) {
      if (fields[key] === undefined) continue;
      rows.push({ name: FIELD_LABEL[key], value: `${shown(key, fields[key], 600)}\nWas: ${shown(key, target.was[key] === null ? null : clip(target.was[key], 300), 400)}` });
      if (key === "url") rows.push({ name: "Host", value: escaped(hostOf(fields.url ?? ""), 300), inline: true });
    }
  } else {
    rows.push(
      { name: "Type", value: shown("kind", fields.kind, 40), inline: true },
      { name: "Maker", value: shown("maker", fields.maker, 100), inline: true },
      { name: "Description", value: shown("description", fields.description, 700) },
      { name: "Link", value: shown("url", fields.url, 700) },
      { name: "Host", value: fields.url === undefined ? "None" : escaped(hostOf(fields.url), 300), inline: true },
      { name: "Source code", value: shown("sourceUrl", fields.sourceUrl, 700), inline: true },
    );
  }
  rows.push({ name: "Discord user", value: `<@${view.discordUserId}> (${escaped(view.discordUsername, 100)})`, inline: true });
  if (view.iconNote !== null) rows.push({ name: "Icon not used", value: escaped(view.iconNote, 300) });
  const state =
    view.status === "pending"
      ? target.kind === "gone"
        ? "Waiting. The project is no longer on the page, so this can only be declined."
        : "Waiting"
      : view.status === "approved"
        ? "Accepted"
        : `Not accepted${view.reason === null ? "" : `: ${escaped(view.reason, 700)}`}`;
  rows.push({ name: "Status", value: `${state}${view.notified === false ? "\nCouldn't message them" : ""}` });

  const live = target.kind !== "gone";
  const { approved } = view;
  const buttons =
    view.status === "pending"
      ? [
          ...(live ? [button(3, "Approve", cpId({ kind: "ok", id: view.id }))] : []),
          button(4, "Decline", cpId({ kind: "no", id: view.id })),
          ...(live ? [button(2, "Edit", cpId({ kind: "edit", id: view.id }))] : []),
        ]
      : view.status === "approved" && approved !== null
        ? [
            button(2, "Open project", cpId({ kind: "project", id: approved.projectId, action: "open" })),
            button(3, "Publish", cpId({ kind: "cardPublish", id: view.id, revision: approved.revision }), !approved.publishable),
          ]
        : [];
  return {
    embeds: [
      {
        title: target.kind === "new" ? `New project: ${name}` : `Changes to ${name}`,
        color: STATUS_COLOR[view.status],
        ...(view.iconUrl === null ? {} : { thumbnail: { url: view.iconUrl } }),
        fields: rows,
      },
    ],
    components: buttons.length === 0 ? [] : [{ type: 1, components: buttons }],
    allowed_mentions: { parse: [] },
  };
}

/** Asks for an optional reason, which goes to the student. */
export function declineForm(id: string): Response {
  return Response.json({
    type: 9,
    data: {
      custom_id: cpId({ kind: "no", id }),
      title: "Decline",
      components: [part("Reason (optional)", textInput("reason", 2, MAX_REASON, false), "Sent to the student.")],
    },
  });
}

/** The owner's edit before deciding. Type is changed later in the project's own screen, as a form
 * holds 5 parts. */
export function editApplicationForm(view: ReviewView): Response {
  const values: Partial<Shown> = { ...(view.target.kind === "change" ? view.target.was : {}), ...view.fields };
  return Response.json({
    type: 9,
    data: {
      custom_id: cpId({ kind: "edit", id: view.id }),
      title: clip(`Edit ${reviewName(view)}`, 45),
      components: [
        part("Name", textInput("name", 1, MAX_LINE, true, values.name)),
        part("Maker", textInput("maker", 1, MAX_LINE, true, values.maker)),
        part("Description", textInput("description", 2, MAX_DESCRIPTION, true, values.description)),
        part("Link", textInput("url", 1, MAX_LINK, true, values.url)),
        part("Source code", textInput("sourceUrl", 1, MAX_LINK, false, values.sourceUrl ?? undefined, "https://…")),
      ],
    },
  });
}

/** The direct message telling the student how it went; null while it waits. */
export function decisionMessage(view: ReviewView): string | null {
  const name = esc(reviewName(view));
  const change = view.target.kind !== "new";
  if (view.status === "approved") {
    return change ? `Your changes to ${name} were accepted and will show in the app soon.` : `Good news! ${name} was accepted and will show in the app soon.`;
  }
  if (view.status !== "declined") return null;
  const reason = view.reason === null ? "" : ` Reason: ${esc(view.reason)}${/[.!?]$/.test(view.reason) ? "" : "."}`;
  return `${change ? `Your changes to ${name} weren't` : `${name} wasn't`} accepted this time.${reason} You can change it and send it again with /project.`;
}

// ---- The owner's panel (posted) and a project's screen (private) -----------------------------

/** What the panel and a project's screen are drawn from. */
export type PanelView = {
  draft: Page;
  draftRevision: number;
  live: Page;
  /** Waiting applications. */
  waiting: number;
  nowSecs: number;
  /** Where icons are served, e.g. `https://vmate.example`; null when unknown. */
  iconBase: string | null;
  /** Upvote counts by project id. */
  counts?: Readonly<Record<string, number>>;
};

export const PANEL_TEXT = {
  changed: "The page changed. Check it and press Publish again.",
  published: "Published. The app shows the new page now.",
  nothing: "Nothing to publish: the app already shows this page.",
  gone: "That project is no longer on the page.",
  iconSoon: "Got it. The new icon shows on this screen shortly. If it can't be used, the reason is posted in the panel's channel.",
  noIcon: "Choose a picture to upload.",
  noSection: "That section is no longer on the page.",
} as const;

/** Projects per panel page: a menu holds 25 options. */
const PER_PAGE = 25;
const SIZE_LABEL = { big: "Big", wide: "Wide", card: "Card" } as const;

const sizeOf = (page: Page, p: Project): "big" | "wide" | "card" => (page.topId === p.id ? "big" : p.size);
const sectionName = (title: string | null, i: number) => (title === null ? `Section ${i + 1} (no title)` : title);

/** Whole lines while they fit in `max`, then how many were left out. */
function fitLines(lines: string[], max: number): string {
  const out: string[] = [];
  let used = 0;
  for (const [i, line] of lines.entries()) {
    const left = lines.length - i;
    // Room for the line, its break, and a closing "…and N more".
    if (used + line.length + 1 > max - (left > 1 ? 20 : 0)) {
      out.push(`…and ${left} more`);
      break;
    }
    out.push(line);
    used += line.length + 1;
  }
  return out.join("\n");
}

function whenLine(p: Project, nowSecs: number): string {
  if (p.until === null) return "";
  return p.until <= nowSecs ? " · ended" : ` · until ${indiaDate(p.until).label}`;
}

/** The posted panel: counts, the draft page in order, what is not published yet, a menu of the
 * same 25 projects, Previous and Next above 25, Waiting, Publish and Refresh. */
export function panelMessage(view: PanelView, page: number): DiscordMessageData {
  const { draft, nowSecs } = view;
  const all = draft.sections.flatMap((s) => s.projects);
  const pages = Math.max(1, Math.ceil(all.length / PER_PAGE));
  const current = Math.min(Math.max(1, Math.floor(page)), pages);
  const from = (current - 1) * PER_PAGE;
  const to = from + PER_PAGE;
  const shown = publicPage(view.live, 0, nowSecs);
  const liveCount = (shown.top ? 1 : 0) + shown.sections.reduce((n, s) => n + s.projects.length, 0);

  const lines: string[] = [];
  let before = 0;
  for (const [i, s] of draft.sections.entries()) {
    const first = before;
    before += s.projects.length;
    // An empty section shows on the page of the project before it.
    const here = s.projects.length === 0 ? Math.min(Math.floor(Math.max(first - 1, 0) / PER_PAGE) + 1, pages) === current : first < to && before > from;
    if (!here) continue;
    lines.push(`**${escaped(sectionName(s.title, i), 100)}**`);
    for (const [k, p] of s.projects.entries()) {
      const n = first + k;
      const votes = view.counts?.[p.id] ?? 0;
      const votePart = votes > 0 ? ` · ▲ ${votes}` : "";
      if (n >= from && n < to) lines.push(`${n + 1}. ${escaped(p.name, 100)} · ${SIZE_LABEL[sizeOf(draft, p)]}${votePart}${p.hidden ? " · hidden" : ""}${whenLine(p, nowSecs)}`);
    }
  }
  if (all.length === 0) lines.push("No projects yet. Approved applications show up here.");
  const header = `${liveCount} live, ${all.filter((p) => p.hidden).length} hidden, ${view.waiting} waiting`;
  const changes = unpublished(draft, view.live);

  const options = all.slice(from, to).map((p) => {
    const found = findProject(draft, p.id);
    const section = found ? sectionName(draft.sections[found.section].title, found.section) : "";
    return { label: clip(p.name, 100), value: p.id, description: clip(`${SIZE_LABEL[sizeOf(draft, p)]}${p.hidden ? ", hidden" : ""} · ${section}`, 100) };
  });
  const rows = [
    ...(options.length === 0 ? [] : [{ type: 1, components: [{ type: 3, custom_id: cpId({ kind: "pick" }), placeholder: "Choose a project to change", options }] }]),
    ...(pages === 1
      ? []
      : [
          {
            type: 1,
            components: [
              button(2, "Previous", cpId({ kind: "page", page: Math.max(1, current - 1) }), current === 1),
              button(2, "Next", cpId({ kind: "page", page: Math.min(pages, current + 1) }), current === pages),
            ],
          },
        ]),
    {
      type: 1,
      components: [
        button(2, "Sections", cpId({ kind: "sections" })),
        button(2, "Page settings", cpId({ kind: "settings" })),
        button(2, `Waiting (${view.waiting})`, cpId({ kind: "waiting" })),
        button(2, "Preview", cpId({ kind: "preview" })),
        button(3, "Publish", cpId({ kind: "publish", revision: view.draftRevision }), changes.length === 0),
      ],
    },
    { type: 1, components: [button(2, "Refresh", cpId({ kind: "refresh" }))] },
  ];
  return {
    embeds: [
      {
        title: "Community projects",
        description: fitLines([header, "", ...lines], 4096),
        color: DISCORD_COLOR.pending,
        fields: [{ name: "Not published yet", value: changes.length === 0 ? "Nothing" : fitLines(changes.map(esc), 1024) }],
        ...(pages === 1 ? {} : { footer: { text: `Page ${current} of ${pages}` } }),
      },
    ],
    components: rows,
    allowed_mentions: { parse: [] },
  };
}

/** A project's own screen; null once it is gone. Every menu sends the wanted value, so a repeated
 * pick changes nothing. */
export function projectMessage(view: PanelView, id: string): DiscordMessageData | null {
  const { draft, nowSecs } = view;
  const found = findProject(draft, id);
  if (!found) return null;
  const { section, index, project: p } = found;
  const s = draft.sections[section];
  const size = sizeOf(draft, p);
  const pid = (action: ProjectAction) => cpId({ kind: "project", id, action });
  const first = section === 0 && index === 0;
  const last = section === draft.sections.length - 1 && index === s.projects.length - 1;
  const shows = p.hidden
    ? "Hidden"
    : p.until === null
      ? "Always"
      : `${p.until <= nowSecs ? "Ended" : "Until"} ${indiaDate(p.until).label} ${indiaDate(p.until).year}`;
  const menu = (action: ProjectAction, placeholder: string, options: Array<{ label: string; value: string; default: boolean }>) => ({
    type: 1,
    components: [{ type: 3, custom_id: pid(action), placeholder, options }],
  });
  return {
    embeds: [
      {
        title: escaped(p.name, 100),
        description: escaped(p.description, 700),
        color: DISCORD_COLOR.pending,
        ...(p.icon !== null && view.iconBase !== null ? { thumbnail: { url: `${view.iconBase}/community/icons/${p.icon}` } } : {}),
        fields: [
          { name: "Place", value: `${index + 1} of ${s.projects.length} in ${escaped(sectionName(s.title, section), 100)}${size === "big" ? ", shown at the top" : ""}` },
          { name: "Type", value: kindLabel(p.kind), inline: true },
          { name: "Maker", value: escaped(p.maker, 100), inline: true },
          { name: "Shows", value: shows, inline: true },
          { name: "Upvotes", value: String(view.counts?.[p.id] ?? 0), inline: true },
          { name: "Link", value: escaped(p.url, 700) },
          { name: "Source code", value: p.sourceUrl === null ? "None" : escaped(p.sourceUrl, 700) },
          ...(findProject(view.live, id) ? [] : [{ name: "Not published yet", value: "Students see it after Publish." }]),
        ],
      },
    ],
    components: [
      menu("size", "Size", [
        { label: "Big (top of the page)", value: "big", default: size === "big" },
        { label: "Wide card", value: "wide", default: size === "wide" },
        { label: "Card", value: "card", default: size === "card" },
      ]),
      menu(
        "section",
        "Section",
        draft.sections.map((x, i) => ({ label: clip(sectionName(x.title, i), 100), value: x.id, default: i === section })),
      ),
      menu("color", "Colour", [
        { label: "Theme colours", value: "theme", default: p.color === "theme" },
        { label: "Icon colours", value: "icon", default: p.color === "icon" },
      ]),
      {
        type: 1,
        components: [
          button(2, "Move up", pid("up"), size === "big" || first),
          button(2, "Move down", pid("down"), size === "big" || last),
          button(2, "Edit text", pid("text")),
          button(2, "Edit links", pid("links")),
          button(2, "Change icon", pid("icon")),
        ],
      },
      {
        type: 1,
        components: [
          button(2, "Show until…", pid("until")),
          p.hidden ? button(3, "Show", pid("show")) : button(2, "Hide", pid("hide")),
          ...(p.hidden ? [button(4, "Remove", pid("remove"))] : []),
        ],
      },
    ],
    allowed_mentions: { parse: [] },
  };
}

/** The sections in order and a menu to choose one; with one chosen, its controls. Controls carry
 * the section's id, so an old screen acts on the section, not its place. */
export function sectionsMessage(view: PanelView, selected?: string): DiscordMessageData {
  const { sections } = view.draft;
  const at = sections.findIndex((s) => s.id === selected);
  const count = (s: Section) => `${s.projects.length} ${s.projects.length === 1 ? "project" : "projects"}`;
  const sid = (action: (typeof SECTION_ACTIONS)[number]) => cpId({ kind: "section", id: sections[at].id, action });
  const rows = [
    ...(sections.length === 0
      ? []
      : [
          {
            type: 1,
            components: [
              {
                type: 3,
                custom_id: cpId({ kind: "section", id: null, action: "pick" }),
                placeholder: "Choose a section to change",
                options: sections.map((s, i) => ({ label: clip(sectionName(s.title, i), 100), value: s.id, description: count(s), default: i === at })),
              },
            ],
          },
        ]),
    {
      type: 1,
      components: [
        button(3, "Add", cpId({ kind: "section", id: null, action: "add" }), sections.length >= MAX_SECTIONS),
        ...(at < 0
          ? []
          : [
              button(2, "Rename", sid("rename")),
              button(2, "Move up", sid("up"), at === 0),
              button(2, "Move down", sid("down"), at === sections.length - 1),
              button(4, "Remove", sid("remove"), sections.length === 1),
            ]),
      ],
    },
  ];
  const lines = sections.map((s, i) => `${i + 1}. ${escaped(sectionName(s.title, i), 100)} · ${count(s)}`);
  return {
    embeds: [
      {
        title: "Sections",
        description: fitLines(lines.length === 0 ? ["No sections yet."] : lines, 4096),
        color: DISCORD_COLOR.pending,
        footer: { text: "A section's projects go to its neighbour when it is removed." },
      },
    ],
    components: rows,
    allowed_mentions: { parse: [] },
  };
}

/** The page's words, big project, More card and applications; the first three change on Publish,
 * applications at once. */
export function settingsMessage(view: PanelView): DiscordMessageData {
  const { draft } = view;
  const top = draft.topId === null ? undefined : findProject(draft, draft.topId)?.project;
  return {
    embeds: [
      {
        title: "Page settings",
        description: "Words, the big project and the More card show in the app after Publish. Applications open or close at once.",
        color: DISCORD_COLOR.pending,
        fields: [
          { name: "Page title", value: escaped(draft.title, 100), inline: true },
          { name: "Apply title", value: escaped(draft.apply.title, 100), inline: true },
          { name: "Apply line", value: escaped(draft.apply.body, 300) },
          { name: "Big project", value: top === undefined ? "None" : escaped(top.name, 100), inline: true },
          { name: "Card on the More page", value: draft.showOnMore ? "On" : "Off", inline: true },
          { name: "Applications", value: draft.apply.open ? "Open" : "Closed", inline: true },
        ],
      },
    ],
    components: [
      {
        type: 1,
        components: [
          button(2, "Edit words", cpId({ kind: "setting", action: "words" })),
          button(2, "No big project", cpId({ kind: "setting", action: "notop" }), top === undefined),
          draft.showOnMore ? button(2, "Hide More card", cpId({ kind: "setting", action: "more:off" })) : button(2, "Show More card", cpId({ kind: "setting", action: "more:on" })),
          draft.apply.open ? button(4, "Close applications", cpId({ kind: "setting", action: "apply:close" })) : button(3, "Open applications", cpId({ kind: "setting", action: "apply:open" })),
        ],
      },
    ],
    allowed_mentions: { parse: [] },
  };
}

/** A private reply that keeps its embeds and buttons. */
export function privateReply(data: DiscordMessageData): Response {
  return Response.json({ type: 4, data: { ...data, flags: 64, allowed_mentions: { parse: [] } } });
}

const form = (p: Project, action: ProjectAction, title: string, components: unknown[]): Response =>
  Response.json({ type: 9, data: { custom_id: cpId({ kind: "project", id: p.id, action }), title: clip(`${title} ${p.name}`, 45), components } });

/** Name, maker, description and type. */
export function textForm(p: Project): Response {
  return form(p, "text", "Edit", [
    part("Name", textInput("name", 1, MAX_LINE, true, p.name)),
    part("Maker", textInput("maker", 1, MAX_LINE, true, p.maker)),
    part("What does it do?", textInput("description", 2, MAX_DESCRIPTION, true, p.description)),
    part("Type", {
      type: 3,
      custom_id: "kind",
      required: true,
      min_values: 1,
      max_values: 1,
      options: (Object.keys(KIND_LABEL) as Kind[]).map((k) => ({ label: KIND_LABEL[k], value: k, ...(p.kind === k ? { default: true } : {}) })),
    }),
  ]);
}

/** The link and the source code link; a blank source code link removes it. */
export function linksForm(p: Project): Response {
  return form(p, "links", "Links for", [
    part("Link", textInput("url", 1, MAX_LINK, true, p.url)),
    part("Source code link", textInput("sourceUrl", 1, MAX_LINK, false, p.sourceUrl ?? undefined, "https://…"), "Leave empty for none."),
  ]);
}

export function iconForm(p: Project): Response {
  return form(p, "icon", "Icon for", [
    part("Icon", { type: 19, custom_id: "icon", required: true, min_values: 1, max_values: 1, file_types: FILE_TYPES }, ICON_HELP),
  ]);
}

/** The last day it shows; blank for always. */
export function untilForm(p: Project): Response {
  const d = p.until === null ? null : indiaDate(p.until);
  const value = d === null ? undefined : `${String(d.day).padStart(2, "0")}/${String(d.month).padStart(2, "0")}/${d.year}`;
  return form(p, "until", "Show", [
    part("Show until", textInput("until", 1, 20, false, value, "31/01/2027"), "Blank shows it always. It ends at 23:59 India time that day."),
  ]);
}

/** One waiting application as the Waiting list shows it. */
export type WaitingItem = {
  id: string;
  name: string;
  change: boolean;
  username: string;
  createdAt: number;
  card: { channelId: string; messageId: string } | null;
};

/** The oldest waiting applications, with links to their cards. */
export function waitingMessage(items: WaitingItem[], total: number, guildId: string): Response {
  const lines = items.map((a, i) => {
    const card = a.card === null ? "card on its way" : `[card](https://discord.com/channels/${guildId}/${a.card.channelId}/${a.card.messageId})`;
    return `${i + 1}. ${a.change ? "Changes to " : ""}**${escaped(a.name, 100)}** from ${escaped(a.username, 70)}, ${indiaDate(a.createdAt).label} · ${card}`;
  });
  return privateReply({
    embeds: [
      {
        title: `Waiting (${total})`,
        description: lines.length === 0 ? "Nothing is waiting." : fitLines(lines, 4096),
        color: DISCORD_COLOR.pending,
        ...(total > items.length ? { footer: { text: `The oldest ${items.length} of ${total}` } } : {}),
      },
    ],
  });
}

/** The title of a new section, or of `section` to rename it; blank means no title. */
export function sectionForm(section: Section | null): Response {
  return Response.json({
    type: 9,
    data: {
      custom_id: cpId({ kind: "section", ...(section === null ? { id: null, action: "add" as const } : { id: section.id, action: "rename" as const }) }),
      title: section === null ? "Add a section" : "Rename section",
      components: [part("Title", textInput("title", 1, MAX_LINE, false, section?.title ?? undefined), "Leave empty for no title.")],
    },
  });
}

/** The page title and the words of the apply card. */
export function wordsForm(page: Page): Response {
  return Response.json({
    type: 9,
    data: {
      custom_id: cpId({ kind: "setting", action: "words" }),
      title: "Edit words",
      components: [
        part("Page title", textInput("title", 1, MAX_LINE, true, page.title)),
        part("Apply title", textInput("applyTitle", 1, MAX_LINE, true, page.apply.title)),
        part("Apply line", textInput("applyBody", 1, MAX_APPLY_LINE, true, page.apply.body)),
      ],
    },
  });
}
