#!/usr/bin/env bash
# Builds datalith-mobile for one platform and writes its bindings into <out-dir>.
#
#   scripts/mobile/build-core.sh <ios|android> <debug|release> <out-dir>
#
# Xcode's "Build the core" phase and Gradle's buildCore task call it.
# iOS: a static library for PLATFORM_NAME (set by Xcode; the simulator when unset), which the app
#   links in place from the target directory, plus <out-dir>/DatalithMobile.swift and
#   <out-dir>/include/.
# Android: <out-dir>/jniLibs/arm64-v8a/libdatalith_mobile.so (debug info stripped) and
#   <out-dir>/kotlin/.
set -euo pipefail

[[ $# -eq 3 ]] || { echo "usage: $0 <ios|android> <debug|release> <out-dir>" >&2; exit 2; }
platform=$1
mode=$2
out=$3
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target}
cd "$root"

case "$mode" in
    debug) release=() ;;
    release) release=(--release) ;;
    *) echo "build-core: unknown mode $mode" >&2; exit 2 ;;
esac

# Cargo normally checks source mtimes. A restored file can have different bytes
# with the same timestamp. Track each local crate's inputs through option_env!
# so Cargo invalidates just that crate and its dependents, even in a shared target.
fingerprint() {
    find "$@" -type f -print0 | xargs -0 shasum -a 256 | LC_ALL=C sort | shasum -a 256
}
DATALITH_CORE_INPUTS=$(fingerprint crates/datalith-core/{src,Cargo.toml} CHANNEL)
DATALITH_VAULT_INPUTS=$(fingerprint crates/datalith-vault/{src,Cargo.toml})
DATALITH_MOBILE_INPUTS=$(fingerprint crates/datalith-mobile/{src,Cargo.toml,build.rs} \
    scripts/bundle_docs.rs docs/vault assets/design/tokens.json assets/themes/datalith.json)
export DATALITH_CORE_INPUTS DATALITH_VAULT_INPUTS DATALITH_MOBILE_INPUTS

cargo build --locked --quiet -p datalith-uniffi-bindgen
bindgen=$CARGO_TARGET_DIR/debug/uniffi-bindgen
# Only what this script writes, so a wrong <out-dir> loses nothing else.
rm -rf "$out/DatalithMobile.swift" "$out/include" "$out/kotlin" "$out/jniLibs"
mkdir -p "$out"

case "$platform" in
    ios)
        case "${PLATFORM_NAME:-iphonesimulator}" in
            iphonesimulator) triple=aarch64-apple-ios-sim ;;
            iphoneos) triple=aarch64-apple-ios ;;
            *) echo "build-core: unknown PLATFORM_NAME $PLATFORM_NAME" >&2; exit 2 ;;
        esac
        export IPHONEOS_DEPLOYMENT_TARGET=${IPHONEOS_DEPLOYMENT_TARGET:-18.0}
        cargo rustc --locked -p datalith-mobile --lib --target "$triple" ${release[@]+"${release[@]}"} \
            --crate-type staticlib
        "$bindgen" generate --no-format --language swift --out-dir "$out" \
            --library "$CARGO_TARGET_DIR/$triple/$mode/libdatalith_mobile.a"
        mkdir -p "$out/include"
        mv "$out"/*.h "$out/include/"
        mv "$out"/*.modulemap "$out/include/module.modulemap"
        ;;
    android)
        ndk=${ANDROID_NDK_HOME:-$(ls -d "${ANDROID_HOME:-$HOME/Library/Android/sdk}"/ndk/* | sort -V | tail -1)}
        export ANDROID_NDK_HOME=$ndk
        # The release profile strips the UniFFI metadata that bindgen reads. Strip afterwards.
        CARGO_PROFILE_RELEASE_STRIP=none cargo ndk -t arm64-v8a --platform 29 rustc --locked -p datalith-mobile --lib \
            ${release[@]+"${release[@]}"} --crate-type cdylib
        library=$CARGO_TARGET_DIR/aarch64-linux-android/$mode/libdatalith_mobile.so
        "$bindgen" generate --no-format --language kotlin --out-dir "$out/kotlin" --library "$library"
        mkdir -p "$out/jniLibs/arm64-v8a"
        "$ndk"/toolchains/llvm/prebuilt/*/bin/llvm-strip --strip-debug \
            -o "$out/jniLibs/arm64-v8a/libdatalith_mobile.so" "$library"
        ;;
    *) echo "build-core: unknown platform $platform" >&2; exit 2 ;;
esac
