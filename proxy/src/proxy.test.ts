import { describe, expect, it, vi } from "vitest";

import { isVtopPath, MAX_BODY_BYTES, proxyVtop, VTOP_ORIGIN } from "./proxy";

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
