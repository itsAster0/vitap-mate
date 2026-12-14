import { describe, expect, it, vi } from "vitest";

import { isVtopPath, MAX_BODY_BYTES, proxyVtop, VTOP_ORIGIN } from "./proxy";
import { clientIp, createHandler, parseAllowedOrigins, TokenBucketLimiter } from "./server";

const PROXY = "https://proxy.example";

function capture(response: Response) {
  const seen: Request[] = [];
  const fetcher = async (req: Request) => {
    seen.push(req);
    return response.clone();
  };
  return { seen, fetcher };
}

describe("proxyVtop", () => {
  it("sends the request to VTOP as the phone would, cookies and body included", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    const req = new Request(`${PROXY}/vtop/login?x=1`, {
      method: "POST",
      headers: {
        cookie: "JSESSIONID=a",
        "content-type": "application/x-www-form-urlencoded",
        origin: PROXY,
        referer: `${PROXY}/vtop/open/page`,
        "upgrade-insecure-requests": "1",
        "sec-fetch-user": "?1",
        priority: "u=0, i",
        host: PROXY.replace("https://", ""),
        "cf-connecting-ip": "1.2.3.4",
      },
      body: "a=b",
    });
    await proxyVtop(req, fetcher);
    const sent = seen[0];
    expect(sent.url).toBe(`${VTOP_ORIGIN}/vtop/login?x=1`);
    expect(sent.method).toBe("POST");
    expect(sent.headers.get("cookie")).toBe("JSESSIONID=a");
    expect(sent.headers.get("origin")).toBe(VTOP_ORIGIN);
    expect(sent.headers.get("referer")).toBe(`${VTOP_ORIGIN}/vtop/open/page`);
    // Browser headers the phone sends pass straight through (parity with
    // a direct request); hop/host/Cloudflare headers do not.
    expect(sent.headers.get("upgrade-insecure-requests")).toBe("1");
    expect(sent.headers.get("sec-fetch-user")).toBe("?1");
    expect(sent.headers.get("priority")).toBe("u=0, i");
    expect(sent.headers.get("host")).not.toBe(PROXY.replace("https://", ""));
    expect(sent.headers.get("cf-connecting-ip")).toBeNull();
    expect(sent.redirect).toBe("manual");
    expect(await sent.text()).toBe("a=b");
  });

  it("keeps redirects and cookies on the proxy, so the phone stays on it", async () => {
    const headers = new Headers({ location: `${VTOP_ORIGIN}/vtop/content` });
    headers.append("set-cookie", "JSESSIONID=n; Path=/vtop; Domain=vtop.vitap.ac.in; Secure; HttpOnly");
    headers.append("set-cookie", "SERVERID=s; Domain=.vitap.ac.in; Path=/");
    const { fetcher } = capture(new Response(null, { status: 302, headers }));
    const res = await proxyVtop(new Request(`${PROXY}/vtop/login`), fetcher);
    expect(res.status).toBe(302);
    expect(res.headers.get("location")).toBe(`${PROXY}/vtop/content`);
    expect(res.headers.getSetCookie()).toEqual([
      "JSESSIONID=n; Path=/vtop; Secure; HttpOnly",
      "SERVERID=s; Path=/",
    ]);
  });

  it("forwards only VTOP's own paths", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    const res = await proxyVtop(new Request(`${PROXY}/vtop/../v1/x`), fetcher);
    // URL parsing has already resolved `..`: not a VTOP path, not forwarded.
    expect(res.status).toBe(404);
    expect(seen).toHaveLength(0);
  });
  it("does not forward the phone's address; VTOP sees Cloudflare", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    await proxyVtop(
      new Request(`${PROXY}/vtop/login`, {
        headers: {
          "cf-connecting-ip": "49.15.2.3",
          "x-forwarded-for": "49.15.2.3",
          "x-real-ip": "49.15.2.3",
          "true-client-ip": "49.15.2.3",
        },
      }),
      fetcher,
    );
    expect(seen[0].headers.get("true-client-ip")).toBeNull();
    expect(seen[0].headers.get("x-forwarded-for")).toBeNull();
    expect(seen[0].headers.get("x-real-ip")).toBeNull();
    expect(seen[0].headers.get("cf-connecting-ip")).toBeNull();
  });

  it("answers 504 when VTOP is too slow, instead of leaving the phone waiting", async () => {
    const hang = (req: Request) =>
      new Promise<Response>((_, reject) => {
        req.signal.addEventListener("abort", () => reject(new Error("aborted")));
      });
    const res = await proxyVtop(new Request(`${PROXY}/vtop/content`), hang, 10);
    expect(res.status).toBe(504);
    expect(((await res.json()) as { code: string }).code).toBe("vtop_timeout");
  });

  it("answers 502 when VTOP can't be reached", async () => {
    const fail = async () => {
      throw new Error("connection refused");
    };
    const res = await proxyVtop(new Request(`${PROXY}/vtop/content`), fail, 1000);
    expect(res.status).toBe(502);
    expect(((await res.json()) as { code: string }).code).toBe("vtop_unreachable");
  });

  it("rejects oversized request bodies with 413 too_large", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    const byHeader = await proxyVtop(
      new Request(`${PROXY}/vtop/login`, {
        method: "POST",
        headers: { "content-length": String(MAX_BODY_BYTES + 1) },
        body: "small",
      }),
      fetcher,
    );
    expect(byHeader.status).toBe(413);
    expect(((await byHeader.json()) as { code: string }).code).toBe("too_large");

    const byBody = await proxyVtop(
      new Request(`${PROXY}/vtop/login`, {
        method: "POST",
        body: new Uint8Array(MAX_BODY_BYTES + 1),
      }),
      fetcher,
    );
    expect(byBody.status).toBe(413);
    expect(((await byBody.json()) as { code: string }).code).toBe("too_large");
    expect(seen).toHaveLength(0);
  });

  it("compares parsed URL origins when rewriting origin, referer and location", async () => {
    const spoofedLoc = `${VTOP_ORIGIN}.evil.example/vtop/content`;
    const { seen, fetcher } = capture(new Response(null, { status: 302, headers: { location: spoofedLoc } }));
    const res = await proxyVtop(
      new Request(`${PROXY}/vtop/login`, {
        headers: {
          origin: `${PROXY}.evil.example`,
          referer: `${PROXY}.evil.example/vtop/open/page`,
        },
      }),
      fetcher,
    );
    expect(seen[0].headers.get("origin")).toBe(`${PROXY}.evil.example`);
    expect(seen[0].headers.get("referer")).toBe(`${PROXY}.evil.example/vtop/open/page`);
    expect(res.headers.get("location")).toBe(spoofedLoc);
  });

  it("rejects non-VTOP HTTP methods with 405", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    const res = await proxyVtop(new Request(`${PROXY}/vtop/content`, { method: "DELETE" }), fetcher);
    expect(res.status).toBe(405);
    expect(((await res.json()) as { code: string }).code).toBe("method_not_allowed");
    expect(seen).toHaveLength(0);
  });

  it("omits SyntaxError messages from error logs", async () => {
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    try {
      await proxyVtop(new Request(`${PROXY}/vtop/content`), async () => {
        throw new SyntaxError("Unexpected token JSESSIONID=secret");
      });
      const line = String(spy.mock.calls[0]?.[0]);
      expect(line).toContain("SyntaxError");
      expect(line).not.toContain("JSESSIONID=secret");
    } finally {
      spy.mockRestore();
    }
  });

  it("rejects encoded %2e and Tomcat semicolon traversal paths in isVtopPath and proxyVtop", async () => {
    for (const bad of [
      "/vtop/%2e%2e/admin",
      "/vtop/%2E/x",
      "/vtop/.%2e/admin",
      "/vtop/%252e%252e/admin",
      "/vtop/a%2f..%2fb",
      "/vtop/..%5cadmin",
      "/vtop/%E0%A4%A",
      "/vtop/..;/actuator",
      "/vtop/..;foo=bar/actuator",
      "/vtop/..%3b/actuator",
      "/vtop/..%253b/actuator",
    ]) {
      expect(isVtopPath(bad)).toBe(false);
    }
    expect(isVtopPath("/vtop")).toBe(true);
    expect(isVtopPath("/vtop/content")).toBe(true);
    expect(isVtopPath("/vtop/get/my%20file.pdf")).toBe(true);

    const { seen, fetcher } = capture(new Response("ok"));
    for (const path of [
      "/vtop/%252e%252e/admin",
      "/vtop/a%2f..%2fb",
      "/vtop/..%5cadmin",
      "/vtop/..;/actuator",
      "/vtop/..%3b/actuator",
    ]) {
      const res = await proxyVtop(new Request(`${PROXY}${path}`), fetcher);
      expect(res.status).toBe(404);
    }
    expect(seen).toHaveLength(0);
  });

  it("strips Domain attribute in Set-Cookie even with whitespace before '='", async () => {
    const headers = new Headers();
    headers.append("set-cookie", "JSESSIONID=n; Path=/vtop; Domain =vtop.vitap.ac.in; Secure");
    headers.append("set-cookie", "SERVERID=s;   domain\t= .vitap.ac.in; Path=/");
    const { fetcher } = capture(new Response("ok", { headers }));
    const res = await proxyVtop(new Request(`${PROXY}/vtop/content`), fetcher);
    expect(res.headers.getSetCookie()).toEqual([
      "JSESSIONID=n; Path=/vtop; Secure",
      "SERVERID=s; Path=/",
    ]);
  });

  it("strips RFC 9110 Connection-nominated hop-by-hop headers", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    await proxyVtop(
      new Request(`${PROXY}/vtop/content`, {
        headers: {
          connection: "keep-alive, x-hop-secret",
          "x-hop-secret": "should-not-forward",
          "x-keep": "yes",
        },
      }),
      fetcher,
    );
    expect(seen[0].headers.get("connection")).toBeNull();
    expect(seen[0].headers.get("x-hop-secret")).toBeNull();
    expect(seen[0].headers.get("x-keep")).toBe("yes");
  });

  it("trims VTOP HTML and serves stateless 304 Not Modified when X-Vmate-Optimize is 1", async () => {
    const html = `
      <style>.big { color: red; }</style>
      <!-- comment -->
      <script>console.log("analytics bloat");</script>
      <div style="margin: 10px" width="100" data-bs-toggle="collapse" aria-expanded="false">
        <table class="table"><tr align="left"><td>CSE2001</td><td><a onclick="processViewAttendanceDetail('S','R','C1','ETH')">View</a></td></tr></table>
      </div>
    `;
    const headers = new Headers({
      "content-type": "text/html; charset=UTF-8",
      "set-cookie": "JSESSIONID=rot1; Domain=vtop.vitap.ac.in; Path=/vtop",
    });
    const { seen, fetcher } = capture(new Response(html, { status: 200, headers }));

    // 1) First optimized request returns trimmed HTML + ETag, stripping proxy-only headers upstream.
    const res1 = await proxyVtop(
      new Request(`${PROXY}/vtop/processViewStudentAttendance`, {
        method: "POST",
        headers: { "x-vmate-optimize": "1", "if-none-match": '"w/stale"' },
        body: "_csrf=a&semesterSubId=AP2026271",
      }),
      fetcher,
    );
    expect(seen[0].headers.get("x-vmate-optimize")).toBeNull();
    expect(seen[0].headers.get("if-none-match")).toBeNull();
    expect(res1.status).toBe(200);
    const etag = res1.headers.get("etag");
    expect(etag).toMatch(/^"w\/[0-9a-f]{16}"$/);
    const body1 = await res1.text();
    expect(body1).not.toContain("<style>");
    expect(body1).not.toContain("analytics bloat");
    expect(body1).not.toContain("<!-- comment -->");
    expect(body1).not.toContain("data-bs-toggle");
    expect(body1).toContain("processViewAttendanceDetail");
    expect(body1.length).toBeLessThan(html.length);

    // 2) Second request with matching If-None-Match gets 304 + zero body + Set-Cookie preserved.
    const res2 = await proxyVtop(
      new Request(`${PROXY}/vtop/processViewStudentAttendance`, {
        method: "POST",
        headers: { "x-vmate-optimize": "1", "if-none-match": etag! },
        body: "_csrf=b&semesterSubId=AP2026271",
      }),
      fetcher,
    );
    expect(res2.status).toBe(304);
    expect(await res2.text()).toBe("");
    expect(res2.headers.get("etag")).toBe(etag);
    expect(res2.headers.getSetCookie()).toEqual(["JSESSIONID=rot1; Path=/vtop"]);
  });

  it("passes every page that isn't listed through untouched, and all pages without X-Vmate-Optimize", async () => {
    // The outing pages' limits live in inline script and VTOP's message in a `style` (vtop-proto hostel.rs).
    const html = `<style>.a{}</style><span style="color: red">Not eligible</span>
      <script>$("#outDate").datepicker({ maxDate: 14 });</script>`;
    const { fetcher } = capture(new Response(html, { status: 200, headers: { "content-type": "text/html" } }));
    const send = async (path: string, headers: Record<string, string>) => {
      const res = await proxyVtop(new Request(`${PROXY}${path}`, { method: "POST", headers, body: "a=1" }), fetcher);
      expect(res.status).toBe(200);
      expect(res.headers.get("etag")).toBeNull();
      expect(await res.text()).toBe(html);
    };
    for (const path of [
      "/vtop/login",
      "/vtop/content",
      "/vtop/logout",
      "/vtop/open/page",
      "/vtop/validateSecurityOtp",
      "/vtop/resendSecurityOtp",
      "/vtop/hostel/StudentGeneralOuting",
      "/vtop/hostel/StudentVacationRequest",
      "/vtop/hostel/StudentWeekendOuting",
      "/vtop/hostel/saveOutingForm",
      "/vtop/hostel/deleteBookingInfo",
      "/vtop/getCourseForCoursePage",
      "/vtop/processViewStudentCourseDetail",
      "/vtop/somethingNew",
      "/vtop/processViewTimeTable/x",
    ]) {
      await send(path, { "x-vmate-optimize": "1" });
    }
    await send("/vtop/processViewTimeTable", {});
  });

  const timetable = () =>
    new Request(`${PROXY}/vtop/processViewTimeTable`, { method: "POST", headers: { "x-vmate-optimize": "1" }, body: "a=1" });

  it("answers 504 when a page it trims stalls, and 502 when it breaks off", async () => {
    const start = (c: ReadableStreamDefaultController) => c.enqueue(new TextEncoder().encode("<html>"));
    const headers = { "content-type": "text/html" };
    const stalled = await proxyVtop(timetable(), async () => new Response(new ReadableStream({ start }), { headers }), 20);
    expect(stalled.status).toBe(504);
    expect(((await stalled.json()) as { code: string }).code).toBe("vtop_timeout");

    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    try {
      const pull = (c: ReadableStreamDefaultController) => c.error(new Error("reset"));
      const broken = await proxyVtop(timetable(), async () => new Response(new ReadableStream({ start, pull }), { headers }));
      expect(broken.status).toBe(502);
      expect(((await broken.json()) as { code: string }).code).toBe("vtop_unreachable");
    } finally {
      spy.mockRestore();
    }
  });

  it("never rewrites bytes that aren't UTF-8 HTML", async () => {
    const bytes = new Uint8Array([0x89, 0x50, 0xff, 0xd8, 0x00]);
    for (const headers of [undefined, { "content-type": "application/pdf" }, { "content-type": "text/html" }]) {
      const res = await proxyVtop(timetable(), async () => new Response(bytes, { headers }));
      expect(res.headers.get("etag")).toBeNull();
      expect(new Uint8Array(await res.arrayBuffer())).toEqual(bytes);
    }
  });
});

