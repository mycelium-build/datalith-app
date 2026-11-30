#!/bin/bash
set -euo pipefail
app=$(cd "$(dirname "$0")/.." && pwd)
cd "$app/../.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
# Xcode sets these to the current iOS SDK even for the host bindgen executable.
unset SDKROOT MACOSX_DEPLOYMENT_TARGET TOOLCHAINS
export IPHONEOS_DEPLOYMENT_TARGET=18.0
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$app/build/rust}"
profile=debug
args=(--profile dev)
if [[ ${CONFIGURATION:-Debug} == Release ]]; then
    profile=release
    args=(--release)
fi
package=datalith-native-ios-ffi
out="$app/Generated"
mkdir -p "$out"
stamp="$out/$profile.stamp"
# XcodeGen prepared both slices. Avoid rebuilding native C dependencies merely because
# Xcode supplied a different compiler environment for a Swift-only edit.
if [[ -n ${XCODE_PRODUCT_BUILD_VERSION:-} && -f "$stamp" && -f "$out/DatalithBindings.swift" &&
      -d "$out/DatalithFFI.xcframework" ]]; then
    changed=$(find Cargo.toml Cargo.lock rust-toolchain.toml .cargo "$0" "$app/ffi" \
        crates/datalith-core crates/datalith-vault -type f -newer "$stamp" -print -quit)
    [[ -n "$changed" ]] || exit 0
fi
target_dir=$(cargo metadata --no-deps --format-version 1 | /usr/bin/plutil -extract target_directory raw -o - -- -)
lib=libdatalith_native_ios_ffi.a
for triple in aarch64-apple-ios-sim aarch64-apple-ios; do
    cargo build --locked -p "$package" --lib --target "$triple" "${args[@]}"
done
sim="$target_dir/aarch64-apple-ios-sim/$profile/$lib"
device="$target_dir/aarch64-apple-ios/$profile/$lib"
if [[ -f "$stamp" && "$stamp" -nt "$sim" && "$stamp" -nt "$device" && "$stamp" -nt "$0" &&
      "$stamp" -nt "$app/ffi/uniffi.toml" && -f "$out/DatalithBindings.swift" &&
      -d "$out/DatalithFFI.xcframework" ]]; then exit 0; fi
stage=$(mktemp -d "$out/staging.XXXXXX")
trap 'rm -rf "$stage"' EXIT
cargo run --locked -p "$package" --features bindgen --bin uniffi-bindgen -- generate \
    --language swift --metadata-no-deps --no-format --out-dir "$stage" "$sim"
mkdir "$stage/Headers"
mv "$stage/DatalithFFI.h" "$stage/Headers/"
mv "$stage/DatalithFFI.modulemap" "$stage/Headers/module.modulemap"
xcodebuild -create-xcframework -library "$sim" -headers "$stage/Headers" \
    -library "$device" -headers "$stage/Headers" -output "$stage/DatalithFFI.xcframework"
rm -rf "$out/DatalithFFI.xcframework"
mv "$stage/DatalithFFI.xcframework" "$out/"
mv "$stage/DatalithBindings.swift" "$out/"
rm -f "$out/debug.stamp" "$out/release.stamp"
touch "$stamp"
