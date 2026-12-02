#!/usr/bin/env bash
# Builds datalith-native-core for one mobile platform and generates its bindings.
#
#   scripts/mobile/build-core.sh <ios|android> <debug|release> <out-dir> [--xcframework]
#
# Xcode's pre-build phase and Gradle's preBuild task both call it.
#
# iOS: builds ONE static library, for the simulator or the device depending on PLATFORM_NAME
# (Xcode sets it; the simulator when unset), and leaves it in place under
# $CARGO_TARGET_DIR/<triple>/<profile>/libdatalith_native_core.a for the app to link. Writes
#   <out-dir>/DatalithCore.swift
#   <out-dir>/include/DatalithCoreFFI.h and <out-dir>/include/module.modulemap
# With --xcframework (release packaging only) it builds both slices and also writes
#   <out-dir>/DatalithCoreFFI.xcframework
#
# Android: builds ONE arm64-v8a shared library and writes
#   <out-dir>/kotlin/build/mycelium/datalith/core/datalith_native_core.kt
#   <out-dir>/jniLibs/arm64-v8a/libdatalith_native_core.so (stripped; the unstripped file stays in
#   the target directory)
#
# Profiles: debug is the `mobile-dev` cargo profile, release is `mobile-release`.
# CARGO_TARGET_DIR defaults to <repo root>/target and may never point inside apps/.
set -euo pipefail

usage() {
    echo "usage: $0 <ios|android> <debug|release> <out-dir> [--xcframework]" >&2
    exit 2
}

