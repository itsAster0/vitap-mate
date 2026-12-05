// Forwarding mailbox address format (`otp+<id>@<domain>`) shared by Convex and the mail Worker.

export const ADDRESS_PREFIX = "otp+";
export const ID_LEN = 10;
/** No `l`, `o`, `0` or `1`, so an id read aloud or typed is unambiguous. */
export const ID_ALPHABET = "abcdefghijkmnpqrstuvwxyz23456789";

/** Convex internal endpoint that receives parsed forwarded mail from the mail Worker. */
export const MAIL_INTERNAL_PATH = "/internal/mail";

export type GmailConfirmPayload = {
  code: string | null;
  link: string | null;
  requester: string | null;
};

/** Body posted by the mail Worker to Convex's `POST /internal/mail`. */
export type MailInternalBody = {
  addressId: string;
  receivedAt: number;
  otp: string | null;
  gmailConfirm: GmailConfirmPayload | null;
};

/** Whether `id` is a valid forwarding mailbox id. */
export function isId(id: string): boolean {
  return id.length === ID_LEN && [...id].every((c) => ID_ALPHABET.includes(c));
}
