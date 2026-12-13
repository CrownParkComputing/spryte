#!/usr/bin/env bash
# Type-check the iOS build on a Linux box that has the Rust iOS targets
# installed but no Apple SDK. This proves the Rust compiles for iOS; it links
# nothing, and it is no substitute for build-ios-macos.sh on a Mac.
#
# Build scripts (zstd-sys and friends) invoke the C compiler through cc-rs,
# which wants `xcrun`. `cargo check` never links their output, so a stand-in
# `xcrun` and a no-op compiler get them past.
set -euo pipefail
cd "$(dirname "$0")/.."
SHIM="${TMPDIR:-$PWD/target/tmp}/ios-check-shim"
mkdir -p "$SHIM"
cat > "$SHIM/xcrun" <<'SH'
#!/bin/sh
case "$*" in
  *show-sdk-path*) echo / ;;
  *show-sdk-version*) echo 26.0 ;;
  *) exec "$@" ;;
esac
SH
chmod +x "$SHIM/xcrun"
export PATH="$SHIM:$PATH" SDKROOT=/
for t in aarch64-apple-ios aarch64-apple-ios-sim; do
  triple="${t//-/_}"
  export "CC_$triple=true" "CXX_$triple=true" "AR_$triple=true"
  nice -n 19 ionice -c3 cargo check "$@" --target "$t" -p spryte-ios
  nice -n 19 ionice -c3 cargo check "$@" --target "$t" -p retro3do-front --bin retro3do-gui
done
