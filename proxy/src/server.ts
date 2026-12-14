// Standalone Bun HTTP server for Railway deployments of vmate-proxy.
// Wraps the shared `proxyVtop` handler with `/healthz`, origin checks for
// encapsulated browser requests, bounded per-IP token-bucket rate limiting,
// and graceful SIGTERM/SIGINT shutdown.

import { jsonError } from "@vmate/edge-kit/http";

import { proxyVtop } from "./proxy";

/** Default token-bucket limits per client IP (accommodates bursts and shared hostel NATs). */
export const DEFAULT_RATE_LIMIT = {
  capacity: 120,
  refillPerSec: 10,
  staleAfterMs: 5 * 60 * 1000,
  maxEntries: 10_000,
  pruneIntervalMs: 60 * 1000,
} as const;

export interface RateLimiterOptions {
  /** Max burst tokens per IP. */
  capacity: number;
  /** Sustained tokens refilled per second. */
  refillPerSec: number;
  /** Idle duration (ms) after which a bucket is eligible for pruning. */
  staleAfterMs?: number;
  /** Hard cap on tracked IP entries so memory stays bounded under IP floods. */
  maxEntries?: number;
  /** Injectable clock (ms) for deterministic tests. */
  now?: () => number;
}

export interface RateLimitDecision {
  allowed: boolean;
  retryAfterSec: number;
}

interface Bucket {
  tokens: number;
  lastRefillMs: number;
}

/** In-memory per-IP token bucket with periodic pruning and a hard entry cap. */
export class TokenBucketLimiter {
  private readonly capacity: number;
  private readonly refillPerSec: number;
  private readonly staleAfterMs: number;
  private readonly maxEntries: number;
  private readonly now: () => number;
  private readonly buckets = new Map<string, Bucket>();

  constructor(options: RateLimiterOptions) {
    this.capacity = options.capacity;
    this.refillPerSec = options.refillPerSec;
    this.staleAfterMs = options.staleAfterMs ?? DEFAULT_RATE_LIMIT.staleAfterMs;
    this.maxEntries = options.maxEntries ?? DEFAULT_RATE_LIMIT.maxEntries;
    this.now = options.now ?? (() => Date.now());
  }

  get size(): number {
    return this.buckets.size;
  }

  take(key: string): RateLimitDecision {
    const nowMs = this.now();
    let bucket = this.buckets.get(key);
    if (bucket) {
      const elapsedSec = Math.max(0, (nowMs - bucket.lastRefillMs) / 1000);
      bucket.tokens = Math.min(this.capacity, bucket.tokens + elapsedSec * this.refillPerSec);
      bucket.lastRefillMs = nowMs;
      // Refresh Map insertion order so eviction drops the least-recently-used key.
      this.buckets.delete(key);
      this.buckets.set(key, bucket);
    } else {
      if (this.buckets.size >= this.maxEntries) {
        this.prune(nowMs);
        if (this.buckets.size >= this.maxEntries) {
          const oldest = this.buckets.keys().next().value;
          if (oldest !== undefined) this.buckets.delete(oldest);
        }
      }
      bucket = { tokens: this.capacity, lastRefillMs: nowMs };
      this.buckets.set(key, bucket);
    }

    if (bucket.tokens >= 1) {
      bucket.tokens -= 1;
      return { allowed: true, retryAfterSec: 0 };
    }
    const retryAfterSec = Math.max(1, Math.ceil((1 - bucket.tokens) / this.refillPerSec));
    return { allowed: false, retryAfterSec };
  }

  /** Drops buckets idle for at least `staleAfterMs`. Returns the number evicted. */
  prune(nowMs = this.now()): number {
    let removed = 0;
    for (const [key, bucket] of this.buckets) {
      if (nowMs - bucket.lastRefillMs >= this.staleAfterMs) {
        this.buckets.delete(key);
        removed += 1;
      }
    }
    return removed;
  }
}

/** Extracts the client IP from reverse-proxy headers (`X-Forwarded-For`, then `X-Real-IP`). */
export function clientIp(req: Request): string {
  const xff = req.headers.get("x-forwarded-for");
  if (xff) {
    const first = xff.split(",")[0]?.trim();
    if (first) return first;
  }
  const realIp = req.headers.get("x-real-ip")?.trim();
  if (realIp) return realIp;
  return "unknown";
}

/** Parses comma-separated origins from `ALLOWED_ORIGINS`, or null when unset/empty. */
export function parseAllowedOrigins(raw: string | undefined): ReadonlySet<string> | null {
  if (!raw) return null;
  const origins: string[] = [];
  for (const part of raw.split(",")) {
    const trimmed = part.trim();
    if (!trimmed) continue;
    try {
      origins.push(new URL(trimmed).origin);
    } catch {
      origins.push(trimmed);
    }
  }
  return origins.length > 0 ? new Set(origins) : null;
}

