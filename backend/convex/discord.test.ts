// Serverless Discord invite bot: Ed25519 verification, single-admin guard, multi-channel
// configuration, modal panel, inline & private-review approval flows, rollback, admin commands,
// duplicate/validation guards, pending cap, and rate limits.

import { afterEach, describe, expect, it, vi } from "vitest";
import { DISCORD_COMMANDS, commandsForScope, registerDiscordCommands } from "../dev/discord-register";
import { T0, advance, phone, prove, setup, type T } from "../test/kit";
import { api, internal } from "./_generated/api";
import { bytesToHex } from "./lib/crypto";
import { modalValues } from "./discord";
import { DISCORD_COLOR, escapeDiscordMarkdown, isStudentRequestRegno } from "./lib/discordVerify";

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

const GUILD_ID = "111111111111111111";
const OTHER_GUILD_ID = "999999999999999999";
const ADMIN_ID = "222222222222222222";
const STUDENT_ID = "333333333333333333";
const STUDENT2_ID = "444444444444444444";
const REQ_CH_1 = "555555555555555555";
const REQ_CH_2 = "666666666666666666";
const OTHER_CH = "777777777777777777";
const REVIEW_CH = "888888888888888888";
const INVITED_ROLE_ID = "121212121212121212";

type DiscordMockCall = { url: string; path: string; method: string; body: Record<string, unknown> | null; auth: string | null };

function mockDiscordApi(
  handler?: (path: string, body: Record<string, unknown> | null, method: string) => Response | Promise<Response> | undefined,
): DiscordMockCall[] {
  const calls: DiscordMockCall[] = [];
  let seq = 1;
  vi.stubGlobal("fetch", async (input: string | URL | Request, init?: RequestInit) => {
    const url = new URL(typeof input === "string" || input instanceof URL ? input : input.url);
    const body = typeof init?.body === "string" ? (JSON.parse(init.body) as Record<string, unknown>) : null;
    const headers = new Headers(init?.headers);
    const method = init?.method ?? "GET";
    calls.push({ url: url.href, path: url.pathname, method, body, auth: headers.get("authorization") });
    if (handler) {
      const custom = await handler(url.pathname, body, method);
      if (custom) return custom;
    }
    if (url.pathname.includes("/roles/")) {
      return new Response(null, { status: 204 });
    }
    if (url.pathname === "/api/v10/users/@me/channels") {
      return Response.json({ id: "900000000000000001" });
    }
    if (url.pathname.includes("/messages/")) {
      return Response.json({ id: url.pathname.split("/").pop() ?? "910000000000000001" });
    }
    if (url.pathname.endsWith("/messages")) {
      return Response.json({ id: `91000000000000000${seq++}` });
    }
    return Response.json({ message: "not mocked" }, { status: 404 });
  });
  return calls;
}

/** Runs immediate scheduled jobs (`runAfter(0)`), keeping the fake clock where it is. */
async function drain(t: T) {
  const at = Date.now();
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  vi.setSystemTime(at);
  await t.finishAllScheduledFunctions(() => vi.advanceTimersByTime(0));
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(at);
}

async function setupDiscord(opts?: { adminId?: string; guildId?: string; botToken?: string }) {
  const t = await setup();
  const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
  const publicKeyHex = bytesToHex(new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey)));
  vi.stubEnv("DISCORD_PUBLIC_KEY", publicKeyHex);
  vi.stubEnv("DISCORD_BOT_TOKEN", opts?.botToken ?? "bot-test-token");
  vi.stubEnv("DISCORD_ADMIN_USER_ID", opts?.adminId ?? ADMIN_ID);
  vi.stubEnv("DISCORD_GUILD_ID", opts?.guildId ?? GUILD_ID);
  vi.stubEnv("DISCORD_API_URL", "https://discord.test/api/v10");

  const sign = async (rawBody: string, ts = String(Math.floor(Date.now() / 1000))) => {
    const msg = new TextEncoder().encode(`${ts}${rawBody}`);
    const sigBytes = new Uint8Array(await crypto.subtle.sign({ name: "Ed25519" }, pair.privateKey, msg));
    return {
      "x-signature-ed25519": bytesToHex(sigBytes),
      "x-signature-timestamp": ts,
    };
  };

  const send = async (payload: object, overrides?: { headers?: Record<string, string>; timestamp?: string }) => {
    const rawBody = JSON.stringify(payload);
    const sigHeaders = await sign(rawBody, overrides?.timestamp);
    return await t.fetch("/discord/interactions", {
      method: "POST",
      headers: { "content-type": "application/json", ...sigHeaders, ...overrides?.headers },
      body: rawBody,
    });
  };

  return { t, publicKeyHex, sign, send };
}

function cmdInteraction(params: {
  name: string;
  options?: unknown[];
  userId?: string;
  username?: string;
  channelId?: string;
  guildId?: string;
}) {
  return {
    type: 2,
    guild_id: params.guildId ?? GUILD_ID,
    channel_id: params.channelId ?? REQ_CH_1,
    member: { user: { id: params.userId ?? ADMIN_ID, username: params.username ?? "owner" } },
    data: { name: params.name, ...(params.options ? { options: params.options } : {}) },
  };
}

function buttonInteraction(params: { customId: string; userId?: string; username?: string; channelId?: string; guildId?: string }) {
  return {
    type: 3,
    guild_id: params.guildId ?? GUILD_ID,
    channel_id: params.channelId ?? REQ_CH_1,
    member: { user: { id: params.userId ?? ADMIN_ID, username: params.username ?? "owner" } },
    data: { custom_id: params.customId, component_type: 2 },
  };
}

function modalInteraction(params: {
  regno: string;
  note?: string;
  userId?: string;
  username?: string;
  channelId?: string;
  guildId?: string;
}) {
  return {
    type: 5,
    guild_id: params.guildId ?? GUILD_ID,
    channel_id: params.channelId ?? REQ_CH_1,
    member: { user: { id: params.userId ?? STUDENT_ID, username: params.username ?? "alice" } },
    data: {
      custom_id: "inv:submit_modal",
      components: [
        { type: 1, components: [{ type: 4, custom_id: "regno", value: params.regno }] },
        { type: 1, components: [{ type: 4, custom_id: "note", value: params.note ?? "" }] },
      ],
    },
  };
}

const json = async (r: Response) => (await r.json()) as Record<string, unknown>;

