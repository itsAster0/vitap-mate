import { describe, expect, it } from "vitest";

import otpMailVectors from "../../rust/vmate-shared/vectors/otp_mail.json";
import { GMAIL_FORWARDING_SENDER, VTOP_SENDER, firstSixDigitCode, idFromAddress, isId, parseMail } from "./parse";

/** A minute after the test mails' `Date:`. */
const NOW = 1792231260;

/** Cloudflare's results for a mail whose DKIM signature from the From domain passed. */
function dkimPass(from: string): string {
  const domain = /@([^>\s]+)/.exec(from)?.[1] ?? "";
  return `Authentication-Results: mx.cloudflare.net;\r\n dkim=pass header.d=${domain} header.s=google header.b=abc;\r\n spf=pass (mx.cloudflare.net: domain of x@gmail.com) smtp.mailfrom=x@gmail.com`;
}

function raw(
  from: string,
  subject: string,
  body: string,
  contentType: string,
  auth = dkimPass(from),
  transferEncoding = "quoted-printable",
): string {
  return [
    auth,
    `From: ${from}`,
    "To: someone@gmail.com",
    `Subject: ${subject}`,
    "Date: Fri, 17 Oct 2026 10:00:00 +0000",
    "MIME-Version: 1.0",
    `Content-Type: ${contentType}; charset=UTF-8`,
    `Content-Transfer-Encoding: ${transferEncoding}`,
    "",
    body,
  ].join("\r\n");
}

