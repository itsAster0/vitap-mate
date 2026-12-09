// Public client config: `config:status` defaults, kill-switches, notices and version policy with
// their validation, `GET /v1/config` with ETag/304 and CORS, and the Discord Control Panel
// (`/control`, every `ctl:*` button, select and modal, admin-only, panel refresh).

import { afterEach, describe, expect, it, vi } from "vitest";
import { T0, advance, setup, type T } from "../test/kit";
import { api, internal } from "./_generated/api";
import { DEFAULT_PLAY_URL, DEFAULT_SIDELOAD_URL, KNOWN_PAGE_SCOPES } from "./lib/clientConfig";
import { bytesToHex } from "./lib/crypto";
import { parseExpiry, parseOptionalCount, resolveAutoAccept } from "./lib/discordControl";

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

const GUILD_ID = "111111111111111111";
const ADMIN_ID = "222222222222222222";
const OTHER_ID = "333333333333333333";
const CONTROL_CH = "555555555555555555";
const PANEL_MSG = "910000000000000001";

const EMPTY = {
  schema: 1,
  updatedAt: 0,
  versionPolicy: {
    minBuild: null,
    latestBuild: null,
    latestVersion: null,
    allowOfflineRead: true,
    playUrl: DEFAULT_PLAY_URL,
    sideloadUrl: DEFAULT_SIDELOAD_URL,
    noticeId: null,
    note: null,
  },
  killSwitches: [],
  notices: [],
};

async function expectBadRequest(p: Promise<unknown>, fragment: string) {
  const e = (await p.then(
    () => null,
    (err: unknown) => err,
  )) as { data?: { code?: string; error?: string } } | null;
  expect(e, `expected bad_request containing "${fragment}"`).not.toBeNull();
  expect(e?.data?.code).toBe("bad_request");
  expect(e?.data?.error).toContain(fragment);
}

const status = (t: T) => t.query(api.config.status, {});

