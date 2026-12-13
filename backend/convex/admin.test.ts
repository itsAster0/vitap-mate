import { afterEach, describe, expect, it, vi } from "vitest";
import { api, internal } from "./_generated/api";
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
  });
});
