# Datalith for iOS

A SwiftUI and UIKit app over the shared Rust core, `crates/datalith-native-core` (see its README).
The core provides the functions: commands, settings, rules, content, strings, icons and assets.
This app owns the screens, navigation, presentation and animation, and the platform services
(security-scoped folders, share, keyboard). The share extension uses the core's clip functions with
no running app. It has no Open after Save, unlike Android's: iOS does not let a share extension open
its containing app.

The interface code is the native iOS app's (`feat/native-ios`), file for file, with the core as its
only data source: `Shell` and `ShellPan` (the gesture arbiter), `PaneLayout`, `Sidebar`,
`SearchPanel`, `NoteReader` (with `MarkdownTable`, `PropertyCard`), `NoteEditor` (its
`EditorToolbar` is a `UIToolbar` over the keyboard), `TodoListView`, `TodoSheets`, `BaseView`,
`KanbanView`, `BaseCellField`, `BaseGraphView`, `BrowserSheets`, `ThemeGallery`, `LicensesView`,
`ImageViewer`. `AppModel` keeps only presentation; the domain state comes from `dispatch(Action)`
and the core's snapshots, editing rules from `EditorSession`, bytes and graphs from the data plane.

## Layout

`PaneLayout` is a pure function of the window, the text size, the hinge and the keyboard
(`DatalithTests/PaneLayoutTests.swift`), as the GPUI port laid panes out:

- **drawer**: a phone or a Duo closed upright, a Duo open flat upright (its fold level), a narrow
  iPad window. The sidebar is a drawer over the content; a horizontal swipe opens it.
- **columns**: an iPad, a Duo open flat sideways, a phone sideways at small text sizes. The sidebar
  is docked, 17 body sizes wide, at most 40% of the window and never narrower than its toolbar; the
  content bar's toggle collapses it, and so does a swipe left over it (a swipe right brings it back).
- **book** (half open, fold upright): the sidebar on the left half, the content on the right. No
  toggle; sheets open over the content's half.
- **tabletop** (half open, fold level), the native app's: the note on the upper half; the sidebar on
  the lower half, or, while typing, the keyboard. The editor's keyboard bar then ends the upper half,
  16 points clear of the fold: the Duo opens its keyboard from the fold, so no room is left below it.

The content bar is the system's bottom bar, one system toolbar button per item (`BarItem`): on an
iPhone Duo the system moves it to its vertical bar (closed, and open sideways), as Apple's Duo
guidance places controls; open upright it stays a horizontal bottom bar.

The fold comes from `UIHingeInteraction` (iOS 27.1) and the window's division. Simulators report no
hinge: `-DatalithFold partial|flat|closed` (debug builds) gives one, folding across the middle of
the window's longer side.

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
BUNDLE=build.mycelium.datalith.core
xcrun simctl install "$UDID" build/Build/Products/Debug-iphonesimulator/Datalith.app
vault=$(scripts/seed-sim-vault.sh "$UDID")
xcrun simctl launch "$UDID" "$BUNDLE" -DatalithVault "$vault"
```

## Parity

From the repository root, `scripts/mobile/check-parity.sh` must pass before a change lands; after
running both walks, `scripts/mobile/check-parity.sh --walk` compares the iOS and Android reports.
The rules (architecture §12): parity is per function, every catalog command and setting reachable;
`Datalith/Parity/` holds one file per closed kind of the core, each handling every variant, plus the
generic renderers (`Item`, `SettingsPage`, `Clip`, `Shortcut`) and the icon drawing; the screens
construct their own controls, as the native app's do, but no UI string, icon or setting of their own
lives in the app; platform-only exceptions are listed, with their Android counterpart, in
`scripts/mobile/parity-allow.toml`.
