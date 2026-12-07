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
    expect(await t.query(api.access.check, {})).toEqual({ inviteOnly: false, allowed: true, message: null });
    expect(await t.query(api.access.check, { regno: "22bce0001" })).toEqual({ inviteOnly: false, allowed: true, message: null });

    await t.mutation(internal.access.setInviteOnly, { enabled: false, message: "ignored while off" });
    expect(await t.query(api.access.check, { regno: "22bce0001" })).toEqual({ inviteOnly: false, allowed: true, message: null });
  });

  it("gates uninvited students, normalizes regnos, and always allows demo", async () => {
    const t = await setup();
    await t.mutation(internal.access.setInviteOnly, { enabled: true, message: "Ask for an invite in Discord." });

    // No regno sent: reveals flag + message without requiring identity.
    expect(await t.query(api.access.check, {})).toEqual({
      inviteOnly: true,
      allowed: false,
      message: "Ask for an invite in Discord.",
    });
    expect(await t.query(api.access.check, { regno: "22bce0001" })).toEqual({
      inviteOnly: true,
      allowed: false,
      message: "Ask for an invite in Discord.",
    });
    // Demo account always passes so Play Store review works.
    expect(await t.query(api.access.check, { regno: "demo2026" })).toEqual({
      inviteOnly: true,
      allowed: true,
      message: null,
    });

    // Adding to invites (lowercase + whitespace) allows immediately and is idempotent.
    expect(await t.mutation(internal.access.allow, { regnos: [" 22bce0001 ", "22BCE0001"], note: "batch 1" })).toEqual({
      added: ["22BCE0001"],
    });
    expect(await t.query(api.access.check, { regno: "22bce0001" })).toEqual({
      inviteOnly: true,
      allowed: true,
      message: null,
    });

    // Turning the flag off opens access without deleting invites.
    await t.mutation(internal.access.setInviteOnly, { enabled: false });
    expect(await t.query(api.access.check, { regno: "22BCE9999" })).toEqual({
      inviteOnly: false,
      allowed: true,
      message: null,
    });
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
});
