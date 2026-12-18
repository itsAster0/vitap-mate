#!/usr/bin/env python3
"""Build the script pack: scripts/ as one deterministic ustar + gzip archive, and its manifest.

The archive is what `rust/vmate-core/src/pack/archive.rs` writes and reads: pack.toml and every
.luau but *.d.luau and tools/, sorted by path, with no times, owners or other metadata. The same
scripts and zlib give the same bytes.

Prints the archive's SHA-256 and size, then the unsigned manifest (`PackManifest` in
`rust/vmate-domain/src/pack_state.rs`). A signature covers the manifest's exact bytes, so sign the
file --manifest-out writes, unchanged.

  scripts/tools/pack_build.py [--out build/pack.tar.gz] [--manifest-out build/manifest.json]
  scripts/tools/pack_build.py --verify    # also read the archive back, as the app does
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import struct
import sys
import tarfile
import zlib
from pathlib import Path
from typing import NamedTuple

SCRIPTS = Path(__file__).resolve().parent.parent
DEFAULT_OUT = SCRIPTS.parent / "build/pack.tar.gz"

BLOCK = 512
# As `pack_state.rs` has them.
MAX_ARCHIVE_BYTES = 4 * 1024 * 1024
MAX_ARCHIVE_FILES = 256
MAX_ARCHIVE_FILE_BYTES = 256 * 1024
MANIFEST_SCHEMA = 1

# The gzip header flate2 writes: no name, no time, unknown OS.
GZIP_HEADER = bytes([0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 0xFF])


class PackError(Exception):
    """The app would refuse this pack."""


class PackToml(NamedTuple):
    id: str
    version: int
    api: int
    min_engine: int
    entries: dict[str, str]


class Pack(NamedTuple):
    toml: PackToml
    files: dict[str, bytes]
    archive: bytes

    @property
    def sha256(self) -> str:
        return hashlib.sha256(self.archive).hexdigest()


def check_path(path: str) -> None:
    if (
        re.search(r"[\\:\x00-\x1f\x7f-\x9f]", path)
        or ".." in path
        or any(part in ("", ".") for part in path.split("/"))
    ):
        raise PackError(f"{path!r}: not a pack path")


def check_source(path: str, data: bytes) -> None:
    """As `check_source` in `rust/vmate-script/src/sandbox.rs`: text, never bytecode."""
    if (data and (data[0] < 0x09 or data[0] == 0x1B)) or 0 in data:
        raise PackError(f"{path}: bytecode, or a NUL byte")
    try:
        data.decode()
    except UnicodeDecodeError as error:
        raise PackError(f"{path}: not UTF-8 ({error})") from error


def collect(root: Path) -> dict[str, bytes]:
    files: dict[str, bytes] = {}
    for folder, folders, names in os.walk(root):
        if Path(folder) == root and "tools" in folders:
            folders.remove("tools")
        for name in names:
            file = Path(folder, name)
            path = file.relative_to(root).as_posix()
            wanted = path == "pack.toml" or (
                name.endswith(".luau") and not name.endswith(".d.luau")
            )
            if wanted and not file.is_symlink():
                files[path] = file.read_bytes()
    # By UTF-8 bytes, as Rust's BTreeMap<String, _> sorts them.
    return dict(sorted(files.items(), key=lambda item: item[0].encode()))


def header(path: str, size: int) -> bytes:
    check_path(path)
    prefix, name = b"", path.encode()
    if len(name) > 100:
        whole = name
        splits = [i for i, byte in enumerate(whole) if byte == ord("/")]
        at = next(
            (i for i in reversed(splits) if i <= 155 and len(whole) - i - 1 <= 100),
            None,
        )
        if at is None:
            raise PackError(f"{path}: too long for ustar")
        prefix, name = whole[:at], whole[at + 1 :]
    block = struct.pack(
        "100s8s8s8s12s12s8s1s100s8s32s32s8s8s155s12x",
        name,
        b"0000644",
        b"0000000",
        b"0000000",
        b"%011o" % size,
        b"00000000000",
        b" " * 8,
        b"0",
        b"",
        b"ustar\x0000",
        b"",
        b"",
        b"0000000",
        b"0000000",
        prefix,
    )
    return block[:148] + b"%06o\0 " % sum(block) + block[156:]


def encode(files: dict[str, bytes]) -> bytes:
    if len(files) > MAX_ARCHIVE_FILES:
        raise PackError(f"{len(files)} files; at most {MAX_ARCHIVE_FILES}")
    tar = bytearray()
    for path, data in files.items():
        if len(data) > MAX_ARCHIVE_FILE_BYTES:
            raise PackError(
                f"{path}: {len(data)} bytes; at most {MAX_ARCHIVE_FILE_BYTES}"
            )
        tar += header(path, len(data)) + data + bytes(-len(data) % BLOCK)
    tar += bytes(2 * BLOCK)
    if len(tar) > MAX_ARCHIVE_BYTES:
        raise PackError(f"{len(tar)} bytes unpacked; at most {MAX_ARCHIVE_BYTES}")
    deflate = zlib.compressobj(6, zlib.DEFLATED, -zlib.MAX_WBITS)
    body = deflate.compress(tar) + deflate.flush()
    archive = GZIP_HEADER + body + struct.pack("<II", zlib.crc32(tar), len(tar))
    if len(archive) > MAX_ARCHIVE_BYTES:
        raise PackError(f"{len(archive)} bytes packed; at most {MAX_ARCHIVE_BYTES}")
    return archive


def decode(archive: bytes) -> dict[str, bytes]:
    """The files of an archive, refused unless every header is exactly what `header` writes."""
    if len(archive) > MAX_ARCHIVE_BYTES:
        raise PackError("the archive is over the size limit")
    gunzip = zlib.decompressobj(16 + zlib.MAX_WBITS)
    tar = gunzip.decompress(archive, MAX_ARCHIVE_BYTES + 1)
    if len(tar) > MAX_ARCHIVE_BYTES:
        raise PackError("the archive unpacks over the size limit")
    if not gunzip.eof or gunzip.unused_data or len(tar) % BLOCK:
        raise PackError("not one whole gzip member")
    files: dict[str, bytes] = {}
    at = 0
    while any(block := tar[at : at + BLOCK]):
        name, prefix = (
            block[a:b].rstrip(b"\0").decode() for a, b in ((0, 100), (345, 500))
        )
        path = f"{prefix}/{name}" if prefix else name
        size = int(block[124:135], 8)
        end = at + BLOCK + size
        if block != header(path, size) or path in files:
            raise PackError(f"{path}: bad header")
        if size > MAX_ARCHIVE_FILE_BYTES or len(files) >= MAX_ARCHIVE_FILES:
            raise PackError(f"{path}: over the file limits")
        files[path] = tar[at + BLOCK : end]
        at = end + -size % BLOCK
        if any(tar[end:at]):
            raise PackError(f"{path}: bytes after its end")
    if len(tar) - at < 2 * BLOCK or any(tar[at:]):
        raise PackError("no end of archive")
    return files


def parse_toml(raw: str) -> PackToml:
    """The little TOML `parse_pack_toml` takes. Python's own parser would pass files the app refuses."""
    sections: dict[str, dict[str, str]] = {"": {}}
    section = ""
    for number, full in enumerate(raw.splitlines(), 1):
        line = full.split("#", 1)[0].strip()
        if not line:
            continue
        if line in ("[capabilities]", "[entries]") and line not in sections:
            section = line
            sections[section] = {}
            continue
        key, equals, value = (part.strip() for part in line.partition("="))
        kind = {
            "": r'"[^"\\]+"|0|[1-9][0-9]*',
            "[capabilities]": "true|false",
            "[entries]": r'"[^"\\]+"',
        }
        if (
            not equals
            or not re.fullmatch(r"[A-Za-z0-9_-]+", key)
            or not re.fullmatch(kind[section], value)
            or key in sections[section]
        ):
            raise PackError(f"pack.toml:{number}: {full.strip()!r} is not allowed here")
        sections[section][key] = value
    root = sections[""]
    if set(root) != {"id", "version", "api", "min_engine"} or not root["id"].startswith(
        '"'
    ):
        raise PackError(
            "pack.toml: needs id, version, api and min_engine, and nothing else"
        )
    numbers = [root[key] for key in ("version", "api", "min_engine")]
    if any(value.startswith('"') or int(value) > 0xFFFF_FFFF for value in numbers):
        raise PackError("pack.toml: version, api and min_engine are whole numbers")
    entries = {
        key: value.strip('"') for key, value in sections.get("[entries]", {}).items()
    }
    return PackToml(root["id"].strip('"'), *map(int, numbers), entries)


