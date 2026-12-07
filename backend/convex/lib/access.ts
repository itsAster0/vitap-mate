// Invite-only feature flag and allowlist checks shared by public live queries (`access.ts`),
// token issuance (`auth.ts`), and authenticated callers (`lib/identity.ts`).

import type { QueryCtx } from "../_generated/server";
import { accountId } from "./util";

export const INVITE_ONLY_FLAG = "invite_only";
export const DEMO_REGNO_ACCESS = "DEMO2026";
export const NOT_INVITED_MESSAGE = "Vitap Mate is currently invite-only. Your registration number isn't on the invite list yet.";

export type AccessStatus = {
  inviteOnly: boolean;
  allowed: boolean;
  message: string | null;
};

export type InviteOnlyFlag = {
  enabled: boolean;
  message: string | null;
  /** Unix seconds when `invite_only` was turned on (fallback to `updatedAt` for dashboard-edited rows). */
  enabledAt: number | null;
};

/** Reads the `invite_only` feature flag row; absent means invite-only is off. */
export async function inviteOnlyFlag(ctx: QueryCtx): Promise<InviteOnlyFlag> {
  const row = await ctx.db
    .query("featureFlags")
    .withIndex("by_key", (q) => q.eq("key", INVITE_ONLY_FLAG))
    .unique();
  if (!row || !row.enabled) return { enabled: false, message: null, enabledAt: null };
  const trimmed = row.message?.trim();
  return { enabled: true, message: trimmed ? trimmed : null, enabledAt: row.enabledAt ?? row.updatedAt };
}

/** Evaluates invite-only access for `regno` (or flag-only when omitted). Demo always passes. */
export async function accessStatus(ctx: QueryCtx, regno?: string): Promise<AccessStatus> {
  const flag = await inviteOnlyFlag(ctx);
  if (!flag.enabled) return { inviteOnly: false, allowed: true, message: null };
  if (regno === undefined) return { inviteOnly: true, allowed: false, message: flag.message };
  const normalized = accountId(regno);
  if (!normalized) return { inviteOnly: true, allowed: false, message: flag.message };
  if (normalized === DEMO_REGNO_ACCESS) return { inviteOnly: true, allowed: true, message: null };
  const invited = await ctx.db
    .query("invites")
    .withIndex("by_regno", (q) => q.eq("regno", normalized))
    .unique();
  return invited ? { inviteOnly: true, allowed: true, message: null } : { inviteOnly: true, allowed: false, message: flag.message };
}

/** Whether `regno` may use the server right now. When `linkedAt` is passed (for an already-linked
 * device on `renew` / authenticated calls), devices linked strictly before `invite_only` was
 * enabled remain allowed until unlinked or explicitly revoked. */
export async function isAccessAllowed(ctx: QueryCtx, regno: string, linkedAt?: number): Promise<boolean> {
  const flag = await inviteOnlyFlag(ctx);
  if (!flag.enabled) return true;
  const normalized = accountId(regno);
  if (!normalized) return false;
  if (normalized === DEMO_REGNO_ACCESS) return true;
  if (linkedAt !== undefined && flag.enabledAt !== null && linkedAt < flag.enabledAt) return true;
  const invited = await ctx.db
    .query("invites")
    .withIndex("by_regno", (q) => q.eq("regno", normalized))
    .unique();
  return invited !== null;
}