describe("Discord verification, PING, and command registry", () => {
  it("verifies Ed25519 signatures, rejects bad/stale/missing/unconfigured requests, and answers PING", async () => {
    const { t, send } = await setupDiscord();

    // Valid PING -> { type: 1 }.
    const ping = await send({ type: 1 });
    expect(ping.status).toBe(200);
    expect(await json(ping)).toEqual({ type: 1 });

    // Bad signature -> 401.
    const badSig = await send({ type: 1 }, { headers: { "x-signature-ed25519": "00".repeat(64) } });
    expect(badSig.status).toBe(401);

    // Stale timestamp (> 300 s) -> 401.
    const stale = await send({ type: 1 }, { timestamp: String(T0 - 301) });
    expect(stale.status).toBe(401);

    // Missing headers -> 401.
    const missing = await t.fetch("/discord/interactions", { method: "POST", body: JSON.stringify({ type: 1 }) });
    expect(missing.status).toBe(401);

    // Oversized body -> 413.
    const big = await t.fetch("/discord/interactions", { method: "POST", body: "x".repeat(65 * 1024) });
    expect(big.status).toBe(413);

    // Unconfigured public key -> 401.
    vi.stubEnv("DISCORD_PUBLIC_KEY", "");
    expect((await send({ type: 1 })).status).toBe(401);
  });

  it("exports valid /request and admin-locked /invite command definitions and strips contexts for guild scope", async () => {
    expect(DISCORD_COMMANDS.map((c) => c.name)).toEqual(["request", "invite", "control", "feedback", "project", "community"]);
    const [reqCmd, invCmd, ctlCmd, fbCmd, prjCmd, cpCmd] = DISCORD_COMMANDS;
    expect(prjCmd.options).toBeUndefined();
    expect(prjCmd.default_member_permissions).toBeUndefined();
    expect(cpCmd.default_member_permissions).toBe("0");
    expect(cpCmd.options?.map((o) => o.name)).toEqual(["post", "channel"]);
    expect(cpCmd.options?.every((o) => o.options?.map((c) => c.name).join() === "channel")).toBe(true);
    expect(fbCmd.default_member_permissions).toBe("0");
    expect(fbCmd.options?.map((o) => o.name)).toEqual(["channel", "reply", "status", "list"]);
    expect(ctlCmd.default_member_permissions).toBe("0");
    expect(ctlCmd.contexts).toEqual([0]);
    expect(ctlCmd.options?.map((o) => o.name)).toEqual(["status", "switch", "updates-channel"]);
    expect(reqCmd.contexts).toEqual([0]);
    expect(invCmd.default_member_permissions).toBe("0");
    expect(invCmd.contexts).toEqual([0]);
    expect(invCmd.options?.map((o) => o.name)).toEqual([
      "allow",
      "revoke",
      "check",
      "mode",
      "auto-accept",
      "link",
      "status",
      "pending",
      "channels",
      "review-channel",
      "panel",
    ]);
    // Guild-scoped payload must omit `contexts` so Discord doesn't reject with 50035.
    const guildCommands = commandsForScope(true);
    expect(guildCommands.every((c) => !("contexts" in c))).toBe(true);
    expect(commandsForScope(false).every((c) => Array.isArray(c.contexts))).toBe(true);

    // Registration refuses to fall back to global silently without explicit `{ global: true }`.
    vi.stubEnv("DISCORD_APP_ID", "100000000000000001");
    vi.stubEnv("DISCORD_BOT_TOKEN", "bot-test-token");
    vi.stubEnv("DISCORD_GUILD_ID", "");
    vi.stubEnv("DISCORD_API_URL", "https://discord.test/api/v10");
    await expect(registerDiscordCommands()).rejects.toThrow("DISCORD_GUILD_ID is required");

    // With DISCORD_GUILD_ID set, PUTs to guild endpoint without `contexts`.
    vi.stubEnv("DISCORD_GUILD_ID", GUILD_ID);
    const putCalls: Array<{ path: string; body: unknown }> = [];
    vi.stubGlobal("fetch", async (input: string | URL | Request, init?: RequestInit) => {
      const url = new URL(typeof input === "string" || input instanceof URL ? input : input.url);
      putCalls.push({ path: url.pathname, body: JSON.parse(String(init?.body ?? "[]")) });
      return Response.json(DISCORD_COMMANDS.map((c) => ({ name: c.name })));
    });
    await registerDiscordCommands();
    expect(putCalls).toHaveLength(1);
    expect(putCalls[0].path).toBe(`/api/v10/applications/100000000000000001/guilds/${GUILD_ID}/commands`);
    expect((putCalls[0].body as Array<Record<string, unknown>>).every((c) => !("contexts" in c))).toBe(true);
  });

  it("reads old-style form rows and the newer labelled parts, menus and uploads", () => {
    // `inv:submit_modal`, `ctl:*` and `fb:*` forms send rows of text inputs.
    expect(
      modalValues([
        { type: 1, components: [{ type: 4, custom_id: "regno", value: "22BCE0001" }] },
        { type: 1, components: [{ type: 4, custom_id: "body", value: "hi" }] },
      ]),
    ).toEqual({ text: { regno: "22BCE0001", body: "hi" }, files: {} });
    const attachment = { id: "120000000000000001", filename: "a.png", size: 900, url: "https://cdn.discordapp.com/a.png", width: 256, height: 200, placeholder: "AAAA" };
    expect(
      modalValues(
        [
          { type: 18, id: 1, component: { type: 4, custom_id: "name", value: "Block Finder" } },
          { type: 18, id: 2, component: { type: 3, custom_id: "kind", values: ["tool"] } },
          { type: 18, id: 3, component: { type: 19, custom_id: "icon", values: [attachment.id] } },
          { type: 18, id: 4, component: { type: 19, custom_id: "none", values: [] } },
          { type: 18, id: 5, component: { type: 19, custom_id: "missing", values: ["120000000000000009"] } },
        ],
        { attachments: { [attachment.id]: attachment } },
      ),
    ).toEqual({
      text: { name: "Block Finder", kind: "tool" },
      files: { icon: [{ url: attachment.url, size: 900, width: 256, height: 200, placeholder: "AAAA" }], none: [], missing: [] },
    });
    expect(modalValues(undefined)).toEqual({ text: {}, files: {} });
  });

  it("validates student regnos strictly and rejects casual chat words", () => {
    for (const ok of ["25BCE8409", "22mis7223", "25BES7083", "21PHD7001", " 22BCE0001 "]) {
      expect(isStudentRequestRegno(ok)).toBe(true);
    }
    for (const bad of ["hello", "please", "12345678", "ABCDEFGH", "22B1", "22BCE 8409", ""]) {
      expect(isStudentRequestRegno(bad)).toBe(false);
    }
  });
});

