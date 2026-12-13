// Automated Google Play release watcher (`releases.ts`), `/internal/releases/register`,
// idempotent multi-channel fan-out (Discord embed + crosspost + rollout edit, GitHub draft
// release publish, forward-only `versionPolicy`), and Discord `/control`
// integration (`updates-channel`, Announce, Check Play, Skip).

import { afterEach, describe, expect, it, vi } from "vitest";
import { T0, TOKENS, advance, setup, type T } from "../test/kit";
import { api, internal } from "./_generated/api";
import { bytesToHex } from "./lib/crypto";
import { clearGoogleTokenCache } from "./lib/googleAuth";
import {
  buildPromotedTrackRelease,
  findInReviewRelease,
  findReleaseInTrackResponse,
} from "./lib/playApi";
import {
  buildDiscordReleasePayload,
  formatReleaseControlStatus,
} from "./lib/releaseFormat";

afterEach(() => {
  clearGoogleTokenCache();
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

const GUILD_ID = "111111111111111111";
const ADMIN_ID = "222222222222222222";
const OTHER_ID = "333333333333333333";
const CONTROL_CH = "555555555555555555";
const UPDATES_CH = "666666666666666666";
const UPDATES_ROLE = "777777777777777777";
const PANEL_MSG = "910000000000000001";
const RELEASE_MSG = "920000000000000001";

const SAMPLE_RELEASE = {
  versionCode: 3002800,
  versionName: "3.2.8",
  track: "production",
  summary: "3.2.8 adds automated release announcements and smoother refreshes.",
  sections: [
    { title: "New", items: ["Automated Play release announcements."] },
    { title: "Fixed", items: ["Smoother refreshes on weak networks."] },
  ],
  githubReleaseId: 4242,
  githubReleaseUrl: "https://github.com/itsAster0/vitap-mate/releases/tag/v3.2.8",
};

let cachedServiceAccountJson: string | null = null;
async function testServiceAccountJson(): Promise<string> {
  if (cachedServiceAccountJson) return cachedServiceAccountJson;
  const pair = (await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  )) as CryptoKeyPair;
  const pkcs8 = new Uint8Array(await crypto.subtle.exportKey("pkcs8", pair.privateKey));
  const b64 = btoa(String.fromCharCode(...pkcs8));
  const pem = `-----BEGIN PRIVATE KEY-----\n${b64.match(/.{1,64}/g)!.join("\n")}\n-----END PRIVATE KEY-----`;
  cachedServiceAccountJson = JSON.stringify({
    client_email: "play-watch@test.iam.gserviceaccount.com",
    private_key: pem,
    project_id: "vitapmate-test",
    token_uri: "https://oauth2.test/token",
  });
  return cachedServiceAccountJson;
}

async function drain(t: T) {
  const at = Date.now();
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  vi.setSystemTime(at);
  await t.finishAllScheduledFunctions(() => vi.runAllTimers());
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(at);
}

type FetchCall = { url: string; method: string; body: unknown; headers: Headers };

function mockExternalFetch(handler: (url: URL, method: string, body: unknown, headers: Headers) => Response | Promise<Response>) {
  const calls: FetchCall[] = [];
  vi.stubGlobal("fetch", async (input: string | URL | Request, init?: RequestInit) => {
    const url = new URL(typeof input === "string" || input instanceof URL ? input : input.url);
    const method = init?.method ?? "GET";
    const headers = new Headers(init?.headers);
    let body: unknown = null;
    if (typeof init?.body === "string") {
      try {
        body = JSON.parse(init.body);
      } catch {
        body = init.body;
      }
    }
    calls.push({ url: url.href, method, body, headers });
    return await handler(url, method, body, headers);
  });
  return calls;
}

async function setupDiscordEnv(t: T) {
  const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
  vi.stubEnv("DISCORD_PUBLIC_KEY", bytesToHex(new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey))));
  vi.stubEnv("DISCORD_BOT_TOKEN", "bot-test-token");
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
  return { send };
}

