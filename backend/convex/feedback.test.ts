// Feedback: the student's threads and limits, the developer's answers from Discord (commands,
// card buttons, the reply form), the card and notices posted there, pushes, and deletion.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ensureFeedbackChannel } from "../dev/setup-feedback-channel";
import { T0, type T, advance, codeOf, phone, prove, setup } from "../test/kit";
import { api, internal } from "./_generated/api";
import type { Id } from "./_generated/dataModel";
import { bytesToHex } from "./lib/crypto";
import { type FeedbackCard, feedbackCard, feedbackReplyModal, parseFeedbackAction } from "./lib/discordFeedback";

const GUILD_ID = "111111111111111111";
const ADMIN_ID = "222222222222222222";
const STRANGER_ID = "333333333333333333";
const FEEDBACK_CH = "555555555555555555";
const OTHER_CH = "666666666666666666";
const BOT_ID = "777777777777777777";
const DIAGNOSTICS = { appVersion: "3.2.9", buildCode: 3002900, route: "attendance", platform: "android", osVersion: "16" };

type Call = { method: string; path: string; body: Record<string, any>; files?: Array<{ name: string; content: string }> };

/** Discord's API: new messages get the ids `9100…001`, `…002`; `answer` can take over. */
function mockDiscord(answer?: (call: Call) => Response | undefined): Call[] {
  const calls: Call[] = [];
  let posted = 0;
  vi.stubGlobal("fetch", async (input: string | URL, init?: RequestInit) => {
    const url = new URL(input);
    let body: Record<string, any> = {};
    let files: Array<{ name: string; content: string }> | undefined;
    if (init?.body instanceof FormData) {
      body = JSON.parse(String(init.body.get("payload_json") ?? "{}"));
      files = [];
      for (const [key, value] of init.body.entries()) {
        if (key.startsWith("files[") && value instanceof Blob) {
          const name = value instanceof File ? value.name : key;
          files.push({ name, content: await value.text() });
        }
      }
    } else {
      body = JSON.parse(String(init?.body ?? "{}"));
    }
    const call: Call = { method: init?.method ?? "GET", path: url.pathname.replace("/api/v10", ""), body, ...(files ? { files } : {}) };
    calls.push(call);
    const custom = answer?.(call);
    if (custom) return custom;
    if (call.method === "POST") return Response.json({ id: String(910000000000000001n + BigInt(posted++)) });
    return Response.json({ id: call.path.split("/").pop() });
  });
  return calls;
}
const CARD_ID = "910000000000000001";

let t: T;
let discord: Call[];
let send: (payload: object) => Promise<Record<string, any>>;

beforeEach(async () => {
  t = await setup();
  const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
  for (const [k, v] of Object.entries({
    DISCORD_PUBLIC_KEY: bytesToHex(new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey))),
    DISCORD_BOT_TOKEN: "bot-test-token",
    DISCORD_ADMIN_USER_ID: ADMIN_ID,
    DISCORD_GUILD_ID: GUILD_ID,
    DISCORD_API_URL: "https://discord.test/api/v10",
    DISCORD_FEEDBACK_CHANNEL_ID: "",
  })) {
    vi.stubEnv(k, v);
  }
  discord = mockDiscord();
  send = async (payload) => {
    const body = JSON.stringify(payload);
    const time = String(Math.floor(Date.now() / 1000));
    const sig = await crypto.subtle.sign({ name: "Ed25519" }, pair.privateKey, new TextEncoder().encode(time + body));
    const res = await t.fetch("/discord/interactions", {
      method: "POST",
      headers: { "x-signature-ed25519": bytesToHex(new Uint8Array(sig)), "x-signature-timestamp": time },
      body,
    });
    expect(res.status).toBe(200);
    return res.json();
  };
});