describe("config:status and the admin mutations", () => {
  it("answers defaults with nothing set", async () => {
    const t = await setup();
    expect(await status(t)).toEqual(EMPTY);
    expect(await t.query(internal.config.adminSnapshot, {})).toEqual(EMPTY);
  });

  it("sets, replaces, sorts, expires and clears kill-switches", async () => {
    const t = await setup();
    await t.mutation(internal.config.setKillSwitch, { scope: "vtop_login", title: " Login down ", message: "VTOP changed its login.", belowBuild: 3002607 });
    advance(5);
    await t.mutation(internal.config.setKillSwitch, { scope: " Page:Attendance ", expiresAt: T0 + 3600 });
    let s = await status(t);
    expect(s.updatedAt).toBe(T0 + 5);
    expect(s.killSwitches).toEqual([
      { scope: "page:attendance", belowBuild: null, title: null, message: null, noticeId: null, expiresAt: T0 + 3600 },
      { scope: "vtop_login", belowBuild: 3002607, title: "Login down", message: "VTOP changed its login.", noticeId: null, expiresAt: null },
    ]);

    // Setting again replaces every field.
    await t.mutation(internal.config.setKillSwitch, { scope: "vtop_login", noticeId: "login-outage" });
    s = await status(t);
    expect(s.killSwitches[1]).toEqual({ scope: "vtop_login", belowBuild: null, title: null, message: null, noticeId: "login-outage", expiresAt: null });

    // Expired switches drop out.
    advance(3600);
    expect((await status(t)).killSwitches.map((k) => k.scope)).toEqual(["vtop_login"]);

    advance(10);
    expect(await t.mutation(internal.config.clearKillSwitch, { scope: "vtop_login" })).toEqual({ cleared: true });
    expect(await t.mutation(internal.config.clearKillSwitch, { scope: "vtop_login" })).toEqual({ cleared: false });
    expect(await t.mutation(internal.config.clearKillSwitch, { scope: "vtop_writes" })).toEqual({ cleared: false });
    s = await status(t);
    expect(s.killSwitches).toEqual([]);
    // Clearing still moves updatedAt.
    expect(s.updatedAt).toBe(T0 + 3615);
  });

  it("creates notices, bumps revisions, orders and removes them", async () => {
    const t = await setup();
    const first = await t.mutation(internal.config.upsertNotice, {
      noticeId: "login-outage",
      severity: "danger",
      title: "Login is down",
      shortMessage: "VTOP changed its login page.",
      belowBuild: 3002607,
      minBuild: 3002000,
      channels: ["sideload", "play"],
      dismissible: false,
      actionLabel: "Update",
      actionUrl: "https://play.google.com/store/apps/details?id=com.vitap_pal.app",
      affectedScopes: ["vtop_login", "VTOP_LOGIN", "page:attendance"],
      expiresAt: T0 + 86400,
    });
    expect(first).toEqual({
      id: "login-outage",
      revision: 1,
      severity: "danger",
      title: "Login is down",
      shortMessage: "VTOP changed its login page.",
      body: "VTOP changed its login page.",
      belowBuild: 3002607,
      minBuild: 3002000,
      channels: ["play", "sideload"],
      dismissible: false,
      actionLabel: "Update",
      actionUrl: "https://play.google.com/store/apps/details?id=com.vitap_pal.app",
      affectedScopes: ["page:attendance", "vtop_login"],
      expiresAt: T0 + 86400,
      updatedAt: T0,
    });
    advance(10);
    const generated = await t.mutation(internal.config.upsertNotice, { severity: "info", title: "Exam week!", shortMessage: "Good luck.", body: "Longer body." });
    expect(generated.id).toBe(`exam-week-${(T0 + 10).toString(36)}`);
    expect(generated.channels).toBeNull();
    expect(generated.dismissible).toBe(true);

    let s = await status(t);
    expect(s.notices.map((n) => n.id)).toEqual([generated.id, "login-outage"]);
    expect(s.notices[1]).toEqual(first);

    advance(10);
    const second = await t.mutation(internal.config.upsertNotice, { noticeId: "login-outage", severity: "warning", title: "Login is slow", shortMessage: "Fixed soon." });
    expect(second.revision).toBe(2);
    expect(second.belowBuild).toBeNull();
    s = await status(t);
    expect(s.notices.map((n) => [n.id, n.revision])).toEqual([
      ["login-outage", 2],
      [generated.id, 1],
    ]);

    advance(10);
    expect(await t.mutation(internal.config.removeNotice, { noticeId: "login-outage" })).toEqual({ removed: true });
    expect(await t.mutation(internal.config.removeNotice, { noticeId: "login-outage" })).toEqual({ removed: false });
    s = await status(t);
    expect(s.notices.map((n) => n.id)).toEqual([generated.id]);
    expect(s.updatedAt).toBe(T0 + 30);

    // Re-posting a removed notice keeps counting revisions.
    expect((await t.mutation(internal.config.upsertNotice, { noticeId: "login-outage", severity: "info", title: "Back", shortMessage: "Back." })).revision).toBe(3);

    // Same-id equal updatedAt sorts by id.
    advance(10);
    await t.mutation(internal.config.upsertNotice, { noticeId: "b", severity: "info", title: "B", shortMessage: "B" });
    await t.mutation(internal.config.upsertNotice, { noticeId: "a", severity: "info", title: "A", shortMessage: "A" });
    expect((await status(t)).notices.slice(0, 2).map((n) => n.id)).toEqual(["a", "b"]);

    // Expired notices drop out.
    advance(86400);
    expect((await status(t)).notices.some((n) => n.expiresAt !== null)).toBe(false);
  });

  it("updates and clears the version policy", async () => {
    const t = await setup();
    const set = await t.mutation(internal.config.setVersionPolicy, {
      minBuild: 3002500,
      latestBuild: 3002607,
      latestVersion: "3.2.6",
      allowOfflineRead: false,
      sideloadUrl: "https://example.com/vitapmate.apk",
      noticeId: "please-update",
      note: "Old builds break on the new login.",
    });
    expect(set).toEqual({
      minBuild: 3002500,
      latestBuild: 3002607,
      latestVersion: "3.2.6",
      allowOfflineRead: false,
      playUrl: DEFAULT_PLAY_URL,
      sideloadUrl: "https://example.com/vitapmate.apk",
      noticeId: "please-update",
      note: "Old builds break on the new login.",
    });
    expect((await status(t)).versionPolicy).toEqual(set);
    expect((await status(t)).updatedAt).toBe(T0);

    // Omitted fields stay; null clears (URLs back to defaults).
    advance(5);
    const cleared = await t.mutation(internal.config.setVersionPolicy, { minBuild: null, note: null, noticeId: null, sideloadUrl: null, latestVersion: null });
    expect(cleared).toEqual({ ...EMPTY.versionPolicy, latestBuild: 3002607, allowOfflineRead: false });
    expect((await status(t)).updatedAt).toBe(T0 + 5);
  });

  it("rejects bad scopes, builds, expiries, URLs and texts", async () => {
    const t = await setup();
    await expectBadRequest(t.mutation(internal.config.setKillSwitch, { scope: "vtop login" }), "scope");
    await expectBadRequest(t.mutation(internal.config.setKillSwitch, { scope: "" }), "scope");
    await expectBadRequest(t.mutation(internal.config.setKillSwitch, { scope: "x".repeat(65) }), "scope");
    await expectBadRequest(t.mutation(internal.config.setKillSwitch, { scope: "vtop_all", belowBuild: 0 }), "belowBuild");
    await expectBadRequest(t.mutation(internal.config.setKillSwitch, { scope: "vtop_all", belowBuild: 1.5 }), "belowBuild");
    await expectBadRequest(t.mutation(internal.config.setKillSwitch, { scope: "vtop_all", expiresAt: T0 }), "expiresAt");
    await expectBadRequest(t.mutation(internal.config.setKillSwitch, { scope: "vtop_all", title: "x".repeat(101) }), "title");

    const notice = { noticeId: "n", severity: "info" as const, title: "T", shortMessage: "S" };
    for (const actionUrl of ["javascript:alert(1)", "http://example.com", "https://user:pw@example.com", "not a url", "data:text/html,hi"]) {
      await expectBadRequest(t.mutation(internal.config.upsertNotice, { ...notice, actionLabel: "Open", actionUrl }), "actionUrl");
    }
    await expectBadRequest(t.mutation(internal.config.upsertNotice, { ...notice, actionLabel: "Open" }), "together");
    await expectBadRequest(t.mutation(internal.config.upsertNotice, { ...notice, title: "  " }), "title");
    await expectBadRequest(t.mutation(internal.config.upsertNotice, { ...notice, channels: [] }), "channels");
    await expectBadRequest(t.mutation(internal.config.upsertNotice, { ...notice, minBuild: 10, belowBuild: 10 }), "minBuild");
    await expectBadRequest(t.mutation(internal.config.upsertNotice, { ...notice, noticeId: "bad id!" }), "noticeId");
    await expectBadRequest(t.mutation(internal.config.upsertNotice, { ...notice, affectedScopes: ["ok", "not ok"] }), "scope");

    await expectBadRequest(t.mutation(internal.config.setVersionPolicy, { sideloadUrl: "javascript:alert(1)" }), "sideloadUrl");
    await expectBadRequest(t.mutation(internal.config.setVersionPolicy, { playUrl: "http://play.google.com" }), "playUrl");
    await expectBadRequest(t.mutation(internal.config.setVersionPolicy, { minBuild: -1 }), "minBuild");
    await expectBadRequest(t.mutation(internal.config.setVersionPolicy, { minBuild: 20, latestBuild: 10 }), "minBuild");

    expect(await status(t)).toEqual(EMPTY);
  });
});

