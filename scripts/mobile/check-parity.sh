#!/usr/bin/env bash
# The host part of the parity contract (architecture §12.7): the parity_* tests of
# datalith-native-core. Run by every milestone and by CI's rust job.
#
#   check-parity.sh         fails on a stale manifest, an unplaced command, a missing or unused
#                           string, a platform read outside capabilities, a registry file that
#                           misses a variant or holds a catch-all or a stub, private UI in a shell
#                           (a UI string, a control outside the generic renderers, a system glyph),
#                           an asset committed under apps/, a missing or stale icon
#   check-parity.sh --debt  prints what each shell still owes: registry variants, legacy files and
#                           private UI. It never fails on that debt; the A and I briefs start here.
set -euo pipefail

usage() {
    echo "usage: $0 [--debt]" >&2
    exit 2
}
[[ $# -le 1 ]] || usage

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/mobile/target-dir.sh
source "$root/scripts/mobile/target-dir.sh"
resolve_target_dir check-parity "$root"
cd "$root"

# The walk states and Action::ParityShow are under the debug-only parity-walk feature.
cargo_test=(cargo test --locked -p datalith-native-core --features parity-walk)

case "${1:-}" in
    "")
        "${cargo_test[@]}" --test parity_catalog --test parity_shells --test parity_icons \
            --test parity_assets --test parity_walk
        echo "check-parity: OK"
        ;;
    --debt)
        "${cargo_test[@]}" --quiet --test parity_shells parity_debt -- --ignored --exact --nocapture
        ;;
    *) usage ;;
esac
