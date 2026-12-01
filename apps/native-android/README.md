# Datalith for Android

Install JDK 17, Android SDK 35, NDK r27 and cargo-ndk. Add the Rust target with
`rustup target add aarch64-linux-android`. Set `ANDROID_HOME` to the SDK directory.

From this directory, build the arm64 APK with one of these commands.

- `./gradlew --max-workers=3 :app:assembleDebug` builds debug Kotlin and Rust.
- `./gradlew --max-workers=3 :app:assembleRelease` builds optimized Kotlin with R8 and resource shrinking, and Rust with Cargo's release profile. It strips the packaged Rust library after generating its UniFFI bindings.

The build uses the workspace's `target/` directory, or `CARGO_TARGET_DIR` when set.

Both variants use `build.mycelium.datalith.native`. Release temporarily uses the
local Android debug keystore for performance testing. When switching variants,
uninstall the previous build with `adb -s DEVICE uninstall build.mycelium.datalith.native`.
This clears app preferences and folder grants. Install the desired APK with
`adb -s DEVICE install app/build/outputs/apk/release/app-release.apk`, or use
`app/build/outputs/apk/debug/app-debug.apk` for debug.
