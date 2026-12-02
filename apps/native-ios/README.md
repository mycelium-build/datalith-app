# Datalith for iOS

From the repository root, with Xcode 27.2 and XcodeGen on PATH:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cd apps/native-ios
xcodegen
xcodebuild -quiet -scheme Datalith -configuration Debug \
  -destination 'generic/platform=iOS Simulator' -derivedDataPath build CODE_SIGN_IDENTITY=- build
```

Simulator builds use ad hoc signing so Datalith and its Share Extension receive their App Group entitlements.

Run the iPad UI suite on the allocated simulator from `apps/native-ios`:

```sh
xcodebuild -scheme Datalith -configuration Debug -derivedDataPath build \
  -destination 'platform=iOS Simulator,id=FB05123B-9E58-47F8-8420-B2747C8E8481' \
  -parallel-testing-enabled NO -only-testing:DatalithUITests CODE_SIGN_IDENTITY=- test
```

Open the allocated device in T3 with `device_open`. Use the absolute command it returns as `AGENT_DEVICE`. Run one simulator at a time.

```sh
UDID=26FAEBF4-DE79-43E0-BD16-07917F510538
# For the iPad use UDID=FB05123B-9E58-47F8-8420-B2747C8E8481
BUNDLE=build.mycelium.datalith.native
xcrun simctl install "$UDID" build/Build/Products/Debug-iphonesimulator/Datalith.app
"$AGENT_DEVICE" open "$BUNDLE"
vault=$(scripts/seed-sim-vault.sh "$UDID")
"$AGENT_DEVICE" open "$BUNDLE" --relaunch --launch-args=-DatalithVault --launch-args="$vault"
```

To run on a connected iPhone or iPad, select the device in Xcode and run the Datalith scheme.

```sh
open Datalith.xcodeproj
```

Xcode builds the Rust core on every build through `scripts/mobile/build-core.sh` and links
`target/<triple>/mobile-dev/libdatalith_native_core.a` in place. To regenerate just the library and
the Swift bindings (both namespaces: `DatalithCore.swift` and, until the migration ends,
`DatalithBindings.swift`, with their headers in `Generated/core`, which the script replaces as one
generation):

```sh
../../scripts/mobile/build-core.sh ios debug Generated
```
