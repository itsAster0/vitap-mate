import { describe, expect, it, spyOn } from "bun:test";
import {
  ACCESS_KEY_PATTERN,
  ADDRESS_PREFIX,
  GMAIL_FORWARDING_SENDER,
  HOP_BY_HOP_AND_PROXY_HEADERS,
  ID_ALPHABET,
  ID_LEN,
  KEY_PREFIX,
  MAIL_INTERNAL_PATH,
  PAIR_ALPHABET,
  PAIR_LENGTH,
  PAIR_POLL_AFTER_MS,
  PAIR_TTL_MS,
  PAIR_TTL_SECS,
  VTOP_DOMAIN,
  VTOP_ORIGIN,
  VTOP_SENDER,
  bearerToken,
  describeError,
  generatePairCode,
  hasTraversalSegment,
  isAccessKey,
  isId,
  isValidOtp,
  jsonError,
  logError,
  normalizePairCode,
  readBodyCapped,
  readStreamCapped,
  stripHopByHopHeaders,
} from "../src/index";

describe("errors", () => {
  it("formats an Error with its message and up to three stack frames", () => {
    const err = new TypeError("connection   reset\nby peer");
    err.stack = [
      "TypeError: connection reset by peer",
      "    at first (a.ts:1:1)",
      "    at second (b.ts:2:2)",
      "    at third (c.ts:3:3)",
      "    at fourth (d.ts:4:4)",
    ].join("\n");
    expect(describeError(err)).toBe(
      "TypeError: connection reset by peer (at first (a.ts:1:1); at second (b.ts:2:2); at third (c.ts:3:3))",
    );
  });

  it("scrubs /mcp/<key> path segments in error messages", () => {
    const err = new Error(
      'fetch failed for "https://vmate.aster0.dev/mcp/vtm_supersecret123?foo=1" and (/mcp/vtm_other456/tools)',
    );
    err.stack = "Error: scrubbed";
    const described = describeError(err);
    expect(described).not.toContain("vtm_supersecret123");
    expect(described).not.toContain("vtm_other456");
    expect(described).toContain('"/mcp/…?foo=1"'.replace('"/', '"https://vmate.aster0.dev/'));
    expect(described).toContain("(/mcp/…/tools)");
  });

  it("scrubs query-param secrets in error messages", () => {
    const err = new Error(
      "failed: https://vmate.aster0.dev/proof?ticket=deadbeef01&foo=1&code=abc999 and ?token=tok_secret&ACCESS_TOKEN=jwt.a.b#frag",
    );
    err.stack = "Error: scrubbed";
    const described = describeError(err);
    expect(described).not.toContain("deadbeef01");
    expect(described).not.toContain("abc999");
    expect(described).not.toContain("tok_secret");
    expect(described).not.toContain("jwt.a.b");
    expect(described).toContain("?ticket=…&foo=1&code=…");
    expect(described).toContain("?token=…&ACCESS_TOKEN=…#frag");
  });

  it("scrubs vtm_ access keys and Bearer credentials in error messages", () => {
    const key = `vtm_${"a1b2c3d4".repeat(8)}`;
    const err = new Error(`upstream rejected "${key}" with Authorization: Bearer eyJhbGci.payload.sig (bearer raw_tok)`);
    err.stack = "Error: scrubbed";
    const described = describeError(err);
    expect(described).not.toContain(key);
    expect(described).not.toContain("eyJhbGci.payload.sig");
    expect(described).not.toContain("raw_tok");
    expect(described).toContain('"vtm_…"');
    expect(described).toContain("Authorization: Bearer …");
    expect(described).toContain("(Bearer …)");
  });

  it("omits SyntaxError messages so unparsed payloads never leak", () => {
    const err = new SyntaxError("Unexpected token 'JSESSIONID=secret_cookie'");
    err.stack = "SyntaxError: ...\n    at parse (json.ts:10:5)";
    const described = describeError(err);
    expect(described).toBe("SyntaxError (at parse (json.ts:10:5))");
    expect(described).not.toContain("JSESSIONID");
    expect(described).not.toContain("secret_cookie");
  });

  it("caps long error messages at 200 characters", () => {
    const err = new Error("x".repeat(300));
    err.stack = "";
    expect(describeError(err)).toBe(`Error: ${"x".repeat(200)}`);
  });

  it("returns typeof for non-Error thrown values", () => {
    expect(describeError("secret string")).toBe("string");
    expect(describeError(42)).toBe("number");
    expect(describeError({ token: "vtm_123" })).toBe("object");
    expect(describeError(undefined)).toBe("undefined");
  });

  it("logError logs message alone or with described error", () => {
    const spy = spyOn(console, "error").mockImplementation(() => {});
    try {
      logError("worker: failed");
      logError("worker: threw", new SyntaxError("secret_payload"));
      expect(spy).toHaveBeenCalledTimes(2);
      expect(spy.mock.calls[0]?.[0]).toBe("worker: failed");
      const second = String(spy.mock.calls[1]?.[0]);
      expect(second).toContain("worker: threw: SyntaxError");
      expect(second).not.toContain("secret_payload");
    } finally {
      spy.mockRestore();
    }
  });
});

