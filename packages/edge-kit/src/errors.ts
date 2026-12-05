// Safe, one-line error formatting and logging shared across Convex and the Workers.

import { ACCESS_KEY_PATTERN, KEY_PREFIX } from "./vtop";

const ACCESS_KEY_SCRUB = new RegExp(ACCESS_KEY_PATTERN.source.replace(/^\^|\$$/g, ""), "gi");

/** `name: message (at …; at …)` of a thrown value, short enough for one log line.
 * Omits `SyntaxError` messages (which quote unparsed payloads) and scrubs `/mcp/<key>`
 * path segments, query-param secrets, `vtm_` access keys and `Bearer` credentials so
 * access keys, tickets and tokens never leak in logs. */
export function describeError(err: unknown): string {
  if (!(err instanceof Error)) return typeof err;
  const text =
    err instanceof SyntaxError
      ? ""
      : err.message
          .replace(/\/mcp\/[^\s/?#"')]+/g, "/mcp/…")
          .replace(/([?&](?:ticket|token|code|key|secret|password|access_token|refresh_token)=)[^&#\s"'()]+/gi, "$1…")
          .replace(ACCESS_KEY_SCRUB, `${KEY_PREFIX}…`)
          .replace(/\bBearer\s+[^\s"'()]+/gi, "Bearer …")
          .replace(/\s+/g, " ")
          .slice(0, 200);
  const frames = (err.stack ?? "")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.startsWith("at "))
    .slice(0, 3);
  return `${err.name}${text ? `: ${text}` : ""}${frames.length ? ` (${frames.join("; ")})` : ""}`;
}

/** An unexpected failure, at error level, with `describeError(err)` appended when `err` is
 * provided. Never pass cookies, passwords, mail bodies, OTPs, keys or tokens in `message`. */
export function logError(message: string, err?: unknown): void {
  console.error(err === undefined ? message : `${message}: ${describeError(err)}`);
}
