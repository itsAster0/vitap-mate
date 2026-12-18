// HTTP actions for the extension, MCP clients, the engine, the verifier and
// the mail Worker (see `backend/API.md`): key routes, pairing, OAuth, `/mcp`,
// `/guides/*`, `/internal/*` and `/healthz`. Phones use functions over the socket.

import { hasTraversalSegment, stripHopByHopHeaders } from "@vmate/edge-kit/http";
import { MAIL_INTERNAL_PATH, type MailInternalBody } from "@vmate/edge-kit/mailbox";
import { isValidOtp } from "@vmate/edge-kit/vtop";
import { httpRouter } from "convex/server";
import { rateLimits } from "./lib/rateLimits";
import { internal } from "./_generated/api";
import { type ActionCtx, httpAction } from "./_generated/server";
import { KEY_PREFIX, type KeyVia, isAccountId, ready } from "./lib/accountState";
import { adminUserId, discordApiBase, pickAdminOrigin, signOauthState, verifyOauthState, withAdminCors } from "./lib/adminAuth";
import { fromBase64 } from "./lib/base64";
import { randomHex, sha256Hex } from "./lib/crypto";
import { GUIDE_FILES } from "./lib/guideFiles";
import { badRequest, empty, error, errorData } from "./lib/errors";
import { engineSend, w3cTrace } from "./lib/engine";
import { MAX_BODY_BYTES, addressOf, bearer, clientIp, corsRoutes, headerHolds, holds, jsonBody, notInternal, readBodyCapped, route } from "./lib/httpKit";
import { signAccessJwt } from "./lib/jwt";
import { seal } from "./lib/mailSeal";
import { page, pairingPage } from "./lib/oauthPage";
import { POLL_AFTER_MS, generatePairCode, pairCode } from "./lib/pairing";
import { presignPackDownload } from "./lib/s3Presign";
import { accountId, env, logError, logWarn, now, parseObject, str } from "./lib/util";
import { appendUtm, isBotOrPrefetch } from "./lib/community";
import { isIconName } from "./community";
import { handleDiscordInteraction } from "./discord";
import { hostOf, redirectMatches, redirectUriOk, s256 } from "./oauth";
import { begin, cachedCookies } from "./sessions";

export const VERSION = "3.2.0";

const http = httpRouter();
const get = (path: string, handler: (ctx: ActionCtx, req: Request) => Promise<Response>) => http.route({ path, method: "GET", handler: route(handler) });
const post = (path: string, handler: (ctx: ActionCtx, req: Request) => Promise<Response>) => http.route({ path, method: "POST", handler: route(handler) });

const MCP_TIMEOUT_MS = 32_000;
const NO_STORE = { "cache-control": "no-store", pragma: "no-cache" } as const;

const MCP_EXTRA_STRIP_HEADERS = new Set([
  "x-vtop-internal",
  "x-vtop-asker-ip",
  "x-vtop-flow",
  "x-vtop-regno",
]);

function decodeSegment(raw: string): string {
  try {
    return decodeURIComponent(raw);
  } catch {
    return badRequest("Malformed URL encoding.");
  }
}

