#!/usr/bin/env python3
"""Upload a script pack and print the Publish pack JSON bundle.

Build from scripts/ in memory, or supply --archive and --manifest together.
Sign the exact manifest bytes externally and pass the Ed25519 signature via
--signature-b64. The S3 upload uses PACK_BUCKET_* and PACK_CDN_URL (backend/API.md).
Use --dry-run to preview the bundle without credentials, a signature or network.
"""

import argparse
import hashlib
import hmac
import json
import os
import re
import sys
from datetime import datetime, timezone
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import quote, urlencode, urlsplit
from urllib.request import Request, urlopen

# Apple's system Python 3.9 cannot evaluate pack_build's PEP 604 annotations.
if __name__ == "__main__" and sys.version_info < (3, 10):
    import shutil

    for minor in range(15, 9, -1):
        python = shutil.which(f"python3.{minor}")
        if python:
            os.execv(python, [python, "-B", *sys.argv])
    sys.exit("pack_upload requires Python 3.10 or later")

sys.dont_write_bytecode = True
import pack_build

HEADERS = {"Content-Type": "application/gzip", "Cache-Control": "public, max-age=60"}
CHANNELS = ("stable", "preview", "dev")


def presign(host, path, region, access_key, secret, now):
    stamp = now.strftime("%Y%m%dT%H%M%SZ")
    scope = (stamp[:8], region, "s3", "aws4_request")
    credential = "/".join(scope)
    headers = {name.lower(): value for name, value in HEADERS.items()}
    headers["host"] = host
    signed = ";".join(sorted(headers))
    query = urlencode({
        "X-Amz-Algorithm": "AWS4-HMAC-SHA256",
        "X-Amz-Credential": f"{access_key}/{credential}",
        "X-Amz-Date": stamp,
        "X-Amz-Expires": 300,
        "X-Amz-SignedHeaders": signed,
    }, quote_via=quote)
    canonical = "\n".join([
        "PUT", path, query,
        "".join(f"{name}:{headers[name]}\n" for name in sorted(headers)),
        signed, "UNSIGNED-PAYLOAD",
    ])
    digest = hashlib.sha256(canonical.encode()).hexdigest()
    message = f"AWS4-HMAC-SHA256\n{stamp}\n{credential}\n{digest}"
    key = ("AWS4" + secret).encode()
    for part in scope:
        key = hmac.digest(key, part.encode(), "sha256")
    signature = hmac.digest(key, message.encode(), "sha256").hex()
    return f"{query}&X-Amz-Signature={signature}"


def upload(archive, sha, dry_run):
    def setting(name, preview):
        value = os.getenv(name, "").strip()
        if not value and not dry_run:
            raise ValueError(f"Set {name} or use --dry-run")
        return value or preview

    endpoint = setting("PACK_BUCKET_ENDPOINT", "https://storage.example.invalid")
    bucket = setting("PACK_BUCKET_NAME", "vmate-packs")
    access = setting("PACK_BUCKET_ACCESS_KEY_ID", "preview")
    secret = setting("PACK_BUCKET_SECRET_ACCESS_KEY", "preview")
    cdn = setting("PACK_CDN_URL", "https://packs.example.invalid").rstrip("/")
    region = os.getenv("PACK_BUCKET_REGION", "").strip() or "auto"
    style = os.getenv("PACK_BUCKET_FORCE_PATH_STYLE", "").strip() or "true"
    for name, value in [("PACK_BUCKET_ENDPOINT", endpoint), ("PACK_CDN_URL", cdn)]:
        url = urlsplit(value)
        schemes = ("https", "http") if name == "PACK_BUCKET_ENDPOINT" else ("https",)
        if (
            url.scheme not in schemes or not url.hostname or url.username is not None
            or url.port == 0 or re.search(r"[?#\\\s]", value)
        ):
            raise ValueError(f"Invalid {name}")
    origin = urlsplit(endpoint)
    if origin.path not in ("", "/"):
        raise ValueError("PACK_BUCKET_ENDPOINT must be an origin")
    if not re.fullmatch(r"[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]", bucket) or ".." in bucket:
        raise ValueError("Invalid PACK_BUCKET_NAME")
    if not re.fullmatch(r"[a-z0-9-]{1,32}", region):
        raise ValueError("Invalid PACK_BUCKET_REGION")
    if style not in ("true", "false"):
        raise ValueError("PACK_BUCKET_FORCE_PATH_STYLE must be true or false")

    key = f"packs/{sha}.tar.gz"
    host = origin.netloc.lower()
    if style == "true":
        path = f"/{bucket}/{key}"
    else:
        host = f"{bucket}.{host}"
        path = f"/{key}"
    query = presign(host, path, region, access, secret, datetime.now(timezone.utc))
    if dry_run:
        print("Dry run. No archive uploaded.", file=sys.stderr)
    else:
        request = Request(f"{origin.scheme}://{host}{path}?{query}", archive, HEADERS, method="PUT")
        with urlopen(request, timeout=60) as response:
            if not 200 <= response.status < 300:
                raise ValueError(f"Upload failed (HTTP {response.status})")
    return f"{cdn}/{key}"


