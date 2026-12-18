// AWS SigV4 query presigning for any S3-compatible bucket (Railway Buckets, R2, S3), with Web
// Crypto only. The Admin Dashboard PUTs script pack archives straight into the bucket, which a
// CDN serves; this backend never handles the bytes.

import { packInteger } from "./clientConfig";
import { bytesToHex, sha256Hex } from "./crypto";
import { badRequest } from "./errors";

/** Phones refuse bigger archives (`MAX_ARCHIVE_BYTES` in `rust/vmate-domain/src/pack_state.rs`). */
const MAX_PACK_ARCHIVE_BYTES = 4 * 1024 * 1024;
const PACK_UPLOAD_EXPIRES_SECS = 300;
/** Headers the uploader must send exactly as signed. */
const PACK_UPLOAD_HEADERS = {
  "Content-Type": "application/gzip",
  "Cache-Control": "public, max-age=60",
} as const;

type PackBucket = {
  endpoint: URL;
  bucket: string;
  region: string;
  accessKeyId: string;
  secretAccessKey: string;
  cdnUrl: string; // no trailing slash
  forcePathStyle: boolean;
};

type PresignInput = {
  method: "GET" | "PUT";
  url: URL; // the object URL, without a query
  region: string;
  accessKeyId: string;
  secretAccessKey: string;
  date: Date;
  expiresSecs: number;
  headers?: Record<string, string>; // signed besides host
};

type Presigned = { url: string; canonicalRequest: string; stringToSign: string; signature: string };

type PackUpload = {
  uploadUrl: string;
  publicUrl: string;
  objectKey: string;
  expiresAt: number; // Unix seconds
  headers: typeof PACK_UPLOAD_HEADERS;
};

const SHA256_HEX = /^[0-9a-f]{64}$/;
const BUCKET_NAME = /^[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]$/;
const REGION = /^[a-z0-9-]{1,32}$/;
const utf8 = new TextEncoder();

/** The bucket from `PACK_BUCKET_*` and `PACK_CDN_URL`, or null when any required one is unset. Throws on a bad value. */
function packBucketFromEnv(env: Record<string, string | undefined>): PackBucket | null {
  const get = (name: string) => env[name]?.trim() || undefined;
  const endpoint = get("PACK_BUCKET_ENDPOINT");
  const bucket = get("PACK_BUCKET_NAME");
  const accessKeyId = get("PACK_BUCKET_ACCESS_KEY_ID");
  const secretAccessKey = get("PACK_BUCKET_SECRET_ACCESS_KEY");
  const cdnUrl = get("PACK_CDN_URL");
  if (!endpoint || !bucket || !accessKeyId || !secretAccessKey || !cdnUrl) return null;
  const region = get("PACK_BUCKET_REGION") ?? "auto";
  const pathStyle = get("PACK_BUCKET_FORCE_PATH_STYLE") ?? "true";

  const endpointUrl = parseUrl(endpoint, "PACK_BUCKET_ENDPOINT", ["https:", "http:"]);
  if (endpointUrl.pathname !== "/") {
    throw new Error("PACK_BUCKET_ENDPOINT must be an origin, like https://storage.railway.app.");
  }
  parseUrl(cdnUrl, "PACK_CDN_URL", ["https:"]);
  if (!BUCKET_NAME.test(bucket) || bucket.includes("..")) throw new Error("PACK_BUCKET_NAME is not a valid bucket name.");
  if (!REGION.test(region)) throw new Error("PACK_BUCKET_REGION is not a valid region.");
  if (pathStyle !== "true" && pathStyle !== "false") throw new Error("PACK_BUCKET_FORCE_PATH_STYLE must be true or false.");
  return {
    endpoint: endpointUrl,
    bucket,
    region,
    accessKeyId,
    secretAccessKey,
    cdnUrl: cdnUrl.replace(/\/+$/, ""),
    forcePathStyle: pathStyle === "true",
  };
}