/** `If-None-Match` holds `etag` (a list, weak validators and `*` included). */
function etagMatches(header: string | null, etag: string): boolean {
  if (!header) return false;
  return header.split(",").some((tag) => {
    const t = tag.trim();
    return t === "*" || t.replace(/^W\//, "") === etag;
  });
}

/** Checks per-IP limit first so one throttled caller cannot burn the global allowance. */
async function rateLimited(
  ctx: ActionCtx,
  req: Request,
  ipLimit: "oauthRegisterIp" | "oauthAuthorizeIp" | "oauthPollIp" | "oauthTokenIp" | "pairIp" | "adminAuthIp",
  globalLimit: "oauthRegister" | "oauthAuthorize" | "oauthPoll" | "oauthToken" | "pairGlobal" | "adminAuthGlobal",
): Promise<boolean> {
  if (!(await rateLimits.limit(ctx, ipLimit, { key: clientIp(req) ?? "unknown" })).ok) return true;
  return !(await rateLimits.limit(ctx, globalLimit)).ok;
}

get("/healthz", async () => Response.json({ service: "vmate-convex", version: VERSION }));

// ---- key holders (extension, MCP) -----------------------------------------------------------

const keyUnknown = () => error(401, "key_unknown", "Unknown or revoked access key.");

/** The SHA-256 of the access key on the request, or null when it has none. */
async function keyHashOf(req: Request): Promise<string | null> {
  const presented = bearer(req);
  return presented.startsWith(KEY_PREFIX) ? sha256Hex(presented) : null;
}

/** Which app a key call comes from: vtop-mcp says so in `x-vtop-client`; anything else is the
 * browser extension. */
function keyVia(req: Request): KeyVia {
  return req.headers.get("x-vtop-client")?.trim().toLowerCase() === "mcp" ? "mcp" : "extension";
}

/** Where a key call came from. The extension calls us itself; an AI app's call comes through our
 * engine, which says in `x-vtop-asker-ip` the address its `/mcp` call came from (as `mcp` below
 * passed it on), believed only with the internal token in `x-vtop-internal`. */
async function askerIp(req: Request, via: KeyVia): Promise<string | null> {
  if (via === "extension") return clientIp(req);
  return (await fromEngine(req)) ? addressOf(req.headers.get("x-vtop-asker-ip")) : null;
}

/** Whether our engine made this key call (vtop-mcp, proved with the internal token). */
function fromEngine(req: Request): Promise<boolean> {
  return headerHolds(req, "x-vtop-internal", process.env.INTERNAL_TOKEN);
}

const sessionOff = () =>
  error(
    403,
    "session_off",
    "The student has not let this access key sign in to VTOP as them. They can turn it on in VITAP Mate → Settings → Connected apps → this key.",
  );

for (const spec of [
  ...corsRoutes("GET", { path: "/v1/whoami" }, async (ctx, req) => {
    const keyHash = await keyHashOf(req);
    const view = keyHash && (await ctx.runQuery(internal.sessions.whoami, { keyHash }));
    return view ? Response.json(view) : keyUnknown();
  }),
  ...corsRoutes("POST", { path: "/v1/session" }, async (ctx, req) => {
    const keyHash = await keyHashOf(req);
    const via = keyVia(req);
    const started = keyHash && (await ctx.runMutation(internal.sessions.start, { keyHash, via, ip: await askerIp(req, via), engine: await fromEngine(req) }));
    if (!started) return keyUnknown();
    if (started.sessionOff) return sessionOff();
    if (started.limited) return error(429, "rate_limited", "Too many requests for this account.", { headers: { "retry-after": "60" } });
    const cached = await cachedCookies(ctx, started.accountId, started.regno, started.cached, null, w3cTrace(req));
    console.log(`[regno=${started.regno}] account: a key asked for a session (${cached ? "cached" : "new request"})`);
    if (cached) return Response.json(ready(cached.cookies, started.source), { headers: NO_STORE });
    const opened = await ctx.runMutation(internal.sessions.open, { accountId: started.accountId, keyHash, requestId: crypto.randomUUID(), asker: started.asker });
    if (opened.opened) await begin(ctx, opened.requestId, opened.opened);
    const state = await ctx.runQuery(internal.sessions.state, { requestId: opened.requestId });
    return Response.json(state?.startedView ?? opened.joined, { status: 202, headers: { "retry-after": "2", ...NO_STORE } });
  }),
  ...corsRoutes("GET", { pathPrefix: "/v1/session/requests/" }, async (ctx, req) => {
    const keyHash = await keyHashOf(req);
    const accountId = keyHash && (await ctx.runQuery(internal.sessions.pollHolder, { keyHash, engine: await fromEngine(req) }));
    if (!accountId) return keyUnknown();
    if (accountId === "session_off") return sessionOff();
    const requestId = decodeSegment(new URL(req.url).pathname.slice("/v1/session/requests/".length)).trim();
    const { status, body } = await ctx.runQuery(internal.sessions.poll, { accountId, requestId });
    return Response.json(body, { status, headers: NO_STORE });
  }),
  ...corsRoutes("POST", { path: "/v1/session/expire" }, async (ctx, req) => {
    const keyHash = await keyHashOf(req);
    const accountId = keyHash && (await ctx.runQuery(internal.sessions.keyHolder, { keyHash }));
    if (!accountId) return keyUnknown();
    await ctx.runMutation(internal.sessions.clearSession, { accountId });
    return empty();
  }),
  // A key JWT for the extension's socket (extension.ts). `no-store`: it is a credential.
  ...corsRoutes("POST", { path: "/v1/key/token" }, async (ctx, req) => {
    const keyHash = await keyHashOf(req);
    if (!keyHash) return keyUnknown();
    const ok = await ctx.runMutation(internal.extension.tokenFor, { keyHash });
    if (!ok) return keyUnknown();
    if (ok.limited) return error(429, "rate_limited", "Too many token requests for this account.", { headers: { "retry-after": "60" } });
    const { jwt, expiresAt } = await signAccessJwt({ sub: keyHash, kind: "key" }, now());
    return Response.json({ jwt, expiresAt }, { headers: NO_STORE });
  }),
  // Public client config (config:status as JSON), for phones before sign-in, the extension and
  // web tools. Revalidated with the ETag; 60 s so a kill-switch reaches everyone within a minute.
  ...corsRoutes("GET", { path: "/v1/config" }, async (ctx, req) => {
    const json = JSON.stringify(await ctx.runQuery(internal.config.adminSnapshot, {}));
    const etag = `"${await sha256Hex(json)}"`;
    const headers = { etag, "cache-control": "public, max-age=60, must-revalidate", "access-control-expose-headers": "ETag" };
    if (etagMatches(req.headers.get("if-none-match"), etag)) return new Response(null, { status: 304, headers });
    return new Response(json, { headers: { ...headers, "content-type": "application/json" } });
  }),
  // The extension polls for the key the app made with its code.
  ...corsRoutes("POST", { path: "/v1/pair" }, async (ctx, req) => {
    if (await rateLimited(ctx, req, "pairIp", "pairGlobal")) {
      return error(429, "rate_limited", "Too many pairing requests; slow down.", { headers: { "retry-after": "10" } });
    }
    const code = pairCode(str((await jsonBody(req))?.code));
    if (code === null) return error(400, "bad_request", "code must be a pairing code.");
    const key = await ctx.runMutation(internal.pair.take, { codeHash: await sha256Hex(code) });
    if (key === null) return Response.json({ status: "pending", pollAfterMs: POLL_AFTER_MS }, { status: 202, headers: NO_STORE });
    console.log("pair: handed a key to the extension");
    return Response.json({ status: "ready", key }, { headers: NO_STORE });
  }),
]) {
  http.route(spec);
}

// ---- OAuth for MCP clients ------------------------------------------------------------------

const issuer = () => env("PUBLIC_URL");
const mcpUrl = () => `${issuer()}/mcp`;
const challenge = () => `Bearer resource_metadata="${issuer()}/.well-known/oauth-protected-resource/mcp"`;

/** `/register` and `/token` answer RFC 6749's `{ error, error_description }`. */
function oauthError(code: string, description: string, status = 400): Response {
  return Response.json({ error: code, error_description: description }, { status, headers: { "cache-control": "no-store" } });
}

function cors(response: Response): Response {
  const body = response.status === 204 || response.status === 304 ? null : response.body;
  const out = new Response(body, response);
  out.headers.set("access-control-allow-origin", "*");
  out.headers.set("access-control-allow-methods", "GET, POST, DELETE, OPTIONS");
  out.headers.set("access-control-allow-headers", "Content-Type, Authorization, MCP-Protocol-Version");
  out.headers.set("access-control-expose-headers", "WWW-Authenticate");
  return out;
}

const resourceMetadata = async () =>
  cors(Response.json({ resource: mcpUrl(), authorization_servers: [issuer()], bearer_methods_supported: ["header"], resource_name: "vitapmate" }));

const serverMetadata = async () => {
  const base = issuer();
  return cors(
    Response.json({
      issuer: base,
      authorization_endpoint: `${base}/authorize`,
      token_endpoint: `${base}/token`,
      registration_endpoint: `${base}/register`,
      response_types_supported: ["code"],
      grant_types_supported: ["authorization_code"],
      code_challenge_methods_supported: ["S256"],
      token_endpoint_auth_methods_supported: ["none"],
      authorization_response_iss_parameter_supported: true,
    }),
  );
};

for (const path of ["/.well-known/oauth-protected-resource", "/.well-known/oauth-protected-resource/mcp"]) get(path, resourceMetadata);
for (const path of ["/.well-known/oauth-authorization-server", "/.well-known/oauth-authorization-server/mcp"]) get(path, serverMetadata);
for (const path of [
  "/.well-known/oauth-protected-resource",
  "/.well-known/oauth-protected-resource/mcp",
  "/.well-known/oauth-authorization-server",
  "/.well-known/oauth-authorization-server/mcp",
  "/register",
  "/token",
]) {
  http.route({ path, method: "OPTIONS", handler: route(async () => cors(empty())) });
}

/** The resource a client may ask a token for (RFC 8707): `/mcp`, or this host. */
const resourceOk = (resource: string) => {
  const trim = (u: string) => u.replace(/\/+$/, "");
  return [mcpUrl(), issuer()].map(trim).includes(trim(resource));
};

post("/register", async (ctx, req) => {
  const raw = await readBodyCapped(req, MAX_BODY_BYTES);
  if (raw === null) return cors(error(413, "too_large", "The request is too large."));
  const body = parseObject(new TextDecoder().decode(raw));
  if (!body) return cors(oauthError("invalid_client_metadata", "The body must be a JSON object."));
  const uris = body.redirect_uris;
  if (!Array.isArray(uris) || uris.length === 0 || uris.length > 20 || !uris.every((u) => typeof u === "string" && redirectUriOk(u))) {
    return cors(oauthError("invalid_redirect_uri", "redirect_uris must be 1 to 20 https, loopback http or app-scheme URIs without a fragment."));
  }
  const grants = body.grant_types;
  if (grants !== undefined && (!Array.isArray(grants) || !grants.includes("authorization_code"))) {
    return cors(oauthError("invalid_client_metadata", "Only the authorization_code grant is supported."));
  }
  let name = [...(str(body.client_name)?.trim().replace(/\s+/g, " ") || "MCP app")].slice(0, 40).join("");
  // The app reads a key named "Browser" as the extension's.
  if (name.toLowerCase() === "browser") name = "MCP app";
  if (await rateLimited(ctx, req, "oauthRegisterIp", "oauthRegister")) {
    return cors(error(429, "rate_limited", "Too many apps registered just now; try again later.", { headers: { "retry-after": "600" } }));
  }
  const at = now();
  const clientId = `vmc_${randomHex(16)}`;
  await ctx.runMutation(internal.oauth.register, { clientId, name, redirectUris: uris as string[], at });
  console.log("oauth: registered a client");
  return cors(
    Response.json(
      {
        client_id: clientId,
        client_id_issued_at: at,
        client_name: name,
        redirect_uris: uris,
        grant_types: ["authorization_code"],
        response_types: ["code"],
        token_endpoint_auth_method: "none",
      },
      { status: 201, headers: { "cache-control": "no-store" } },
    ),
  );
});

get("/authorize", async (ctx, req) => {
  if (await rateLimited(ctx, req, "oauthAuthorizeIp", "oauthAuthorize")) {
    const limited = page("Too many requests", "<p>Too many sign-in attempts right now. Try again in a few minutes.</p>", 429);
    limited.headers.set("retry-after", "60");
    return limited;
  }
  const params = new URL(req.url).searchParams;
  const clientId = params.get("client_id") ?? "";
  const redirectUri = params.get("redirect_uri") ?? "";
  const client = clientId ? await ctx.runQuery(internal.oauth.client, { clientId }) : null;
  // Without a known client and one of its redirect URIs, nothing is sent anywhere (RFC 6749
  // §4.1.2.1).
  if (client === null) return page("Unknown app", "<p>This app is not registered here. Start connecting again from the app.</p>", 400);
  if (!redirectMatches(client.redirectUris, redirectUri)) {
    return page("Wrong return address", "<p>This app asked to come back to an address it did not register.</p>", 400);
  }
  const state = params.get("state");
  const back = (code: string, description: string) => {
    const url = new URL(redirectUri);
    url.searchParams.set("error", code);
    url.searchParams.set("error_description", description);
    if (state !== null) url.searchParams.set("state", state);
    url.searchParams.set("iss", issuer());
    return new Response(null, { status: 302, headers: { location: url.href } });
  };
  if (params.get("response_type") !== "code") return back("unsupported_response_type", "Only response_type=code is supported.");
  const codeChallenge = params.get("code_challenge") ?? "";
  if (params.get("code_challenge_method") !== "S256" || !/^[A-Za-z0-9_-]{43}$/.test(codeChallenge)) {
    return back("invalid_request", "PKCE with code_challenge_method=S256 is required.");
  }
  if (state !== null && state.length > 4096) return back("invalid_request", "state is too long.");
  const resource = params.get("resource");
  if (resource !== null && !resourceOk(resource)) return back("invalid_target", "Unknown resource.");
  const code = generatePairCode();
  const poll = randomHex(32);
  await ctx.runMutation(internal.oauth.open, {
    clientId: client.id,
    redirectUri,
    challenge: codeChallenge,
    state,
    codeHash: await sha256Hex(code),
    pollHash: await sha256Hex(poll),
    at: now(),
  });
  console.log("oauth: opened an authorize request");
  return pairingPage(client, hostOf(redirectUri), { pairCode: code, poll });
});

post("/authorize/poll", async (ctx, req) => {
  if (await rateLimited(ctx, req, "oauthPollIp", "oauthPoll")) {
    return error(429, "rate_limited", "Too many poll requests; slow down.", { headers: { "retry-after": "10", "cache-control": "no-store" } });
  }
  const id = str((await jsonBody(req))?.poll) ?? "";
  if (!/^[0-9a-f]{64}$/.test(id)) return error(400, "bad_request", "poll must be a poll id.", { fields: { status: "expired" } });
  const grant = randomHex(32);
  const polled = await ctx.runMutation(internal.oauth.poll, { pollHash: await sha256Hex(id), grantHash: await sha256Hex(grant), at: now() });
  const headers = { "cache-control": "no-store" };
  if (polled.status === "pending") return Response.json({ status: "pending", pollAfterMs: POLL_AFTER_MS }, { status: 202, headers });
  if (polled.status === "expired") return error(410, "request_expired", "The sign-in request expired.", { fields: { status: "expired" }, headers });
  console.log("oauth: an authorize request was approved");
  const url = new URL(polled.redirectUri);
  url.searchParams.set("code", grant);
  if (polled.state !== null) url.searchParams.set("state", polled.state);
  url.searchParams.set("iss", issuer());
  return Response.json({ status: "ready", redirect: url.href }, { headers });
});

post("/token", async (ctx, req) => {
  if (await rateLimited(ctx, req, "oauthTokenIp", "oauthToken")) {
    return cors(error(429, "rate_limited", "Too many token requests; try again later.", { headers: { "retry-after": "60", "cache-control": "no-store" } }));
  }
  const raw = await readBodyCapped(req, MAX_BODY_BYTES);
  if (raw === null) return cors(error(413, "too_large", "The request is too large.", { headers: NO_STORE }));
  const form = new URLSearchParams(new TextDecoder().decode(raw));
  if (form.get("grant_type") !== "authorization_code") return cors(oauthError("unsupported_grant_type", "Only authorization_code is supported."));
  const code = form.get("code") ?? "";
  const clientId = form.get("client_id") ?? "";
  const redirectUri = form.get("redirect_uri") ?? "";
  const verifier = form.get("code_verifier") ?? "";
  if (!code || !clientId || !redirectUri) return cors(oauthError("invalid_request", "code, client_id and redirect_uri are required."));
  if (!/^[A-Za-z0-9._~-]{43,128}$/.test(verifier)) return cors(oauthError("invalid_request", "code_verifier is missing or malformed."));
  const resource = form.get("resource");
  if (resource !== null && !resourceOk(resource)) return cors(oauthError("invalid_target", "Unknown resource."));
  const redeemed = await ctx.runMutation(internal.oauth.redeem, {
    codeHash: await sha256Hex(code),
    clientId,
    redirectUri,
    verifierS256: await s256(verifier),
    at: now(),
  });
  if ("error" in redeemed) return cors(oauthError(redeemed.error, redeemed.description));
  console.log("oauth: issued a token");
  return cors(Response.json({ access_token: redeemed.key, token_type: "Bearer" }, { headers: { "cache-control": "no-store", pragma: "no-cache" } }));
});

// ---- MCP --------------------------------------------------------------------------------------

/** `/mcp` and `/mcp/<key>`: the key is checked here, then the request goes to the engine as it
 * came, with the caller's address for its rate limits. A client with no key is told where to
 * get one (MCP authorization), and so are the engine's own 401s. */
async function mcp(ctx: ActionCtx, req: Request): Promise<Response> {
  if (req.method === "OPTIONS") return cors(empty());
  const url = new URL(req.url);
  if (hasTraversalSegment(url.pathname)) return cors(error(400, "bad_request", "Invalid request path."));
  const pathKey = url.pathname.startsWith("/mcp/") ? url.pathname.slice("/mcp/".length).split("/")[0].trim() : "";
  const unauthorized = (code: string, message: string) =>
    cors(error(401, code, message, { headers: { "www-authenticate": challenge() } }));
  const presented = bearer(req) || pathKey;
  if (!presented) return unauthorized("unauthorized", "Connect with OAuth or an access key from the app.");
  const accountId = presented.startsWith(KEY_PREFIX) ? await ctx.runQuery(internal.sessions.keyHolder, { keyHash: await sha256Hex(presented) }) : null;
  if (!accountId) return unauthorized("key_unknown", "Unknown or revoked access key.");
  const headers = stripHopByHopHeaders(req.headers, MCP_EXTRA_STRIP_HEADERS);
  const ip = clientIp(req);
  if (ip) headers.set("x-forwarded-for", ip);
  const init: RequestInit = { method: req.method, headers, signal: AbortSignal.timeout(MCP_TIMEOUT_MS) };
  if (!["GET", "HEAD"].includes(req.method)) {
    const body = await readBodyCapped(req, MAX_BODY_BYTES);
    if (body === null) return cors(error(413, "too_large", "The request is too large."));
    if (body.byteLength > 0) init.body = body;
  }
  let response: Response;
  try {
    response = await engineSend(`${url.pathname}${url.search}`, init);
  } catch (e) {
    if (e instanceof Error && (e.name === "TimeoutError" || e.name === "AbortError")) {
      logWarn({}, "mcp: engine timed out");
      return cors(error(504, "vtop_timeout", "The MCP tool took too long to answer."));
    }
    logError({}, "mcp: engine unreachable", e);
    return cors(error(503, "engine_unavailable", "The server can't reach the MCP tools right now."));
  }
  const out = cors(response);
  if (out.status === 401 && !out.headers.has("www-authenticate")) {
    out.headers.set("www-authenticate", challenge());
  }
  return out;
}

for (const method of ["GET", "POST", "DELETE", "OPTIONS", "PUT", "PATCH"] as const) {
  http.route({ path: "/mcp", method, handler: route(mcp) });
  http.route({ pathPrefix: "/mcp/", method, handler: route(mcp) });
}

// ---- the engine, the verifier and the mail Worker -----------------------------------------------

/** The internal token, or the route's own. */
function internalRoute(path: string, token: () => Array<string | undefined>, handler: (ctx: ActionCtx, req: Request) => Promise<Response>) {
  post(path, async (ctx, req) => {
    for (const t of token()) if (await holds(req, t)) return handler(ctx, req);
    return notInternal();
  });
}

// The verifier's own token opens these two routes and nothing else.
const verifierTokens = () => [process.env.VERIFIER_TOKEN];

internalRoute("/internal/proof-ticket", verifierTokens, async (ctx, req) => {
  const ticket = str((await jsonBody(req))?.ticket) ?? "";
  const taken = await ctx.runMutation(internal.auth.takeTicket, { ticket });
  if (taken && "busy" in taken) return error(429, "too_many_proofs", "The server is proving many accounts right now; try again in a minute.");
  return taken ? Response.json(taken) : error(404, "challenge_invalid", "Unknown, used or expired ticket.");
});

internalRoute("/internal/proof-done", verifierTokens, async (ctx, req) => {
  const body = await jsonBody(req);
  const ticket = str(body?.ticket);
  const regno = str(body?.regno);
  const code = str(body?.code);
  if (!ticket || (!code && !regno)) return error(400, "bad_request", "Expected { ticket, regno } or { ticket, code }.");
  if (regno && !code && !isAccountId(accountId(regno))) return error(400, "bad_request", "Invalid registration number.");
  const done = await ctx.runMutation(internal.auth.proofDone, { ticket, regno, code });
  return done ? empty() : error(404, "challenge_invalid", "Unknown, used or expired ticket.");
});

/** A mail from the mail Worker (`mail/`): sealed here to each install on the address, then stored
 * and pushed; an OTP also goes to the student's server sign-ins waiting for it. */
internalRoute(MAIL_INTERNAL_PATH, () => [process.env.MAIL_TOKEN], async (ctx, req) => {
  const body = (await jsonBody(req)) as Partial<MailInternalBody> | null;
  const addressId = str(body?.addressId) ?? "";
  const receivedAt = body?.receivedAt;
  if (!body || typeof receivedAt !== "number" || !Number.isFinite(receivedAt)) return error(400, "bad_request", "Invalid JSON body.");
  const at = now();
  const sentAt = Math.max(0, Math.min(Math.floor(receivedAt / 1000), at));
  const otp = str(body.otp);
  const confirm = body.gmailConfirm as Record<string, unknown> | null | undefined;
  let payload: Record<string, unknown>;
  if (otp && isValidOtp(otp)) {
    payload = { kind: "otp", code: otp, sentAt };
  } else if (confirm && typeof confirm === "object") {
    const field = (k: string) => (typeof confirm[k] === "string" ? (confirm[k] as string) : null);
    if (field("code") === null && field("link") === null) return error(400, "bad_request", "gmailConfirm needs a code or a link.");
    payload = { kind: "gmail_confirm", code: field("code"), link: field("link"), requester: field("requester"), sentAt };
  } else {
    return error(400, "bad_request", "Expected an otp or a gmailConfirm.");
  }
  const recipients = await ctx.runQuery(internal.mail.recipients, { addressId });
  if (!recipients) return error(404, "mailbox_not_found", "No such forwarding address.");
  const json = JSON.stringify(payload);
  const plaintext = new TextEncoder().encode(json);
  const boxes = [];
  for (const { deviceId, sealKey } of recipients.members) {
    let sealed: string | null = null;
    try {
      sealed = await seal(sealKey, addressId, plaintext);
    } catch {
      logWarn({ regno: recipients.regno }, `mail-otp: skipped device ${deviceId.slice(0, 8)} with unusable seal key`);
    }
    if (sealed !== null) boxes.push({ deviceId, sealed });
  }
  const kind = payload.kind as "otp" | "gmail_confirm";
  const code = kind === "otp" ? { otp: payload.code as string } : {};
  const stored = await ctx.runMutation(internal.mail.deliver, { addressId, kind, sentAt, plaintext: kind === "gmail_confirm" ? json : "", boxes, ...code });
  if (!stored) return error(404, "mailbox_not_found", "No such forwarding address.");
  console.log(`[regno=${recipients.regno}] mail-otp: relayed a ${kind} to ${boxes.length} device(s)`);
  return Response.json({ ok: true });
});

// Help content (guides/, bundled by dev/gen-guides.ts): phones keep a copy and revalidate with the ETag.
http.route({
  pathPrefix: "/guides/",
  method: "GET",
  handler: route(async (_ctx, req) => {
    const name = decodeSegment(new URL(req.url).pathname.slice("/guides/".length));
    const file = Object.hasOwn(GUIDE_FILES, name) ? GUIDE_FILES[name] : undefined;
    if (!file) return error(404, "not_found", "No such route.");
    const headers = { "cache-control": "public, max-age=3600", etag: file.etag };
    if (req.headers.get("if-none-match") === file.etag) return new Response(null, { status: 304, headers });
    return new Response(new Uint8Array(fromBase64(file.body)!), { headers: { ...headers, "content-type": file.type } });
  }),
});

// Community project redirects with click analytics and UTM tagging:
// `GET /c/<projectId>` -> project `url`; `GET /c/<projectId>/source` -> `sourceUrl`.
const COMMUNITY_ID_RE = /^[A-Za-z0-9_-]{1,40}$/;

const communityRedirectHandler = route(async (ctx, req) => {
  const rest = new URL(req.url).pathname.slice("/c/".length);
  const parts = rest.split("/");
  if (parts.length < 1 || parts.length > 2) return error(404, "not_found", "No such route.");
  const projectId = decodeSegment(parts[0]);
  const suffix = parts[1];
  if (!COMMUNITY_ID_RE.test(projectId)) return error(404, "not_found", "No such route.");
  if (suffix !== undefined && suffix !== "source") return error(404, "not_found", "No such route.");
  const target: "main" | "source" = suffix === "source" ? "source" : "main";

  const found = await ctx.runQuery(internal.community.resolveRedirect, { projectId, target });
  if (!found) return error(404, "not_found", "No such route.");

  if (!isBotOrPrefetch(req.method, req.headers)) {
    const ipHash = (await sha256Hex(clientIp(req) ?? "unknown")).slice(0, 16);
    await ctx.runMutation(internal.community.recordClick, { projectId, target, ipHash });
  }

  return new Response(null, {
    status: 302,
    headers: {
      location: appendUtm(found.url),
      ...NO_STORE,
      "referrer-policy": "no-referrer",
    },
  });
});

http.route({ pathPrefix: "/c/", method: "GET", handler: communityRedirectHandler });

// Community project icons: named by their picture, so the answer never changes.
http.route({
  pathPrefix: "/community/icons/",
  method: "GET",
  handler: route(async (ctx, req) => {
    const name = decodeSegment(new URL(req.url).pathname.slice("/community/icons/".length));
    const found = isIconName(name) ? await ctx.runQuery(internal.community.iconBytes, { icon: name }) : null;
    if (!found) return error(404, "not_found", "No such route.");
    const headers = { "cache-control": "public, max-age=31536000, immutable", etag: `"${name}"`, "x-content-type-options": "nosniff" };
    if (etagMatches(req.headers.get("if-none-match"), headers.etag)) return new Response(null, { status: 304, headers });
    return new Response(found.bytes, { headers: { ...headers, "content-type": found.type } });
  }),
});

// Serverless Discord Interactions endpoint (Ed25519-signed by Discord).
post("/discord/interactions", handleDiscordInteraction);

// ---- Admin Dashboard Discord OAuth ----------------------------------------------------------

const ADMIN_OAUTH_TIMEOUT_MS = 8_000;

function adminOauthConfig(): { clientId: string; clientSecret: string; redirectUri: string } | null {
  const clientId = (process.env.DISCORD_APP_ID ?? "").trim();
  const clientSecret = (process.env.DISCORD_CLIENT_SECRET ?? "").trim();
  const pub = (process.env.PUBLIC_URL ?? "").trim().replace(/\/+$/, "");
  if (!clientId || !clientSecret || !pub || !adminUserId()) return null;
  return { clientId, clientSecret, redirectUri: `${pub}/admin/auth/callback` };
}

function redirectNoStore(location: string): Response {
  return new Response(null, { status: 302, headers: { location, ...NO_STORE } });
}

get("/admin/auth/login", async (ctx, req) => {
  if (await rateLimited(ctx, req, "adminAuthIp", "adminAuthGlobal")) {
    return error(429, "rate_limited", "Too many sign-in attempts. Try again later.");
  }
  const cfg = adminOauthConfig();
  if (!cfg) return error(503, "admin_not_configured", "Admin Discord OAuth is not configured on the server.");
  const requestedOrigin = new URL(req.url).searchParams.get("origin");
  const origin = pickAdminOrigin(requestedOrigin);
  if (!origin) return error(400, "bad_request", "Admin dashboard origin is not allowed.");
  const state = await signOauthState(origin, cfg.clientSecret, now());
  const params = new URLSearchParams({
    client_id: cfg.clientId,
    response_type: "code",
    scope: "identify",
    redirect_uri: cfg.redirectUri,
    state,
  });
  return redirectNoStore(`https://discord.com/oauth2/authorize?${params.toString()}`);
});

get("/admin/auth/callback", async (ctx, req) => {
  if (await rateLimited(ctx, req, "adminAuthIp", "adminAuthGlobal")) {
    return error(429, "rate_limited", "Too many sign-in attempts. Try again later.");
  }
  const cfg = adminOauthConfig();
  if (!cfg) return error(503, "admin_not_configured", "Admin Discord OAuth is not configured on the server.");
  const params = new URL(req.url).searchParams;
  const state = params.get("state") ?? "";
  const origin = await verifyOauthState(state, cfg.clientSecret, now());
  if (!origin) return error(400, "invalid_state", "Sign-in session expired or invalid. Try signing in again.");

  const oauthError = params.get("error");
  if (oauthError) return redirectNoStore(`${origin}/?auth_error=${encodeURIComponent(oauthError)}`);
  const code = params.get("code")?.trim() ?? "";
  if (!code) return redirectNoStore(`${origin}/?auth_error=missing_code`);

  const api = discordApiBase();
  let accessToken: string | null = null;
  try {
    const tokenRes = await fetch(`${api}/oauth2/token`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        client_id: cfg.clientId,
        client_secret: cfg.clientSecret,
        grant_type: "authorization_code",
        code,
        redirect_uri: cfg.redirectUri,
      }),
      signal: AbortSignal.timeout(ADMIN_OAUTH_TIMEOUT_MS),
    });
    if (!tokenRes.ok) {
      logWarn({}, `admin oauth: token exchange returned ${tokenRes.status}`);
      return redirectNoStore(`${origin}/?auth_error=token_exchange_failed`);
    }
    const tokenBody = parseObject(await tokenRes.text());
    accessToken = str(tokenBody?.access_token) ?? null;
  } catch (e) {
    logWarn({}, `admin oauth: token exchange error: ${e instanceof Error ? e.message : "unknown"}`);
    return redirectNoStore(`${origin}/?auth_error=token_exchange_failed`);
  }
  if (!accessToken) return redirectNoStore(`${origin}/?auth_error=token_exchange_failed`);

  let userId: string | null = null;
  let username = "admin";
  try {
    const meRes = await fetch(`${api}/users/@me`, {
      headers: { authorization: `Bearer ${accessToken}` },
      signal: AbortSignal.timeout(ADMIN_OAUTH_TIMEOUT_MS),
    });
    if (!meRes.ok) {
      logWarn({}, `admin oauth: /users/@me returned ${meRes.status}`);
      return redirectNoStore(`${origin}/?auth_error=profile_failed`);
    }
    const meBody = parseObject(await meRes.text());
    userId = str(meBody?.id) ?? null;
    username = str(meBody?.global_name) ?? str(meBody?.username) ?? "admin";
  } catch (e) {
    logWarn({}, `admin oauth: /users/@me error: ${e instanceof Error ? e.message : "unknown"}`);
    return redirectNoStore(`${origin}/?auth_error=profile_failed`);
  }

  const expectedAdmin = adminUserId();
  if (!expectedAdmin || !userId || userId !== expectedAdmin) {
    logWarn({}, `admin oauth: rejected non-admin Discord user ${userId ?? "unknown"}`);
    return redirectNoStore(`${origin}/?auth_error=forbidden`);
  }

  const rawCode = randomHex(32);
  await ctx.runMutation(internal.admin.issueAuthCode, {
    codeHash: await sha256Hex(rawCode),
    discordUserId: userId,
    discordUsername: username,
  });
  return redirectNoStore(`${origin}/?code=${encodeURIComponent(rawCode)}`);
});