function effectiveOrigin(req: Request, url: URL): string {
  const forwardedProto = req.headers.get("x-forwarded-proto")?.split(",")[0]?.trim().toLowerCase();
  const proto =
    forwardedProto === "http" || forwardedProto === "https"
      ? forwardedProto
      : url.protocol.replace(/:$/, "");
  const forwardedHost = req.headers.get("x-forwarded-host")?.split(",")[0]?.trim();
  const host = forwardedHost || url.host;
  return `${proto}://${host}`;
}

/** Checks whether an encapsulated request's `Origin` header is allowed.
 * Non-encap requests always pass. When `allowedOrigins` is configured, a present `Origin` must be
 * in the allowlist; otherwise a present `Origin` must match the request's own effective origin. */
export function isEncapOriginAllowed(
  req: Request,
  url: URL,
  allowedOrigins: ReadonlySet<string> | null,
): boolean {
  if (req.headers.get("x-vmate-encap") !== "1") return true;
  const origin = req.headers.get("origin");
  if (origin === null) return true;
  if (allowedOrigins !== null) return allowedOrigins.has(origin);
  return origin === effectiveOrigin(req, url);
}

export interface ServerHandlerOptions {
  allowedOrigins?: ReadonlySet<string> | null;
  limiter?: TokenBucketLimiter;
  fetcher?: (req: Request) => Promise<Response>;
  timeoutMs?: number;
}

/** Creates the HTTP request handler used by `Bun.serve` (and unit tests). */
export function createHandler(options: ServerHandlerOptions = {}): (req: Request) => Promise<Response> {
  const allowedOrigins = options.allowedOrigins ?? null;
  const limiter = options.limiter;

  return async (req: Request): Promise<Response> => {
    const url = new URL(req.url);
    if (url.pathname === "/healthz" && (req.method === "GET" || req.method === "HEAD")) {
      if (req.method === "HEAD") {
        return new Response(null, { status: 200, headers: { "content-type": "application/json" } });
      }
      return Response.json({ ok: true, service: "vmate-proxy" }, { status: 200 });
    }

    if (!isEncapOriginAllowed(req, url, allowedOrigins)) {
      return jsonError(403, "origin_forbidden", "Origin is not allowed.");
    }

    if (limiter) {
      const decision = limiter.take(clientIp(req));
      if (!decision.allowed) {
        return jsonError(429, "rate_limited", "Too many requests. Please try again shortly.", {
          headers: { "retry-after": String(decision.retryAfterSec) },
        });
      }
    }

    return proxyVtop(req, options.fetcher, options.timeoutMs);
  };
}

// Minimal runtime types so `tsc -p .` (which targets @cloudflare/workers-types) checks this file
// cleanly without needing `@types/bun` in tsconfig.
interface BunServer {
  port?: number;
  stop(closeActiveConnections?: boolean): void | Promise<void>;
}

interface BunRuntime {
  serve(options: {
    port: number;
    fetch: (req: Request) => Response | Promise<Response>;
  }): BunServer;
}

interface ProcessRuntime {
  env: Record<string, string | undefined>;
  on(event: "SIGTERM" | "SIGINT", listener: () => void): void;
  exit(code?: number): void;
}

interface ServerGlobals {
  Bun?: BunRuntime;
  process?: ProcessRuntime;
}

export function startServer(): BunServer {
  const globals = globalThis as unknown as ServerGlobals;
  if (!globals.Bun || !globals.process) {
    throw new Error("vmate-proxy server requires the Bun runtime");
  }
  const env = globals.process.env;
  const parsedPort = Number(env.PORT ?? 8080);
  const port = Number.isInteger(parsedPort) && parsedPort > 0 ? parsedPort : 8080;
  const allowedOrigins = parseAllowedOrigins(env.ALLOWED_ORIGINS);

  const limiter = new TokenBucketLimiter({
    capacity: DEFAULT_RATE_LIMIT.capacity,
    refillPerSec: DEFAULT_RATE_LIMIT.refillPerSec,
    staleAfterMs: DEFAULT_RATE_LIMIT.staleAfterMs,
    maxEntries: DEFAULT_RATE_LIMIT.maxEntries,
  });

  const pruneTimer = setInterval(() => {
    limiter.prune();
  }, DEFAULT_RATE_LIMIT.pruneIntervalMs) as unknown as { unref?: () => void };
  pruneTimer.unref?.();

  const handler = createHandler({ allowedOrigins, limiter });
  const server = globals.Bun.serve({ port, fetch: handler });
  console.log(`vmate-proxy listening on :${server.port ?? port}`);

  let shuttingDown = false;
  const shutdown = () => {
    if (shuttingDown) return;
    shuttingDown = true;
    clearInterval(pruneTimer as unknown as number);
    Promise.resolve(server.stop(false)).finally(() => {
      globals.process?.exit(0);
    });
  };
  globals.process.on("SIGTERM", shutdown);
  globals.process.on("SIGINT", shutdown);

  return server;
}

if ((import.meta as { main?: boolean }).main === true) {
  startServer();
}
