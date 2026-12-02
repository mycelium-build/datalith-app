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
# The files whose ABI must match the library (bindings, headers, module map, xcframework, .so) are
# one generation: written into <out-dir>/.core.XXXXXX, then published at once by renaming the
# symlink <out-dir>/core over to it. An interrupted run leaves the previous generation in place; an
# unchanged one is dropped, so <out-dir>/core keeps its files and mtimes.
#
# iOS: builds ONE static library, for the simulator or the device depending on PLATFORM_NAME
# (Xcode sets it; the simulator when unset), and leaves it in place under
# $CARGO_TARGET_DIR/<triple>/<profile>/libdatalith_native_core.a for the app to link. Writes
#   <out-dir>/core/DatalithCore.swift and, during the migration, <out-dir>/core/DatalithBindings.swift
#   <out-dir>/core/include/<module>FFI.h per namespace and one <out-dir>/core/include/module.modulemap
# With --xcframework (release packaging only) it builds both slices and also writes
#   <out-dir>/core/DatalithCoreFFI.xcframework
#
# Android: builds ONE arm64-v8a shared library and writes
#   <out-dir>/core/kotlin/build/mycelium/datalith/core/datalith_native_core.kt and, during the
#   migration, <out-dir>/core/kotlin/uniffi/datalith_android_ffi/datalith_android_ffi.kt
#   <out-dir>/core/jniLibs/arm64-v8a/libdatalith_native_core.so (stripped; the unstripped file stays
#   in the target directory)
#
# Then scripts/mobile/mobile-assets.sh writes the icon, logo and font resources straight into
# <out-dir>, file by file under its own lock (iOS: Icons.xcassets, IconAssets.swift; Android: res/,
# kotlin/build/mycelium/datalith/core/IconAssets.kt).
#
# Profiles: debug is the `mobile-dev` cargo profile, release is `mobile-release`.
# CARGO_TARGET_DIR defaults to <repo root>/target and may never point inside apps/ (see
# scripts/mobile/target-dir.sh).
#
# Consistency: the generated files of one build (bindings, headers, module map, xcframework,
# Kotlin, stripped .so) are published together by one symlink switch, so an interrupted build
# leaves the previous complete set. On iOS the app links cargo's archive in place (no 450 MB
# copy per generation), so an interrupted build can leave a newer .a beside the previous
# bindings until the next successful build; Xcode reruns this script before linking.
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
# rustup's default bin directory, and RUST_TOOLCHAIN_BIN first when set: Xcode's phase clears PATH,
# and some rustup installs (Homebrew's, on GitHub's macOS images) live elsewhere.
export PATH="${RUST_TOOLCHAIN_BIN:+$RUST_TOOLCHAIN_BIN:}$HOME/.cargo/bin:$PATH"
for tool in cargo rustc; do
    command -v "$tool" >/dev/null || {
        echo "build-core: $tool not found in PATH ($PATH): install Rust with rustup, or set" \
            "RUST_TOOLCHAIN_BIN to the directory of cargo and rustc" >&2
        exit 1
    }
done
# Tool versions pinned for the repository (ANDROID_NDK_VERSION).
ndk_version=$(sed -n 's/^ANDROID_NDK_VERSION=//p' "$root/scripts/tool-versions.env")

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
# The parity walk (architecture §12.7) is in debug builds only: release never has ParityShow.
if [[ "$mode" == debug ]]; then
    features="$features,parity-walk"
fi

library="$target_dir/$triple/$profile/$artefact"

# No stamp: cargo checks its own inputs on every call and is a no-op when nothing changed.

# Bindgen is its own tiny host crate: generating bindings never builds the core for the host.
cargo build --locked -p datalith-uniffi-bindgen --bin uniffi-bindgen
bindgen="$target_dir/debug/uniffi-bindgen"

# One build-core run per output directory at a time: an flock on fd 9, which the kernel releases
# when this script and the children it started are gone, even killed. (Before, a directory.)
lock="$out/.build-core.flock"
exec 9>>"$lock"
if command -v flock >/dev/null; then
    flock -w 300 9 || locked=false
else
    perl -MFcntl=:flock -e 'open(my $f, ">&=9") or die "fd 9: $!\n";
        for (1 .. 600) { exit 0 if flock($f, LOCK_EX | LOCK_NB); select(undef, undef, undef, 0.5) }
        exit 1' || locked=false
fi
${locked:-true} || { echo "build-core: another build holds $lock" >&2; exit 1; }
# What earlier versions of this script left: their lock and the stages of interrupted runs.
rm -rf "$out/.build-core.lock" "$out"/.build-core.?????? "$out"/.core.*.link
gen=
# A cancelled build (Xcode, Gradle) sends INT or TERM: exit, so the EXIT trap still runs.
trap 'rm -rf ${gen:+"$gen"} ${gen:+"$gen.link"}' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
gen=$(mktemp -d "$out/.core.XXXXXX")
chmod 755 "$gen"

