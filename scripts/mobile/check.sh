#!/usr/bin/env bash
# Every check of the mobile core, in one command:
# - the core: format, lint, tests, and its dependencies (never the desktop UI, the server or GPUI);
# - the generated design tokens are those of assets/design/tokens.json.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$root"
step() { echo "==> $*"; }

step "Rust format"
cargo fmt --all --check
step "Rust lint"
cargo clippy --locked --all-targets -p datalith-mobile -p datalith-uniffi-bindgen -p datalith-ui
step "Core tests"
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

echo "check: OK"
