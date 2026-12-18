// The install itself. It is registered by `auth:token`; these change, show and delete it.

import { type Infer, v } from "convex/values";
import type { Doc } from "./_generated/dataModel";
import { type MutationCtx, mutation, query } from "./_generated/server";
import { activePackOf, unlinkPhone } from "./lib/accounts";
import { fcmToken, memberLabel, platform, sealKey } from "./lib/checks";
import { badRequest, errorData, fail } from "./lib/errors";
import { caller, deviceFcmToken } from "./lib/identity";
import { leaveMailbox } from "./lib/mailboxes";
import { log, now } from "./lib/util";
import { rateLimits } from "./lib/rateLimits";
import { sha256Hex } from "./lib/crypto";
import { cleanInstallHash, cleanPackHash, packInteger } from "./lib/clientConfig";
import { packReport } from "./schema";

type Pack = Infer<typeof packReport>;
type Reporter = Pick<Doc<"packRollbacks">, "installHash" | "platform" | "accountId" | "regno" | "deviceId">;

async function recordPack(ctx: MutationCtx, pack: Pack, reporter: Reporter, previous: Pack["lastRollback"]) {
  const reportedAt = now();
  for (const field of ["version", "api", "engineVersion", "pendingAttempts"] as const) {
    packInteger(pack[field], field);
  }
  pack.sha256 = cleanPackHash(pack.sha256);
  if (pack.contentSha256 != null) pack.contentSha256 = cleanPackHash(pack.contentSha256, "contentSha256");

  const event = pack.lastRollback;
  if (event) {
    packInteger(event.fromVersion, "fromVersion");
    packInteger(event.at, "at");
    event.fromSha256 = cleanPackHash(event.fromSha256, "fromSha256");
    if ([...event.reason].length > 160) badRequest("reason must be at most 160 characters.");
    if (!previous || event.at > previous.at) {
      await ctx.db.insert("packRollbacks", {
        ...event, ...reporter, channel: pack.channel, toVersion: pack.version, toSha256: pack.sha256,
        engineVersion: pack.engineVersion, expiresAt: reportedAt + 30 * 86400,
      });
    }
  }
  // A stale or omitted event must not reset the deduplication timestamp.
  if (previous && (!event || event.at <= previous.at)) pack.lastRollback = previous;
  return { ...pack, reportedAt };
}

function installByHash(ctx: MutationCtx, installHash: string) {
  return ctx.db.query("packInstalls").withIndex("by_installHash", (q) => q.eq("installHash", installHash)).unique();
}

async function saveInstall(
  ctx: MutationCtx, row: Doc<"packInstalls"> | null, installHash: string, platform: string,
  pack: Doc<"packInstalls">["pack"], link?: Required<Pick<Reporter, "accountId" | "regno" | "deviceId">>,
) {
  const updatedAt = pack.reportedAt;
  const fields = {
    platform, pack, updatedAt,
    expiresAt: link || row?.accountId ? undefined : updatedAt + 90 * 86400,
    ...(link && { ...link, assignedChannel: undefined, packPin: undefined }),
  };
  if (row) await ctx.db.patch(row._id, fields);
  else await ctx.db.insert("packInstalls", { installHash, firstSeenAt: updatedAt, ...fields });
}

export const reportAnonymousPack = mutation({
  args: { flow: v.string(), installHash: v.string(), platform: v.string(), pack: packReport },
  handler: async (ctx, args) => {
    const installHash = cleanInstallHash(args.installHash);
    const kind = platform(args.platform);
    if (!kind.ok) return badRequest(kind.message);
    const os = kind.value!;
    const { ok, retryAfter } = await rateLimits.limit(ctx, "anonymousPack", { key: installHash });
    if (!ok) fail("rate_limited", "Too many pack reports.", { retryAfterMs: retryAfter });

    const row = await installByHash(ctx, installHash);
    const status = await recordPack(ctx, args.pack, {
      installHash, platform: os, accountId: row?.accountId,
      regno: row?.regno ?? null, deviceId: row?.deviceId ?? installHash.slice(0, 16),
    }, row?.pack.lastRollback);
    await saveInstall(ctx, row, installHash, os, status);
    const account = row?.accountId && await ctx.db.get(row.accountId);
    return {
      assignedChannel: (account ? account.packChannel : row?.assignedChannel) ?? null,
      packPin: (account ? account.packPin : row?.packPin) ?? null,
    };
  },
});

