# shellcheck shell=bash
# Sourced by build-core.sh and mobile-assets.sh: the one cargo target directory of a worktree.
#
#   resolve_target_dir <tool name> <repo root>
#
# Sets and exports CARGO_TARGET_DIR (and target_dir) to the physical path of $CARGO_TARGET_DIR,
# or of <repo root>/target when it is unset. A relative path is the caller's, as cargo reads it.
# Refuses a directory inside apps/: checked on the path with `.` and `..` folded (so
# `apps/native-ios/../../target`, Xcode's $SRCROOT/../../target, is the repository's target) before
# anything is created, then on the physical path, which catches symlinks into apps/.

resolve_target_dir() {
    local tool=$1 root=$2 path part
    path=${CARGO_TARGET_DIR:-$root/target}
    [[ "$path" == /* ]] || path="$PWD/$path"
    local -a split parts=()
    IFS=/ read -r -a split <<<"$path"
    for part in "${split[@]}"; do
        case "$part" in
            "" | .) ;;
            ..) [[ ${#parts[@]} -eq 0 ]] || unset 'parts[${#parts[@]}-1]' ;;
            *) parts+=("$part") ;;
        esac
    done
    [[ ${#parts[@]} -gt 0 ]] || { echo "$tool: CARGO_TARGET_DIR may not be /" >&2; exit 1; }
    path=$(IFS=/ && echo "/${parts[*]}")
    _reject_apps_target "$tool" "$path" "$root"
    # The physical path, from the deepest folder that exists: nothing is created inside apps/
    # through a symlink either.
    local existing=$path rest=
    while [[ ! -d "$existing" ]]; do
        rest="/${existing##*/}$rest"
        existing=${existing%/*}
        existing=${existing:-/}
    done
    local physical_root
    physical_root=$(cd "$root" && pwd -P)
    _reject_apps_target "$tool" "$(cd "$existing" && pwd -P)$rest" "$physical_root"
    mkdir -p "$path"
    target_dir=$(cd "$path" && pwd -P)
    _reject_apps_target "$tool" "$target_dir" "$physical_root"
    export CARGO_TARGET_DIR=$target_dir
}

_reject_apps_target() { # <tool> <path> <root>
    case "$2/" in
        "$3/apps/"*)
            echo "$1: CARGO_TARGET_DIR ($2) must not be inside apps/" >&2
            exit 1
            ;;
    esac
}
