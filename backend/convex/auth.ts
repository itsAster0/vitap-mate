// Who a phone is, and its tokens.
//
// 1. `auth:proveStart` (signed) hands the install a proof ticket: 2 minutes, one
//    at a time. The verifier (vtop-verifier) takes it (`/internal/proof-ticket`)
//    when the phone opens `/proof/v2`, and reports its verdict (`/internal/proof-done`).
// 2. `auth:token` (signed) trades a proved ticket, a linked-device renewal, or
//    the demo for a 7-day ES256 access JWT. A proved ticket trades in again until
//    it expires, so a lost answer costs no new proof. `renew` needs no refresh
//    token: the Ed25519 signature names the install, and its `devices` row says
//    which account it is linked to.
// 3. `auth:signOut` unlinks this install (or every phone on the account), ending
//    its JWT immediately.

import { v } from "convex/values";
import { internal } from "./_generated/api";
import type { Doc } from "./_generated/dataModel";
import { type MutationCtx, action, internalMutation, mutation } from "./_generated/server";
import { ensureAccount, linkPhone, phoneRows, revokeDevice, unlinkPhone } from "./lib/accounts";
import { isAccountId } from "./lib/accountState";
import { NOT_INVITED_MESSAGE, isAccessAllowed } from "./lib/access";
import { rateLimits } from "./lib/rateLimits";
import { fcmToken, memberLabel, platform, sealKey } from "./lib/checks";
import { randomHex } from "./lib/crypto";
import { badRequest, fail } from "./lib/errors";
import { DEMO_REGNO, caller, deviceRow } from "./lib/identity";
import { signAccessJwt } from "./lib/jwt";
import { type SignedArgs, signedArgs, verifySigned } from "./lib/signed";
import { accountId, log, now, str } from "./lib/util";

/** How long a ticket waits for its proof. */
export const TICKET_TTL_SECS = 120;
/** How long a proved ticket waits for its `auth:token`, and takes it again after a lost answer. */
export const PROVED_TTL_SECS = 1800;
/** How long an inactive demo install stays before being swept. */
export const DEMO_INACTIVE_SECS = 7 * 86_400;

// ---- the proof ticket -------------------------------------------------------------------

// Kept as a public mutation for wire compatibility with already-shipped phones that invoke
// `auth:proveStart` as a mutation; new endpoints that mint random identifiers use actions (see `keys.ts`).
export const proveStart = mutation({
  args: signedArgs,
  handler: async (ctx, args) => {
    const at = now();
    const { deviceId } = await verifySigned("auth:proveStart", args, at);
    // The gap is checked first, so a refused start doesn't spend the hour's allowance.
    for (const name of ["proofGap", "proofHourly", "proofTickets"] as const) {
      const { ok, retryAfter } = await rateLimits.limit(ctx, name, name === "proofTickets" ? {} : { key: deviceId });
      if (!ok) fail("too_many_proofs", "Too many proofs from this phone; wait a little.", { retryAfterMs: retryAfter });
    }
    // A new ticket replaces the last.
    for (const old of await ctx.db
      .query("proofTickets")
      .withIndex("by_device", (q) => q.eq("deviceId", deviceId))
      .collect()) {
      await ctx.db.delete(old._id);
    }
    // 128 bits, as the verifier's binding wants (32 lower-case hex digits).
    const ticket = randomHex(16);
    const expiresAt = at + TICKET_TTL_SECS;
    await ctx.db.insert("proofTickets", { ticket, deviceId, status: "open", expiresAt });
    log({ flow: args.flow }, `auth: proof ticket issued to ${deviceId.slice(0, 8)}`);
    return { ticket, expiresAt: expiresAt * 1000 };
  },
});

async function ticketRow(ctx: MutationCtx, ticket: string): Promise<Doc<"proofTickets"> | null> {
  if (!/^[0-9a-f]{32}$/.test(ticket)) return null;
  return ctx.db
    .query("proofTickets")
    .withIndex("by_ticket", (q) => q.eq("ticket", ticket))
    .unique();
}

