// Tokens the backend signs or checks with Web Crypto.
//
// - The access JWT: ES256 with `JWT_PRIVATE_JWK` (a P-256 JWK as JSON). Convex
//   checks it through auth.config.ts against `JWT_PUBLIC_JWK`. ECDSA needs
//   randomness, so only actions sign.

import { toBase64Url } from "./base64";
import { env } from "./util";

export const AUDIENCE = "vmate";
/** A phone's JWT. Long, as every call checks the phone is still linked: removing it ends access
 * at once, and a renewal is one signed call. */
export const ACCESS_TTL_SECS = 7 * 24 * 3600;
/** An access key's JWT (the extension's). */
export const KEY_TTL_SECS = 24 * 3600;
/** An admin dashboard JWT (issued after Discord OAuth verifying `DISCORD_ADMIN_USER_ID`). */
export const ADMIN_TTL_SECS = 7 * 24 * 3600;

const utf8 = new TextEncoder();
const part = (value: object) => toBase64Url(utf8.encode(JSON.stringify(value)));

export type AccessClaims = { sub: string; regno: string; acct: string; demo?: true };
/** An access key's JWT for the extension's socket: `sub` is the key's SHA-256. It carries no
 * `regno` or `acct`, so nothing that wants a phone can take it. */
export type KeyClaims = { sub: string; kind: "key" };
/** An admin dashboard JWT: `sub` is the admin's Discord user ID. `identity.ts` refuses any token
 * with a `kind` claim, so it can never act as a phone or access key. */
export type AdminClaims = { sub: string; kind: "admin"; name?: string };

/** A compact JWT for `claims` from `nowSecs`: [`ACCESS_TTL_SECS`] for a phone, [`KEY_TTL_SECS`]
 * for an access key, [`ADMIN_TTL_SECS`] for an admin session. */
export async function signAccessJwt(claims: AccessClaims | KeyClaims | AdminClaims, nowSecs: number): Promise<{ jwt: string; expiresAt: number }> {
  const raw = process.env.JWT_PRIVATE_JWK;
  if (!raw) throw new Error("JWT_PRIVATE_JWK is not configured");
  const jwk = JSON.parse(raw) as JsonWebKey & { kid?: string };
  const { kid, ...keyData } = jwk;
  const key = await crypto.subtle.importKey("jwk", keyData, { name: "ECDSA", namedCurve: "P-256" }, false, ["sign"]);
  const ttl = "kind" in claims ? (claims.kind === "admin" ? ADMIN_TTL_SECS : KEY_TTL_SECS) : ACCESS_TTL_SECS;
  const exp = nowSecs + ttl;
  const header = part({ alg: "ES256", typ: "JWT", ...(kid ? { kid } : {}) });
  const payload = part({ iss: env("PUBLIC_URL"), aud: AUDIENCE, iat: nowSecs, exp, ...claims });
  // Web Crypto's ECDSA signature is the raw r‖s that JWS wants.
  const sig = new Uint8Array(await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, key, utf8.encode(`${header}.${payload}`)));
  return { jwt: `${header}.${payload}.${toBase64Url(sig)}`, expiresAt: exp * 1000 };
}