describe("pure Play API parser & release formatters", () => {
  it("parses applications.tracks.releases.list responses with string or numeric versionCodes", () => {
    const body = {
      releases: [
        {
          name: "3.2.7 (3002700)",
          releaseLifecycleState: "PUBLISHED",
          activeArtifacts: [{ versionCode: "3002700" }],
          userFraction: 1,
        },
        {
          name: "3.2.8 (3002800)",
          releaseLifecycleState: "IN_REVIEW",
          activeArtifacts: [{ versionCode: 3002800 }],
          rolloutFraction: 0.2,
        },
      ],
    };
    expect(findReleaseInTrackResponse(body, 3002700)).toEqual({
      state: "PUBLISHED",
      rolloutFraction: 1,
      releaseName: "3.2.7 (3002700)",
    });
    expect(findReleaseInTrackResponse(body, 3002800)).toEqual({
      state: "IN_REVIEW",
      rolloutFraction: 0.2,
      releaseName: "3.2.8 (3002800)",
    });
    expect(findReleaseInTrackResponse(body, 3009999)).toBeNull();
  });

  it("formats Discord embed with role ping, staged headline, and control status", () => {
    const payload = buildDiscordReleasePayload({
      ...SAMPLE_RELEASE,
      rolloutFraction: 0.2,
      updatesRoleId: UPDATES_ROLE,
    });
    expect(payload.content).toBe(`<@&${UPDATES_ROLE}>`);
    expect(payload.allowed_mentions).toEqual({ parse: [], roles: [UPDATES_ROLE] });
    const embed = payload.embeds![0] as { title: string; description: string; fields: Array<{ name: string; value: string }> };
    expect(embed.title).toBe("Vitap Mate 3.2.8 (build 3002800)");
    expect(embed.description).toContain("20% of users on Google Play");
    expect(embed.description).toContain(SAMPLE_RELEASE.githubReleaseUrl);
    expect(embed.fields.map((f) => f.name)).toEqual(["New", "Fixed"]);

    expect(formatReleaseControlStatus(null)).toBe("No tracked release.");
    expect(
      formatReleaseControlStatus({
        versionCode: 3002800,
        versionName: "3.2.8",
        track: "production",
        status: "pending",
        playState: "IN_REVIEW",
        rolloutFraction: 0.2,
        lastCheckedAt: T0,
        lastError: null,
        announcedAt: null,
      }),
    ).toContain("Play: `IN_REVIEW` (20%)");
  });
});

describe("HTTP /internal/releases/register", () => {
  it("enforces RELEASE_TOKEN / INTERNAL_TOKEN and registers idempotently", async () => {
    const t = await setup();
    vi.stubEnv("RELEASE_TOKEN", "rel-secret");
    const post = (body: unknown, token?: string) =>
      t.fetch("/internal/releases/register", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          ...(token ? { authorization: `Bearer ${token}` } : {}),
        },
        body: JSON.stringify(body),
      });

    expect((await post(SAMPLE_RELEASE)).status).toBe(401);
    expect((await post(SAMPLE_RELEASE, TOKENS.MAIL_TOKEN)).status).toBe(401);
    expect((await post(SAMPLE_RELEASE, TOKENS.VERIFIER_TOKEN)).status).toBe(401);

    const created = await post(SAMPLE_RELEASE, "rel-secret");
    expect(created.status).toBe(200);
    expect(await created.json()).toEqual({ ok: true, created: true, status: "pending", versionCode: 3002800 });

    // Re-registering via INTERNAL_TOKEN updates the pending row.
    const updated = await post({ ...SAMPLE_RELEASE, summary: "Updated summary." }, TOKENS.INTERNAL_TOKEN);
    expect(updated.status).toBe(200);
    expect(await updated.json()).toEqual({ ok: true, created: false, status: "pending", versionCode: 3002800 });
    const row = await t.query(internal.releases.getByVersionCode, { versionCode: 3002800 });
    expect(row?.summary).toBe("Updated summary.");
  });
});