# Renames the symlink $1 over the symlink $2 (rename(2): readers see the old target or the new).
swap_link() {
    if [[ "$(uname -s)" == Darwin ]]; then mv -h "$1" "$2"; else mv -T "$1" "$2"; fi
}
# Points $out/core at $gen unless it holds the same files, then removes every other generation:
# the previous one, or what an interrupted run left.
publish_generation() {
    local link="$out/core" current old
    current=$(readlink "$link" 2>/dev/null || true)
    if [[ -n "$current" && -d "$out/$current" ]] && diff -qr "$out/$current" "$gen" >/dev/null 2>&1; then
        rm -rf "$gen"
    else
        if [[ -e "$link" && ! -L "$link" ]]; then rm -rf "$link"; fi
        current=${gen##*/}
        ln -s "$current" "$gen.link"
        # From here the EXIT trap must not remove $gen: once the rename is done it is live. A run
        # cancelled before the rename leaves an orphan the next run prunes.
        gen=
        swap_link "$out/$current.link" "$link"
    fi
    gen=
    for old in "$out"/.core.*; do
        [[ "${old##*/}" == "$current" ]] || rm -rf "$old"
    done
}

case "$platform" in
    ios)
        build_ios() {
            env "${ios_flags[@]}" cargo rustc --locked -p "$package" --lib --profile "$profile" --target "$1" \
                --crate-type staticlib --features "$features"
        }
        build_ios "$triple"
        [[ -f "$library" ]] || { echo "build-core: $library was not produced" >&2; exit 1; }
        "$bindgen" generate --library "$library" --language swift --no-format --out-dir "$gen"
        # One header per namespace and one module map that declares every FFI module.
        mkdir -p "$gen/include"
        mv "$gen"/*.h "$gen/include/"
        for map in "$gen"/*.modulemap; do cat "$map"; echo; done >"$gen/include/module.modulemap"
        rm "$gen"/*.modulemap
        if $xcframework; then
            for other in aarch64-apple-ios-sim aarch64-apple-ios; do
                [[ "$other" == "$triple" ]] || build_ios "$other"
            done
            xcodebuild -create-xcframework \
                -library "$target_dir/aarch64-apple-ios-sim/$profile/$artefact" -headers "$gen/include" \
                -library "$target_dir/aarch64-apple-ios/$profile/$artefact" -headers "$gen/include" \
                -output "$gen/DatalithCoreFFI.xcframework"
            for slice in ios-arm64-simulator ios-arm64; do
                [[ -f "$gen/DatalithCoreFFI.xcframework/$slice/$artefact" ]] || {
                    echo "build-core: xcframework slice $slice is missing" >&2; exit 1; }
            done
        fi
        publish_generation
        # Where the bindings lived before the core/ generation.
        rm -rf "$out/DatalithCore.swift" "$out/DatalithBindings.swift" "$out/include" \
            "$out/DatalithCoreFFI.xcframework"
        "$root/scripts/mobile/mobile-assets.sh" ios "$out"
        echo "build-core: link $library"
        ;;
    android)
        export ANDROID_HOME=${ANDROID_HOME:-$HOME/Library/Android/sdk}
        export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/$ndk_version}
        [[ -d "$ANDROID_NDK_HOME" ]] || {
            echo "build-core: no NDK at $ANDROID_NDK_HOME: install ndk;$ndk_version" \
                "(scripts/tool-versions.env) with sdkmanager, or set ANDROID_NDK_HOME" >&2
            exit 1
        }
        strip_tools=("$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/llvm-strip)
        llvm_strip=${strip_tools[0]}
        [[ -x "$llvm_strip" ]] || { echo "build-core: llvm-strip not found in $ANDROID_NDK_HOME" >&2; exit 1; }
        # cargo-ndk forwards `rustc`, so the crate stays `crate-type = ["lib"]`.
        cargo ndk -t arm64-v8a --platform 29 rustc --locked -p "$package" --lib \
            --profile "$profile" --crate-type cdylib --features "$features"
        [[ -f "$library" ]] || { echo "build-core: $library was not produced" >&2; exit 1; }
        "$bindgen" generate --library "$library" --language kotlin --no-format \
            --out-dir "$gen/kotlin"
        mkdir -p "$gen/jniLibs/arm64-v8a"
        strip_mode=--strip-debug
        [[ "$mode" == release ]] && strip_mode=--strip-unneeded
        "$llvm_strip" "$strip_mode" -o "$gen/jniLibs/arm64-v8a/$artefact" "$library"
        publish_generation
        # Where the library lived before the core/ generation (mobile-assets owns kotlin/).
        rm -rf "$out/jniLibs"
        "$root/scripts/mobile/mobile-assets.sh" android "$out"
        ;;
esac

echo "build-core: $platform $mode ($triple) -> $out"