def build(root: Path = SCRIPTS, version: int | None = None) -> Pack:
    """`version` replaces pack.toml's, as an OTA must be newer than the app's own pack."""
    files = collect(root)
    if "pack.toml" not in files:
        raise PackError(f"no pack.toml in {root}")
    if version is not None:
        text, count = re.subn(r"(?m)^version = [0-9]+$", f"version = {version}", files["pack.toml"].decode())
        if count != 1:
            raise PackError("pack.toml: no single version line to replace")
        files["pack.toml"] = text.encode()
    for path, data in files.items():
        check_source(path, data)
    toml = parse_toml(files["pack.toml"].decode())
    for key, path in toml.entries.items():
        if path not in files or not path.endswith(".luau"):
            raise PackError(f"pack.toml: {key} names {path}, which is not in the pack")
    return Pack(toml, files, encode(files))


def verify(pack: Pack) -> None:
    if decode(pack.archive) != pack.files:
        raise PackError("the archive does not read back as the files it was made from")
    # A second reader, since `decode` shares `header` with the writer.
    with tarfile.open(fileobj=io.BytesIO(pack.archive), mode="r:gz") as tar:
        if [(entry.name, entry.size) for entry in tar] != [
            (p, len(d)) for p, d in pack.files.items()
        ]:
            raise PackError("tar reads the archive differently")


