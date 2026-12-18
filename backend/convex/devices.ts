// The install itself. It is registered by `auth:token`; these change, show and delete it.

import { type Infer, v } from "convex/values";
import { internal } from "./_generated/api";
import type { Doc } from "./_generated/dataModel";
import { type MutationCtx, mutation, query } from "./_generated/server";
import { activePackOf, unlinkPhone } from "./lib/accounts";
import { fcmToken, memberLabel, platform, sealKey } from "./lib/checks";
import { badRequest, errorData, fail } from "./lib/errors";
import { type Caller, caller, deviceFcmToken, realCaller } from "./lib/identity";
import { leaveMailbox } from "./lib/mailboxes";
import { log, now } from "./lib/util";
import { rateLimits } from "./lib/rateLimits";
import { sha256Hex } from "./lib/crypto";
import { cleanInstallHash, cleanPackHash, packInteger, packsOf, requireText, versionPolicyRow } from "./lib/clientConfig";
import { packChannel, packErrorInput, packReport } from "./schema";

type Pack = Infer<typeof packReport>;
type Reporter = Pick<Doc<"packRollbacks">, "installHash" | "platform" | "accountId" | "regno" | "deviceId">;

async function verifiedInstallHash({ device, regno, deviceId }: Caller, supplied?: string) {
  const hash = supplied === undefined ? device.installHash : cleanInstallHash(supplied);
  // A pasted hash alone must never let another phone claim its history or assignments.
  if (hash && hash !== await sha256Hex(`vmate:install:v1\n${regno.toUpperCase()}\n${deviceId}`)) {
    badRequest("installHash does not match this account and device.");
  }
  return hash;
}

async function checkRollout(ctx: MutationCtx, channel: Pack["channel"], sha: string, at: number) {
  const active = packsOf(await versionPolicyRow(ctx))[channel];
  if (!active || active.archiveSha256 !== sha || active.rolloutPct <= 0) return;

  const failures = await ctx.db.query("packRollbacks")
    .withIndex("by_channel_at", (q) => q.eq("channel", channel).gte("at", at - 86400).lte("at", at))
    .filter((q) => q.eq(q.field("fromSha256"), sha)).order("desc").collect();
  const installs = new Set<string>();
  const reasons = new Map<string, number>();
  for (const failure of failures) {
    const key = failure.installHash ?? failure.deviceId;
    if (installs.has(key)) continue;
    installs.add(key);
    reasons.set(failure.reason, (reasons.get(failure.reason) ?? 0) + 1);
  }
  const rollbacks = installs.size;
  if (rollbacks < 3) return;

  // Rolled-back phones usually report a different archive. Include each exposed install once.
  const linked = ctx.db.query("devices").withIndex("by_packSha", (q) => q.eq("pack.sha256", sha));
  for await (const row of linked) {
    if (row.accountId && row.pack?.channel === channel) installs.add(row.installHash ?? row.deviceId);
  }
  const anonymous = ctx.db.query("packInstalls").withIndex("by_packSha", (q) => q.eq("pack.sha256", sha));
  for await (const row of anonymous) {
    if (!row.accountId && row.pack.channel === channel) installs.add(row.installHash);
  }
  const rate = rollbacks * 100 / installs.size;
  if (rollbacks < 5 && (installs.size < 5 || rate <= 5)) return;

  const topReason = [...reasons].sort((a, b) => b[1] - a[1])[0][0];
  const summary = `Auto-frozen: ${rollbacks} rollbacks (${Number(rate.toFixed(1))}%) — ${topReason}`;
  await ctx.runMutation(internal.config.setScriptPack, {
    ...active, rolloutPct: 0, autoFrozenAt: at, autoFreezeReason: summary,
  });
  await ctx.db.insert("adminAuditLog", {
    at, actor: "system", actorDiscordId: "system", actorName: "circuit-breaker", source: "system",
    action: "script_pack.auto_freeze", target: channel, summary,
  });
}

