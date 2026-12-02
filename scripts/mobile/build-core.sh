#!/usr/bin/env bash
# Builds datalith-native-core for one mobile platform and generates its bindings.
#
#   scripts/mobile/build-core.sh <ios|android> <debug|release> <out-dir> [--xcframework]
#
# Xcode's pre-build phase and Gradle's preBuild task both call it.
#
# The library carries every UniFFI namespace the app uses: the core's and, until X1, the old FFI
# crate of that platform (cargo feature legacy-ios or legacy-android, architecture §9.1). Bindings
# are generated for all of them.
#
# iOS: builds ONE static library, for the simulator or the device depending on PLATFORM_NAME
# (Xcode sets it; the simulator when unset), and leaves it in place under
# $CARGO_TARGET_DIR/<triple>/<profile>/libdatalith_native_core.a for the app to link. Writes
#   <out-dir>/DatalithCore.swift and, during the migration, <out-dir>/DatalithBindings.swift
#   <out-dir>/include/<module>FFI.h per namespace and one <out-dir>/include/module.modulemap
#   <out-dir>/Icons.xcassets and <out-dir>/IconAssets.swift (scripts/mobile/mobile-assets.sh)
# With --xcframework (release packaging only) it builds both slices and also writes
#   <out-dir>/DatalithCoreFFI.xcframework
#
# Android: builds ONE arm64-v8a shared library and writes
#   <out-dir>/kotlin/build/mycelium/datalith/core/datalith_native_core.kt and, during the migration,
#   <out-dir>/kotlin/uniffi/datalith_android_ffi/datalith_android_ffi.kt
#   <out-dir>/jniLibs/arm64-v8a/libdatalith_native_core.so (stripped; the unstripped file stays in
#   the target directory)
#   <out-dir>/res/{drawable,font} and <out-dir>/kotlin/build/mycelium/datalith/core/IconAssets.kt
#   (scripts/mobile/mobile-assets.sh)
#
# Profiles: debug is the `mobile-dev` cargo profile, release is `mobile-release`.
# CARGO_TARGET_DIR defaults to <repo root>/target and may never point inside apps/ (see
# scripts/mobile/target-dir.sh).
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
    # Both slices are only built for release packaging (disk-hygiene: no duplicated debug archives).
    [[ "$4" == --xcframework && "$platform" == ios && "$mode" == release ]] || usage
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
# shellcheck source=scripts/mobile/target-dir.sh
source "$root/scripts/mobile/target-dir.sh"
resolve_target_dir build-core "$root"
cd "$root"

package=datalith-native-core
lib_name=datalith_native_core

case "$platform" in
    ios)
        # Xcode points these at the iOS SDK, which breaks host builds (proc-macros, bindgen).
        unset SDKROOT MACOSX_DEPLOYMENT_TARGET TOOLCHAINS
        export IPHONEOS_DEPLOYMENT_TARGET=${IPHONEOS_DEPLOYMENT_TARGET:-18.0}
        # rustc reads the deployment target from the environment, but cargo's fingerprint does
        # not: carry it in the iOS rustflags so changing it rebuilds every crate for that triple.
        min_flag="-Cmetadata=ios-min-$IPHONEOS_DEPLOYMENT_TARGET"
        # Cargo takes the first set source of CARGO_ENCODED_RUSTFLAGS, RUSTFLAGS, then the target
        # flags, so the marker goes into whichever one is in effect. It is only given to the iOS
        # `cargo rustc` calls (build_ios): the host bindgen build keeps the caller's flags and its
        # fingerprint.
        if [[ -n "${CARGO_ENCODED_RUSTFLAGS+x}" ]]; then
            ios_flags=("CARGO_ENCODED_RUSTFLAGS=${CARGO_ENCODED_RUSTFLAGS:+$CARGO_ENCODED_RUSTFLAGS$'\x1f'}$min_flag")
        elif [[ -n "${RUSTFLAGS+x}" ]]; then
            ios_flags=("RUSTFLAGS=${RUSTFLAGS:+$RUSTFLAGS }$min_flag")
        else
            ios_flags=(
                "CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUSTFLAGS=${CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUSTFLAGS:+$CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUSTFLAGS }$min_flag"
                "CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS=${CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS:+$CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS }$min_flag"
            )
        fi
        case "${PLATFORM_NAME:-iphonesimulator}" in
            iphonesimulator) triple=aarch64-apple-ios-sim ;;
            iphoneos) triple=aarch64-apple-ios ;;
            *)
                echo "build-core: unsupported PLATFORM_NAME '${PLATFORM_NAME}'" >&2
                exit 1
                ;;
        esac
        artefact="lib$lib_name.a"
        features=legacy-ios
        ;;
    android)
        triple=aarch64-linux-android
        artefact="lib$lib_name.so"
        features=legacy-android
        ;;
    *) usage ;;
esac

library="$target_dir/$triple/$profile/$artefact"

