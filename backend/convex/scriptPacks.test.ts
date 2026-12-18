import { afterEach, expect, it, vi } from "vitest";
import { REGNO, T0, advance, codeOf, phone, prove, setup } from "../test/kit";
import { api, internal } from "./_generated/api";
import { sha256Hex } from "./lib/crypto";
import { cleanScriptPack, DEFAULT_VERSION_POLICY, type PackChannel, type ScriptPackConfig } from "./lib/clientConfig";

const adminId = "123456789012345678";
const flow = "test";
const sha = "a".repeat(64);
const contentSha256 = "b".repeat(64);
const pack = {
  channel: "preview", version: 1, api: 1, engineVersion: 3, sha256: sha, contentSha256,
  health: "confirmed", slot: "slot_a", pendingAttempts: 0,
} as const;
const rollback = { fromVersion: 2, fromSha256: "c".repeat(64), reason: "startup", at: T0 };

function advertisement(channel: PackChannel, version = 2): ScriptPackConfig {
  const metadata = {
    channel, version, api: 1, minEngine: 1, archiveSha256: version === 2 ? rollback.fromSha256 : sha,
    contentSha256, archiveBytes: 2500,
  };
  return {
    ...metadata, rolloutPct: 5, url: "https://packs.example.com/main.tar.gz",
    manifestJson: JSON.stringify({ schema: 2, keyId: "test", packId: "main", publishedAt: T0, ...metadata }) + "\n",
    signatureB64: "A".repeat(86) + "==",
  };
}

async function fixture() {
  const t = await setup();
  vi.stubEnv("DISCORD_ADMIN_USER_ID", adminId);
  vi.stubEnv("PACK_PUBLIC_KEYS", "");
  const admin = t.withIdentity({ subject: adminId, kind: "admin", name: "admin" });
  return { t, admin };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllEnvs();
});

it("migrates a lone stable advertisement, keeps independent channels, and omits empty config keys", async () => {
  const { t, admin } = await fixture();
  const stable = advertisement("stable");
  const preview = advertisement("preview");
  const dev = advertisement("dev");
  await t.run((ctx) => ctx.db.insert("clientConfig", {
    key: "default", versionPolicy: DEFAULT_VERSION_POLICY, scriptPack: stable, updatedAt: T0,
  }));
  const config = () => t.query(api.config.status, {});
  expect((await config()).scriptPacks).toEqual({ stable });
  await t.mutation(internal.config.setScriptPack, preview);
  await t.mutation(internal.config.setScriptPack, dev);
  expect((await admin.query(api.admin.overview, {})).config).toMatchObject({ scriptPack: stable, scriptPacks: { stable, preview, dev } });
  expect(await (await t.fetch("/v1/config")).json()).toEqual(await config());
  await t.mutation(internal.config.clearScriptPack, { channel: "preview" });
  expect((await config()).scriptPacks).toEqual({ stable, dev });
  await t.mutation(internal.config.clearScriptPack, {});
  expect(await config()).not.toHaveProperty("scriptPack");
  expect((await config()).scriptPacks).toEqual({ dev });
  await t.mutation(internal.config.clearScriptPack, { channel: "dev" });
  expect(await config()).not.toHaveProperty("scriptPacks");
});

it("binds signed channel metadata and rejects invalid channels, hashes and missing schema 2 channels", async () => {
  const { t } = await fixture();
  const ad = advertisement("dev");
  expect(() => cleanScriptPack({ ...ad, channel: "other" as PackChannel })).toThrow(/channel/);
  const manifest = JSON.parse(ad.manifestJson);
  for (const fields of [{ channel: "stable" }, { channel: null }, { channel: undefined }, { schema: 1, channel: "preview" }, { contentSha256: sha }]) {
    expect(await codeOf(t.mutation(internal.config.setScriptPack, {
      ...ad, manifestJson: JSON.stringify({ ...manifest, ...fields }),
    }))).toBe("bad_request");
  }
  expect(await t.query(api.config.status, {})).not.toHaveProperty("scriptPacks");
});