describe("GET /v1/config", () => {
  it("serves the payload with a strong ETag, 304 on a match, a new ETag after a change, and CORS", async () => {
    const t = await setup();
    const first = await t.fetch("/v1/config", { headers: { origin: "chrome-extension://abc" } });
    expect(first.status).toBe(200);
    expect(first.headers.get("content-type")).toContain("application/json");
    expect(first.headers.get("cache-control")).toBe("public, max-age=60, must-revalidate");
    expect(first.headers.get("access-control-allow-origin")).toBe("*");
    expect(first.headers.get("access-control-expose-headers")).toBe("ETag");
    const etag = first.headers.get("etag")!;
    expect(etag).toMatch(/^"[0-9a-f]{64}"$/);
    const text = await first.text();
    expect(JSON.parse(text)).toEqual(EMPTY);
    expect(JSON.parse(text)).toEqual(await status(t));

    const again = await t.fetch("/v1/config", { headers: { "if-none-match": etag } });
    expect(again.status).toBe(304);
    expect(again.headers.get("etag")).toBe(etag);
    expect(again.headers.get("cache-control")).toBe("public, max-age=60, must-revalidate");
    expect(await again.text()).toBe("");
    expect((await t.fetch("/v1/config", { headers: { "if-none-match": `"other", W/${etag}` } })).status).toBe(304);
    expect((await t.fetch("/v1/config", { headers: { "if-none-match": '"stale"' } })).status).toBe(200);

    await t.mutation(internal.config.setKillSwitch, { scope: "vtop_all" });
    const changed = await t.fetch("/v1/config", { headers: { "if-none-match": etag } });
    expect(changed.status).toBe(200);
    expect(changed.headers.get("etag")).not.toBe(etag);
    expect(((await changed.json()) as { killSwitches: Array<{ scope: string }> }).killSwitches.map((k) => k.scope)).toEqual(["vtop_all"]);

    const preflight = await t.fetch("/v1/config", { method: "OPTIONS", headers: { origin: "https://example.com" } });
    expect(preflight.status).toBe(204);
    expect(preflight.headers.get("access-control-allow-origin")).toBe("*");
    expect(preflight.headers.get("access-control-allow-methods")).toContain("GET");
  });
});

// ---- Discord Control Panel -------------------------------------------------------------------

type Call = { path: string; method: string; body: Record<string, unknown> | null };

