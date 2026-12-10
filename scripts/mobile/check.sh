#!/usr/bin/env bash
# Every check of the mobile app, in one command:
# - the core: format, lint, tests, and its dependencies (never the desktop UI, the server or GPUI);
# - the apps' sources against the rules that never bend (crates/datalith-mobile/tests/apps.rs);
# - the generated design tokens are those of assets/design/tokens.toml;
# - both apps build with warnings as errors, with their UI tests, and Android lint passes.
#
#   scripts/mobile/check.sh          # everything
#   scripts/mobile/check.sh --fast   # without the two app builds
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$root"
case "${1:-}" in
    "") fast=false ;;
    --fast) fast=true ;;
    *) echo "usage: $0 [--fast]" >&2; exit 2 ;;
esac

step() { echo "==> $*"; }

step "Rust format"
cargo fmt --all --check
step "Rust lint"
cargo clippy --locked --all-targets -p datalith-mobile -p datalith-uniffi-bindgen -p datalith-ui
step "Core and app-source tests"
cargo test --locked -p datalith-mobile
step "Core dependencies"
forbidden=$(cargo tree --locked -p datalith-mobile --edges normal,build,dev --target all \
    --prefix none --format '{p}' | awk '{print $1}' | sort -u |
    grep -E '^(datalith-ui|datalith-server|datalith-desktop|gpui.*)$' || true)
if [[ -n "$forbidden" ]]; then
    echo "datalith-mobile must not depend on: $forbidden" >&2
    exit 1
fi
step "Design tokens"
uv run --no-project --python '>=3.11' scripts/mobile/design_tokens.py --check

if ! $fast; then
    step "iOS build"
    (cd apps/ios && xcodegen generate --quiet && xcodebuild -quiet -project Datalith.xcodeproj \
        -scheme Datalith -destination 'generic/platform=iOS Simulator' \
        -derivedDataPath build/DerivedData CODE_SIGNING_ALLOWED=NO build-for-testing)
    step "Android build and lint"
    (cd apps/android && ./gradlew --quiet assembleDebug assembleDebugAndroidTest lintDebug)
fi
echo "check: OK"