describe("Play watcher & multi-channel fan-out", () => {
  it("makes zero network calls when no release is pending or staged", async () => {
    const t = await setup();
    const calls = mockExternalFetch(() => Response.json({}));
    expect(await t.action(internal.releases.pollPlay, {})).toEqual({ checked: 0, announced: 0, updated: 0 });
    expect(calls).toHaveLength(0);
  });

  it("watches IN_REVIEW -> PUBLISHED (20%), fans out once, and edits Discord in place at 100%", async () => {
    const t = await setup();
    vi.stubEnv("PLAY_SERVICE_ACCOUNT_JSON", await testServiceAccountJson());
    vi.stubEnv("PLAY_API_URL", "https://play.test");
    vi.stubEnv("DISCORD_BOT_TOKEN", "bot-test-token");
    vi.stubEnv("DISCORD_API_URL", "https://discord.test/api/v10");
    vi.stubEnv("DISCORD_UPDATES_CHANNEL_ID", UPDATES_CH);
    vi.stubEnv("DISCORD_UPDATES_ROLE_ID", UPDATES_ROLE);
    vi.stubEnv("DISCORD_CROSSPOST_UPDATES", "true");
    vi.stubEnv("GITHUB_TOKEN", "gh-tok");
    vi.stubEnv("GITHUB_REPO", "itsAster0/vitap-mate");
    vi.stubEnv("GITHUB_API_URL", "https://gh.test");

    await t.mutation(internal.releases.register, SAMPLE_RELEASE);

    let playState = "IN_REVIEW";
    let userFraction = 0.2;
    const calls = mockExternalFetch((url, method) => {
      if (url.href === "https://oauth2.test/token") {
        return Response.json({ access_token: "play-access-tok", expires_in: 3600 });
      }
      if (url.origin === "https://play.test" && url.pathname.endsWith("/tracks/production/releases")) {
        return Response.json({
          releases: [{ name: "3.2.8", releaseLifecycleState: playState, activeArtifacts: [{ versionCode: "3002800" }], userFraction }],
        });
      }
      if (url.origin === "https://gh.test" && method === "PATCH") {
        return Response.json({ id: 4242, html_url: SAMPLE_RELEASE.githubReleaseUrl, draft: false });
      }
      if (url.origin === "https://discord.test" && url.pathname.endsWith(`/channels/${UPDATES_CH}/messages`) && method === "POST") {
        return Response.json({ id: RELEASE_MSG });
      }
      if (url.origin === "https://discord.test" && url.pathname.endsWith(`/messages/${RELEASE_MSG}/crosspost`)) {
        return Response.json({ id: RELEASE_MSG });
      }
      if (url.origin === "https://discord.test" && url.pathname.endsWith(`/messages/${RELEASE_MSG}`) && method === "PATCH") {
        return Response.json({ id: RELEASE_MSG });
      }
      return Response.json({ error: "unexpected" }, { status: 404 });
    });

    // 1. IN_REVIEW: recorded, not announced.
    expect(await t.action(internal.releases.pollPlay, {})).toEqual({ checked: 1, announced: 0, updated: 0 });
    expect((await t.query(internal.releases.getByVersionCode, { versionCode: 3002800 }))?.playState).toBe("IN_REVIEW");
    expect((await t.query(api.config.status, {})).versionPolicy.latestBuild).toBeNull();

    // 2. PUBLISHED at 20%: announces across Discord (+ crosspost), GitHub un-draft, versionPolicy.
    playState = "PUBLISHED";
    expect(await t.action(internal.releases.pollPlay, {})).toEqual({ checked: 1, announced: 1, updated: 0 });
    const announcedRow = await t.query(internal.releases.getByVersionCode, { versionCode: 3002800 });
    expect(announcedRow).toMatchObject({
      status: "announced",
      playState: "PUBLISHED",
      rolloutFraction: 0.2,
      discordChannelId: UPDATES_CH,
      discordMessageId: RELEASE_MSG,
      discordCrossposted: true,
      announcedBy: "auto",
    });
    expect(announcedRow?.githubPublishedAt).toBe(T0);

    const cfg = await t.query(api.config.status, {});
    expect(cfg.versionPolicy.latestBuild).toBe(3002800);
    expect(cfg.versionPolicy.latestVersion).toBe("3.2.8");

    const discordPost = calls.find((c) => c.url.endsWith(`/channels/${UPDATES_CH}/messages`) && c.method === "POST");
    expect((discordPost?.body as Record<string, unknown>).allowed_mentions).toEqual({ parse: [], roles: [UPDATES_ROLE] });
    expect((discordPost?.body as { embeds: Array<{ description: string }> }).embeds[0].description).toContain("20%");
    expect(calls.some((c) => c.url.endsWith(`/messages/${RELEASE_MSG}/crosspost`))).toBe(true);
    expect(calls.some((c) => c.url.endsWith("/repos/itsAster0/vitap-mate/releases/4242") && c.method === "PATCH")).toBe(true);

    // 3. Re-poll at same 20% fraction: idempotent (no duplicate Discord/GH calls).
    calls.length = 0;
    expect(await t.action(internal.releases.pollPlay, {})).toEqual({ checked: 1, announced: 0, updated: 0 });
    expect(calls.filter((c) => !c.url.startsWith("https://play.test"))).toHaveLength(0);

    // 4. Rollout widens to 100%: edits existing Discord message in place without role ping.
    advance(600);
    userFraction = 1.0;
    calls.length = 0;
    expect(await t.action(internal.releases.pollPlay, {})).toEqual({ checked: 1, announced: 0, updated: 1 });
    const patchCall = calls.find((c) => c.url.endsWith(`/messages/${RELEASE_MSG}`) && c.method === "PATCH");
    expect(patchCall).toBeDefined();
    expect((patchCall?.body as { embeds: Array<{ description: string }> }).embeds[0].description).toContain("100%");
    expect((patchCall?.body as { content?: string }).content).toBeUndefined();
    expect(calls.some((c) => c.method === "POST" && c.url.includes("discord.test"))).toBe(false);
    expect((await t.query(internal.releases.getByVersionCode, { versionCode: 3002800 }))?.rolloutFraction).toBe(1);
  });

  it("holds auto-announce until RELEASE_MIN_ROLLOUT is met and keeps pending on Discord error", async () => {
    const t = await setup();
    vi.stubEnv("PLAY_SERVICE_ACCOUNT_JSON", await testServiceAccountJson());
    vi.stubEnv("PLAY_API_URL", "https://play.test");
    vi.stubEnv("RELEASE_MIN_ROLLOUT", "1");
    vi.stubEnv("DISCORD_BOT_TOKEN", "bot-test-token");
    vi.stubEnv("DISCORD_API_URL", "https://discord.test/api/v10");
    vi.stubEnv("DISCORD_UPDATES_CHANNEL_ID", UPDATES_CH);

    await t.mutation(internal.releases.register, SAMPLE_RELEASE);
    let fraction = 0.2;
    let failDiscord = true;

    mockExternalFetch((url, method) => {
      if (url.href === "https://oauth2.test/token") return Response.json({ access_token: "tok", expires_in: 3600 });
      if (url.origin === "https://play.test") {
        return Response.json({
          releases: [{ releaseLifecycleState: "PUBLISHED", activeArtifacts: [{ versionCode: "3002800" }], userFraction: fraction }],
        });
      }
      if (url.origin === "https://discord.test" && method === "POST") {
        return failDiscord ? Response.json({ message: "error" }, { status: 500 }) : Response.json({ id: RELEASE_MSG });
      }
      return Response.json({}, { status: 404 });
    });

    // Held back at 20% because RELEASE_MIN_ROLLOUT=1.
    expect(await t.action(internal.releases.pollPlay, {})).toEqual({ checked: 1, announced: 0, updated: 0 });
    expect((await t.query(internal.releases.getByVersionCode, { versionCode: 3002800 }))?.status).toBe("pending");

    // Reaches 100%, Discord returns 500: stays pending with lastError so next poll retries cleanly.
    fraction = 1;
    expect(await t.action(internal.releases.pollPlay, {})).toEqual({ checked: 1, announced: 0, updated: 0 });
    const failedRow = await t.query(internal.releases.getByVersionCode, { versionCode: 3002800 });
    expect(failedRow?.status).toBe("pending");
    expect(failedRow?.lastError).toContain("500");

    // Retry succeeds.
    failDiscord = false;
    expect(await t.action(internal.releases.pollPlay, {})).toEqual({ checked: 1, announced: 1, updated: 0 });
    expect((await t.query(internal.releases.getByVersionCode, { versionCode: 3002800 }))?.status).toBe("announced");
  });

  it("never downgrades versionPolicy.latestBuild when announcing an older build", async () => {
    const t = await setup();
    await t.mutation(internal.config.setVersionPolicy, { latestBuild: 3002900, latestVersion: "3.2.9" });
    await t.mutation(internal.releases.register, SAMPLE_RELEASE);
    const res = await t.action(internal.releases.announce, { versionCode: 3002800, announcedBy: ADMIN_ID });
    expect(res).toMatchObject({ ok: true, alreadyAnnounced: false });
    const vp = (await t.query(api.config.status, {})).versionPolicy;
    expect(vp.latestBuild).toBe(3002900);
    expect(vp.latestVersion).toBe("3.2.9");
  });
});

