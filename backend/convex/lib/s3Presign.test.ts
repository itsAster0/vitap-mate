import { afterEach, expect, it, vi } from "vitest";
import { codeOf, setup, T0 } from "../../test/kit";
import { api } from "../_generated/api";
import { presign, presignPackUpload } from "./s3Presign";

const date = new Date("2013-05-24T00:00:00.000Z");
const args = { archiveSha256: "a".repeat(64), archiveBytes: 1 };
const objectKey = `packs/${args.archiveSha256}.tar.gz`;
const env = {
  PACK_BUCKET_ENDPOINT: "https://storage.railway.app/",
  PACK_BUCKET_NAME: "vmate-packs",
  PACK_BUCKET_ACCESS_KEY_ID: "test",
  PACK_BUCKET_SECRET_ACCESS_KEY: "test-secret",
  PACK_CDN_URL: "https://packs.example.org/base///",
};

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllEnvs();
});

// https://docs.aws.amazon.com/AmazonS3/latest/developerguide/sigv4-query-string-auth.html
it("reproduces the AWS S3 example canonical request and signature", async () => {
  const signed = await presign({
    method: "GET", url: new URL("https://examplebucket.s3.amazonaws.com/test.txt"),
    accessKeyId: "AKIAIOSFODNN7EXAMPLE", secretAccessKey: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
    region: "us-east-1", date, expiresSecs: 86400,
  });
  expect(signed.canonicalRequest).toBe([
    "GET", "/test.txt",
    "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request" +
      "&X-Amz-Date=20130524T000000Z&X-Amz-Expires=86400&X-Amz-SignedHeaders=host",
    "host:examplebucket.s3.amazonaws.com", "", "host", "UNSIGNED-PAYLOAD",
  ].join("\n"));
  expect(signed.signature).toBe("aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404");
});

// PUT signatures calculated independently with Python's hashlib and hmac.
it.each([
  [undefined, "storage.railway.app/vmate-packs", "1cf58d5224cfd6fd24e65f16481d12d0fc0d7237b28cfb5523c7da3d04ce1ace"],
  ["false", "vmate-packs.storage.railway.app", "d18a4d18d075d71e3e8edafe5080ffc6ab14dbfa6fb60d7116fd9985f3224916"],
])("signs a five-minute PUT to the configured bucket (path style %s)", async (style, base, signature) => {
  const result = await presignPackUpload(args, date, { ...env, PACK_BUCKET_FORCE_PATH_STYLE: style });
  expect(result).toEqual({
    objectKey, publicUrl: `https://packs.example.org/base/${objectKey}`,
    headers: { "Content-Type": "application/gzip", "Cache-Control": "public, max-age=60" },
    expiresAt: date.getTime() / 1000 + 300,
    uploadUrl: `https://${base}/${objectKey}?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=test%2F20130524%2Fauto%2Fs3%2Faws4_request` +
      `&X-Amz-Date=20130524T000000Z&X-Amz-Expires=300&X-Amz-SignedHeaders=cache-control%3Bcontent-type%3Bhost&X-Amz-Signature=${signature}`,
  });
});

it("validates the key and integer size even when storage is disabled", async () => {
  for (const archiveSha256 of ["", "a".repeat(63), "A".repeat(64), "g".repeat(64), "../" + "a".repeat(61), args.archiveSha256 + "\n"]) {
    await expect(presignPackUpload({ ...args, archiveSha256 }, date, {})).rejects.toThrow(/archiveSha256/);
  }
  for (const archiveBytes of [0, -1, 1.5, NaN, Infinity, 4 * 1024 * 1024 + 1]) {
    await expect(presignPackUpload({ ...args, archiveBytes }, date, {})).rejects.toThrow(/archiveBytes/);
  }
});

it("disables incomplete configurations and rejects malformed ones", async () => {
  for (const key of Object.keys(env)) {
    expect(await presignPackUpload(args, date, { ...env, [key]: " " })).toBeNull();
  }
  for (const [key, value] of [
    ["PACK_CDN_URL", "http://example.org"], ["PACK_CDN_URL", "https://example.org/?x"],
    ["PACK_BUCKET_NAME", "../packs"], ["PACK_BUCKET_REGION", "a/b"], ["PACK_BUCKET_FORCE_PATH_STYLE", "yes"],
    ["PACK_BUCKET_ENDPOINT", "https://example.org/path"], ["PACK_BUCKET_ENDPOINT", "https://user@example.org"],
  ]) {
    await expect(presignPackUpload(args, date, { ...env, [key]: value })).rejects.toThrow(key);
  }
});

it("requires admin access and audits only issued URLs without storing the signature", async () => {
  const t = await setup();
  const subject = "123456789012345678";
  vi.stubEnv("DISCORD_ADMIN_USER_ID", subject);
  vi.stubEnv("PACK_BUCKET_ENDPOINT", "");
  const admin = t.withIdentity({ subject, kind: "admin" });
  const action = api.admin.presignScriptPackUpload;
  expect(await codeOf(t.action(action, args))).toBe("unauthenticated");
  expect(await codeOf(admin.action(action, { ...args, archiveBytes: 0 }))).toBe("bad_request");
  expect(await admin.action(action, args)).toEqual({ configured: false });
  for (const [key, value] of Object.entries(env)) vi.stubEnv(key, value);
  vi.stubEnv("PACK_BUCKET_REGION", "us-east-1");
  vi.stubEnv("PACK_BUCKET_FORCE_PATH_STYLE", "true");
  const result = await admin.action(action, { ...args, archiveBytes: 4 * 1024 * 1024 });
  expect(result).toMatchObject({ configured: true, objectKey, expiresAt: T0 + 300, uploadUrl: expect.stringContaining("%2Fus-east-1%2F") });
  const rows = await t.run((ctx) => ctx.db.query("adminAuditLog").collect());
  expect(rows).toMatchObject([{ actor: subject, action: "script_pack.presign_upload", target: objectKey }]);
  expect(JSON.stringify(rows)).not.toContain("X-Amz-");
  expect(JSON.stringify(result)).not.toContain(env.PACK_BUCKET_SECRET_ACCESS_KEY);
});