describe("proxyVtop browser encapsulation mode (X-Vmate-Encap: 1)", () => {
  it("unwraps /_vtop prefix and translates X-Vmate-* headers without leaking them upstream", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    const req = new Request(`${PROXY}/_vtop/vtop/login?x=1`, {
      method: "POST",
      headers: {
        "x-vmate-encap": "1",
        "x-vmate-cookie": "JSESSIONID=encap1; SERVERID=s1",
        "x-vmate-referer": "https://app.vmate.aster0.dev/_vtop/vtop/open/page?a=1",
        "x-vmate-origin": "https://app.vmate.aster0.dev",
        "x-vmate-user-agent": "CustomVmateUA/1.0",
        // Browser-attached PWA headers must be replaced, not leaked.
        cookie: "pwa_session=should_not_leak",
        origin: "https://app.vmate.aster0.dev",
        referer: "https://app.vmate.aster0.dev/dashboard",
        "content-type": "application/x-www-form-urlencoded",
      },
      body: "username=21BCE0001",
    });
    const res = await proxyVtop(req, fetcher);
    expect(res.status).toBe(200);
    expect(res.headers.get("x-vmate-status")).toBe("200");
    expect(res.headers.get("cache-control")).toBe("no-store");

    const sent = seen[0];
    expect(sent.url).toBe(`${VTOP_ORIGIN}/vtop/login?x=1`);
    expect(sent.headers.get("cookie")).toBe("JSESSIONID=encap1; SERVERID=s1");
    expect(sent.headers.get("referer")).toBe(`${VTOP_ORIGIN}/vtop/open/page?a=1`);
    expect(sent.headers.get("origin")).toBe(VTOP_ORIGIN);
    expect(sent.headers.get("user-agent")).toBe("CustomVmateUA/1.0");
    expect(sent.headers.get("x-vmate-encap")).toBeNull();
    expect(sent.headers.get("x-vmate-cookie")).toBeNull();
    expect(sent.headers.get("x-vmate-referer")).toBeNull();
    expect(sent.headers.get("x-vmate-origin")).toBeNull();
    expect(sent.headers.get("x-vmate-user-agent")).toBeNull();
    expect(await sent.text()).toBe("username=21BCE0001");
  });

  it("supports direct /vtop/... paths in encap mode and strips browser cookie/origin/referer when X-Vmate-* absent", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    const res = await proxyVtop(
      new Request(`${PROXY}/vtop/open/page`, {
        headers: {
          "x-vmate-encap": "1",
          cookie: "pwa_only=1",
          origin: "https://app.vmate.aster0.dev",
          referer: "https://app.vmate.aster0.dev/",
          "user-agent": "Mozilla/5.0",
        },
      }),
      fetcher,
    );
    expect(res.status).toBe(200);
    expect(res.headers.get("x-vmate-status")).toBe("200");
    const sent = seen[0];
    expect(sent.url).toBe(`${VTOP_ORIGIN}/vtop/open/page`);
    expect(sent.headers.get("cookie")).toBeNull();
    expect(sent.headers.get("origin")).toBeNull();
    expect(sent.headers.get("referer")).toBeNull();
    expect(sent.headers.get("user-agent")).toBe("Mozilla/5.0");
  });

  it("honors X-Forwarded-Proto: https behind TLS-terminating proxies when rewriting X-Vmate-Location and strips forwarding headers", async () => {
    const { seen, fetcher } = capture(
      new Response(null, {
        status: 302,
        headers: { location: `${VTOP_ORIGIN}/vtop/login` },
      }),
    );
    const res = await proxyVtop(
      new Request("http://app.vmate.aster0.dev/_vtop/vtop/init/page", {
        headers: {
          "x-vmate-encap": "1",
          "x-forwarded-proto": "https",
          "x-forwarded-for": "1.2.3.4",
          via: "1.1 Caddy",
        },
      }),
      fetcher,
    );
    expect(res.status).toBe(200);
    expect(res.headers.get("x-vmate-status")).toBe("302");
    expect(res.headers.get("x-vmate-location")).toBe("https://app.vmate.aster0.dev/vtop/login");
    expect(seen[0].headers.get("x-forwarded-proto")).toBeNull();
    expect(seen[0].headers.get("x-forwarded-for")).toBeNull();
    expect(seen[0].headers.get("via")).toBeNull();
  });

  it("rejects /_vtop paths without X-Vmate-Encap and rejects traversal under /_vtop in encap mode", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    const nonEncap = await proxyVtop(new Request(`${PROXY}/_vtop/vtop/login`), fetcher);
    expect(nonEncap.status).toBe(404);

    for (const bad of ["/_vtop/admin", "/_vtop/vtop/%2e%2e/admin", "/_vtop/vtop/..;/actuator"]) {
      const res = await proxyVtop(
        new Request(`${PROXY}${bad}`, { headers: { "x-vmate-encap": "1" } }),
        fetcher,
      );
      expect(res.status).toBe(404);
      expect(((await res.json()) as { code: string }).code).toBe("not_found");
    }
    expect(seen).toHaveLength(0);
  });

  it("wraps 302 redirects as HTTP 200 with X-Vmate-Status, X-Vmate-Location, and X-Vmate-Set-Cookie", async () => {
    const headers = new Headers({
      location: `${VTOP_ORIGIN}/vtop/content`,
      "cache-control": "public, max-age=3600",
    });
    headers.append("set-cookie", "JSESSIONID=n; Path=/vtop; Domain=vtop.vitap.ac.in; Secure; HttpOnly");
    headers.append("set-cookie", "SERVERID=s; Domain=.vitap.ac.in; Path=/");
    const { fetcher } = capture(new Response(null, { status: 302, headers }));

    const res = await proxyVtop(
      new Request(`${PROXY}/_vtop/vtop/login`, { headers: { "x-vmate-encap": "1" } }),
      fetcher,
    );
    expect(res.status).toBe(200);
    expect(res.headers.get("x-vmate-status")).toBe("302");
    expect(res.headers.get("location")).toBeNull();
    expect(res.headers.get("x-vmate-location")).toBe(`${PROXY}/vtop/content`);
    expect(res.headers.getSetCookie()).toEqual([]);
    expect(JSON.parse(res.headers.get("x-vmate-set-cookie") ?? "null")).toEqual([
      "JSESSIONID=n; Path=/vtop; Secure; HttpOnly",
      "SERVERID=s; Path=/",
    ]);
    expect(res.headers.get("cache-control")).toBe("no-store");
  });

  it("preserves Content-Type, Content-Disposition, ETag and wraps upstream 304/403/500 as HTTP 200", async () => {
    const pdfBytes = new Uint8Array([0x25, 0x50, 0x44, 0x46]);
    const pdfRes = await proxyVtop(
      new Request(`${PROXY}/vtop/download/syllabus`, { headers: { "x-vmate-encap": "1" } }),
      async () =>
        new Response(pdfBytes, {
          status: 200,
          headers: {
            "content-type": "application/pdf",
            "content-disposition": 'attachment; filename="syllabus.pdf"',
            etag: '"abc"',
            "x-vmate-status": "999",
          },
        }),
    );
    expect(pdfRes.status).toBe(200);
    expect(pdfRes.headers.get("x-vmate-status")).toBe("200");
    expect(pdfRes.headers.get("content-type")).toBe("application/pdf");
    expect(pdfRes.headers.get("content-disposition")).toBe('attachment; filename="syllabus.pdf"');
    expect(pdfRes.headers.get("etag")).toBe('"abc"');
    expect(pdfRes.headers.get("cache-control")).toBe("no-store");
    expect(new Uint8Array(await pdfRes.arrayBuffer())).toEqual(pdfBytes);

    const notMod = await proxyVtop(
      new Request(`${PROXY}/vtop/content`, { headers: { "x-vmate-encap": "1" } }),
      async () => new Response(null, { status: 304, headers: { etag: '"v1"' } }),
    );
    expect(notMod.status).toBe(200);
    expect(notMod.headers.get("x-vmate-status")).toBe("304");
    expect(notMod.headers.get("etag")).toBe('"v1"');
    expect(await notMod.text()).toBe("");

    const forbidden = await proxyVtop(
      new Request(`${PROXY}/vtop/content`, { headers: { "x-vmate-encap": "1" } }),
      async () => new Response("denied", { status: 403 }),
    );
    expect(forbidden.status).toBe(200);
    expect(forbidden.headers.get("x-vmate-status")).toBe("403");
    expect(await forbidden.text()).toBe("denied");
  });

  it("keeps proxy's own 405, 413, 502, and 504 errors as normal JSON status codes in encap mode", async () => {
    const { fetcher } = capture(new Response("ok"));
    const methodNotAllowed = await proxyVtop(
      new Request(`${PROXY}/_vtop/vtop/content`, {
        method: "DELETE",
        headers: { "x-vmate-encap": "1" },
      }),
      fetcher,
    );
    expect(methodNotAllowed.status).toBe(405);
    expect(methodNotAllowed.headers.get("x-vmate-status")).toBeNull();

    const tooLarge = await proxyVtop(
      new Request(`${PROXY}/_vtop/vtop/login`, {
        method: "POST",
        headers: { "x-vmate-encap": "1", "content-length": String(MAX_BODY_BYTES + 1) },
        body: "x",
      }),
      fetcher,
    );
    expect(tooLarge.status).toBe(413);

    const unreachable = await proxyVtop(
      new Request(`${PROXY}/_vtop/vtop/content`, { headers: { "x-vmate-encap": "1" } }),
      async () => {
        throw new Error("ECONNREFUSED");
      },
    );
    expect(unreachable.status).toBe(502);
    expect(((await unreachable.json()) as { code: string }).code).toBe("vtop_unreachable");

    const timeout = await proxyVtop(
      new Request(`${PROXY}/_vtop/vtop/content`, { headers: { "x-vmate-encap": "1" } }),
      (req) =>
        new Promise<Response>((_, reject) => {
          req.signal.addEventListener("abort", () => reject(new Error("aborted")));
        }),
      10,
    );
    expect(timeout.status).toBe(504);
    expect(((await timeout.json()) as { code: string }).code).toBe("vtop_timeout");
  });

  it("trims HTML and returns HTTP 200 with X-Vmate-Status: 304 and empty body on matching ETag in encap mode", async () => {
    const html = `<style>.x{}</style><!-- note --><div style="margin:0"><table><tr><td>CSE2001</td></tr></table></div>`;
    const headers = new Headers({
      "content-type": "text/html; charset=UTF-8",
      "set-cookie": "JSESSIONID=encap-rot; Domain=vtop.vitap.ac.in; Path=/vtop",
    });
    const { seen, fetcher } = capture(new Response(html, { status: 200, headers }));

    const res1 = await proxyVtop(
      new Request(`${PROXY}/_vtop/vtop/processViewStudentAttendance`, {
        method: "POST",
        headers: {
          "x-vmate-encap": "1",
          "x-vmate-optimize": "1",
          "if-none-match": '"w/stale"',
        },
        body: "_csrf=a",
      }),
      fetcher,
    );
    expect(seen[0].url).toBe(`${VTOP_ORIGIN}/vtop/processViewStudentAttendance`);
    expect(seen[0].headers.get("x-vmate-encap")).toBeNull();
    expect(seen[0].headers.get("x-vmate-optimize")).toBeNull();
    expect(seen[0].headers.get("if-none-match")).toBeNull();
    expect(res1.status).toBe(200);
    expect(res1.headers.get("x-vmate-status")).toBe("200");
    expect(res1.headers.get("cache-control")).toBe("no-store");
    expect(res1.headers.getSetCookie()).toEqual([]);
    expect(JSON.parse(res1.headers.get("x-vmate-set-cookie") ?? "null")).toEqual([
      "JSESSIONID=encap-rot; Path=/vtop",
    ]);
    const etag = res1.headers.get("etag");
    expect(etag).toMatch(/^"w\/[0-9a-f]{16}"$/);
    const body1 = await res1.text();
    expect(body1).not.toContain("<style>");
    expect(body1).not.toContain("<!-- note -->");
    expect(body1).toContain("CSE2001");

    const res2 = await proxyVtop(
      new Request(`${PROXY}/_vtop/vtop/processViewStudentAttendance`, {
        method: "POST",
        headers: {
          "x-vmate-encap": "1",
          "x-vmate-optimize": "1",
          "if-none-match": etag!,
        },
        body: "_csrf=b",
      }),
      fetcher,
    );
    expect(res2.status).toBe(200);
    expect(res2.headers.get("x-vmate-status")).toBe("304");
    expect(await res2.text()).toBe("");
    expect(res2.headers.get("etag")).toBe(etag);
    expect(res2.headers.get("cache-control")).toBe("no-store");
    expect(JSON.parse(res2.headers.get("x-vmate-set-cookie") ?? "null")).toEqual([
      "JSESSIONID=encap-rot; Path=/vtop",
    ]);
  });
});

