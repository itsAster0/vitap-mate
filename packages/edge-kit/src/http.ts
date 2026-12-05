// Web-standard HTTP helpers shared across Convex and the Workers.

/** Extracts the token from an `Authorization: Bearer <token>` header, or `""` when absent. */
export function bearerToken(req: Request): string {
  const value = req.headers.get("authorization") ?? "";
  return value.startsWith("Bearer ") ? value.slice("Bearer ".length).trim() : "";
}

/** Reads a byte stream up to `limit` bytes, returning null if `declaredSize` or the streamed
 * bytes exceed it. */
export async function readStreamCapped(
  stream: ReadableStream<Uint8Array> | null,
  declaredSize: number | null | undefined,
  limit: number,
): Promise<ArrayBuffer | null> {
  if (declaredSize != null && Number.isFinite(declaredSize) && declaredSize > limit) {
    try {
      await stream?.cancel();
    } catch {
      // Stream may already be closed or locked; rejecting the oversized body still succeeds.
    }
    return null;
  }
  if (!stream) return new ArrayBuffer(0);
  const reader = stream.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > limit) {
        await reader.cancel();
        return null;
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  const out = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) {
    out.set(chunk, at);
    at += chunk.byteLength;
  }
  return out.buffer;
}

/** Reads `req`'s body up to `limit` bytes, returning null if `content-length` or the streamed
 * bytes exceed it. */
export function readBodyCapped(req: Request, limit: number): Promise<ArrayBuffer | null> {
  const header = req.headers.get("content-length");
  const declared = header === null ? null : Number(header);
  return readStreamCapped(req.body, declared, limit);
}

/** Hop-by-hop and reverse-proxy headers that must not be forwarded upstream. */
export const HOP_BY_HOP_AND_PROXY_HEADERS: ReadonlySet<string> = new Set([
  "host",
  "content-length",
  "connection",
  "proxy-connection",
  "keep-alive",
  "transfer-encoding",
  "upgrade",
  "te",
  "trailer",
  "x-forwarded-for",
  "x-forwarded-proto",
  "x-forwarded-host",
  "x-real-ip",
  "true-client-ip",
  "forwarded",
  "via",
  "cdn-loop",
]);

/** Copies `headers`, stripping hop-by-hop headers (including RFC 9110 §7.6.1 `Connection`-nominated
 * ones), reverse-proxy/client-IP headers, Cloudflare `cf-*` headers, and any `extraStrip` names
 * (lowercase). */
export function stripHopByHopHeaders(headers: Headers, extraStrip?: ReadonlySet<string>): Headers {
  const connectionHop = new Set(
    (headers.get("connection") ?? "")
      .split(",")
      .map((h) => h.trim().toLowerCase())
      .filter(Boolean),
  );
  const out = new Headers();
  headers.forEach((value, rawName) => {
    const name = rawName.toLowerCase();
    if (
      HOP_BY_HOP_AND_PROXY_HEADERS.has(name) ||
      connectionHop.has(name) ||
      name.startsWith("cf-") ||
      extraStrip?.has(name)
    ) {
      return;
    }
    out.append(rawName, value);
  });
  return out;
}

/** A JSON error reply in the shared `{ code, error, ...fields }` wire format. */
export function jsonError(
  status: number,
  code: string,
  message: string,
  init: { fields?: Record<string, unknown>; headers?: HeadersInit } = {},
): Response {
  return Response.json({ code, error: message, ...init.fields }, { status, headers: init.headers });
}

/** True when a path contains malformed encoding, `%2e`/`%3b`, Tomcat `;` matrix parameters,
 * or dot/slash/backslash traversal segments (including double-encoded forms). */
export function hasTraversalSegment(path: string): boolean {
  if (/%2e|%3b/i.test(path)) return true;
  for (const segment of path.split("/")) {
    let decoded: string;
    try {
      decoded = decodeURIComponent(segment);
    } catch {
      return true;
    }
    const base = decoded.split(";")[0];
    if (
      base === "." ||
      base === ".." ||
      decoded.includes(";") ||
      decoded.includes("/") ||
      decoded.includes("\\") ||
      /%2e|%2f|%5c|%3b/i.test(decoded)
    ) {
      return true;
    }
  }
  return false;
}