afterEach(async () => {
  // Nothing scheduled here may reach the next test's Discord.
  await drain();
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

const from = (userId: string) => ({ guild_id: GUILD_ID, channel_id: FEEDBACK_CH, member: { user: { id: userId, username: "someone" } } });
const command = (name: string, options: Record<string, string> = {}, userId = ADMIN_ID) => ({
  type: 2,
  ...from(userId),
  data: { name: "feedback", options: [{ type: 1, name, options: Object.entries(options).map(([key, value]) => ({ type: 3, name: key, value })) }] },
});
const click = (customId: string, userId = ADMIN_ID) => ({ type: 3, ...from(userId), message: { id: CARD_ID }, data: { custom_id: customId, component_type: 2 } });
const submit = (customId: string, body: string, messageId = CARD_ID, userId = ADMIN_ID) => ({
  type: 5,
  ...from(userId),
  message: { id: messageId },
  data: { custom_id: customId, components: [{ type: 1, components: [{ type: 4, custom_id: "body", value: body }] }] },
});

/** Runs what was scheduled for now, keeping the clock. */
async function drain() {
  const at = Date.now();
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  vi.setSystemTime(at);
  await t.finishAllScheduledFunctions(() => vi.advanceTimersByTime(0));
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(at);
}

type As = Awaited<ReturnType<typeof prove>>["as"];
const open = (as: As, fields: Partial<{ title: string; body: string; category: "bug" | "feature" | "vtop" | "other"; diagnostics: typeof DIAGNOSTICS; logs: string }> = {}) =>
  as.mutation(api.feedback.create, { flow: "f", category: "bug", title: "Attendance is wrong", body: "It shows 0% for CSE1005.", ...fields });
const first = async (as: As) => (await as.query(api.feedback.list, {})).threads[0];
const setChannel = () => t.mutation(internal.feedback.setFeedbackChannel, { guildId: GUILD_ID, channelId: FEEDBACK_CH });
const devReply = (shortId: string, body: string, status?: "replied" | "planned" | "resolved") =>
  t.mutation(internal.feedback.devReply, { shortId, body, actorUserId: ADMIN_ID, ...(status ? { status } : {}) });
const setStatus = (shortId: string, status: "open" | "planned" | "resolved") => t.mutation(internal.feedback.devSetStatus, { shortId, status, actorUserId: ADMIN_ID });
/** The data of every push scheduled so far. */
const pushes = () =>
  t.run(async (ctx) =>
    (await ctx.db.system.query("_scheduled_functions").collect())
      .filter((job) => job.name.startsWith("push"))
      .map((job) => job.args[0] as { deviceId: string; data: Record<string, string> }),
  );

describe("the student's feedback", () => {
  it("opens a thread and lists it with its messages", async () => {
    const { as } = await prove(t, await phone(1));
    expect(await as.query(api.feedback.list, {})).toEqual({ registrationNumber: "22BCE0001", unreadCount: 0, threads: [] });
    const made = await open(as, { title: "  Attendance \n is wrong ", body: "  It shows 0%\nfor CSE1005. ", diagnostics: { ...DIAGNOSTICS, route: `a\n${"r".repeat(300)}` } });
    expect(made.shortId).toMatch(/^FB[2-9A-HJ-NP-Z]{4}$/);
    const list = await as.query(api.feedback.list, {});
    expect(list.threads).toEqual([
      {
        id: made.id,
        shortId: made.shortId,
        category: "bug",
        title: "Attendance is wrong",
        status: "open",
        diagnostics: { ...DIAGNOSTICS, route: `a ${"r".repeat(117)}…` },
        logsAttached: false,
        lastMessagePreview: "It shows 0% for CSE1005.",
        lastSender: "student",
        unread: false,
        messageCount: 1,
        createdAt: T0,
        updatedAt: T0,
        messages: [{ id: expect.any(String), sender: "student", body: "It shows 0%\nfor CSE1005.", createdAt: T0 }],
      },
    ]);
    // Newest activity first; without diagnostics it says null.
    advance(5);
    const later = await open(as, { category: "vtop" });
    const threads = (await as.query(api.feedback.list, {})).threads;
    expect(threads.map((x) => x.shortId)).toEqual([later.shortId, made.shortId]);
    expect(threads[0].diagnostics).toBeNull();
    advance(5);
    await as.mutation(api.feedback.reply, { flow: "f", threadId: made.id, body: "More" });
    expect((await first(as)).shortId).toBe(made.shortId);
  });

  it("gives the latest 50 messages of a long thread, oldest first", async () => {
    const { as } = await prove(t, await phone(1));
    const { shortId } = await open(as);
    for (let i = 1; i <= 55; i++) await devReply(shortId, `message ${i}`);
    const thread = await first(as);
    expect(thread.messageCount).toBe(56);
    expect(thread.messages.map((m) => m.body)).toEqual(Array.from({ length: 50 }, (_, i) => `message ${i + 6}`));
  });

  it("refuses empty and oversized text", async () => {
    const { as } = await prove(t, await phone(1));
    for (const bad of [{ title: "  " }, { title: "x".repeat(121) }, { body: "\n " }, { body: "x".repeat(2001) }]) {
      expect(await codeOf(open(as, bad))).toBe("bad_request");
    }
    const { id } = await open(as, { title: "🙂".repeat(120), body: "🙂".repeat(2000) });
    for (const body of [" ", "x".repeat(2001)]) {
      expect(await codeOf(as.mutation(api.feedback.reply, { flow: "f", threadId: id, body }))).toBe("bad_request");
    }
    expect((await first(as)).messageCount).toBe(1);
  });

  it("is empty for the demo, which can't write", async () => {
    const p = await phone(3);
    const tokens = await t.action(api.auth.token, await p.signed("auth:token", { demo: true, device: p.device }));
    const as = t.withIdentity({ subject: p.deviceId, regno: tokens.regno, acct: tokens.account, demo: true });
    expect(await as.query(api.feedback.list, {})).toEqual({ registrationNumber: "DEMO2026", unreadCount: 0, threads: [] });
    expect(await codeOf(open(as))).toBe("demo_unavailable");
    expect(await codeOf(as.mutation(api.feedback.reply, { flow: "f", threadId: "x", body: "hi" }))).toBe("demo_unavailable");
    expect(await codeOf(as.mutation(api.feedback.markRead, { flow: "f", threadId: "x" }))).toBe("demo_unavailable");
    expect(await codeOf(t.query(api.feedback.list, {}))).toBe("unauthenticated");
  });

  it("limits new threads and replies by account", async () => {
    const { as } = await prove(t, await phone(1));
    const { id } = await open(as);
    for (let i = 0; i < 4; i++) await open(as);
    expect(await codeOf(open(as))).toBe("rate_limited");
    for (let i = 0; i < 15; i++) await as.mutation(api.feedback.reply, { flow: "f", threadId: id, body: "hi" });
    expect(await codeOf(as.mutation(api.feedback.reply, { flow: "f", threadId: id, body: "hi" }))).toBe("rate_limited");
    // Another student is not held back.
    const other = await prove(t, await phone(2), "22BCE0002");
    await open(other.as);
    advance(3600);
    await open(as);
  });

  it("opens a replied or resolved thread again on a reply, and keeps a planned one planned", async () => {
    const { as } = await prove(t, await phone(1));
    const { id, shortId } = await open(as);
    const answer = () => as.mutation(api.feedback.reply, { flow: "f", threadId: id, body: "Still broken" });
    await devReply(shortId, "Fixed?");
    expect(await first(as)).toMatchObject({ status: "replied", unread: true });
    expect(await answer()).toBeNull();
    expect(await first(as)).toMatchObject({ status: "open", unread: false, lastSender: "student", lastMessagePreview: "Still broken", messageCount: 3 });
    for (const [set, after] of [["resolved", "open"], ["planned", "planned"]] as const) {
      await setStatus(shortId, set);
      await answer();
      expect((await first(as)).status).toBe(after);
    }
  });

  it("keeps threads private to their student, and marks them read", async () => {
    const { as } = await prove(t, await phone(1));
    const other = await prove(t, await phone(2), "22BCE0002");
    const { id, shortId } = await open(as);
    await devReply(shortId, "Looking into it");
    for (const threadId of [id, "nonsense"]) {
      expect(await codeOf(other.as.mutation(api.feedback.reply, { flow: "f", threadId, body: "hi" }))).toBe("not_found");
      expect(await codeOf(other.as.mutation(api.feedback.markRead, { flow: "f", threadId }))).toBe("not_found");
    }
    expect((await other.as.query(api.feedback.list, {})).threads).toEqual([]);
    expect((await as.query(api.feedback.list, {})).unreadCount).toBe(1);
    for (let i = 0; i < 2; i++) expect(await as.mutation(api.feedback.markRead, { flow: "f", threadId: id })).toBeNull();
    expect(await as.query(api.feedback.list, {})).toMatchObject({ unreadCount: 0, threads: [{ unread: false, status: "replied" }] });
  });

  it("goes with the account, and no one else's does", async () => {
    await setChannel();
    const { as } = await prove(t, await phone(1));
    const other = await prove(t, await phone(2), "22BCE0002");
    const { id, shortId } = await open(as);
    await devReply(shortId, "Hello");
    const kept = await open(other.as);
    await as.mutation(api.account.remove, { flow: "f" });
    const left = await t.run(async (ctx) => ({ threads: await ctx.db.query("feedbackThreads").collect(), messages: await ctx.db.query("feedbackMessages").collect() }));
    expect(left.threads.map((x) => x.shortId)).toEqual([kept.shortId]);
    expect(left.messages.map((m) => m.threadId)).toEqual([kept.id]);
    // A card update still under way finds nothing to post.
    await drain();
    discord.length = 0;
    const threadId = id as Id<"feedbackThreads">;
    await t.action(internal.feedback.syncToDiscord, { threadId, kind: "dev_reply" });
    await t.mutation(internal.feedback.recordDiscordMessage, { threadId, channelId: FEEDBACK_CH, messageId: CARD_ID });
    expect(discord).toHaveLength(0);
  });
});

describe("the developer's answers", () => {
  it("marks the thread unread and pushes to every linked phone with a token", async () => {
    const [one, two, silent] = [await phone(1), await phone(2), await phone(3)];
    const { as } = await prove(t, one);
    const second = await prove(t, two);
    await prove(t, silent);
    await as.mutation(api.devices.update, { flow: "f", fcmToken: "tok-1" });
    await second.as.mutation(api.devices.update, { flow: "f", fcmToken: "tok-2" });
    const { id, shortId } = await open(as);
    const res = await devReply(` ${shortId.toLowerCase()} `, " Fixed in\n3.3 ");
    expect(res).toMatchObject({ ok: true, card: { shortId, regno: "22BCE0001", status: "replied", messageCount: 2 } });
    expect(await first(as)).toMatchObject({ status: "replied", unread: true, lastSender: "dev", lastMessagePreview: "Fixed in 3.3" });
    const sent = await pushes();
    expect(sent.map((p) => p.deviceId).sort()).toEqual([one.deviceId, two.deviceId].sort());
    expect(sent[0].data).toMatchObject({ kind: "feedback_reply", threadId: id, shortId, title: "Attendance is wrong", preview: "Fixed in 3.3" });
  });

  it("sets the status it is told, and refuses bad ids and empty replies", async () => {
    const { as } = await prove(t, await phone(1));
    const { shortId } = await open(as);
    await devReply(shortId, "Will do", "planned");
    expect((await first(as)).status).toBe("planned");
    await devReply(shortId, "Halfway");
    expect((await first(as)).status).toBe("planned");
    await devReply(shortId, "Done", "resolved");
    expect((await first(as)).status).toBe("resolved");
    expect(await devReply("FBZZZZ", "hi")).toEqual({ ok: false, reason: "not_found" });
    expect(await devReply(shortId, "  ")).toEqual({ ok: false, reason: "invalid_body" });
    expect(await setStatus("FBZZZZ", "planned")).toEqual({ ok: false, reason: "not_found" });
  });

  it("pushes planned and resolved once, and reopening not at all", async () => {
    const { as } = await prove(t, await phone(1));
    await as.mutation(api.devices.update, { flow: "f", fcmToken: "tok" });
    const { id, shortId } = await open(as);
    for (const [status, unread, total] of [["planned", true, 1], ["planned", true, 1], ["resolved", true, 2], ["open", false, 2]] as const) {
      await setStatus(shortId, status);
      expect(await first(as)).toMatchObject({ status, unread });
      expect(await pushes()).toHaveLength(total);
    }
    expect((await pushes()).map((p) => p.data.preview)).toEqual(["This is now planned.", "This is now resolved."]);
    // Read already: a second click on the same status must not mark it unread again.
    await setStatus(shortId, "planned");
    await as.mutation(api.feedback.markRead, { flow: "f", threadId: id });
    await setStatus(shortId, "planned");
    expect((await first(as)).unread).toBe(false);
  });

  it("keeps a feedback push for a day, and others for two minutes", async () => {
    const { message } = await import("./push");
    expect(message("tok", { kind: "feedback_reply" }).message.android.ttl).toBe("86400s");
    expect(message("tok", { kind: "session_request" }).message.android.ttl).toBe("120s");
  });
});

describe("the Discord card", () => {
  it("is posted once, then edited; a student's reply also posts a notice", async () => {
    await setChannel();
    const { as } = await prove(t, await phone(1));
    const { id, shortId } = await open(as, { diagnostics: DIAGNOSTICS, body: "See *this* [link](https://x.test)" });
    await drain();
    expect(discord.map((c) => `${c.method} ${c.path}`)).toEqual([`POST /channels/${FEEDBACK_CH}/messages`]);
    const embed = discord[0].body.embeds[0];
    expect(embed.title).toBe(`${shortId} · Attendance is wrong`);
    expect(embed.description).toBe("See \\*this\\* \\[link\\]\\(https://x.test\\)");
    expect(JSON.stringify(embed.fields)).toContain("22BCE0001");
    expect(JSON.stringify(embed.fields)).toContain("3002900");
    expect(discord[0].body.components[0].components.map((b: any) => [b.label, b.custom_id, b.disabled])).toEqual([
      ["Reply", `fb:reply:${shortId}`, undefined],
      ["Planned", `fb:status:${shortId}:planned`, undefined],
      ["Resolved", `fb:status:${shortId}:resolved`, undefined],
    ]);
    expect(await t.run((ctx) => ctx.db.query("feedbackThreads").first())).toMatchObject({ discordChannelId: FEEDBACK_CH, discordMessageId: CARD_ID });

    discord.length = 0;
    await as.mutation(api.feedback.reply, { flow: "f", threadId: id, body: "Any news?" });
    await drain();
    expect(discord.map((c) => `${c.method} ${c.path}`)).toEqual([`PATCH /channels/${FEEDBACK_CH}/messages/${CARD_ID}`, `POST /channels/${FEEDBACK_CH}/messages`]);
    expect(discord[0].body.embeds[0].fields.at(-1)).toMatchObject({ name: "Student", value: "Any news?" });
    expect(discord[1].body).toMatchObject({ message_reference: { message_id: CARD_ID }, allowed_mentions: { parse: [], users: [ADMIN_ID] }, embeds: [{ description: "Any news?" }] });
    expect(discord[1].body.content).toContain(shortId);

    discord.length = 0;
    await setStatus(shortId, "resolved");
    await drain();
    expect(discord.map((c) => c.method)).toEqual(["PATCH"]);
    expect(discord[0].body.components[0].components.map((b: any) => [b.label, b.disabled])).toEqual([["Reply", undefined], ["Planned", undefined], ["Resolved", true], ["Reopen", undefined]]);
  });

  it("is posted anew when someone deleted it, but not on another failure", async () => {
    await setChannel();
    const { as } = await prove(t, await phone(1));
    const { shortId } = await open(as);
    await drain();
    let status = 500;
    discord = mockDiscord((call) => (call.method === "PATCH" ? new Response("{}", { status }) : Response.json({ id: "920000000000000001" })));
    await devReply(shortId, "One");
    await drain();
    expect(discord.map((c) => c.method)).toEqual(["PATCH"]);
    status = 404;
    await devReply(shortId, "Two");
    await drain();
    expect(discord.map((c) => c.method)).toEqual(["PATCH", "PATCH", "POST"]);
    expect((await t.run((ctx) => ctx.db.query("feedbackThreads").first()))?.discordMessageId).toBe("920000000000000001");
  });

  it("uses the configured guild's channel, then the env's, and never another guild's", async () => {
    const { as } = await prove(t, await phone(1));
    const { id } = await open(as);
    const channel = async () => (await t.run((ctx) => ctx.runQuery(internal.feedback.getForDiscord, { threadId: id as Id<"feedbackThreads"> })))!.channelId;
    await t.mutation(internal.feedback.setFeedbackChannel, { guildId: "999999999999999999", channelId: OTHER_CH });
    expect(await channel()).toBeNull();
    await drain();
    expect(discord).toHaveLength(0);
    vi.stubEnv("DISCORD_FEEDBACK_CHANNEL_ID", "888888888888888888");
    expect(await channel()).toBe("888888888888888888");
    await setChannel();
    expect(await channel()).toBe(FEEDBACK_CH);
    vi.stubEnv("DISCORD_GUILD_ID", "");
    expect(await channel()).toBe(OTHER_CH);
  });

  it("stays inside Discord's limits with the longest text", () => {
    const worst: FeedbackCard = {
      shortId: "FB7K2M",
      regno: "X".repeat(20),
      category: "feature",
      title: "*".repeat(120),
      status: "resolved",
      diagnostics: { appVersion: "_".repeat(40), buildCode: Number.MAX_SAFE_INTEGER, route: "_".repeat(120), platform: "_".repeat(40), osVersion: "_".repeat(40) },
      messageCount: 9999,
      createdAt: T0,
      opening: "*".repeat(2000),
      recent: Array.from({ length: 3 }, () => ({ sender: "student" as const, body: "*".repeat(2000) })),
    };
    const embed = feedbackCard(worst).embeds![0] as any;
    const total = [embed.title, embed.description, embed.footer.text, ...embed.fields.flatMap((f: any) => [f.name, f.value])].join("").length;
    expect(total).toBeLessThanOrEqual(6000);
    expect(embed.title.length).toBeLessThanOrEqual(256);
    expect(Math.max(...embed.fields.map((f: any) => f.value.length))).toBeLessThanOrEqual(1024);
    // Never cut between a backslash and what it escapes.
    expect(embed.description).toMatch(/^(\\\*)+…$/);
  });

  it("uploads attached app logs to Discord and immediately sweeps them from Convex", async () => {
    await setChannel();
    const { as } = await prove(t, await phone(1));
    const sampleLogs = '{"t":1,"l":"info","msg":"sync ok"}\n{"t":2,"l":"warn","msg":"slow"}';
    const { shortId } = await open(as, { diagnostics: DIAGNOSTICS, logs: sampleLogs });
    expect(await first(as)).toMatchObject({ shortId, logsAttached: true });
    expect(await t.run((ctx) => ctx.db.query("feedbackLogs").collect())).toHaveLength(1);

    await drain();
    expect(discord).toHaveLength(1);
    expect(discord[0]!.files).toEqual([{ name: `feedback-${shortId}-logs.jsonl`, content: sampleLogs }]);
    expect(discord[0]!.body.embeds[0].footer.text).toContain("Logs attached");
    // Swept from Convex right after Discord accepted the upload.
    expect(await t.run((ctx) => ctx.db.query("feedbackLogs").collect())).toHaveLength(0);
  });

  it("sweeps undelivered feedback logs via the 5-minute expiry sweep", async () => {
    await setChannel();
    discord = mockDiscord(() => new Response("error", { status: 500 }));
    const { as } = await prove(t, await phone(1));
    await open(as, { logs: '{"t":1,"msg":"stuck"}' });
    await drain();
    expect(await t.run((ctx) => ctx.db.query("feedbackLogs").collect())).toHaveLength(1);

    advance(24 * 3600 + 1);
    await t.mutation(internal.sweeps.fiveMinutes, {});
    expect(await t.run((ctx) => ctx.db.query("feedbackLogs").collect())).toHaveLength(0);
  });
});

describe("Discord interactions", () => {
  it("sets the channel, replies, changes status and lists through /feedback", async () => {
    expect((await send(command("channel"))).data).toMatchObject({ flags: 64, content: expect.stringContaining(`<#${FEEDBACK_CH}>`) });
    expect((await t.query(internal.discord.getConfig, { guildId: GUILD_ID })).feedbackChannelId).toBe(FEEDBACK_CH);
    await send(command("channel", { channel: OTHER_CH }));
    expect((await t.query(internal.discord.getConfig, { guildId: GUILD_ID })).feedbackChannelId).toBe(OTHER_CH);
    expect((await send(command("list"))).data.content).toBe("No feedback yet.");

    const { as } = await prove(t, await phone(1));
    const { shortId } = await open(as, { title: "Dark *mode*" });
    advance(1);
    const later = await open(as, { title: "Second" });
    advance(1);
    expect((await send(command("reply", { id: shortId, message: "On it" }))).data).toMatchObject({ flags: 64, content: `Reply sent to \`22BCE0001\` on **${shortId}**.` });
    expect(await first(as)).toMatchObject({ shortId, status: "replied", lastMessagePreview: "On it" });
    expect((await send(command("status", { id: later.shortId, status: "planned" }))).data.content).toBe(`**${later.shortId}** is now **Planned**.`);
    expect((await send(command("status", { id: shortId, status: "replied" }))).data.content).toContain("Pick a status");
    expect((await send(command("reply", { id: "FBZZZZ", message: "x" }))).data.content).toBe("No feedback with that id.");

    const all = (await send(command("list"))).data;
    expect(all.flags).toBe(64);
    expect(all.content).toContain(`**${shortId}** Replied · \`22BCE0001\` · Dark \\*mode\\*`);
    expect(all.content).toContain(later.shortId);
    const planned = (await send(command("list", { status: "planned" }))).data.content;
    expect(planned).toContain(later.shortId);
    expect(planned).not.toContain(shortId);
  });

  it("opens the reply form, and answers on the card or beside a notice", async () => {
    await setChannel();
    const { as } = await prove(t, await phone(1));
    const { shortId } = await open(as, { title: "A title far longer than the 45 characters a form has" });
    await drain();
    const form = await send(click(`fb:reply:${shortId}`));
    expect(form).toMatchObject({ type: 9, data: { custom_id: `fb:reply_modal:${shortId}`, components: [{ components: [{ custom_id: "body", style: 2, max_length: 2000 }] }] } });
    expect([...form.data.title]).toHaveLength(45);

    const onCard = await send(submit(form.data.custom_id, "Thanks, fixing"));
    expect(onCard.type).toBe(7);
    expect(onCard.data.embeds[0].fields.at(-1)).toMatchObject({ name: "You", value: "Thanks, fixing" });
    expect(await first(as)).toMatchObject({ status: "replied", unread: true, lastMessagePreview: "Thanks, fixing" });

    const onNotice = await send(submit(form.data.custom_id, "Done", "930000000000000001"));
    expect(onNotice).toMatchObject({ type: 4, data: { flags: 64, content: `Reply sent to \`22BCE0001\` on **${shortId}**.` } });
    expect((await first(as)).messageCount).toBe(3);

    expect((await send(submit(form.data.custom_id, "  "))).data.content).toContain("1 to 2000");
    expect((await send(click("fb:reply:FBZZZZ"))).data.content).toBe("No feedback with that id.");
  });

  it("changes the status from the card, in place", async () => {
    const { as } = await prove(t, await phone(1));
    const { shortId } = await open(as);
    const res = await send(click(`fb:status:${shortId}:planned`));
    expect(res.type).toBe(7);
    expect(res.data.components[0].components[1]).toMatchObject({ label: "Planned", disabled: true });
    expect((await first(as)).status).toBe("planned");
    await send(click(`fb:status:${shortId}:resolved`));
    await send(click(`fb:status:${shortId}:open`));
    expect((await first(as)).status).toBe("open");
    for (const bad of [`fb:status:${shortId}:replied`, `fb:status:${shortId}`, "fb:nope:x", "fb:", `fb:reply:${shortId}:x`]) {
      expect((await send(click(bad))).data.content).toBe("Unknown feedback action.");
    }
  });

  it("refuses everyone but the admin, and changes nothing", async () => {
    const { as } = await prove(t, await phone(1));
    const { shortId } = await open(as);
    const before = await first(as);
    for (const payload of [
      command("channel", {}, STRANGER_ID),
      command("reply", { id: shortId, message: "x" }, STRANGER_ID),
      command("status", { id: shortId, status: "resolved" }, STRANGER_ID),
      command("list", {}, STRANGER_ID),
      click(`fb:reply:${shortId}`, STRANGER_ID),
      click(`fb:status:${shortId}:planned`, STRANGER_ID),
      submit(`fb:reply_modal:${shortId}`, "x", CARD_ID, STRANGER_ID),
    ]) {
      expect(await send(payload)).toMatchObject({ type: 4, data: { flags: 64, content: "Only the bot owner can manage feedback." } });
    }
    expect(await first(as)).toEqual(before);
    expect((await t.query(internal.discord.getConfig, { guildId: GUILD_ID })).feedbackChannelId).toBeNull();
  });

  it("reads back the ids its own buttons and form carry", async () => {
    expect(parseFeedbackAction("fb:reply:FB7K2M")).toEqual({ kind: "open_reply", shortId: "FB7K2M" });
    expect(parseFeedbackAction("fb:status:FB7K2M:open")).toEqual({ kind: "status", shortId: "FB7K2M", status: "open" });
    const form = (await feedbackReplyModal("FB7K2M", "Hi").json()) as { data: { custom_id: string } };
    expect(parseFeedbackAction(form.data.custom_id)).toEqual({ kind: "submit_reply", shortId: "FB7K2M" });
  });
});

describe("dev/setup-feedback-channel", () => {
  const hidden = [{ id: GUILD_ID, deny: "1024" }];
  const params = { token: "bot-test-token", guildId: GUILD_ID, adminId: ADMIN_ID, savedId: null as string | null };
  const guildWith = (channels: object[]) =>
    mockDiscord((call) => {
      if (call.path === "/users/@me") return Response.json({ id: BOT_ID });
      if (call.method === "GET") return Response.json(channels);
      return Response.json({ id: FEEDBACK_CH, name: call.body.name });
    });

  it("reuses the saved or a like-named private channel", async () => {
    const channels = [
      { id: OTHER_CH, type: 0, name: "🔒・feedback", permission_overwrites: hidden },
      { id: FEEDBACK_CH, type: 0, name: "inbox", permission_overwrites: hidden },
    ];
    const calls = guildWith(channels);
    expect(await ensureFeedbackChannel(params)).toEqual({ id: OTHER_CH, name: "🔒・feedback", created: false });
    expect(await ensureFeedbackChannel({ ...params, savedId: FEEDBACK_CH })).toMatchObject({ id: FEEDBACK_CH, created: false });
    expect(calls.every((c) => c.method === "GET")).toBe(true);
  });

  it("creates one only the admin and the bot see, rather than use a public one", async () => {
    const calls = guildWith([{ id: OTHER_CH, type: 0, name: "feedback", permission_overwrites: [] }]);
    expect(await ensureFeedbackChannel({ ...params, savedId: OTHER_CH })).toEqual({ id: FEEDBACK_CH, name: "feedback", created: true });
    expect(calls.at(-1)).toMatchObject({
      method: "POST",
      path: `/guilds/${GUILD_ID}/channels`,
      body: {
        name: "feedback",
        type: 0,
        permission_overwrites: [
          { id: GUILD_ID, type: 0, deny: "1024" },
          { id: ADMIN_ID, type: 1, allow: "84992" },
          { id: BOT_ID, type: 1, allow: "84992" },
        ],
      },
    });
  });
});
