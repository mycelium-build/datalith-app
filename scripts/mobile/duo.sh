#!/usr/bin/env bash
# Builds the iPhone app, installs it on the connected iPhone Duo, launches it, and prints how long
# each part took. Incremental: nothing is ever cleaned, and unchanged Rust is not rebuilt.
#
#   scripts/mobile/duo.sh             # build, install, launch
#   scripts/mobile/duo.sh --register  # same, and lets Xcode register the app with Apple
#   scripts/mobile/duo.sh --unsigned  # only compile for the phone, without signing or a phone
#
# The phone and the Apple team are found on this Mac. To choose them, set DATALITH_DEVICE (a UDID)
# or DATALITH_TEAM in the environment or in apps/ios/local.env, which git ignores.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$root/apps/ios"
core_library=$root/target/aarch64-apple-ios/release/libdatalith_mobile.a
app_id=build.mycelium.datalith.duo
app=build/DerivedData/Build/Products/Debug-iphoneos/DatalithDuo.app

register=false
signed=true
case "${1:-}" in
    "") ;;
    --register) register=true ;;
    --unsigned) signed=false ;;
    *) echo "usage: $0 [--register|--unsigned]" >&2; exit 2 ;;
esac

find_device() {
    local list status=0
    list=$(mktemp)
    xcrun devicectl list devices --quiet --json-output "$list" >/dev/null
    # iPhone19,4 is the iPhone Duo.
    /usr/bin/python3 - "$list" <<'PY' || status=$?
import json, sys
phones = [d["hardwareProperties"]["udid"] for d in json.load(open(sys.argv[1]))["result"]["devices"]
          if d["hardwareProperties"].get("productType") == "iPhone19,4"
          and d["hardwareProperties"].get("reality") == "physical"
          and d["connectionProperties"].get("tunnelState") != "unavailable"]
if len(phones) != 1:
    sys.exit(f"duo: {len(phones)} iPhone Duo connected, expected 1. Plug it in and unlock it, or set DATALITH_DEVICE.")
print(phones[0])
PY
    rm -f "$list"
    return $status
}

# The team is the organisational unit of the Apple Development certificates in the keychain.
find_team() {
    local teams
    teams=$(security find-certificate -a -c "Apple Development" -p | awk '
        /BEGIN CERT/ { cert = "" }
        { cert = cert $0 "\n" }
        /END CERT/ { cmd = "openssl x509 -noout -subject -nameopt multiline"; printf "%s", cert | cmd; close(cmd) }' |
        sed -n 's/^ *organizationalUnitName *= //p' | sort -u)
    if [[ $(grep -c . <<<"$teams") -ne 1 ]]; then
        echo "duo: no single Apple team in the keychain. Set DATALITH_TEAM in apps/ios/local.env." >&2
        return 1
    fi
    echo "$teams"
}

times=()
timed() {
    local name=$1 start end
    shift
    start=$(perl -MTime::HiRes=time -e 'print time')
    "$@"
    end=$(perl -MTime::HiRes=time -e 'print time')
    times+=("$(perl -e 'printf "%-8s %6.1f s", $ARGV[0], $ARGV[2] - $ARGV[1]' "$name" "$start" "$end")")
}

# Everything the core is built from. Not left to cargo alone: the core embeds the Git revision, so
# cargo rebuilds it after every commit, even one that only touches Swift.
core_inputs() {
    git -C "$root" ls-files -z --cached --others --exclude-standard -- crates tools assets docs/vault \
        Cargo.toml Cargo.lock .cargo rust-toolchain.toml CHANNEL LICENSE LICENSING.md THIRD-PARTY-NOTICES.md \
        scripts/bundle_docs.rs scripts/mobile/build-core.sh |
        (cd "$root" && xargs -0 shasum -a 256 2>/dev/null || true) | shasum -a 256
}

bindings_ready() {
    [[ -s "$1/DatalithMobile.swift" && -s "$1/include/DatalithMobileFFI.h" && -s "$1/include/module.modulemap" ]]
}

build_core() {
    local inputs
    inputs=$(core_inputs)
    if bindings_ready build/core && [[ -s $core_library && $(cat build/core.inputs 2>/dev/null) == "$inputs" ]]; then
        return
    fi
    PLATFORM_NAME=iphoneos IPHONEOS_DEPLOYMENT_TARGET=27.0 \
        "$root/scripts/mobile/build-core.sh" ios release "$PWD/build/core-new"
    bindings_ready build/core-new || { echo "duo: incomplete bindings in build/core-new, keeping build/core" >&2; return 1; }
    # Copy only what changed, so that Xcode does not recompile identical bindings.
    mkdir -p build/core
    rsync -rc --delete build/core-new/ build/core/
    bindings_ready build/core || { echo "duo: incomplete bindings after rsync" >&2; return 1; }
    echo "$inputs" >build/core.inputs
}

build_app() {
    xcodegen generate --quiet --use-cache
    xcodebuild -quiet -project DatalithDuo.xcodeproj -scheme DatalithDuo -configuration Debug \
        -destination 'generic/platform=iOS' -derivedDataPath build/DerivedData "$@" build
}

signing=(CODE_SIGNING_ALLOWED=NO)
if $signed; then
    # shellcheck source=/dev/null
    [[ -f local.env ]] && source local.env
    device=${DATALITH_DEVICE:-$(find_device)}
    team=${DATALITH_TEAM:-$(find_team)}
    signing=("DEVELOPMENT_TEAM=$team")
    if $register; then signing+=(-allowProvisioningUpdates); fi
fi

timed Rust build_core
timed Xcode build_app "${signing[@]}"
if $signed; then
    timed Install xcrun devicectl device install app --quiet --device "$device" "$app"
    timed Launch xcrun devicectl device process launch --quiet --terminate-existing --device "$device" "$app_id"
fi
printf '%s\n' "${times[@]}"