def bundle(args):
    if args.archive:
        with args.archive.open("rb") as source:
            archive = source.read(pack_build.MAX_ARCHIVE_BYTES + 1)
        if not 1 <= len(archive) <= pack_build.MAX_ARCHIVE_BYTES:
            raise ValueError("Archive must be between 1 byte and 4 MiB")
        # Text-mode I/O could change signed CRLF line endings.
        with args.manifest.open("rb") as source:
            text = source.read(16 * 1024 + 1).decode("utf-8")
    else:
        pack = pack_build.build()
        archive = pack.archive
        text = pack_build.manifest(pack, args.key_id, args.published_at, args.max_engine)
    if len(text.encode()) > 16 * 1024:
        raise ValueError("Manifest exceeds 16 KiB")
    sha = hashlib.sha256(archive).hexdigest()
    manifest = json.loads(text)
    if not isinstance(manifest, dict) or type(manifest.get("schema")) is not int or manifest["schema"] not in (1, 2):
        raise ValueError("Expected a schema 1 or 2 manifest")
    if manifest.get("archiveSha256") != sha or manifest.get("archiveBytes") != len(archive):
        raise ValueError("Manifest archiveSha256 or archiveBytes does not match the archive")
    channel = args.channel or manifest.get("channel", "stable")
    channel_bound = "channel" in manifest or manifest["schema"] == 2
    if channel not in CHANNELS or (channel_bound and manifest.get("channel") != channel):
        raise ValueError("Invalid or mismatched manifest channel")
    for field in ("version", "api", "minEngine"):
        number = manifest.get(field)
        if type(number) is not int or not (1 if field == "version" else 0) <= number <= 0xFFFFFFFF:
            raise ValueError(f"Invalid manifest {field}")
    if args.archive:
        raw = pack_build.decode(archive).get("pack.toml", b"")
        if pack_build.parse_toml(raw.decode()).version != manifest["version"]:
            raise ValueError("Manifest version does not match the archived pack.toml")
    published_at = manifest.get("publishedAt")
    if (
        not isinstance(manifest.get("packId"), str) or not isinstance(manifest.get("keyId"), str)
        or type(published_at) is not int or abs(published_at) >= 2**53
    ):
        raise ValueError("Invalid manifest packId, keyId or publishedAt")
    if manifest.get("maxEngine") is not None and (
        type(manifest["maxEngine"]) is not int or not manifest["minEngine"] <= manifest["maxEngine"] <= 0xFFFFFFFF
    ):
        raise ValueError("Invalid manifest maxEngine")
    content = manifest.get("contentSha256")
    if content is not None and (not isinstance(content, str) or not re.fullmatch(r"[0-9a-f]{64}", content)):
        raise ValueError("Invalid manifest contentSha256")
    return {
        "url": upload(archive, sha, args.dry_run),
        "archiveSha256": sha,
        "archiveBytes": len(archive),
        "manifestJson": text,
        "signatureB64": args.signature_b64,
        "channel": channel,
        "version": manifest["version"],
        "api": manifest["api"],
        "minEngine": manifest["minEngine"],
        "rolloutPct": args.rollout_pct,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--archive", type=Path, help="existing pack.tar.gz")
    parser.add_argument("--manifest", type=Path, help="exact signed manifest.json")
    parser.add_argument("--signature-b64", default="", help="base64 Ed25519 signature (required for upload)")
    parser.add_argument("--channel", choices=CHANNELS, help="defaults to the manifest channel or stable")
    parser.add_argument("--rollout-pct", type=int, default=0, help="0 to 100 (default 0)")
    parser.add_argument("--dry-run", action="store_true", help="sign the PUT locally and skip the upload")
    build = parser.add_argument_group("building from scripts/")
    build.add_argument("--key-id", default="unsigned", help="same as pack_build.py")
    build.add_argument("--published-at", type=int, default=0, metavar="MS", help="Unix milliseconds (default 0)")
    build.add_argument("--max-engine", type=int, help="highest compatible engine")
    args = parser.parse_args()
    if bool(args.archive) != bool(args.manifest):
        parser.error("supply --archive and --manifest together")
    if not 0 <= args.rollout_pct <= 100:
        parser.error("--rollout-pct must be between 0 and 100")
    if (args.signature_b64 or not args.dry_run) and not re.fullmatch(
        r"[A-Za-z0-9+/]{85}[AQgw]==", args.signature_b64
    ):
        parser.error("supply a 64-byte Ed25519 signature as --signature-b64")
    try:
        print(json.dumps(bundle(args), indent=2))
    except HTTPError as error:
        parser.error(f"Upload failed (HTTP {error.code})")
    except (OSError, ValueError, pack_build.PackError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