function parseUrl(raw: string, name: string, protocols: string[]): URL {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    throw new Error(`${name} is not a URL.`);
  }
  if (/[?#\\\s]/.test(raw)) throw new Error(`${name} cannot contain a query, fragment, backslash or whitespace.`);
  if (!protocols.includes(url.protocol) || url.username || url.password) {
    throw new Error(`${name} must be ${protocols.join(" or ")} with no credentials.`);
  }
  return url;
}

/** `packs/<sha256>.tar.gz`; anything but 64 lowercase hex digits is refused, so no key escapes `packs/`. */
function packObjectKey(archiveSha256: string): string {
  if (!SHA256_HEX.test(archiveSha256)) badRequest("archiveSha256 must be 64 lowercase hex digits.");
  return `packs/${archiveSha256}.tar.gz`;
}

/** A SigV4 query-string presigned URL with an unsigned payload. */
export async function presign(input: PresignInput): Promise<Presigned> {
  const amzDate = input.date.toISOString().replace(/[-:]/g, "").replace(/\.\d{3}/, "");
  const day = amzDate.slice(0, 8);
  const scope = `${day}/${input.region}/s3/aws4_request`;
  const headers = new Map<string, string>([["host", input.url.host]]);
  for (const [name, value] of Object.entries(input.headers ?? {})) headers.set(name.toLowerCase(), value.trim());
  const names = [...headers.keys()].sort();
  const signedHeaders = names.join(";");

  const query = [
    ["X-Amz-Algorithm", "AWS4-HMAC-SHA256"],
    ["X-Amz-Credential", `${input.accessKeyId}/${scope}`],
    ["X-Amz-Date", amzDate],
    ["X-Amz-Expires", String(input.expiresSecs)],
    ["X-Amz-SignedHeaders", signedHeaders],
  ]
    .map(([k, v]) => `${uriEncode(k)}=${uriEncode(v)}`)
    .sort()
    .join("&");
  const canonicalRequest = [
    input.method,
    input.url.pathname,
    query,
    names.map((n) => `${n}:${headers.get(n)}\n`).join(""),
    signedHeaders,
    "UNSIGNED-PAYLOAD",
  ].join("\n");
  const stringToSign = ["AWS4-HMAC-SHA256", amzDate, scope, await sha256Hex(canonicalRequest)].join("\n");

  let key: Uint8Array = utf8.encode(`AWS4${input.secretAccessKey}`);
  for (const part of [day, input.region, "s3", "aws4_request"]) key = await hmac(key, part);
  const signature = bytesToHex(await hmac(key, stringToSign));
  const url = `${input.url.origin}${input.url.pathname}?${query}&X-Amz-Signature=${signature}`;
  return { url, canonicalRequest, stringToSign, signature };
}

/** A 5-minute PUT URL for one archive, and the CDN URL phones will fetch it from. */
export async function presignPackUpload(
  { archiveSha256, archiveBytes }: { archiveSha256: string; archiveBytes: number },
  date: Date,
  env: Record<string, string | undefined> = process.env,
): Promise<PackUpload | null> {
  const objectKey = packObjectKey(archiveSha256);
  packInteger(archiveBytes, "archiveBytes", 1, MAX_PACK_ARCHIVE_BYTES);
  const bucket = packBucketFromEnv(env);
  if (!bucket) return null;

  // Both path components are restricted to unreserved URI characters.
  const { protocol, host } = bucket.endpoint;
  const base = bucket.forcePathStyle ? `${host}/${bucket.bucket}` : `${bucket.bucket}.${host}`;
  const { url } = await presign({
    method: "PUT",
    url: new URL(`${protocol}//${base}/${objectKey}`),
    region: bucket.region,
    accessKeyId: bucket.accessKeyId,
    secretAccessKey: bucket.secretAccessKey,
    date,
    expiresSecs: PACK_UPLOAD_EXPIRES_SECS,
    headers: PACK_UPLOAD_HEADERS,
  });
  return {
    uploadUrl: url,
    publicUrl: `${bucket.cdnUrl}/${objectKey}`,
    objectKey,
    expiresAt: Math.floor(date.getTime() / 1000) + PACK_UPLOAD_EXPIRES_SECS,
    headers: PACK_UPLOAD_HEADERS,
  };
}

/** A 60-second GET URL for streaming an archive out of a private Railway Bucket. */
export async function presignPackDownload(
  archiveSha256: string,
  date: Date,
  env: Record<string, string | undefined> = process.env,
): Promise<string | null> {
  const objectKey = packObjectKey(archiveSha256);
  const bucket = packBucketFromEnv(env);
  if (!bucket) return null;
  const { protocol, host } = bucket.endpoint;
  const base = bucket.forcePathStyle ? `${host}/${bucket.bucket}` : `${bucket.bucket}.${host}`;
  const { url } = await presign({
    method: "GET",
    url: new URL(`${protocol}//${base}/${objectKey}`),
    region: bucket.region,
    accessKeyId: bucket.accessKeyId,
    secretAccessKey: bucket.secretAccessKey,
    date,
    expiresSecs: 60,
  });
  return url;
}

async function hmac(key: Uint8Array, data: string): Promise<Uint8Array> {
  const k = await crypto.subtle.importKey("raw", new Uint8Array(key), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return new Uint8Array(await crypto.subtle.sign("HMAC", k, utf8.encode(data)));
}

/** RFC 3986 encoding, as SigV4 wants: everything but unreserved characters. */
function uriEncode(s: string): string {
  return encodeURIComponent(s).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`);
}
