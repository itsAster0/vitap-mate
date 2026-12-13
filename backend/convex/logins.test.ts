// Server sign-ins with saved credentials, one engine step per call: the first step runs when
// a key requests a session, one that stops at VTOP's OTP resumes when the forwarded mail comes,
// and the sweep ends one whose mail never came.

import { afterEach, describe, expect, it, vi } from "vitest";
import { REGNO, TOKENS, advance, engine, phone, prove, setup, type T } from "../test/kit";
import { api, internal } from "./_generated/api";
import { REQUEST_TIMEOUT_SECS } from "./lib/accountState";
import { sha256Hex } from "./lib/crypto";

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

const OK = { status: "ok", cookies: "a=b", sealedSession: "s" } as const;

const mail = (t: T, otp: string) =>
  t.fetch("/internal/mail", {
    method: "POST",
    headers: { authorization: `Bearer ${TOKENS.MAIL_TOKEN}`, "content-type": "application/json" },
    body: JSON.stringify({ addressId: addressOf.get(t), receivedAt: Date.now(), otp }),
  });
const addressOf = new WeakMap<T, string>();

/** A proved student with a forwarding address, a saved password, and a browser access key. */
async function student(t: T) {
  const proved = await prove(t, await phone(1));
  const box = await proved.as.mutation(api.mail.register, { flow: "f" });
  addressOf.set(t, box.id);
  const made = await proved.as.action(api.keys.create, { flow: "f", pairCode: "ABCDE-FGHJK" });
  const ext = t.withIdentity({ subject: await sha256Hex(made.key), kind: "key" });
  await t.run(async (ctx) => {
    const id = ctx.db.normalizeId("accounts", proved.account)!;
    const row = (await ctx.db.get(id))!;
    await ctx.db.patch(id, {
      settings: { ...row.settings, cacheSession: true, alwaysUseVault: true },
      sealedVault: "vault",
      vaultSavedAt: Math.floor(Date.now() / 1000),
    });
  });
  const start = async () => {
    const res = await t.fetch("/v1/session", { method: "POST", headers: { authorization: `Bearer ${made.key}` } });
    return (await res.json()) as { status: string; requestId: string };
  };
  const poll = async (requestId: string) => {
    const res = await t.fetch(`/v1/session/requests/${requestId}`, { headers: { authorization: `Bearer ${made.key}` } });
    return { status: res.status, body: (await res.json()) as Record<string, unknown> };
  };
  return { ...proved, key: made.key, ext, start, poll };
}

/** Runs immediate scheduled jobs (`runAfter(0)`), keeping the clock where it is. */
async function drain(t: T) {
  const at = Date.now();
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  vi.setSystemTime(at);
  await t.finishAllScheduledFunctions(() => vi.advanceTimersByTime(0));
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(at);
}

/** An engine whose first step stops at the OTP and takes `code` only. */
function otpEngine(code: string, first?: () => Promise<unknown>) {
  const answer = async (step: Record<string, unknown>) => {
    if (step.sealedVault === undefined) return Response.json(step.otp === code ? OK : { status: "otp_needed", sealedState: "st", since: 0 });
    await first?.();
    return Response.json({ status: "otp_needed", sealedState: "st", since: Math.floor(Date.now() / 1000) - 120 });
  };
  return engine((path, body) => (path === "/engine/login" ? answer(body as Record<string, unknown>) : undefined));
}

