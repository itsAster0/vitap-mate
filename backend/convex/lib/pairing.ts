// Crockford base32 pairing codes shared by the browser extension and the MCP
// authorize page (canonical implementation in `@vmate/edge-kit/pairing`).

export {
  PAIR_ALPHABET as ALPHABET,
  PAIR_POLL_AFTER_MS as POLL_AFTER_MS,
  PAIR_TTL_SECS,
  generatePairCode,
  normalizePairCode as pairCode,
} from "@vmate/edge-kit/pairing";
