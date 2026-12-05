#!/usr/bin/env bash
# The host part of the parity contract (architecture §12.7): the parity_* tests of
# datalith-native-core. Run by every milestone and by CI's rust job.
#
# Parity is per function (architecture §12): every command and setting of the catalog is reachable
# on both shells, and every closed kind is handled exhaustively. Where a shell places an entry, in
# which container and order, is its own: no check compares screens surface by surface or in order.
#
#   check-parity.sh         fails on a stale manifest, an unplaced command, a missing or unused
#                           string, a platform or target read outside capabilities, a registry
#                           file that misses a variant, holds a catch-all or a stub, or routes an
#                           effect to nothing, private UI in a shell (a control or an icon outside
#                           the registry, a UI string, a setting kept by the shell), a string
#                           resource or table of a shell's own, a legacy count that rose or fell
#                           (scripts/mobile/parity-baseline.toml), an exception not bound to one
#                           line in each shell (parity-allow.toml), a function (command or
#                           setting) no walk step, settings row or shortcut reaches on a platform,
#                           a walk step whose functions differ between platforms, an asset
#                           committed under apps/, a missing or stale icon
#   check-parity.sh --debt  prints what each shell still owes: registry variants, legacy files and
#                           their counts, private UI. It never fails; the A and I briefs start here.
#   check-parity.sh --walk  compares the device walk reports (apps/native-ios/build/parity/ios.json
#                           from ParityWalkTests, apps/native-android/build/parity/android.json from
#                           ParityWalkTest) with each other and with the manifest: per step, the
#                           same set of entries (key, label, enabled), wherever each app placed
#                           them. A missing or stale report fails. Run after the walk on each
#                           device.
#
# When a legacy file loses findings, lower its counts with
#   PARITY_BASELINE=lower scripts/mobile/check-parity.sh
# which only ever lowers (refused under CI).
set -euo pipefail

usage() {
    echo "usage: $0 [--debt|--walk]" >&2
    exit 2
}
[[ $# -le 1 ]] || usage

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/mobile/target-dir.sh
source "$root/scripts/mobile/target-dir.sh"
resolve_target_dir check-parity "$root"
cd "$root"

# The legacy ratchet compares the baseline with every committed version of it. When the oldest
# commit that touches it is a shallow boundary, older versions are cut off and a raised count could
# pass, so CI (which must check out the full history) refuses that.
if [[ -n "${CI:-}" ]]; then
    oldest=$(git log --format=%H -- scripts/mobile/parity-baseline.toml | tail -n 1)
    shallow=$(git rev-parse --git-path shallow)
    if [[ -n "$oldest" && -f "$shallow" ]] && grep -qx "$oldest" "$shallow"; then
        echo "check-parity: the baseline's history is cut by a shallow clone (checkout fetch-depth: 0)" >&2
        exit 1
    fi
fi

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
    --walk)
        "${cargo_test[@]}" --test parity_walk parity_walk_reports_match -- --ignored --exact
        echo "check-parity --walk: OK"
        ;;
    *) usage ;;
esac