describe("Discord single-admin enforcement and guild guard", () => {
  it("blocks non-admin users on /invite and Approve/Deny buttons with zero DB writes", async () => {
    const { t, send } = await setupDiscord();

    // Non-admin trying `/invite allow` -> ephemeral rejection, DB untouched.
    const denyAllow = await json(
      await send(
        cmdInteraction({
          name: "invite",
          userId: STUDENT_ID,
          username: "student",
          options: [{ type: 1, name: "allow", options: [{ type: 3, name: "regnos", value: "25BCE8409" }] }],
        }),
      ),
    );
    expect(denyAllow).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((denyAllow.data as { content: string }).content).toContain("Only the bot owner");
    expect(await t.run((ctx) => ctx.db.query("invites").collect())).toHaveLength(0);

    // Admin adds request channel, student submits inline request.
    await send(
      cmdInteraction({
        name: "invite",
        options: [
          {
            type: 2,
            name: "channels",
            options: [{ type: 1, name: "add", options: [{ type: 7, name: "channel", value: REQ_CH_1 }] }],
          },
        ],
      }),
    );
    const created = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          username: "alice",
          options: [{ type: 3, name: "regno", value: "25BCE8409" }],
        }),
      ),
    );
    const rows = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    expect(rows).toHaveLength(1);
    expect(created.type).toBe(4);

    // Non-admin clicking Approve or Deny is rejected and leaves request pending + no invite.
    for (const prefix of ["inv:approve:", "inv:deny:"]) {
      const clicked = await json(
        await send(buttonInteraction({ customId: `${prefix}${rows[0]._id}`, userId: STUDENT_ID, username: "alice" })),
      );
      expect(clicked).toMatchObject({ type: 4, data: { flags: 64 } });
      expect((clicked.data as { content: string }).content).toContain("Only the bot owner");
    }
    expect((await t.run((ctx) => ctx.db.query("inviteRequests").first()))?.status).toBe("pending");
    expect(await t.run((ctx) => ctx.db.query("invites").collect())).toHaveLength(0);

    // Unset DISCORD_ADMIN_USER_ID fails closed even for the previous admin.
    vi.stubEnv("DISCORD_ADMIN_USER_ID", "");
    const closed = await json(
      await send(cmdInteraction({ name: "invite", userId: ADMIN_ID, options: [{ type: 1, name: "status" }] })),
    );
    expect(closed).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((closed.data as { content: string }).content).toContain("Only the bot owner");

    // Wrong guild is rejected ephemerally.
    vi.stubEnv("DISCORD_ADMIN_USER_ID", ADMIN_ID);
    const wrongGuild = await json(
      await send(cmdInteraction({ name: "request", guildId: OTHER_GUILD_ID, userId: STUDENT_ID, options: [{ type: 3, name: "regno", value: "25BCE8409" }] })),
    );
    expect(wrongGuild).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((wrongGuild.data as { content: string }).content).toContain("configured Discord server");
  });
});

