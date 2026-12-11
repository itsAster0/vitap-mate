// Invite-only feature flag, allowlist, server-side token/caller enforcement, legacy linked devices,
// and revocation.

import { afterEach, describe, expect, it, vi } from "vitest";
import { REGNO, advance, codeOf, phone, prove, setup } from "../test/kit";
import { api, internal } from "./_generated/api";

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

describe("access:check feature flag and invites", () => {
  it("allows everyone when invite_only is absent or disabled", async () => {
    const t = await setup();
    expect(await t.query(api.access.check, {})).toEqual({
      inviteOnly: false,
      allowed: true,
      message: null,
      discordUrl: null,
      serverInviteOnly: false,
      serverAllowed: true,
      serverMessage: null,
      flags: {},
    });
    expect(await t.query(api.access.check, { regno: "22bce0001" })).toEqual({
      inviteOnly: false,
      allowed: true,
      message: null,
      discordUrl: null,
      serverInviteOnly: false,
      serverAllowed: true,
      serverMessage: null,
      flags: {},
    });

    await t.mutation(internal.access.setInviteOnly, { enabled: false, message: "ignored while off" });
    expect(await t.query(api.access.check, { regno: "22bce0001" })).toEqual({
      inviteOnly: false,
      allowed: true,
      message: null,
      discordUrl: null,
      serverInviteOnly: false,
      serverAllowed: true,
      serverMessage: null,
      flags: { invite_only: false },
    });
  });

  it("gates uninvited students, normalizes regnos, and always allows demo", async () => {
    const t = await setup();
    await t.mutation(internal.access.setInviteOnly, { enabled: true, message: "Ask for an invite in Discord." });

    // No regno sent: reveals flag + message without requiring identity.
    expect(await t.query(api.access.check, {})).toEqual({
      inviteOnly: true,
      allowed: false,
      message: "Ask for an invite in Discord.",
      discordUrl: null,
      serverInviteOnly: true,
      serverAllowed: false,
      serverMessage: "Ask for an invite in Discord.",
      flags: { invite_only: true },
    });
    expect(await t.query(api.access.check, { regno: "22bce0001" })).toEqual({
      inviteOnly: true,
      allowed: false,
      message: "Ask for an invite in Discord.",
      discordUrl: null,
      serverInviteOnly: true,
      serverAllowed: false,
      serverMessage: "Ask for an invite in Discord.",
      flags: { invite_only: true },
    });
    // Demo account always passes so Play Store review works.
    expect(await t.query(api.access.check, { regno: "demo2026" })).toEqual({
      inviteOnly: true,
      allowed: true,
      message: null,
      discordUrl: null,
      serverInviteOnly: true,
      serverAllowed: true,
      serverMessage: null,
      flags: { invite_only: true },
    });

    // Adding to invites (lowercase + whitespace) allows immediately and is idempotent.
    expect(await t.mutation(internal.access.allow, { regnos: [" 22bce0001 ", "22BCE0001"], note: "batch 1" })).toEqual({
      added: ["22BCE0001"],
    });
    expect(await t.query(api.access.check, { regno: "22bce0001" })).toEqual({
      inviteOnly: true,
      allowed: true,
      message: null,
      discordUrl: null,
      serverInviteOnly: true,
      serverAllowed: true,
      serverMessage: null,
      flags: { invite_only: true },
    });

    // Turning the flag off opens access without deleting invites.
    await t.mutation(internal.access.setInviteOnly, { enabled: false });
    expect(await t.query(api.access.check, { regno: "22BCE9999" })).toEqual({
      inviteOnly: false,
      allowed: true,
      message: null,
      discordUrl: null,
      serverInviteOnly: false,
      serverAllowed: true,
      serverMessage: null,
      flags: { invite_only: false },
    });
  });

  it("validates, pre-configures, preserves, and always exposes discordUrl for client caching", async () => {
    const t = await setup();
    // Pre-configure Discord link before invite_only is enabled.
    expect(await t.mutation(internal.access.setDiscordUrl, { url: "  https://discord.gg/vitapmate/  " })).toEqual({
      discordUrl: "https://discord.gg/vitapmate",
    });
    // Exposed even while invite_only is off so clients can cache the live link.
    expect(await t.query(api.access.check, {})).toEqual({
      inviteOnly: false,
      allowed: true,
      message: null,
      discordUrl: "https://discord.gg/vitapmate",
      serverInviteOnly: false,
      serverAllowed: true,
      serverMessage: null,
      flags: { invite_only: false },
    });

    // Turning invite_only on without passing discordUrl preserves the pre-configured link.
    expect(await t.mutation(internal.access.setInviteOnly, { enabled: true, message: "Join Discord" })).toEqual({
      enabled: true,
      message: "Join Discord",
      discordUrl: "https://discord.gg/vitapmate",
    });
    expect(await t.query(api.access.check, {})).toEqual({
      inviteOnly: true,
      allowed: false,
      message: "Join Discord",
      discordUrl: "https://discord.gg/vitapmate",
      serverInviteOnly: true,
      serverAllowed: false,
      serverMessage: "Join Discord",
      flags: { invite_only: true },
    });
    expect(await t.query(api.access.check, { regno: "demo2026" })).toEqual({
      inviteOnly: true,
      allowed: true,
      message: null,
      discordUrl: "https://discord.gg/vitapmate",
      serverInviteOnly: true,
      serverAllowed: true,
      serverMessage: null,
      flags: { invite_only: true },
    });

    // Allowed students also receive discordUrl so About/Credits stays up to date.
    await t.mutation(internal.access.allow, { regnos: ["22BCE0001"] });
    expect(await t.query(api.access.check, { regno: "22BCE0001" })).toEqual({
      inviteOnly: true,
      allowed: true,
      message: null,
      discordUrl: "https://discord.gg/vitapmate",
      serverInviteOnly: true,
      serverAllowed: true,
      serverMessage: null,
      flags: { invite_only: true },
    });

    // Updating discordUrl via setDiscordUrl preserves enabled, enabledAt, and message.
    const before = await t.run((ctx) => ctx.db.query("featureFlags").first());
    advance(15);
    expect(await t.mutation(internal.access.setDiscordUrl, { url: "https://discord.com/invite/vitap-2" })).toEqual({
      discordUrl: "https://discord.com/invite/vitap-2",
    });
    const after = await t.run((ctx) => ctx.db.query("featureFlags").first());
    expect(after?.enabled).toBe(true);
    expect(after?.enabledAt).toBe(before?.enabledAt);
    expect(after?.message).toBe("Join Discord");
    expect(await t.query(api.access.check, { regno: "22BCE9999" })).toMatchObject({
      discordUrl: "https://discord.com/invite/vitap-2",
    });

    // discordapp.com/invite is accepted; non-https / non-Discord URLs are rejected.
    expect(await t.mutation(internal.access.setDiscordUrl, { url: "https://discordapp.com/invite/legacy" })).toEqual({
      discordUrl: "https://discordapp.com/invite/legacy",
    });
    for (const bad of [
      "http://discord.gg/vitapmate",
      "https://evil.test/vitapmate",
      "https://discord.com/channels/123",
      "https://discord.gg/",
      "not-a-url",
    ]) {
      expect(await codeOf(t.mutation(internal.access.setDiscordUrl, { url: bad }))).toBe("bad_request");
    }

    // Empty string clears discordUrl via setInviteOnly or setDiscordUrl.
    expect(await t.mutation(internal.access.setInviteOnly, { enabled: true, message: "Join Discord", discordUrl: "" })).toEqual({
      enabled: true,
      message: "Join Discord",
      discordUrl: null,
    });
    expect(await t.query(api.access.check, { regno: "22BCE9999" })).toMatchObject({ discordUrl: null });

    // Omitting message on setInviteOnly preserves the existing message; empty string clears it.
    expect(await t.mutation(internal.access.setInviteOnly, { enabled: true })).toMatchObject({ message: "Join Discord" });
    expect(await t.mutation(internal.access.setInviteOnly, { enabled: true, message: "" })).toMatchObject({ message: null });
  });

  it("exposes arbitrary featureFlags via access:check and toggles them with setFlag", async () => {
    const t = await setup();
    expect(await t.query(api.access.check, {})).toMatchObject({ flags: {} });

    expect(await codeOf(t.mutation(internal.access.setFlag, { key: "   ", enabled: true }))).toBe("bad_request");

    expect(await t.mutation(internal.access.setFlag, { key: " server_features ", enabled: true })).toEqual({
      key: "server_features",
      enabled: true,
    });
    expect(await t.query(api.access.check, {})).toMatchObject({
      inviteOnly: false,
      allowed: true,
      flags: { server_features: true },
    });

    await t.mutation(internal.access.setFlag, { key: "server_features", enabled: false });
    await t.mutation(internal.access.setFlag, { key: "vitian_backup", enabled: true });
    expect(await t.query(api.access.check, {})).toMatchObject({
      flags: { server_features: false, vitian_backup: true },
    });
  });

  it("pins enabledAt when setDiscordUrl edits a dashboard-created flag row without enabledAt", async () => {
    const t = await setup();
    const firstEnableAt = Math.floor(Date.now() / 1000);
    // Simulate a row created manually in the dashboard without `enabledAt`.
    await t.run(async (ctx) => {
      await ctx.db.insert("featureFlags", {
        key: "invite_only",
        enabled: true,
        updatedAt: firstEnableAt,
      });
    });

    // Invite and link a device AFTER invite_only was enabled, then delete its invite row manually.
    advance(20);
    await t.mutation(internal.access.allow, { regnos: [REGNO] });
    const p = await phone(1);
    const tokens = await prove(t, p, REGNO);
    await t.run(async (ctx) => {
      for (const row of await ctx.db.query("invites").collect()) await ctx.db.delete(row._id);
    });
    expect(await codeOf(tokens.as.query(api.account.view, {}))).toBe("not_invited");

    // Updating the Discord link later must NOT move the grandfathering cutoff forward.
    advance(30);
    await t.mutation(internal.access.setDiscordUrl, { url: "https://discord.gg/updated" });
    const flag = await t.run((ctx) => ctx.db.query("featureFlags").first());
    expect(flag?.enabledAt).toBe(firstEnableAt);
    expect(await codeOf(tokens.as.query(api.account.view, {}))).toBe("not_invited");
  });

  it("sweeps decided inviteRequests after 30 days and deletes a student's requests on account:remove", async () => {
    const t = await setup();
    const p = await phone(1);
    const tokens = await prove(t, p, REGNO);
    const createdAt = Math.floor(Date.now() / 1000);

    await t.run(async (ctx) => {
      await ctx.db.insert("inviteRequests", {
        regno: "22BCE9991",
        guildId: "111111111111111111",
        requestChannelId: "555555555555555555",
        reviewChannelId: "888888888888888888",
        discordUserId: "333333333333333333",
        discordUsername: "old_approved",
        status: "approved",
        createdAt,
      });
      await ctx.db.insert("inviteRequests", {
        regno: "22BCE9992",
        guildId: "111111111111111111",
        requestChannelId: "555555555555555555",
        reviewChannelId: "888888888888888888",
        discordUserId: "333333333333333333",
        discordUsername: "still_pending",
        status: "pending",
        createdAt,
      });
      await ctx.db.insert("inviteRequests", {
        regno: REGNO,
        guildId: "111111111111111111",
        requestChannelId: "555555555555555555",
        reviewChannelId: "888888888888888888",
        discordUserId: "444444444444444444",
        discordUsername: "me",
        status: "approved",
        createdAt: createdAt + 1000,
      });
    });

    // Advance past 30 days: old decided row is swept, pending row remains.
    advance(30 * 24 * 3600 + 10);
    await t.mutation(internal.sweeps.quarter, {});
    const afterSweep = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    expect(afterSweep.map((r) => r.regno).sort()).toEqual(["22BCE9992", REGNO].sort());

    // Deleting the student's account deletes their remaining inviteRequests too.
    await tokens.as.mutation(api.account.remove, { flow: "delete" });
    const afterDelete = await t.run((ctx) => ctx.db.query("inviteRequests").collect());
    expect(afterDelete.map((r) => r.regno)).toEqual(["22BCE9992"]);
  });
});

