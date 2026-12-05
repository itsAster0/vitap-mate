// VIT-AP VTOP portal constants shared across Convex, the Workers and the extension.

export const VTOP_DOMAIN = "vtop.vitap.ac.in";
export const VTOP_ORIGIN = `https://${VTOP_DOMAIN}`;
export const VTOP_SENDER = "noreply.sdc@vitap.ac.in";
export const GMAIL_FORWARDING_SENDER = "forwarding-noreply@google.com";

export const KEY_PREFIX = "vtm_";
export const ACCESS_KEY_PATTERN = /^vtm_[0-9a-f]{64}$/;

/** Whether `value` is a well-formed vitapmate access key (`vtm_` + 64 lowercase hex chars). */
export function isAccessKey(value: string): boolean {
  return ACCESS_KEY_PATTERN.test(value.trim());
}

export const OTP_MIN_LEN = 4;
export const OTP_MAX_LEN = 64;

/** Whether `code` is a valid VTOP OTP (4–64 printable non-whitespace ASCII characters). */
export function isValidOtp(code: string): boolean {
  return /^[\x21-\x7E]{4,64}$/.test(code);
}
