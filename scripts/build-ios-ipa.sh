#!/usr/bin/env bash
# Builds an unsigned Release iOS IPA (arm64, iphoneos) at build/vitapmate-release.ipa
# for sideloading via AltStore, SideStore, Sideloadly, or TrollStore.
#   SKIP_RUST=1          reuse existing rust/apple/VmateFfi.xcframework + bindings
#   VMATE_SERVER_URL=... compile-time default server URL (passed through to rust-ios)
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "$(uname -s)" != "Darwin" ]; then
  echo "build-ios-ipa.sh requires macOS with Xcode" >&2
  exit 1
fi

version=$(sed -n 's/^ *versionName: *"\(.*\)".*/\1/p' app/module.yaml)
code=$(sed -n 's/^ *versionCode: *\([0-9]*\).*/\1/p' app/module.yaml)
[ -n "$version" ] && [ -n "$code" ] || { echo "missing versionName or versionCode in app/module.yaml" >&2; exit 1; }

if [ "${SKIP_RUST:-0}" != "1" ]; then
  mise run rust-ios
fi

[ -d rust/apple/VmateFfi.xcframework/ios-arm64 ] || {
  echo "rust/apple/VmateFfi.xcframework is missing the ios-arm64 slice (run \`mise run rust-ios\`)" >&2
  exit 1
}

derived="$PWD/build/ios-release/derivedData"
rm -rf "$PWD/build/ios-release"

# Kotlin Toolchain 0.13.0 hardcodes -Xmx3G for konanc, which OOMs during Release
# devirtualization/LTO. Passing _JAVA_OPTIONS as an xcodebuild build setting exports
# it into the "Build Kotlin" script phase and overrides -Xmx3G.
xcodebuild \
  -project iosApp/module.xcodeproj \
  -scheme app \
  -configuration Release \
  -sdk iphoneos \
  -destination 'generic/platform=iOS' \
  -derivedDataPath "$derived" \
  MARKETING_VERSION="$version" \
  CURRENT_PROJECT_VERSION="$code" \
  CODE_SIGNING_ALLOWED=NO \
  CODE_SIGNING_REQUIRED=NO \
  CODE_SIGN_IDENTITY="" \
  DEVELOPMENT_TEAM="" \
  _JAVA_OPTIONS="${IOS_KONAN_JAVA_OPTIONS:--Xmx5G}" \
  build

app="$derived/Build/Products/Release-iphoneos/VitapMate.app"
[ -d "$app" ] || { echo "missing $app after xcodebuild" >&2; exit 1; }

bin="$app/VitapMate"
file "$bin" | grep -q 'Mach-O 64-bit executable arm64' || {
  echo "unexpected binary format for $bin: $(file "$bin")" >&2
  exit 1
}

actual_version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Info.plist")
actual_code=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$app/Info.plist")
[ "$actual_version" = "$version" ] && [ "$actual_code" = "$code" ] || {
  echo "Info.plist version mismatch: got $actual_version ($actual_code), expected $version ($code)" >&2
  exit 1
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/Payload"
cp -R "$app" "$tmp/Payload/VitapMate.app"
# Drop local/debug symbols from the unsigned Release binary (keeps IPA compact).
strip -x "$tmp/Payload/VitapMate.app/VitapMate"
# Avoid AppleDouble/Finder metadata inside the IPA archive.
find "$tmp/Payload" \( -name '.DS_Store' -o -name '._*' \) -delete

out="$PWD/build/vitapmate-release.ipa"
rm -f "$out"
(cd "$tmp" && COPYFILE_DISABLE=1 zip -qr -9 "$out" Payload)

# Sanity-check required IPA layout and Compose resources.
listing=$(unzip -l "$out")
for entry in \
  "Payload/VitapMate.app/VitapMate" \
  "Payload/VitapMate.app/Info.plist" \
  "Payload/VitapMate.app/compose-resources/"; do
  printf '%s\n' "$listing" | grep -q "$entry" || {
    echo "$out is missing $entry" >&2
    exit 1
  }
done

size=$(du -h "$out" | awk '{print $1}')
echo "build/vitapmate-release.ipa ($size, v$version build $code, unsigned arm64)"
