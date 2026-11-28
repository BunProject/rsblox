#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:?Set ANDROID_HOME to your Android SDK}}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/28.2.13676358}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

cargo ndk --target arm64-v8a --platform 28 \
    --output-dir android/app/src/main/jniLibs \
    build --locked --release --lib
"${GRADLE_BIN:-gradle}" --no-daemon -p android :app:assembleDebug :app:lintDebug

mkdir -p dist
cp android/app/build/outputs/apk/debug/app-debug.apk dist/rsblox-android-arm64.apk
"$ANDROID_HOME/build-tools/35.0.0/apksigner" verify --verbose dist/rsblox-android-arm64.apk
"$ANDROID_HOME/build-tools/35.0.0/zipalign" -c -P 16 4 dist/rsblox-android-arm64.apk
(
    cd dist
    sha256sum rsblox-android-arm64.apk > rsblox-android-arm64.apk.sha256
)
