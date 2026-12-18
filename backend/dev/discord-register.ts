// Registers the serverless Discord bot's slash commands (`/request`, `/invite`, `/control`,
// `/feedback`, `/project` and `/community`) with Discord's Application Commands API (guild-scoped via `DISCORD_GUILD_ID` by default;
// pass `--global` to register globally). Reads `DISCORD_APP_ID`, `DISCORD_BOT_TOKEN`, and
// `DISCORD_GUILD_ID` from the shell environment, falling back to `bunx convex env get`.
//
//   bun run discord:register
//   bun run discord:register -- --global

export type DiscordCommandOption = {
  type: number;
  name: string;
  description: string;
  required?: boolean;
  min_length?: number;
  max_length?: number;
  min_value?: number;
  max_value?: number;
  channel_types?: number[];
  choices?: Array<{ name: string; value: string }>;
  options?: DiscordCommandOption[];
};

export type DiscordCommandDef = {
  name: string;
  description: string;
  contexts?: number[];
  default_member_permissions?: string;
  options?: DiscordCommandOption[];
};

import { scopeMode } from "../convex/schema";
import { KNOWN_GLOBAL_SCOPES, KNOWN_PAGE_SCOPES } from "../convex/lib/clientConfig";

const TEXT_CHANNEL_TYPES = [0, 5]; // GUILD_TEXT, GUILD_ANNOUNCEMENT
const SWITCH_SCOPE_CHOICES = [...KNOWN_GLOBAL_SCOPES, ...KNOWN_PAGE_SCOPES].map((scope) => ({
  name: scope,
  value: scope,
}));

const CHANNEL_OPTION: DiscordCommandOption = {
  type: 7,
  name: "channel",
  description: "Target channel (defaults to the current channel)",
  channel_types: TEXT_CHANNEL_TYPES,
  required: false,
};
const FEEDBACK_ID_OPTION: DiscordCommandOption = {
  type: 3,
  name: "id",
  description: "Feedback id on the card (e.g. FB7K2M)",
  required: true,
  min_length: 6,
  max_length: 6,
};
const STATUS_CHOICES = {
  open: { name: "Open", value: "open" },
  replied: { name: "Replied", value: "replied" },
  planned: { name: "Planned", value: "planned" },
  resolved: { name: "Resolved", value: "resolved" },
};