[[ $# -ge 3 && $# -le 4 ]] || usage
platform=$1
mode=$2
out_arg=$3
xcframework=false
if [[ $# -eq 4 ]]; then
    [[ "$4" == --xcframework && "$platform" == ios ]] || usage
    xcframework=true
fi

case "$mode" in
    debug) profile=mobile-dev ;;
    release) profile=mobile-release ;;
    *) usage ;;
esac

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"

# Relative paths are the caller's, as cargo would read them.
mkdir -p "$out_arg"
out=$(cd "$out_arg" && pwd)

# One target directory per worktree, never a second one under apps/.
target_dir=${CARGO_TARGET_DIR:-$root/target}
[[ "$target_dir" == /* ]] || target_dir="$PWD/$target_dir"
reject_apps_target() {
    case "$1/" in
        "$2/apps/"*)
            echo "build-core: CARGO_TARGET_DIR ($1) must not be inside apps/" >&2
            exit 1
            ;;
    esac
}
# Checked before and after resolving symlinks, and before anything is created.
reject_apps_target "$target_dir" "$root"
mkdir -p "$target_dir"
target_dir=$(cd "$target_dir" && pwd -P)
reject_apps_target "$target_dir" "$(cd "$root" && pwd -P)"
export CARGO_TARGET_DIR=$target_dir
cd "$root"

package=datalith-native-core
lib_name=datalith_native_core

case "$platform" in
    ios)
        # Xcode points these at the iOS SDK, which breaks host builds (proc-macros, bindgen).
        unset SDKROOT MACOSX_DEPLOYMENT_TARGET TOOLCHAINS
        export IPHONEOS_DEPLOYMENT_TARGET=${IPHONEOS_DEPLOYMENT_TARGET:-18.0}
        case "${PLATFORM_NAME:-iphonesimulator}" in
            iphonesimulator) triple=aarch64-apple-ios-sim ;;
            iphoneos) triple=aarch64-apple-ios ;;
            *)
                echo "build-core: unsupported PLATFORM_NAME '${PLATFORM_NAME}'" >&2
                exit 1
                ;;
        esac
        artefact="lib$lib_name.a"
        outputs=("$out/DatalithCore.swift" "$out/include/DatalithCoreFFI.h" "$out/include/module.modulemap")
        if $xcframework; then outputs+=("$out/DatalithCoreFFI.xcframework/Info.plist"); fi
        ;;
    android)
        triple=aarch64-linux-android
        artefact="lib$lib_name.so"
        outputs=("$out/kotlin/build/mycelium/datalith/core/$lib_name.kt" "$out/jniLibs/arm64-v8a/$artefact")
        ;;
    *) usage ;;
esac

library="$target_dir/$triple/$profile/$artefact"

# Skip when nothing changed since the last build of the same platform, profile and triple.
stamp="$target_dir/$triple/$profile/build-core-$platform.stamp"
fingerprint="$(rustc -Vv)
platform=$platform profile=$profile triple=$triple xcframework=$xcframework out=$out"
up_to_date() {
    [[ -f "$stamp" && "$(cat "$stamp")" == "$fingerprint" ]] || return 1
    local output
    for output in "${outputs[@]}"; do [[ -e "$output" ]] || return 1; done
    [[ -z "$(find Cargo.toml Cargo.lock rust-toolchain.toml .cargo crates tools \
        scripts/mobile/build-core.sh -newer "$stamp" -type f -print -quit 2>/dev/null)" ]]
}
if up_to_date; then
    echo "build-core: $platform $mode ($triple) is up to date"
    exit 0
fi
rm -f "$stamp"

# Bindgen is its own tiny host crate: generating bindings never builds the core for the host.
cargo build --locked -p datalith-uniffi-bindgen --bin uniffi-bindgen
bindgen="$target_dir/debug/uniffi-bindgen"

stage=$(mktemp -d "${TMPDIR:-/tmp}/build-core.XXXXXX")
trap 'rm -rf "$stage"' EXIT

case "$platform" in
    ios)
        build_ios() {
            cargo rustc --locked -p "$package" --lib --profile "$profile" --target "$1" \
                --crate-type staticlib
        }
        build_ios "$triple"
        "$bindgen" generate --library "$library" --language swift --no-format \
            --out-dir "$stage/swift"
        mkdir -p "$stage/include"
        mv "$stage/swift/DatalithCoreFFI.h" "$stage/include/"
        mv "$stage/swift/DatalithCoreFFI.modulemap" "$stage/include/module.modulemap"
        if $xcframework; then
            for other in aarch64-apple-ios-sim aarch64-apple-ios; do
                [[ "$other" == "$triple" ]] || build_ios "$other"
            done
            xcodebuild -create-xcframework \
                -library "$target_dir/aarch64-apple-ios-sim/$profile/$artefact" -headers "$stage/include" \
                -library "$target_dir/aarch64-apple-ios/$profile/$artefact" -headers "$stage/include" \
                -output "$stage/DatalithCoreFFI.xcframework"
            rm -rf "$out/DatalithCoreFFI.xcframework"
            mv "$stage/DatalithCoreFFI.xcframework" "$out/"
        fi
        rm -rf "$out/include"
        mv "$stage/include" "$out/include"
        mv "$stage/swift/DatalithCore.swift" "$out/DatalithCore.swift"
        echo "build-core: link $library"
        ;;
    android)
        export ANDROID_HOME=${ANDROID_HOME:-$HOME/Library/Android/sdk}
        if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
            ndks=("$ANDROID_HOME"/ndk/27.*)
            export ANDROID_NDK_HOME=${ndks[0]}
        fi
        strip_tools=("$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/llvm-strip)
        llvm_strip=${strip_tools[0]}
        [[ -x "$llvm_strip" ]] || { echo "build-core: llvm-strip not found in $ANDROID_NDK_HOME" >&2; exit 1; }
        # cargo-ndk forwards `rustc`, so the crate stays `crate-type = ["lib"]`.
        cargo ndk -t arm64-v8a --platform 29 rustc --locked -p "$package" --lib \
            --profile "$profile" --crate-type cdylib
        "$bindgen" generate --library "$library" --language kotlin --no-format \
            --out-dir "$stage/kotlin"
        mkdir -p "$stage/jniLibs/arm64-v8a"
        strip_mode=--strip-debug
        [[ "$mode" == release ]] && strip_mode=--strip-unneeded
        "$llvm_strip" "$strip_mode" -o "$stage/jniLibs/arm64-v8a/$artefact" "$library"
        rm -rf "$out/kotlin" "$out/jniLibs"
        mv "$stage/kotlin" "$stage/jniLibs" "$out/"
        ;;
esac

# F6: tools/mobile-assets <platform> <out-dir> runs here.

printf '%s\n' "$fingerprint" > "$stamp"
echo "build-core: $platform $mode ($triple) -> $out"