http.route({
  path: "/admin/auth/exchange",
  method: "OPTIONS",
  handler: httpAction(async (_ctx, req) => withAdminCors(empty(), req.headers.get("origin"))),
});

http.route({
  path: "/admin/auth/exchange",
  method: "POST",
  handler: httpAction(async (ctx, req) => {
    const origin = req.headers.get("origin");
    try {
      if (await rateLimited(ctx, req, "adminAuthIp", "adminAuthGlobal")) {
        return withAdminCors(error(429, "rate_limited", "Too many requests."), origin);
      }
      const body = await jsonBody(req);
      const code = str(body?.code)?.trim() ?? "";
      if (!code || code.length > 256) {
        return withAdminCors(error(400, "bad_request", "Missing sign-in code."), origin);
      }
      const consumed = await ctx.runMutation(internal.admin.consumeAuthCode, {
        codeHash: await sha256Hex(code),
      });
      const expectedAdmin = adminUserId();
      if (!consumed || !expectedAdmin || consumed.discordUserId !== expectedAdmin) {
        return withAdminCors(error(401, "invalid_code", "Sign-in code is invalid or expired."), origin);
      }
      const signed = await signAccessJwt(
        { sub: consumed.discordUserId, kind: "admin", name: consumed.discordUsername },
        now(),
      );
      return withAdminCors(
        Response.json(
          {
            jwt: signed.jwt,
            expiresAt: signed.expiresAt,
            user: { id: consumed.discordUserId, username: consumed.discordUsername },
          },
          { headers: NO_STORE },
        ),
        origin,
      );
    } catch (e) {
      const data = errorData(e);
      if (data) return withAdminCors(Response.json(data, { status: 400 }), origin);
      logError({}, "http: POST /admin/auth/exchange threw", e);
      return withAdminCors(error(500, "internal_error", "Something went wrong on the server."), origin);
    }
  }),
});

