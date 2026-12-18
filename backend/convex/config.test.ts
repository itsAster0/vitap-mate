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

  const metadata = { version: 2, api: 0, minEngine: 1, archiveSha256: "a".repeat(64), archiveBytes: 4 * 1024 * 1024 };
  const pack = {
    ...metadata,
    channel: "stable" as const,
    url: "https://packs.example.com/2.tar.gz",
    manifestJson: JSON.stringify({ schema: 1, packId: "main", keyId: "test", publishedAt: T0, ...metadata }, null, 2) + "\n",
    signatureB64: "A".repeat(86) + "==",
    rolloutPct: 0,
  };

  it("publishes, replaces and clears one pack without changing policy or signed bytes", async () => {
    const t = await setup();
    expect(await t.mutation(internal.config.setScriptPack, pack)).toEqual(pack);
    expect(await status(t)).toEqual({ ...EMPTY, updatedAt: T0, scriptPack: pack, scriptPacks: { stable: pack } });
    const policy = await t.mutation(internal.config.setVersionPolicy, { minBuild: 10 });
    expect((await status(t)).scriptPack).toEqual(pack);
    advance(2);
    const keys = (await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"])) as CryptoKeyPair;
    const signed = await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(pack.manifestJson));
    const signatureB64 = btoa(String.fromCharCode(...new Uint8Array(signed)));
    const next = { ...pack, signatureB64, rolloutPct: 100, pinnedSha256: pack.archiveSha256 };
    await t.mutation(internal.config.setScriptPack, next);
    const published = { ...EMPTY, updatedAt: T0 + 2, versionPolicy: policy, scriptPack: next, scriptPacks: { stable: next } };
    expect(await status(t)).toEqual(published);
    expect(await (await t.fetch("/v1/config")).json()).toEqual(published);
    advance(2);
    expect(await t.mutation(internal.config.clearScriptPack, {})).toEqual({ cleared: true });
    expect(await t.mutation(internal.config.clearScriptPack, {})).toEqual({ cleared: false });
    expect(await status(t)).toEqual({ ...EMPTY, updatedAt: T0 + 4, versionPolicy: policy });
  });

  it("rejects invalid advertisements without replacing the last good pack", async () => {
    const t = await setup();
    await t.mutation(internal.config.setScriptPack, pack);
    for (const [field, values] of Object.entries({
      url: ["http://packs.example.com", "https://user:pass@packs.example.com"],
      contentSha256: ["invalid"],
      rolloutPct: [-1, 101, 1.5],
      archiveBytes: [0, 4 * 1024 * 1024 + 1, 1.5],
      archiveSha256: ["invalid"],
      pinnedSha256: ["invalid"],
      api: [-1],
      version: [0, 2 ** 32],
      minEngine: [1.5],
      signatureB64: ["", "invalid"],
      manifestJson: [
        "{", "{}", " ".repeat(16385),
        pack.manifestJson.replace('"version": 2', '"version": 3'),
        JSON.stringify({ ...JSON.parse(pack.manifestJson), maxEngine: 0 }),
      ],
    })) {
      for (const value of values) {
        await expectBadRequest(t.mutation(internal.config.setScriptPack, { ...pack, [field]: value }), field);
      }
    }
    expect((await status(t)).scriptPack).toEqual(pack);
  });

  it("serializes belowPack only when set and clears omitted or null thresholds on replacement", async () => {
    const t = await setup();
    const rule = { scope: "page:marks", belowBuild: 42 };
    for (const belowPack of [0, 1.5, 2 ** 32]) {
      await expectBadRequest(t.mutation(internal.config.setKillSwitch, { ...rule, belowPack }), "belowPack");
    }
    for (const replacement of [rule, { ...rule, belowPack: null }]) {
      const set = await t.mutation(internal.config.setKillSwitch, { ...rule, belowPack: 2 });
      expect(set).toMatchObject({ ...rule, belowPack: 2 });
      expect((await status(t)).killSwitches).toEqual([set]);
      await t.mutation(internal.config.setKillSwitch, replacement);
      expect((await status(t)).killSwitches).toEqual([{ ...rule, title: null, message: null, noticeId: null, expiresAt: null }]);
    }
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

describe("Minimal Discord /control", () => {
  it("round-trips every scope mode across config, admin, playbooks and Discord, preserving partial edits", async () => {
    const { t, send } = await setupDiscord();
    const admin = t.withIdentity({ subject: ADMIN_ID, kind: "admin", name: "admin" });
    const scope = "page:marks";
    const playbook = {
      name: "marks", scopes: [scope],
      notice: { noticeId: "marks", severity: "warning" as const, title: "Marks", shortMessage: "Maintenance" },
    };
    const discord = (mode?: string) => send(control("switch", ADMIN_ID, [
      { name: "scope", type: 3, value: scope },
      { name: "paused", type: 5, value: true },
      ...(mode ? [{ name: "mode", type: 3, value: mode }] : []),
    ]));
    for (const mode of ["cache_only", "background_off", "route_direct", "route_proxy", "backup_first", "paused"] as const) {
      const check = async () => {
        const [rule] = (await status(t)).killSwitches;
        if (mode === "paused") expect(rule).not.toHaveProperty("mode");
        else expect(rule.mode).toBe(mode);
      };
      const reset = () => t.mutation(internal.config.setKillSwitch, { scope, mode: mode === "paused" ? "cache_only" : "paused" });
      await t.mutation(internal.config.setKillSwitch, { scope, mode });
      await check();
      await reset();
      await admin.action(api.admin.setKillSwitch, { scope, mode });
      await check();
      await reset();
      await admin.action(api.admin.applyPlaybook, { ...playbook, mode });
      await check();
      await reset();
      await discord(mode);
      await check();
      expect((await send(control("status"))).data.content).toContain(`\`${scope}\` ${mode}`);
      await discord();
      await admin.action(api.admin.setKillSwitch, { scope, message: "Edited" });
      await admin.action(api.admin.applyPlaybook, playbook);
      await check();
    }
    expect((await discord("invalid")).data.content).toContain("valid switch mode");
  });

  it("answers /control status and toggles kill-switches with /control switch", async () => {
    const { t, send } = await setupDiscord();

    const targeting = { belowPack: 7, channel: "preview" as const };
    await t.mutation(internal.config.setKillSwitch, { scope: "vtop_login", ...targeting });
    const paused = await send(
      control("switch", ADMIN_ID, [
        { name: "scope", type: 3, value: "vtop_login" },
        { name: "paused", type: 5, value: true },
        { name: "duration", type: 3, value: "2h" },
        { name: "message", type: 3, value: "Fix coming." },
      ]),
    );
    expect(paused.type).toBe(4);
    expect(paused.data.flags).toBe(64);
    expect(paused.data.content).toContain("Paused `vtop_login`");
    expect((await status(t)).killSwitches).toEqual([
      { scope: "vtop_login", ...targeting, belowBuild: null, title: null, message: "Fix coming.", noticeId: null, expiresAt: T0 + 7200 },
    ]);

    const s = await send(control("status"));
    expect(s.data.flags).toBe(64);
    expect(s.data.content).toContain("🔴 `vtop_login` paused");
    expect(s.data.content).toContain("preview · pack < 7");
    expect(s.data.content).toContain("**Access & invite flags**");
    expect(s.data.content).toContain("🟢 `server_features` ON");

    const badScope = await send(
      control("switch", ADMIN_ID, [
        { name: "scope", type: 3, value: "not_a_scope" },
        { name: "paused", type: 5, value: true },
      ]),
    );
    expect(badScope.data.content).toContain("valid scope");

    const badDur = await send(
      control("switch", ADMIN_ID, [
        { name: "scope", type: 3, value: "page:marks" },
        { name: "paused", type: 5, value: true },
        { name: "duration", type: 3, value: "91d" },
      ]),
    );
    expect(badDur.data.content).toContain("Expiry must be");

    const resumed = await send(
      control("switch", ADMIN_ID, [
        { name: "scope", type: 3, value: "vtop_login" },
        { name: "paused", type: 5, value: false },
      ]),
    );
    expect(resumed.data.content).toBe("Resumed `vtop_login`.");
    expect((await status(t)).killSwitches).toEqual([]);
  });

  it("rejects non-admins and foreign guilds on /control and redirects stale ctl:* buttons to the dashboard", async () => {
    const { t, send } = await setupDiscord();
    const before = await status(t);

    for (const attempt of [
      control("status", OTHER_ID),
      control("switch", OTHER_ID, [
        { name: "scope", type: 3, value: "vtop_all" },
        { name: "paused", type: 5, value: true },
      ]),
    ]) {
      const reply = await send(attempt);
      expect(reply.type).toBe(4);
      expect(reply.data.flags).toBe(64);
      expect(reply.data.content).toBe("Only the bot owner can use `/control`.");
    }

    const foreign = await send({ ...control("status", ADMIN_ID), guild_id: "999999999999999999" });
    expect(foreign.data.content).toContain("configured Discord server");

    const stale = await send(button("ctl:toggle:vtop_login"));
    expect(stale.data.flags).toBe(64);
    expect(stale.data.content).toContain("Admin Web Dashboard");
    expect(await status(t)).toEqual(before);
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
