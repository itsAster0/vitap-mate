export { describeError, logError } from "./errors";
export {
  HOP_BY_HOP_AND_PROXY_HEADERS,
  bearerToken,
  hasTraversalSegment,
  jsonError,
  readBodyCapped,
  readStreamCapped,
  stripHopByHopHeaders,
} from "./http";
export {
  ADDRESS_PREFIX,
  ID_ALPHABET,
  ID_LEN,
  MAIL_INTERNAL_PATH,
  isId,
  type GmailConfirmPayload,
  type MailInternalBody,
} from "./mailbox";
export {
  PAIR_ALPHABET,
  PAIR_LENGTH,
  PAIR_POLL_AFTER_MS,
  PAIR_TTL_MS,
  PAIR_TTL_SECS,
  generatePairCode,
  normalizePairCode,
} from "./pairing";
export {
  ACCESS_KEY_PATTERN,
  GMAIL_FORWARDING_SENDER,
  KEY_PREFIX,
  OTP_MAX_LEN,
  OTP_MIN_LEN,
  VTOP_DOMAIN,
  VTOP_ORIGIN,
  VTOP_SENDER,
  isAccessKey,
  isValidOtp,
} from "./vtop";
