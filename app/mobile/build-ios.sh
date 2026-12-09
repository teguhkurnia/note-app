#!/usr/bin/env bash
# Build and run the note-app iOS app.
#
#   ./build-ios.sh [--device|--simulator] [--release] [--no-run]
#
# Requires macOS with Xcode 15+, and XcodeGen (brew install xcodegen).
# The Rust static library is built by the Xcode build phase in ios/project.yml;
# this script only drives XcodeGen and xcodebuild.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
IOS_DIR="$SCRIPT_DIR/ios"

PLATFORM="simulator"
CONFIGURATION="Debug"
RUN=true

while [[ $# -gt 0 ]]; do
    case "$1" in
        --device)    PLATFORM="device" ;;
        --simulator) PLATFORM="simulator" ;;
        --release)   CONFIGURATION="Release" ;;
        --no-run)    RUN=false ;;
        -h|--help)
            sed -n '2,9p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) echo "unknown option: $1" >&2; exit 1 ;;
    esac
    shift
done

command -v xcodegen >/dev/null || { echo "error: brew install xcodegen" >&2; exit 1; }

(cd "$IOS_DIR" && xcodegen generate --spec project.yml)

if [[ "$PLATFORM" == "simulator" ]]; then
    SDK="iphonesimulator"
    DEST="platform=iOS Simulator,name=iPhone 16 Pro"
else
    SDK="iphoneos"
    DEST="generic/platform=iOS"
fi

BUILD_DIR="$IOS_DIR/build"
(cd "$IOS_DIR" && xcodebuild \
    -project NoteApp.xcodeproj \
    -scheme NoteApp \
    -configuration "$CONFIGURATION" \
    -sdk "$SDK" \
    -destination "$DEST" \
    -derivedDataPath "$BUILD_DIR" \
    -allowProvisioningUpdates \
    CODE_SIGN_STYLE=Automatic \
    build)

$RUN || exit 0

APP="$(find "$BUILD_DIR/Build/Products" -name "NoteApp.app" -maxdepth 3 | head -1)"
[[ -n "$APP" ]] || { echo "error: NoteApp.app not found" >&2; exit 1; }

if [[ "$PLATFORM" == "simulator" ]]; then
    SIM="$(xcrun simctl list devices available | grep -m1 iPhone | sed -E 's/.*\(([A-F0-9-]+)\).*/\1/')"
    xcrun simctl boot "$SIM" 2>/dev/null || true
    open -a Simulator
    xcrun simctl install "$SIM" "$APP"
    xcrun simctl launch --terminate-running-process "$SIM" io.noteapp.mobile
else
    xcrun devicectl device install app --device "$(xcrun devicectl list devices | grep -m1 -oE '[0-9A-F]{8}-[0-9A-F-]{27}')" "$APP"
fi
