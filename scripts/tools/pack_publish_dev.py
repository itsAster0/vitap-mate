#!/usr/bin/env python3
"""Build the script pack from scripts/ and publish it on the dev channel through Convex.

Convex signs it with PACK_DEV_SIGNING_KEY, uploads it to the pack bucket and makes it live
(`admin:publishDevPack`), on the deployment `bunx convex` in backend/ points at. The version
in scripts/pack.toml is raised above both the local and live dev versions on every publish.
"""

import argparse
import base64
import json
import re
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
import pack_build

BACKEND = pack_build.SCRIPTS.parent / "backend"


def convex(*args: str) -> str:
    done = subprocess.run(["bunx", "convex", "run", *args], cwd=BACKEND, capture_output=True, text=True)
    if done.returncode != 0:
        sys.exit(done.stderr.strip() or done.stdout.strip())
    return done.stdout


def live_dev_version() -> int:
    # `convex run` prints JS object notation for objects, so query the integer directly.
    query = (
        'const row = await ctx.db.query("clientConfig")'
        '.withIndex("by_key", (q) => q.eq("key", "default")).unique();'
        "return row?.scriptPacks?.dev?.version ?? 0;"
    )
    return int(convex("--inline-query", query).strip())


def build_for_dev(root: Path, live: int) -> pack_build.Pack:
    original = pack_build.build(root)
    raw = original.files["pack.toml"]
    local = original.toml.version
    version = max(local, live) + 1
    if version > 0xFFFF_FFFF:
        raise pack_build.PackError("pack version is already at the maximum")
    # Replace only the root value, preserving comments, spacing and line endings.
    updated = re.sub(
        rb"(?m)^([ \t]*version[ \t]*=[ \t]*)[0-9]+",
        rb"\g<1>" + str(version).encode(), raw, count=1,
    )
    if pack_build.parse_toml(updated.decode()).version != version:
        raise pack_build.PackError("could not update scripts/pack.toml")
    (root / "pack.toml").write_bytes(updated)
    print(f"Updated scripts/pack.toml from v{local} to v{version}", file=sys.stderr)
    pack = pack_build.build(root)
    pack_build.verify(pack)
    return pack


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--rollout-pct", type=int, default=100, help="0 to 100 (default 100)")
    parser.add_argument("--notes", help="what changed, for the dashboard's history")
    args = parser.parse_args()
    if not 0 <= args.rollout_pct <= 100:
        parser.error("--rollout-pct must be between 0 and 100")
    try:
        pack = build_for_dev(pack_build.SCRIPTS, live_dev_version())
    except (OSError, pack_build.PackError) as error:
        parser.error(str(error))
    toml = pack.toml
    request = {
        "archiveB64": base64.b64encode(pack.archive).decode(),
        "packId": toml.id,
        "version": toml.version,
        "api": toml.api,
        "minEngine": toml.min_engine,
        "rolloutPct": args.rollout_pct,
        "notes": args.notes,
    }
    print(f"Publishing dev v{toml.version} ({len(pack.archive)} bytes) at {args.rollout_pct}%", file=sys.stderr)
    print(convex("admin:publishDevPack", json.dumps(request)).strip())
    return 0


if __name__ == "__main__":
    sys.exit(main())