function mockDiscordApi(opts?: { failPost?: boolean }): Call[] {
  const calls: Call[] = [];
  vi.stubGlobal("fetch", async (input: string | URL | Request, init?: RequestInit) => {
    const url = new URL(typeof input === "string" || input instanceof URL ? input : input.url);
    const body = typeof init?.body === "string" ? (JSON.parse(init.body) as Record<string, unknown>) : null;
    const method = init?.method ?? "GET";
    calls.push({ path: url.pathname, method, body });
    if (url.pathname.includes("/messages/")) return Response.json({ id: url.pathname.split("/").pop() });
    if (url.pathname.endsWith("/messages")) return opts?.failPost ? Response.json({ message: "Missing Access" }, { status: 403 }) : Response.json({ id: PANEL_MSG });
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

async function setupDiscord(opts?: { botToken?: string }) {
  const t = await setup();
  const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
  vi.stubEnv("DISCORD_PUBLIC_KEY", bytesToHex(new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey))));
  vi.stubEnv("DISCORD_BOT_TOKEN", opts?.botToken ?? "bot-test-token");
  vi.stubEnv("DISCORD_ADMIN_USER_ID", ADMIN_ID);
  vi.stubEnv("DISCORD_GUILD_ID", GUILD_ID);
  vi.stubEnv("DISCORD_API_URL", "https://discord.test/api/v10");
  const send = async (payload: object) => {
    const raw = JSON.stringify(payload);
    const ts = String(Math.floor(Date.now() / 1000));
    const sig = bytesToHex(new Uint8Array(await crypto.subtle.sign({ name: "Ed25519" }, pair.privateKey, new TextEncoder().encode(`${ts}${raw}`))));
    const res = await t.fetch("/discord/interactions", {
      method: "POST",
      headers: { "content-type": "application/json", "x-signature-ed25519": sig, "x-signature-timestamp": ts },
      body: raw,
    });
    expect(res.status).toBe(200);
    return (await res.json()) as { type: number; data: Record<string, any> };
  };
  return { t, send };
}

const base = (type: number, userId: string, guildId = GUILD_ID) => ({
  type,
  guild_id: guildId,
  channel_id: CONTROL_CH,
  member: { user: { id: userId, username: userId === ADMIN_ID ? "owner" : "someone" } },
});
const control = (sub: string, userId = ADMIN_ID, options?: unknown[]) => ({ ...base(2, userId), data: { name: "control", options: [{ type: 1, name: sub, ...(options ? { options } : {}) }] } });
const button = (customId: string, userId = ADMIN_ID) => ({ ...base(3, userId), data: { custom_id: customId, component_type: 2 } });
const select = (customId: string, value: string, userId = ADMIN_ID) => ({ ...base(3, userId), data: { custom_id: customId, component_type: 3, values: [value] } });
const modalSubmit = (customId: string, values: Record<string, string>, userId = ADMIN_ID) => ({
  ...base(5, userId),
  data: { custom_id: customId, components: Object.entries(values).map(([id, value]) => ({ type: 1, components: [{ type: 4, custom_id: id, value }] })) },
});

type Embed = { title: string; fields: Array<{ name: string; value: string }> };
const embedOf = (data: Record<string, any>) => (data.embeds as Embed[])[0];
const field = (data: Record<string, any>, prefix: string) => embedOf(data).fields.find((f) => f.name.startsWith(prefix))!.value;
const buttonsOf = (data: Record<string, any>, row: number) => (data.components[row].components as Array<{ custom_id: string; label: string }>);

describe("Discord Control Panel", () => {
  it("posts the panel with /control panel, saves its message id, and answers /control status", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    const reply = await send(control("panel", ADMIN_ID, [{ name: "channel", type: 7, value: CONTROL_CH }]));
    expect(reply.type).toBe(4);
    expect(reply.data.flags).toBe(64);
    expect(reply.data.content).toContain(`<#${CONTROL_CH}>`);
    expect(calls).toHaveLength(1);
    expect(calls[0]).toMatchObject({ path: `/api/v10/channels/${CONTROL_CH}/messages`, method: "POST" });
    const posted = calls[0].body!;
    expect(embedOf(posted).title).toBe("Vitap Mate Control Panel");
    expect(buttonsOf(posted, 0).map((b) => b.custom_id)).toEqual([
      "ctl:toggle:vtop_login",
      "ctl:toggle:vtop_all",
      "ctl:toggle:vtop_writes",
      "ctl:toggle:background_sync",
      "ctl:toggle:vitian_backup",
    ]);
    const menu = (posted.components as any[])[1].components[0];
    expect(menu.custom_id).toBe("ctl:page_select");
    expect(menu.options.map((o: { value: string }) => o.value)).toEqual([...KNOWN_PAGE_SCOPES]);
    expect(buttonsOf(posted, 2).map((b) => b.custom_id)).toEqual(["ctl:notice_add", "ctl:notice_manage", "ctl:version_policy", "ctl:refresh"]);
    expect(buttonsOf(posted, 3).map((b) => [b.custom_id, b.label])).toEqual([
      ["ctl:flag:invite_only", "Invite-only: OFF"],
      ["ctl:flag:server_invite_only", "Server invite: OFF"],
      ["ctl:flag:server_features", "Server features: ON"],
      ["ctl:auto_accept", "Auto-accept: OFF"],
    ]);
    expect(field(posted, "Access & invite flags")).toContain("🔓 `invite_only` OFF");
    expect(field(posted, "Access & invite flags")).toContain("🔓 `server_invite_only` OFF");
    expect(field(posted, "Access & invite flags")).toContain("🟢 `server_features` ON");
    expect(field(posted, "Access & invite flags")).toContain("⚪ `auto_accept` OFF");
    expect(posted.allowed_mentions).toEqual({ parse: [] });

    const rows = await t.run((ctx) => ctx.db.query("discordConfig").collect());
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ guildId: GUILD_ID, controlChannelId: CONTROL_CH, controlMessageId: PANEL_MSG });

    await t.mutation(internal.config.setKillSwitch, { scope: "page:marks", belowBuild: 3002607 });
    const s = await send(control("status"));
    expect(s.data.flags).toBe(64);
    expect(s.data.content).toContain("`page:marks` paused (< 3002607)");
    expect(s.data.content).toContain("🟢 `vtop_login` active");
    expect(s.data.content).toContain("**Access & invite flags**");
    expect(s.data.content).toContain("🟢 `server_features` ON");
  });

  it("reports a failed panel post without saving anything", async () => {
    const { t, send } = await setupDiscord();
    mockDiscordApi({ failPost: true });
    const reply = await send(control("panel"));
    expect(reply.data.content).toContain("Could not post the control panel");
    expect(await t.run((ctx) => ctx.db.query("discordConfig").collect())).toEqual([]);
  });

  it("rejects non-admins on /control and every ctl:* button, select and modal with no writes", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    await t.mutation(internal.config.setKillSwitch, { scope: "vtop_login" });
    await t.mutation(internal.config.upsertNotice, { noticeId: "n1", severity: "info", title: "Hi", shortMessage: "Hi" });
    const before = await status(t);
    const attempts = [
      control("panel", OTHER_ID),
      control("status", OTHER_ID),
      button("ctl:toggle:vtop_login", OTHER_ID),
      button("ctl:toggle:vtop_all", OTHER_ID),
      select("ctl:page_select", "page:attendance", OTHER_ID),
      button("ctl:notice_add", OTHER_ID),
      button("ctl:notice_manage", OTHER_ID),
      select("ctl:notice_remove", "n1", OTHER_ID),
      button("ctl:version_policy", OTHER_ID),
      button("ctl:refresh", OTHER_ID),
      button("ctl:flag:invite_only", OTHER_ID),
      button("ctl:flag:server_invite_only", OTHER_ID),
      button("ctl:flag:server_features", OTHER_ID),
      button("ctl:auto_accept", OTHER_ID),
      modalSubmit("ctl:modal:ks:vtop_all", { below_build: "", expires: "", title: "", message: "" }, OTHER_ID),
      modalSubmit("ctl:modal:notice_add", { title: "X", message: "Y", severity: "info", below_build: "", expires: "" }, OTHER_ID),
      modalSubmit("ctl:modal:version_policy", { min_build: "5", latest_build: "", latest_version: "", sideload_url: "", note: "" }, OTHER_ID),
      modalSubmit("ctl:modal:auto_accept", { duration: "1h", count: "5" }, OTHER_ID),
    ];
    for (const attempt of attempts) {
      const reply = await send(attempt);
      expect(reply.type).toBe(4);
      expect(reply.data.flags).toBe(64);
      expect(reply.data.content).toBe("Only the bot owner can use the control panel.");
    }
    // Another guild is refused before the admin check, even for the admin.
    const foreign = await send({ ...button("ctl:refresh"), guild_id: "999999999999999999" });
    expect(foreign.data.content).toContain("configured Discord server");
    expect(await status(t)).toEqual(before);
    expect(calls).toHaveLength(0);
    expect(await t.run((ctx) => ctx.db.query("discordConfig").collect())).toEqual([]);
  });

  it("pauses global and page scopes through the modal, resumes in one tap, and refreshes the posted panel", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    await send(control("panel"));
    calls.length = 0;

    // Active global switch: the click opens the pause form.
    const form = await send(button("ctl:toggle:vtop_login"));
    expect(form.type).toBe(9);
    expect(form.data.custom_id).toBe("ctl:modal:ks:vtop_login");
    expect(form.data.components.map((r: any) => r.components[0].custom_id)).toEqual(["below_build", "expires", "title", "message"]);
    expect(await status(t)).toEqual(EMPTY);

    // Submitting saves it and updates the panel in place.
    const paused = await send(modalSubmit("ctl:modal:ks:vtop_login", { below_build: "3002607", expires: "2", title: "Login down", message: "Fix coming." }));
    expect(paused.type).toBe(7);
    expect(field(paused.data, "Kill-switches")).toContain(`🔴 \`vtop_login\` paused (< 3002607 · lifts <t:${T0 + 7200}:R>)`);
    expect(buttonsOf(paused.data, 0)[0].label).toBe("Resume VTOP login");
    expect((await status(t)).killSwitches).toEqual([
      { scope: "vtop_login", belowBuild: 3002607, title: "Login down", message: "Fix coming.", noticeId: null, expiresAt: T0 + 7200 },
    ]);

    // The posted panel is re-rendered too.
    await drain(t);
    const edits = calls.filter((c) => c.method === "PATCH");
    expect(edits).toHaveLength(1);
    expect(edits[0].path).toBe(`/api/v10/channels/${CONTROL_CH}/messages/${PANEL_MSG}`);
    expect(field(edits[0].body!, "Kill-switches")).toContain("🔴 `vtop_login` paused");

    // Bad form input is refused without a write.
    for (const values of [{ below_build: "abc" }, { expires: "-1" }, { expires: "99999" }, { expires: "91d" }, { expires: "2w" }]) {
      const bad = await send(modalSubmit("ctl:modal:ks:vtop_all", { below_build: "", expires: "", title: "", message: "", ...values }));
      expect(bad.data.flags).toBe(64);
    }
    expect((await send(modalSubmit("ctl:modal:ks:not_a_scope", {}))).data.content).toBe("Unknown switch.");
    expect((await send(button("ctl:toggle:page:attendance"))).data.content).toBe("Unknown switch.");

    // Paused: one tap resumes and updates the panel.
    const resumed = await send(button("ctl:toggle:vtop_login"));
    expect(resumed.type).toBe(7);
    expect(field(resumed.data, "Kill-switches")).toContain("🟢 `vtop_login` active");
    expect((await status(t)).killSwitches).toEqual([]);

    // Page select: active opens the form, the form pauses, picking again resumes.
    const pageForm = await send(select("ctl:page_select", "page:attendance"));
    expect(pageForm.type).toBe(9);
    expect(pageForm.data.custom_id).toBe("ctl:modal:ks:page:attendance");
    const pagePaused = await send(modalSubmit("ctl:modal:ks:page:attendance", { below_build: "", expires: "", title: "", message: "" }));
    expect(pagePaused.type).toBe(7);
    expect(field(pagePaused.data, "Kill-switches")).toContain("⏸️ `page:attendance` paused (all builds)");
    const option = pagePaused.data.components[1].components[0].options.find((o: { value: string }) => o.value === "page:attendance");
    expect(option.description).toContain("Paused (all builds)");
    expect((await status(t)).killSwitches.map((k) => k.scope)).toEqual(["page:attendance"]);
    const pageResumed = await send(select("ctl:page_select", "page:attendance"));
    expect(pageResumed.type).toBe(7);
    expect((await status(t)).killSwitches).toEqual([]);
    expect((await send(select("ctl:page_select", "page:nope"))).data.content).toBe("Unknown page.");

    // Refresh re-reads config changed elsewhere.
    await t.mutation(internal.config.setKillSwitch, { scope: "vitian_backup" });
    const refreshed = await send(button("ctl:refresh"));
    expect(refreshed.type).toBe(7);
    expect(field(refreshed.data, "Kill-switches")).toContain("🔴 `vitian_backup` paused (all builds)");
  });

  it("posts and removes notices from the panel", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    await send(control("panel"));
    calls.length = 0;

    expect((await send(button("ctl:notice_manage"))).data.content).toBe("No active notices.");

    const form = await send(button("ctl:notice_add"));
    expect(form.type).toBe(9);
    expect(form.data.custom_id).toBe("ctl:modal:notice_add");
    expect(form.data.components).toHaveLength(5);

    const bad = await send(modalSubmit("ctl:modal:notice_add", { title: "X", message: "Y", severity: "loud", below_build: "", expires: "" }));
    expect(bad.data.content).toContain("Severity");
    expect((await send(modalSubmit("ctl:modal:notice_add", { title: " ", message: "Y", severity: "info", below_build: "", expires: "" }))).data.content).toContain("title");

    const posted = await send(modalSubmit("ctl:modal:notice_add", { title: "Exam week", message: "Expect slow VTOP.", severity: "Warning", below_build: "3002607", expires: "24 sticky" }));
    expect(posted.type).toBe(7);
    expect(field(posted.data, "Active notices (1)")).toContain("**[warning]** Exam week");
    const [notice] = (await status(t)).notices;
    expect(notice).toMatchObject({ severity: "warning", title: "Exam week", shortMessage: "Expect slow VTOP.", body: "Expect slow VTOP.", belowBuild: 3002607, dismissible: false, expiresAt: T0 + 86400, revision: 1 });

    const menu = await send(button("ctl:notice_manage"));
    expect(menu.type).toBe(4);
    expect(menu.data.flags).toBe(64);
    expect(menu.data.components[0].components[0].custom_id).toBe("ctl:notice_remove");
    expect(menu.data.components[0].components[0].options.map((o: { value: string }) => o.value)).toEqual([notice.id]);

    await drain(t);
    calls.length = 0;
    const removed = await send(select("ctl:notice_remove", notice.id));
    expect(removed.type).toBe(7);
    expect(removed.data.content).toContain(`Removed notice \`${notice.id}\``);
    expect(removed.data.components).toEqual([]);
    expect((await status(t)).notices).toEqual([]);
    // The pinned panel follows.
    await drain(t);
    const edit = calls.find((c) => c.method === "PATCH")!;
    expect(field(edit.body!, "Active notices (0)")).toBe("None.");
  });

  it("edits the version policy through its prefilled modal", async () => {
    const { t, send } = await setupDiscord();
    mockDiscordApi();
    await t.mutation(internal.config.setVersionPolicy, { minBuild: 3002500, latestBuild: 3002607, latestVersion: "3.2.6", note: "Hi" });
    const form = await send(button("ctl:version_policy"));
    expect(form.type).toBe(9);
    expect(form.data.custom_id).toBe("ctl:modal:version_policy");
    const prefilled = Object.fromEntries(form.data.components.map((r: any) => [r.components[0].custom_id, r.components[0].value]));
    expect(prefilled).toEqual({ min_build: "3002500", latest_build: "3002607", latest_version: "3.2.6", sideload_url: DEFAULT_SIDELOAD_URL, note: "Hi" });

    const updated = await send(
      modalSubmit("ctl:modal:version_policy", { min_build: "3002600", latest_build: "3002700", latest_version: "3.2.7", sideload_url: "https://example.com/app.apk", note: "" }),
    );
    expect(updated.type).toBe(7);
    expect(field(updated.data, "Version policy")).toContain("Min build: 3002600");
    expect(field(updated.data, "Version policy")).toContain("Latest: 3.2.7 (3002700)");
    expect((await status(t)).versionPolicy).toMatchObject({ minBuild: 3002600, latestBuild: 3002700, latestVersion: "3.2.7", sideloadUrl: "https://example.com/app.apk", note: null });

    // Blank clears, blank sideload URL goes back to the default; bad URLs are refused.
    const bad = await send(modalSubmit("ctl:modal:version_policy", { min_build: "", latest_build: "", latest_version: "", sideload_url: "javascript:alert(1)", note: "" }));
    expect(bad.data.flags).toBe(64);
    expect(bad.data.content).toContain("sideloadUrl");
    await send(modalSubmit("ctl:modal:version_policy", { min_build: "", latest_build: "", latest_version: "", sideload_url: "", note: "" }));
    expect((await status(t)).versionPolicy).toMatchObject({ minBuild: null, latestBuild: null, latestVersion: null, sideloadUrl: DEFAULT_SIDELOAD_URL });
  });

  it("refreshes posted panels after admin mutations, and is a quiet no-op without a bot token", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    // No panel posted: nothing is scheduled or sent.
    await t.mutation(internal.config.setKillSwitch, { scope: "vtop_writes" });
    await drain(t);
    expect(calls).toHaveLength(0);

    await send(control("panel"));
    calls.length = 0;
    await t.mutation(internal.config.setVersionPolicy, { minBuild: 3002600 });
    await drain(t);
    expect(calls.filter((c) => c.method === "PATCH")).toHaveLength(1);
    expect(field(calls[0].body!, "Version policy")).toContain("Min build: 3002600");

    vi.stubEnv("DISCORD_BOT_TOKEN", "");
    calls.length = 0;
    await t.mutation(internal.config.clearKillSwitch, { scope: "vtop_writes" });
    await drain(t);
    await t.action(internal.discord.refreshControlPanels, {});
    expect(calls).toHaveLength(0);
  });

  it("toggles invite_only, server_invite_only and server_features in one tap and syncs /invite mode", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    await send(control("panel"));
    calls.length = 0;

    // Toggle invite_only ON
    const invOn = await send(button("ctl:flag:invite_only"));
    expect(invOn.type).toBe(7);
    expect(field(invOn.data, "Access & invite flags")).toContain("🔒 `invite_only` ON (whole app)");
    expect(field(invOn.data, "Access & invite flags")).toContain("🔓 `server_invite_only` OFF (covered by invite_only)");
    expect(buttonsOf(invOn.data, 3)[0].label).toBe("Invite-only: ON");
    expect(await t.query(api.access.check, {})).toMatchObject({ inviteOnly: true, serverInviteOnly: true, allowed: false });

    // Toggle server_invite_only ON and invite_only OFF
    const srvOn = await send(button("ctl:flag:server_invite_only"));
    expect(srvOn.type).toBe(7);
    expect(buttonsOf(srvOn.data, 3)[1].label).toBe("Server invite: ON");
    const invOff = await send(button("ctl:flag:invite_only"));
    expect(invOff.type).toBe(7);
    expect(buttonsOf(invOff.data, 3)[0].label).toBe("Invite-only: OFF");
    expect(field(invOff.data, "Access & invite flags")).toContain("🔒 `server_invite_only` ON (server features)");
    expect(await t.query(api.access.check, {})).toMatchObject({ inviteOnly: false, serverInviteOnly: true, allowed: true, serverAllowed: false });

    // Toggle server_features OFF (from implicit default true) and back ON
    const sfOff = await send(button("ctl:flag:server_features"));
    expect(sfOff.type).toBe(7);
    expect(field(sfOff.data, "Access & invite flags")).toContain("🔴 `server_features` OFF");
    expect(buttonsOf(sfOff.data, 3)[2].label).toBe("Server features: OFF");
    expect((await t.query(api.access.check, {})).flags.server_features).toBe(false);

    const sfOn = await send(button("ctl:flag:server_features"));
    expect(sfOn.type).toBe(7);
    expect(field(sfOn.data, "Access & invite flags")).toContain("🟢 `server_features` ON");
    expect(buttonsOf(sfOn.data, 3)[2].label).toBe("Server features: ON");
    expect((await t.query(api.access.check, {})).flags.server_features).toBe(true);

    // Unknown flag is refused
    expect((await send(button("ctl:flag:unknown_flag"))).data.content).toBe("Unknown flag.");

    // External access:setInviteOnly refreshes the posted panel
    await drain(t);
    calls.length = 0;
    await t.mutation(internal.access.setInviteOnly, { enabled: true });
    await drain(t);
    const edits = calls.filter((c) => c.method === "PATCH");
    expect(edits).toHaveLength(1);
    expect(field(edits[0].body!, "Access & invite flags")).toContain("🔒 `invite_only` ON (whole app)");
  });

  it("enables auto-accept from the control panel modal (optional duration/count), refreshes on decrement, and disables in one tap", async () => {
    const { t, send } = await setupDiscord();
    const calls = mockDiscordApi();
    await send(control("panel"));
    await t.mutation(internal.discord.addRequestChannel, { guildId: GUILD_ID, channelId: CONTROL_CH });
    calls.length = 0;

    // OFF -> click opens the modal with duration & count fields.
    const form = await send(button("ctl:auto_accept"));
    expect(form.type).toBe(9);
    expect(form.data.custom_id).toBe("ctl:modal:auto_accept");
    expect(form.data.components.map((r: any) => r.components[0].custom_id)).toEqual(["duration", "count"]);

    // Bad modal inputs are rejected without enabling.
    expect((await send(modalSubmit("ctl:modal:auto_accept", { duration: "bad", count: "" }))).data.flags).toBe(64);
    expect((await send(modalSubmit("ctl:modal:auto_accept", { duration: "", count: "0" }))).data.flags).toBe(64);
    expect((await send(modalSubmit("ctl:modal:auto_accept", { duration: "", count: "10001" }))).data.flags).toBe(64);

    // Submitting duration + count enables auto-accept and updates the panel in place.
    const enabled = await send(modalSubmit("ctl:modal:auto_accept", { duration: "2h", count: "2" }));
    expect(enabled.type).toBe(7);
    expect(buttonsOf(enabled.data, 3)[3].label).toBe("Auto-accept: ON");
    expect(field(enabled.data, "Access & invite flags")).toContain(
      `⚡ \`auto_accept\` ON (2/2 left · ends <t:${T0 + 7200}:R>)`,
    );

    // An auto-accepted student request decrements remaining and refreshes the posted panel.
    await drain(t);
    calls.length = 0;
    await t.mutation(internal.discord.createRequest, {
      guildId: GUILD_ID,
      channelId: CONTROL_CH,
      regno: "25BCE9001",
      discordUserId: OTHER_ID,
      discordUsername: "student",
    });
    await drain(t);
    const edits = calls.filter((c) => c.method === "PATCH");
    expect(edits).toHaveLength(1);
    expect(field(edits[0].body!, "Access & invite flags")).toContain("1/2 left");

    // ON -> one tap disables auto-accept.
    const disabled = await send(button("ctl:auto_accept"));
    expect(disabled.type).toBe(7);
    expect(buttonsOf(disabled.data, 3)[3].label).toBe("Auto-accept: OFF");
    expect(field(disabled.data, "Access & invite flags")).toContain("⚪ `auto_accept` OFF");
  });
});