it("preserves omitted channel and belowPack in admin edits and playbooks, while explicit null removes them", async () => {
  const { admin } = await fixture();
  const scope = "page:marks";
  const rule = { scope, channel: "dev" as const, belowPack: 22 };
  await admin.action(api.admin.setKillSwitch, rule);
  await admin.action(api.admin.setKillSwitch, { scope, belowBuild: 100 });
  const switches = async () => (await admin.query(api.admin.overview, {})).config.killSwitches;
  expect(await switches()).toMatchObject([{ ...rule, belowBuild: 100 }]);
  const playbook = {
    name: "pause", scopes: [scope],
    notice: { noticeId: "notice", severity: "danger" as const, title: "Pause", shortMessage: "Maintenance" },
  };
  await admin.action(api.admin.applyPlaybook, playbook);
  expect(await switches()).toMatchObject([{ ...rule, noticeId: "notice" }]);
  await admin.action(api.admin.applyPlaybook, { ...playbook, channel: "preview", belowPack: 3 });
  expect(await switches()).toMatchObject([{ scope, channel: "preview", belowPack: 3 }]);
  await admin.action(api.admin.setKillSwitch, { scope, channel: null, belowPack: null });
  expect((await switches())[0]).not.toHaveProperty("channel");
  expect((await switches())[0]).not.toHaveProperty("belowPack");
});

it("gates phone and admin operations, validates bounded telemetry and mirrors the latest linked phone", async () => {
  const { t, admin } = await fixture();
  const p = await phone(1);
  const { as } = await prove(t, p);
  expect(await codeOf(t.mutation(api.devices.reportPack, { flow, pack }))).toBe("unauthenticated");
  expect(await codeOf(as.query(api.admin.scriptPacksOverview, {}))).toBe("unauthenticated");
  expect(await codeOf(as.action(api.admin.publishScriptPack, advertisement("dev")))).toBe("unauthenticated");
  expect(await as.query(api.account.view, {})).toMatchObject({ packChannel: "stable", packPin: null, activePack: null, phones: [{ pack: null }] });
  for (const changes of [
    { version: -1 }, { api: 0.5 }, { pendingAttempts: -1 }, { engineVersion: 2 ** 32 },
    { sha256: "abc" }, { contentSha256: "wrong" }, { lastRollback: { ...rollback, reason: "x".repeat(161) } },
    { lastRollback: { ...rollback, at: -1 } }, { lastRollback: { ...rollback, fromSha256: "" } },
  ]) {
    expect(await codeOf(as.mutation(api.devices.reportPack, { flow, pack: { ...pack, ...changes } }))).toBe("bad_request");
  }
  await as.mutation(api.devices.reportPack, { flow, pack });
  const expected = { deviceId: p.deviceId, updatedAt: T0, sha256: sha, contentSha256, channel: "preview" };
  expect(await as.query(api.account.view, {})).toMatchObject({ activePack: expected, phones: [{ pack: { ...pack, reportedAt: T0 } }] });
  expect(await admin.query(api.admin.accountDetail, { regno: REGNO })).toMatchObject({ activePack: expected, devices: [{ pack }] });
  const { as: other } = await prove(t, await phone(2));
  advance(2);
  await other.mutation(api.devices.reportPack, { flow, pack: { ...pack, sha256: "embedded", slot: "embedded", health: "safe_mode" } });
  expect((await as.query(api.account.view, {})).activePack?.sha256).toBe("embedded");
  expect((await admin.query(api.admin.accounts, { search: "EMBED", packChannel: "unhealthy" })).matched).toBe(1);
  await other.mutation(api.devices.remove, { flow });
  expect((await as.query(api.account.view, {})).activePack).toMatchObject(expected);
});

it("keeps anonymous reports pseudonymous, deduplicates rollbacks and refreshes the 90-day expiry", async () => {
  const { t, admin } = await fixture();
  const installHash = "d".repeat(64);
  const report = (lastRollback: typeof rollback | null) => t.mutation(api.devices.reportAnonymousPack, {
    flow, installHash, platform: "android", pack: { ...pack, health: "rolled_back", lastRollback },
  });
  expect(await report(rollback)).toEqual({ assignedChannel: null, packPin: null });
  advance(10);
  await report(null);
  await report({ ...rollback, at: T0 - 1 });
  await report(rollback);
  const installs = () => t.run((ctx) => ctx.db.query("packInstalls").collect());
  const [install] = await installs();
  expect(install).toMatchObject({
    installHash, firstSeenAt: T0, updatedAt: T0 + 10, expiresAt: T0 + 10 + 90 * 86400,
    platform: "android", pack: { lastRollback: rollback, reportedAt: T0 + 10 },
  });
  expect(install.accountId).toBeUndefined();
  expect(install.regno).toBeUndefined();
  expect(install.deviceId).toBeUndefined();
  expect(await t.run((ctx) => ctx.db.query("devices").collect())).toEqual([]);
  expect(await admin.query(api.admin.scriptPackRollbacks, {})).toMatchObject({
    events: [{ ...rollback, installHash, deviceId: installHash.slice(0, 16), regno: null }],
  });
  expect(await admin.query(api.admin.scriptPacksOverview, {})).toMatchObject({
    totalReportedDevices: 1, anonymousReportedDevices: 1, totalUnhealthyDevices: 1,
    channels: { preview: { deviceCount: 1, rolledBackCount: 1, rollbacks24h: 1 } },
  });
  advance(90 * 86400 - 1);
  await t.mutation(internal.sweeps.fiveMinutes, {});
  expect(await installs()).toHaveLength(1);
  advance(1);
  await t.mutation(internal.sweeps.fiveMinutes, {});
  expect(await installs()).toEqual([]);
});

