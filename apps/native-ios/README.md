# Datalith for iOS

A thin SwiftUI shell over the shared Rust core, `crates/datalith-native-core` (see its README).
The core owns state, rules, strings, settings and the catalog of what the app offers; this app
draws it and provides the platform services (security-scoped folders, share, keyboard). The share
extension uses the core's clip functions with no running app. It has no Open after Save, unlike
Android's: iOS does not let a share extension open its containing app.

## Build

With Xcode 27.2 and XcodeGen on PATH:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cd apps/native-ios
xcodegen
xcodebuild -quiet -scheme Datalith -configuration Debug \
  -destination 'generic/platform=iOS Simulator' -derivedDataPath build CODE_SIGN_IDENTITY=- build
```

Simulator builds use ad hoc signing so Datalith and its share extension receive their App Group
entitlements. For a device, open `Datalith.xcodeproj`, select it and run the Datalith scheme.

Xcode runs `scripts/mobile/build-core.sh` on every build: it builds `libdatalith_native_core.a`
(linked in place from `target/<triple>/<profile>/`), writes `Generated/core/DatalithCore.swift`
with its headers, and the icon assets. Debug builds carry the parity walk; Release
(`-configuration Release`) uses the `mobile-release` profile and has no walk. To rebuild only the
core and bindings: `../../scripts/mobile/build-core.sh ios debug Generated`.

## Test

From `apps/native-ios`, on one simulator at a time:

```sh
xcodebuild -scheme Datalith -configuration Debug -derivedDataPath build \
  -destination 'platform=iOS Simulator,id=<UDID>' CODE_SIGN_IDENTITY=- test
```

This runs `DatalithTests` (hosted) and `DatalithUITests`, whose `ParityWalkTests` writes
`build/parity/ios.json`. Debug launch arguments for manual runs: `-DatalithVault <folder>`,
`-DatalithDocument <path>`, `-defaultOpenMode reading|editing`, `-freshPrefs`.

```sh
BUNDLE=build.mycelium.datalith.native
xcrun simctl install "$UDID" build/Build/Products/Debug-iphonesimulator/Datalith.app
vault=$(scripts/seed-sim-vault.sh "$UDID")
xcrun simctl launch "$UDID" "$BUNDLE" -DatalithVault "$vault"
```

## Parity

From the repository root, `scripts/mobile/check-parity.sh` must pass before a change lands; after
running both walks, `scripts/mobile/check-parity.sh --walk` compares the iOS and Android reports.
The rules (architecture §12): only `Datalith/Parity/` may construct controls and icons, one file
per closed kind of the core plus the generic renderers (`Item`, `SettingsPage`, `Clip`,
`Shortcut`); no UI string or setting lives in the app; platform-only exceptions are listed, with
their Android counterpart, in `scripts/mobile/parity-allow.toml`.