def manifest(
    pack: Pack,
    key_id: str = "unsigned",
    published_at: int = 0,
    max_engine: int | None = None,
) -> str:
    """Compact JSON in the order of `PackManifest`'s fields."""
    fields = {
        "schema": MANIFEST_SCHEMA,
        "packId": pack.toml.id,
        "version": pack.toml.version,
        "api": pack.toml.api,
        "minEngine": pack.toml.min_engine,
        "maxEngine": max_engine,
        "archiveSha256": pack.sha256,
        "archiveBytes": len(pack.archive),
        "keyId": key_id,
        "publishedAt": published_at,
    }
    return json.dumps(fields, separators=(",", ":"), ensure_ascii=False)


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=DEFAULT_OUT,
        help="the archive (default: build/pack.tar.gz)",
    )
    parser.add_argument(
        "--manifest-out", type=Path, help="also write the unsigned manifest here"
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="read the archive back and check its limits",
    )
    parser.add_argument(
        "--key-id", default="unsigned", help="the key that will sign it"
    )
    parser.add_argument(
        "--published-at", type=int, default=0, metavar="MS", help="unix ms (default: 0)"
    )
    parser.add_argument(
        "--max-engine", type=int, help="the last engine it runs on (default: any)"
    )
    args = parser.parse_args()

    try:
        pack = build()
        if args.verify:
            verify(pack)
    except PackError as error:
        print(f"pack_build: {error}", file=sys.stderr)
        return 1
    text = manifest(pack, args.key_id, args.published_at, args.max_engine)
    outputs = [(args.out, pack.archive)]
    if args.manifest_out:
        outputs.append((args.manifest_out, text.encode()))
    for path, data in outputs:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    checked = ", verified" if args.verify else ""
    print(f"{args.out} ({len(pack.files)} files{checked})")
    print(f"sha256 {pack.sha256}")
    print(f"bytes  {len(pack.archive)}")
    print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