export const reportPack = mutation({
  args: { flow: v.string(), pack: packReport, installHash: v.optional(v.string()) },
  handler: async (ctx, { flow, pack, installHash: supplied }) => {
    const { account, device, deviceId, regno } = await caller(ctx);
    const installHash = supplied === undefined ? device.installHash : cleanInstallHash(supplied);
    // A pasted hash alone must never let another phone claim its history or assignments.
    if (installHash && installHash !== await sha256Hex(`vmate:install:v1\n${regno.toUpperCase()}\n${deviceId}`)) {
      badRequest("installHash does not match this account and device.");
    }
    const row = installHash ? await installByHash(ctx, installHash) : null;
    let previous = device.pack?.lastRollback;
    const last = row?.pack.lastRollback;
    if (last && (!previous || last.at > previous.at)) previous = last;
    const status = await recordPack(ctx, pack, {
      installHash, platform: device.platform, accountId: account?._id, regno: account?.regno ?? null, deviceId,
    }, previous);
    await ctx.db.patch(device._id, { pack: status, installHash });
    if (account) {
      const assignment = row?.accountId ? null : row;
      if (installHash) {
        const link = { accountId: account._id, regno, deviceId };
        await saveInstall(ctx, row, installHash, device.platform, status, link);
        if (!row?.accountId) {
          const events = await ctx.db.query("packRollbacks")
            .withIndex("by_installHash", (q) => q.eq("installHash", installHash)).collect();
          for (const event of events) if (!event.accountId) await ctx.db.patch(event._id, link);
        }
      }
      await ctx.db.patch(account._id, {
        activePack: activePackOf(deviceId, status),
        ...(!account.packChannel && assignment?.assignedChannel && { packChannel: assignment.assignedChannel }),
        ...(!account.packPin && assignment?.packPin && { packPin: assignment.packPin }),
      });
    }
    log({ flow, regno }, `device: ${pack.channel} v${pack.version} ${pack.health}`);
    return null;
  },
});

export const update = mutation({
  args: { flow: v.string(), fcmToken: v.optional(v.string()), label: v.optional(v.string()), sealKey: v.optional(v.string()) },
  handler: async (ctx, args) => {
    const me = await caller(ctx);
    const changes: { sealKey?: string; fcmToken?: string; label?: string } = {};
    const seal = sealKey(args.sealKey);
    if (!seal.ok) badRequest(seal.message);
    else if (seal.value !== null) changes.sealKey = seal.value;
    const fcm = fcmToken(args.fcmToken);
    if (!fcm.ok) badRequest(fcm.message);
    else if (fcm.value !== null) changes.fcmToken = fcm.value;
    const label = memberLabel(args.label);
    if (label !== null) changes.label = label;
    if (Object.keys(changes).length === 0) badRequest("Nothing to update.");
    await ctx.db.patch(me.device._id, changes);
    log({ flow: args.flow, regno: me.regno }, "device: updated");
    return null;
  },
});

/** The install as the backend keeps it: no keys or token, only whether it has a push token. */
export const info = query({
  args: {},
  handler: async (ctx) => {
    const { device } = await caller(ctx);
    return {
      deviceId: device.deviceId,
      installHash: device.installHash ?? null,
      label: device.label,
      platform: device.platform,
      pushToken: deviceFcmToken(device) !== null,
      createdAt: device.createdAt,
    };
  },
});

/** The install deletes itself: with `mailbox` it leaves that address first (deleting it when it
 * was the last install on it); its row, FCM token, sealed mail and refresh tokens go, which also
 * takes it off its account's phones. Its access keys stay, with no phone to ask. */
export const remove = mutation({
  args: { flow: v.string(), mailbox: v.optional(v.string()) },
  handler: async (ctx, { flow, mailbox }) => {
    const me = await caller(ctx);
    if (mailbox) {
      try {
        await leaveMailbox(ctx, me.deviceId, mailbox, me.account?._id ?? null, { deleteWhenLast: true });
      } catch (e) {
        if (errorData(e)?.code !== "mailbox_not_found") throw e;
        // Not on that address (any more): leaving it is what was wanted. It throws before writing.
      }
    }
    await unlinkPhone(ctx, me.device);
    await ctx.db.delete(me.device._id);
    log({ flow, regno: me.regno }, "device: an install deleted itself");
    return null;
  },
});
