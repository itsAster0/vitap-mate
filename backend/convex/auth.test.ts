// Identity: proof tickets, 7-day JWT issuance, device-signed renewal, demo
// access, and revoking that ends access at once.

import { afterEach, describe, expect, it, vi } from "vitest";
import { REGNO, T0, advance, codeOf, phone, prove, setup } from "../test/kit";
import { api, internal } from "./_generated/api";
import { DEMO_INACTIVE_SECS, PROVED_TTL_SECS, TICKET_TTL_SECS } from "./auth";

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

describe("signed calls", () => {
  it("refuse a bad signature, an off clock and a body that is not JSON", async () => {
    const t = await setup();
    const p = await phone(1);
    const good = await p.signed("auth:proveStart", {});
    expect(await codeOf(t.mutation(api.auth.proveStart, { ...good, payload: "{ }" }))).toBe("bad_signature");
    expect(await codeOf(t.mutation(api.auth.proveStart, await p.signed("auth:token", {})))).toBe("bad_signature");
    expect(await codeOf(t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}, T0 - 121)))).toBe("stale_time");
    expect(await codeOf(t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", "x" as unknown as object)))).toBe("bad_request");
  });
});

describe("the proof ticket", () => {
  it("is 128 bits, one at a time, and rate limited per install", async () => {
    vi.spyOn(Math, "random").mockReturnValue(0);
    const t = await setup();
    const p = await phone(1);
    const first = await t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}));
    expect(first.ticket).toMatch(/^[0-9a-f]{32}$/);
    expect(first.expiresAt).toBe((T0 + 120) * 1000);
    expect(await codeOf(t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {})))).toBe("too_many_proofs");
    advance(5);
    const second = await t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}));
    // The new ticket replaced the first.
    expect(await t.mutation(internal.auth.takeTicket, { ticket: first.ticket })).toBeNull();
    expect(await t.mutation(internal.auth.takeTicket, { ticket: second.ticket })).toEqual({ device: p.deviceId });
    // Used up once taken.
    expect(await t.mutation(internal.auth.takeTicket, { ticket: second.ticket })).toBeNull();
    // 20 an hour, however spaced.
    for (let i = 2; i < 20; i++) {
      advance(5);
      await t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}));
    }
    advance(5);
    expect(await codeOf(t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {})))).toBe("too_many_proofs");
    advance(3600);
    expect((await t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}))).ticket).toMatch(/^[0-9a-f]{32}$/);
    // Another install has its own allowance.
    expect((await t.mutation(api.auth.proveStart, await (await phone(2)).signed("auth:proveStart", {}))).ticket).toBeTruthy();
  });

  it("expires, and is good only for its own install once proved", async () => {
    const t = await setup();
    const p = await phone(1);
    const other = await phone(2);
    const { ticket } = await t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}));
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { ticket, device: p.device })))).toBe("proof_pending");
    await t.mutation(internal.auth.takeTicket, { ticket });
    expect(await t.mutation(internal.auth.proofDone, { ticket, regno: "22bce0001" })).toBe(true);
    expect(await codeOf(t.action(api.auth.token, await other.signed("auth:token", { ticket, device: other.device })))).toBe("challenge_invalid");
    const late = await phone(3);
    const lateTicket = (await t.mutation(api.auth.proveStart, await late.signed("auth:proveStart", {}))).ticket;
    advance(121);
    expect(await t.mutation(internal.auth.takeTicket, { ticket: lateTicket })).toBeNull();
  });

  it("hands on the verifier's failure and consumes the failed ticket", async () => {
    const t = await setup();
    const p = await phone(1);
    const { ticket } = await t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}));
    expect(await t.mutation(internal.auth.proofDone, { ticket, code: "proof_failed" })).toBe(false);
    await t.mutation(internal.auth.takeTicket, { ticket });
    await t.mutation(internal.auth.proofDone, { ticket, code: "proof_failed" });
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { ticket, device: p.device })))).toBe("proof_failed");
    expect(await t.run((ctx) => ctx.db.query("proofTickets").collect())).toEqual([]);
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { ticket, device: p.device })))).toBe("challenge_invalid");
  });

  it("rejects expired taken tickets and invalid regno formats in proofDone", async () => {
    const t = await setup();
    const p1 = await phone(1);
    const { ticket: expiredTicket } = await t.mutation(api.auth.proveStart, await p1.signed("auth:proveStart", {}));
    expect(await t.mutation(internal.auth.takeTicket, { ticket: expiredTicket })).toEqual({ device: p1.deviceId });
    advance(TICKET_TTL_SECS);
    expect(await t.mutation(internal.auth.proofDone, { ticket: expiredTicket, regno: "22bce0001" })).toBe(false);

    const p2 = await phone(2);
    const { ticket: badRegnoTicket } = await t.mutation(api.auth.proveStart, await p2.signed("auth:proveStart", {}));
    expect(await t.mutation(internal.auth.takeTicket, { ticket: badRegnoTicket })).toEqual({ device: p2.deviceId });
    for (const bad of ["   ", "22BCE 0001", "../etc/passwd", "A".repeat(21)]) {
      expect(await t.mutation(internal.auth.proofDone, { ticket: badRegnoTicket, regno: bad })).toBe(false);
    }
    // Ticket is still taken (not proved) until a valid regno arrives.
    expect(await t.mutation(internal.auth.proofDone, { ticket: badRegnoTicket, regno: "22bce0001" })).toBe(true);
  });
});

