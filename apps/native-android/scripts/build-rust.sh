#!/usr/bin/env bash
set -euo pipefail
app=$(cd "$(dirname "$0")/.." && pwd)
cd "$app/../.."
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
    candidates=("$ANDROID_HOME"/ndk/27.*)
    export ANDROID_NDK_HOME="${candidates[0]}"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
profile=${1:?expected debug or release}
generated=${2:?expected Gradle output directory}
case "$profile" in
    debug) set -- ;;
    release) set -- --release ;;
    *) exit 2 ;;
esac
cargo ndk -t arm64-v8a --platform 29 build --locked -j 4 "$@" -p datalith-android-ffi --lib
library="$CARGO_TARGET_DIR/aarch64-linux-android/$profile/libdatalith_android_ffi.so"
abi="$generated/jniLibs/arm64-v8a"
mkdir -p "$generated/kotlin" "$abi"
cargo run --locked -j 4 --features bindgen -p datalith-android-ffi --bin android-uniffi-bindgen -- generate \
    --library "$library" --language kotlin --no-format --out-dir "$generated/kotlin"
if [[ "$profile" == release ]]; then
    strip=("$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/llvm-strip)
    "${strip[0]}" --strip-unneeded -o "$abi/${library##*/}" "$library"
else
    cp "$library" "$abi/"
fi
