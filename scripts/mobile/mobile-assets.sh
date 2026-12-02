#!/usr/bin/env bash
# Generates the icon, logo and font resources of one mobile app from the desktop's assets/
# (architecture §12.8). See tools/mobile-assets/src/main.rs for what each platform gets.
#
#   scripts/mobile/mobile-assets.sh <ios|android> <out-dir>
#
# build-core.sh runs it after bindgen. Until F4 moves the apps onto build-core.sh, Xcode
# (project.yml) and Gradle (app/build.gradle.kts) call it directly. Files are only rewritten when
# their content changes, so an unchanged build recompiles nothing.
# CARGO_TARGET_DIR defaults to <repo root>/target and may never point inside apps/.
set -euo pipefail

[[ $# -eq 2 && ( "$1" == ios || "$1" == android ) ]] || {
    echo "usage: $0 <ios|android> <out-dir>" >&2
    exit 2
}
platform=$1
mkdir -p "$2"
out=$(cd "$2" && pwd)

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"
target_dir=${CARGO_TARGET_DIR:-$root/target}
[[ "$target_dir" == /* ]] || target_dir="$PWD/$target_dir"
case "$target_dir/" in
    "$root/apps/"*)
        echo "mobile-assets: CARGO_TARGET_DIR ($target_dir) must not be inside apps/" >&2
        exit 1
        ;;
esac
export CARGO_TARGET_DIR=$target_dir
# Xcode points these at the iOS SDK, which breaks host builds.
unset SDKROOT MACOSX_DEPLOYMENT_TARGET TOOLCHAINS IPHONEOS_DEPLOYMENT_TARGET
cd "$root"
cargo build --locked --quiet -p datalith-mobile-assets --bin mobile-assets
"$target_dir/debug/mobile-assets" "$platform" "$out"
