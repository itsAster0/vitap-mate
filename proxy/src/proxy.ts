// VTOP through Cloudflare, for a phone that signs in and fetches itself: the
// same requests, but VTOP's uncompressed pages reach the phone compressed
// (Cloudflare compresses Worker responses for clients that accept it). The
// phone uses this origin as VTOP's, so redirects and cookies are kept on it.
// Only VTOP's own `/vtop/` paths are forwarded, to VTOP and nowhere else.

import { logError } from "@vmate/edge-kit/errors";
import { hasTraversalSegment, jsonError, readBodyCapped, stripHopByHopHeaders } from "@vmate/edge-kit/http";
import { VTOP_ORIGIN } from "@vmate/edge-kit/vtop";

import { isTrimmedPath, trimVtopHtml } from "./trim";

export { VTOP_ORIGIN };

function notFound(): Response {
  return jsonError(404, "not_found", "Only VTOP's /vtop/ paths go through here.");
}

/** How long VTOP gets to start answering, and to finish a page that is trimmed. Under the app's own 30 s limit,
 * so the phone hears "VTOP is slow" from here instead of giving up and
 * hanging up. */
export const VTOP_TIMEOUT_MS = 25_000;

/** Cap proxied request bodies so `/vtop/*` cannot relay giant payloads. */
export const MAX_BODY_BYTES = 1 << 20;

export function isVtopPath(path: string): boolean {
  if (path !== "/vtop" && !path.startsWith("/vtop/")) return false;
  return !hasTraversalSegment(path);
}

const ALLOWED_METHODS = new Set(["GET", "POST", "HEAD"]);

const ENCAP_PREFIX = "/_vtop";

const ENCAP_REQUEST_HEADERS = [
  "x-vmate-encap",
  "x-vmate-cookie",
  "x-vmate-referer",
  "x-vmate-origin",
  "x-vmate-user-agent",
] as const;

const ENCAP_RESERVED_RESPONSE_HEADERS = new Set([
  "x-vmate-status",
  "x-vmate-location",
  "x-vmate-set-cookie",
]);

async function weakEtag(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  const view = new Uint8Array(digest);
  let hex = "";
  for (let i = 0; i < 8; i++) {
    hex += view[i].toString(16).padStart(2, "0");
  }
  return `"w/${hex}"`;
}

function etagMatches(header: string | null, etag: string): boolean {
  if (!header) return false;
  return header.split(",").some((part) => {
    const t = part.trim();
    return t === "*" || t === etag || t.replace(/^W\//, "") === etag;
  });
}

/** `value` with origin `from` swapped for `to`, matching the parsed URL origin so prefix-similar
 * hosts (e.g. `https://proxy.example.evil.com`) are never rewritten. */
function reorigin(value: string, from: string, to: string): string {
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    return value;
  }
  if (parsed.origin !== from) return value;
  const rest = `${parsed.pathname}${parsed.search}${parsed.hash}`;
  // Bare `Origin` headers carry no trailing slash.
  if (rest === "/" && !value.endsWith("/")) return to;
  return `${to}${rest}`;
}

/** Rewrites any http(s) URL from a browser encapsulation header to `VTOP_ORIGIN`, stripping
 * `/_vtop` when present so VTOP sees its own origin and path. */
function reoriginToVtop(value: string): string {
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    return value;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return value;
  const pathname = parsed.pathname.startsWith(`${ENCAP_PREFIX}/`)
    ? parsed.pathname.slice(ENCAP_PREFIX.length)
    : parsed.pathname;
  const rest = `${pathname}${parsed.search}${parsed.hash}`;
  // Bare `Origin` headers carry no trailing slash.
  if (rest === "/" && !value.endsWith("/")) return VTOP_ORIGIN;
  return `${VTOP_ORIGIN}${rest}`;
}

/** A VTOP cookie as the phone should store it: without `Domain`, so it
 * belongs to the proxy's host. */
