#!/usr/bin/env bash
# Proves one function on one platform: builds the app, runs that function's UI test (the path a
# person takes) on the given simulator or emulator, and keeps its screenshots before and after.
#
#   scripts/mobile/prove.sh ios <Function> <simulator UDID> <evidence dir>
#   scripts/mobile/prove.sh android <Function> <emulator serial> <evidence dir>
#
# <Function> is a case of the core's Function enum, such as OpenDocumentation. The device is the
# caller's own, already booted: this script never creates, boots or deletes one.
set -euo pipefail

[[ $# -eq 4 ]] || { echo "usage: $0 <ios|android> <Function> <device> <evidence dir>" >&2; exit 2; }
platform=$1
function=$2
device=$3
mkdir -p "$4"
evidence=$(cd "$4" && pwd)/$platform-$function
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
rm -rf "$evidence" "$evidence.xcresult"

case "$platform" in
    ios)
        cd "$root/apps/ios"
        xcodegen generate --quiet
        xcodebuild -quiet -project Datalith.xcodeproj -scheme Datalith -destination "id=$device" \
            -derivedDataPath build/DerivedData -resultBundlePath "$evidence.xcresult" \
            -only-testing "DatalithUITests/FunctionTests/test$function" test
        xcrun xcresulttool export attachments --path "$evidence.xcresult" --output-path "$evidence"
        # Named after the test's attachments, as on Android: before.png, after.png.
        paste <(sed -n 's/.*"exportedFileName" : "\(.*\)".*/\1/p' "$evidence/manifest.json") \
            <(sed -n 's/.*"suggestedHumanReadableName" : "\([a-z]*\)_.*/\1/p' "$evidence/manifest.json") |
            while read -r file name; do mv "$evidence/$file" "$evidence/$name.png"; done
        ;;
    android)
        cd "$root/apps/android"
        export ANDROID_SERIAL=$device
        adb=${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb
        app=build.mycelium.datalith
        ./gradlew --quiet installDebug installDebugAndroidTest
        "$adb" shell run-as "$app" rm -rf files/evidence
        test="$app.FunctionTests#$(tr '[:upper:]' '[:lower:]' <<<"${function:0:1}")${function:1}"
        output=$("$adb" shell am instrument -w -e class "$test" "$app.test/androidx.test.runner.AndroidJUnitRunner")
        echo "$output"
        grep -q '^OK (1 test)' <<<"$output"
        mkdir -p "$evidence"
        for shot in before after; do
            "$adb" exec-out run-as "$app" cat "files/evidence/$shot.png" >"$evidence/$shot.png"
        done
        ;;
    *) echo "prove: unknown platform $platform" >&2; exit 2 ;;
esac
echo "prove: $function passed on $platform; evidence in $evidence"