/** Registers a built release with the Google Play watcher (`releases:register`). */
internalRoute(
  "/internal/releases/register",
  () => [process.env.RELEASE_TOKEN, process.env.INTERNAL_TOKEN],
  async (ctx, req) => {
    const body = await jsonBody(req);
    if (!body) return error(400, "bad_request", "Invalid JSON body.");
    const versionCode = typeof body.versionCode === "number" ? body.versionCode : NaN;
    const versionName = str(body.versionName) ?? "";
    const track = str(body.track);
    const summary = str(body.summary) ?? "";
    const rawSections = Array.isArray(body.sections) ? body.sections : [];
    const sections = rawSections
      .filter((s): s is Record<string, unknown> => s !== null && typeof s === "object" && !Array.isArray(s))
      .map((s) => ({
        title: str(s.title) ?? "",
        items: Array.isArray(s.items) ? s.items.filter((i): i is string => typeof i === "string") : [],
      }));
    const githubReleaseId = typeof body.githubReleaseId === "number" ? body.githubReleaseId : undefined;
    const githubReleaseUrl = str(body.githubReleaseUrl);
    if (!Number.isInteger(versionCode) || versionCode < 1 || !versionName) {
      return error(400, "bad_request", "Expected positive integer versionCode and non-empty versionName.");
    }
    const result = await ctx.runMutation(internal.releases.register, {
      versionCode,
      versionName,
      ...(track ? { track } : {}),
      summary,
      sections,
      ...(githubReleaseId !== undefined ? { githubReleaseId } : {}),
      ...(githubReleaseUrl ? { githubReleaseUrl } : {}),
    });
    return Response.json({ ok: true, ...result });
  },
);

