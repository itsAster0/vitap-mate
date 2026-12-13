#!/usr/bin/env bash
# Zero-Gradle, zero-Amper, zero-BoltFFI Android arm64 APK builder for vmate-rune.
set -euo pipefail

APP_DIR="$(cd "$(dirname "$0")" && pwd)"
RUNE_ROOT="$(cd "$APP_DIR/../.rune-src" && pwd)"
PROFILE="${1:-release}"
ABI="arm64-v8a"
TARGET="aarch64-linux-android"

SDK="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
if [ -d "$SDK/build-tools/35.0.0" ]; then
  BUILD_TOOLS="$SDK/build-tools/35.0.0"
else
  BUILD_TOOLS="$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)"
fi
if [ -f "$SDK/platforms/android-35/android.jar" ]; then
  ANDROID_JAR="$SDK/platforms/android-35/android.jar"
else
  ANDROID_JAR="$(ls -d "$SDK"/platforms/android-*/android.jar | sort -V | tail -1)"
fi
NDK="${ANDROID_NDK_LATEST_HOME:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}"
NDK_BIN="$NDK/toolchains/llvm/prebuilt/darwin-x86_64/bin"
[ -d "$NDK_BIN" ] || NDK_BIN="$NDK/toolchains/llvm/prebuilt/darwin-arm64/bin"

CC_PATH="$NDK_BIN/aarch64-linux-android28-clang"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_PATH"
export CC_aarch64_linux_android="$CC_PATH"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
export VMATE_SERVER_URL="${VMATE_SERVER_URL:-https://vmate.aster0.dev}"

CARGO_ARGS=(--manifest-path "$APP_DIR/Cargo.toml" --lib --target "$TARGET")
[ "$PROFILE" = "release" ] && CARGO_ARGS+=(--release)

echo "==> Building libvmate_rune.so ($TARGET, $PROFILE)..."
if [ "${SKIP_RUST:-0}" != "1" ]; then
  cargo build "${CARGO_ARGS[@]}"
fi

SO_PATH="$APP_DIR/target/$TARGET/$PROFILE/libvmate_rune.so"
OUT="$APP_DIR/target/android/$PROFILE"
rm -rf "$OUT"
mkdir -p "$OUT/dex" "$OUT/apk/lib/$ABI"

MANIFEST="$APP_DIR/AndroidManifest.xml"
if [ -n "${PACKAGE_ID:-}" ] || [ -n "${APP_LABEL:-}" ]; then
  MANIFEST="$OUT/AndroidManifest.xml"
  cp "$APP_DIR/AndroidManifest.xml" "$MANIFEST"
  [ -n "${PACKAGE_ID:-}" ] && sed -i '' "s/package=\"[^\"]*\"/package=\"$PACKAGE_ID\"/; s/android:authorities=\"[^\"]*\.fileprovider\"/android:authorities=\"$PACKAGE_ID.fileprovider\"/" "$MANIFEST"
  [ -n "${APP_LABEL:-}" ] && sed -i '' "s/android:label=\"[^\"]*\"/android:label=\"$APP_LABEL\"/" "$MANIFEST"
fi

echo "==> Linking AndroidManifest.xml with aapt2..."
"$BUILD_TOOLS/aapt2" link -I "$ANDROID_JAR" --manifest "$MANIFEST" -o "$OUT/unaligned.apk"

