// Shared Google Service Account OAuth2 JWT-bearer token minter (RS256 via Web Crypto).
// Used by FCM (`push.ts`) and Google Play Developer API (`lib/playApi.ts`).

import { toBase64Url } from "./base64";
import { now } from "./util";

const REFRESH_MARGIN_SECS = 300;
const DEFAULT_TOKEN_URI = "https://oauth2.googleapis.com/token";
const DEFAULT_TIMEOUT_MS = 10_000;

export type GoogleServiceAccount = {
  client_email: string;
  private_key: string;
  project_id?: string;
  token_uri?: string;
};

const utf8 = new TextEncoder();
const tokenCache = new Map<string, { token: string; expires: number }>();

function cacheKey(email: string, scope: string): string {
  return `${email}\n${scope}`;
}

/** Clears cached OAuth access tokens (for a specific email+scope, or all cached entries). */
export function clearGoogleTokenCache(email?: string, scope?: string): void {
  if (email && scope) {
    tokenCache.delete(cacheKey(email, scope));
  } else {
    tokenCache.clear();
  }
}

/** Parses a Google service-account JSON string; returns null if empty or invalid. */
export function parseServiceAccount(raw: string | undefined): GoogleServiceAccount | null {
  const trimmed = (raw ?? "").trim();
  if (!trimmed) return null;
  try {
    const parsed = JSON.parse(trimmed) as Partial<GoogleServiceAccount>;
    if (typeof parsed.client_email !== "string" || !parsed.client_email.trim()) return null;
    if (typeof parsed.private_key !== "string" || !parsed.private_key.trim()) return null;
    return {
      client_email: parsed.client_email,
      private_key: parsed.private_key,
      project_id: typeof parsed.project_id === "string" ? parsed.project_id : undefined,
      token_uri: typeof parsed.token_uri === "string" && parsed.token_uri.trim() ? parsed.token_uri : DEFAULT_TOKEN_URI,
    };
  } catch {
    return null;
  }
}

/** Exchanges an RS256-signed service-account assertion for an OAuth2 access token, cached per
 * `(client_email, scope)` for the isolate's lifetime. */
export async function googleAccessToken(
  account: GoogleServiceAccount,
  scope: string,
  opts?: { timeoutMs?: number },
): Promise<string> {
  const at = now();
  const key = cacheKey(account.client_email, scope);
  const existing = tokenCache.get(key);
  if (existing && existing.expires > at + REFRESH_MARGIN_SECS) return existing.token;

  const tokenUri = account.token_uri || DEFAULT_TOKEN_URI;
  const part = (o: object) => toBase64Url(utf8.encode(JSON.stringify(o)));
  const unsigned = `${part({ alg: "RS256", typ: "JWT" })}.${part({
    iss: account.client_email,
    scope,
    aud: tokenUri,
    iat: at,
    exp: at + 3600,
  })}`;
  const body = account.private_key
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => !l.startsWith("-----"))
    .join("");
  const der = Uint8Array.from(atob(body), (c) => c.charCodeAt(0));
  const algorithm = { name: "RSASSA-PKCS1-v1_5", hash: { name: "SHA-256" } };
  const cryptoKey = await crypto.subtle.importKey("pkcs8", der, algorithm, false, ["sign"]);
  const sig = new Uint8Array(await crypto.subtle.sign(algorithm, cryptoKey, utf8.encode(unsigned)));
  const response = await fetch(tokenUri, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: `grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion=${unsigned}.${toBase64Url(sig)}`,
    signal: AbortSignal.timeout(opts?.timeoutMs ?? DEFAULT_TIMEOUT_MS),
  });
  if (response.status !== 200) throw new Error(`token exchange failed: ${response.status}`);
  const token = (await response.json()) as { access_token: string; expires_in: number };
  tokenCache.set(key, { token: token.access_token, expires: at + token.expires_in });
  return token.access_token;
}