describe("server-side invite enforcement", () => {
  it("refuses auth:token for uninvited proved tickets and allows once invited", async () => {
    const t = await setup();
    await t.mutation(internal.access.setInviteOnly, { enabled: true });

    const p = await phone(1);
    const { ticket } = await t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}));
    await t.mutation(internal.auth.takeTicket, { ticket });
    await t.mutation(internal.auth.proofDone, { ticket, regno: REGNO, ownerHash: "o" });

    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { ticket, device: p.device })))).toBe("not_invited");

    // Demo token still works while invite_only is on.
    const demoPhone = await phone(2);
    const demoTokens = await t.action(api.auth.token, await demoPhone.signed("auth:token", { demo: true, device: demoPhone.device }));
    expect(demoTokens.regno).toBe("DEMO2026");

    // Adding the student lets the proved ticket redeem cleanly.
    await t.mutation(internal.access.allow, { regnos: [REGNO] });
    const issued = await t.action(api.auth.token, await p.signed("auth:token", { ticket, device: p.device }));
    expect(issued.regno).toBe(REGNO);
  });

  it("revoking an invited student immediately blocks calls, renewals, and unlinks phones", async () => {
    const t = await setup();
    await t.mutation(internal.access.setInviteOnly, { enabled: true });
    await t.mutation(internal.access.allow, { regnos: [REGNO] });

    const p = await phone(1);
    const tokens = await prove(t, p, REGNO);
    expect(await tokens.as.query(api.account.view, {})).toMatchObject({ registrationNumber: REGNO });

    const revoked = await t.mutation(internal.access.revoke, { regno: REGNO });
    expect(revoked).toEqual({ removed: true, unlinked: 1 });
    expect(await t.query(api.access.check, { regno: REGNO })).toMatchObject({ inviteOnly: true, allowed: false });

    // Authenticated query and renew both stop immediately (unlinked -> device_removed).
    expect(await codeOf(tokens.as.query(api.account.view, {}))).toBe("device_removed");
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { renew: true, regno: REGNO })))).toBe("device_removed");
  });

  it("blocks calls and renewals with not_invited if invite row is deleted directly in dashboard", async () => {
    const t = await setup();
    await t.mutation(internal.access.setInviteOnly, { enabled: true });
    await t.mutation(internal.access.allow, { regnos: [REGNO] });

    const p = await phone(1);
    const tokens = await prove(t, p, REGNO);

    // Simulate manual row deletion in the Convex dashboard (device stays linked, invite row gone).
    await t.run(async (ctx) => {
      for (const row of await ctx.db.query("invites").collect()) await ctx.db.delete(row._id);
    });

    expect(await codeOf(tokens.as.query(api.account.view, {}))).toBe("not_invited");
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { renew: true, regno: REGNO })))).toBe("not_invited");
    // Sign-out still works cleanly so the phone can unlink itself.
    await tokens.as.mutation(api.auth.signOut, { flow: "f" });
  });

  it("keeps devices linked before invite_only was enabled working until revoked", async () => {
    const t = await setup();
    const legacyPhone = await phone(1);
    const legacy = await prove(t, legacyPhone, REGNO);

    advance(10);
    await t.mutation(internal.access.setInviteOnly, { enabled: true });

    // Updating message later preserves enabledAt and keeps the legacy device working.
    advance(10);
    await t.mutation(internal.access.setInviteOnly, { enabled: true, message: "Closed beta" });

    expect(await legacy.as.query(api.account.view, {})).toMatchObject({ registrationNumber: REGNO });
    const renewed = await t.action(api.auth.token, await legacyPhone.signed("auth:token", { renew: true, regno: REGNO }));
    expect(renewed.regno).toBe(REGNO);

    // Explicit revoke still unlinks the legacy device.
    expect(await t.mutation(internal.access.revoke, { regno: REGNO })).toEqual({ removed: false, unlinked: 1 });
    expect(await codeOf(legacy.as.query(api.account.view, {}))).toBe("device_removed");
  });

  it("grandfathers pre-existing devices whose linkedAt is unset using createdAt", async () => {
    const t = await setup();
    const legacyPhone = await phone(1);
    const legacy = await prove(t, legacyPhone, REGNO);
    // Simulate older prod device rows that predate `linkedAt`.
    await t.run(async (ctx) => {
      for (const row of await ctx.db.query("devices").collect()) {
        await ctx.db.patch(row._id, { linkedAt: undefined });
      }
    });

    advance(10);
    await t.mutation(internal.access.setInviteOnly, { enabled: true });

    expect(await legacy.as.query(api.account.view, {})).toMatchObject({ registrationNumber: REGNO });
    const renewed = await t.action(api.auth.token, await legacyPhone.signed("auth:token", { renew: true, regno: REGNO }));
    expect(renewed.regno).toBe(REGNO);

    // Renewal must backfill `linkedAt` from `createdAt` (not `now()`), so subsequent calls and renewals stay grandfathered.
    const renewedAs = t.withIdentity({ subject: legacyPhone.deviceId, regno: REGNO, acct: renewed.account });
    expect(await renewedAs.query(api.account.view, {})).toMatchObject({ registrationNumber: REGNO });
    const renewedAgain = await t.action(api.auth.token, await legacyPhone.signed("auth:token", { renew: true, regno: REGNO }));
    expect(renewedAgain.regno).toBe(REGNO);
  });

  it("migrates all existing accounts into invites idempotently", async () => {
    const t = await setup();
    await prove(t, await phone(1), "22BCE0001");
    await prove(t, await phone(2), "22BCE0002");
    await t.mutation(internal.access.allow, { regnos: ["22BCE0001"], note: "manual" });

    const first = await t.mutation(internal.access.migrateAccountsToInvites, {});
    expect(first).toEqual({ totalAccounts: 2, added: 1, alreadyInvited: 1 });

    // Second run is a clean no-op.
    const second = await t.mutation(internal.access.migrateAccountsToInvites, {});
    expect(second).toEqual({ totalAccounts: 2, added: 0, alreadyInvited: 2 });

    await t.mutation(internal.access.setInviteOnly, { enabled: true });
    expect(await t.query(api.access.check, { regno: "22BCE0001" })).toMatchObject({ allowed: true });
    expect(await t.query(api.access.check, { regno: "22BCE0002" })).toMatchObject({ allowed: true });
    expect(await t.query(api.access.check, { regno: "22BCE9999" })).toMatchObject({ allowed: false });
  });

  it("allows turning off global invite_only while keeping server features invite-only via server_invite_only", async () => {
    const t = await setup();
    await t.mutation(internal.access.setDiscordUrl, { url: "https://discord.gg/vitapmate" });
    await t.mutation(internal.access.setInviteOnly, { enabled: false, message: "Server features are invite-only." });
    await t.mutation(internal.access.setFlag, { key: "server_invite_only", enabled: true });
    await t.mutation(internal.access.allow, { regnos: ["22BCE0001"] });

    // Uninvited user: global gate is OFF (`allowed: true` for old builds), but server features are gated!
    expect(await t.query(api.access.check, { regno: "22BCE9999" })).toEqual({
      inviteOnly: false,
      allowed: true,
      message: null,
      discordUrl: "https://discord.gg/vitapmate",
      serverInviteOnly: true,
      serverAllowed: false,
      serverMessage: "Server features are invite-only.",
      flags: { invite_only: false, server_invite_only: true },
    });

    // Invited user in the shared `invites` table gets server access immediately.
    expect(await t.query(api.access.check, { regno: "22BCE0001" })).toEqual({
      inviteOnly: false,
      allowed: true,
      message: null,
      discordUrl: "https://discord.gg/vitapmate",
      serverInviteOnly: true,
      serverAllowed: true,
      serverMessage: null,
      flags: { invite_only: false, server_invite_only: true },
    });

    // Authenticated server API still blocks uninvited users with `not_invited`.
    const uninvitedPhone = await phone(2);
    const { ticket } = await t.mutation(api.auth.proveStart, await uninvitedPhone.signed("auth:proveStart", {}));
    await t.mutation(internal.auth.takeTicket, { ticket });
    await t.mutation(internal.auth.proofDone, { ticket, regno: "22BCE9999", ownerHash: "o" });
    expect(
      await codeOf(t.action(api.auth.token, await uninvitedPhone.signed("auth:token", { ticket, device: uninvitedPhone.device }))),
    ).toBe("not_invited");
  });
});
