#!/usr/bin/env bash
# Local/CI verification entry point.
# Regenerates the notice material and fails if generation changes the current files,
# or if any compliance check fails.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO_ROOT"

# Installs the pinned tool versions (scripts/tool-versions.env) when missing.
# shellcheck source=../lib/tools.sh
source "$REPO_ROOT/scripts/lib/tools.sh"

fail() {
    echo "LICENSE-E2xx $*" >&2
    exit 1
}

# 1. cargo-deny policy check (licenses, sources, bans, advisories).
command -v cargo >/dev/null 2>&1 || fail "cargo not found on PATH"
ensure_cargo_tool cargo-deny "$CARGO_DENY_VERSION" || fail "cannot install cargo-deny $CARGO_DENY_VERSION"

# The pre-commit hook sets LICENSE_CHECK_SKIP_ADVISORIES=1: advisories depend on the advisory
# database rather than on the commit, so they stay in CI only.
deny_checks=(licenses sources bans advisories)
if [[ "${LICENSE_CHECK_SKIP_ADVISORIES:-0}" == 1 ]]; then
    deny_checks=(licenses sources bans)
fi
cargo deny --manifest-path "$REPO_ROOT/Cargo.toml" check "${deny_checks[@]}"

# CI sets LICENSE_CHECK_SKIP_NOTICES=1 when no input of the notices changed since main.
if [[ "${LICENSE_CHECK_SKIP_NOTICES:-0}" == 1 ]]; then
    echo "license-compliance: OK (notices unchanged since main, not regenerated)"
    exit 0
fi

# 2. Snapshot and regenerate notices, then fail if generation changed them.
check_tmp_dir="$(mktemp -d)"
trap 'rm -rf "$check_tmp_dir"' EXIT
cp "$REPO_ROOT/THIRD-PARTY-NOTICES.md" "$check_tmp_dir/THIRD-PARTY-NOTICES.md"
cp "$REPO_ROOT/scripts/licenses/about.toml" "$check_tmp_dir/about.toml"

"$REPO_ROOT/scripts/licenses/generate.sh"

generated_material_changed=false
cmp --silent "$check_tmp_dir/THIRD-PARTY-NOTICES.md" "$REPO_ROOT/THIRD-PARTY-NOTICES.md" \
    || generated_material_changed=true
cmp --silent "$check_tmp_dir/about.toml" "$REPO_ROOT/scripts/licenses/about.toml" \
    || generated_material_changed=true

if [[ "$generated_material_changed" == true ]]; then
    echo "LICENSE-E201 generated license material is stale: run scripts/licenses/generate.sh" >&2
    diff --unified \
        --label THIRD-PARTY-NOTICES.md.before \
        --label THIRD-PARTY-NOTICES.md.after \
        "$check_tmp_dir/THIRD-PARTY-NOTICES.md" \
        "$REPO_ROOT/THIRD-PARTY-NOTICES.md" >&2 || true
    diff --unified \
        --label scripts/licenses/about.toml.before \
        --label scripts/licenses/about.toml.after \
        "$check_tmp_dir/about.toml" \
        "$REPO_ROOT/scripts/licenses/about.toml" >&2 || true
    exit 1
fi

echo "license-compliance: OK"