/** Streams signed script pack archives from the private Railway Bucket with 60s CDN cache. */
http.route({
  pathPrefix: "/packs/",
  method: "GET",
  handler: route(async (_ctx, req) => {
    const match = /^\/packs\/([0-9a-f]{64})\.tar\.gz$/.exec(new URL(req.url).pathname);
    if (!match) return error(404, "not_found", "Pack archive not found.");
    const sha256 = match[1];
    const etag = `"${sha256}"`;
    const cacheHeaders = {
      "cache-control": "public, max-age=60",
      etag,
      "x-content-type-options": "nosniff",
    };
    const inm = req.headers.get("if-none-match");
    if (inm && inm.split(",").map((s) => s.trim()).includes(etag)) {
      return new Response(null, { status: 304, headers: cacheHeaders });
    }
    const signedUrl = await presignPackDownload(sha256, new Date());
    if (!signedUrl) return error(404, "not_found", "Pack storage is not configured.");
    const upstream = await fetch(signedUrl);
    if (upstream.status === 404) return error(404, "not_found", "Pack archive not found.");
    if (!upstream.ok) return error(502, "upstream_error", "Could not fetch pack archive.");
    const body = await upstream.arrayBuffer();
    return new Response(body, {
      status: 200,
      headers: { ...cacheHeaders, "content-type": "application/gzip" },
    });
  }),
});

// Return JSON `not_found` instead of Convex's default page for unknown paths.
for (const method of ["GET", "POST", "DELETE", "PUT", "PATCH"] as const) {
  http.route({ pathPrefix: "/", method, handler: route(async () => error(404, "not_found", "No such route.")) });
}

export default http;
