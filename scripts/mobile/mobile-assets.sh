#!/usr/bin/env bash
# Generates the icon, logo and font resources of one mobile app from the desktop's assets/
# (architecture §12.8). See tools/mobile-assets/src/main.rs for what each platform gets.
#
#   scripts/mobile/mobile-assets.sh <ios|android> <out-dir>
#
# build-core.sh runs it on its output directory after publishing the bindings; the apps never call
# it directly. The tool writes there under its own lock, <out-dir>/.mobile-assets.lock, and only
# rewrites a file whose content changes, so an unchanged build recompiles nothing.
# CARGO_TARGET_DIR defaults to <repo root>/target and may never point inside apps/ (see
# scripts/mobile/target-dir.sh).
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
# shellcheck source=scripts/mobile/target-dir.sh
source "$root/scripts/mobile/target-dir.sh"
resolve_target_dir mobile-assets "$root"
# Xcode points these at the iOS SDK, which breaks host builds.
unset SDKROOT MACOSX_DEPLOYMENT_TARGET TOOLCHAINS IPHONEOS_DEPLOYMENT_TARGET
cd "$root"
cargo build --locked --quiet -p datalith-mobile-assets --bin mobile-assets
"$target_dir/debug/mobile-assets" "$platform" "$out"
