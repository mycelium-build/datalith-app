import com.android.build.api.variant.HostTestBuilder

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}
fun rustOutput(profile: String) = layout.buildDirectory.dir("generated/rust/$profile")
fun buildRust(profile: String) = tasks.register<Exec>("buildRust${profile.replaceFirstChar(Char::uppercaseChar)}") {
    workingDir(rootDir)
    commandLine("bash", "scripts/build-rust.sh", profile, rustOutput(profile).get().asFile)
    inputs.files(fileTree(rootDir.resolve("ffi")), fileTree(rootDir.resolve("../../assets/themes")) { include("*.json") }, fileTree(rootDir.resolve("../../docs/vault")),
        rootDir.resolve("../../scripts/bundle_docs.rs"), fileTree(rootDir.resolve("../../crates/datalith-core")),
        fileTree(rootDir.resolve("../../crates/datalith-vault")), rootDir.resolve("../../Cargo.lock"),
        rootDir.resolve("../../Cargo.toml"), rootDir.resolve("scripts/build-rust.sh"))
    inputs.property("profile", profile)
    outputs.dir(rustOutput(profile))
}
val notices = tasks.register<Sync>("bundleNotices") {
    from(rootDir.resolve("../..")) {
        include("THIRD-PARTY-NOTICES.md", "LICENSE", "assets/licenses/texts/*.txt",
            "assets/themes/*-LICENSE.txt", "assets/fonts/Pixeloid/LICENSE.txt")
    }
    into(layout.buildDirectory.dir("generated/noticeAssets"))
}
// Icons, logo and fonts come from the desktop's assets/ (architecture §12.8). F4 moves this into
// scripts/mobile/build-core.sh, which runs the same tool; IconAssets.kt joins the Kotlin sources then.
val generatedAssets = layout.buildDirectory.dir("generated/datalith")
val icons = tasks.register<Exec>("generateAssets") {
    workingDir(rootDir)
    commandLine("bash", "../../scripts/mobile/mobile-assets.sh", "android", generatedAssets.get().asFile)
    inputs.files(fileTree(rootDir.resolve("../../assets/icons")), fileTree(rootDir.resolve("../../assets/fonts/Pixeloid")),
        rootDir.resolve("../../assets/logo/stable/datalith.svg"), rootDir.resolve("../../assets/logo/datalith.txt"),
        rootDir.resolve("../../fixtures/parity/manifest.json"),
        fileTree(rootDir.resolve("../../tools/mobile-assets")), rootDir.resolve("../../scripts/mobile/mobile-assets.sh"))
    outputs.dir(generatedAssets)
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
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = signingConfigs.getByName("debug")
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    // The Rust task already stripped release. Leave debug symbols available to the debugger.
    packaging.jniLibs.keepDebugSymbols += "**/libdatalith_android_ffi.so"
    buildFeatures { compose = true; buildConfig = true }
    for (profile in listOf("debug", "release")) {
        sourceSets[profile].apply {
            kotlin.directories.add(rustOutput(profile).get().dir("kotlin").asFile.path)
            jniLibs.directories.add(rustOutput(profile).get().dir("jniLibs").asFile.path)
        }
        val rust = buildRust(profile)
        tasks.matching { it.name == "pre${profile.replaceFirstChar(Char::uppercaseChar)}Build" }
            .configureEach { dependsOn(rust) }
    }
    sourceSets["main"].apply {
        res.directories.add(generatedAssets.get().dir("res").asFile.path)
        assets.directories.add(layout.buildDirectory.dir("generated/noticeAssets").get().asFile.path)
    }
}
androidComponents.beforeVariants(androidComponents.selector().withBuildType("release")) {
    it.hostTests[HostTestBuilder.UNIT_TEST_TYPE]?.enable = true
}
tasks.named("preBuild") { dependsOn(notices, icons) }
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
