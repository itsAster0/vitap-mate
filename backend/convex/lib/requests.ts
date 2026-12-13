// `sessionRequests` rows as `RequestRecord`s, and the steps of a request that
// write (asking the phones), shared by sessions.ts and app.ts.

import { internal } from "../_generated/api";
import type { Doc, Id } from "../_generated/dataModel";
import type { MutationCtx, QueryCtx } from "../_generated/server";
import { PHONE_UNREACHABLE, type RequestError, RequestRecord, isPendingPhase } from "./accountState";
import { notify } from "./notify";

export function requestOf(row: Doc<"sessionRequests">): RequestRecord {
  return new RequestRecord(row.requestId, row.createdAt, row.expiresAt, row.phones, row.phase, row.asker ?? null);
}

function requestFields(r: RequestRecord) {
  return {
    status: (isPendingPhase(r.phase) ? "pending" : "done") as "pending" | "done",
    phase: r.phase,
    createdAt: r.createdAt,
    expiresAt: r.expiresAt,
    phones: r.phones,
    ...(r.asker ? { asker: r.asker } : {}),
  };
}

export async function requestRow(ctx: QueryCtx, requestId: string): Promise<Doc<"sessionRequests"> | null> {
  if (!requestId || requestId.length > 64) return null;
  return ctx.db
    .query("sessionRequests")
    .withIndex("by_requestId", (q) => q.eq("requestId", requestId))
    .unique();
}

export async function putRequest(ctx: MutationCtx, row: Doc<"sessionRequests">, r: RequestRecord): Promise<void> {
  await ctx.db.patch(row._id, requestFields(r));
}

export async function insertRequest(ctx: MutationCtx, accountId: Id<"accounts">, r: RequestRecord): Promise<void> {
  await ctx.db.insert("sessionRequests", { requestId: r.id, accountId, ...requestFields(r) });
  // Patch the row at expiry so subscribed live queries (`sessions:pending`, `extension:request`) re-run.
  await ctx.scheduler.runAt(r.expiresAt * 1000, internal.sessions.expireRequest, { requestId: r.id });
}

/** The account's request still pending, if any: a new session call joins it. */
export async function pendingRequest(ctx: QueryCtx, accountId: Id<"accounts">, at: number) {
  const rows = await ctx.db
    .query("sessionRequests")
    .withIndex("by_account_status", (q) => q.eq("accountId", accountId).eq("status", "pending"))
    .collect();
  return rows.map((row) => ({ row, request: requestOf(row) })).find(({ request }) => request.pending(at)) ?? null;
}

/** Asks each of the request's phones: they see it in `sessions:pending`, and a push wakes a closed
 * app. The first to answer with `sessions:answer` wins. Null once one was asked, else why none
 * could be. */
export async function askPhone(ctx: MutationCtx, request: RequestRecord): Promise<RequestError | null> {
  let asked = false;
  let pushSent = false;
  for (const device of request.phones) {
    // Who asked, for the notification's text; FCM data is strings only.
    const asker = request.asker;
    const fields = {
      requestId: request.id,
      wantCredentials: "0",
      ...(asker ? { keyLabel: asker.keyLabel, keyVia: asker.via } : {}),
      ...(asker?.ip ? { ip: asker.ip.address, ipSeen: asker.ip.seen ? "1" : "0" } : {}),
    };
    const sent = await notify(ctx, device, "vtop_cookie_request", fields);
    if (sent !== "missing") asked = true;
    if (sent === "pushed") pushSent = true;
  }
  if (asked) request.markPhoneAsked(pushSent);
  return asked ? null : PHONE_UNREACHABLE;
}