it("links the install and its rollback history once, migrates assignments and finds the phone by hash", async () => {
  const { t, admin } = await fixture();
  const p = await phone(1);
  const installHash = await sha256Hex(`vmate:install:v1\n${REGNO}\n${p.deviceId}`);
  const report = (at: number) => t.mutation(api.devices.reportAnonymousPack, {
    flow, installHash, platform: "android", pack: { ...pack, lastRollback: { ...rollback, at } },
  });
  const install = () => t.run((ctx) => ctx.db.query("packInstalls").unique());
  await report(T0 - 1);
  const packPin = { channel: "dev" as const, version: 1, sha256: sha, setAt: T0, setBy: adminId };
  const assignment = { assignedChannel: "preview" as const, packPin };
  const row = (await install())!;
  await t.run((ctx) => ctx.db.patch(row._id, assignment));
  expect(await report(T0)).toEqual(assignment);

  const { as, account } = await prove(t, p);
  await as.mutation(api.devices.reportPack, { flow, installHash, pack: { ...pack, lastRollback: rollback } });
  const link = { accountId: account, regno: REGNO, deviceId: p.deviceId, installHash };
  expect(await install()).toMatchObject({ ...link, _id: row._id, firstSeenAt: T0 });
  expect(await install()).not.toHaveProperty("expiresAt");
  expect(await as.query(api.devices.info, {})).toMatchObject({ installHash });
  expect(await as.query(api.account.view, {})).toMatchObject({ phones: [{ installHash }], packChannel: "preview", packPin });
  expect(await admin.query(api.admin.accountDetail, { regno: REGNO })).toMatchObject({ devices: [{ installHash }] });
  expect(await t.run((ctx) => ctx.db.query("packRollbacks").collect())).toMatchObject([link, link]);
  expect(await admin.query(api.admin.scriptPacksOverview, {})).toMatchObject({
    totalReportedDevices: 1, anonymousReportedDevices: 0, channels: { preview: { deviceCount: 1, rollbacks24h: 2 } },
  });
  for (const search of [installHash, installHash.slice(0, 8).toUpperCase()]) {
    expect(await admin.query(api.admin.accounts, { search })).toMatchObject({ matched: 1, accounts: [{ regno: REGNO }] });
  }
  expect((await admin.query(api.admin.accounts, { search: installHash.slice(0, 7) })).matched).toBe(0);

  await admin.action(api.admin.clearAccountPackPin, { regno: REGNO });
  await admin.action(api.admin.setAccountPackChannel, { regnos: [REGNO], channel: "dev" });
  advance(1);
  expect(await report(T0 + 1)).toEqual({ assignedChannel: "dev", packPin: null });
  await as.mutation(api.devices.reportPack, { flow, pack: { ...pack, lastRollback: { ...rollback, at: T0 + 1 } } });
  expect(await t.run((ctx) => ctx.db.query("packRollbacks").collect())).toMatchObject([link, link, link]);
  advance(91 * 86400);
  await t.mutation(internal.sweeps.fiveMinutes, {});
  expect(await install()).toMatchObject(link);
  await as.mutation(api.account.remove, { flow });
  expect(await install()).toBeNull();
  expect(await t.run((ctx) => ctx.db.query("devices").unique())).not.toHaveProperty("installHash");
});