/** The verifier starts a proof: an open ticket is used up and names its install; null when it is
 * unknown, used or expired. */
export const takeTicket = internalMutation({
  args: { ticket: v.string() },
  handler: async (ctx, { ticket }) => {
    const row = await ticketRow(ctx, ticket);
    const at = now();
    if (!row || row.status !== "open" || row.expiresAt <= at) return null;
    const { ok, retryAfter } = await rateLimits.limit(ctx, "proofGlobal", {});
    // The ticket stays open: the phone tries again once there is room.
    if (!ok) return { busy: retryAfter };
    // A proof can take a while on a slow VTOP: the sweep must not drop the ticket mid-proof.
    await ctx.db.patch(row._id, { status: "taken", expiresAt: at + TICKET_TTL_SECS });
    return { device: row.deviceId };
  },
});

/** The verifier's verdict on a taken ticket; false when there is no such ticket. */
export const proofDone = internalMutation({
  args: { ticket: v.string(), regno: v.optional(v.string()), code: v.optional(v.string()) },
  handler: async (ctx, { ticket, regno, code }) => {
    const row = await ticketRow(ctx, ticket);
    const at = now();
    if (!row || row.status !== "taken" || row.expiresAt <= at) return false;
    const expiresAt = at + PROVED_TTL_SECS;
    if (regno && !code) {
      const normalized = accountId(regno);
      if (!isAccountId(normalized)) return false;
      await ctx.db.patch(row._id, { status: "proved", regno: normalized, expiresAt });
      console.log(`[regno=${normalized}] auth: a proof held`);
    } else {
      await ctx.db.patch(row._id, { status: "failed", code: code ?? "proof_failed", expiresAt });
      console.log("auth: a proof failed");
    }
    return true;
  },
});

// ---- tokens --------------------------------------------------------------------------------

type DeviceFields = { sealKey: string; platform: string; label: string | null; fcmToken: string | null };

/** The `device` fields of a token request. */
function deviceOf(raw: unknown): DeviceFields {
  if (raw === null || typeof raw !== "object") return badRequest("device is required.");
  const body = raw as Record<string, unknown>;
  const seal = sealKey(str(body.sealKey));
  if (!seal.ok) return badRequest(seal.message);
  if (seal.value === null) return badRequest("sealKey is required.");
  const kind = platform(str(body.platform));
  if (!kind.ok) return badRequest(kind.message);
  const fcm = fcmToken(str(body.fcmToken));
  if (!fcm.ok) return badRequest(fcm.message);
  return { sealKey: seal.value, platform: kind.value!, label: memberLabel(str(body.label)), fcmToken: fcm.value };
}

/** Registers the install, or updates its keys, label and platform (and FCM token when sent). */
async function upsertDevice(ctx: MutationCtx, deviceId: string, signKey: string, device: DeviceFields): Promise<Doc<"devices">> {
  const found = await deviceRow(ctx, deviceId);
  const fields = { sealKey: device.sealKey, platform: device.platform, label: device.label ?? found?.label ?? null };
  if (found) {
    await ctx.db.patch(found._id, { ...fields, ...(device.fcmToken !== null ? { fcmToken: device.fcmToken } : {}) });
    return (await ctx.db.get(found._id))!;
  }
  const id = await ctx.db.insert("devices", {
    deviceId,
    signKey,
    ...fields,
    ...(device.fcmToken !== null ? { fcmToken: device.fcmToken } : {}),
    createdAt: now(),
  });
  return (await ctx.db.get(id))!;
}

type Grant =
  | { kind: "ticket"; ticket: string; device: DeviceFields }
  | { kind: "renew"; regno: string | null }
  | { kind: "demo"; device: DeviceFields };

