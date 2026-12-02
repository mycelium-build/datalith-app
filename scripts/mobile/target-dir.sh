# shellcheck shell=bash
# Sourced by build-core.sh and mobile-assets.sh: the one cargo target directory of a worktree.
#
#   resolve_target_dir <tool name> <repo root>
#
# Sets and exports CARGO_TARGET_DIR (and target_dir) to the physical path of $CARGO_TARGET_DIR,
# or of <repo root>/target when it is unset. A relative path is the caller's, as cargo reads it.
# Refuses a directory inside apps/, before anything is created:
# - the path is resolved one component at a time, the existing ones physically (a symlink is
#   followed before a later `..` applies), so `cache/../build` with `cache` a symlink is the
#   directory the kernel would reach, and `apps/native-ios/../../target` (Xcode's
#   $SRCROOT/../../target) is the repository's target;
# - every existing ancestor is compared with apps/ by identity (`-ef`: device and inode), so a
#   case-insensitive volume's `Apps/` or a second link to apps/ is caught too. The missing rest is
#   then created under that checked directory.

resolve_target_dir() {
    local tool=$1 root=$2 path part apps
    apps="$root/apps"
    path=${CARGO_TARGET_DIR:-$root/target}
    [[ "$path" == /* ]] || path="$PWD/$path"
    # $existing: the physical directory reached so far; $missing: what follows it, not there yet.
    local existing=/ next
    local -a split missing=()
    IFS=/ read -r -a split <<<"$path"
    for part in "${split[@]}"; do
        case "$part" in
            "" | .) ;;
            ..)
                if [[ ${#missing[@]} -gt 0 ]]; then
                    unset 'missing[${#missing[@]}-1]'
                else
                    existing=$(cd "$existing/.." && pwd -P)
                fi
                ;;
            *)
                next="${existing%/}/$part"
                if [[ ${#missing[@]} -eq 0 && -d "$next" ]]; then
                    existing=$(cd "$next" && pwd -P)
                elif [[ ${#missing[@]} -eq 0 && ( -e "$next" || -L "$next" ) ]]; then
                    echo "$tool: CARGO_TARGET_DIR ($path): $next is not a directory" >&2
                    exit 1
                else
                    missing+=("$part")
                fi
                ;;
        esac
    done
    if [[ ${#missing[@]} -eq 0 && "$existing" == / ]]; then
        echo "$tool: CARGO_TARGET_DIR may not be /" >&2
        exit 1
    fi
    _reject_apps_target "$tool" "$path" "$existing" "$apps"
    path=$existing
    if [[ ${#missing[@]} -gt 0 ]]; then
        path="${existing%/}/$(IFS=/ && echo "${missing[*]}")"
        mkdir -p "$path"
    fi
    target_dir=$(cd "$path" && pwd -P)
    # Again on what now exists, in case something appeared meanwhile.
    _reject_apps_target "$tool" "$path" "$target_dir" "$apps"
    export CARGO_TARGET_DIR=$target_dir
}

_reject_apps_target() { # <tool> <path as given> <existing physical directory> <apps>
    local dir=$3
    while :; do
        if [[ "$dir" -ef "$4" ]]; then
            echo "$1: CARGO_TARGET_DIR ($2) must not be inside apps/" >&2
            exit 1
        fi
        [[ "$dir" != / ]] || return 0
        dir=${dir%/*}
        dir=${dir:-/}
    done
}