export const DISCORD_COMMANDS: DiscordCommandDef[] = [
  {
    name: "request",
    description: "Request a Vitap Mate invite for your VIT-AP registration number",
    contexts: [0],
    options: [
      {
        type: 3,
        name: "regno",
        description: "Your VIT-AP registration number (e.g. 22BCE0001)",
        required: true,
        min_length: 6,
        max_length: 20,
      },
      {
        type: 3,
        name: "note",
        description: "Optional note for the reviewer",
        required: false,
        max_length: 200,
      },
    ],
  },
  {
    name: "invite",
    description: "Manage Vitap Mate invites and bot settings (bot owner only)",
    default_member_permissions: "0",
    contexts: [0],
    options: [
      {
        type: 1,
        name: "allow",
        description: "Add one or more registration numbers to the invite list",
        options: [
          {
            type: 3,
            name: "regnos",
            description: "Registration number(s) separated by spaces or commas",
            required: true,
          },
          {
            type: 3,
            name: "note",
            description: "Optional note stored on the invite row(s)",
            required: false,
            max_length: 200,
          },
        ],
      },
      {
        type: 1,
        name: "revoke",
        description: "Remove a registration number from the invite list and unlink its phones",
        options: [
          {
            type: 3,
            name: "regno",
            description: "Registration number to revoke",
            required: true,
          },
        ],
      },
      {
        type: 1,
        name: "check",
        description: "Check invite, account, and pending request status for a registration number",
        options: [
          {
            type: 3,
            name: "regno",
            description: "Registration number to look up",
            required: true,
          },
        ],
      },
      {
        type: 1,
        name: "mode",
        description: "Turn invite-only mode on or off and optionally set the gate message",
        options: [
          {
            type: 5,
            name: "enabled",
            description: "Enable or disable invite-only mode",
            required: true,
          },
          {
            type: 3,
            name: "message",
            description: "Custom message shown on the invite gate screen",
            required: false,
            max_length: 300,
          },
          {
            type: 5,
            name: "clear_message",
            description: "Clear any custom message and revert to the default",
            required: false,
          },
        ],
      },
      {
        type: 1,
        name: "auto-accept",
        description: "Auto-approve incoming invite requests (optional time and/or count limit)",
        options: [
          {
            type: 5,
            name: "enabled",
            description: "Turn auto-accept on or off (omit to view current status)",
            required: false,
          },
          {
            type: 3,
            name: "duration",
            description: "Optional time limit, e.g. 30m, 6h, 2d (bare number = hours, max 90d)",
            required: false,
            max_length: 16,
          },
          {
            type: 4,
            name: "count",
            description: "Optional max number of requests to auto-accept (1-10000)",
            required: false,
            min_value: 1,
            max_value: 10000,
          },
        ],
      },
      {
        type: 1,
        name: "link",
        description: "View, update, or clear the Discord invite link shown in the app",
        options: [
          {
            type: 3,
            name: "url",
            description: "Discord invite URL (https://discord.gg/... or https://discord.com/invite/...)",
            required: false,
          },
          {
            type: 5,
            name: "clear",
            description: "Clear the configured Discord invite link",
            required: false,
          },
        ],
      },
      {
        type: 1,
        name: "status",
        description: "Show invite-only mode, counts, and channel configuration",
      },
      {
        type: 1,
        name: "pending",
        description: "List up to 25 pending invite requests",
      },
      {
        type: 2,
        name: "channels",
        description: "Configure channels where students can submit invite requests",
        options: [
          {
            type: 1,
            name: "add",
            description: "Allow invite requests in a channel",
            options: [
              {
                type: 7,
                name: "channel",
                description: "Channel to add",
                channel_types: TEXT_CHANNEL_TYPES,
                required: true,
              },
            ],
          },
          {
            type: 1,
            name: "remove",
            description: "Stop allowing invite requests in a channel",
            options: [
              {
                type: 7,
                name: "channel",
                description: "Channel to remove",
                channel_types: TEXT_CHANNEL_TYPES,
                required: true,
              },
            ],
          },
          {
            type: 1,
            name: "list",
            description: "List configured request channels",
          },
        ],
      },
      {
        type: 1,
        name: "review-channel",
        description: "Set or clear the private channel where Approve/Deny cards are posted",
        options: [
          {
            type: 7,
            name: "channel",
            description: "Private review channel",
            channel_types: TEXT_CHANNEL_TYPES,
            required: false,
          },
          {
            type: 5,
            name: "clear",
            description: "Clear review channel (post cards inline instead)",
            required: false,
          },
        ],
      },
      {
        type: 1,
        name: "panel",
        description: "Post the Request Invite button panel and enable requests in the channel",
        options: [
          {
            type: 7,
            name: "channel",
            description: "Target channel (defaults to the current channel)",
            channel_types: TEXT_CHANNEL_TYPES,
            required: false,
          },
        ],
      },
    ],
  },
  {
    name: "control",
    description: "Minimal Vitap Mate controls: status, emergency kill-switch, updates channel (bot owner only)",
    default_member_permissions: "0",
    contexts: [0],
    options: [
      {
        type: 1,
        name: "status",
        description: "Show version policy, kill-switches, flags, auto-accept, and latest release",
      },
      {
        type: 1,
        name: "switch",
        description: "Quick emergency toggle for a global or page kill-switch",
        options: [
          {
            type: 3,
            name: "scope",
            description: "Global or page:* scope to pause or resume",
            required: true,
            choices: SWITCH_SCOPE_CHOICES,
          },
          {
            type: 5,
            name: "paused",
            description: "True to enable the switch, false to resume",
            required: true,
          },
          {
            type: 3,
            name: "mode",
            description: "Switch mode (keeps the current mode on edits, defaults to paused)",
            required: false,
            choices: scopeMode.members.map(({ value }) => ({ name: value, value })),
          },
          {
            type: 3,
            name: "duration",
            description: "Optional auto-expiry when pausing, e.g. 30m, 6h, 2d",
            required: false,
            max_length: 16,
          },
          {
            type: 3,
            name: "message",
            description: "Optional student-facing message when pausing",
            required: false,
            max_length: 300,
          },
        ],
      },
      {
        type: 1,
        name: "updates-channel",
        description: "Set or view the Discord channel (and optional role ping) for release announcements",
        options: [
          {
            type: 7,
            name: "channel",
            description: "Updates channel (e.g. #app-updates)",
            channel_types: TEXT_CHANNEL_TYPES,
            required: false,
          },
          {
            type: 8,
            name: "role",
            description: "Optional opt-in role to ping on new releases",
            required: false,
          },
          {
            type: 5,
            name: "clear",
            description: "Clear stored updates channel and role",
            required: false,
          },
        ],
      },
    ],
  },
  {
    name: "feedback",
    description: "Answer and track student feedback (bot owner only)",
    default_member_permissions: "0",
    contexts: [0],
    options: [
      {
        type: 1,
        name: "channel",
        description: "Set the private channel feedback cards are posted in",
        options: [
          {
            type: 7,
            name: "channel",
            description: "Private feedback channel (defaults to the current channel)",
            channel_types: TEXT_CHANNEL_TYPES,
            required: false,
          },
        ],
      },
      {
        type: 1,
        name: "reply",
        description: "Reply to a student's feedback",
        options: [
          FEEDBACK_ID_OPTION,
          {
            type: 3,
            name: "message",
            description: "Your reply, shown in the app",
            required: true,
            max_length: 2000,
          },
        ],
      },
      {
        type: 1,
        name: "status",
        description: "Change the status of a student's feedback",
        options: [
          FEEDBACK_ID_OPTION,
          {
            type: 3,
            name: "status",
            description: "New status",
            required: true,
            choices: [STATUS_CHOICES.open, STATUS_CHOICES.planned, STATUS_CHOICES.resolved],
          },
        ],
      },
      {
        type: 1,
        name: "list",
        description: "List the feedback with the latest activity",
        options: [
          {
            type: 3,
            name: "status",
            description: "Only feedback with this status",
            required: false,
            choices: Object.values(STATUS_CHOICES),
          },
        ],
      },
    ],
  },
  {
    name: "project",
    description: "Add your project to Vitap Mate, or see how yours are doing",
    contexts: [0],
  },
  {
    name: "community",
    description: "Community projects Discord hooks (bot owner only; full CMS is in the Admin Dashboard)",
    default_member_permissions: "0",
    contexts: [0],
    options: [
      {
        type: 1,
        name: "post",
        description: "Post the Add your project button for students",
        options: [CHANNEL_OPTION],
      },
      {
        type: 1,
        name: "channel",
        description: "Set the private channel where application review cards are posted",
        options: [CHANNEL_OPTION],
      },
    ],
  },
];

