// HTTP calls to the engine at `ENGINE_URL`, authenticated with `INTERNAL_TOKEN`
// and carrying trace headers so engine logs correlate with backend logs.

import { type Trace, env, requiredEnv } from "./util";

/** Default timeout for engine calls: above the engine's own 25 s page / 28 s login limits. */
export const ENGINE_CALL_TIMEOUT_MS = 32_000;

export function engineSend(path: string, init: RequestInit): Promise<Response> {
  return fetch(`${env("ENGINE_URL")}${path}`, init);
}

const W3C_TRACEPARENT = /^[0-9a-f]{2}-[0-9a-f]{32}-[0-9a-f]{16}-[0-9a-f]{2}$/;
const MAX_TRACESTATE_LEN = 512;

/** Extracts validated W3C `traceparent`/`tracestate` headers from an incoming HTTP request. */
export function w3cTrace(req: Request): Pick<Trace, "traceparent" | "tracestate"> {
  const rawParent = req.headers.get("traceparent")?.trim().toLowerCase();
  const traceparent = rawParent && W3C_TRACEPARENT.test(rawParent) ? rawParent : undefined;
  const rawState = req.headers.get("tracestate")?.trim();
  const tracestate =
    traceparent && rawState && rawState.length <= MAX_TRACESTATE_LEN && /^[\x20-\x7e]+$/.test(rawState)
      ? rawState
      : undefined;
  return { ...(traceparent ? { traceparent } : {}), ...(tracestate ? { tracestate } : {}) };
}

/** Headers that tie the engine's log lines and traces to ours: student, app flow, and W3C trace context. */
export function traceHeaders(trace: Trace): Record<string, string> {
  return {
    ...(trace.regno ? { "x-vtop-regno": trace.regno } : {}),
    ...(trace.flow ? { "x-vtop-flow": trace.flow.slice(0, 64) } : {}),
    ...(trace.traceparent ? { traceparent: trace.traceparent } : {}),
    ...(trace.tracestate ? { tracestate: trace.tracestate } : {}),
  };
}

/** Posts JSON to the engine with `INTERNAL_TOKEN`, bounded by a timeout when no signal is given. */
export function enginePost(path: string, body: unknown, trace: Trace = {}, signal?: AbortSignal): Promise<Response> {
  return engineSend(path, {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${requiredEnv("INTERNAL_TOKEN")}`, ...traceHeaders(trace) },
    body: typeof body === "string" ? body : JSON.stringify(body),
    signal: signal ?? AbortSignal.timeout(ENGINE_CALL_TIMEOUT_MS),
  });
}

/** Posts to the engine and reads a JSON answer; throws with the reason. */
export async function engineJson<T>(path: string, body: unknown, trace: Trace = {}): Promise<T> {
  const response = await enginePost(path, body, trace);
  if (response.status !== 200) throw new Error(`engine answered ${response.status}`);
  return (await response.json()) as T;
}
