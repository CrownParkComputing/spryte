#!/usr/bin/env bash
# SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
#
# Build Spryte for iOS. Runs only on macOS with Xcode 26 (not 27: the iOS 27
# SDK requires the UIScene lifecycle, which winit's UIKit backend does not
# adopt, and the app then dies at launch on iOS 27).
#
#   TARGET=simulator ios/build-ios-macos.sh         # unsigned, for the simulator
#   TARGET=device    ios/build-ios-macos.sh         # unsigned device build
#   TEAM_ID=XXXXXXXXXX PROFILE_NAME=... ARCHIVE=1 ios/build-ios-macos.sh
#                                                    # signed .xcarchive + .ipa
#
# What it does:
#   1. builds the Rust static library (front end + core + wgpu, with SDL3
#      compiled from its vendored sources and linked statically) for the
#      chosen target, via cargo and cmake;
#   2. generates ios/Spryte.xcodeproj from ios/project.yml with xcodegen;
#   3. builds the app, or with ARCHIVE=1 archives it and exports an IPA with
#      an ExportOptions.plist (method app-store-connect).
#
# Environment:
#   TARGET            device (default) or simulator
#   TEAM_ID           Apple team; required for ARCHIVE=1
#   PROFILE_NAME      name of an installed App Store provisioning profile for
#                     com.crownparkcomputing.spryte; selects manual signing
#   SIGN_IDENTITY     default "Apple Distribution"
#   SIGNING_CERT_SHA1 optional, pins the export to one certificate
#   BUILD_NUMBER      CFBundleVersion; default is a UTC timestamp, because App
#                     Store Connect refuses one it has already seen
#   MARKETING_VERSION default 2.0 (App Store Connect has 1.0 on sale and
#                     refuses a build that does not carry a higher version)
#   EXPORT_METHOD     method written to ExportOptions.plist: app-store-connect
#                     (default), release-testing (ad hoc) ...
#   EXPORT_NAME       directory under build/ios-arm64 the IPA is exported to
#                     (default "export")
#   EXPORT_ONLY       1 = do not archive again: export the archive that is
#                     already in build/ios-arm64. With PROFILE_NAME naming a
#                     different profile this produces a second IPA (an ad-hoc
#                     one, say) from the same build.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
BUILD="$ROOT/build"
TARGET="${TARGET:-device}"
ARCHIVE="${ARCHIVE:-0}"
TEAM_ID="${TEAM_ID:-}"
PROFILE_NAME="${PROFILE_NAME:-}"
SIGN_IDENTITY="${SIGN_IDENTITY:-Apple Distribution}"
SIGNING_CERT_SHA1="${SIGNING_CERT_SHA1:-}"
BUILD_NUMBER="${BUILD_NUMBER:-$(date -u +%Y%m%d%H%M)}"
MARKETING_VERSION="${MARKETING_VERSION:-2.0.1}"
EXPORT_METHOD="${EXPORT_METHOD:-app-store-connect}"
EXPORT_NAME="${EXPORT_NAME:-export}"
EXPORT_ONLY="${EXPORT_ONLY:-0}"
IOS_MIN=16.0
BUNDLE_ID=com.crownparkcomputing.spryte

[ "$(uname -s)" = Darwin ] || { echo "FATAL: this script only runs on macOS." >&2; exit 1; }
command -v xcrun >/dev/null || { echo "FATAL: Xcode is not installed." >&2; exit 1; }
for tool in cargo cmake; do
    command -v "$tool" >/dev/null || { echo "FATAL: $tool not found." >&2; exit 1; }
done
command -v xcodegen >/dev/null || brew install xcodegen

case "$TARGET" in
    device)    RUST_TARGET=aarch64-apple-ios;     SDK=iphoneos;        DEST="generic/platform=iOS" ;;
    simulator) RUST_TARGET=aarch64-apple-ios-sim; SDK=iphonesimulator; DEST="generic/platform=iOS Simulator" ;;
    *) echo "FATAL: TARGET must be device or simulator." >&2; exit 1 ;;
esac
if [ "$ARCHIVE" = 1 ] && { [ "$TARGET" = simulator ] || [ -z "$TEAM_ID" ]; }; then
    echo "FATAL: ARCHIVE=1 needs TARGET=device and a TEAM_ID." >&2; exit 1
fi

SDK_VERSION="$(xcrun --sdk "$SDK" --show-sdk-version)"
echo "==> Spryte for $TARGET (iOS >= $IOS_MIN, SDK $SDK_VERSION)"
rustup target add "$RUST_TARGET" >/dev/null