describe("Discord channel config, panel, modal, inline and private review flows", () => {
  it("supports multiple request channels and rejects /request outside configured channels", async () => {
    const { send } = await setupDiscord();

    // No channels configured yet -> rejected.
    const noCh = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          channelId: OTHER_CH,
          options: [{ type: 3, name: "regno", value: "25BCE8409" }],
        }),
      ),
    );
    expect(noCh).toMatchObject({ type: 4, data: { flags: 64 } });

    // Add two request channels.
    for (const ch of [REQ_CH_1, REQ_CH_2]) {
      const added = await json(
        await send(
          cmdInteraction({
            name: "invite",
            options: [{ type: 2, name: "channels", options: [{ type: 1, name: "add", options: [{ type: 7, name: "channel", value: ch }] }] }],
          }),
        ),
      );
      expect((added.data as { content: string }).content).toContain(`<#${ch}>`);
    }

    // List channels shows both.
    const listed = await json(
      await send(cmdInteraction({ name: "invite", options: [{ type: 2, name: "channels", options: [{ type: 1, name: "list" }] }] })),
    );
    const listText = (listed.data as { content: string }).content;
    expect(listText).toContain(`<#${REQ_CH_1}>`);
    expect(listText).toContain(`<#${REQ_CH_2}>`);

    // Disallowed channel lists the allowed ones.
    const wrongCh = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          channelId: OTHER_CH,
          options: [{ type: 3, name: "regno", value: "25BCE8409" }],
        }),
      ),
    );
    expect(wrongCh).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((wrongCh.data as { content: string }).content).toContain(`<#${REQ_CH_1}>`);

    // Allowed in both configured channels.
    const ok1 = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          channelId: REQ_CH_1,
          options: [{ type: 3, name: "regno", value: "25BCE8409" }],
        }),
      ),
    );
    expect((ok1.data as { embeds: unknown[] }).embeds).toHaveLength(1);
    const ok2 = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          channelId: REQ_CH_2,
          options: [{ type: 3, name: "regno", value: "22MIS7223" }],
        }),
      ),
    );
    expect((ok2.data as { embeds: unknown[] }).embeds).toHaveLength(1);

    // Removing REQ_CH_2 stops requests there.
    await send(
      cmdInteraction({
        name: "invite",
        options: [{ type: 2, name: "channels", options: [{ type: 1, name: "remove", options: [{ type: 7, name: "channel", value: REQ_CH_2 }] }] }],
      }),
    );
    const afterRemove = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT2_ID,
          channelId: REQ_CH_2,
          options: [{ type: 3, name: "regno", value: "25BES7083" }],
        }),
      ),
    );
    expect(afterRemove).toMatchObject({ type: 4, data: { flags: 64 } });
  });

  it("posts panel via /invite panel, rolls back channel enable on post failure, opens modal, and escapes markdown", async () => {
    const { t, send } = await setupDiscord();

    // If posting the panel fails, the channel must NOT be added to requestChannelIds.
    mockDiscordApi(() => Response.json({ message: "Missing Permissions" }, { status: 403 }));
    const failedPanel = await json(
      await send(cmdInteraction({ name: "invite", channelId: REQ_CH_1, options: [{ type: 1, name: "panel" }] })),
    );
    expect(failedPanel).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((await t.query(internal.discord.getConfig, { guildId: GUILD_ID })).requestChannelIds).toEqual([]);

    const calls = mockDiscordApi();
    const panelRes = await json(
      await send(
        cmdInteraction({
          name: "invite",
          channelId: REQ_CH_1,
          options: [{ type: 1, name: "panel" }],
        }),
      ),
    );
    expect(panelRes).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((panelRes.data as { content: string }).content).toContain("private review channel");
    expect(calls).toHaveLength(1);
    expect(calls[0].path).toBe(`/api/v10/channels/${REQ_CH_1}/messages`);
    expect(calls[0].auth).toBe("Bot bot-test-token");
    expect(calls[0].body).toMatchObject({
      allowed_mentions: { parse: [] },
      components: [{ type: 1, components: [{ custom_id: "inv:open_modal" }] }],
    });

    // Clicking button in disallowed channel returns ephemeral error.
    const badBtn = await json(
      await send(buttonInteraction({ customId: "inv:open_modal", userId: STUDENT_ID, channelId: OTHER_CH })),
    );
    expect(badBtn).toMatchObject({ type: 4, data: { flags: 64 } });

    // Clicking button in allowed channel opens modal (type 9).
    const modal = await json(
      await send(buttonInteraction({ customId: "inv:open_modal", userId: STUDENT_ID, channelId: REQ_CH_1 })),
    );
    expect(modal).toMatchObject({ type: 9, data: { custom_id: "inv:submit_modal" } });

    // Submitting modal creates the request, posts inline card, and escapes masked markdown links in note.
    const submitted = await json(
      await send(modalInteraction({ regno: "25bes7083", note: "CSE [click](https://evil.test)", channelId: REQ_CH_1 })),
    );
    expect(submitted.type).toBe(4);
    expect((submitted.data as { allowed_mentions: { parse: string[] } }).allowed_mentions).toEqual({ parse: [] });
    const embeds = (submitted.data as { embeds: Array<{ fields: Array<{ name: string; value: string }> }> }).embeds;
    const noteField = embeds[0].fields.find((f) => f.name === "Note")?.value ?? "";
    expect(noteField).toBe(escapeDiscordMarkdown("CSE [click](https://evil.test)"));
    expect(noteField).not.toContain("[click](https://evil.test)");
    const rows = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ regno: "25BES7083", note: "CSE [click](https://evil.test)", status: "pending" });
  });

  it("handles inline Approve and Deny flows, sends DMs, syncs stale clicks, and resists request squatting", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: REQ_CH_1 });

    // Squatter files a request for 25BCE8409 first — real student can still submit their own request.
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT2_ID,
        username: "squatter",
        options: [{ type: 3, name: "regno", value: "25BCE8409" }],
      }),
    );
    const realReq = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          username: "alice",
          options: [
            { type: 3, name: "regno", value: "25BCE8409" },
            { type: 3, name: "note", value: "hostel block 2" },
          ],
        }),
      ),
    );
    expect((realReq.data as { embeds: unknown[] }).embeds).toHaveLength(1);
    const allReqs = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    const req1 = allReqs.find((r) => r.discordUserId === STUDENT_ID)!;
    const squatterReq = allReqs.find((r) => r.discordUserId === STUDENT2_ID)!;

    // Admin approves real student -> UPDATE_MESSAGE (type 7), green embed, no buttons, AND schedules DM.
    const approved = await json(await send(buttonInteraction({ customId: `inv:approve:${req1._id}` })));
    expect(approved).toMatchObject({
      type: 7,
      data: {
        components: [],
        allowed_mentions: { parse: [], users: [STUDENT_ID] },
        embeds: [{ title: "Invite Approved", color: DISCORD_COLOR.approved }],
      },
    });
    expect((approved.data as { content: string }).content).toContain(`<@${STUDENT_ID}>`);
    await drain(t);
    // Inline approval sends a DM to the approved student (since edits don't ping), and does NOT DM the squatter.
    expect(calls.some((c) => c.path === "/api/v10/users/@me/channels" && c.body?.recipient_id === STUDENT_ID)).toBe(true);
    expect(calls.some((c) => c.path === "/api/v10/users/@me/channels" && c.body?.recipient_id === STUDENT2_ID)).toBe(false);
    // Squatter's competing request was automatically closed as denied.
    expect((await t.run((ctx) => ctx.db.get(squatterReq._id)))?.status).toBe("denied");

    // Invite row created with discord attribution + student note.
    const invites = await t.run((ctx) => ctx.db.query("invites").collect());
    expect(invites).toHaveLength(1);
    expect(invites[0]).toMatchObject({
      regno: "25BCE8409",
      note: `discord:alice (${STUDENT_ID}) — hostel block 2`,
    });

    // Double-clicking Approve syncs the stale card cleanly via type 7 (strips buttons).
    const doubleClick = await json(await send(buttonInteraction({ customId: `inv:approve:${req1._id}` })));
    expect(doubleClick).toMatchObject({
      type: 7,
      data: { components: [], embeds: [{ title: "Invite Approved", color: DISCORD_COLOR.approved }] },
    });

    // Student 2 submits request -> Admin denies -> red embed, no buttons, NOT invited, DM sent.
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT2_ID,
        username: "bob",
        options: [{ type: 3, name: "regno", value: "21PHD7001" }],
      }),
    );
    const req2 = (await t.run((ctx) => ctx.db.query("inviteRequests").collect())).find((r) => r.regno === "21PHD7001")!;
    const denied = await json(await send(buttonInteraction({ customId: `inv:deny:${req2._id}` })));
    expect(denied).toMatchObject({
      type: 7,
      data: {
        components: [],
        embeds: [{ title: "Invite Denied", color: DISCORD_COLOR.denied }],
      },
    });
    await drain(t);
    expect(calls.some((c) => c.path === "/api/v10/users/@me/channels" && c.body?.recipient_id === STUDENT2_ID)).toBe(true);
    const allInvites = await t.run((ctx) => ctx.db.query("invites").collect());
    expect(allInvites.map((i) => i.regno)).toEqual(["25BCE8409"]);
  });

  it("handles async private review forwarding, rollback on HTTP error, retention on timeout, and decision DMs", async () => {
    const { t, send } = await setupDiscord();
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: REQ_CH_1 });

    // Configure separate review channel via `/invite review-channel`.
    const setReview = await json(
      await send(
        cmdInteraction({
          name: "invite",
          options: [{ type: 1, name: "review-channel", options: [{ type: 7, name: "channel", value: REVIEW_CH }] }],
        }),
      ),
    );
    expect((setReview.data as { content: string }).content).toContain(`<#${REVIEW_CH}>`);

    // Rollback on definite HTTP 403 while async `postReviewCard` runs.
    const errCalls = mockDiscordApi((path) =>
      path === `/api/v10/channels/${REVIEW_CH}/messages`
        ? Response.json({ message: "Missing Access" }, { status: 403 })
        : undefined,
    );
    const failedReq = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          username: "alice",
          options: [{ type: 3, name: "regno", value: "25BCE8409" }],
        }),
      ),
    );
    expect(failedReq).toMatchObject({ type: 4, data: { flags: 64 } });
    await drain(t);
    expect(await t.run((ctx) => ctx.db.query("inviteRequests").collect())).toHaveLength(0);
    expect(errCalls.some((c) => c.path === "/api/v10/users/@me/channels" && c.body?.recipient_id === STUDENT_ID)).toBe(true);

    // Timeout during `postReviewCard` keeps the pending row so any card Discord posted remains valid.
    mockDiscordApi((path) => {
      if (path === `/api/v10/channels/${REVIEW_CH}/messages`) {
        const err = new Error("timed out");
        err.name = "TimeoutError";
        throw err;
      }
      return undefined;
    });
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT2_ID,
        username: "bob",
        options: [{ type: 3, name: "regno", value: "25BCE9998" }],
      }),
    );
    await drain(t);
    const keptAfterTimeout = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    expect(keptAfterTimeout).toHaveLength(1);
    await t.run((ctx) => ctx.db.delete(keptAfterTimeout[0]._id));

    // Normal review-channel submission replies immediately, then scheduled `postReviewCard` posts card + stores reviewMessageId.
    const calls = mockDiscordApi();
    const submitted = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          username: "alice",
          options: [{ type: 3, name: "regno", value: "25BCE8409" }],
        }),
      ),
    );
    expect(submitted).toMatchObject({ type: 4, data: { flags: 64 } });
    await drain(t);
    expect(calls).toHaveLength(1);
    expect(calls[0].path).toBe(`/api/v10/channels/${REVIEW_CH}/messages`);
    const [req1] = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    expect(req1.reviewMessageId).toBe("910000000000000001");

    // Admin approves in REVIEW_CH -> updates review card AND scheduled notifyDecision DMs student (never posts in REQ_CH_1).
    const approved = await json(
      await send(buttonInteraction({ customId: `inv:approve:${req1._id}`, channelId: REVIEW_CH })),
    );
    expect(approved).toMatchObject({ type: 7, data: { components: [] } });
    await drain(t);
    expect(calls.some((c) => c.path === `/api/v10/channels/${REQ_CH_1}/messages`)).toBe(false);
    expect(calls.some((c) => c.path === "/api/v10/users/@me/channels" && c.body?.recipient_id === STUDENT_ID)).toBe(true);
    expect(
      calls.some(
        (c) =>
          c.path === "/api/v10/channels/900000000000000001/messages" &&
          String(c.body?.content).includes("25BCE8409") &&
          String(c.body?.content).includes("approved"),
      ),
    ).toBe(true);

    // Second request denied in REVIEW_CH -> scheduled notifyDecision opens DM and sends notice gracefully.
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT2_ID,
        username: "bob",
        options: [{ type: 3, name: "regno", value: "22MIS7223" }],
      }),
    );
    await drain(t);
    const req2 = (await t.run((ctx) => ctx.db.query("inviteRequests").collect())).find((r) => r.regno === "22MIS7223")!;
    await send(buttonInteraction({ customId: `inv:deny:${req2._id}`, channelId: REVIEW_CH }));
    await drain(t);
    expect(calls.some((c) => c.path === "/api/v10/users/@me/channels" && c.body?.recipient_id === STUDENT2_ID)).toBe(true);

    // Clearing review channel returns to inline mode.
    await send(
      cmdInteraction({
        name: "invite",
        options: [{ type: 1, name: "review-channel", options: [{ type: 5, name: "clear", value: true }] }],
      }),
    );
    const cfg = await t.query(internal.discord.getConfig, { guildId: GUILD_ID });
    expect(cfg.reviewChannelId).toBeNull();
  });
});

