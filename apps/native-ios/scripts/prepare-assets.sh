#!/bin/bash
set -euo pipefail
app=$(cd "$(dirname "$0")/.." && pwd)
assets="$app/Generated/Icons.xcassets"
mkdir -p "$assets"
printf '%s\n' '{"info":{"author":"xcode","version":1}}' > "$assets/Contents.json"
for icon in share arrow-up-right arrow-left arrow-right base check chevron-down chevron-right file folder folder-open gear image note pen search todo undo sidebar folder-plus note-plus lock close funnel inbox graph maximize menu layout-dashboard; do
    source="$app/../../assets/icons/$icon.svg"
    [[ -f "$source" ]] || source="$app/Icons/$icon.svg"
    dest="$assets/$icon.imageset"
    mkdir -p "$dest"
    cp "$source" "$dest/icon.svg"
    cat > "$dest/Contents.json" <<'JSON'
{"images":[{"filename":"icon.svg","idiom":"universal"}],"info":{"author":"xcode","version":1},"properties":{"preserves-vector-representation":true,"template-rendering-intent":"template"}}
JSON
done

mkdir -p "$assets/AboutIcon.imageset"
cp "$app/../../assets/logo/stable/datalith.png" "$assets/AboutIcon.imageset/icon.png"
cat > "$assets/AboutIcon.imageset/Contents.json" <<'JSON'
{"images":[{"filename":"icon.png","idiom":"universal"}],"info":{"author":"xcode","version":1}}
JSON
"$app/scripts/build-identity.sh"
