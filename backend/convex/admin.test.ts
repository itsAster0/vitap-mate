import { afterEach, describe, expect, it, vi } from "vitest";
import { api, internal } from "./_generated/api";
import type { Id } from "./_generated/dataModel";
import { parseModuleYamlVersion } from "./lib/githubApi";
import { parseTrackReleases } from "./lib/playApi";
import { advance, codeOf, phone, prove, setup } from "../test/kit";

const toBase64 = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes));

const ADMIN_ID = "123456789012345678";
const OTHER_USER_ID = "999999999999999999";
const ADMIN_ORIGIN = "https://admin.vmate.test";
const GUILD_ID = "111222333444555666";

function stubAdminEnv(overrides?: Record<string, string>) {
  const vars: Record<string, string> = {
    DISCORD_ADMIN_USER_ID: ADMIN_ID,
    DISCORD_APP_ID: "444555666777888999",
    DISCORD_CLIENT_SECRET: "discord-secret-test",
    DISCORD_GUILD_ID: GUILD_ID,
    DISCORD_API_URL: "https://discord.test/api/v10",
    ADMIN_URL: ADMIN_ORIGIN,
    ...overrides,
  };
  for (const [k, v] of Object.entries(vars)) vi.stubEnv(k, v);
}

/** Minimal valid PNG header (24 bytes) claiming `width` x `height` pixels. */
function fakePng(width: number, height: number): Uint8Array {
  const buf = new Uint8Array(32);
  // PNG signature
  buf.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0);
  // IHDR chunk length (13) + "IHDR"
  buf.set([0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52], 8);
  const view = new DataView(buf.buffer);
  view.setUint32(16, width);
  view.setUint32(20, height);
  return buf;
}

