plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}
val generatedRust = layout.buildDirectory.dir("generated/rust")
val rust = tasks.register<Exec>("buildRust") {
    workingDir(rootDir)
    commandLine("bash", "scripts/build-rust.sh")
    inputs.files(fileTree(rootDir.resolve("ffi")), fileTree(rootDir.resolve("../../assets/themes")) { include("*.json") }, fileTree(rootDir.resolve("../../docs/vault")),
        rootDir.resolve("../../scripts/bundle_docs.rs"), fileTree(rootDir.resolve("../../crates/datalith-core")),
        fileTree(rootDir.resolve("../../crates/datalith-vault")), rootDir.resolve("../../Cargo.lock"),
        rootDir.resolve("../../Cargo.toml"), rootDir.resolve("scripts/build-rust.sh"))
    outputs.dir(generatedRust)
}
val notices = tasks.register<Sync>("bundleNotices") {
    from(rootDir.resolve("../..")) {
        include("THIRD-PARTY-NOTICES.md", "LICENSE", "assets/licenses/texts/*.txt",
            "assets/themes/*-LICENSE.txt", "assets/fonts/Pixeloid/LICENSE.txt")
    }
    into(layout.buildDirectory.dir("generated/noticeAssets"))
}
val fonts = tasks.register<Sync>("bundleFonts") {
    from(rootDir.resolve("../../assets/fonts/Pixeloid/PixeloidSans-Bold.ttf")) {
        rename { "pixeloid_bold.ttf" }
        into("font")
    }
    into(layout.buildDirectory.dir("generated/fontRes"))
}
android {
    namespace = "build.mycelium.datalith.android"
    compileSdk = 35
    defaultConfig {
        applicationId = "build.mycelium.datalith.native"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        minSdk = 29
        targetSdk = 35
        versionCode = 1
        versionName = "0.1"
        ndk { abiFilters += "arm64-v8a" }
    }
    // cargo-ndk also exports Turso's standalone SDKs. The vault links Turso statically.
    packaging.jniLibs.excludes += setOf("**/libturso_sdk_kit.so", "**/libturso_sync_sdk_kit.so")
    buildFeatures { compose = true; buildConfig = true }
    sourceSets["main"].apply {
        kotlin.directories.add(generatedRust.get().dir("kotlin").asFile.path)
        jniLibs.directories.add(generatedRust.get().dir("jniLibs").asFile.path)
        res.directories.add(layout.buildDirectory.dir("generated/fontRes").get().asFile.path)
        assets.directories.add(layout.buildDirectory.dir("generated/noticeAssets").get().asFile.path)
    }
}
tasks.named("preBuild") { dependsOn(rust, notices, fonts) }
dependencies {
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
    androidTestImplementation(platform("androidx.compose:compose-bom:2025.05.01"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("junit:junit:4.13.2")
    implementation(platform("androidx.compose:compose-bom:2025.05.01"))
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material3:material3-window-size-class")
    implementation("androidx.window:window:1.3.0")
    implementation("androidx.customview:customview:1.2.0")
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.0")
    implementation("androidx.datastore:datastore-preferences:1.1.7")
    implementation("net.java.dev.jna:jna:5.17.0@aar")
}