describe("parseMail", () => {
  it("reads the mailbox id from otp+<id>@ addresses", () => {
    const id = "k3f9x2ab7q";
    expect(isId(id)).toBe(true);
    expect(idFromAddress(`otp+${id}@vmate.aster0.dev`)).toBe(id);
    expect(idFromAddress(` OTP+${id.toUpperCase()}@Vmate.Aster0.dev`)).toBe(id);
    expect(idFromAddress("someone@aster0.dev")).toBeNull();
    expect(idFromAddress("otp@vmate.aster0.dev")).toBeNull();
    expect(idFromAddress("otp+short@vmate.aster0.dev")).toBeNull();
    // l, o, 0 and 1 are never in an id.
    expect(idFromAddress("otp+k3f9x2ab7l@vmate.aster0.dev")).toBeNull();
  });

  it("uses now without a usable date", async () => {
    const mail = raw("noreply.sdc@vitap.ac.in", "OTP", "112233", "text/plain").replace(
      "Date: Fri, 17 Oct 2026 10:00:00 +0000",
      "Date: someday",
    );
    expect(await parseMail(mail, 42)).toMatchObject({ sentAt: 42 });
  });

  it("never dates a mail after now", async () => {
    const mail = raw("noreply.sdc@vitap.ac.in", "OTP", "112233", "text/plain").replace(
      "Date: Fri, 17 Oct 2026 10:00:00 +0000",
      "Date: Fri, 1 Jan 2100 00:00:00 +0000",
    );
    expect(await parseMail(mail, NOW)).toMatchObject({ sentAt: NOW });
  });

  describe("authentication", () => {
    const otp = (auth: string) => raw("VTOP <noreply.sdc@vitap.ac.in>", "VTOP Login OTP", "Your OTP is 112233", "text/plain", auth);

    it("keeps mail Cloudflare authenticated by DKIM or SPF", async () => {
      expect(await parseMail(otp("Authentication-Results: mx.cloudflare.net; dkim=pass header.d=mail.vitap.ac.in"), NOW)).toMatchObject({ code: "112233" });
      expect(
        await parseMail(otp("Authentication-Results: mx.cloudflare.net; dkim=none; spf=pass smtp.mailfrom=noreply.sdc@vitap.ac.in"), NOW),
      ).toMatchObject({ code: "112233" });
    });

    it("drops forged mail", async () => {
      const forged = [
        "X-Note: no results",
        "Authentication-Results: mx.cloudflare.net; dkim=fail header.d=vitap.ac.in; spf=fail smtp.mailfrom=noreply.sdc@vitap.ac.in",
        "Authentication-Results: mx.cloudflare.net; dkim=pass header.d=evilvitap.ac.in; spf=pass smtp.mailfrom=x@vitap.ac.in.evil.example",
        "Authentication-Results: mx.cloudflare.net; dkim=pass (header.d=vitap.ac.in) header.d=evil.example",
        "Authentication-Results: mx.evil.example; dkim=pass header.d=vitap.ac.in",
        // The sender's own copy sits below Cloudflare's, which is the one read.
        "Authentication-Results: mx.cloudflare.net; dkim=none; spf=softfail smtp.mailfrom=x@evil.example\r\nAuthentication-Results: mx.cloudflare.net; dkim=pass header.d=vitap.ac.in",
      ];
      for (const auth of forged) expect(await parseMail(otp(auth), NOW)).toBeNull();
      const gmail = raw("forwarding-noreply@google.com", "Confirmation code: 123", "Confirmation code: 123", "text/plain", "X-Spam: no");
      expect(await parseMail(gmail, NOW)).toBeNull();
    });
  });

  describe("golden otp_mail.json vectors", () => {
    it("matches canonical sender constants", () => {
      expect(VTOP_SENDER).toBe(otpMailVectors.sender);
      expect(GMAIL_FORWARDING_SENDER).toBe(otpMailVectors.gmailForwardingSender);
    });

    it("matches every sixDigitCodes vector", () => {
      for (const v of otpMailVectors.sixDigitCodes) {
        expect(firstSixDigitCode(v.text), v.name).toBe(v.expected);
      }
    });

    it("matches every otp vector", async () => {
      for (const v of otpMailVectors.otp) {
        const encoding = v.quotedPrintable ? "quoted-printable" : "8bit";
        const mail = raw(v.from, v.subject, v.body, v.contentType, dkimPass(v.from), encoding);
        const parsed = await parseMail(mail, NOW);
        if (v.expected === null) {
          expect(parsed, v.name).toBeNull();
        } else {
          expect(parsed, v.name).toEqual({ kind: "otp", code: v.expected, sentAt: 1792231200 });
        }
      }
    });

    it("matches every gmailConfirm vector", async () => {
      for (const v of otpMailVectors.gmailConfirm) {
        const encoding = v.quotedPrintable ? "quoted-printable" : "8bit";
        const mail = raw(v.from, v.subject, v.body, v.contentType, dkimPass(v.from), encoding);
        const parsed = await parseMail(mail, NOW);
        if (v.expected === null) {
          expect(parsed, v.name).toBeNull();
        } else {
          expect(parsed, v.name).toEqual({ kind: "gmail_confirm", confirm: v.expected, sentAt: 1792231200 });
        }
      }
    });
  });

  describe("HTML and label edge cases", () => {
    it("skips HTML comments containing '>' and closing style/script tags with trailing space", async () => {
      const html =
        "<!-- if a > b then 111111 --><style>.x { color: #222222; }</style ><script>var x = 333333;</script ><p>Your One-Time Password</p><span>jut94h+J*N</span>";
      const mail = raw(VTOP_SENDER, "VTOP Login Verification", html, "text/html", dkimPass(VTOP_SENDER), "8bit");
      expect(await parseMail(mail, NOW)).toMatchObject({ kind: "otp", code: "jut94h+J*N" });

      const commentOnly = "<!-- a > 654321 --><p>Your OTP is 482913</p>";
      const mail2 = raw(VTOP_SENDER, "VTOP Login OTP", commentOnly, "text/html", dkimPass(VTOP_SENDER), "8bit");
      expect(await parseMail(mail2, NOW)).toMatchObject({ kind: "otp", code: "482913" });
    });

    it("decodes decimal and hex numeric HTML entities without double-decoding &amp;", async () => {
      const html = "<p>Your One-Time Password</p><span>aB&#43;c&#x2b;9D&#X2A;eF</span>";
      const mail = raw(VTOP_SENDER, "VTOP Login Verification", html, "text/html", dkimPass(VTOP_SENDER), "8bit");
      expect(await parseMail(mail, NOW)).toMatchObject({ kind: "otp", code: "aB+c+9D*eF" });

      const escaped = "<p>Your One-Time Password</p><span>a&amp;#43;b</span>";
      const mail2 = raw(VTOP_SENDER, "VTOP Login Verification", escaped, "text/html", dkimPass(VTOP_SENDER), "8bit");
      expect(await parseMail(mail2, NOW)).toMatchObject({ kind: "otp", code: "a&#43;b" });
    });

    it("extracts non-digit OTPs after widened labels while rejecting prose words", async () => {
      for (const [body, expected] of [
        ["Your OTP is xK$R4K33fR.", "xK$R4K33fR"],
        ["One Time Password: aB9#cD2!eF", "aB9#cD2!eF"],
        ["Verification Code - Z9@y8#X7$w", "Z9@y8#X7$w"],
        ["One-Time Password Request\n\nYour OTP: jut94h+J*N", "jut94h+J*N"],
      ] as const) {
        const mail = raw(VTOP_SENDER, "VTOP Login", body, "text/plain", dkimPass(VTOP_SENDER), "8bit");
        expect(await parseMail(mail, NOW), body).toMatchObject({ kind: "otp", code: expected });
      }
    });
  });
});
