# Datalith for Android

A thin Compose shell over the shared Rust core, `crates/datalith-native-core` (see its README).
The core owns state, rules, strings, settings and the catalog of what the app offers; this app
draws it and provides the platform services (storage grants, share, keyboard).

## Set up

Install JDK 17, Android SDK 35, the NDK of `ANDROID_NDK_VERSION` in `scripts/tool-versions.env`
(`sdkmanager "ndk;<version>"`) and cargo-ndk. Add the Rust target with
`rustup target add aarch64-linux-android`. Set `ANDROID_HOME` to the SDK directory.

## Build

From this directory:

- `./gradlew --max-workers=3 :app:assembleDebug` builds debug Kotlin and Rust (with the parity walk).
- `./gradlew --max-workers=3 :app:assembleRelease` builds optimized Kotlin with R8 and resource
  shrinking, and Rust with the `mobile-release` profile.

Gradle runs `scripts/mobile/build-core.sh android <debug|release> app/build/generated/datalith/<variant>`,
which builds `libdatalith_native_core.so`, writes its Kotlin bindings and the icon, logo and font
resources, and packages a stripped copy. It uses the workspace's `target/`, or `CARGO_TARGET_DIR`.
To rebuild only the core and bindings: `../../scripts/mobile/build-core.sh android debug app/build/generated/datalith/debug`.

Release temporarily signs with the local debug keystore. When switching variants, uninstall first
with `adb -s DEVICE uninstall build.mycelium.datalith.native` (this clears preferences and folder
grants), then install `app/build/outputs/apk/<variant>/app-<variant>.apk`.

## Test

- `./gradlew :app:testDebugUnitTest`: JVM tests (effect routing, prefs migration, view helpers).
- `./gradlew :app:connectedDebugAndroidTest`: UI tests on the running emulator or device.
- The parity walk, `ParityWalkTest`, runs with them; Gradle then pulls its report to
  `build/parity/android.json`. Alone: `./gradlew :app:connectedDebugAndroidTest
  -Pandroid.testInstrumentationRunnerArguments.class=build.mycelium.datalith.native.ParityWalkTest`.

## Parity

From the repository root, `scripts/mobile/check-parity.sh` must pass before a change lands; after
running both walks, `scripts/mobile/check-parity.sh --walk` compares the Android and iOS reports.
The rules (architecture §12): only `app/src/main/.../parity/` may construct controls and icons,
one file per closed kind of the core plus the generic renderers (`Item`, `SettingsPage`, `Clip`,
`Shortcut`); no UI string or setting lives in the app; platform-only exceptions are listed, with
their iOS counterpart, in `scripts/mobile/parity-allow.toml`.