describe("Discord admin commands, validation, pending cap, and rate limiting", () => {
  it("runs /invite allow, revoke, check, mode, link, status, and pending end to end", async () => {
    const { t, send } = await setupDiscord();
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: REQ_CH_1 });

    // Create a pending request first so `/invite pending`, `/invite check`, and `/invite allow` auto-approve can be verified.
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT_ID,
        username: "alice",
        options: [{ type: 3, name: "regno", value: "25BCE8409" }],
      }),
    );

    const pendingRes = await json(
      await send(cmdInteraction({ name: "invite", options: [{ type: 1, name: "pending" }] })),
    );
    expect((pendingRes.data as { content: string }).content).toContain("25BCE8409");

    const checkBefore = await json(
      await send(
        cmdInteraction({
          name: "invite",
          options: [{ type: 1, name: "check", options: [{ type: 3, name: "regno", value: "25bce8409" }] }],
        }),
      ),
    );
    expect((checkBefore.data as { content: string }).content).toContain("Invited: No");
    expect((checkBefore.data as { content: string }).content).toContain("Pending request:");

    // `/invite allow` accepts comma/space-separated regnos and auto-approves the pending request.
    const allowRes = await json(
      await send(
        cmdInteraction({
          name: "invite",
          options: [
            {
              type: 1,
              name: "allow",
              options: [
                { type: 3, name: "regnos", value: "25bce8409, 22BCE0001" },
                { type: 3, name: "note", value: "manual batch" },
              ],
            },
          ],
        }),
      ),
    );
    expect((allowRes.data as { content: string }).content).toContain("25BCE8409");
    expect((allowRes.data as { content: string }).content).toContain("22BCE0001");
    expect((allowRes.data as { content: string }).content).toContain("Auto-approved 1 pending");
    expect((await t.run((ctx) => ctx.db.query("inviteRequests").first()))?.status).toBe("approved");

    // Link a phone on 22BCE0001 and verify `/invite revoke` removes invite + unlinks phone.
    await prove(t, await phone(1), "22BCE0001");
    const checkAcct = await json(
      await send(
        cmdInteraction({
          name: "invite",
          options: [{ type: 1, name: "check", options: [{ type: 3, name: "regno", value: "22BCE0001" }] }],
        }),
      ),
    );
    expect((checkAcct.data as { content: string }).content).toContain("Account exists: Yes");

    const revokeRes = await json(
      await send(
        cmdInteraction({
          name: "invite",
          options: [{ type: 1, name: "revoke", options: [{ type: 3, name: "regno", value: "22BCE0001" }] }],
        }),
      ),
    );
    expect((revokeRes.data as { content: string }).content).toContain("Removed `22BCE0001`");
    expect((revokeRes.data as { content: string }).content).toContain("Unlinked 1 phone");

    // `/invite link` sets, rejects invalid URLs, views, and clears.
    const badLink = await json(
      await send(
        cmdInteraction({
          name: "invite",
          options: [{ type: 1, name: "link", options: [{ type: 3, name: "url", value: "http://evil.test/x" }] }],
        }),
      ),
    );
    expect((badLink.data as { content: string }).content).toContain("Discord link must be");

    await send(
      cmdInteraction({
        name: "invite",
        options: [{ type: 1, name: "link", options: [{ type: 3, name: "url", value: "https://discord.gg/vitapmate" }] }],
      }),
    );

    // `/invite mode` enables with message, preserves message when toggling without message, and clears with clear_message.
    await send(
      cmdInteraction({
        name: "invite",
        options: [
          {
            type: 1,
            name: "mode",
            options: [
              { type: 5, name: "enabled", value: true },
              { type: 3, name: "message", value: "Beta invites via Discord" },
            ],
          },
        ],
      }),
    );
    expect(await t.query(api.access.check, {})).toEqual({
      inviteOnly: true,
      allowed: false,
      message: "Beta invites via Discord",
      discordUrl: "https://discord.gg/vitapmate",
      serverInviteOnly: true,
      serverAllowed: false,
      serverMessage: "Beta invites via Discord",
      flags: { invite_only: true },
    });

    // Toggling without `message` preserves the existing message.
    await send(
      cmdInteraction({
        name: "invite",
        options: [{ type: 1, name: "mode", options: [{ type: 5, name: "enabled", value: true }] }],
      }),
    );
    expect((await t.query(api.access.check, {})).message).toBe("Beta invites via Discord");

    // `/invite status` reports all fields accurately.
    const statusRes = await json(
      await send(cmdInteraction({ name: "invite", options: [{ type: 1, name: "status" }] })),
    );
    const statusText = (statusRes.data as { content: string }).content;
    expect(statusText).toContain("Invite-only: **ON**");
    expect(statusText).toContain("https://discord.gg/vitapmate");
    expect(statusText).toContain("Invited students: **1**");
    expect(statusText).toContain("Pending requests: **0**");

    // Clear message and clear link.
    await send(
      cmdInteraction({
        name: "invite",
        options: [
          {
            type: 1,
            name: "mode",
            options: [
              { type: 5, name: "enabled", value: true },
              { type: 5, name: "clear_message", value: true },
            ],
          },
        ],
      }),
    );
    await send(
      cmdInteraction({
        name: "invite",
        options: [{ type: 1, name: "link", options: [{ type: 5, name: "clear", value: true }] }],
      }),
    );
    expect(await t.query(api.access.check, {})).toEqual({
      inviteOnly: true,
      allowed: false,
      message: null,
      discordUrl: null,
      serverInviteOnly: true,
      serverAllowed: false,
      serverMessage: null,
      flags: { invite_only: true },
    });
  });

  it("syncs review cards and DMs students on /invite allow and /invite revoke, and caps long replies <= 2000 chars", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: REQ_CH_1 });
    await t.mutation(internal.discord.setReviewChannel, { guildId: GUILD_ID, channelId: REVIEW_CH });

    // Submit two requests in review mode so both get posted review cards with reviewMessageId.
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT_ID,
        username: "alice",
        options: [{ type: 3, name: "regno", value: "25BCE8409" }],
      }),
    );
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT2_ID,
        username: "bob",
        options: [{ type: 3, name: "regno", value: "22MIS7223" }],
      }),
    );
    await drain(t);
    const [reqA, reqB] = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    expect(reqA.reviewMessageId).toBeTruthy();
    expect(reqB.reviewMessageId).toBeTruthy();

    // `/invite allow` auto-approves reqA, updates its review card via PATCH, and DMs alice.
    await send(
      cmdInteraction({
        name: "invite",
        options: [{ type: 1, name: "allow", options: [{ type: 3, name: "regnos", value: "25BCE8409" }] }],
      }),
    );
    await drain(t);
    expect(
      calls.some(
        (c) =>
          c.method === "PATCH" &&
          c.path === `/api/v10/channels/${REVIEW_CH}/messages/${reqA.reviewMessageId}` &&
          Array.isArray(c.body?.components) &&
          (c.body?.components as unknown[]).length === 0,
      ),
    ).toBe(true);
    expect(calls.some((c) => c.path === "/api/v10/users/@me/channels" && c.body?.recipient_id === STUDENT_ID)).toBe(true);

    // `/invite revoke` denies pending reqB, updates its review card via PATCH, and DMs bob.
    const revokePending = await json(
      await send(
        cmdInteraction({
          name: "invite",
          options: [{ type: 1, name: "revoke", options: [{ type: 3, name: "regno", value: "22MIS7223" }] }],
        }),
      ),
    );
    expect((revokePending.data as { content: string }).content).toContain("Denied 1 pending");
    await drain(t);
    expect((await t.run((ctx) => ctx.db.get(reqB._id)))?.status).toBe("denied");
    expect(
      calls.some(
        (c) =>
          c.method === "PATCH" &&
          c.path === `/api/v10/channels/${REVIEW_CH}/messages/${reqB.reviewMessageId}`,
      ),
    ).toBe(true);
    expect(calls.some((c) => c.path === "/api/v10/users/@me/channels" && c.body?.recipient_id === STUDENT2_ID)).toBe(true);

    // Large `/invite allow` (200 regnos) commits all and stays strictly <= 2000 characters.
    const batch = Array.from({ length: 200 }, (_, i) => `25BCE${String(1000 + i).padStart(4, "0")}`).join(", ");
    const bigAllow = await json(
      await send(
        cmdInteraction({
          name: "invite",
          options: [{ type: 1, name: "allow", options: [{ type: 3, name: "regnos", value: batch }] }],
        }),
      ),
    );
    const bigContent = (bigAllow.data as { content: string }).content;
    expect(bigContent.length).toBeLessThanOrEqual(2000);
    expect(bigContent).toContain("Invited (200)");
  });

  it("assigns DISCORD_INVITED_ROLE_ID on approval and removes it on revoke", async () => {
    const { t, send } = await setupDiscord();
    vi.stubEnv("DISCORD_INVITED_ROLE_ID", INVITED_ROLE_ID);
    const calls = mockDiscordApi();
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: REQ_CH_1 });

    // Submit & approve via button -> PUT invited role.
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT_ID,
        username: "alice",
        options: [{ type: 3, name: "regno", value: "25BCE8409" }],
      }),
    );
    const [req1] = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    await send(buttonInteraction({ customId: `inv:approve:${req1._id}` }));
    await drain(t);
    expect(
      calls.some(
        (c) =>
          c.method === "PUT" &&
          c.path === `/api/v10/guilds/${GUILD_ID}/members/${STUDENT_ID}/roles/${INVITED_ROLE_ID}`,
      ),
    ).toBe(true);

    // Revoke -> DELETE invited role.
    await send(
      cmdInteraction({
        name: "invite",
        options: [{ type: 1, name: "revoke", options: [{ type: 3, name: "regno", value: "25BCE8409" }] }],
      }),
    );
    await drain(t);
    expect(
      calls.some(
        (c) =>
          c.method === "DELETE" &&
          c.path === `/api/v10/guilds/${GUILD_ID}/members/${STUDENT_ID}/roles/${INVITED_ROLE_ID}`,
      ),
    ).toBe(true);
  });

  it("enforces invalid regno, duplicate pending, already invited, pending cap (2), and hourly rate limit (5)", async () => {
    const { t, send } = await setupDiscord();
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: REQ_CH_1 });
    await t.mutation(internal.access.allow, { regnos: ["22BCE0001"] });

    const req = (regno: string, userId = STUDENT_ID) =>
      send(
        cmdInteraction({
          name: "request",
          userId,
          username: "student",
          options: [{ type: 3, name: "regno", value: regno }],
        }),
      );

    // Invalid regno rejected before consuming rate limit.
    const bad = await json(await req("hello"));
    expect(bad).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((bad.data as { content: string }).content).toContain("valid VIT-AP registration number");

    // Already invited & demo short-circuit (using a separate user so STUDENT_ID's 5-token bucket stays full).
    const alreadyInv = await json(await req("22bce0001", STUDENT2_ID));
    expect(alreadyInv).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((alreadyInv.data as { content: string }).content).toContain("already on the invite list");

    const demoReq = await json(await req("DEMO2026", STUDENT2_ID));
    expect(demoReq).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((demoReq.data as { content: string }).content).toContain("already on the invite list");

    // First request succeeds; duplicate pending by the SAME user is rejected.
    expect((await json(await req("25BCE1001"))).type).toBe(4);
    const dupSameUser = await json(await req("25BCE1001"));
    expect(dupSameUser).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((dupSameUser.data as { content: string }).content).toContain("already have a pending invite request");

    // Second pending request for STUDENT_ID succeeds; third hits max 2 pending cap.
    expect((await json(await req("25BCE1002"))).type).toBe(4);
    const thirdPending = await json(await req("25BCE1003"));
    expect(thirdPending).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((thirdPending.data as { content: string }).content).toContain("already have 2 pending");

    // Deny the 2 pending requests so we can verify the 5/hour rate limit (4 tokens already used above).
    const denyAllPending = async () => {
      const pending = await t.run(async (ctx) =>
        (await ctx.db.query("inviteRequests").collect()).filter((r) => r.status === "pending"),
      );
      for (const row of pending) {
        await t.mutation(internal.discord.decideRequest, {
          requestId: String(row._id),
          decision: "denied",
          decidedBy: ADMIN_ID,
        });
      }
    };
    await denyAllPending();

    // 5th attempt in the hour succeeds; 6th hits the rate limit (including rejected probes!).
    expect(((await json(await req("25BCE1003"))).data as { embeds?: unknown[] }).embeds).toHaveLength(1);
    await denyAllPending();
    const limited = await json(await req("22BCE0001"));
    expect(limited).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((limited.data as { content: string }).content).toContain("too many requests");

    // After an hour, bucket refills and succeeds again.
    advance(3600);
    expect(((await json(await req("25BCE1006"))).data as { embeds?: unknown[] }).embeds).toHaveLength(1);
  });
});

