plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// scripts/mobile/build-core.sh builds the core and writes its Kotlin bindings and .so here.
val workspace = rootDir.resolve("../..")
fun coreOutput(mode: String) = layout.buildDirectory.dir("generated/core/$mode").get().asFile

android {
    namespace = "build.mycelium.datalith"
    compileSdk = 35
    defaultConfig {
        applicationId = "build.mycelium.datalith"
        minSdk = 29
        targetSdk = 35
        versionCode = 1
        versionName = "0.1"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += "arm64-v8a" }
    }
    buildFeatures { compose = true }
    // build-core.sh already stripped the library's debug info.
    packaging.jniLibs.keepDebugSymbols += "**/libdatalith_mobile.so"
    lint {
        warningsAsErrors = true
        // Versions are Renovate's, the core is built for arm64 only, and the launcher icon comes
        // with the design system.
        disable += setOf(
            "GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion", "OldTargetApi",
            "ChromeOsAbiSupport", "MissingApplicationIcon",
        )
    }
    for (mode in listOf("debug", "release")) {
        sourceSets[mode].apply {
            kotlin.directories.add(coreOutput(mode).resolve("kotlin").path)
            jniLibs.directories.add(coreOutput(mode).resolve("jniLibs").path)
        }
        val buildCore = tasks.register<Exec>("buildCore${mode.replaceFirstChar(Char::uppercaseChar)}") {
            commandLine("bash", workspace.resolve("scripts/mobile/build-core.sh"), "android", mode, coreOutput(mode))
            outputs.dir(coreOutput(mode))
            outputs.upToDateWhen { false } // cargo decides what to rebuild
        }
        tasks.matching { it.name == "pre${mode.replaceFirstChar(Char::uppercaseChar)}Build" }
            .configureEach { dependsOn(buildCore) }
    }
}

kotlin { compilerOptions { allWarningsAsErrors = true } }

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.05.01"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    androidTestImplementation(platform("androidx.compose:compose-bom:2025.05.01"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test:runner:1.6.2")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
