// Phone-initiated server session clear. Kept under `app:sessionClear` for wire compatibility.

import { v } from "convex/values";
import { mutation } from "./_generated/server";
import { saveRecord, scheduleMcpEvict } from "./lib/accounts";
import { realCaller, recordOf } from "./lib/identity";
import { log } from "./lib/util";

/** Drops the account's cached VTOP session. */
export const sessionClear = mutation({
  args: { flow: v.string() },
  handler: async (ctx, { flow }) => {
    const me = await realCaller(ctx);
    const doc = await recordOf(ctx, me.account);
    doc.clearSession();
    await saveRecord(ctx, me.account._id, doc);
    await scheduleMcpEvict(ctx, me.account._id, flow, me.regno);
    log({ flow, regno: me.regno }, "account: cached session cleared");
    return { ok: true };
  },
});