describe("Railway Bun server handler (server.ts)", () => {
  it("answers GET and HEAD /healthz with 200 JSON and bypasses rate limiting", async () => {
    const limiter = new TokenBucketLimiter({ capacity: 1, refillPerSec: 1, now: () => 0 });
    limiter.take("1.2.3.4"); // exhaust bucket
    const handler = createHandler({ limiter });

    const res = await handler(
      new Request(`${PROXY}/healthz`, { headers: { "x-forwarded-for": "1.2.3.4" } }),
    );
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ ok: true, service: "vmate-proxy" });

    const headRes = await handler(new Request(`${PROXY}/healthz`, { method: "HEAD" }));
    expect(headRes.status).toBe(200);
    expect(await headRes.text()).toBe("");
  });

  it("enforces ALLOWED_ORIGINS or same-origin when X-Vmate-Encap: 1 is set", async () => {
    const { seen, fetcher } = capture(new Response("ok"));
    const allowedOrigins = parseAllowedOrigins("https://app.vmate.aster0.dev, http://localhost:5173/");
    const handler = createHandler({ allowedOrigins, fetcher });

    // Allowed origin passes
    const okRes = await handler(
      new Request(`${PROXY}/_vtop/vtop/content`, {
        headers: { "x-vmate-encap": "1", origin: "http://localhost:5173" },
      }),
    );
    expect(okRes.status).toBe(200);
    expect(seen).toHaveLength(1);

    // Disallowed origin returns 403 JSON without hitting VTOP
    const badRes = await handler(
      new Request(`${PROXY}/_vtop/vtop/content`, {
        headers: { "x-vmate-encap": "1", origin: "https://evil.example" },
      }),
    );
    expect(badRes.status).toBe(403);
    expect(((await badRes.json()) as { code: string }).code).toBe("origin_forbidden");
    expect(seen).toHaveLength(1);

    // Without ALLOWED_ORIGINS, falls back to same-origin (respecting X-Forwarded-Proto)
    const sameOriginHandler = createHandler({ fetcher });
    const sameOriginRes = await sameOriginHandler(
      new Request("http://app.vmate.aster0.dev/_vtop/vtop/content", {
        headers: {
          "x-forwarded-proto": "https",
          "x-vmate-encap": "1",
          origin: "https://app.vmate.aster0.dev",
        },
      }),
    );
    expect(sameOriginRes.status).toBe(200);

    const crossOriginRes = await sameOriginHandler(
      new Request("http://app.vmate.aster0.dev/_vtop/vtop/content", {
        headers: {
          "x-forwarded-proto": "https",
          "x-vmate-encap": "1",
          origin: "https://evil.example",
        },
      }),
    );
    expect(crossOriginRes.status).toBe(403);

    // Non-encap requests bypass encap origin enforcement
    const mobileRes = await handler(
      new Request(`${PROXY}/vtop/content`, { headers: { origin: "https://evil.example" } }),
    );
    expect(mobileRes.status).toBe(200);
  });

  it("rate-limits per client IP using X-Forwarded-For / X-Real-IP, refills over time, and prunes stale entries", async () => {
    expect(clientIp(new Request(PROXY, { headers: { "x-forwarded-for": "10.0.0.1, 10.0.0.2" } }))).toBe(
      "10.0.0.1",
    );
    expect(clientIp(new Request(PROXY, { headers: { "x-real-ip": "10.0.0.9" } }))).toBe("10.0.0.9");
    expect(clientIp(new Request(PROXY))).toBe("unknown");

    let nowMs = 1_000;
    const limiter = new TokenBucketLimiter({
      capacity: 2,
      refillPerSec: 1,
      staleAfterMs: 10_000,
      maxEntries: 3,
      now: () => nowMs,
    });
    const { fetcher } = capture(new Response("ok"));
    const handler = createHandler({ limiter, fetcher });

    const reqFrom = (ip: string) =>
      new Request(`${PROXY}/vtop/content`, { headers: { "x-forwarded-for": `${ip}, 100.64.0.1` } });

    expect((await handler(reqFrom("1.1.1.1"))).status).toBe(200);
    expect((await handler(reqFrom("1.1.1.1"))).status).toBe(200);
    const limited = await handler(reqFrom("1.1.1.1"));
    expect(limited.status).toBe(429);
    expect(((await limited.json()) as { code: string }).code).toBe("rate_limited");
    expect(limited.headers.get("retry-after")).toBe("1");

    // Different IP is unaffected
    expect((await handler(reqFrom("2.2.2.2"))).status).toBe(200);

    // Advance 1s -> 1 token refilled for 1.1.1.1
    nowMs += 1_000;
    expect((await handler(reqFrom("1.1.1.1"))).status).toBe(200);

    // Hard cap keeps map bounded under unique IPs
    expect((await handler(reqFrom("3.3.3.3"))).status).toBe(200);
    expect((await handler(reqFrom("4.4.4.4"))).status).toBe(200);
    expect(limiter.size).toBeLessThanOrEqual(3);

    // Pruning drops idle buckets
    nowMs += 15_000;
    expect(limiter.prune()).toBe(3);
    expect(limiter.size).toBe(0);
  });
});
