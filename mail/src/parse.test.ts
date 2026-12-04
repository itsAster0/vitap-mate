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

  it("reads six-digit codes as vtop-client does", () => {
    expect(firstSixDigitCode("Your OTP is 401295. Valid 5 min")).toBe("401295");
    expect(firstSixDigitCode("ref 12345678 then 654321")).toBe("654321");
    expect(firstSixDigitCode("no code 12345")).toBeNull();
  });

  it("finds a VTOP OTP in quoted-printable HTML", async () => {
    const mail = raw(
      "VTOP <noreply.sdc@vitap.ac.in>",
      "VTOP Login OTP",
      '<p style=3D"x">Ref 2026 Your OTP is <b>112233</b></p>',
      "text/html",
    );
    expect(await parseMail(mail, NOW)).toEqual({
      kind: "otp",
      code: "112233",
      sentAt: 1792231200,
    });
  });

  it("does not read styles and scripts", async () => {
    const mail = raw(
      "noreply.sdc@vitap.ac.in",
      "VTOP Login OTP",
      "<style>.a{width:100000px}</style><script>var x=999999</script>OTP 445566",
      "text/html",
    );
    expect(await parseMail(mail, NOW)).toMatchObject({ kind: "otp", code: "445566" });
  });

  it("reads Gmail's forwarding confirmation", async () => {
    const body = [
      "student@gmail.com has requested to automatically forward mail to your email",
      "Confirmation code: 987654321",
      "To allow, click the link below:",
      "https://mail-settings.google.com/mail/vf-%5BANGjdJ8%5D-abc123",
    ].join("\r\n");
    const mail = raw(
      "Gmail Team <forwarding-noreply@google.com>",
      "(#987654321) Gmail Forwarding Confirmation - Receive Mail from student@gmail.com",
      body,
      "text/plain",
    );
    expect(await parseMail(mail, NOW)).toMatchObject({
      kind: "gmail_confirm",
      confirm: {
        code: "987654321",
        link: "https://mail-settings.google.com/mail/vf-%5BANGjdJ8%5D-abc123",
        requester: "student@gmail.com",
      },
      sentAt: 1792231200,
    });
  });

  it("reads a Workspace forwarding confirmation with only a link", async () => {
    const body = [
      "student@vitapstudent.ac.in has requested to automatically forward mail to your email",
      "To allow, click the link below:",
      "https://mail.google.com/mail/vf-%5BANGjdJ8%5D-xyz789",
    ].join("\r\n");
    const mail = raw(
      "forwarding-noreply@google.com",
      "(VIT-AP University Forwarding Confirmation - Receive Mail from student@vitapstudent.ac.in",
      body,
      "text/plain",
    );
    expect(await parseMail(mail, NOW)).toMatchObject({
      kind: "gmail_confirm",
      confirm: {
        code: null,
        link: "https://mail.google.com/mail/vf-%5BANGjdJ8%5D-xyz789",
        requester: "student@vitapstudent.ac.in",
      },
      sentAt: 1792231200,
    });
  });

  it("ignores confirm links outside google.com or without https", async () => {
    const body =
      "Click https://mail.google.com.evil.example/mail/vf-abc or https://evilgoogle.com/mail/vf-abc or http://mail.google.com/mail/vf-abc or https://www.google.com/mail/vf-/../../url?q=https://evil.example";
    const mail = raw("forwarding-noreply@google.com", "Forwarding Confirmation", body, "text/plain");
    expect(await parseMail(mail, NOW)).toBeNull();
  });

  it("drops other senders and mail without a code", async () => {
    expect(await parseMail(raw("spam@example.com", "OTP 123456", "123456", "text/plain"), NOW)).toBeNull();
    expect(await parseMail(raw("noreply.sdc@vitap.ac.in", "Hello", "no code here", "text/plain"), NOW)).toBeNull();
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
});
