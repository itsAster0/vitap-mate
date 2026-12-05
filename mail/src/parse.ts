// Parses forwarded email for `otp+<id>@` addresses. Only two kinds go on: VTOP's OTP mail,
// and Gmail's forwarding confirmation (needed once during setup), each only when Cloudflare
// authenticated its sender's domain. Everything else is dropped.
// The mail is parsed in memory and nothing about its content is logged.

import { ADDRESS_PREFIX, type GmailConfirmPayload, ID_ALPHABET, ID_LEN, isId } from "@vmate/edge-kit/mailbox";
import { GMAIL_FORWARDING_SENDER, VTOP_SENDER, isValidOtp } from "@vmate/edge-kit/vtop";
import PostalMime, { type Header, type RawEmail } from "postal-mime";

export { ADDRESS_PREFIX, GMAIL_FORWARDING_SENDER, ID_ALPHABET, ID_LEN, isId, VTOP_SENDER };
/** Cloudflare Email Routing's authserv-id in the `Authentication-Results` it adds. */
export const CLOUDFLARE_AUTHSERV = "mx.cloudflare.net";
// Gmail sends mail-settings.google.com; Workspace accounts (VIT-AP's) send
// another google.com host and no code, so match any google.com host.
const CONFIRM_LINK = /https:\/\/(?:[a-z0-9-]+\.)*google\.com\/mail\/vf-[A-Za-z0-9%._~-]+(?![^\s"'<>])/i;

// Addresses are `otp+<id>@<domain>`: one Email Routing rule (`otp@<domain>`) catches
// every plus address, as a subdomain can have no catch-all.

export type GmailConfirm = GmailConfirmPayload;

/** What a mail says, or null to drop it. `sentAt` is in seconds. */
export type Parsed =
  | { kind: "otp"; code: string; sentAt: number }
  | { kind: "gmail_confirm"; confirm: GmailConfirm; sentAt: number };

/** Lower-cases A-Z only, so indexes into the result match the input. */
function asciiLower(text: string): string {
  return text.replace(/[A-Z]/g, (c) => c.toLowerCase());
}

/** The mailbox id in a recipient address, if it is one of ours. */
export function idFromAddress(recipient: string): string | null {
  const local = asciiLower(recipient.trim().split("@")[0] ?? "");
  if (!local.startsWith(ADDRESS_PREFIX)) return null;
  const id = local.slice(ADDRESS_PREFIX.length);
  return isId(id) ? id : null;
}

/** The first run of exactly six digits, as vtop-client's Gmail reader. */
export function firstSixDigitCode(text: string): string | null {
  return text.split(/[^0-9]/).find((run) => run.length === 6) ?? null;
}

/** Extracts the OTP token following `"Your One-Time Password"` (VTOP's newer
 * alphanumeric+symbol template), or falls back to the legacy 6-digit code. */
export function extractOtpCode(text: string): string | null {
  return labeledOtpCode(text) ?? firstSixDigitCode(text);
}

const OTP_LABELS = [
  "your one-time password",
  "one-time password",
  "one time password",
  "your otp",
  "verification code",
] as const;

function labeledOtpCode(text: string): string | null {
  const lower = asciiLower(text);
  for (const label of OTP_LABELS) {
    let offset = 0;
    while (true) {
      const rel = lower.indexOf(label, offset);
      if (rel < 0) break;
      const start = rel + label.length;
      offset = start;
      const rest = text.slice(start).replace(/^[\s:\-\u2013\u2014]+/, "");
      const parts = rest.split(/\s+/);
      let token = parts[0] ?? "";
      if (!token) continue;
      if (asciiLower(token) === "is" || asciiLower(token) === "is:") {
        token = (parts[1] ?? "").replace(/^:+/, "");
      }
      // Strip trailing sentence punctuation (e.g. "Your OTP is 401295.").
      token = token.replace(/\.+$/, "");
      // Reject plain prose words like "expired" or "Request".
      if (isValidOtp(token) && !/^[a-z.]+$/.test(token) && !/^[A-Z][a-z]+$/.test(token)) {
        return token;
      }
    }
  }
  return null;
}

const NAMED_ENTITIES: Record<string, string> = {
  nbsp: " ",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  amp: "&",
};

/** Decodes HTML named and numeric (`&#43;`, `&#x2b;`) character references in one pass
 * so `&amp;#43;` decodes to `&#43;` rather than double-decoding. */
function decodeHtmlEntities(text: string): string {
  return text.replace(/&(?:#[xX]([0-9a-fA-F]{1,6})|#([0-9]{1,7})|([a-zA-Z]+));/g, (match, hex, dec, named) => {
    if (named !== undefined) {
      return NAMED_ENTITIES[named.toLowerCase()] ?? match;
    }
    const cp = hex !== undefined ? Number.parseInt(hex, 16) : Number.parseInt(dec, 10);
    if (!Number.isFinite(cp) || cp <= 0 || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) {
      return match;
    }
    return String.fromCodePoint(cp);
  });
}

function htmlToText(html: string): string {
  const lower = asciiLower(html);
  let out = "";
  let i = 0;
  while (i < html.length) {
    if (html.startsWith("<!--", i)) {
      const end = html.indexOf("-->", i + 4);
      i = end < 0 ? html.length : end + 3;
      out += " ";
      continue;
    }
    const tag = ["<style", "<script"].find((t) => {
      if (!lower.startsWith(t, i)) return false;
      const next = html[i + t.length];
      return next === undefined || next === ">" || next === "/" || /\s/.test(next);
    });
    if (tag) {
      const close = `</${tag.slice(1)}`;
      const closeAt = lower.indexOf(close, i + tag.length);
      if (closeAt < 0) {
        i = html.length;
      } else {
        const end = html.indexOf(">", closeAt + close.length);
        i = end < 0 ? html.length : end + 1;
      }
      out += " ";
      continue;
    }
    if (html[i] === "<") {
      const end = html.indexOf(">", i);
      i = end < 0 ? html.length : end + 1;
      out += " ";
      continue;
    }
    out += html[i];
    i += 1;
  }
  return decodeHtmlEntities(out);
}

/** Digits following `label` (case-insensitive), after optional spaces. */
function digitsAfter(text: string, label: string): string | null {
  const start = asciiLower(text).indexOf(label);
  if (start < 0) return null;
  return /^\s*([0-9]+)/.exec(text.slice(start + label.length))?.[1] ?? null;
}

function confirmLink(text: string): string | null {
  return CONFIRM_LINK.exec(text)?.[0] ?? null;
}

function requester(subject: string): string | null {
  const label = "receive mail from ";
  const start = asciiLower(subject).indexOf(label);
  if (start < 0) return null;
  const word = subject.slice(start + label.length).trim().split(/\s+/)[0];
  return word?.includes("@") ? word : null;
}

/** Whether `host` is `domain` or one of its subdomains. */
function inDomain(host: string, domain: string): boolean {
  return host === domain || host.endsWith(`.${domain}`);
}

/**
 * Whether Cloudflare's `Authentication-Results` shows the mail came from `domain`: DKIM
 * passed with a matching `header.d`, or SPF passed for a matching `smtp.mailfrom`. The
 * From header alone is the sender's word, and a forged OTP would push the real one out.
 * Cloudflare prepends its header, so the first one with its authserv-id is its own; any
 * the sender wrote sit below it.
 *
 * shortcut: if Cloudflare ever stops adding the header, a forged one with its authserv-id
 * would be trusted; check a real mail's raw headers when Email Routing changes.
 */
export function authenticated(headers: readonly Header[], domain: string): boolean {
  const ours = headers.find(
    (h) => h.key === "authentication-results" && asciiLower(h.value).trimStart().split(/[\s;]/)[0] === CLOUDFLARE_AUTHSERV,
  );
  if (!ours) return false;
  // Comments in parentheses can hold anything, including "header.d=".
  const results = asciiLower(ours.value).replace(/\([^)]*\)/g, " ").split(";").slice(1);
  return results.some((result) => {
    const words = result.trim().split(/\s+/);
    const prop = (name: string) => words.find((w) => w.startsWith(`${name}=`))?.slice(name.length + 1) ?? "";
    if (words[0] === "dkim=pass") return inDomain(prop("header.d"), domain);
    if (words[0] === "spf=pass") return inDomain(prop("smtp.mailfrom").split("@").pop() ?? "", domain);
    return false;
  });
}

/** What a raw RFC 5322 mail says, or null to drop it. `sentAt` is the mail's `Date:`,
 * never later than `now` (the sender writes it, and a date ahead would pass every "sent
 * since" check), or `now` without one. */
export async function parseMail(raw: RawEmail, now: number): Promise<Parsed | null> {
  let message;
  try {
    message = await PostalMime.parse(raw);
  } catch {
    return null;
  }
  const sender = message.from?.address ?? message.from?.group?.[0]?.address ?? "";
  const from = asciiLower(sender);
  const subject = message.subject ?? "";
  const text = [subject, message.text ?? "", message.html ? htmlToText(message.html) : ""].join("\n");
  const date = message.date ? Math.floor(Date.parse(message.date) / 1000) : Number.NaN;
  const sentAt = Number.isFinite(date) && date > 0 ? Math.min(date, now) : now;

  switch (from) {
    case VTOP_SENDER: {
      if (!authenticated(message.headers, "vitap.ac.in")) return null;
      const code = extractOtpCode(text);
      return code === null ? null : { kind: "otp", code, sentAt };
    }
    case GMAIL_FORWARDING_SENDER: {
      if (!authenticated(message.headers, "google.com")) return null;
      const code = digitsAfter(text, "confirmation code:") ?? digitsAfter(text, "(#");
      const link = confirmLink(text);
      if (code === null && link === null) return null;
      return { kind: "gmail_confirm", confirm: { code, link, requester: requester(subject) }, sentAt };
    }
    default:
      return null;
  }
}
