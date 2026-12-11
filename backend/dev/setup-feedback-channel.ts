// Finds or creates the private `#feedback` channel that student feedback cards go to, and saves
// its id in Convex. Safe to run again. Reads `DISCORD_BOT_TOKEN`, `DISCORD_GUILD_ID` and
// `DISCORD_ADMIN_USER_ID` from the shell, else from the deployment; prints none of them. The bot
// needs Manage Channels to create it, and `feedback.ts` must be deployed first.
//
//   bun dev/setup-feedback-channel.ts

import { isDiscordSnowflake } from "../convex/lib/discordVerify";
import { readEnvOrConvex } from "./discord-register";

const VIEW_CHANNEL = 1024;
const SEND_MESSAGES = 2048;
const EMBED_LINKS = 16384;
const READ_MESSAGE_HISTORY = 65536;
const MEMBER_ALLOW = String(VIEW_CHANNEL | SEND_MESSAGES | EMBED_LINKS | READ_MESSAGE_HISTORY);
const GUILD_TEXT = 0;
const ROLE = 0;
const MEMBER = 1;

type Channel = { id: string; type: number; name: string; permission_overwrites?: Array<{ id: string; deny: string }> };

/** Hidden from everyone who is not let in by name or role. */
function isPrivate(channel: Channel, guildId: string): boolean {
  const everyone = channel.permission_overwrites?.find((o) => o.id === guildId);
  return everyone !== undefined && (BigInt(everyone.deny) & BigInt(VIEW_CHANNEL)) !== 0n;
}

/** The guild's private feedback channel: the saved one, else one named `feedback` (an emoji in
 * front is fine), else a new one only the admin and the bot see. A public one is never reused. */
export async function ensureFeedbackChannel(params: { token: string; guildId: string; adminId: string; savedId: string | null }): Promise<{ id: string; name: string; created: boolean }> {
  const { token, guildId, adminId, savedId } = params;
  const base = (process.env.DISCORD_API_URL ?? "").trim().replace(/\/+$/, "") || "https://discord.com/api/v10";
  const call = async (method: "GET" | "POST", path: string, body?: object): Promise<unknown> => {
    const res = await fetch(`${base}${path}`, {
      method,
      headers: { authorization: `Bot ${token}`, "content-type": "application/json" },
      ...(body ? { body: JSON.stringify(body) } : {}),
      signal: AbortSignal.timeout(10_000),
    });
    if (!res.ok) throw new Error(`Discord ${method} ${path} answered ${res.status}: ${await res.text()}`);
    return res.json();
  };

  const channels = ((await call("GET", `/guilds/${guildId}/channels`)) as Channel[]).filter((c) => c.type === GUILD_TEXT && isPrivate(c, guildId));
  const found = channels.find((c) => c.id === savedId) ?? channels.find((c) => c.name.replace(/^[^a-z0-9]+/, "") === "feedback");
  if (found) return { id: found.id, name: found.name, created: false };

  const bot = (await call("GET", "/users/@me")) as { id: string };
  const made = (await call("POST", `/guilds/${guildId}/channels`, {
    name: "feedback",
    type: GUILD_TEXT,
    topic: "Student feedback from the app. Private: cards show registration numbers.",
    permission_overwrites: [
      { id: guildId, type: ROLE, deny: String(VIEW_CHANNEL) },
      { id: adminId, type: MEMBER, allow: MEMBER_ALLOW },
      { id: bot.id, type: MEMBER, allow: MEMBER_ALLOW },
    ],
  })) as Channel;
  return { id: made.id, name: made.name, created: true };
}

declare const Bun: { spawnSync(cmd: string[], opts: { stdout: "pipe"; stderr: "pipe" }): { exitCode: number; stdout: Uint8Array; stderr: Uint8Array } };

function convexRun(fn: string, args: object): unknown {
  const proc = Bun.spawnSync(["bunx", "convex", "run", fn, JSON.stringify(args)], { stdout: "pipe", stderr: "pipe" });
  if (proc.exitCode !== 0) throw new Error(`convex run ${fn} failed: ${new TextDecoder().decode(proc.stderr).trim()}`);
  return JSON.parse(new TextDecoder().decode(proc.stdout));
}

function requiredId(name: string): string {
  const value = readEnvOrConvex(name);
  if (!isDiscordSnowflake(value)) throw new Error(`${name} must be a Discord id (set in env or via \`bunx convex env set\`).`);
  return value;
}

if ((import.meta as { main?: boolean }).main === true) {
  const token = readEnvOrConvex("DISCORD_BOT_TOKEN");
  if (!token) throw new Error("DISCORD_BOT_TOKEN is required (set in env or via `bunx convex env set`).");
  const guildId = requiredId("DISCORD_GUILD_ID");
  const adminId = requiredId("DISCORD_ADMIN_USER_ID");
  // First, so nothing is created on Discord when the deployment can't be reached.
  const config = convexRun("discord:getConfig", { guildId }) as { feedbackChannelId?: string | null };
  const channel = await ensureFeedbackChannel({ token, guildId, adminId, savedId: config.feedbackChannelId ?? null });
  console.log(`feedback: ${channel.created ? "created" : "found"} #${channel.name} (${channel.id})`);
  convexRun("feedback:setFeedbackChannel", { guildId, channelId: channel.id });
  console.log("feedback: saved it as the feedback channel");
}
