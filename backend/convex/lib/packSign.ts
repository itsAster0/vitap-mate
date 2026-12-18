// Server-side signing of dev-channel script packs. Stable and preview packs stay signed offline.
import { fromBase64 } from "./base64";

export type DevPackFields = {
  packId: string;
  version: number;
  api: number;
  minEngine: number;
  archiveSha256: string;
  archiveBytes: number;
};

/**
 * The signed manifest in `PackManifest`'s field order. Schema 2 binds it to `dev`, so a dev
 * signature can't be advertised on another channel that checks it.
 */
export function devManifest(fields: DevPackFields, keyId: string, publishedAt: number): string {
  const { packId, version, api, minEngine, archiveSha256, archiveBytes } = fields;
  return JSON.stringify({
    channel: "dev", schema: 2, packId, version, api, minEngine, maxEngine: null, archiveSha256, archiveBytes, keyId, publishedAt,
  });
}

/** Ed25519 over the exact manifest bytes with a base64 PKCS#8 key, as base64. Null when the key is unusable. */
export async function signManifest(pkcs8B64: string, manifestJson: string): Promise<string | null> {
  const der = fromBase64(pkcs8B64.trim());
  if (!der) return null;
  try {
    const key = await crypto.subtle.importKey("pkcs8", new Uint8Array(der), "Ed25519", false, ["sign"]);
    const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", key, new TextEncoder().encode(manifestJson)));
    return btoa(String.fromCharCode(...signature));
  } catch {
    return null;
  }
}
