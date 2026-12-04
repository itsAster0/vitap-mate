// Forwarding mailbox address format (`otp+<id>@<domain>`) shared by Convex and the mail Worker.

export const ADDRESS_PREFIX = "otp+";
export const ID_LEN = 10;
/** No `l`, `o`, `0` or `1`, so an id read aloud or typed is unambiguous. */
export const ID_ALPHABET = "abcdefghijkmnpqrstuvwxyz23456789";

/** Whether `id` is a valid forwarding mailbox id. */
export function isId(id: string): boolean {
  return id.length === ID_LEN && [...id].every((c) => ID_ALPHABET.includes(c));
}