describe("Discord auto-accept invites (time and/or count limits)", () => {
  const autoAcceptCmd = (options: Array<{ type: number; name: string; value: unknown }>, userId = ADMIN_ID) =>
    cmdInteraction({
      name: "invite",
      userId,
      options: [{ type: 1, name: "auto-accept", ...(options.length > 0 ? { options } : {}) }],
    });

  it("supports /invite auto-accept status, unlimited, duration, count, combined limits, and admin guard", async () => {
    const { t, send } = await setupDiscord();
    vi.stubEnv("DISCORD_INVITED_ROLE_ID", INVITED_ROLE_ID);
    const calls = mockDiscordApi();
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: REQ_CH_1 });

    // Non-admin is refused with no writes.
    const nonAdmin = await json(await send(autoAcceptCmd([{ type: 5, name: "enabled", value: true }], STUDENT_ID)));
    expect(nonAdmin).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((nonAdmin.data as { content: string }).content).toContain("Only the bot owner");

    // View status when unset -> OFF.
    const initial = await json(await send(autoAcceptCmd([])));
    expect((initial.data as { content: string }).content).toContain("**OFF**");

    // Validation rejects bad duration or count without enabling.
    const badDur = await json(await send(autoAcceptCmd([{ type: 3, name: "duration", value: "91d" }])));
    expect((badDur.data as { content: string }).content).toContain("Expiry must be");
    const badCount = await json(await send(autoAcceptCmd([{ type: 4, name: "count", value: 0 }])));
    expect((badCount.data as { content: string }).content).toContain("Count must be");
    expect((await t.query(internal.discord.getConfig, { guildId: GUILD_ID })).autoAccept.active).toBe(false);

    // Unlimited auto-accept via `enabled: true`: inline request immediately approves, grants invite + role.
    const onReply = await json(await send(autoAcceptCmd([{ type: 5, name: "enabled", value: true }])));
    expect((onReply.data as { content: string }).content).toContain("**ON** (no limit)");

    const inlineRes = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          username: "alice",
          options: [
            { type: 3, name: "regno", value: "25BCE8409" },
            { type: 3, name: "note", value: "from freshers" },
          ],
        }),
      ),
    );
    expect(inlineRes.type).toBe(4);
    const inlineData = inlineRes.data as {
      content: string;
      embeds: Array<{ title: string; color: number; fields: Array<{ name: string; value: string }> }>;
      components: unknown[];
    };
    expect(inlineData.content).toContain(`<@${STUDENT_ID}>`);
    expect(inlineData.content).toContain("approved");
    expect(inlineData.embeds[0].title).toBe("Invite Approved");
    expect(inlineData.embeds[0].color).toBe(DISCORD_COLOR.approved);
    expect(inlineData.embeds[0].fields).toContainEqual({ name: "Reviewed By", value: "Auto-accept", inline: true });
    expect(inlineData.components).toEqual([]);

    const invite = await t.run(async (ctx) =>
      (await ctx.db.query("invites").collect()).find((r) => r.regno === "25BCE8409") ?? null,
    );
    expect(invite?.note).toContain("[auto]");
    const reqRow = await t.run((ctx) => ctx.db.query("inviteRequests").first());
    expect(reqRow).toMatchObject({ regno: "25BCE8409", status: "approved", decidedBy: "auto" });

    await drain(t);
    expect(
      calls.some(
        (c) =>
          c.method === "PUT" &&
          c.path === `/api/v10/guilds/${GUILD_ID}/members/${STUDENT_ID}/roles/${INVITED_ROLE_ID}`,
      ),
    ).toBe(true);

    // Turn OFF explicitly -> next request goes to manual review.
    const offReply = await json(await send(autoAcceptCmd([{ type: 5, name: "enabled", value: false }])));
    expect((offReply.data as { content: string }).content).toContain("**OFF**");

    const manualRes = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT2_ID,
          username: "bob",
          options: [{ type: 3, name: "regno", value: "22MIS7223" }],
        }),
      ),
    );
    expect((manualRes.data as { embeds: Array<{ title: string }> }).embeds[0].title).toBe("Invite Request");
    expect(
      await t.run(async (ctx) =>
        (await ctx.db.query("invites").collect()).find((r) => r.regno === "22MIS7223") ?? null,
      ),
    ).toBeNull();
  });

  it("enforces count cap (ignoring rejected requests) and posts audit card in review-channel mode", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: REQ_CH_1 });
    await t.mutation(internal.discord.setReviewChannel, { guildId: GUILD_ID, channelId: REVIEW_CH });

    // Submit a pending request BEFORE auto-accept is enabled so we test upgrading it cleanly too.
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT_ID,
        username: "alice",
        options: [{ type: 3, name: "regno", value: "25BCE1001" }],
      }),
    );
    await drain(t);
    const [pendingReq] = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    expect(pendingReq.status).toBe("pending");
    expect(pendingReq.reviewMessageId).toBeTruthy();

    // Passing only `count: 2` implicitly enables auto-accept for 2 requests.
    const enabledRes = await json(await send(autoAcceptCmd([{ type: 4, name: "count", value: 2 }])));
    expect((enabledRes.data as { content: string }).content).toContain("**ON** (2/2 left)");

    // Invalid regno and already-invited DEMO2026 do NOT consume count.
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT2_ID,
        username: "bob",
        options: [{ type: 3, name: "regno", value: "not-valid" }],
      }),
    );
    await send(
      cmdInteraction({
        name: "request",
        userId: STUDENT2_ID,
        username: "bob",
        options: [{ type: 3, name: "regno", value: "DEMO2026" }],
      }),
    );
    expect((await t.query(internal.discord.getConfig, { guildId: GUILD_ID })).autoAccept).toEqual({
      active: true,
      expiresAt: null,
      remaining: 2,
      limit: 2,
    });

    calls.length = 0;

    // 1st auto-accept: alice re-submits her pending regno -> upgrades existing row + PATCHes review card.
    const first = await json(
      await send(modalInteraction({ regno: "25BCE1001", userId: STUDENT_ID, username: "alice" })),
    );
    expect(first).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((first.data as { content: string }).content).toContain("approved");
    await drain(t);
    expect((await t.run((ctx) => ctx.db.get(pendingReq._id)))?.status).toBe("approved");
    expect(
      calls.some(
        (c) =>
          c.method === "PATCH" &&
          c.path === `/api/v10/channels/${REVIEW_CH}/messages/${pendingReq.reviewMessageId}`,
      ),
    ).toBe(true);
    expect((await t.query(internal.discord.getConfig, { guildId: GUILD_ID })).autoAccept.remaining).toBe(1);

    // `/invite status` shows remaining count.
    const statusMid = await json(await send(cmdInteraction({ name: "invite", options: [{ type: 1, name: "status" }] })));
    expect((statusMid.data as { content: string }).content).toContain("Auto-accept: **ON** (1/2 left)");

    // 2nd auto-accept: bob submits a fresh regno -> approved ephemerally + green audit card posted to REVIEW_CH.
    calls.length = 0;
    const second = await json(
      await send(modalInteraction({ regno: "25BCE1002", userId: STUDENT2_ID, username: "bob" })),
    );
    expect(second).toMatchObject({ type: 4, data: { flags: 64 } });
    expect((second.data as { content: string }).content).toContain("approved");
    await drain(t);
    const auditPost = calls.find((c) => c.method === "POST" && c.path === `/api/v10/channels/${REVIEW_CH}/messages`);
    expect(auditPost).toBeDefined();
    expect((auditPost?.body?.embeds as Array<{ title: string }>)[0].title).toBe("Invite Approved");
    expect(auditPost?.body?.components).toEqual([]);

    // Cap exhausted -> auto-accept is now OFF.
    expect((await t.query(internal.discord.getConfig, { guildId: GUILD_ID })).autoAccept.active).toBe(false);

    // 3rd request falls back to manual review (pending).
    const third = await json(
      await send(modalInteraction({ regno: "25BCE1003", userId: STUDENT2_ID, username: "bob" })),
    );
    expect((third.data as { content: string }).content).toContain("submitted for review");
    expect(
      await t.run(async (ctx) =>
        (await ctx.db.query("invites").collect()).find((r) => r.regno === "25BCE1003") ?? null,
      ),
    ).toBeNull();
  });

  it("expires auto-accept after duration elapses (and supports combining duration + count)", async () => {
    const { t, send } = await setupDiscord();
    mockDiscordApi();
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: REQ_CH_1 });

    // Enable with both 30m duration and count 5.
    const enabled = await json(
      await send(
        autoAcceptCmd([
          { type: 3, name: "duration", value: "30m" },
          { type: 4, name: "count", value: 5 },
        ]),
      ),
    );
    expect((enabled.data as { content: string }).content).toContain(`**ON** (5/5 left · ends <t:${T0 + 1800}:R>)`);

    // Request before expiry succeeds immediately.
    advance(1799);
    const beforeExpiry = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT_ID,
          username: "alice",
          options: [{ type: 3, name: "regno", value: "25BCE2001" }],
        }),
      ),
    );
    expect((beforeExpiry.data as { embeds: Array<{ title: string }> }).embeds[0].title).toBe("Invite Approved");

    // Once expiresAt is reached, status immediately reports OFF and next request goes to manual review.
    advance(1);
    expect((await t.query(internal.discord.getConfig, { guildId: GUILD_ID })).autoAccept.active).toBe(false);
    const statusAfter = await json(await send(autoAcceptCmd([])));
    expect((statusAfter.data as { content: string }).content).toContain("**OFF**");

    const afterExpiry = await json(
      await send(
        cmdInteraction({
          name: "request",
          userId: STUDENT2_ID,
          username: "bob",
          options: [{ type: 3, name: "regno", value: "25BCE2002" }],
        }),
      ),
    );
    expect((afterExpiry.data as { embeds: Array<{ title: string }> }).embeds[0].title).toBe("Invite Request");
    const stored = await t.run(async (ctx) =>
      (await ctx.db.query("discordConfig").collect()).find((r) => r.guildId === GUILD_ID) ?? null,
    );
    expect(stored?.autoAccept?.enabled).toBe(false);
  });
});
