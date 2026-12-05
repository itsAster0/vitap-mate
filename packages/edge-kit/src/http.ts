// Web-standard HTTP helpers shared across Convex and the Workers.

/** Extracts the token from an `Authorization: Bearer <token>` header, or `""` when absent. */
export function bearerToken(req: Request): string {
  const value = req.headers.get("authorization") ?? "";
  return value.startsWith("Bearer ") ? value.slice("Bearer ".length).trim() : "";
}

/** Reads `req`'s body up to `limit` bytes, returning null if `content-length` or the streamed
 * bytes exceed it. */
export async function readBodyCapped(req: Request, limit: number): Promise<ArrayBuffer | null> {
  const declared = Number(req.headers.get("content-length"));
  if (Number.isFinite(declared) && declared > limit) {
    await req.body?.cancel();
    return null;
  }
  if (!req.body) return new ArrayBuffer(0);
  const reader = req.body.getReader();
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