/** What a token request asks for: exactly one of ticket, demo, or renew. */
function grantOf(body: Record<string, unknown>): Grant {
  if (body.refreshToken !== undefined) fail("refresh_invalid", "Refresh tokens are no longer used; update the app or prove the account again.");
  const kinds = [body.ticket !== undefined, body.demo !== undefined, body.renew !== undefined];
  if (kinds.filter(Boolean).length !== 1) badRequest("Send exactly one of ticket, demo or renew.");
  if (body.renew !== undefined) {
    if (body.renew !== true) badRequest("renew must be true.");
    if (body.regno === undefined) return { kind: "renew", regno: null };
    const regno = str(body.regno);
    if (!regno) return badRequest("regno must be a string.");
    return { kind: "renew", regno: accountId(regno) };
  }
  const device = deviceOf(body.device);
  if (body.ticket !== undefined) return { kind: "ticket", ticket: str(body.ticket) ?? "", device };
  if (body.demo !== true) badRequest("demo must be true.");
  return { kind: "demo", device };
}

/** `auth:token`: an action, as only actions can sign the ES256 JWT. */
export const token = action({
  args: signedArgs,
  handler: async (ctx, args: SignedArgs): Promise<{ jwt: string; jwtExpiresAt: number; regno: string; account: string }> => {
    const at = now();
    const call = await verifySigned("auth:token", args, at);
    const grant = grantOf(call.body);
    const granted: Granted = await ctx.runMutation(internal.auth.grant, {
      deviceId: call.deviceId,
      signKey: call.signKey,
      grant,
    });
    // Refusals after rate-limiting or state mutation (consuming a failed ticket) come back as
    // values: throwing inside the mutation would roll those writes back.
    if ("refused" in granted) {
      const { code, message } = REFUSALS[granted.refused];
      return fail(code, message);
    }
    if ("proofFailed" in granted) return fail(granted.proofFailed, "VTOP's page did not prove who you are.");
    const { jwt, expiresAt } = await signAccessJwt(
      { sub: call.deviceId, regno: granted.regno, acct: granted.account, ...(granted.demo ? { demo: true as const } : {}) },
      at,
    );
    log({ flow: args.flow, regno: granted.regno }, `auth: issued jwt (${grant.kind})`);
    return { jwt, jwtExpiresAt: expiresAt, regno: granted.regno, account: granted.account };
  },
});

const REFUSALS = {
  device_removed: { code: "device_removed", message: "This phone was removed from the account; sign in again." },
  challenge_invalid: { code: "challenge_invalid", message: "Unknown, used or expired ticket; start the proof again." },
  proof_pending: { code: "proof_pending", message: "The proof has not finished yet." },
  not_invited: { code: "not_invited", message: NOT_INVITED_MESSAGE },
} as const;

type Granted = { regno: string; account: string; demo: boolean } | { refused: keyof typeof REFUSALS } | { proofFailed: string };

const deviceFieldsValidator = v.object({
  sealKey: v.string(),
  platform: v.string(),
  label: v.union(v.string(), v.null()),
  fcmToken: v.union(v.string(), v.null()),
});

const grantValidator = v.union(
  v.object({ kind: v.literal("ticket"), ticket: v.string(), device: deviceFieldsValidator }),
  v.object({ kind: v.literal("renew"), regno: v.union(v.string(), v.null()) }),
  v.object({ kind: v.literal("demo"), device: deviceFieldsValidator }),
);

/** Each grant's per-install rate limit; the demo also has a global one. */
const TOKEN_LIMITS = {
  demo: { name: "tokenDemoDevice", message: "Too many demo token requests; try again later." },
  renew: { name: "tokenRefresh", message: "Too many refresh requests; try again later." },
  ticket: { name: "tokenTicket", message: "Too many token requests; try again later." },
} as const;

