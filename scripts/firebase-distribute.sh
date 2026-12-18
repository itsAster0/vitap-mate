#!/usr/bin/env bash
# Builds a signed release APK with the Firebase-only test applicationId (`vitapmate.aster0.dev`)
# and uploads it to Firebase App Distribution (`mise run distribute`).
# Temporarily swaps the app id, shortcut targetPackage, app label and firebase.xml for the build,
# then always restores them so git stays on the Play id (`com.vitap_pal.app`).
set -euo pipefail
cd "$(dirname "$0")/.."

PROD_ID="com.vitap_pal.app"
TEST_ID="vitapmate.aster0.dev"
PROD_LABEL="Vitap Mate"
TEST_LABEL="Vitap Mate Test"
OUT_APK="build/vitapmate-test.apk"

groups="${usage_groups:-}"
testers="${usage_testers:-}"
notes="${usage_notes:-}"
both="${usage_both:-false}"
skip_rust="${usage_skip_rust:-false}"
build_only="${usage_build_only:-false}"

while [ $# -gt 0 ]; do
  case "$1" in
    --groups) groups="$2"; shift 2 ;;
    --testers) testers="$2"; shift 2 ;;
    --notes) notes="$2"; shift 2 ;;
    --both) both=true; shift ;;
    --skip-rust) skip_rust=true; shift ;;
    --build-only) build_only=true; shift ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

read -r project app_id < <(
  python3 -c '
import json
env = json.load(open(".env.json"))
missing = [k for k in ("FIREBASE_PROJECT_ID", "FIREBASE_TEST_ANDROID_APP_ID") if not env.get(k)]
if missing:
    raise SystemExit("missing in .env.json: " + ", ".join(missing))
print(env["FIREBASE_PROJECT_ID"], env["FIREBASE_TEST_ANDROID_APP_ID"])
'
)

arm64_only=true
if [ "$both" = true ]; then
  arm64_only=false
fi

# Official test builds point at the hosted Convex backend unless overridden.
export VMATE_SERVER_URL="${VMATE_SERVER_URL:-https://vmate.aster0.dev}"

if [ "$skip_rust" = true ]; then
  mise run factory-pack
  [ -f core/src/vitapmate/core/VmateFfiCommon.kt ] || { echo "no core/src/vitapmate/core/VmateFfiCommon.kt; run without --skip-rust (or run \`mise run setup\`)" >&2; exit 1; }
  [ -f app/jniLibs/arm64-v8a/libvmate_ffi.so ] || { echo "no app/jniLibs/arm64-v8a/libvmate_ffi.so; run without --skip-rust" >&2; exit 1; }
  if [ "$both" = true ] && [ ! -f app/jniLibs/armeabi-v7a/libvmate_ffi.so ]; then
    echo "no app/jniLibs/armeabi-v7a/libvmate_ffi.so; run without --skip-rust" >&2
    exit 1
  fi
elif [ "$both" = true ]; then
  mise run rust-android
else
  mise run rust-android-dev
fi

mise run signing

tmp="$(mktemp -d)"
had_firebase_xml=false
restored=false

restore() {
  [ "$restored" = true ] && return
  restored=true
  [ -f "$tmp/module.yaml" ] && cp "$tmp/module.yaml" app/module.yaml
  [ -f "$tmp/shortcuts.xml" ] && cp "$tmp/shortcuts.xml" app/res/xml/shortcuts.xml
  [ -f "$tmp/AndroidManifest.xml" ] && cp "$tmp/AndroidManifest.xml" app/src/AndroidManifest.xml
  if [ "$had_firebase_xml" = true ]; then
    cp "$tmp/firebase.xml" app/res/values/firebase.xml
  else
    rm -f app/res/values/firebase.xml
  fi
  rm -rf build/tasks/_app_buildAndroidRelease "$tmp"
}
trap restore EXIT

cp app/module.yaml "$tmp/module.yaml"
cp app/res/xml/shortcuts.xml "$tmp/shortcuts.xml"
cp app/src/AndroidManifest.xml "$tmp/AndroidManifest.xml"
if [ -f app/res/values/firebase.xml ]; then
  cp app/res/values/firebase.xml "$tmp/firebase.xml"
  had_firebase_xml=true
fi

python3 - "$PROD_ID" "$TEST_ID" "$PROD_LABEL" "$TEST_LABEL" <<'PY'
import pathlib, sys
prod_id, test_id, prod_label, test_label = sys.argv[1:]