describe("admin auth & dashboard API", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
  });

  it("fails closed for unauthenticated, phone, key, wrong-admin, and unconfigured callers", async () => {
    const t = await setup();
    stubAdminEnv();

    // Unauthenticated
    expect(await codeOf(t.query(api.admin.me, {}))).toBe("unauthenticated");
    expect(await codeOf(t.query(api.admin.overview, {}))).toBe("unauthenticated");

    // Regular phone JWT
    const p = await phone(1);
    const { as: asPhone } = await prove(t, p);
    expect(await codeOf(asPhone.query(api.admin.me, {}))).toBe("unauthenticated");
    expect(await codeOf(asPhone.action(api.admin.setFlag, { key: "invite_only", enabled: true }))).toBe("unauthenticated");

    // Extension access-key JWT
    const asKey = t.withIdentity({ subject: "keyhash123", kind: "key" });
    expect(await codeOf(asKey.query(api.admin.me, {}))).toBe("unauthenticated");

    // Admin JWT with wrong Discord user ID
    const asWrongAdmin = t.withIdentity({ subject: OTHER_USER_ID, kind: "admin", name: "intruder" });
    expect(await codeOf(asWrongAdmin.query(api.admin.me, {}))).toBe("unauthenticated");

    // Valid admin JWT works
    const asAdmin = t.withIdentity({ subject: ADMIN_ID, kind: "admin", name: "aster0" });
    expect(await asAdmin.query(api.admin.me, {})).toMatchObject({ userId: ADMIN_ID, username: "aster0" });

    // Admin JWT can NEVER call phone endpoints (identity.ts rejects kind !== undefined)
    expect(await codeOf(asAdmin.query(api.account.view, {}))).toBe("unauthenticated");

    // Fail-closed when DISCORD_ADMIN_USER_ID is unset
    vi.stubEnv("DISCORD_ADMIN_USER_ID", "");
    expect(await codeOf(asAdmin.query(api.admin.me, {}))).toBe("unauthenticated");
  });

  it("completes Discord OAuth login -> callback -> single-use exchange with strict origin & admin checks", async () => {
    const t = await setup();

    // Unconfigured returns 503
    const unconf = await t.fetch("/admin/auth/login", { method: "GET" });
    expect(unconf.status).toBe(503);

    stubAdminEnv();

    // Disallowed origin rejected
    const badOrigin = await t.fetch("/admin/auth/login?origin=https://evil.example", { method: "GET" });
    expect(badOrigin.status).toBe(400);

    // Valid login redirects to Discord with signed state
    const start = await t.fetch(`/admin/auth/login?origin=${encodeURIComponent(ADMIN_ORIGIN)}`, { method: "GET" });
    expect(start.status).toBe(302);
    const discordUrl = new URL(start.headers.get("location")!);
    expect(discordUrl.origin).toBe("https://discord.com");
    expect(discordUrl.searchParams.get("client_id")).toBe("444555666777888999");
    expect(discordUrl.searchParams.get("scope")).toBe("identify");
    expect(discordUrl.searchParams.get("redirect_uri")).toBe("https://vmate.test/admin/auth/callback");
    const state = discordUrl.searchParams.get("state")!;
    expect(state).toContain(".");

    // Tampered state rejected
    const badState = await t.fetch(`/admin/auth/callback?code=abc&state=${encodeURIComponent(state + "x")}`, { method: "GET" });
    expect(badState.status).toBe(400);

    // Mock Discord API: non-admin user gets redirected with ?auth_error=forbidden
    let discordUser = { id: OTHER_USER_ID, username: "student" };
    vi.stubGlobal("fetch", async (input: string | URL | Request) => {
      const url = new URL(typeof input === "string" || input instanceof URL ? input : input.url);
      if (url.pathname.endsWith("/oauth2/token")) {
        return Response.json({ access_token: "discord-access-tok" });
      }
      if (url.pathname.endsWith("/users/@me")) {
        return Response.json(discordUser);
      }
      return new Response("not found", { status: 404 });
    });

    const forbiddenCb = await t.fetch(`/admin/auth/callback?code=oauthcode1&state=${encodeURIComponent(state)}`, { method: "GET" });
    expect(forbiddenCb.status).toBe(302);
    expect(forbiddenCb.headers.get("location")).toBe(`${ADMIN_ORIGIN}/?auth_error=forbidden`);

    // Admin user succeeds and gets a one-time code
    discordUser = { id: ADMIN_ID, username: "aster0" };
    const okCb = await t.fetch(`/admin/auth/callback?code=oauthcode2&state=${encodeURIComponent(state)}`, { method: "GET" });
    expect(okCb.status).toBe(302);
    const cbRedirect = new URL(okCb.headers.get("location")!);
    expect(cbRedirect.origin).toBe(ADMIN_ORIGIN);
    const oneTimeCode = cbRedirect.searchParams.get("code")!;
    expect(oneTimeCode.length).toBeGreaterThanOrEqual(32);

    // CORS preflight allows configured admin origin, omits disallowed origin
    const preflightOk = await t.fetch("/admin/auth/exchange", { method: "OPTIONS", headers: { origin: ADMIN_ORIGIN } });
    expect(preflightOk.headers.get("access-control-allow-origin")).toBe(ADMIN_ORIGIN);
    const preflightEvil = await t.fetch("/admin/auth/exchange", { method: "OPTIONS", headers: { origin: "https://evil.example" } });
    expect(preflightEvil.headers.get("access-control-allow-origin")).toBeNull();

    // Exchange code for ES256 admin JWT
    const exchange = await t.fetch("/admin/auth/exchange", {
      method: "POST",
      headers: { "content-type": "application/json", origin: ADMIN_ORIGIN },
      body: JSON.stringify({ code: oneTimeCode }),
    });
    expect(exchange.status).toBe(200);
    expect(exchange.headers.get("access-control-allow-origin")).toBe(ADMIN_ORIGIN);
    const payload = (await exchange.json()) as { jwt: string; expiresAt: number; user: { id: string; username: string } };
    expect(payload.user).toEqual({ id: ADMIN_ID, username: "aster0" });
    expect(payload.jwt.split(".")).toHaveLength(3);
    const claims = JSON.parse(atob(payload.jwt.split(".")[1].replace(/-/g, "+").replace(/_/g, "/")));
    expect(claims).toMatchObject({ sub: ADMIN_ID, kind: "admin", name: "aster0", aud: "vmate" });

    // Replaying the same one-time code fails with 401
    const replay = await t.fetch("/admin/auth/exchange", {
      method: "POST",
      headers: { "content-type": "application/json", origin: ADMIN_ORIGIN },
      body: JSON.stringify({ code: oneTimeCode }),
    });
    expect(replay.status).toBe(401);

    // Expired state fails after 10 minutes
    advance(601);
    const expiredCb = await t.fetch(`/admin/auth/callback?code=oauthcode3&state=${encodeURIComponent(state)}`, { method: "GET" });
    expect(expiredCb.status).toBe(400);
  });

  it("manages Control Panel, Invites, Community CMS, Feedback, and Releases end-to-end", async () => {
    const t = await setup();
    stubAdminEnv();
    const asAdmin = t.withIdentity({ subject: ADMIN_ID, kind: "admin", name: "aster0" });

    // 1. Control Panel: version policy, kill-switch, notice, flags
    await asAdmin.action(api.admin.setVersionPolicy, { minBuild: 3002500, latestBuild: 3002700, latestVersion: "3.2.7" });
    await asAdmin.action(api.admin.setKillSwitch, { scope: "page:marks", title: "Marks down", message: "VTOP changed marks." });
    await asAdmin.action(api.admin.upsertNotice, {
      noticeId: "maint",
      severity: "warning",
      title: "Maintenance",
      shortMessage: "VTOP is slow.",
    });
    await asAdmin.action(api.admin.setInviteOnly, {
      enabled: true,
      message: "Join Discord",
      discordUrl: "https://discord.gg/vitapmate",
    });

    const ov = await asAdmin.query(api.admin.overview, {});
    expect(ov.config.versionPolicy.latestVersion).toBe("3.2.7");
    expect(ov.config.killSwitches.map((k) => k.scope)).toContain("page:marks");
    expect(ov.config.notices.map((n) => n.id)).toContain("maint");
    expect(ov.flags.inviteOnly).toBe(true);
    expect(ov.flags.discordUrl).toBe("https://discord.gg/vitapmate");

    await asAdmin.action(api.admin.clearKillSwitch, { scope: "page:marks" });
    await asAdmin.action(api.admin.removeNotice, { noticeId: "maint" });
    const afterClear = await asAdmin.query(api.admin.overview, {});
    expect(afterClear.config.killSwitches).toEqual([]);
    expect(afterClear.config.notices).toEqual([]);

    // 2. Invites & Auto-accept
    await asAdmin.action(api.admin.allowRegnos, { regnos: ["22BCE0001", "22BCE0002"], note: "batch 1" });
    await asAdmin.action(api.admin.setAutoAccept, { enabled: true, count: 5 });
    const inv = await asAdmin.query(api.admin.invites, { search: "0001", lookupRegno: "22BCE0001" });
    expect(inv.totalInvites).toBe(2);
    expect(inv.invites).toHaveLength(1);
    expect(inv.lookup?.invited).toBe(true);
    expect(inv.autoAccept.active).toBe(true);
    expect(inv.autoAccept.remaining).toBe(5);

    await asAdmin.action(api.admin.revokeRegno, { regno: "22BCE0002" });
    const invAfter = await asAdmin.query(api.admin.invites, {});
    expect(invAfter.totalInvites).toBe(1);

    // 3. Community CMS: add project directly, upload icon, preview, publish
    const added = (await asAdmin.action(api.admin.communityAddProject, {
      name: "Grade Calc",
      maker: "Aster",
      description: "Calculates GPA fast.",
      kind: "tool",
      url: "https://calc.example.com",
    })) as { projectId: string; revision: number };
    expect(added.projectId).toHaveLength(8);

    // Invalid icon rejected
    expect(
      await codeOf(
        asAdmin.action(api.admin.communityUploadIcon, {
          target: { project: added.projectId },
          base64: toBase64(new Uint8Array([1, 2, 3, 4])),
        }),
      ),
    ).toBe("bad_request");

    // Valid 256x256 PNG accepted
    const uploaded = await asAdmin.action(api.admin.communityUploadIcon, {
      target: { project: added.projectId },
      base64: toBase64(fakePng(256, 256)),
      tint: "#3b82f6",
    });
    expect(uploaded.icon).toMatch(/^[0-9a-f]{32}$/);

    const prev = await asAdmin.action(api.admin.communityStartPreview, {});
    expect(prev.code).toHaveLength(8);

    const commDraft = await asAdmin.query(api.admin.community, {});
    expect(commDraft.unpublishedChanges.length).toBeGreaterThan(0);
    expect(commDraft.preview?.code).toBe(prev.code);

    const pub = (await asAdmin.action(api.admin.communityPublish, { revision: commDraft.draftRevision })) as { ok: boolean };
    expect(pub.ok).toBe(true);

    const livePage = await t.query(api.community.page, {});
    expect(livePage.sections[0]?.projects[0]?.name).toBe("Grade Calc");
    expect(livePage.sections[0]?.projects[0]?.icon).toBe(uploaded.icon);

    // 4. Feedback inbox & reply
    const p = await phone(2);
    const { as: asStudent } = await prove(t, p, "22BCE0001");
    const created = await asStudent.mutation(api.feedback.create, {
      flow: "test",
      category: "bug",
      title: "Timetable blank",
      body: "Screen is empty on Monday.",
    });

    const fbList = await asAdmin.query(api.admin.feedbackList, { status: "open" });
    expect(fbList.counts.open).toBe(1);
    expect(fbList.threads[0]?.shortId).toBe(created.shortId);

    await asAdmin.action(api.admin.feedbackReply, { shortId: created.shortId, body: "Fixed in next build!", status: "planned" });
    const fbDetail = await asAdmin.query(api.admin.feedbackThread, { shortId: created.shortId });
    expect(fbDetail?.status).toBe("planned");
    expect(fbDetail?.messages).toHaveLength(2);
    expect(fbDetail?.messages[1]?.sender).toBe("dev");

    await asAdmin.action(api.admin.feedbackSetStatus, { shortId: created.shortId, status: "resolved" });
    const fbResolved = await asAdmin.query(api.admin.feedbackThread, { shortId: created.shortId });
    expect(fbResolved?.status).toBe("resolved");

    // 5. Releases list & skip
    await t.mutation(internal.releases.register, {
      versionCode: 3002700,
      versionName: "3.2.7",
      summary: "Bug fixes",
      sections: [{ title: "Fixes", items: ["Fixed timetable"] }],
    });
    const rels = await asAdmin.query(api.admin.releases, {});
    expect(rels).toHaveLength(1);
    expect(rels[0]?.status).toBe("pending");

    await asAdmin.action(api.admin.releaseSkip, { versionCode: 3002700 });
    const relsAfter = await asAdmin.query(api.admin.releases, {});
    expect(relsAfter[0]?.status).toBe("skipped");

    // Audit log recorded the admin actions above
    const logRows = await asAdmin.query(api.admin.auditLog, { limit: 20 });
    expect(logRows.length).toBeGreaterThanOrEqual(8);
    expect(logRows[0]?.action).toBe("releases.skip");
    expect(logRows[0]?.actorName).toBe("aster0");
  });

  it("inspects accounts, runs support actions without leaking secrets, and serves analytics & health", async () => {
    const t = await setup();
    stubAdminEnv({
      ENGINE_URL: "https://engine.test",
      VERIFIER_URL: "https://verifier.test",
      PROXY_URL: "https://proxy.test",
      VTOP_PROBE_URL: "https://vtop.test/vtop/login",
    });
    const asAdmin = t.withIdentity({ subject: ADMIN_ID, kind: "admin", name: "aster0" });

    const p1 = await phone(10);
    const { as: asStudent } = await prove(t, p1, "23BCE1001");
    await asStudent.mutation(api.devices.update, { flow: "f1", label: "Pixel 9", fcmToken: "fcm-token-secret-123" });
    await asStudent.action(api.keys.create, { flow: "f2", label: "Claude MCP" });

    // Seed sealedSession, signIn, and feedback diagnostics for inspection
    await t.run(async (ctx) => {
      const acc = (await ctx.db.query("accounts").collect()).find((a) => a.regno === "23BCE1001");
      if (!acc) throw new Error("missing account");
      await ctx.db.patch(acc._id, {
        sealedSession: "ciphertext-never-exposed",
        sessionSavedAt: Math.floor(Date.now() / 1000),
        sessionSource: "phone",
      });
      await ctx.db.insert("signIns", {
        accountId: acc._id,
        at: Math.floor(Date.now() / 1000),
        by: "phone",
        ok: false,
        reason: "vtop_down",
      });
    });

    await asStudent.mutation(api.feedback.create, {
      flow: "f3",
      category: "bug",
      title: "Marks crash",
      body: "Crashes on open",
      diagnostics: { appVersion: "26.12.2", buildCode: 26121401, route: "direct", platform: "android", osVersion: "15" },
    });

    const list = await asAdmin.query(api.admin.accounts, { search: "1001" });
    expect(list.summary.all).toBe(1);
    expect(list.accounts[0]).toMatchObject({
      regno: "23BCE1001",
      deviceCount: 1,
      fcmCount: 1,
      keyCount: 1,
      mcpKeys: 1,
      hasSession: true,
      openFeedbackCount: 1,
    });

    const detail = await asAdmin.query(api.admin.accountDetail, { regno: "23bce1001" });
    expect(detail).not.toBeNull();
    expect(detail?.hasSession).toBe(true);
    expect(JSON.stringify(detail)).not.toContain("ciphertext-never-exposed");
    expect(JSON.stringify(detail)).not.toContain("fcm-token-secret-123");
    expect(detail?.devices[0]?.hasFcmToken).toBe(true);
    expect(detail?.keys).toHaveLength(1);
    expect(detail?.signIns[0]?.reason).toBe("vtop_down");
    expect(detail?.feedbackThreads).toHaveLength(1);

    // Analytics & System Health
    const analytics = await asAdmin.query(api.admin.analytics, { days: 30 });
    expect(analytics.summary.totalAccounts).toBe(1);
    expect(analytics.summary.fcmRate).toBe(100);
    expect(analytics.adoption.hasMcpKey).toBe(1);
    expect(analytics.dailySignups).toHaveLength(30);
    expect(analytics.feedbackByBuild[0]).toMatchObject({ buildCode: 26121401, bugs: 1, open: 1 });

    const health = await asAdmin.query(api.admin.systemHealth, {});
    expect(health.env).toMatchObject({ engine: true, verifier: true, proxy: true });
    expect(health.queues.signIns24h.failed).toBe(1);
    expect(health.queues.signIns24h.topReasons[0]?.reason).toBe("vtop_down");

    // Service probes & manual sweep
    vi.stubGlobal("fetch", async (input: string | URL | Request) => {
      const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
      if (url.includes("verifier.test")) return new Response("down", { status: 503 });
      return new Response("ok", { status: 200 });
    });
    const probe = await asAdmin.action(api.admin.probeServices, {});
    expect(probe.services.find((s) => s.id === "engine")?.ok).toBe(true);
    expect(probe.services.find((s) => s.id === "verifier")?.ok).toBe(false);
    expect(probe.services.find((s) => s.id === "proxy")?.ok).toBe(true);
    expect(probe.services.find((s) => s.id === "vtop")?.ok).toBe(true);

    expect(await asAdmin.action(api.admin.runSweep, { kind: "fiveMinutes" })).toEqual({ ok: true, kind: "fiveMinutes" });

    // Support actions: clear session, revoke key, unlink device, send custom push (FCM off & FCM on)
    expect(
      await asAdmin.action(api.admin.accountSendPush, {
        regno: "23BCE1001",
        deviceId: p1.deviceId,
        title: "Hello",
        body: "Custom body",
        open: "updates",
      }),
    ).toEqual({
      ok: false,
      outcome: "off",
      sent: 0,
      total: 1,
      results: [{ deviceId: p1.deviceId, label: "Pixel 9", outcome: "off" }],
    });

    // Enable FCM with a real test key and verify custom push delivery + payload shape + all-device targeting.
    const fcmPair = (await crypto.subtle.generateKey(
      { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
      true,
      ["sign"],
    )) as CryptoKeyPair;
    const fcmPkcs8 = new Uint8Array(await crypto.subtle.exportKey("pkcs8", fcmPair.privateKey));
    const fcmPem = `-----BEGIN PRIVATE KEY-----\n${btoa(String.fromCharCode(...fcmPkcs8))}\n-----END PRIVATE KEY-----`;
    vi.stubEnv(
      "FIREBASE_CREDENTIALS_JSON",
      JSON.stringify({ client_email: "fcm@test.iam", private_key: fcmPem, project_id: "proj", token_uri: "https://oauth.test/token" }),
    );
    vi.stubEnv("FCM_URL", "https://fcm.test");
    const sentPayloads: Array<Record<string, unknown>> = [];
    vi.stubGlobal("fetch", async (input: string | URL | Request, init?: RequestInit) => {
      const url = typeof input === "string" || input instanceof URL ? String(input) : input.url;
      if (url === "https://oauth.test/token") return Response.json({ access_token: "fcm-tok", expires_in: 3600 });
      sentPayloads.push(JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>);
      return new Response("{}", { status: 200 });
    });

    expect(
      await asAdmin.action(api.admin.accountSendPush, {
        regno: "23BCE1001",
        title: "Exam update",
        body: "Check the new schedule",
        open: "exams",
        tag: "exam-notice",
      }),
    ).toEqual({
      ok: true,
      outcome: "sent",
      sent: 1,
      total: 1,
      results: [{ deviceId: p1.deviceId, label: "Pixel 9", outcome: "sent" }],
    });
    expect(sentPayloads).toHaveLength(1);
    expect(sentPayloads[0]).toMatchObject({
      message: {
        token: "fcm-token-secret-123",
        notification: { title: "Exam update", body: "Check the new schedule" },
        data: { kind: "notification", title: "Exam update", body: "Check the new schedule", open: "exams", tag: "exam-notice" },
        android: { priority: "HIGH", ttl: "86400s", notification: { channel_id: "general", tag: "exam-notice" } },
      },
    });
    vi.stubEnv("FIREBASE_CREDENTIALS_JSON", "");

    expect(await asAdmin.action(api.admin.accountClearSession, { regno: "23BCE1001" })).toEqual({ ok: true, regno: "23BCE1001" });
    const keyId = detail!.keys[0]!.id as Id<"accessKeys">;
    expect(await asAdmin.action(api.admin.accountRevokeKey, { regno: "23BCE1001", keyId })).toEqual({
      ok: true,
      regno: "23BCE1001",
    });
    expect(await asAdmin.action(api.admin.accountUnlinkDevice, { regno: "23BCE1001", deviceId: p1.deviceId })).toEqual({
      ok: true,
      regno: "23BCE1001",
    });

    const after = await asAdmin.query(api.admin.accountDetail, { regno: "23BCE1001" });
    expect(after?.hasSession).toBe(false);
    expect(after?.keys).toHaveLength(0);
    expect(after?.devices).toHaveLength(0);
  });

  it("fetches GitHub CI status, enforces testBuild production block, and parses Play/module metadata", async () => {
    const t = await setup();
    stubAdminEnv({
      GITHUB_TOKEN: "gh-tok-test",
      GITHUB_REPO: "itsAster0/vitap-mate",
      GITHUB_API_URL: "https://gh.test",
    });
    const asAdmin = t.withIdentity({ subject: ADMIN_ID, kind: "admin", name: "aster0" });

    expect(parseModuleYamlVersion('  versionCode: 26121401\n  versionName: "26.12.2"\n')).toEqual({
      versionCode: 26121401,
      versionName: "26.12.2",
    });
    expect(
      parseTrackReleases({
        releases: [
          {
            name: "26.12.2",
            releaseLifecycleState: "PUBLISHED",
            status: "inProgress",
            userFraction: 0.25,
            versionCodes: ["26121401"],
          },
        ],
      }),
    ).toEqual([
      {
        versionCodes: [26121401],
        releaseName: "26.12.2",
        state: "PUBLISHED",
        rolloutFraction: 0.25,
        status: "inProgress",
      },
    ]);

    // testBuild targeting production is hard-blocked before any network call
    const blocked = (await asAdmin.action(api.admin.ciTriggerRelease, {
      upload: true,
      track: "production",
      testBuild: true,
    })) as { ok: boolean; error?: string };
    expect(blocked.ok).toBe(false);
    expect(blocked.error).toContain("production");

    let dispatchedBody: Record<string, unknown> | null = null;
    vi.stubGlobal("fetch", async (input: string | URL | Request, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
      if (url.includes("/actions/workflows/android-release.yml/runs")) {
        return Response.json({
          workflow_runs: [
            {
              id: 777,
              name: "App Release",
              status: "completed",
              conclusion: "success",
              event: "workflow_dispatch",
              head_branch: "main",
              head_sha: "abcdef1234567890",
              head_commit: { message: "feat: dashboard\n\ndetails" },
              html_url: "https://github.com/itsAster0/vitap-mate/actions/runs/777",
              created_at: "2026-12-14T00:00:00Z",
              updated_at: "2026-12-14T00:10:00Z",
            },
          ],
        });
      }
      if (url.includes("/contents/app/module.yaml")) {
        return Response.json({
          content: btoa('    versionCode: 26121401\n    versionName: "26.12.2"\n'),
        });
      }
      if (url.includes("/dispatches")) {
        dispatchedBody = JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>;
        return new Response(null, { status: 204 });
      }
      return new Response("not found", { status: 404 });
    });

    const ci = (await asAdmin.action(api.admin.ciStatus, {})) as {
      ok: boolean;
      configured: boolean;
      mainVersion: { versionCode: number; versionName: string } | null;
      runs: Array<{ id: number; commitTitle: string | null }>;
    };
    expect(ci.ok).toBe(true);
    expect(ci.configured).toBe(true);
    expect(ci.mainVersion).toEqual({ versionCode: 26121401, versionName: "26.12.2" });
    expect(ci.runs[0]?.commitTitle).toBe("feat: dashboard");

    const trig = (await asAdmin.action(api.admin.ciTriggerRelease, {
      upload: true,
      track: "internal",
      testBuild: true,
      testerNote: "Testing new attendance UI",
    })) as { ok: boolean; configured: boolean };
    expect(trig.ok).toBe(true);
    expect(dispatchedBody).toEqual({
      ref: "main",
      inputs: {
        upload: "true",
        track: "internal",
        rollout: "0.2",
        test_build: "true",
        tester_note: "Testing new attendance UI",
      },
    });

    // Cached Play tracks query returns updates.json version codes even before first Play refresh
    const playInfo = await asAdmin.query(api.admin.playTracks, {});
    expect(playInfo.githubConfigured).toBe(true);
    expect(playInfo.updatesGuideCodes.length).toBeGreaterThan(0);
    expect(playInfo.snapshot).toBeNull();
  });

  it("supports scheduled notices, incident playbooks, Discord wiring, panel posting, and guides", async () => {
    const t = await setup();
    stubAdminEnv({
      DISCORD_BOT_TOKEN: "bot-tok-test",
      DISCORD_UPDATES_CHANNEL_ID: "222333444555666777",
    });
    const asAdmin = t.withIdentity({ subject: ADMIN_ID, kind: "admin", name: "aster0" });

    // 1. Scheduled notice: hidden from public `config:status` until `startsAt`, visible in `overview.allNotices`
    const nowSecs = Math.floor(Date.now() / 1000);
    await asAdmin.action(api.admin.upsertNotice, {
      noticeId: "exam-week",
      severity: "info",
      title: "FAT exams next week",
      shortMessage: "Check your hall tickets.",
      startsAt: nowSecs + 3600,
      expiresAt: nowSecs + 7200,
    });
    const publicCfg = await t.query(api.config.status, {});
    expect(publicCfg.notices.some((n) => n.id === "exam-week")).toBe(false);

    const ov = await asAdmin.query(api.admin.overview, {});
    const scheduled = ov.allNotices.find((n) => n.id === "exam-week");
    expect(scheduled).toMatchObject({ id: "exam-week", scheduled: true, startsAt: nowSecs + 3600 });

    // Reject startsAt >= expiresAt
    expect(
      await codeOf(
        asAdmin.action(api.admin.upsertNotice, {
          noticeId: "bad-sched",
          severity: "info",
          title: "Bad",
          shortMessage: "Bad",
          startsAt: nowSecs + 5000,
          expiresAt: nowSecs + 4000,
        }),
      ),
    ).toBe("bad_request");

    // 2. Incident playbooks: apply + clear atomically
    const applied = await asAdmin.action(api.admin.applyPlaybook, {
      name: "VTOP Maintenance",
      scopes: ["vtop_all", "page:marks"],
      expiresAt: nowSecs + 3600,
      notice: {
        noticeId: "vtop-maint",
        severity: "warning",
        title: "VTOP maintenance",
        shortMessage: "VTOP is temporarily down.",
      },
    });
    expect(applied).toEqual({ noticeId: "vtop-maint", scopes: ["vtop_all", "page:marks"] });
    const afterApply = await t.query(api.config.status, {});
    expect(afterApply.killSwitches.map((k) => k.scope).sort()).toEqual(["page:marks", "vtop_all"]);
    expect(afterApply.notices.some((n) => n.id === "vtop-maint")).toBe(true);

    const cleared = await asAdmin.action(api.admin.clearPlaybook, {
      scopes: ["vtop_all", "page:marks"],
      noticeId: "vtop-maint",
    });
    expect(cleared).toEqual({ clearedScopes: ["vtop_all", "page:marks"], removedNotice: true });
    const afterClear = await t.query(api.config.status, {});
    expect(afterClear.killSwitches).toEqual([]);
    expect(afterClear.notices.some((n) => n.id === "vtop-maint")).toBe(false);

    // 3. Discord config & panel posting
    const initialDc = await asAdmin.query(api.admin.discordConfig, {});
    expect(initialDc.botConfigured).toBe(true);
    expect(initialDc.envFallbacks.updatesChannelId).toBe("222333444555666777");

    await asAdmin.action(api.admin.setDiscordConfig, {
      requestChannelIds: ["333444555666777888"],
      reviewChannelId: "444555666777888999",
      updatesChannelId: "555666777888999000",
      updatesRoleId: "666777888999000111",
      feedbackChannelId: "777888999000111222",
      communityChannelId: "888999000111222333",
      communityRoleId: "111222333444555666",
    });
    const savedDc = await asAdmin.query(api.admin.discordConfig, {});
    expect(savedDc).toMatchObject({
      requestChannelIds: ["333444555666777888"],
      reviewChannelId: "444555666777888999",
      updatesChannelId: "555666777888999000",
      updatesRoleId: "666777888999000111",
      feedbackChannelId: "777888999000111222",
      communityChannelId: "888999000111222333",
      communityRoleId: "111222333444555666",
    });

    // Invalid snowflake rejected
    expect(
      await codeOf(asAdmin.action(api.admin.setDiscordConfig, { reviewChannelId: "not-a-snowflake" })),
    ).toBe("bad_request");

    // Post invite panel & verify channel added to requestChannelIds
    const postedUrls: string[] = [];
    vi.stubGlobal("fetch", async (input: string | URL | Request) => {
      postedUrls.push(typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url);
      return Response.json({ id: "999000111222333444" });
    });
    const posted = await asAdmin.action(api.admin.postDiscordPanel, {
      kind: "invite",
      channelId: "999888777666555444",
    });
    expect(posted).toEqual({ ok: true, messageId: "999000111222333444" });
    expect(postedUrls[0]).toContain("/channels/999888777666555444/messages");
    const dcAfterPanel = await asAdmin.query(api.admin.discordConfig, {});
    expect(dcAfterPanel.requestChannelIds).toContain("999888777666555444");

    // Backfill community maker role through admin action
    const backfill = await asAdmin.action(api.admin.communityBackfillRoles, {});
    expect(backfill).toEqual({
      ok: true,
      guildId: "111222333444555666",
      roleId: "111222333444555666",
      total: 0,
      assigned: 0,
      failed: [],
    });

    // 4. Deployed guides query
    const guides = await asAdmin.query(api.admin.guides, {});
    expect(guides.updates.schema).toBe(1);
    expect(guides.forwarding.schema).toBe(1);
  });
});