function hostOnly(cookie: string): string {
  return cookie
    .split(";")
    .filter((part) => part.split("=")[0].trim().toLowerCase() !== "domain")
    .join(";");
}

/** `work`, or a rejection once `signal` aborts (a stalled body needn't notice the abort itself). */
function untilAborted<T>(work: Promise<T>, signal: AbortSignal): Promise<T> {
  return new Promise((resolve, reject) => {
    const stop = () => reject(new Error("aborted"));
    if (signal.aborted) stop();
    else signal.addEventListener("abort", stop, { once: true });
    work.then(resolve, reject);
  });
}

/** `bytes` as text, or null when they aren't UTF-8 and so must not be rewritten. */
function utf8(bytes: ArrayBuffer): string | null {
  try {
    return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    return null;
  }
}

export async function proxyVtop(
  req: Request,
  fetcher: (req: Request) => Promise<Response> = (r) => fetch(r),
  timeoutMs = VTOP_TIMEOUT_MS,
): Promise<Response> {
  const url = new URL(req.url);
  const encap = req.headers.get("x-vmate-encap") === "1";
  const vtopPath =
    encap && url.pathname.startsWith(`${ENCAP_PREFIX}/`)
      ? url.pathname.slice(ENCAP_PREFIX.length)
      : url.pathname;
  if (!isVtopPath(vtopPath)) return notFound();
  if (!ALLOWED_METHODS.has(req.method)) return jsonError(405, "method_not_allowed", "Method not allowed.");
  // Behind Caddy/Railway TLS termination, req.url uses http:// while the browser uses https://;
  // honor X-Forwarded-Proto or the browser's same-host Origin so rewritten Location headers never
  // downgrade to http:// (mixed content).
  const forwardedProto = req.headers.get("x-forwarded-proto")?.split(",")[0]?.trim().toLowerCase();
  let browserProto: string | null = null;
  if (encap) {
    const rawOrigin = req.headers.get("origin");
    if (rawOrigin) {
      try {
        const parsedOrigin = new URL(rawOrigin);
        if (parsedOrigin.host === url.host && (parsedOrigin.protocol === "https:" || parsedOrigin.protocol === "http:")) {
          browserProto = parsedOrigin.protocol.slice(0, -1);
        }
      } catch {
        // ignore malformed Origin
      }
    }
  }
  const effectiveProto =
    browserProto === "https" || forwardedProto === "https"
      ? "https"
      : browserProto ?? (forwardedProto === "http" ? "http" : null);
  const proxy = effectiveProto ? `${effectiveProto}://${url.host}` : url.origin;

  const hasBody = req.method !== "GET" && req.method !== "HEAD";
  const body = hasBody ? await readBodyCapped(req, MAX_BODY_BYTES) : undefined;
  if (body === null) return jsonError(413, "too_large", "The request is too large.");

  const wantOptimize = req.headers.get("x-vmate-optimize") === "1" && isTrimmedPath(vtopPath);
  const clientIfNoneMatch = wantOptimize ? req.headers.get("if-none-match") : null;

  const headers = stripHopByHopHeaders(req.headers);
  // Strip proxy-only optimization and reverse-proxy forwarding headers so VTOP sees a clean browser request.
  headers.delete("x-vmate-optimize");
  for (const name of ["x-forwarded-for", "x-forwarded-host", "x-forwarded-proto", "forwarded", "via"]) {
    headers.delete(name);
  }
  if (wantOptimize) headers.delete("if-none-match");

  if (encap) {
    // Unwrap browser-forbidden headers carried in X-Vmate-* and drop browser-attached
    // PWA origin/referer/cookie so VTOP only sees the session the client manages.
    const vmateCookie = req.headers.get("x-vmate-cookie");
    const vmateReferer = req.headers.get("x-vmate-referer");
    const vmateOrigin = req.headers.get("x-vmate-origin");
    const vmateUserAgent = req.headers.get("x-vmate-user-agent");
    for (const name of ENCAP_REQUEST_HEADERS) headers.delete(name);
    if (vmateCookie) headers.set("cookie", vmateCookie);
    else headers.delete("cookie");
    if (vmateReferer) headers.set("referer", reoriginToVtop(vmateReferer));
    else headers.delete("referer");
    if (vmateOrigin) headers.set("origin", reoriginToVtop(vmateOrigin));
    else headers.delete("origin");
    if (vmateUserAgent) headers.set("user-agent", vmateUserAgent);
  } else {
    for (const name of ["origin", "referer"] as const) {
      const value = headers.get(name);
      if (value !== null) headers.set(name, reorigin(value, proxy, VTOP_ORIGIN));
    }
  }
  // Covers VTOP's headers, and the body of a page that is trimmed; any other body streams through.
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeoutMs);
  let upstream: Response;
  /** The whole body of a page to trim; null when the body streams through. */
  let page: ArrayBuffer | null = null;
  try {
    upstream = await fetcher(
      new Request(`${VTOP_ORIGIN}${vtopPath}${url.search}`, {
        method: req.method,
        headers,
        body,
        redirect: "manual",
        signal: abort.signal,
      }),
    );
    const isHtml = (upstream.headers.get("content-type") ?? "").toLowerCase().includes("text/html");
    if (wantOptimize && isHtml && upstream.status === 200) {
      page = await untilAborted(upstream.arrayBuffer(), abort.signal);
    }
  } catch (e) {
    if (abort.signal.aborted) {
      console.warn("proxy: VTOP timed out");
      return jsonError(504, "vtop_timeout", "VTOP took too long to answer.");
    }
    // The phone reached us, so this is VTOP being down, not the phone.
    logError("proxy: VTOP unreachable", e);
    // Legacy: 502 here, 503 for the same code elsewhere. The app's proxy route
    // tries Direct in case only the proxy is blocked, and preserves this 502/504
    // outage status if Direct fails to connect too (vmate-core route.rs).
    return jsonError(502, "vtop_unreachable", "VTOP can't be reached right now.");
  } finally {
    clearTimeout(timer);
  }

  const out = new Headers();
  upstream.headers.forEach((value, name) => {
    if (name === "set-cookie" || name === "content-length" || name === "content-encoding") return;
    if (encap) {
      if (ENCAP_RESERVED_RESPONSE_HEADERS.has(name)) return;
      if (name === "location") {
        out.set("x-vmate-location", reorigin(value, VTOP_ORIGIN, proxy));
        return;
      }
      out.set(name, value);
    } else {
      out.set(name, name === "location" ? reorigin(value, VTOP_ORIGIN, proxy) : value);
    }
  });
  const cookies = upstream.headers.getSetCookie().map(hostOnly);
  if (encap) {
    if (cookies.length > 0) out.set("x-vmate-set-cookie", JSON.stringify(cookies));
    out.set("cache-control", "no-store");
  } else {
    for (const cookie of cookies) out.append("set-cookie", cookie);
  }

  const respond = (bodyOut: BodyInit | null, status: number, statusText?: string): Response => {
    if (encap) {
      out.set("x-vmate-status", String(status));
      const safeBody = status === 304 || status === 204 ? null : bodyOut;
      return new Response(safeBody, { status: 200, headers: out });
    }
    return new Response(
      bodyOut,
      statusText === undefined ? { status, headers: out } : { status, statusText, headers: out },
    );
  };

  if (page !== null) {
    const html = utf8(page);
    if (html === null) return respond(page, 200, upstream.statusText);
    const encoded = new TextEncoder().encode(trimVtopHtml(html));
    const etag = await weakEtag(encoded);
    out.set("etag", etag);
    if (etagMatches(clientIfNoneMatch, etag)) return respond(null, 304);
    return respond(encoded, 200, upstream.statusText);
  }

  return respond(upstream.body, upstream.status, upstream.statusText);
}
