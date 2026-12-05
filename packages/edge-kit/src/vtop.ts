// VIT-AP VTOP portal constants shared across Convex, the Workers and the extension.

export const VTOP_DOMAIN = "vtop.vitap.ac.in";
export const VTOP_ORIGIN = `https://${VTOP_DOMAIN}`;
export const VTOP_SENDER = "noreply.sdc@vitap.ac.in";

export const OTP_MIN_LEN = 6;
export const OTP_MAX_LEN = 16;

/** Whether `code` is a valid VTOP OTP (6–16 printable non-whitespace ASCII characters). */
export function isValidOtp(code: string): boolean {
  return /^[\x21-\x7E]{6,16}$/.test(code);
}