describe("http", () => {
  it("extracts bearer tokens from Authorization header", () => {
    expect(bearerToken(new Request("https://example.test", { headers: { authorization: "Bearer vtm_abc123" } }))).toBe(
      "vtm_abc123",
    );
    expect(bearerToken(new Request("https://example.test", { headers: { Authorization: "Bearer   spaced  " } }))).toBe(
      "spaced",
    );
    expect(bearerToken(new Request("https://example.test"))).toBe("");
    expect(bearerToken(new Request("https://example.test", { headers: { authorization: "Basic dXNlcjpwYXNz" } }))).toBe(
      "",
    );
    expect(bearerToken(new Request("https://example.test", { headers: { authorization: "bearer lowercase" } }))).toBe(
      "",
    );
  });

  it("reads bodies within the byte limit and rejects oversized ones", async () => {
    const empty = await readBodyCapped(new Request("https://example.test", { method: "GET" }), 16);
    expect(empty).not.toBeNull();
    expect(empty!.byteLength).toBe(0);

    const exact = await readBodyCapped(new Request("https://example.test", { method: "POST", body: "12345" }), 5);
    expect(exact).not.toBeNull();
    expect(new TextDecoder().decode(exact!)).toBe("12345");

    let headerCancelled = false;
    const headerStream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new TextEncoder().encode("tiny"));
        controller.close();
      },
      cancel() {
        headerCancelled = true;
      },
    });
    const byHeader = await readBodyCapped(
      new Request("https://example.test", {
        method: "POST",
        headers: { "content-length": "100" },
        body: headerStream,
      }),
      10,
    );
    expect(byHeader).toBeNull();
    expect(headerCancelled).toBe(true);

    let cancelled = false;
    let pulls = 0;
    const stream = new ReadableStream<Uint8Array>({
      pull(controller) {
        pulls += 1;
        controller.enqueue(new Uint8Array([1, 2, 3, 4]));
        if (pulls >= 3) controller.close();
      },
      cancel() {
        cancelled = true;
      },
    });
    const byStream = await readBodyCapped(
      new Request("https://example.test", { method: "POST", body: stream }),
      6,
    );
    expect(byStream).toBeNull();
    expect(cancelled).toBe(true);

    const multiChunk = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new TextEncoder().encode("hel"));
        controller.enqueue(new TextEncoder().encode("lo"));
        controller.close();
      },
    });
    const ok = await readBodyCapped(
      new Request("https://example.test", {
        method: "POST",
        headers: { "content-length": "not-a-number" },
        body: multiChunk,
      }),
      10,
    );
    expect(ok).not.toBeNull();
    expect(new TextDecoder().decode(ok!)).toBe("hello");
  });

  it("rejects traversal, encoded dot/slash, malformed encoding and Tomcat semicolon segments", () => {
    for (const bad of [
      "/vtop/../admin",
      "/vtop/./x",
      "/vtop/%2e%2e/admin",
      "/vtop/%2E/x",
      "/vtop/.%2e/admin",
      "/vtop/%252e%252e/admin",
      "/vtop/a%2f..%2fb",
      "/vtop/..%5cadmin",
      "/vtop/%E0%A4%A",
      "/vtop/..;/actuator",
      "/vtop/..;foo=bar/actuator",
      "/vtop/.;/x",
      "/vtop/..%3b/actuator",
      "/vtop/..%3B/actuator",
      "/vtop/..%253b/actuator",
      "/mcp/..;/foo",
    ]) {
      expect(hasTraversalSegment(bad)).toBe(true);
    }
    for (const good of ["/vtop", "/vtop/content", "/vtop/get/my%20file.pdf", "/mcp/vtm_abc123"]) {
      expect(hasTraversalSegment(good)).toBe(false);
    }
  });

  it("reads raw streams with declaredSize cap and cancels oversized streams", async () => {
    expect((await readStreamCapped(null, null, 10))?.byteLength).toBe(0);
    let cancelled = false;
    const stream = new ReadableStream<Uint8Array>({
      cancel() {
        cancelled = true;
      },
    });
    expect(await readStreamCapped(stream, 20, 10)).toBeNull();
    expect(cancelled).toBe(true);
  });

  it("strips hop-by-hop, Connection-nominated, cf-*, proxy and extra headers", () => {
    expect(HOP_BY_HOP_AND_PROXY_HEADERS.has("x-forwarded-for")).toBe(true);
    const incoming = new Headers({
      cookie: "JSESSIONID=a",
      "content-type": "application/json",
      connection: "keep-alive, x-hop-secret, X-Another-Hop",
      "x-hop-secret": "nope",
      "x-another-hop": "nope2",
      "keep-alive": "timeout=5",
      "cf-connecting-ip": "1.2.3.4",
      "x-forwarded-for": "1.2.3.4",
      "x-vtop-internal": "forged",
    });
    const out = stripHopByHopHeaders(incoming, new Set(["x-vtop-internal"]));
    expect(out.get("cookie")).toBe("JSESSIONID=a");
    expect(out.get("content-type")).toBe("application/json");
    for (const dropped of [
      "connection",
      "keep-alive",
      "x-hop-secret",
      "x-another-hop",
      "cf-connecting-ip",
      "x-forwarded-for",
      "x-vtop-internal",
    ]) {
      expect(out.get(dropped)).toBeNull();
    }
  });

  it("builds JSON error responses with optional extra fields and headers", async () => {
    const res = jsonError(413, "too_large", "Too big.", {
      fields: { status: "error" },
      headers: { "cache-control": "no-store" },
    });
    expect(res.status).toBe(413);
    expect(res.headers.get("cache-control")).toBe("no-store");
    expect(await res.json()).toEqual({ code: "too_large", error: "Too big.", status: "error" });
  });
});

