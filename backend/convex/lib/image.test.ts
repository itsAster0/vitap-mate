import { describe, expect, it } from "vitest";
import { averageColor, iconProblem, readPicture } from "./image";

const bytes = (...parts: (number | string | number[])[]): Uint8Array =>
  Uint8Array.from(parts.flatMap((p) => (typeof p === "string" ? [...p].map((c) => c.charCodeAt(0)) : Array.isArray(p) ? p : [p])));
const be32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
const be16 = (n: number) => [n >> 8, n & 255];
const le16 = (n: number) => [n & 255, n >> 8];
const le24 = (n: number) => [n & 255, (n >> 8) & 255, (n >> 16) & 255];
const pad = (n: number) => new Array<number>(n).fill(0);

const png = (w: number, h: number) => bytes("\x89PNG\r\n\x1a\n", be32(13), "IHDR", be32(w), be32(h), 8, 6, 0, 0, 0);
const jpeg = (marker: number, w: number, h: number, withExif = false) =>
  bytes(0xff, 0xd8, withExif ? [0xff, 0xe1, ...be16(10), ..."Exif\0\0".split("").map((c) => c.charCodeAt(0)), 0, 0] : [], 0xff, marker, be16(11), 8, be16(h), be16(w), 3, pad(10));
const vp8 = (w: number, h: number) => bytes("RIFF", pad(4), "WEBP", "VP8 ", pad(4), pad(3), 0x9d, 0x01, 0x2a, le16(w), le16(h));
const vp8l = (w: number, h: number) => {
  const bits = (w - 1) | ((h - 1) << 14);
  return bytes("RIFF", pad(4), "WEBPVP8L", pad(4), 0x2f, bits & 255, (bits >> 8) & 255, (bits >> 16) & 255, (bits >> 24) & 255);
};
const vp8x = (w: number, h: number) => bytes("RIFF", pad(4), "WEBPVP8X", pad(4), pad(4), le24(w - 1), le24(h - 1));

describe("readPicture", () => {
  // `needed`: how many bytes hold everything the size is read from.
  const cases: [string, Uint8Array, { type: string; width: number; height: number }, number][] = [
    ["PNG", png(512, 300), { type: "image/png", width: 512, height: 300 }, 24],
    ["JPEG SOF0", jpeg(0xc0, 640, 480), { type: "image/jpeg", width: 640, height: 480 }, 11],
    ["JPEG SOF2 after an APP1 block", jpeg(0xc2, 1000, 900, true), { type: "image/jpeg", width: 1000, height: 900 }, 23],
    ["WebP VP8", vp8(256, 200), { type: "image/webp", width: 256, height: 200 }, 30],
    ["WebP VP8L", vp8l(300, 1024), { type: "image/webp", width: 300, height: 1024 }, 25],
    ["WebP VP8X", vp8x(1024, 700), { type: "image/webp", width: 1024, height: 700 }, 30],
  ];
  it.each(cases)("reads %s", (_name, file, expected) => {
    expect(readPicture(file)).toEqual(expected);
  });

  it("refuses cut-off files at every length", () => {
    for (const [name, file, , needed] of cases) {
      for (let n = 0; n < needed; n++) expect(readPicture(file.slice(0, n)), `${name} at ${n} bytes`).toBeNull();
    }
  });

  it("refuses everything else", () => {
    for (const file of [bytes("GIF89a", pad(30)), bytes("<svg xmlns='http://www.w3.org/2000/svg'></svg>"), bytes("just some text, long enough to look like a file"), bytes(), bytes("RIFF", pad(4), "WAVEfmt ", pad(20))]) {
      expect(readPicture(file)).toBeNull();
    }
  });
});

describe("iconProblem", () => {
  const ok = { size: 1000, width: 512, height: 512 };
  it("accepts a good icon and the edges", () => {
    expect(iconProblem(ok)).toBeNull();
    expect(iconProblem({ size: 524_288, width: 128, height: 128 })).toBeNull();
    expect(iconProblem({ size: 1, width: 1024, height: 820 })).toBeNull();
  });
  it("says what is wrong", () => {
    expect(iconProblem({ ...ok, size: 524_289 })).toBe("The logo is 513 KB (max 512 KB). Compress it or export as WebP/JPG.");
    expect(iconProblem({ ...ok, width: 127 })).toBe("The logo is 127×512 px, which is too small (min 128 px per side; 512×512 px works best).");
    expect(iconProblem({ ...ok, height: 1025 })).toBe("The logo is 512×1025 px, which is too large (max 1024 px per side; resize to 512×512 px).");
    expect(iconProblem({ ...ok, width: 100, height: 2000 })).toBe(
      "The logo is 100×2000 px — use a square image between 128 and 1024 px per side (512×512 px works best).",
    );
    expect(iconProblem({ ...ok, width: 1024, height: 800 })).toBe(
      "The logo is 1024×800 px, which isn't square. Crop it to 1:1 (e.g. 512×512 px) with the mark centered.",
    );
    expect(iconProblem({ ...ok, width: null, height: null })).toBe(
      "The logo must be a PNG, JPG or WebP image (SVG, GIF and HEIC aren't supported).",
    );
  });
});

describe("averageColor", () => {
  it("reads the colour from the first bytes of a thumbhash", () => {
    // Header bits: lightness 63 of 63, and the two colour axes at 32 of 63 (almost neutral).
    const header = 63 | (32 << 6) | (32 << 12);
    const near = btoa(String.fromCharCode(header & 255, (header >> 8) & 255, header >> 16, 0, 0));
    expect(averageColor(near)).toBe("#FFFEFC");
  });
  it("is null when there is no usable hash", () => {
    expect(averageColor(null)).toBeNull();
    expect(averageColor("!!")).toBeNull();
    expect(averageColor(btoa("ab"))).toBeNull();
  });
});