it("respects existing account assignments and isolates two students using the same phone", async () => {
  const { t, admin } = await fixture();
  const p = await phone(1);
  const installHash = await sha256Hex(`vmate:install:v1\n${REGNO}\n${p.deviceId}`);
  const { as } = await prove(t, p);
  const pin = { channel: "stable" as const, version: 0, sha256: "embedded" };
  await admin.action(api.admin.setAccountPackChannel, { regnos: [REGNO], channel: "stable" });
  await admin.action(api.admin.setAccountPackPin, { regno: REGNO, ...pin });
  await t.mutation(api.devices.reportAnonymousPack, { flow, installHash, platform: "android", pack });
  await t.run(async (ctx) => {
    const row = (await ctx.db.query("packInstalls").unique())!;
    await ctx.db.patch(row._id, {
      assignedChannel: "dev", packPin: { channel: "dev", version: 1, sha256: sha, setAt: T0, setBy: adminId },
    });
  });
  await as.mutation(api.devices.reportPack, { flow, installHash, pack });
  expect(await as.query(api.account.view, {})).toMatchObject({ packChannel: "stable", packPin: pin });
  advance(6);
  const regno = "22BCE0002";
  const other = await prove(t, p, regno);
  expect(await other.as.query(api.account.view, {})).toMatchObject({ phones: [{ installHash: null, pack: null }] });
  expect((await admin.query(api.admin.accounts, { search: installHash })).matched).toBe(0);
  expect(await codeOf(other.as.mutation(api.devices.reportPack, { flow, installHash, pack }))).toBe("bad_request");
  const next = await sha256Hex(`vmate:install:v1\n${regno}\n${p.deviceId}`);
  await other.as.mutation(api.devices.reportPack, { flow, installHash: next, pack });
  expect(await admin.query(api.admin.accounts, { search: next })).toMatchObject({ matched: 1, accounts: [{ regno }] });
  expect(await admin.query(api.admin.scriptPacksOverview, {})).toMatchObject({ totalReportedDevices: 1, anonymousReportedDevices: 0 });
});

it("checks anonymous input and limits bursts independently for each install", async () => {
  const { t } = await fixture();
  const { as } = await prove(t, await phone(1));
  const report = (installHash: string) =>
    t.mutation(api.devices.reportAnonymousPack, { flow, installHash, platform: "ios", pack });
  for (const hash of ["embedded", sha.toUpperCase(), sha.slice(1), "g".repeat(64)]) {
    expect(await codeOf(report(hash))).toBe("bad_request");
    expect(await codeOf(as.mutation(api.devices.reportPack, { flow, installHash: hash, pack }))).toBe("bad_request");
  }
  expect(await codeOf(as.mutation(api.devices.reportPack, { flow, installHash: sha, pack }))).toBe("bad_request");
  expect(await codeOf(t.mutation(api.devices.reportAnonymousPack, {
    flow, installHash: sha, platform: "android", pack: { ...pack, pendingAttempts: -1 },
  }))).toBe("bad_request");
  for (let i = 0; i < 20; i++) await report(sha);
  expect(await codeOf(report(sha))).toBe("rate_limited");
  expect(await report(contentSha256)).toEqual({ assignedChannel: null, packPin: null });
});

it("deduplicates rollback events across retries, absent and out-of-order reports, groups them and sweeps at 30 days", async () => {
  const { t, admin } = await fixture();
  const { as } = await prove(t, await phone(1));
  await admin.action(api.admin.publishScriptPack, advertisement("preview"));
  for (const offset of [-2, -2, -3, null, -2, -1, 0]) {
    const lastRollback = offset === null ? null : { ...rollback, at: T0 + offset };
    await as.mutation(api.devices.reportPack, { flow, pack: { ...pack, health: "rolled_back", lastRollback } });
  }
  const incidents = await admin.query(api.admin.scriptPackRollbacks, { channel: "preview" });
  expect(incidents.events.map((e) => e.at)).toEqual([T0, T0 - 1, T0 - 2]);
  expect(incidents.events[0]).toMatchObject({ regno: REGNO, ...rollback, toSha256: sha, engineVersion: 3, platform: "android" });
  expect(incidents.groups).toMatchObject([{ count: 3, lastAt: T0, reason: "startup" }]);
  expect(await admin.query(api.admin.scriptPacksOverview, {})).toMatchObject({
    channels: { preview: { deviceCount: 1, rolledBackCount: 1, rollbacks24h: 3, bySha: [{ sha256: sha, unhealthy: 1 }] } },
    totalReportedDevices: 1, totalUnhealthyDevices: 1,
    alerts: [{ channel: "preview", sha256: rollback.fromSha256, rollbacks: 3, topReason: "startup" }],
  });
  await admin.action(api.admin.publishScriptPack, advertisement("preview", 3));
  expect((await admin.query(api.admin.scriptPacksOverview, {})).alerts).toEqual([]);
  advance(30 * 86400 - 1);
  await t.mutation(internal.sweeps.fiveMinutes, {});
  expect((await admin.query(api.admin.scriptPackRollbacks, { limit: 1 })).events).toHaveLength(1);
  advance(1);
  await t.mutation(internal.sweeps.fiveMinutes, {});
  expect((await admin.query(api.admin.scriptPackRollbacks, {})).events).toHaveLength(0);
});

