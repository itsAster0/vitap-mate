// VTOP through Cloudflare, for a phone that signs in and fetches itself: the
// same requests, but VTOP's uncompressed pages reach the phone compressed
// (Cloudflare compresses Worker responses for clients that accept it). The
// phone uses this origin as VTOP's, so redirects and cookies are kept on it.
// Only VTOP's own `/vtop/` paths are forwarded, to VTOP and nowhere else.

import { logError } from "@vmate/edge-kit/errors";
import { hasTraversalSegment, jsonError, readBodyCapped, stripHopByHopHeaders } from "@vmate/edge-kit/http";
import { VTOP_ORIGIN } from "@vmate/edge-kit/vtop";

export { VTOP_ORIGIN };

function notFound(): Response {
  return jsonError(404, "not_found", "Only VTOP's /vtop/ paths go through here.");
}

/** How long VTOP gets to start answering. Under the app's own 30 s limit,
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

/** Paths whose HTML must never be trimmed or 304-short-circuited (auth, session, logout, downloads). */
function isOptimizableDataPath(path: string): boolean {
  const lower = path.toLowerCase();
  if (
    lower.startsWith("/vtop/open/") ||
    lower.startsWith("/vtop/prelogin/") ||
    lower.startsWith("/vtop/login") ||
    lower.startsWith("/vtop/content") ||
    lower.startsWith("/vtop/logout") ||
    lower.includes("download")
  ) {
    return false;
  }
  return true;
}

/**
 * Strips non-semantic presentation boilerplate from VTOP HTML fragments before compression:
 * comments, `<style>` blocks, non-session `<script>` blocks, presentational attributes, and
 * redundant whitespace. Preserves every tag, text node, `class`, `id`, `name`, `value`, `type`,
 * `onclick`, `onchange`, `href`, `src` (including base64 photos), `role`, `colspan`, `rowspan`,
 * `for`, and `selected` read by `vtop-proto` parsers.
 */
export function trimVtopHtml(html: string): string {
  return html
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<style\b[^>]*>[\s\S]*?<\/style>/gi, "")
    .replace(/<script\b[^>]*>([\s\S]*?)<\/script>/gi, (match, body: string) =>
      /\b(?:csrfValue|id)\s*=/.test(body) ? match : "",
    )
    .replace(
      /\s+(?:style|width|height|align|valign|cellpadding|cellspacing|border|bgcolor|aria-[a-z-]+|data-bs-[a-z-]+)\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi,
      "",
    )
    .replace(/>\s+</g, "><")
    .replace(/[ \t\r\n]{2,}/g, " ")
    .trim();
}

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

/** A VTOP cookie as the phone should store it: without `Domain`, so it
 * belongs to the proxy's host. */
function hostOnly(cookie: string): string {
  return cookie
    .split(";")
    .filter((part) => part.split("=")[0].trim().toLowerCase() !== "domain")
    .join(";");
}

export async function proxyVtop(
  req: Request,
  fetcher: (req: Request) => Promise<Response> = (r) => fetch(r),
  timeoutMs = VTOP_TIMEOUT_MS,
): Promise<Response> {
  const url = new URL(req.url);
  if (!isVtopPath(url.pathname)) return notFound();
  if (!ALLOWED_METHODS.has(req.method)) return jsonError(405, "method_not_allowed", "Method not allowed.");
  const proxy = url.origin;

  const hasBody = req.method !== "GET" && req.method !== "HEAD";
  const body = hasBody ? await readBodyCapped(req, MAX_BODY_BYTES) : undefined;
  if (body === null) return jsonError(413, "too_large", "The request is too large.");

  const wantOptimize = req.headers.get("x-vmate-optimize") === "1" && isOptimizableDataPath(url.pathname);
  const clientIfNoneMatch = wantOptimize ? req.headers.get("if-none-match") : null;

  const headers = stripHopByHopHeaders(req.headers);
  // Strip proxy-only optimization headers so VTOP sees the exact browser request.
  headers.delete("x-vmate-optimize");
  if (wantOptimize) headers.delete("if-none-match");
  for (const name of ["origin", "referer"] as const) {
    const value = headers.get(name);
    if (value !== null) headers.set(name, reorigin(value, proxy, VTOP_ORIGIN));
  }
  // Covers VTOP's headers only; once it answers, the body streams through.
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeoutMs);
  let upstream: Response;
  try {
    upstream = await fetcher(
      new Request(`${VTOP_ORIGIN}${url.pathname}${url.search}`, {
        method: req.method,
        headers,
        body,
        redirect: "manual",
        signal: abort.signal,
      }),
    );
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
    out.set(name, name === "location" ? reorigin(value, VTOP_ORIGIN, proxy) : value);
  });
  for (const cookie of upstream.headers.getSetCookie()) out.append("set-cookie", hostOnly(cookie));

  const contentType = (upstream.headers.get("content-type") ?? "").toLowerCase();
  if (wantOptimize && upstream.status === 200 && (contentType === "" || contentType.includes("text/html"))) {
    const rawHtml = await upstream.text();
    const trimmed = trimVtopHtml(rawHtml);
    const encoded = new TextEncoder().encode(trimmed);
    const etag = await weakEtag(encoded);
    out.set("etag", etag);
    if (etagMatches(clientIfNoneMatch, etag)) {
      return new Response(null, { status: 304, headers: out });
    }
    return new Response(encoded, { status: 200, statusText: upstream.statusText, headers: out });
  }

  return new Response(upstream.body, { status: upstream.status, statusText: upstream.statusText, headers: out });
}
