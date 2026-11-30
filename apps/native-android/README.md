# Datalith for Android

Install JDK 17, Android SDK 35, NDK r27 and cargo-ndk. Add the Rust target with
`rustup target add aarch64-linux-android`. Set `ANDROID_HOME` to the SDK directory.

From this directory run `./gradlew :app:assembleDebug` to build the arm64 APK.
Gradle builds Rust and generates the matching Kotlin bindings before compiling the app.
Install with `adb -s DEVICE install -r app/build/outputs/apk/debug/app-debug.apk`.