/** Builds the command payload for guild-scoped vs global registration. Discord's API only accepts
 * `contexts` on globally-scoped commands and returns `50035 Invalid Form Body` on guild commands. */
export function commandsForScope(guildScoped: boolean): DiscordCommandDef[] {
  if (!guildScoped) return DISCORD_COMMANDS;
  return DISCORD_COMMANDS.map(({ contexts: _contexts, ...rest }) => rest);
}

declare const Bun:
  | {
      spawnSync(
        cmd: string[],
        opts?: { stdout?: "pipe"; stderr?: "pipe" },
      ): { exitCode: number; stdout: Uint8Array; stderr: Uint8Array };
    }
  | undefined;

/** `name` from the shell, else from the deployment's env (`.env.local` says which). */
export function readEnvOrConvex(name: string): string {
  const fromShell = (process.env[name] ?? "").trim();
  if (fromShell) return fromShell;
  if (typeof Bun === "undefined") return "";
  const proc = Bun.spawnSync(["bunx", "convex", "env", "get", name], { stdout: "pipe", stderr: "pipe" });
  if (proc.exitCode !== 0) return "";
  return new TextDecoder().decode(proc.stdout).trim();
}

export async function registerDiscordCommands(opts?: { global?: boolean }): Promise<void> {
  const appId = readEnvOrConvex("DISCORD_APP_ID");
  const botToken = readEnvOrConvex("DISCORD_BOT_TOKEN");
  const allowGlobal = opts?.global === true;
  const guildId = allowGlobal ? "" : readEnvOrConvex("DISCORD_GUILD_ID");
  const apiBase = (process.env.DISCORD_API_URL ?? "").trim().replace(/\/+$/, "") || "https://discord.com/api/v10";

  if (!appId) throw new Error("DISCORD_APP_ID is required (set in env or via `bunx convex env set`).");
  if (!botToken) throw new Error("DISCORD_BOT_TOKEN is required (set in env or via `bunx convex env set`).");
  if (!allowGlobal && !guildId) {
    throw new Error(
      "DISCORD_GUILD_ID is required for guild-scoped registration (set in env / Convex env, or pass `--global` explicitly).",
    );
  }

  const guildScoped = !allowGlobal;
  const endpoint = guildScoped
    ? `${apiBase}/applications/${appId}/guilds/${guildId}/commands`
    : `${apiBase}/applications/${appId}/commands`;
  const scope = guildScoped ? `guild ${guildId}` : "global";

  const res = await fetch(endpoint, {
    method: "PUT",
    headers: {
      authorization: `Bot ${botToken}`,
      "content-type": "application/json",
    },
    body: JSON.stringify(commandsForScope(guildScoped)),
  });
  if (!res.ok) {
    throw new Error(`Discord command registration failed (${res.status}): ${await res.text()}`);
  }
  const registered = (await res.json()) as Array<{ name: string }>;
  console.log(`discord: registered ${registered.length} command(s) (${scope}): ${registered.map((c) => `/${c.name}`).join(", ")}`);
}

if ((import.meta as { main?: boolean }).main === true) {
  await registerDiscordCommands({ global: process.argv.includes("--global") });
}