describe("mailbox", () => {
  it("defines the forwarding address format, internal path and validates ids", () => {
    expect(ADDRESS_PREFIX).toBe("otp+");
    expect(MAIL_INTERNAL_PATH).toBe("/internal/mail");
    expect(ID_LEN).toBe(10);
    expect(ID_ALPHABET).toHaveLength(32);
    expect(new Set(ID_ALPHABET).size).toBe(32);
    for (const ambiguous of ["l", "o", "0", "1"]) {
      expect(ID_ALPHABET).not.toContain(ambiguous);
    }

    expect(isId("k3f9x2ab7q")).toBe(true);
    expect(isId("abcdefghij")).toBe(true);
    expect(isId("23456789zz")).toBe(true);

    expect(isId("")).toBe(false);
    expect(isId("k3f9x2ab7")).toBe(false);
    expect(isId("k3f9x2ab7qq")).toBe(false);
    expect(isId("K3f9x2ab7q")).toBe(false);
    expect(isId("k3f9x2ab7l")).toBe(false);
    expect(isId("k3f9x2ab7o")).toBe(false);
    expect(isId("k3f9x2ab70")).toBe(false);
    expect(isId("k3f9x2ab71")).toBe(false);
    expect(isId("k3f9x2ab-q")).toBe(false);
  });
});

describe("pairing", () => {
  it("defines Crockford base32 pairing constants, normalization and generation", () => {
    expect(PAIR_ALPHABET).toBe("0123456789ABCDEFGHJKMNPQRSTVWXYZ");
    expect(PAIR_ALPHABET).toHaveLength(32);
    expect(PAIR_LENGTH).toBe(10);
    expect(PAIR_TTL_SECS).toBe(300);
    expect(PAIR_TTL_MS).toBe(300_000);
    expect(PAIR_POLL_AFTER_MS).toBe(2000);

    expect(normalizePairCode("abcde-fghjk")).toBe("ABCDEFGHJK");
    expect(normalizePairCode("  o i l 0 1 - 2 3 4 5 6 ")).toBe("0110123456");
    expect(normalizePairCode("short")).toBeNull();
    expect(normalizePairCode("UUUUUUUUUU")).toBeNull();
    expect(normalizePairCode(undefined)).toBeNull();

    expect(generatePairCode((b) => b.fill(0))).toBe("0000000000");
    expect(generatePairCode((b) => b.fill(255))).toBe("ZZZZZZZZZZ");
    const fresh = generatePairCode();
    expect(fresh).toHaveLength(PAIR_LENGTH);
    expect(normalizePairCode(fresh)).toBe(fresh);
  });
});

describe("vtop", () => {
  it("exports canonical VTOP domain, origin, senders and access key format", () => {
    expect(VTOP_DOMAIN).toBe("vtop.vitap.ac.in");
    expect(VTOP_ORIGIN).toBe("https://vtop.vitap.ac.in");
    expect(VTOP_SENDER).toBe("noreply.sdc@vitap.ac.in");
    expect(GMAIL_FORWARDING_SENDER).toBe("forwarding-noreply@google.com");
    expect(KEY_PREFIX).toBe("vtm_");
    const validKey = `${KEY_PREFIX}${"ab".repeat(32)}`;
    expect(ACCESS_KEY_PATTERN.test(validKey)).toBe(true);
    expect(isAccessKey(validKey)).toBe(true);
    expect(isAccessKey(`  ${validKey}  `)).toBe(true);
    expect(isAccessKey(`${KEY_PREFIX}short`)).toBe(false);
    expect(isAccessKey(`${KEY_PREFIX}${"AB".repeat(32)}`)).toBe(false);
  });

  it("validates both legacy 6-digit and newer alphanumeric+symbol OTP codes", () => {
    expect(isValidOtp("1234")).toBe(true);
    expect(isValidOtp("401295")).toBe(true);
    expect(isValidOtp("jut94h+J*N")).toBe(true);
    expect(isValidOtp("xK$R4K33fR")).toBe(true);
    expect(isValidOtp("aB&c<9D*eF")).toBe(true);
    expect(isValidOtp("A1$b".repeat(16))).toBe(true);
    expect(isValidOtp("123")).toBe(false);
    expect(isValidOtp("x".repeat(65))).toBe(false);
    expect(isValidOtp("bad otp")).toBe(false);
    expect(isValidOtp("jut94\n+J*N")).toBe(false);
  });
});
