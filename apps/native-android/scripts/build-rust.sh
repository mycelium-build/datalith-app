#!/usr/bin/env bash
set -euo pipefail
app=$(cd "$(dirname "$0")/.." && pwd)
cd "$app/../.."
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
    candidates=("$ANDROID_HOME"/ndk/27.*)
    export ANDROID_NDK_HOME="${candidates[0]}"
fi
generated="$app/app/build/generated/rust"
mkdir -p "$generated/kotlin" "$generated/jniLibs"
# Separate cross-compiled artifacts from host tests and the desktop binary.
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$app/build/cargo-android}" cargo ndk -t arm64-v8a --platform 29 -o "$generated/jniLibs" build --locked --release -p datalith-android-ffi --lib
cargo run --locked --features bindgen -p datalith-android-ffi --bin android-uniffi-bindgen -- generate \
    --library "$generated/jniLibs/arm64-v8a/libdatalith_android_ffi.so" --language kotlin --no-format --out-dir "$generated/kotlin"
