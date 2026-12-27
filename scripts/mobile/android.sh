#!/usr/bin/env bash
# ANDROID_SERIAL selects the phone when more than one device is connected.
set -euo pipefail
cd "$(dirname "$0")/../../apps/android"
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Library/Android/sdk}
export PATH="$HOME/.cargo/bin:$ANDROID_HOME/platform-tools:$PATH"
jobs=$(( $(sysctl -n hw.ncpu) / 2 ))
export CARGO_BUILD_JOBS=$jobs
export JAVA_TOOL_OPTIONS="${JAVA_TOOL_OPTIONS:-} -XX:ActiveProcessorCount=$jobs"
mode=debug
if [[ ${1:-} == --release ]]; then mode=release; shift; fi
case "$mode" in
    debug) ./gradlew --max-workers="$jobs" :app:assembleDebug ;;
    release) ./gradlew --max-workers="$jobs" -PlocalRelease :app:assembleRelease ;;
esac
if [[ ${1:-} == --build-only ]]; then exit 0; fi
adb install -r "app/build/outputs/apk/$mode/app-$mode.apk"
if [[ ${1:-} == --install-only ]]; then exit 0; fi
adb shell am start -W -n build.mycelium.datalith.mobile/build.mycelium.datalith.MainActivity