# No stamp: cargo checks its own inputs on every call and is a no-op when nothing changed.
# Generated files are only replaced when their content changes, file by file, so Xcode and Gradle
# see no new mtime or inode (and recompile nothing) for what did not change.
publish_file() { # publish_file <staged> <final>: a file or symlink
    if [[ -L "$1" ]]; then
        if [[ -L "$2" && "$(readlink "$1")" == "$(readlink "$2")" ]]; then rm -f "$1"; return; fi
    elif [[ -f "$2" && ! -L "$2" ]] && cmp -s "$1" "$2"; then
        rm -f "$1"
        return
    fi
    if [[ -d "$2" && ! -L "$2" ]]; then rm -rf "$2"; fi
    mv -f "$1" "$2"
}
publish_dir() { # publish_dir <staged> <final>: changed files moved over, stale ones removed
    local entry
    local -a entries=()
    if [[ -L "$2" || ( -e "$2" && ! -d "$2" ) ]]; then rm -rf "$2"; fi
    mkdir -p "$2"
    # Stale first, deepest first, while the stage still lists everything that stays.
    while IFS= read -r -d '' entry; do
        entry=${entry#./}
        [[ -e "$1/$entry" || -L "$1/$entry" ]] || rm -rf "${2:?}/$entry"
    done < <(cd "$2" && find . -mindepth 1 -depth -print0)
    # Then the stage, parents before children; listed first, as moving files changes it.
    while IFS= read -r -d '' entry; do entries+=("${entry#./}"); done \
        < <(cd "$1" && find . -mindepth 1 -print0)
    for entry in ${entries[@]+"${entries[@]}"}; do
        if [[ -d "$1/$entry" && ! -L "$1/$entry" ]]; then
            if [[ -L "$2/$entry" || ( -e "$2/$entry" && ! -d "$2/$entry" ) ]]; then
                rm -rf "${2:?}/$entry"
            fi
            mkdir -p "$2/$entry"
        else
            publish_file "$1/$entry" "$2/$entry"
        fi
    done
    rm -rf "$1"
}
publish() { # publish <staged path> <final path>; the stage lives in $out, so mv is a rename
    if [[ -d "$1" && ! -L "$1" ]]; then publish_dir "$1" "$2"; else publish_file "$1" "$2"; fi
}

# Bindgen is its own tiny host crate: generating bindings never builds the core for the host.
cargo build --locked -p datalith-uniffi-bindgen --bin uniffi-bindgen
bindgen="$target_dir/debug/uniffi-bindgen"

# One publisher per output directory at a time.
lock="$out/.build-core.lock"
locked=false
for _ in $(seq 600); do
    if mkdir "$lock" 2>/dev/null; then locked=true; break; fi
    sleep 0.5
done
$locked || { echo "build-core: $lock is held; remove it if no build is running" >&2; exit 1; }
stage=
trap 'rm -rf ${stage:+"$stage"} "$lock"' EXIT
stage=$(mktemp -d "$out/.build-core.XXXXXX")

case "$platform" in
    ios)
        build_ios() {
            env "${ios_flags[@]}" cargo rustc --locked -p "$package" --lib --profile "$profile" --target "$1" \
                --crate-type staticlib --features "$features"
        }
        build_ios "$triple"
        [[ -f "$library" ]] || { echo "build-core: $library was not produced" >&2; exit 1; }
        "$bindgen" generate --library "$library" --language swift --no-format \
            --out-dir "$stage/swift"
        # One header per namespace and one module map that declares every FFI module.
        mkdir -p "$stage/include"
        mv "$stage"/swift/*.h "$stage/include/"
        for map in "$stage"/swift/*.modulemap; do cat "$map"; echo; done >"$stage/include/module.modulemap"
        rm "$stage"/swift/*.modulemap
        if $xcframework; then
            for other in aarch64-apple-ios-sim aarch64-apple-ios; do
                [[ "$other" == "$triple" ]] || build_ios "$other"
            done
            xcodebuild -create-xcframework \
                -library "$target_dir/aarch64-apple-ios-sim/$profile/$artefact" -headers "$stage/include" \
                -library "$target_dir/aarch64-apple-ios/$profile/$artefact" -headers "$stage/include" \
                -output "$stage/DatalithCoreFFI.xcframework"
            for slice in ios-arm64-simulator ios-arm64; do
                [[ -f "$stage/DatalithCoreFFI.xcframework/$slice/$artefact" ]] || {
                    echo "build-core: xcframework slice $slice is missing" >&2; exit 1; }
            done
            publish "$stage/DatalithCoreFFI.xcframework" "$out/DatalithCoreFFI.xcframework"
        fi
        "$root/scripts/mobile/mobile-assets.sh" ios "$stage/assets"
        publish "$stage/assets/Icons.xcassets" "$out/Icons.xcassets"
        publish "$stage/assets/IconAssets.swift" "$out/IconAssets.swift"
        publish "$stage/include" "$out/include"
        for swift in "$stage"/swift/*.swift; do
            publish "$swift" "$out/${swift##*/}"
        done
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
            --profile "$profile" --crate-type cdylib --features "$features"
        [[ -f "$library" ]] || { echo "build-core: $library was not produced" >&2; exit 1; }
        "$bindgen" generate --library "$library" --language kotlin --no-format \
            --out-dir "$stage/kotlin"
        mkdir -p "$stage/jniLibs/arm64-v8a"
        strip_mode=--strip-debug
        [[ "$mode" == release ]] && strip_mode=--strip-unneeded
        "$llvm_strip" "$strip_mode" -o "$stage/jniLibs/arm64-v8a/$artefact" "$library"
        # Icons, logo and fonts from assets/; IconAssets.kt lands beside the bindings.
        "$root/scripts/mobile/mobile-assets.sh" android "$stage"
        publish "$stage/res" "$out/res"
        publish "$stage/kotlin" "$out/kotlin"
        publish "$stage/jniLibs" "$out/jniLibs"
        ;;
esac

echo "build-core: $platform $mode ($triple) -> $out"