def swap(path: str, old: str, new: str, *, exact: int | None = None) -> None:
    p = pathlib.Path(path)
    text = p.read_text()
    count = text.count(old)
    if exact is not None and count != exact:
        raise SystemExit(f"{path}: expected {exact} occurrence(s) of {old!r}, found {count}")
    if exact is None and count < 1:
        raise SystemExit(f"{path}: expected at least 1 occurrence of {old!r}, found 0")
    p.write_text(text.replace(old, new))

swap("app/module.yaml", f"applicationId: {prod_id}", f"applicationId: {test_id}", exact=1)
swap("app/res/xml/shortcuts.xml", f'android:targetPackage="{prod_id}"', f'android:targetPackage="{test_id}"')
swap("app/src/AndroidManifest.xml", f'android:label="{prod_label}"', f'android:label="{test_label}"', exact=1)
manifest = pathlib.Path("app/src/AndroidManifest.xml")
manifest.write_text(manifest.read_text().replace(f'android:authorities="{prod_id}.logs"', 'android:authorities="${applicationId}.logs"'))
PY

mise run firebase --test
rm -rf build/tasks/_app_buildAndroidRelease
./kotlin build -m app -p android -v release

tools="$(ls -d "${ANDROID_HOME:-$HOME/Library/Android/sdk}"/build-tools/* | tail -1)"
"$tools/aapt2" optimize -c en -o "$tmp/en.apk" build/tasks/_app_buildAndroidRelease/gradle-project-release.apk
strip_entries=('META-INF/MANIFEST.MF' 'META-INF/*.SF' 'META-INF/*.RSA')
[ "$arm64_only" = true ] && strip_entries+=('lib/armeabi-v7a/*')
# zip exits 12 ("Nothing to do") when none of the entries are present (e.g. APK has no v1 signature).
rc=0
zip -qd "$tmp/en.apk" "${strip_entries[@]}" 2>"$tmp/zip.err" || rc=$?
if [ "$rc" -ne 0 ] && [ "$rc" -ne 12 ]; then
  cat "$tmp/zip.err" >&2
  exit "$rc"
fi
"$tools/zipalign" -P 16 -f 4 "$tmp/en.apk" "$tmp/aligned.apk"

prop() { sed -n "s/^$1=//p" app/keystore.properties; }
mkdir -p "$(dirname "$OUT_APK")"
STORE_PASS="$(prop storePassword)" KEY_PASS="$(prop keyPassword)" "$tools/apksigner" sign \
  --v1-signing-enabled false \
  --ks "$(prop storeFile)" --ks-key-alias "$(prop keyAlias)" \
  --ks-pass env:STORE_PASS --key-pass env:KEY_PASS \
  --out "$OUT_APK" "$tmp/aligned.apk"
"$tools/apksigner" verify "$OUT_APK"

badging="$("$tools/aapt2" dump badging "$OUT_APK")"
grep -q "package: name='${TEST_ID}'" <<<"$badging" || { echo "unexpected package name in $OUT_APK" >&2; exit 1; }
grep -q "application-label:'${TEST_LABEL}'" <<<"$badging" || { echo "unexpected label in $OUT_APK" >&2; exit 1; }

# Restore the working copy before uploading so a failed or interrupted upload never leaves test edits behind.
restore

echo "$OUT_APK (appId: $TEST_ID, label: $TEST_LABEL)"
if [ "$build_only" = true ]; then
  echo "install locally: adb install -r $OUT_APK"
  exit 0
fi

if [ -z "$notes" ]; then
  notes="$(git log -1 --format='%h: %s')"
fi

# When neither --groups nor --testers is given, distribute to every group configured in the dashboard.
if [ -z "$groups" ] && [ -z "$testers" ]; then
  groups="$(
    firebase appdistribution:groups:list --project "$project" --json | python3 -c '
import json, sys
s = sys.stdin.read()
start = s.find("{")
if start >= 0:
    data = json.loads(s[start:])
    aliases = [g["name"].rsplit("/", 1)[-1] for g in data.get("result", {}).get("groups", [])]
    print(",".join(aliases))
'
  )"
  [ -n "$groups" ] && echo "distributing to Firebase groups: $groups"
fi

cmd=(firebase appdistribution:distribute "$OUT_APK" --project "$project" --app "$app_id" --release-notes "$notes")
[ -n "$groups" ] && cmd+=(--groups "$groups")
[ -n "$testers" ] && cmd+=(--testers "$testers")
"${cmd[@]}"
