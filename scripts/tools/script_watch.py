#!/usr/bin/env python3
"""Rebuild the script pack on every save and push it to a debug app's packs/dev_override/.

Watches .luau files and pack.toml under scripts/. A burst of saves builds once, within 150 ms of the
last one. Only debug builds can be written to (`run-as`), and only they may load an unsigned pack.

Without --serial or ANDROID_SERIAL it uses the one running emulator. A phone has to be named.

  scripts/tools/script_watch.py [--serial emulator-5554]
  scripts/tools/script_watch.py --once       # push now, then stop
  scripts/tools/script_watch.py --no-push    # only check that each save still builds
"""

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

# No __pycache__ under scripts/: cargo rebuilds vmate-core when anything there changes.
sys.dont_write_bytecode = True
import pack_build

PACKAGE = "com.vitap_pal.app"
OVERRIDE = "files/packs/dev_override"
STAGING = "/data/local/tmp/vitapmate-dev-pack"
POLL_S = 0.03
DEBOUNCE_S = 0.06

Snapshot = dict[str, tuple[int, int]]


def snapshot(root: Path) -> Snapshot:
    found: Snapshot = {}
    for folder, folders, names in os.walk(root):
        folders[:] = [name for name in folders if name != "tools"]
        for name in names:
            if name == "pack.toml" or name.endswith(".luau"):
                file = os.path.join(folder, name)
                try:
                    stat = os.stat(file)
                except FileNotFoundError:
                    continue  # An editor replacing the file: the next poll sees it.
                found[os.path.relpath(file, root)] = (stat.st_mtime_ns, stat.st_size)
    return found


def settle(root: Path, seen: Snapshot) -> Snapshot:
    """Waits for a change from `seen`, then for DEBOUNCE_S without another."""
    while (now := snapshot(root)) == seen:
        time.sleep(POLL_S)
    quiet_at = time.monotonic() + DEBOUNCE_S
    while time.monotonic() < quiet_at:
        time.sleep(POLL_S / 3)
        if (later := snapshot(root)) != now:
            now, quiet_at = later, time.monotonic() + DEBOUNCE_S
    return now


def find_adb() -> str:
    sdk = os.environ.get("ANDROID_HOME") or Path.home() / "Library/Android/sdk"
    adb = Path(sdk, "platform-tools/adb")
    found = str(adb) if adb.exists() else shutil.which("adb")
    if not found:
        raise SystemExit("script_watch: no adb (set ANDROID_HOME)")
    return found


def adb(*args: str) -> str:
    done = subprocess.run(args, check=False, capture_output=True, text=True, timeout=30)
    if done.returncode:
        raise OSError(
            (done.stderr or done.stdout).strip() or f"adb exited with {done.returncode}"
        )
    return done.stdout


def pick_device(tool: str, asked: str | None) -> str:
    if asked:
        return asked
    rows = [line.split() for line in adb(tool, "devices").splitlines()[1:]]
    ready = [row[0] for row in rows if row[1:] == ["device"]]
    emulators = [serial for serial in ready if serial.startswith("emulator-")]
    if len(emulators) == 1:
        return emulators[0]
    raise SystemExit(
        f"script_watch: name a device with --serial or ANDROID_SERIAL (connected: {', '.join(ready) or 'none'})"
    )


def push(device: list[str], package: str, pack: pack_build.Pack) -> None:
    files = {
        "pack.tar.gz": pack.archive,
        "manifest.json": pack_build.manifest(pack).encode(),
    }
    with tempfile.TemporaryDirectory() as folder:
        for name, data in files.items():
            Path(folder, name).write_bytes(data)
        adb(*device, "shell", f"mkdir -p {STAGING}")
        adb(
            *device, "push", *(str(Path(folder, name)) for name in files), f"{STAGING}/"
        )
    # The app's folder is only writable as the app, so adb's copy is piped in. Each file is renamed
    # into place whole, the manifest last: its SHA-256 says which archive it goes with.
    steps = [f"run-as {package} mkdir -p {OVERRIDE}"]
    for name in files:
        to = f"{OVERRIDE}/{name}"
        steps.append(
            f"run-as {package} sh -c 'cat > {to}.tmp && mv {to}.tmp {to}' < {STAGING}/{name}"
        )
    adb(*device, "shell", " && ".join(steps))


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--serial",
        default=os.environ.get("ANDROID_SERIAL"),
        help="the device (default: $ANDROID_SERIAL)",
    )
    parser.add_argument(
        "--package", default=PACKAGE, help=f"the debug app (default: {PACKAGE})"
    )
    parser.add_argument(
        "--once", action="store_true", help="build and push once, then stop"
    )
    parser.add_argument("--no-push", action="store_true", help="build without a device")
    args = parser.parse_args()

    device: list[str] = []
    if not args.no_push:
        tool = find_adb()
        device = [tool, "-s", pick_device(tool, args.serial)]
    root = pack_build.SCRIPTS
    print(
        f"watching {root}" + (f" for {args.package} on {device[2]}" if device else ""),
        flush=True,
    )

    sent = ""
    while True:
        seen = snapshot(root)
        started = time.monotonic()
        ok = False
        try:
            pack = pack_build.build(root)
            pack_build.verify(pack)
            built = (time.monotonic() - started) * 1000
            line = f"{pack.sha256[:12]}  {len(pack.files)} files  {len(pack.archive)} bytes  built in {built:.0f} ms"
            if pack.sha256 == sent:
                line += ", unchanged"
            elif device:
                push(device, args.package, pack)
                line += (
                    f", pushed in {(time.monotonic() - started) * 1000 - built:.0f} ms"
                )
            sent = pack.sha256
            ok = True
        except (pack_build.PackError, OSError, subprocess.TimeoutExpired) as error:
            # Half a save or an unplugged phone: say so, and try again on the next save.
            line = f"not pushed: {error}" if device else f"not built: {error}"
        print(f"{time.strftime('%H:%M:%S')}  {line}", flush=True)
        if args.once:
            return 0 if ok else 1
        settle(root, seen)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        pass