it("publishes, rolls out, reverts and clears one channel atomically with history and audit entries", async () => {
  const { t, admin } = await fixture();
  const channel = "stable";
  const first = advertisement(channel, 1);
  const second = advertisement(channel, 2);
  const dev = advertisement("dev");
  const history = async () => (await admin.query(api.admin.scriptPackHistory, { channel })).items;
  expect(await admin.action(api.admin.publishScriptPack, { ...first, notes: "test" })).toEqual({
    ok: true, channel, version: 1, archiveSha256: sha,
  });
  const [old] = await history();
  expect(old).toMatchObject({ ...first, notes: "test", keyId: "test", publishedBy: adminId, status: "active" });
  advance(1);
  await admin.action(api.admin.publishScriptPack, dev);
  const [other] = (await admin.query(api.admin.scriptPackHistory, { channel: "dev" })).items;
  await admin.action(api.admin.publishScriptPack, second);
  expect(await codeOf(admin.action(api.admin.setScriptPackRollout, { channel, rolloutPct: 101 }))).toBe("bad_request");
  expect(await admin.action(api.admin.setScriptPackRollout, { channel, rolloutPct: 75 })).toEqual({ ok: true, channel, rolloutPct: 75 });
  expect(await history()).toMatchObject([{ status: "active", rolloutPct: 75 }, { status: "superseded", rolloutPct: 5 }]);
  const status = () => t.query(api.config.status, {});
  expect(await status()).toMatchObject({ scriptPack: { ...second, rolloutPct: 75 }, scriptPacks: { stable: { rolloutPct: 75 }, dev } });
  for (const targetHistoryId of ["wrong", other.id]) {
    expect(await codeOf(admin.action(api.admin.rollbackScriptPack, { channel, targetHistoryId }))).toBe("bad_request");
  }
  expect((await history())[0].status).toBe("active");
  expect(await admin.action(api.admin.rollbackScriptPack, { channel, targetHistoryId: old.id, note: "failed" }))
    .toEqual({ ok: true, channel, action: "reverted", version: 1 });
  expect((await status()).scriptPack).toEqual(first);
  expect(await history()).toMatchObject([{ status: "rolled_back" }, { status: "active" }]);
  expect(await admin.action(api.admin.rollbackScriptPack, { channel, clear: true }))
    .toEqual({ ok: true, channel, action: "cleared", version: null });
  expect(await status()).not.toHaveProperty("scriptPack");
  expect((await status()).scriptPacks).toEqual({ dev });
  expect((await history()).every((h) => h.status === "rolled_back")).toBe(true);
  const logs = await t.run((ctx) => ctx.db.query("adminAuditLog").collect());
  expect(logs).toHaveLength(6);
  expect(logs.every((entry) => entry.actor === adminId)).toBe(true);
});

it("checks the exact signed bytes and authorized channel when PACK_PUBLIC_KEYS is configured", async () => {
  const { admin } = await fixture();
  const ad = advertisement("dev");
  const keys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]) as CryptoKeyPair;
  const base64 = (bytes: ArrayBuffer) => btoa(String.fromCharCode(...new Uint8Array(bytes)));
  const pubkeyB64 = base64(await crypto.subtle.exportKey("raw", keys.publicKey));
  ad.signatureB64 = base64(await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(ad.manifestJson)));
  for (const config of ["{", "{}", JSON.stringify({ test: { pubkeyB64, channels: ["stable"] } })]) {
    vi.stubEnv("PACK_PUBLIC_KEYS", config);
    expect(await codeOf(admin.action(api.admin.publishScriptPack, ad))).toBe("bad_request");
  }
  vi.stubEnv("PACK_PUBLIC_KEYS", JSON.stringify({ test: { pubkeyB64, channels: ["dev"] } }));
  expect(await codeOf(admin.action(api.admin.publishScriptPack, { ...ad, manifestJson: ad.manifestJson.trim() }))).toBe("bad_request");
  expect((await admin.query(api.admin.scriptPackHistory, {})).items).toEqual([]);
  expect(await admin.action(api.admin.publishScriptPack, ad)).toMatchObject({ ok: true });
});

