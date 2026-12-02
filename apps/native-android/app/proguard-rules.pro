# JNI dispatch and UniFFI's JNA structures, callbacks, and Rust symbol names are
# discovered at runtime. Preserve their ABI while R8 optimizes the Compose app.
-keep class com.sun.jna.** { *; }
-keep class uniffi.datalith_android_ffi.** { *; }
-keep class build.mycelium.datalith.core.** { *; }
-keepattributes *Annotation*,InnerClasses,EnclosingMethod,Signature

# JNA also ships desktop window-handle APIs. Android never calls these AWT methods.
-dontwarn java.awt.Component
-dontwarn java.awt.GraphicsEnvironment
-dontwarn java.awt.HeadlessException
-dontwarn java.awt.Window