echo "==> Compiling tiny dev.rune Kotlin host (no Compose, no AndroidX)..."
kotlinc -cp "$ANDROID_JAR" -jvm-target 11 -d "$OUT/classes.jar" "$RUNE_ROOT"/crates/rune/android/src/main/java/dev/rune/*.kt

D8_INPUTS=("$OUT/classes.jar")
KOTLIN_STDLIB=""
if command -v mise >/dev/null 2>&1; then
  MISE_KT="$(mise where kotlin 2>/dev/null || true)"
  [ -f "$MISE_KT/kotlinc/lib/kotlin-stdlib.jar" ] && KOTLIN_STDLIB="$MISE_KT/kotlinc/lib/kotlin-stdlib.jar"
fi
if [ -z "$KOTLIN_STDLIB" ]; then
  KOTLINC_BIN="$(realpath "$(command -v kotlinc)")"
  KOTLIN_HOME="$(cd "$(dirname "$KOTLINC_BIN")/.." && pwd)"
  for cand in "$KOTLIN_HOME/lib/kotlin-stdlib.jar" "$KOTLIN_HOME/libexec/lib/kotlin-stdlib.jar"; do
    [ -f "$cand" ] && KOTLIN_STDLIB="$cand" && break
  done
fi
[ -n "$KOTLIN_STDLIB" ] || { echo "error: kotlin-stdlib.jar not found" >&2; exit 1; }
D8_INPUTS+=("$KOTLIN_STDLIB")

echo "==> Dexing with d8..."
"$BUILD_TOOLS/d8" --lib "$ANDROID_JAR" --min-api 28 --output "$OUT/dex" "${D8_INPUTS[@]}"

echo "==> Packaging & signing APK..."
cp "$OUT"/dex/classes*.dex "$OUT/apk/"
"$NDK_BIN/llvm-strip" --strip-debug -o "$OUT/apk/lib/$ABI/libvmate_rune.so" "$SO_PATH"

(cd "$OUT/apk" && zip -q -r "$OUT/unaligned.apk" classes*.dex && zip -q -0 -r "$OUT/unaligned.apk" "lib/$ABI/libvmate_rune.so")
"$BUILD_TOOLS/zipalign" -P 16 -f 4 "$OUT/unaligned.apk" "$OUT/aligned.apk"

APK_OUT="${APK_OUT:-$OUT/vmate-rune-${PROFILE}-${ABI}.apk}"
if [ -n "${KEYSTORE_PROPS:-}" ] && [ -f "$KEYSTORE_PROPS" ]; then
  ks_get() { awk -F= -v k="$1" '$1 == k { sub(/^[^=]*=/, ""); sub(/\r$/, ""); print; exit }' "$KEYSTORE_PROPS"; }
  KS_DIR="$(cd "$(dirname "$KEYSTORE_PROPS")" && pwd)"
  KS_RAW="$(ks_get storeFile)"
  if [ -f "$KS_RAW" ]; then
    KS_FILE="$KS_RAW"
  elif [ -f "$KS_DIR/$KS_RAW" ]; then
    KS_FILE="$KS_DIR/$KS_RAW"
  elif [ -f "$KS_DIR/../$KS_RAW" ]; then
    KS_FILE="$KS_DIR/../$KS_RAW"
  else
    KS_FILE="$KS_DIR/$(basename "$KS_RAW")"
  fi
  STORE_PASS="$(ks_get storePassword)"
  [ -n "$STORE_PASS" ] || STORE_PASS="$(ks_get password)"
  KEY_PASS="$(ks_get keyPassword)"
  [ -n "$KEY_PASS" ] || KEY_PASS="$STORE_PASS"
  KEY_ALIAS="$(ks_get keyAlias)"
  STORE_PASS="$STORE_PASS" KEY_PASS="$KEY_PASS" "$BUILD_TOOLS/apksigner" sign \
    --v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true \
    --ks "$KS_FILE" --ks-key-alias "$KEY_ALIAS" \
    --ks-pass env:STORE_PASS --key-pass env:KEY_PASS --out "$APK_OUT" "$OUT/aligned.apk"
else
  KEYSTORE="$HOME/.android/debug.keystore"
  if [ ! -f "$KEYSTORE" ]; then
    mkdir -p "$HOME/.android"
    keytool -genkeypair -v -keystore "$KEYSTORE" -storepass android -alias androiddebugkey \
      -keypass android -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null 2>&1
  fi
  "$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass pass:android --key-pass pass:android --out "$APK_OUT" "$OUT/aligned.apk"
fi
"$BUILD_TOOLS/apksigner" verify "$APK_OUT"

echo "==> Built: $APK_OUT"
ls -lh "$APK_OUT" "$OUT/apk/"classes*.dex "$OUT/apk/lib/$ABI/libvmate_rune.so"
