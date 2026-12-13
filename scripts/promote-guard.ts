// Pre-promotion safety guard for Google Play promotions:
// 1. Refuses if Google Play's `production` track currently has any release `IN_REVIEW`
//    (Fastlane `supply` cancels and restarts in-flight Play reviews).
// 2. Optionally verifies the live server's `/guides/updates.json` already serves the
//    checkout's `versionCode` before promoting to production.
//
// Usage:
//   bun scripts/promote-guard.ts [--check-server] [--key fastlane/key.json]

import { readFileSync } from "node:fs";
import { createSign } from "node:crypto";

const ROOT = new URL("..", import.meta.url).pathname;
const MODULE_YAML = `${ROOT}app/module.yaml`;
const DEFAULT_KEY = `${ROOT}fastlane/key.json`;
const DEFAULT_PKG = "com.vitap_pal.app";
const PLAY_SCOPE = "https://www.googleapis.com/auth/androidpublisher";
const DEFAULT_SERVER = "https://vmate.aster0.dev";

function readCheckoutVersion(): { version: string; code: number } {
  const yaml = readFileSync(MODULE_YAML, "utf8");
  const version = /^\s*versionName:\s*"?([\d.]+)"?/m.exec(yaml)?.[1];
  const code = Number(/^\s*versionCode:\s*(\d+)/m.exec(yaml)?.[1]);
  if (!version || !Number.isInteger(code)) {
    throw new Error("Could not read versionName / versionCode from app/module.yaml");
  }
  return { version, code };
}

function base64Url(input: string | Buffer): string {
  return Buffer.from(input).toString("base64").replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

async function getPlayAccessToken(keyPath: string): Promise<string> {
  const raw = JSON.parse(readFileSync(keyPath, "utf8")) as {
    client_email?: string;
    private_key?: string;
    token_uri?: string;
  };
  if (!raw.client_email || !raw.private_key) {
    throw new Error(`${keyPath} is missing client_email or private_key`);
  }
  const tokenUri = raw.token_uri || "https://oauth2.googleapis.com/token";
  const nowSec = Math.floor(Date.now() / 1000);
  const header = base64Url(JSON.stringify({ alg: "RS256", typ: "JWT" }));
  const claim = base64Url(
    JSON.stringify({
      iss: raw.client_email,
      scope: PLAY_SCOPE,
      aud: tokenUri,
      iat: nowSec,
      exp: nowSec + 300,
    }),
  );
  const signingInput = `${header}.${claim}`;
  const signer = createSign("RSA-SHA256");
  signer.update(signingInput);
  const sig = base64Url(signer.sign(raw.private_key));
  const res = await fetch(tokenUri, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      grant_type: "urn:ietf:params:oauth:grant-type:jwt-bearer",
      assertion: `${signingInput}.${sig}`,
    }),
    signal: AbortSignal.timeout(15_000),
  });
  if (!res.ok) {
    throw new Error(`Google OAuth token exchange failed (${res.status})`);
  }
  const json = (await res.json()) as { access_token?: string };
  if (!json.access_token) throw new Error("Google OAuth response missing access_token");
  return json.access_token;
}

async function assertNotInReview(accessToken: string): Promise<void> {
  const pkg = process.env.PLAY_PACKAGE_NAME?.trim() || DEFAULT_PKG;
  const url = `https://androidpublisher.googleapis.com/androidpublisher/v3/applications/${encodeURIComponent(pkg)}/tracks/production/releases`;
  const res = await fetch(url, {
    headers: { authorization: `Bearer ${accessToken}` },
    signal: AbortSignal.timeout(15_000),
  });
  if (!res.ok) {
    throw new Error(`Google Play production track check failed (${res.status})`);
  }
  const body = (await res.json()) as {
    releases?: Array<{ name?: string; releaseLifecycleState?: string; versionCodes?: Array<string | number> }>;
  };
  const inReview = (body.releases ?? []).find((r) => r.releaseLifecycleState === "IN_REVIEW");
  if (inReview) {
    const label = inReview.name || inReview.versionCodes?.join(",") || "active release";
    throw new Error(
      `Production already has ${label} IN_REVIEW on Google Play — aborting so the in-flight review is not cancelled.`,
    );
  }
  console.log("promote-guard: production track is clear (no IN_REVIEW release)");
}

async function assertServerHasRelease(code: number, version: string): Promise<void> {
  const server = (process.env.VMATE_SERVER_URL?.trim() || DEFAULT_SERVER).replace(/\/+$/, "");
  const url = `${server}/guides/updates.json`;
  const res = await fetch(url, { signal: AbortSignal.timeout(15_000) });
  if (!res.ok) {
    throw new Error(`Could not fetch ${url} (${res.status})`);
  }
  const json = (await res.json()) as { releases?: Array<{ code?: number; version?: string }> };
  const found = (json.releases ?? []).some((r) => r.code === code);
  if (!found) {
    throw new Error(
      `${url} does not include ${version} (${code}) yet. Deploy Convex first (convex-deploy.yml or \`cd backend && bunx convex deploy\`), or pass skip_server_check=true to override.`,
    );
  }
  console.log(`promote-guard: ${server} already serves ${version} (${code})`);
}

async function main(): Promise<void> {
  const args = process.argv.slice(2);
  const checkServer = args.includes("--check-server");
  const keyIdx = args.indexOf("--key");
  const keyPath = keyIdx >= 0 && args[keyIdx + 1] ? args[keyIdx + 1] : DEFAULT_KEY;

  const { version, code } = readCheckoutVersion();
  const token = await getPlayAccessToken(keyPath);
  await assertNotInReview(token);
  if (checkServer) {
    await assertServerHasRelease(code, version);
  }
}

main().catch((err) => {
  console.error(`promote-guard: ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
