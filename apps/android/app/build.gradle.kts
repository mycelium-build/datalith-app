import groovy.json.JsonSlurper

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// scripts/mobile/build-core.sh builds the core and writes its Kotlin bindings and .so here.
val workspace = rootDir.resolve("../..")
val cargoMetadata = providers.exec {
    workingDir(workspace)
    commandLine("cargo", "metadata", "--no-deps", "--format-version", "1", "--locked")
}.standardOutput.asText.map { JsonSlurper().parseText(it) as Map<*, *> }
val desktopVersion = cargoMetadata.map { metadata ->
    val packages = (metadata["packages"] as List<*>).filterIsInstance<Map<*, *>>()
    packages.single { it["name"] == "datalith-mobile" }["version"] as String
}
fun coreOutput(mode: String) = layout.buildDirectory.dir("generated/core/$mode").get().asFile

android {
    namespace = "build.mycelium.datalith"
    compileSdk = 37
    defaultConfig {
        applicationId = "build.mycelium.datalith.mobile"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        minSdk = 29
        targetSdk = 37
        versionCode = 1
        versionName = desktopVersion.get()
        ndk { abiFilters += "arm64-v8a" }
    }
    sourceSets["main"].apply {
        assets.directories.add(layout.buildDirectory.dir("generated/brand/assets").get().asFile.path)
        res.directories.add(layout.buildDirectory.dir("generated/brand/res").get().asFile.path)
    }
    buildFeatures { compose = true }
    if (providers.gradleProperty("localRelease").isPresent) {
        buildTypes.getByName("release").signingConfig = signingConfigs.getByName("debug")
    }
    // build-core.sh already stripped the library's debug info.
    packaging.jniLibs.keepDebugSymbols += "**/libdatalith_mobile.so"
    lint {
        warningsAsErrors = true
        // Versions are Renovate's and the core is built for arm64 only.
        disable += setOf(
            "GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion", "OldTargetApi",
            "ChromeOsAbiSupport",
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

val bundleBrand by tasks.registering(Sync::class) {
    from(workspace.resolve("apps/ios/ShareExtension/PageMetadata.js")) { into("assets") }
    from(workspace.resolve("assets")) {
        include("fonts/*/*.txt", "logo/datalith.txt")
        into("assets")
    }
    from(workspace.resolve("assets/fonts")) {
        include("*/*.ttf")
        eachFile { path = "res/font/" + name.lowercase().replace('-', '_') }
        includeEmptyDirs = false
    }
    into(layout.buildDirectory.dir("generated/brand"))
}
tasks.named("preBuild") { dependsOn(bundleBrand) }

kotlin { compilerOptions { allWarningsAsErrors = true } }

// JVM tests call the same UniFFI bindings as the app, using the host library.
val buildTestCore by tasks.registering(Exec::class) {
    workingDir(workspace)
    commandLine("cargo", "rustc", "--locked", "-p", "datalith-mobile", "--lib", "--crate-type", "cdylib")
}
tasks.withType<Test>().configureEach {
    dependsOn(buildTestCore)
    val host = file(cargoMetadata.get()["target_directory"] as String).resolve("debug")
    inputs.file(host.resolve(System.mapLibraryName("datalith_mobile")))
    systemProperty("jna.library.path", host.path)
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.11.01"))
    implementation("androidx.compose.material3:material3:1.5.0")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    testImplementation("junit:junit:4.13.2")
    testRuntimeOnly("net.java.dev.jna:jna:5.19.1@jar")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("junit:junit:4.13.2")
}