describe("server sign-ins", () => {
  it("stop at the OTP and resume when its mail comes, with no one polling", async () => {
    const t = await setup();
    const { as, start, poll } = await student(t);
    const calls = otpEngine("654321");
    const { requestId } = await start();
    await drain(t);
    expect(calls.find((c) => c.path === "/engine/login")!.body).toEqual({ account: REGNO, sealedVault: "vault", forwarding: true });
    expect((await poll(requestId)).status).toBe(202);
    // An older mail's code leaves it waiting; the next one signs in.
    await mail(t, "111111");
    await drain(t);
    expect((await poll(requestId)).status).toBe(202);
    advance(5);
    await mail(t, "654321");
    await drain(t);
    expect(calls.filter((c) => c.path === "/engine/login").at(-1)!.body).toEqual({ account: REGNO, sealedState: "st", otp: "654321" });
    expect(await poll(requestId)).toMatchObject({ status: 200, body: { status: "ready", session: { cookies: "a=b" } } });
    expect(await t.run((ctx) => ctx.db.query("logins").collect())).toEqual([]);
    const signIns = await as.query(api.account.signIns, {});
    expect(signIns[0]).toMatchObject({ by: "server", ok: true });
    expect((await as.query(api.account.view, {})).sessionSource).toBe("server");
  });

  it("keep a code that comes while the first step still runs", async () => {
    const t = await setup();
    const { start, poll } = await student(t);
    otpEngine("222222", () => mail(t, "222222"));
    vi.useFakeTimers({ now: Date.now(), toFake: ["Date", "setTimeout", "clearTimeout"] });
    const { requestId } = await start();
    await t.finishAllScheduledFunctions(() => vi.advanceTimersByTime(1));
    expect(await poll(requestId)).toMatchObject({ status: 200, body: { status: "ready", session: { cookies: "a=b" } } });
  });

  it("answer at once when the first step signs in whole, and drop a rejected password", async () => {
    const t = await setup();
    const { as, start, poll } = await student(t);
    engine((path) => (path === "/engine/login" ? Response.json(OK) : undefined));
    const first = await start();
    await drain(t);
    expect(await poll(first.requestId)).toMatchObject({ status: 200, body: { status: "ready", session: { cookies: "a=b" } } });
    await as.mutation(api.app.sessionClear, { flow: "f" });
    engine((path) => (path === "/engine/login" ? Response.json({ status: "invalid_credentials" }) : undefined));
    const second = await start();
    await drain(t);
    expect((await as.query(api.account.view, {})).vaultSavedAt).toBeNull();
    // Falls back to asking the phone after saved credentials are rejected.
    expect(await poll(second.requestId)).toMatchObject({ status: 202, body: { stage: "server" } });
    expect(await as.query(api.sessions.pending, {})).toHaveLength(1);
  });

  it("end when the OTP mail never comes", async () => {
    const t = await setup();
    const { as, start } = await student(t);
    otpEngine("654321");
    await start();
    await drain(t);
    // Ends with its request: nobody waits for it after that.
    advance(REQUEST_TIMEOUT_SECS - 1);
    await t.mutation(internal.sweeps.fiveMinutes, {});
    expect(await t.run((ctx) => ctx.db.query("logins").collect())).toHaveLength(1);
    advance(1);
    await t.mutation(internal.sweeps.fiveMinutes, {});
    expect(await t.run((ctx) => ctx.db.query("logins").collect())).toEqual([]);
    const signIns = await as.query(api.account.signIns, {});
    expect(signIns[0]).toMatchObject({ by: "server", ok: false, reason: "the OTP mail did not arrive" });
  });

  it("falls back to the phone when the engine sign-in fails", async () => {
    const t = await setup();
    const { as, start } = await student(t);
    engine((path) => (path === "/engine/login" ? Response.json({ status: "failed", code: "gmail_unavailable", reason: "Gmail could not be reached" }) : undefined));
    await start();
    await drain(t);
    expect(await t.run((ctx) => ctx.db.query("logins").collect())).toEqual([]);
    expect(await as.query(api.sessions.pending, {})).toHaveLength(1);
    const signIns = await as.query(api.account.signIns, {});
    expect(signIns[0]).toMatchObject({ by: "server", ok: false, reason: "Gmail could not be reached" });
  });

  it("ignore late OTP mail once expired, even before the 5-minute sweep runs", async () => {
    const t = await setup();
    const { start } = await student(t);
    const calls = otpEngine("654321");
    await start();
    await drain(t);
    const initialCalls = calls.length;
    advance(REQUEST_TIMEOUT_SECS);
    await mail(t, "654321");
    await drain(t);
    expect(calls).toHaveLength(initialCalls);
  });

  it("start nothing for a request that is no longer waiting", async () => {
    const t = await setup();
    const { start } = await student(t);
    otpEngine("654321");
    const { requestId } = await start();
    // Opened once already: a second start is turned away.
    expect(await t.mutation(internal.logins.open, { requestId })).toBeNull();
    expect(await t.run((ctx) => ctx.db.query("logins").collect())).toHaveLength(1);
  });

  it("marks a pending login request expired at its TTL so live extension:request re-runs", async () => {
    const t = await setup();
    const { ext, start } = await student(t);
    otpEngine("654321");
    vi.useFakeTimers({ now: Date.now(), toFake: ["Date", "setTimeout", "clearTimeout"] });
    const started = await start();
    expect(await ext.query(api.extension.request, { requestId: started.requestId })).toMatchObject({ status: "pending", stage: "server" });
    vi.advanceTimersByTime(REQUEST_TIMEOUT_SECS * 1000);
    await t.finishInProgressScheduledFunctions();
    const row = await t.run((ctx) => ctx.db.query("sessionRequests").first());
    expect(row?.status).toBe("done");
    expect(row?.phase).toEqual({ kind: "expired" });
    expect(await ext.query(api.extension.request, { requestId: started.requestId })).toEqual({ status: "not_found" });
  });

  it("does not save sealedSession in loginDone when cacheSession was turned off", async () => {
    const t = await setup();
    const { as, account } = await student(t);
    const { loginDone } = await import("./sessions");
    const at = Math.floor(Date.now() / 1000);
    await as.mutation(api.account.setSettings, {
      flow: "f",
      settings: { cacheSession: false, alwaysUseVault: true, phoneWaitSecs: 20, vaultTtlSecs: null },
    });
    await t.run(async (ctx) => {
      await ctx.db.insert("sessionRequests", {
        requestId: "r-off",
        accountId: ctx.db.normalizeId("accounts", account)!,
        status: "pending",
        phase: { kind: "server", phoneAsked: false, pushSent: false, phoneError: null },
        createdAt: at,
        expiresAt: at + 120,
        phones: [],
      });
      await loginDone(ctx, REGNO, "r-off", OK);
    });
    const saved = await t.run(async (ctx) => (await ctx.db.get(ctx.db.normalizeId("accounts", account)!))!);
    expect(saved.sealedSession).toBeNull();
    expect(saved.sessionSavedAt).toBeNull();
  });
});