async function recordPack(ctx: MutationCtx, pack: Pack, reporter: Reporter, previous: Pack["lastRollback"]) {
  const reportedAt = now();
  for (const field of ["version", "api", "engineVersion", "pendingAttempts"] as const) {
    packInteger(pack[field], field);
  }
  pack.sha256 = cleanPackHash(pack.sha256);
  if (pack.contentSha256 != null) pack.contentSha256 = cleanPackHash(pack.contentSha256, "contentSha256");

  if (pack.quarantined) {
    if (pack.quarantined.length > 32) badRequest("At most 32 quarantined entries.");
    pack.quarantined = pack.quarantined.map((name) => requireText(name, 80, "entry"));
  }

  const event = pack.lastRollback;
  let rollbackSha: string | undefined;
  if (event) {
    packInteger(event.fromVersion, "fromVersion");
    packInteger(event.at, "at");
    event.fromSha256 = cleanPackHash(event.fromSha256, "fromSha256");
    if ([...event.reason].length > 160) badRequest("reason must be at most 160 characters.");
    if (!previous || event.at > previous.at) {
      rollbackSha = event.fromSha256;
      await ctx.db.insert("packRollbacks", {
        ...event, ...reporter, channel: pack.channel, toVersion: pack.version, toSha256: pack.sha256,
        engineVersion: pack.engineVersion, expiresAt: reportedAt + 30 * 86400,
      });
    }
  }
  // A stale or omitted event must not reset the deduplication timestamp.
  if (previous && (!event || event.at <= previous.at)) pack.lastRollback = previous;
  return { status: { ...pack, reportedAt }, rollbackSha };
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

async function anonymousReporter(
  ctx: MutationCtx, hash: string, os: string, limit: "anonymousPack" | "anonymousPackErrors",
) {
  const installHash = cleanInstallHash(hash);
  const kind = platform(os);
  if (!kind.ok) return badRequest(kind.message);
  const { ok, retryAfter } = await rateLimits.limit(ctx, limit, { key: installHash });
  if (!ok) fail("rate_limited", "Too many pack reports.", { retryAfterMs: retryAfter });
  const row = await installByHash(ctx, installHash);
  return {
    row,
    reporter: {
      installHash, platform: kind.value!, accountId: row?.accountId,
      regno: row?.regno ?? null, deviceId: row?.deviceId ?? installHash.slice(0, 16),
    },
  };
}

const errorBatch = v.object({
  flow: v.string(), channel: packChannel, version: v.number(), sha256: v.string(),
  engineVersion: v.number(), platform: v.string(), errors: v.array(packErrorInput),
});

async function recordErrors(ctx: MutationCtx, batch: Infer<typeof errorBatch>, reporter: Reporter) {
  const { channel, version, engineVersion, errors } = batch;
  if (errors.length < 1 || errors.length > 20) badRequest("Send 1 to 20 errors per batch.");
  const sha256 = cleanPackHash(batch.sha256);
  packInteger(version, "version");
  packInteger(engineVersion, "engineVersion");
  const expiresAt = now() + 30 * 86400;
  for (const error of errors) {
    const entry = requireText(error.entry, 80, "entry");
    if ([...error.message].length > 240) badRequest("message must be at most 240 characters.");
    packInteger(error.count, "count", 1, 10000);
    packInteger(error.at, "at");
    await ctx.db.insert("packErrors", { ...reporter, channel, version, sha256, engineVersion, ...error, entry, expiresAt });
  }
  return null;
}

export const reportAnonymousPackErrors = mutation({
  args: { ...errorBatch.fields, installHash: v.string() },
  handler: async (ctx, args) => {
    const { reporter } = await anonymousReporter(ctx, args.installHash, args.platform, "anonymousPackErrors");
    return recordErrors(ctx, args, reporter);
  },
});

export const reportPackErrors = mutation({
  args: { ...errorBatch.fields, installHash: v.optional(v.string()) },
  handler: async (ctx, args) => {
    const me = await realCaller(ctx);
    const installHash = await verifiedInstallHash(me, args.installHash);
    const kind = platform(args.platform);
    if (!kind.ok) return badRequest(kind.message);
    return recordErrors(ctx, args, {
      installHash, accountId: me.account._id, regno: me.regno, deviceId: me.deviceId, platform: kind.value!,
    });
  },
});

export const reportAnonymousPack = mutation({
  args: { flow: v.string(), installHash: v.string(), platform: v.string(), pack: packReport },
  handler: async (ctx, args) => {
    const { row, reporter } = await anonymousReporter(ctx, args.installHash, args.platform, "anonymousPack");
    const { status, rollbackSha } = await recordPack(ctx, args.pack, reporter, row?.pack.lastRollback);
    await saveInstall(ctx, row, reporter.installHash, reporter.platform, status);
    if (rollbackSha) await checkRollout(ctx, status.channel, rollbackSha, status.reportedAt);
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
    const me = await caller(ctx);
    const { account, device, deviceId, regno } = me;
    const installHash = await verifiedInstallHash(me, supplied);
    const row = installHash ? await installByHash(ctx, installHash) : null;
    let previous = device.pack?.lastRollback;
    const last = row?.pack.lastRollback;
    if (last && (!previous || last.at > previous.at)) previous = last;
    const { status, rollbackSha } = await recordPack(ctx, pack, {
      installHash, platform: device.platform, accountId: account?._id, regno: account?.regno ?? null, deviceId,
    }, previous);
    await ctx.db.patch(device._id, { pack: status, installHash });
    if (account) {
      const assignment = row?.accountId ? null : row;
      if (installHash) {
        const link = { accountId: account._id, regno, deviceId };
        await saveInstall(ctx, row, installHash, device.platform, status, link);
        if (!row?.accountId) {
          for (const table of ["packRollbacks", "packErrors"] as const) {
            const events = ctx.db.query(table).withIndex("by_installHash", (q) => q.eq("installHash", installHash));
            for await (const event of events) if (!event.accountId) await ctx.db.patch(event._id, link);
          }
        }
      }
      await ctx.db.patch(account._id, {
        activePack: activePackOf(deviceId, status),
        ...(!account.packChannel && assignment?.assignedChannel && { packChannel: assignment.assignedChannel }),
        ...(!account.packPin && assignment?.packPin && { packPin: assignment.packPin }),
      });
    }
    if (rollbackSha) await checkRollout(ctx, status.channel, rollbackSha, status.reportedAt);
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
