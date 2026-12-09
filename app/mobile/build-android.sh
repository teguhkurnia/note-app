#!/usr/bin/env bash
# Build and install the note-app Android app.
#
#   ./build.sh [--release] [--device|--emulator] [--no-run] [--clean]
#
# The Rust side is cross-compiled with `cargo ndk` into
# gradle/app/src/main/jniLibs, then Gradle packages that into an APK.
#
# Prerequisites:
#   rustup target add aarch64-linux-android
#   cargo install cargo-ndk
#   Android SDK + NDK (set ANDROID_HOME / ANDROID_NDK_HOME)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GRADLE_DIR="$SCRIPT_DIR/android/gradle"
JNI_DIR="$GRADLE_DIR/app/src/main/jniLibs"

PROFILE="debug"
PROFILE_FLAG=""
GRADLE_TASK="assembleDebug"
APK_VARIANT="debug"
RUN=true
CLEAN=false
TARGET="device"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --release)  PROFILE="release"; PROFILE_FLAG="--release"; GRADLE_TASK="assembleRelease"; APK_VARIANT="release" ;;
        --device)   TARGET="device" ;;
        --emulator) TARGET="emulator" ;;
        --no-run)   RUN=false ;;
        --clean)    CLEAN=true ;;
        -h|--help)
            sed -n '2,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) echo "unknown option: $1" >&2; exit 1 ;;
    esac
    shift
done

# cargo-ndk needs the NDK; Gradle separately needs the SDK root. Both are
# derived from a standard install so the common case needs no exports.
if [[ -z "${ANDROID_HOME:-}" ]]; then
    for candidate in "$HOME/Android/Sdk" "/opt/android-sdk" "/usr/lib/android-sdk"; do
        [[ -d "$candidate" ]] && { export ANDROID_HOME="$candidate"; break; }
    done
fi
if [[ -z "${ANDROID_NDK_HOME:-}" && -n "${ANDROID_HOME:-}" ]]; then
    for candidate in "$ANDROID_HOME/ndk"/*; do
        [[ -d "$candidate" ]] && { export ANDROID_NDK_HOME="$candidate"; break; }
    done
fi
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
    echo "error: no Android NDK found; set ANDROID_NDK_HOME" >&2
    exit 1
fi
if [[ -z "${ANDROID_HOME:-}" ]]; then
    echo "error: no Android SDK found; set ANDROID_HOME" >&2
    exit 1
fi

command -v cargo-ndk >/dev/null || { echo "error: install cargo-ndk" >&2; exit 1; }

if $CLEAN; then
    rm -rf "$JNI_DIR" "$GRADLE_DIR/app/build"
fi

echo "==> Building libnote_mobile.so (${PROFILE}, arm64-v8a)"
cargo ndk -t arm64-v8a -P 26 -o "$JNI_DIR" build -p mobile $PROFILE_FLAG

echo "==> Assembling the APK (${GRADLE_TASK})"
(cd "$GRADLE_DIR" && ./gradlew "$GRADLE_TASK")

# Without a signing config Gradle names the file `app-release-unsigned.apk`;
# a signed build drops the suffix. Accept either.
APK="$(find "$GRADLE_DIR/app/build/outputs/apk/${APK_VARIANT}" -name "*.apk" | head -1)"
[[ -n "$APK" ]] || { echo "error: no APK built" >&2; exit 1; }
echo "==> APK: $APK ($(du -h "$APK" | cut -f1))"

$RUN || exit 0

command -v adb >/dev/null || { echo "error: adb not on PATH" >&2; exit 1; }

if [[ -z "$(adb devices | grep -E '\s(device|emulator)$')" ]]; then
    if [[ "$TARGET" == "emulator" ]]; then
        AVD="$(emulator -list-avds 2>/dev/null | head -1)"
        [[ -n "$AVD" ]] || { echo "error: no AVD found" >&2; exit 1; }
        echo "==> Starting emulator $AVD"
        emulator -avd "$AVD" -no-snapshot-load >/dev/null 2>&1 &
        adb wait-for-device
    else
        echo "error: no device connected" >&2
        exit 1
    fi
fi

echo "==> Installing"
adb install -r "$APK"

echo "==> Launching"
adb shell am start -n io.noteapp.mobile/dev.gpui.mobile.GpuiActivity

echo "==> Logs: adb logcat -s note-app:V RustStdoutStderr:V"
