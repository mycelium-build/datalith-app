# Datalith for Android

Install JDK 17, Android SDK 35, the NDK of `ANDROID_NDK_VERSION` in `scripts/tool-versions.env`
(`sdkmanager "ndk;<version>"`) and cargo-ndk. Add the Rust target with
`rustup target add aarch64-linux-android`. Set `ANDROID_HOME` to the SDK directory.

From this directory, build the arm64 APK with one of these commands.

- `./gradlew --max-workers=3 :app:assembleDebug` builds debug Kotlin and Rust.
- `./gradlew --max-workers=3 :app:assembleRelease` builds optimized Kotlin with R8 and resource shrinking, and Rust with the `mobile-release` profile.

Gradle runs `scripts/mobile/build-core.sh android <debug|release>`, which builds the one Rust library,
`libdatalith_native_core.so` (the core and, until the migration ends, the old FFI crate), writes its
Kotlin bindings and the icon, logo and font resources, and packages a stripped copy. The build uses
the workspace's `target/` directory, or `CARGO_TARGET_DIR` when set.

Both variants use `build.mycelium.datalith.native`. Release temporarily uses the
local Android debug keystore for performance testing. When switching variants,
uninstall the previous build with `adb -s DEVICE uninstall build.mycelium.datalith.native`.
This clears app preferences and folder grants. Install the desired APK with
`adb -s DEVICE install app/build/outputs/apk/release/app-release.apk`, or use
`app/build/outputs/apk/debug/app-debug.apk` for debug.