if [ "$EXPORT_ONLY" != 1 ]; then
  # 1. The Rust static library. SDL3's C is built by sdl3-sys's build script
  # (feature sdl-static) with the iOS SDK that xcrun finds; no separate SDL step.
  # The workspace's host-tuned rustflags (target-cpu=native) must not leak in.
  echo "==> cargo build ($RUST_TARGET)"
  export IPHONEOS_DEPLOYMENT_TARGET="$IOS_MIN"
  export CARGO_ENCODED_RUSTFLAGS=""
  unset RUSTFLAGS
  (cd "$ROOT" && cargo build --release -p spryte-ios --features sdl-static \
      --target "$RUST_TARGET" --target-dir "$BUILD/rust")
  LIB="$BUILD/rust/$RUST_TARGET/release/libspryte_ios.a"
  [ -f "$LIB" ] || { echo "FATAL: $LIB was not produced." >&2; exit 1; }

  # 2. The Xcode project.
  echo "==> xcodegen"
  (cd "$HERE" && xcodegen generate --spec project.yml)
fi

# 3. Xcode.
SETTINGS=(
    MARKETING_VERSION="$MARKETING_VERSION"
    CURRENT_PROJECT_VERSION="$BUILD_NUMBER"
    IPHONEOS_DEPLOYMENT_TARGET="$IOS_MIN"
)
if [ -n "$TEAM_ID" ]; then SETTINGS+=(DEVELOPMENT_TEAM="$TEAM_ID"); fi
if [ -n "$PROFILE_NAME" ]; then
    # Manual signing against a named profile. Automatic signing would go
    # looking for a Development profile it can never find on CI.
    SETTINGS+=(CODE_SIGN_STYLE=Manual PROVISIONING_PROFILE_SPECIFIER="$PROFILE_NAME"
               CODE_SIGN_IDENTITY="$SIGN_IDENTITY")
elif [ "$ARCHIVE" != 1 ]; then
    SETTINGS+=(CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="")
fi

if [ "$ARCHIVE" = 1 ]; then
    OUT="$BUILD/ios-arm64"
    ARCHIVE_PATH="$OUT/Spryte.xcarchive"
    EXPORT_DIR="$OUT/$EXPORT_NAME"
    rm -rf "$EXPORT_DIR"
    if [ "$EXPORT_ONLY" = 1 ]; then
        [ -d "$ARCHIVE_PATH" ] || { echo "FATAL: EXPORT_ONLY=1 but there is no archive at $ARCHIVE_PATH." >&2; exit 1; }
    else
        rm -rf "$ARCHIVE_PATH"
        echo "==> archive"
        xcodebuild -project "$HERE/Spryte.xcodeproj" -scheme Spryte -configuration Release \
            -destination "$DEST" -archivePath "$ARCHIVE_PATH" archive "${SETTINGS[@]}"
    fi
    EXPORT_OPTIONS="$OUT/ExportOptions-$EXPORT_NAME.plist"
    if [ -n "$PROFILE_NAME" ]; then
        cat > "$EXPORT_OPTIONS" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>method</key><string>$EXPORT_METHOD</string>
  <key>teamID</key><string>$TEAM_ID</string>
  <key>signingStyle</key><string>manual</string>
  <key>provisioningProfiles</key>
  <dict><key>$BUNDLE_ID</key><string>$PROFILE_NAME</string></dict>
$(if [ -n "$SIGNING_CERT_SHA1" ]; then
    printf '  <key>signingCertificate</key><string>%s</string>\n' "$SIGNING_CERT_SHA1"
  fi)
  <key>uploadSymbols</key><true/>
  <key>destination</key><string>export</string>
</dict></plist>
PLIST
    else
        sed "s/TEAM_ID_PLACEHOLDER/$TEAM_ID/" "$HERE/ExportOptions.plist.in" > "$EXPORT_OPTIONS"
    fi
    echo "==> export"
    xcodebuild -exportArchive -archivePath "$ARCHIVE_PATH" \
        -exportOptionsPlist "$EXPORT_OPTIONS" -exportPath "$EXPORT_DIR"
    echo "Archive: $ARCHIVE_PATH"
    echo "IPA:     $(find "$EXPORT_DIR" -name '*.ipa' -print -quit)"
    echo "Upload:  xcrun altool --upload-app -f <ipa> -t ios --apiKey <key> --apiIssuer <issuer>"
    exit 0
fi

echo "==> xcodebuild"
xcodebuild -project "$HERE/Spryte.xcodeproj" -scheme Spryte -configuration Release \
    -sdk "$SDK" -destination "$DEST" -derivedDataPath "$BUILD/xcode-$TARGET" \
    build "${SETTINGS[@]}"
APP="$(find "$BUILD/xcode-$TARGET" -name Spryte.app -type d -print -quit)"
echo "App: $APP"
