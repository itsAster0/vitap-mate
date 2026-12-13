// Admin dashboard auth: Discord OAuth state signing, origin allowlist, and `requireAdmin` guard
// for all `admin:*` Convex queries, mutations, and actions.
//
// Fail-closed: if `DISCORD_ADMIN_USER_ID` is unset or invalid, every admin call is denied.
// Phone JWTs and extension key JWTs carry `kind === undefined` or `kind === "key"` and are always
// rejected.

import type { ActionCtx, MutationCtx, QueryCtx } from "../_generated/server";
import { fromBase64Url, toBase64Url } from "./base64";
import { hashesEqual, randomHex, sha256Hex } from "./crypto";
import { isDiscordSnowflake } from "./discordVerify";
import { fail } from "./errors";
import { parseObject, str } from "./util";

const DEFAULT_DISCORD_API_URL = "https://discord.com/api/v10";
const STATE_TTL_SECS = 10 * 60;
export const ADMIN_CODE_TTL_SECS = 60;

const utf8 = new TextEncoder();

export type AdminIdentity = {
  userId: string;
  username: string;
};

/** Configured admin Discord snowflake, or null when unset/invalid (fail closed). */
export function adminUserId(): string | null {
  const id = (process.env.DISCORD_ADMIN_USER_ID ?? "").trim();
  return isDiscordSnowflake(id) ? id : null;
}

/** Discord API base URL (supports `DISCORD_API_URL` override in tests). */
export function discordApiBase(): string {
  const override = (process.env.DISCORD_API_URL ?? "").trim().replace(/\/+$/, "");
  return override || DEFAULT_DISCORD_API_URL;
}

/** Allowed dashboard origins from `ADMIN_ORIGINS` or `ADMIN_URL` (comma-separated).
 * Only `https:` origins and loopback `http://localhost` / `http://127.0.0.1` are accepted. */
export function allowedAdminOrigins(): string[] {
  const raw = (process.env.ADMIN_ORIGINS ?? process.env.ADMIN_URL ?? "").trim();
  if (!raw) return [];
  const out: string[] = [];
  for (const entry of raw.split(",")) {
    const trimmed = entry.trim();
    if (!trimmed) continue;
    try {
      const parsed = new URL(trimmed);
      const isHttps = parsed.protocol === "https:";
      const isLocal = parsed.protocol === "http:" && (parsed.hostname === "localhost" || parsed.hostname === "127.0.0.1");
      if (!isHttps && !isLocal) continue;
      if (!out.includes(parsed.origin)) out.push(parsed.origin);
    } catch {
      // Ignore malformed entries.
    }
  }
  return out;
}

/** Picks a validated admin redirect origin, or null if none is allowed / requested is disallowed. */
export function pickAdminOrigin(requested: string | null): string | null {
  const allowed = allowedAdminOrigins();
  if (allowed.length === 0) return null;
  if (!requested || !requested.trim()) return allowed[0];
  try {
    const origin = new URL(requested.trim()).origin;
    return allowed.includes(origin) ? origin : null;
  } catch {
    return null;
  }
}

/** Verifies the Convex caller holds an admin JWT matching `DISCORD_ADMIN_USER_ID`. */
export async function requireAdmin(ctx: QueryCtx | MutationCtx | ActionCtx): Promise<AdminIdentity> {
  const expected = adminUserId();
  if (!expected) fail("unauthenticated", "Admin access is not configured.");
  const identity = await ctx.auth.getUserIdentity();
  if (identity === null || identity.kind !== "admin" || identity.subject !== expected) {
    fail("unauthenticated", "Admin sign-in required.");
  }
  const username = typeof identity.name === "string" && identity.name.trim() ? identity.name.trim() : "admin";
  return { userId: identity.subject, username };
}

async function stateMac(secret: string, payloadB64: string): Promise<string> {
  const key = await crypto.subtle.importKey(
    "raw",
    utf8.encode(`vmate-admin-oauth-state-v1:${secret}`),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = new Uint8Array(await crypto.subtle.sign("HMAC", key, utf8.encode(payloadB64)));
  return toBase64Url(sig);
}

/** Signs an HMAC-protected OAuth state carrying the verified dashboard origin and expiry. */
export async function signOauthState(origin: string, secret: string, nowSecs: number): Promise<string> {
  const payload = toBase64Url(utf8.encode(JSON.stringify({ o: origin, exp: nowSecs + STATE_TTL_SECS, n: randomHex(8) })));
  const sig = await stateMac(secret, payload);
  return `${payload}.${sig}`;
}

/** Verifies an OAuth state token and returns its validated origin, or null if invalid/expired. */
export async function verifyOauthState(token: string, secret: string, nowSecs: number): Promise<string | null> {
  const dot = token.indexOf(".");
  if (dot <= 0 || dot !== token.lastIndexOf(".")) return null;
  const payload = token.slice(0, dot);
  const sig = token.slice(dot + 1);
  if (!payload || !sig) return null;
  const expected = await stateMac(secret, payload);
  // Compare fixed-length hashes so comparison time does not leak signature bytes.
  if (!hashesEqual(await sha256Hex(sig), await sha256Hex(expected))) return null;
  const decoded = fromBase64Url(payload);
  if (!decoded) return null;
  const parsed = parseObject(new TextDecoder().decode(decoded));
  if (!parsed) return null;
  const origin = str(parsed.o);
  const exp = typeof parsed.exp === "number" ? parsed.exp : 0;
  if (!origin || exp <= nowSecs) return null;
  return pickAdminOrigin(origin);
}

/** Applies admin-only CORS headers (restricted strictly to `allowedAdminOrigins()`). */
export function withAdminCors(response: Response, origin: string | null): Response {
  const out = new Response(response.body, response);
  const allowed = allowedAdminOrigins();
  if (origin !== null && allowed.includes(origin)) {
    out.headers.set("access-control-allow-origin", origin);
    out.headers.set("vary", "Origin");
  }
  out.headers.set("access-control-allow-methods", "POST, OPTIONS");
  out.headers.set("access-control-allow-headers", "Content-Type");
  return out;
}
