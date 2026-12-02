#!/bin/bash
set -euo pipefail
app=$(cd "$(dirname "$0")/.." && pwd)
version=$(awk '/^\[workspace.package\]/{package=1; next} package && /^version = /{gsub(/"/,"",$3); print $3; exit}' "$app/../../Cargo.toml")
tag=${DATALITH_RELEASE_TAG:-v$version}
commit=${DATALITH_COMMIT:-$(git -C "$app" rev-parse --short HEAD)}
# iOS requires a numeric bundle version even when the displayed release is a prerelease.
mkdir -p "$app/Generated"
config="$app/Generated/Version.xcconfig"
if [[ ! -f "$config" || "$(cat "$config")" != "MARKETING_VERSION = $version" ]]; then
    printf 'MARKETING_VERSION = %s\n' "$version" > "$config"
fi
file="$app/Generated/BuildIdentity.plist"
plutil -create xml1 "$file"
plutil -insert commit -string "$commit" "$file"
plutil -insert version -string "${tag#v}" "$file"
plutil -insert tag -string "$tag" "$file"
