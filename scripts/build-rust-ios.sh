#!/usr/bin/env bash
# Builds rust/apple/VmateFfi.xcframework (static libvmate_ffi.a, vmate-ffi.h, module VmateFfi)
# for the Apple-silicon simulator.
#   --device         also build the iPhone slice (aarch64-apple-ios)
#   --device-only    build only the iPhone slice (aarch64-apple-ios)
#   --skip-bindings  keep rust/target/boltffi as it is (only when the FFI surface hasn't changed)
set -euo pipefail

sim=true
device=false
bindings=true
for arg in "$@"; do
  case "$arg" in
    --device) device=true ;;
    --device-only) sim=false; device=true ;;
    --skip-bindings) bindings=false ;;
    *) echo "usage: $0 [--device | --device-only] [--skip-bindings]" >&2; exit 2 ;;
  esac
done

cd "$(dirname "$0")/../rust"
targets=()
if $sim; then targets+=(aarch64-apple-ios-sim); fi
if $device; then targets+=(aarch64-apple-ios); fi

if $bindings; then boltffi generate kotlin --deny-skipped; fi
header=target/boltffi/kotlin/jni/vmate-ffi.h
[ -f "$header" ] || { echo "no rust/$header: run without --skip-bindings" >&2; exit 1; }

# As on Android: derived Debug fields stay out of the logs.
export CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUSTFLAGS="-Zfmt-debug=shallow"
export CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS="-Zfmt-debug=shallow"
# The oldest iOS in apple/Package.swift, for Rust and ring's C alike.
export IPHONEOS_DEPLOYMENT_TARGET=14.0

rustup target add "${targets[@]}"
headers="$(mktemp -d)"
trap 'rm -rf "$headers"' EXIT
cp "$header" apple/include/module.modulemap "$headers/"

args=()
for target in "${targets[@]}"; do
  # Simulator builds only back dev runs and unit tests: skip full LTO there unless the caller
  # already configured CARGO_PROFILE_RELEASE_LTO, keeping the device slice fully size-optimized.
  if [ "$target" = "aarch64-apple-ios-sim" ] && [ -z "${CARGO_PROFILE_RELEASE_LTO+x}" ]; then
    CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
      cargo build -p vmate-ffi --release --target "$target"
  else
    cargo build -p vmate-ffi --release --target "$target"
  fi
  args+=(-library "target/$target/release/libvmate_ffi.a" -headers "$headers")
done

out=apple/VmateFfi.xcframework
rm -rf "$out"
xcodebuild -create-xcframework "${args[@]}" -output "$out"

# The Kotlin toolchain doesn't detect changes inside the local SwiftPM xcframework,
# so drop cached SwiftPM/cinterop and iOS app build outputs.
rm -rf \
  ../build/tasks/_core_swiftPMImport* \
  ../build/tasks/_core_cinteropIos* \
  ../build/tasks/_iosApp_buildIosApp* \
  ../build/incremental.state/_core_cinteropIos* \
  ../build/incremental.state/*swiftPMImport*
