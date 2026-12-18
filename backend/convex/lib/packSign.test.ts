import { expect, it } from "vitest";
import { fromBase64 } from "./base64";
import { devManifest, signManifest } from "./packSign";

const fields = { packId: "vitapmate.core", version: 2, api: 0, minEngine: 1, archiveSha256: "a".repeat(64), archiveBytes: 10 };

it("binds the manifest to dev in PackManifest's field order", () => {
  expect(devManifest(fields, "dev-k1", 5)).toBe(
    `{"channel":"dev","schema":2,"packId":"vitapmate.core","version":2,"api":0,"minEngine":1,"maxEngine":null,` +
      `"archiveSha256":"${"a".repeat(64)}","archiveBytes":10,"keyId":"dev-k1","publishedAt":5}`,
  );
});

it("signs so the public key verifies the exact bytes", async () => {
  const pair = (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair;
  const pkcs8 = btoa(String.fromCharCode(...new Uint8Array(await crypto.subtle.exportKey("pkcs8", pair.privateKey))));
  const text = devManifest(fields, "dev-k1", 5);
  const signature = await signManifest(pkcs8, text);
  expect(signature).toMatch(/^[A-Za-z0-9+/]{85}[AQgw]==$/);
  const bytes = new Uint8Array(fromBase64(signature ?? "") ?? []);
  expect(await crypto.subtle.verify("Ed25519", pair.publicKey, bytes, new TextEncoder().encode(text))).toBe(true);
  expect(await crypto.subtle.verify("Ed25519", pair.publicKey, bytes, new TextEncoder().encode(`${text} `))).toBe(false);
});

it("refuses a key that isn't base64 PKCS#8", async () => {
  expect(await signManifest("not a key", "{}")).toBeNull();
  expect(await signManifest(btoa("short"), "{}")).toBeNull();
});
