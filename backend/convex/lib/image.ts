// Recognising a picture from its bytes: the type and size come from the header, never from the
// file name or what the sender claims. Pure: no I/O.

import { fromBase64 } from "./base64";

export type Picture = { type: "image/png" | "image/jpeg" | "image/webp"; width: number; height: number };

export const MAX_ICON_BYTES = 512 * 1024;
const MIN_SIDE = 128;
const MAX_SIDE = 1024;
const MAX_RATIO = 1.25;

const ascii = (b: Uint8Array, at: number, text: string): boolean => text.length + at <= b.length && [...text].every((c, i) => b[at + i] === c.charCodeAt(0));
const be16 = (b: Uint8Array, at: number) => (b[at] << 8) | b[at + 1];
const le16 = (b: Uint8Array, at: number) => b[at] | (b[at + 1] << 8);
const le24 = (b: Uint8Array, at: number) => b[at] | (b[at + 1] << 8) | (b[at + 2] << 16);

function png(b: Uint8Array): Picture | null {
  if (b.length < 24 || !ascii(b, 12, "IHDR")) return null;
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  return { type: "image/png", width: view.getUint32(16), height: view.getUint32(20) };
}

function jpeg(b: Uint8Array): Picture | null {
  let i = 2;
  while (i + 4 <= b.length) {
    if (b[i] !== 0xff) return null;
    const marker = b[i + 1];
    if (marker === 0xff) {
      i += 1;
      continue;
    }
    // Markers without a length: padding, restart marks and the start of the picture.
    if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8)) {
      i += 2;
      continue;
    }
    // The end of the picture or the start of its data, before any frame header.
    if (marker === 0xd9 || marker === 0xda) return null;
    const isFrame = marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc;
    if (isFrame) return i + 9 <= b.length ? { type: "image/jpeg", width: be16(b, i + 7), height: be16(b, i + 5) } : null;
    i += 2 + be16(b, i + 2);
  }
  return null;
}

function webp(b: Uint8Array): Picture | null {
  const type = "image/webp";
  if (ascii(b, 12, "VP8 ")) {
    if (b.length < 30 || b[23] !== 0x9d || b[24] !== 0x01 || b[25] !== 0x2a) return null;
    return { type, width: le16(b, 26) & 0x3fff, height: le16(b, 28) & 0x3fff };
  }
  if (ascii(b, 12, "VP8L")) {
    if (b.length < 25 || b[20] !== 0x2f) return null;
    return { type, width: 1 + (b[21] | ((b[22] & 0x3f) << 8)), height: 1 + ((b[22] >> 6) | (b[23] << 2) | ((b[24] & 0x0f) << 10)) };
  }
  if (ascii(b, 12, "VP8X")) return b.length < 30 ? null : { type, width: 1 + le24(b, 24), height: 1 + le24(b, 27) };
  return null;
}

/** The type and size of a PNG, JPEG or WebP, or null for anything else or a cut-off file. */
export function readPicture(bytes: Uint8Array): Picture | null {
  if (ascii(bytes, 0, "\x89PNG\r\n\x1a\n")) return png(bytes);
  if (bytes.length > 2 && bytes[0] === 0xff && bytes[1] === 0xd8) return jpeg(bytes);
  if (ascii(bytes, 0, "RIFF") && ascii(bytes, 8, "WEBP")) return webp(bytes);
  return null;
}

/** Why a picture can't be an icon, in words for the student, or null when it can. */
export function iconProblem(p: { size: number; width: number | null; height: number | null }): string | null {
  if (p.size > MAX_ICON_BYTES) {
    return `The logo is ${Math.ceil(p.size / 1024)} KB (max 512 KB). Compress it or export as WebP/JPG.`;
  }
  if (p.width === null || p.height === null || p.width < 1 || p.height < 1) {
    return "The logo must be a PNG, JPG or WebP image (SVG, GIF and HEIC aren't supported).";
  }
  const [short, long] = p.width < p.height ? [p.width, p.height] : [p.height, p.width];
  if (short < MIN_SIDE && long > MAX_SIDE) {
    return `The logo is ${p.width}×${p.height} px — use a square image between 128 and 1024 px per side (512×512 px works best).`;
  }
  if (short < MIN_SIDE) {
    return `The logo is ${p.width}×${p.height} px, which is too small (min 128 px per side; 512×512 px works best).`;
  }
  if (long > MAX_SIDE) {
    return `The logo is ${p.width}×${p.height} px, which is too large (max 1024 px per side; resize to 512×512 px).`;
  }
  if (long > MAX_RATIO * short) {
    return `The logo is ${p.width}×${p.height} px, which isn't square. Crop it to 1:1 (e.g. 512×512 px) with the mark centered.`;
  }
  return null;
}

/** The average colour in the small preview hash Discord sends with an upload (a thumbhash), as
 * "#RRGGBB". Null when there is none or it can't be read. */
export function averageColor(thumbhash: string | null): string | null {
  const hash = thumbhash === null ? null : fromBase64(thumbhash);
  if (!hash || hash.length < 5) return null;
  const header = hash[0] | (hash[1] << 8) | (hash[2] << 16);
  const l = (header & 63) / 63;
  const p = ((header >> 6) & 63) / 31.5 - 1;
  const q = ((header >> 12) & 63) / 31.5 - 1;
  const b = l - (2 / 3) * p;
  const r = (3 * l - b + q) / 2;
  const g = r - q;
  const byte = (x: number) => Math.round(Math.min(1, Math.max(0, x)) * 255).toString(16).padStart(2, "0");
  return `#${byte(r)}${byte(g)}${byte(b)}`.toUpperCase();
}
