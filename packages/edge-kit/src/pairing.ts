// Crockford base32 pairing codes shared by Convex, the browser extension and MCP OAuth.

/** Crockford base32: no I, L, O or U, so a code reads back as typed. */
export const PAIR_ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
export const PAIR_LENGTH = 10;
export const PAIR_TTL_SECS = 300;
export const PAIR_TTL_MS = PAIR_TTL_SECS * 1000;
export const PAIR_POLL_AFTER_MS = 2000;

/** Normalizes a typed or scanned pairing code (strips whitespace/dashes, maps O→0 and I/L→1),
 * returning null when it is not a valid 10-character Crockford base32 code. */
export function normalizePairCode(raw: string | undefined): string | null {
  const code = (raw ?? "")
    .toUpperCase()
    .replace(/[\s-]/g, "")
    .replace(/O/g, "0")
    .replace(/[IL]/g, "1");
  if (code.length !== PAIR_LENGTH || [...code].some((c) => !PAIR_ALPHABET.includes(c))) return null;
  return code;
}

/** Generates a fresh 10-character (50-bit) Crockford base32 pairing code. */
export function generatePairCode(
  random: (bytes: Uint8Array<ArrayBuffer>) => Uint8Array = (b) => crypto.getRandomValues(b),
): string {
  return Array.from(random(new Uint8Array(PAIR_LENGTH)), (byte) => PAIR_ALPHABET[byte & 31]).join("");
}