it("assigns only real accounts, filters cohorts and pin state, and keeps feedback pack diagnostics", async () => {
  const { t, admin } = await fixture();
  const { as } = await prove(t, await phone(1));
  await as.mutation(api.devices.reportPack, { flow, pack });
  const regno = REGNO.toLowerCase();
  const channel = "preview";
  expect(await admin.action(api.admin.setAccountPackChannel, { regnos: [regno, REGNO, " missing "], channel }))
    .toEqual({ ok: true, updated: 1, missing: ["MISSING"], channel });
  const pin = { regno, channel: "dev" as const, sha256: "embedded", version: 0, note: "recover" };
  expect(await codeOf(admin.action(api.admin.setAccountPackPin, { ...pin, sha256: "invalid" }))).toBe("bad_request");
  expect(await codeOf(admin.action(api.admin.setAccountPackPin, { ...pin, regno: "missing" }))).toBe("bad_request");
  expect(await admin.action(api.admin.setAccountPackPin, pin)).toEqual({ ok: true, regno: REGNO });
  const fields = {
    packChannel: channel, packPin: { channel: "dev", sha256: "embedded", setBy: adminId, setAt: T0 }, activePack: { sha256: sha },
  };
  expect(await as.query(api.account.view, {})).toMatchObject(fields);
  expect(await admin.query(api.admin.scriptPackCohorts, { channel: "pinned", search: "aaa" }))
    .toMatchObject({ items: [{ ...fields, deviceCount: 1, regno: REGNO }] });
  expect(await admin.query(api.admin.accounts, { search: "AAA", packChannel: channel }))
    .toMatchObject({ summary: { all: 1 }, matched: 1, accounts: [fields] });
  expect((await admin.query(api.admin.accounts, { packChannel: "stable" })).matched).toBe(0);
  expect((await admin.query(api.admin.scriptPacksOverview, {})).channels.preview.cohortCount).toBe(1);
  await admin.action(api.admin.clearAccountPackPin, { regno });
  expect((await as.query(api.account.view, {})).packPin).toBeNull();
  expect((await admin.query(api.admin.accounts, { packChannel: "pinned" })).matched).toBe(0);
  expect(await t.run((ctx) => ctx.db.query("adminAuditLog").collect())).toHaveLength(3);
  const diagnostics = {
    appVersion: "1", buildCode: 1, route: "direct", platform: "android", osVersion: "15",
    packVersion: pack.version, packSha256: sha, packChannel: pack.channel, packHealth: pack.health,
  };
  await as.mutation(api.feedback.create, { flow, category: "bug", title: "Startup", body: "Failed to start", diagnostics });
  expect((await as.query(api.feedback.list, {})).threads[0].diagnostics).toEqual(diagnostics);
  await as.mutation(api.devices.reportPack, { flow, pack: { ...pack, lastRollback: rollback } });
  await as.mutation(api.account.remove, { flow });
  expect((await admin.query(api.admin.scriptPackRollbacks, {})).events).toHaveLength(0);
});

it("alerts on one rollback only once the active hash reaches five devices and ages out after a day", async () => {
  const { t, admin } = await fixture();
  await admin.action(api.admin.publishScriptPack, advertisement("preview"));
  const overview = () => admin.query(api.admin.scriptPacksOverview, {});
  for (let i = 1; i <= 5; i++) {
    const { as } = await prove(t, await phone(i));
    await as.mutation(api.devices.reportPack, {
      flow, pack: { ...pack, sha256: rollback.fromSha256, version: 2, health: i === 5 ? "pending" : "confirmed", lastRollback: i === 1 ? rollback : null },
    });
    if (i === 4) expect((await overview()).alerts).toHaveLength(0);
  }
  expect(await overview()).toMatchObject({
    channels: { preview: { pendingCount: 1, confirmedCount: 4, deviceCount: 5, bySha: [{ count: 5, confirmed: 4, unhealthy: 0 }] } },
    alerts: [{ devices: 5, rollbacks: 1, ratePct: 20 }], totalUnhealthyDevices: 0,
  });
  advance(86401);
  expect((await overview()).alerts).toHaveLength(0);
});