describe("parseExpiry, parseOptionalCount, and resolveAutoAccept", () => {
  it("reads m/h/d units, bare numbers as hours, blank as none", () => {
    const cases: [string, number | null][] = [["", null], ["2", 7200], ["1.5h", 5400], ["30m", 1800], ["2D", 172_800], ["90d", 90 * 86_400], ["0.5m", 60]];
    for (const [raw, secs] of cases) expect(parseExpiry(raw, 1000), raw).toEqual({ ok: true, value: secs === null ? null : 1000 + secs });
    for (const raw of ["0", "-1h", "91d", "2w", "h", "1.h"]) expect(parseExpiry(raw, 1000).ok, raw).toBe(false);
  });

  it("parses optional auto-accept counts and resolves active/expired states", () => {
    expect(parseOptionalCount("")).toEqual({ ok: true, value: null });
    expect(parseOptionalCount("1")).toEqual({ ok: true, value: 1 });
    expect(parseOptionalCount("10000")).toEqual({ ok: true, value: 10000 });
    for (const bad of ["0", "-1", "1.5", "abc", "10001"]) expect(parseOptionalCount(bad).ok, bad).toBe(false);

    expect(resolveAutoAccept(undefined, 1000).active).toBe(false);
    expect(resolveAutoAccept({ enabled: false, updatedAt: 900 }, 1000).active).toBe(false);
    expect(resolveAutoAccept({ enabled: true, expiresAt: 1000, updatedAt: 900 }, 1000).active).toBe(false);
    expect(resolveAutoAccept({ enabled: true, remaining: 0, limit: 5, updatedAt: 900 }, 1000).active).toBe(false);
    expect(resolveAutoAccept({ enabled: true, expiresAt: 1001, remaining: 2, limit: 5, updatedAt: 900 }, 1000)).toEqual({
      active: true,
      expiresAt: 1001,
      remaining: 2,
      limit: 5,
    });
  });
});