describe("Discord Control Panel release controls", () => {
  it("configures /control updates-channel, shows Row 5 for pending release, and handles Announce & Skip", async () => {
    const t = await setup();
    const { send } = await setupDiscordEnv(t);
    const calls = mockExternalFetch((url, method) => {
      if (url.pathname.endsWith(`/channels/${CONTROL_CH}/messages`) && method === "POST") {
        return Response.json({ id: PANEL_MSG });
      }
      if (url.pathname.endsWith(`/channels/${UPDATES_CH}/messages`) && method === "POST") {
        return Response.json({ id: RELEASE_MSG });
      }
      if (url.pathname.includes("/messages/") && method === "PATCH") {
        return Response.json({ id: url.pathname.split("/").pop() });
      }
      return Response.json({}, { status: 404 });
    });

    const base = (type: number, userId = ADMIN_ID) => ({
      type,
      guild_id: GUILD_ID,
      channel_id: CONTROL_CH,
      member: { user: { id: userId, username: "owner" } },
    });

    // Non-admin rejected on updates-channel and release buttons.
    const deniedCmd = await send({
      ...base(2, OTHER_ID),
      data: { name: "control", options: [{ type: 1, name: "updates-channel", options: [{ type: 7, name: "channel", value: UPDATES_CH }] }] },
    });
    expect(deniedCmd.data.content).toBe("Only the bot owner can use the control panel.");
    const deniedBtn = await send({ ...base(3, OTHER_ID), data: { custom_id: "ctl:release_announce:3002800", component_type: 2 } });
    expect(deniedBtn.data.content).toBe("Only the bot owner can use the control panel.");

    // Configure updates-channel & role via slash command.
    const cfgReply = await send({
      ...base(2),
      data: {
        name: "control",
        options: [
          {
            type: 1,
            name: "updates-channel",
            options: [
              { type: 7, name: "channel", value: UPDATES_CH },
              { type: 8, name: "role", value: UPDATES_ROLE },
            ],
          },
        ],
      },
    });
    expect(cfgReply.data.content).toContain(`<#${UPDATES_CH}>`);
    expect(cfgReply.data.content).toContain(`<@&${UPDATES_ROLE}>`);

    // Register a pending release and post the Control Panel -> Row 5 appears!
    await t.mutation(internal.releases.register, SAMPLE_RELEASE);
    await send({ ...base(2), data: { name: "control", options: [{ type: 1, name: "panel" }] } });
    const panelPost = calls.find((c) => c.url.endsWith(`/channels/${CONTROL_CH}/messages`) && c.method === "POST");
    const panelBody = panelPost?.body as { components: Array<{ components: Array<{ custom_id: string }> }> };
    expect(panelBody.components).toHaveLength(5);
    expect(panelBody.components[4].components.map((c) => c.custom_id)).toEqual([
      "ctl:release_promote_menu:3002800",
      "ctl:release_announce:3002800",
      "ctl:release_check",
      "ctl:release_skip:3002800",
    ]);

    // Click Promote… -> returns ephemeral menu with Testing, Prod 20%, Prod 100%, Widen -> 100%.
    const promoMenu = await send({ ...base(3), data: { custom_id: "ctl:release_promote_menu:3002800", component_type: 2 } });
    expect(promoMenu.data.flags).toBe(64);
    expect(promoMenu.data.components[0].components.map((c: { custom_id: string }) => c.custom_id)).toEqual([
      "ctl:release_promote:3002800:testing:1",
      "ctl:release_promote:3002800:production:0.2",
      "ctl:release_promote:3002800:production:1",
      "ctl:release_promote:3002800:widen:1",
    ]);

    // Click Announce -> schedules announce, posts to UPDATES_CH with role ping, refreshes panel to 4 rows!
    calls.length = 0;
    const annReply = await send({ ...base(3), data: { custom_id: "ctl:release_announce:3002800", component_type: 2 } });
    expect(annReply.data.content).toContain("Announcing **3.2.8**");
    await drain(t);
    expect(calls.some((c) => c.url.endsWith(`/channels/${UPDATES_CH}/messages`) && c.method === "POST")).toBe(true);
    const panelRefresh = calls.filter((c) => c.url.endsWith(`/messages/${PANEL_MSG}`) && c.method === "PATCH").at(-1);
    expect((panelRefresh?.body as { components: unknown[] }).components).toHaveLength(4);

    // Register a second release and click Skip -> updates panel in place immediately.
    await t.mutation(internal.releases.register, { ...SAMPLE_RELEASE, versionCode: 3002900, versionName: "3.2.9" });
    const skipReply = await send({ ...base(3), data: { custom_id: "ctl:release_skip:3002900", component_type: 2 } });
    expect(skipReply.type).toBe(7);
    expect(skipReply.data.components).toHaveLength(4);
    expect((await t.query(internal.releases.getByVersionCode, { versionCode: 3002900 }))?.status).toBe("skipped");
  });

  it("blocks Play promotion when production is IN_REVIEW and promotes to production rollout=1 when clear", async () => {
    expect(
      findInReviewRelease({
        releases: [
          { name: "3.2.7", releaseLifecycleState: "PUBLISHED", versionCodes: ["3002700"] },
          { name: "3.2.8", releaseLifecycleState: "IN_REVIEW", versionCodes: ["3002800"] },
        ],
      }),
    ).toEqual({ versionCode: 3002800, releaseName: "3.2.8" });

    expect(
      buildPromotedTrackRelease({ name: "3.2.8", inAppUpdatePriority: 2, releaseNotes: [{ language: "en-GB", text: "Notes" }] }, 3002800, 1),
    ).toEqual({
      versionCodes: ["3002800"],
      status: "completed",
      name: "3.2.8",
      inAppUpdatePriority: 2,
      releaseNotes: [{ language: "en-GB", text: "Notes" }],
    });

    const t = await setup();
    await t.mutation(internal.releases.register, SAMPLE_RELEASE);
    vi.stubEnv("PLAY_SERVICE_ACCOUNT_JSON", await testServiceAccountJson());
    vi.stubEnv("PLAY_API_URL", "https://play.test");
    vi.stubEnv("DISCORD_API_URL", "https://discord.test/api/v10");

    let prodState: "IN_REVIEW" | "PUBLISHED" = "IN_REVIEW";
    const calls = mockExternalFetch((url, method) => {
      if (url.href === "https://oauth2.test/token") {
        return Response.json({ access_token: "ya29.test", expires_in: 3600 });
      }
      if (url.href.endsWith("/tracks/production/releases") && method === "GET") {
        return Response.json({
          releases: [{ name: "3.2.7", releaseLifecycleState: prodState, versionCodes: ["3002700"] }],
        });
      }
      if (url.href.endsWith("/edits") && method === "POST") {
        return Response.json({ id: "edit-123" });
      }
      if (url.href.endsWith("/edits/edit-123/tracks/internal") && method === "GET") {
        return Response.json({
          track: "internal",
          releases: [
            {
              name: "3.2.8",
              versionCodes: ["3002800"],
              status: "completed",
              inAppUpdatePriority: 2,
              releaseNotes: [{ language: "en-GB", text: "Notes" }],
            },
          ],
        });
      }
      if (url.href.includes("/edits/edit-123/tracks/") && method === "PUT") {
        return Response.json({ ok: true });
      }
      if (url.href.endsWith("/edits/edit-123:commit") && method === "POST") {
        return Response.json({ id: "edit-123" });
      }
      if (url.href.includes("/webhooks/")) {
        return Response.json({ id: "followup-1" });
      }
      return Response.json({ error: "unexpected" }, { status: 404 });
    });

    // 1. Blocked while production is IN_REVIEW — no edit is ever opened.
    const blocked = await t.action(internal.releases.promote, {
      versionCode: 3002800,
      action: "production",
      rollout: 1,
      actorUserId: ADMIN_ID,
      followupAppId: "999999999999999999",
      followupToken: "tok-1",
    });
    expect(blocked.ok).toBe(false);
    expect(blocked.inReview).toBe(true);
    expect(calls.some((c) => c.url.endsWith("/edits") && c.method === "POST")).toBe(false);

    // 2. Once production is clear, promotes internal -> friends, alpha, beta, production (100%) and commits!
    calls.length = 0;
    prodState = "PUBLISHED";
    const ok = await t.action(internal.releases.promote, {
      versionCode: 3002800,
      action: "production",
      rollout: 1,
      actorUserId: ADMIN_ID,
      followupAppId: "999999999999999999",
      followupToken: "tok-2",
    });
    expect(ok.ok).toBe(true);
    expect(ok.tracks).toEqual(["friends", "alpha", "beta", "production"]);
    expect(ok.rollout).toBe(1);
    expect(calls.filter((c) => c.method === "PUT").map((c) => new URL(c.url).pathname.split("/").pop())).toEqual([
      "friends",
      "alpha",
      "beta",
      "production",
    ]);
    expect(calls.some((c) => c.url.endsWith("/edits/edit-123:commit") && c.method === "POST")).toBe(true);
    expect(calls.some((c) => c.url.includes("/webhooks/999999999999999999/tok-2"))).toBe(true);
  });
});
