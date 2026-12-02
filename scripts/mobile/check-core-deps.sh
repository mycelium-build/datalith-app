#!/usr/bin/env bash
# Fails when datalith-native-core reaches the desktop UI, GPUI, the server or the desktop app,
# through normal, build or dev dependencies, on any target.
# deny.toml repeats the rule for cargo-deny; this check is the authoritative one.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$root"

forbidden='^(datalith-ui|datalith-desktop|datalith-server|gpui.*)$'
deps=$(cargo tree -p datalith-native-core --locked --edges normal,build,dev --target all --all-features \
    --prefix none --format '{p}' | awk '{print $1}' | sort -u)
if grep -E "$forbidden" <<<"$deps"; then
    echo "datalith-native-core must not depend on the crates above" >&2
    exit 1
fi
echo "check-core-deps: OK"
