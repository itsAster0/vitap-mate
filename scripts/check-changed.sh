#!/usr/bin/env bash
# Runs the checks for the parts of the repo the working copy changes (`mise run check-changed`).
# Files come from `jj diff --name-only`, else `git diff --name-only HEAD` plus untracked files.
# -n prints the checks without running them. Every check runs; the exit is non-zero if any failed.
set -uo pipefail
cd "$(dirname "$0")/.."

dry=false
[ "${1:-}" = "-n" ] && dry=true

if [ -d .jj ] && command -v jj >/dev/null; then
  files=$(jj --no-pager diff --name-only)
else
  files=$( { git diff --name-only HEAD; git ls-files --others --exclude-standard; } | sort -u)
fi

crates=() whole=false deny=false kotlin=false edge_kit=false backend=false workers=false deploy=false ext=false release=false
add_crate() {
  local c=$1
  [[ " ${crates[*]-} " == *" $c "* ]] || crates+=("$c")
}
while IFS= read -r f; do
  case "$f" in
    CHANGELOG.md | scripts/release.ts | scripts/lib/changelog.ts | scripts/lib/changelog.test.ts | fastlane/priorities.json | fastlane/metadata/android/en-GB/changelogs/* | backend/guides/updates.json | iosApp/module.xcodeproj/project.pbxproj) release=true ;;
    packages/edge-kit/*) edge_kit=true backend=true workers=true ext=true ;;
    backend/*) backend=true ;;
    mail/* | proxy/*) workers=true ;;
    deploy/*) deploy=true ;;
    rust/vmate-shared/vectors/*)
      backend=true workers=true
      add_crate vmate-shared
      add_crate vtop-proto
      add_crate vmate-domain
      add_crate vmate-core
      ;;
    rust/vtop-proto/tests/fixtures/*)
      workers=true
      add_crate vtop-proto
      ;;
    rust/*.md | rust/*/*.md) ;;
    rust/Cargo.toml | rust/Cargo.lock | rust/deny.toml) whole=true deny=true ;;
    rust/.cargo/* | rust/clippy.toml | rust/rust-toolchain.toml) whole=true ;;
    rust/*/*)
      crate=${f#rust/}
      crate=${crate%%/*}
      # Workspace members' package names are their directory names.
      if [ -f "rust/$crate/Cargo.toml" ]; then
        add_crate "$crate"
        [ "$f" = "rust/$crate/Cargo.toml" ] && deny=true
      fi
      ;;
    core/* | design/* | themes/* | widgets/* | features/* | app/* | shell/* | iosApp/* | rust/apple/* | scripts/build-rust-ios.sh | scripts/build-ios-ipa.sh | project.yaml | *.module-template.yaml | detekt.yml) kotlin=true ;;
    extension/*) ext=true ;;
  esac
done <<< "$files"

failed=()
# run <dir> <command...>: runs it in <dir> and notes a failure.
run() {
  local dir=$1
  shift
  echo "==> ($dir) $*"
  $dry && return
  (cd "$dir" && "$@") || failed+=("($dir) $*")
}

if $whole; then
  pkgs=(--workspace)
else
  pkgs=()
  for c in ${crates[@]+"${crates[@]}"}; do pkgs+=(-p "$c"); done
fi
# True when the whole workspace is dirty or any listed crate is in crates[].
touches_any() {
  $whole && return 0
  local target c
  for target in "$@"; do
    for c in ${crates[@]+"${crates[@]}"}; do
      [ "$c" = "$target" ] && return 0
    done
  done
  return 1
}

if [ ${#pkgs[@]} -gt 0 ]; then
  fmt=(cargo fmt --check)
  $whole || fmt+=("${pkgs[@]}")
  run rust "${fmt[@]}"
  touches_any vtop-proto vtop-analytics vmate-domain &&
    run rust cargo check -p vmate-domain -p vtop-analytics
  touches_any vtop-proto vtop-analytics vtop-client vtop-proof vmate-shared convex-client vmate-domain vmate-core &&
    run rust cargo check -p vmate-core --no-default-features
  touches_any vtop-proto vmate-shared vtop-client &&
    run rust cargo check -p vtop-client --no-default-features
  touches_any vtop-proto vtop-proof &&
    run rust cargo check -p vtop-proof --no-default-features
  touches_any vmate-server &&
    run rust cargo check -p vmate-server --no-default-features
  touches_any vtop-proto vtop-analytics vtop-client vtop-proof vmate-shared convex-client vmate-domain vmate-core vmate-ffi &&
    run rust cargo check -p vmate-ffi --no-default-features
  run rust cargo clippy "${pkgs[@]}" --all-targets -- -D warnings
  run rust cargo test "${pkgs[@]}"
  if $deny || touches_any vmate-core vmate-domain vtop-analytics vtop-proto; then
    run rust cargo test -p vmate-domain --test arch_tests
  fi
fi
$deny && run rust cargo deny check
if $kotlin; then
  [ -f core/src/vitapmate/core/VmateFfiCommon.kt ] || run . mise run bindings
  run . ./kotlin test
  run . mise run detekt
fi
$edge_kit && run . mise run check-edge-kit
$backend && run . mise run check-backend
$workers && run . mise run check-workers
$deploy && run . mise run check-deploy
$ext && run . mise run check-ext
if $release; then
  run . mise run release-check
  run . bun test scripts/lib/changelog.test.ts
fi

if [ ${#pkgs[@]} -eq 0 ] && ! $deny && ! $kotlin && ! $edge_kit && ! $backend && ! $workers && ! $deploy && ! $ext && ! $release; then
  echo "no checks for the changed files"
fi
if [ ${#failed[@]} -gt 0 ]; then
  printf 'failed: %s\n' "${failed[@]}" >&2
  exit 1
fi
