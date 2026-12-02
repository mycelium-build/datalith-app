import com.android.build.api.variant.HostTestBuilder

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}
// scripts/mobile/build-core.sh builds the one Rust library (the core and, until X1, the old FFI
// crate) and writes its Kotlin bindings, the stripped jniLibs/arm64-v8a .so, and the icon, logo and
// font resources with IconAssets.kt, from the desktop's assets/ (architecture §4.2, §12.8).
val workspace = rootDir.resolve("../..")
fun coreOutput(profile: String) = layout.buildDirectory.dir("generated/datalith/$profile")
fun buildCore(profile: String) = tasks.register<Exec>("buildCore${profile.replaceFirstChar(Char::uppercaseChar)}") {
    workingDir(workspace)
    commandLine("bash", "scripts/mobile/build-core.sh", "android", profile, coreOutput(profile).get().asFile)
    inputs.files(fileTree(workspace.resolve("crates")) { exclude("**/target/**") },
        fileTree(rootDir.resolve("ffi")), fileTree(workspace.resolve("tools")),
        fileTree(workspace.resolve("scripts/mobile")), workspace.resolve("scripts/bundle_docs.rs"),
        fileTree(workspace.resolve("docs/vault")), fileTree(workspace.resolve("assets/themes")) { include("*.json") },
        fileTree(workspace.resolve("assets/icons")), fileTree(workspace.resolve("assets/fonts/Pixeloid")),
        workspace.resolve("assets/logo/stable/datalith.svg"), workspace.resolve("assets/logo/datalith.txt"),
        workspace.resolve("fixtures/parity/manifest.json"), workspace.resolve("Cargo.lock"),
        workspace.resolve("Cargo.toml"), workspace.resolve("rust-toolchain.toml"),
        workspace.resolve(".cargo/config.toml"))
    inputs.property("profile", profile)
    // The NDK build-core.sh selects: ANDROID_NDK_HOME when set, else tool-versions.env's version.
    inputs.property("ndkVersion", providers.fileContents(
        layout.projectDirectory.file("../../../scripts/tool-versions.env")).asText
        .map { Regex("(?m)^ANDROID_NDK_VERSION=(.*)$").find(it)?.groupValues?.get(1).orEmpty() })
    inputs.property("ndkHome", providers.environmentVariable("ANDROID_NDK_HOME").orElse(""))
    outputs.dir(coreOutput(profile))
}
val notices = tasks.register<Sync>("bundleNotices") {
    from(rootDir.resolve("../..")) {
        include("THIRD-PARTY-NOTICES.md", "LICENSE", "assets/licenses/texts/*.txt",
            "assets/themes/*-LICENSE.txt", "assets/fonts/Pixeloid/LICENSE.txt")
    }
    into(layout.buildDirectory.dir("generated/noticeAssets"))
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
    // build-core.sh already stripped the library (debug info in debug, unneeded symbols in release).
    packaging.jniLibs.keepDebugSymbols += "**/libdatalith_native_core.so"
    buildFeatures { compose = true; buildConfig = true }
    for (profile in listOf("debug", "release")) {
        sourceSets[profile].apply {
            // core/ is one generation of bindings and library, swapped at once by build-core.sh.
            kotlin.directories.add(coreOutput(profile).get().dir("core/kotlin").asFile.path)
            kotlin.directories.add(coreOutput(profile).get().dir("kotlin").asFile.path)
            jniLibs.directories.add(coreOutput(profile).get().dir("core/jniLibs").asFile.path)
            res.directories.add(coreOutput(profile).get().dir("res").asFile.path)
        }
        val core = buildCore(profile)
        tasks.matching { it.name == "pre${profile.replaceFirstChar(Char::uppercaseChar)}Build" }
            .configureEach { dependsOn(core) }
    }
    sourceSets["main"].apply {
        assets.directories.add(layout.buildDirectory.dir("generated/noticeAssets").get().asFile.path)
    }
}
androidComponents.beforeVariants(androidComponents.selector().withBuildType("release")) {
    it.hostTests[HostTestBuilder.UNIT_TEST_TYPE]?.enable = true
}
tasks.named("preBuild") { dependsOn(notices) }
// ParityWalkTest writes its report as the shell user, so it outlives the app's uninstall; this
// brings it to build/parity/android.json for check-parity.sh --walk (architecture §12.7). The
// device is ANDROID_SERIAL's when several are attached.
val pullParityReport = tasks.register<Exec>("pullParityReport") {
    val report = rootProject.layout.buildDirectory.file("parity/android.json").get().asFile
    val adb = androidComponents.sdkComponents.adb
    doFirst {
        report.parentFile.mkdirs()
        commandLine(adb.get().asFile.path, "pull", "/data/local/tmp/datalith-parity/android.json", report.path)
    }
    isIgnoreExitValue = true
}
tasks.matching { it.name == "connectedDebugAndroidTest" }.configureEach { finalizedBy(pullParityReport) }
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