/** Checks the grant and links/touches the device. Returns who the JWT should name. */
export const grant = internalMutation({
  args: { deviceId: v.string(), signKey: v.string(), grant: grantValidator },
  handler: async (ctx, args): Promise<Granted> => {
    const at = now();
    const { deviceId, grant } = args;
    const { name, message } = TOKEN_LIMITS[grant.kind];
    const perDevice = await rateLimits.limit(ctx, name, { key: deviceId });
    if (!perDevice.ok) fail("rate_limited", message, { retryAfterMs: perDevice.retryAfter });
    if (grant.kind === "demo") {
      const global = await rateLimits.limit(ctx, "tokenDemoGlobal", {});
      if (!global.ok) fail("rate_limited", message, { retryAfterMs: global.retryAfter });
    }

    switch (grant.kind) {
      case "renew": {
        // A linked phone only: the demo always asks with `demo`, and an unlinked install (signed
        // out or removed) must prove again. With `regno`, a phone that has since moved to another
        // student gets nothing for the last one.
        const device = await deviceRow(ctx, deviceId);
        const account = device?.accountId === undefined ? null : await ctx.db.get(device.accountId);
        if (!device || !account || (grant.regno !== null && account.regno !== grant.regno)) return { refused: "device_removed" };
        if (!(await isAccessAllowed(ctx, account.regno, device.linkedAt ?? device.createdAt))) return { refused: "not_invited" };
        await linkPhone(ctx, account, device);
        return { regno: account.regno, account: account._id, demo: false };
      }
      case "ticket": {
        const row = /^[0-9a-f]{32}$/.test(grant.ticket)
          ? await ctx.db
              .query("proofTickets")
              .withIndex("by_ticket", (q) => q.eq("ticket", grant.ticket))
              .unique()
          : null;
        if (!row || row.deviceId !== deviceId || row.expiresAt <= at) return { refused: "challenge_invalid" };
        if (row.status === "open" || row.status === "taken") return { refused: "proof_pending" };
        if (row.status === "failed" || !row.regno) {
          await ctx.db.delete(row._id);
          return { proofFailed: row.code ?? "proof_failed" };
        }
        if (!(await isAccessAllowed(ctx, row.regno))) {
          return { refused: "not_invited" };
        }
        // A proved ticket stays until it expires: on a weak link this call's answer may be lost,
        // and the install trades the ticket in again instead of proving again. Only the install
        // it was issued to can (every call is signed by its key).
        const device = await upsertDevice(ctx, deviceId, args.signKey, grant.device);
        const account = await ensureAccount(ctx, row.regno);
        await linkPhone(ctx, account, device);
        return { regno: account.regno, account: account._id, demo: false };
      }
      case "demo": {
        // The demo is no account: an install that was a student's phone leaves it.
        const device = await upsertDevice(ctx, deviceId, args.signKey, grant.device);
        await unlinkPhone(ctx, device);
        await ctx.db.patch(device._id, { demoExpiresAt: at + DEMO_INACTIVE_SECS });
        return { regno: DEMO_REGNO, account: "demo", demo: true };
      }
    }
  },
});

export const signOut = mutation({
  args: { flow: v.string(), everywhere: v.optional(v.boolean()) },
  handler: async (ctx, { flow, everywhere }) => {
    const me = await caller(ctx, { allowUninvited: true });
    // Everywhere: the other phones also come off the account (and its forwarding address), so
    // their JWTs stop at once, not when they expire.
    if (everywhere && me.account) {
      for (const phone of await phoneRows(ctx, me.account._id)) {
        if (phone.deviceId !== me.deviceId) await unlinkPhone(ctx, phone);
      }
    }
    // This phone leaves the account too: its JWT stops now, and it no longer gets the OTPs.
    if (me.account) {
      await unlinkPhone(ctx, me.device);
    } else {
      await revokeDevice(ctx, me.deviceId);
      await ctx.db.delete(me.device._id);
    }
    log({ flow, regno: me.regno }, everywhere ? "auth: signed out everywhere" : "auth: signed out");
    return null;
  },
});