describe("tokens", () => {
  it("a proved ticket makes the account, the device row and a linked phone", async () => {
    const t = await setup();
    const p = await phone(1);
    const tokens = await prove(t, p, "22bce0001");
    expect(tokens.regno).toBe(REGNO);
    expect(tokens.jwt.split(".")).toHaveLength(3);
    expect(tokens.jwtExpiresAt).toBe((T0 + 7 * 24 * 3600) * 1000);
    const payload = JSON.parse(atob(tokens.jwt.split(".")[1].replace(/-/g, "+").replace(/_/g, "/"))) as Record<string, unknown>;
    expect(payload).toMatchObject({ sub: p.deviceId, regno: REGNO, acct: tokens.account, aud: "vmate", iss: "https://vmate.test" });
    const view = await tokens.as.query(api.account.view, {});
    expect(view).toMatchObject({ registrationNumber: REGNO, thisPhone: true, phoneCount: 1 });
    const devices = await t.run((ctx) => ctx.db.query("devices").collect());
    expect(devices[0]).toMatchObject({ deviceId: p.deviceId, accountId: tokens.account, sealKey: p.sealKey, linkedAt: T0 });
  });

  it("trades a proved ticket in again after a lost answer, until it expires", async () => {
    const t = await setup();
    const p = await phone(1);
    const { ticket } = await t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}));
    await t.mutation(internal.auth.takeTicket, { ticket });
    await t.mutation(internal.auth.proofDone, { ticket, regno: "22bce0001" });
    const first = await t.action(api.auth.token, await p.signed("auth:token", { ticket, device: p.device }));
    const again = await t.action(api.auth.token, await p.signed("auth:token", { ticket, device: p.device }));
    expect(first.regno).toBe(REGNO);
    expect(again.regno).toBe(REGNO);
    advance(PROVED_TTL_SECS);
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { ticket, device: p.device })))).toBe("challenge_invalid");
  });

  it("renews a linked phone's JWT with its signature alone, for its own student only", async () => {
    const t = await setup();
    const p = await phone(1);
    const tokens = await prove(t, p, "22bce0001");
    advance(60);
    const renewed = await t.action(api.auth.token, await p.signed("auth:token", { renew: true, regno: "22bce0001" }));
    expect(renewed).toMatchObject({ regno: REGNO, account: tokens.account });
    expect(renewed.jwtExpiresAt).toBe((T0 + 60 + 7 * 24 * 3600) * 1000);
    // No regno: whoever the phone is linked to, even months later.
    advance(365 * 86_400);
    expect((await t.action(api.auth.token, await p.signed("auth:token", { renew: true }))).regno).toBe(REGNO);
    // Another student's, or an install never linked: nothing.
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { renew: true, regno: "22bce0002" })))).toBe("device_removed");
    expect(await codeOf(t.action(api.auth.token, await (await phone(2)).signed("auth:token", { renew: true })))).toBe("device_removed");
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { renew: "yes" })))).toBe("bad_request");
    // Signed out: proving again is the only way back.
    await tokens.as.mutation(api.auth.signOut, { flow: "f" });
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { renew: true })))).toBe("device_removed");
  });

  it("asks for exactly one grant and a good device", async () => {
    const t = await setup();
    const p = await phone(1);
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", {})))).toBe("bad_request");
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { demo: true, renew: true, device: p.device })))).toBe("bad_request");
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { demo: true, device: { ...p.device, sealKey: "x" } })))).toBe("bad_request");
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { demo: true, device: { ...p.device, platform: "Not ok!" } })))).toBe("bad_request");
  });

  it("keeps both phones signed in with valid renewal and forwarding when a second phone proves the same account", async () => {
    const t = await setup();
    const a = await phone(1);
    const b = await phone(2);
    const ta = await prove(t, a);
    const box = await ta.as.mutation(api.mail.register, { flow: "f" });
    advance(10);
    const tb = await prove(t, b);
    expect(await tb.as.mutation(api.mail.register, { flow: "f" })).toEqual(box);
    expect((await ta.as.query(api.account.view, {})).phoneCount).toBe(2);
    expect((await tb.as.query(api.account.view, {})).phoneCount).toBe(2);
    expect((await t.action(api.auth.token, await a.signed("auth:token", { renew: true, regno: REGNO }))).regno).toBe(REGNO);
    expect((await t.action(api.auth.token, await b.signed("auth:token", { renew: true, regno: REGNO }))).regno).toBe(REGNO);
    expect((await ta.as.query(api.mail.devices, { id: box.id })).devices).toHaveLength(2);
    expect((await tb.as.query(api.mail.devices, { id: box.id })).devices).toHaveLength(2);
  });

  it("caps the proofs the verifier runs, not the tickets fresh device keys ask for", async () => {
    const t = await setup();
    const tickets = [];
    for (let i = 0; i < 21; i++) tickets.push((await t.mutation(api.auth.proveStart, await (await phone(100 + i)).signed("auth:proveStart", {}))).ticket);
    for (const ticket of tickets.slice(0, 20)) expect(await t.mutation(internal.auth.takeTicket, { ticket })).toHaveProperty("device");
    // The 21st waits, its ticket still open for another try.
    expect(await t.mutation(internal.auth.takeTicket, { ticket: tickets[20] })).toHaveProperty("busy");
    advance(60);
    expect(await t.mutation(internal.auth.takeTicket, { ticket: tickets[20] })).toHaveProperty("device");
  });

  it("signing out unlinks this install, or every phone and their live JWTs", async () => {
    const t = await setup();
    const a = await phone(1);
    const b = await phone(2);
    const ta = await prove(t, a);
    advance(10);
    const tb = await prove(t, b);
    await ta.as.mutation(api.auth.signOut, { flow: "f" });
    expect(await codeOf(ta.as.query(api.account.view, {}))).toBe("device_removed");
    expect(await codeOf(t.action(api.auth.token, await a.signed("auth:token", { renew: true })))).toBe("device_removed");
    expect((await t.action(api.auth.token, await b.signed("auth:token", { renew: true }))).regno).toBe(REGNO);
    advance(10);
    const c = await phone(3);
    const tc = await prove(t, c);
    await tb.as.mutation(api.auth.signOut, { flow: "f", everywhere: true });
    expect(await codeOf(tc.as.query(api.account.view, {}))).toBe("device_removed");
    expect(await codeOf(t.action(api.auth.token, await b.signed("auth:token", { renew: true })))).toBe("device_removed");
    expect(await codeOf(t.action(api.auth.token, await c.signed("auth:token", { renew: true })))).toBe("device_removed");
  });

  it("removing a phone ends its access at once, JWT and renewal both", async () => {
    const t = await setup();
    const a = await phone(1);
    const b = await phone(2);
    const ta = await prove(t, a);
    advance(10);
    const tb = await prove(t, b);
    const view = await ta.as.query(api.account.view, {});
    const other = view.phones.find((ph) => !ph.thisPhone)!;
    await ta.as.mutation(api.account.removeDevice, { flow: "f", id: other.id });
    expect(await codeOf(tb.as.query(api.account.view, {}))).toBe("device_removed");
    expect(await codeOf(t.action(api.auth.token, await b.signed("auth:token", { renew: true })))).toBe("device_removed");
  });

  it("a deleted install can't renew", async () => {
    const t = await setup();
    const p = await phone(1);
    const tokens = await prove(t, p);
    await tokens.as.mutation(api.devices.remove, { flow: "f" });
    expect(await codeOf(tokens.as.query(api.devices.info, {}))).toBe("device_removed");
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { renew: true })))).toBe("device_removed");
  });

  it("the demo gets DEMO2026, reads, changes nothing, and expires on signOut or inactivity", async () => {
    const t = await setup();
    const p = await phone(1);
    const tokens = await t.action(api.auth.token, await p.signed("auth:token", { demo: true, device: p.device }));
    expect(tokens).toMatchObject({ regno: "DEMO2026", account: "demo" });
    const as = t.withIdentity({ subject: p.deviceId, regno: "DEMO2026", acct: "demo", demo: true });
    expect((await as.query(api.account.view, {})).registrationNumber).toBe("DEMO2026");
    expect(await as.query(api.account.signIns, {})).toEqual([]);
    expect(await codeOf(as.mutation(api.mail.register, { flow: "f" }))).toBe("demo_unavailable");
    expect(await codeOf(as.mutation(api.account.setSemester, { flow: "f", semesterId: "AP1" }))).toBe("demo_unavailable");
    expect(await codeOf(as.action(api.keys.create, { flow: "f" }))).toBe("demo_unavailable");
    // Demo cannot use `renew` (it re-issues with `demo: true`).
    expect(await codeOf(t.action(api.auth.token, await p.signed("auth:token", { renew: true })))).toBe("device_removed");
    // Signing out ends the demo's live JWT at once and removes the demo device row.
    await as.mutation(api.auth.signOut, { flow: "f" });
    expect(await codeOf(as.query(api.devices.info, {}))).toBe("device_removed");
    expect(await t.run((ctx) => ctx.db.query("devices").collect())).toEqual([]);
    // A fresh demo install stops working once `DEMO_INACTIVE_SECS` passes.
    await t.action(api.auth.token, await p.signed("auth:token", { demo: true, device: p.device }));
    advance(DEMO_INACTIVE_SECS);
    expect(await codeOf(as.query(api.devices.info, {}))).toBe("device_removed");
  });

  it("no JWT, no access", async () => {
    const t = await setup();
    expect(await codeOf(t.query(api.devices.info, {}))).toBe("unauthenticated");
  });

  it("rate limits demo grants per install and globally, and renewals per install", async () => {
    const t = await setup();
    const p1 = await phone(1);
    for (let i = 0; i < 5; i++) {
      await t.action(api.auth.token, await p1.signed("auth:token", { demo: true, device: p1.device }));
    }
    expect(await codeOf(t.action(api.auth.token, await p1.signed("auth:token", { demo: true, device: p1.device })))).toBe("rate_limited");
    // Another install still gets demo tokens until the global bucket fills (40 total, 5 already used).
    for (let i = 0; i < 35; i++) {
      const pi = await phone(50 + i);
      await t.action(api.auth.token, await pi.signed("auth:token", { demo: true, device: pi.device }));
    }
    const extra = await phone(99);
    expect(await codeOf(t.action(api.auth.token, await extra.signed("auth:token", { demo: true, device: extra.device })))).toBe("rate_limited");

    // Per-device renew rate limit (capacity 15).
    const r = await phone(2);
    await prove(t, r);
    for (let i = 0; i < 15; i++) {
      await t.action(api.auth.token, await r.signed("auth:token", { renew: true }));
    }
    expect(await codeOf(t.action(api.auth.token, await r.signed("auth:token", { renew: true })))).toBe("rate_limited");
    // Another install can still renew.
    const other = await phone(3);
    await prove(t, other);
    expect((await t.action(api.auth.token, await other.signed("auth:token", { renew: true }))).regno).toBe(REGNO);
  });

  it("rate limits ticket grants per install", async () => {
    const t = await setup();
    const p1 = await phone(1);
    const p2 = await phone(2);

    // Ticket grant: per-device limit (capacity 15).
    for (let i = 0; i < 15; i++) {
      expect(await codeOf(t.action(api.auth.token, await p1.signed("auth:token", { ticket: "0".repeat(32), device: p1.device })))).toBe("challenge_invalid");
    }
    expect(await codeOf(t.action(api.auth.token, await p1.signed("auth:token", { ticket: "0".repeat(32), device: p1.device })))).toBe("rate_limited");
    // Another install is unaffected.
    expect(await codeOf(t.action(api.auth.token, await p2.signed("auth:token", { ticket: "0".repeat(32), device: p2.device })))).toBe("challenge_invalid");
  });

  it("revokes proved tickets on signOut and removeDevice", async () => {
    const t = await setup();
    const proveWithTicket = async (p: Awaited<ReturnType<typeof phone>>) => {
      const { ticket } = await t.mutation(api.auth.proveStart, await p.signed("auth:proveStart", {}));
      await t.mutation(internal.auth.takeTicket, { ticket });
      await t.mutation(internal.auth.proofDone, { ticket, regno: REGNO });
      const tok = await t.action(api.auth.token, await p.signed("auth:token", { ticket, device: p.device }));
      const as = t.withIdentity({ subject: p.deviceId, regno: tok.regno, acct: tok.account });
      return { ticket, tok, as };
    };

    // 1. signOut deletes the device's proved ticket.
    const a = await phone(1);
    const pa = await proveWithTicket(a);
    await pa.as.mutation(api.auth.signOut, { flow: "f" });
    expect(await codeOf(t.action(api.auth.token, await a.signed("auth:token", { ticket: pa.ticket, device: a.device })))).toBe("challenge_invalid");

    // 2. account:removeDevice deletes the removed phone's proved ticket.
    advance(10);
    const owner = await phone(2);
    const pOwner = await proveWithTicket(owner);
    const victim = await phone(3);
    const pVictim = await proveWithTicket(victim);
    const other = (await pOwner.as.query(api.account.view, {})).phones.find((ph) => !ph.thisPhone)!;
    await pOwner.as.mutation(api.account.removeDevice, { flow: "f", id: other.id });
    expect(await codeOf(t.action(api.auth.token, await victim.signed("auth:token", { ticket: pVictim.ticket, device: victim.device })))).toBe("challenge_invalid");
  });
});
