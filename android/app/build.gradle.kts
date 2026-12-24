plugins {
    id("com.android.application")
}

// One app: Voiceo's dictation (src/main) plus the Buddy assistant (../buddy, Apache-2.0, see ../buddy/LICENSE and
// NOTICE). The Java namespace stays Buddy's (app.buddy.assistant) so upstream changes still apply; the installed app
// is dev.voiceo.app, and Voiceo's classes keep their dev.voiceo.app names.
android {
    namespace = "app.buddy.assistant"
    compileSdk = 37

    defaultConfig {
        applicationId = "dev.voiceo.app"
        minSdk = 30
        targetSdk = 36
        versionCode = (System.getenv("VOICEO_VERSION_CODE") ?: "1").toInt()
        versionName = System.getenv("VOICEO_VERSION_NAME") ?: "0.1.0"
        ndk { abiFilters += "arm64-v8a" }
    }

    val ksFile = System.getenv("VOICEO_KEYSTORE")
    signingConfigs {
        if (ksFile != null) create("release") {
            storeFile = file(ksFile)
            storePassword = System.getenv("VOICEO_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("VOICEO_KEY_ALIAS")
            keyPassword = System.getenv("VOICEO_KEY_PASSWORD")
            enableV1Signing = true
            enableV2Signing = true
            enableV3Signing = true
        }
    }
    buildTypes {
        debug {
            // -PdevSuffix installs a test build beside the released app (another signature can't update it)
            if (project.hasProperty("devSuffix")) applicationIdSuffix = ".dev"
        }
        release {
            if (ksFile != null) signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = false
        }
    }

    // proot (the assistant's built-in Linux) ships as native libraries and must be unpacked to run
    packaging { jniLibs { useLegacyPackaging = true } }

    // The settings UI and glossary data are shared with the desktop app (src/, src-tauri/data/).
    sourceSets {
        getByName("main") {
            java.directories.add("../buddy/src/main/java")
            java.directories.add("../buddy/src/full/java")
            java.directories.add("../buddy/src/screen/java")
            java.directories.add("../buddy/src/fdroid/java") // the flavour without Buddy's self-updater
            java.directories.add("../buddy/src/main/assets/third_party/jlatexmath/java")
            res.directories.add("../buddy/src/main/res")
            res.directories.add("../buddy/src/full/res")
            res.directories.add("../buddy/src/screen/res")
            assets.directories.add("../buddy/src/full/assets")
            assets.directories.add("../buddy/src/main/assets")
            assets.directories.add("../../src")
            assets.directories.add("../../src-tauri/data")
        }
    }
    androidResources {
        // aapt's default list (Buddy's assets rely on it) plus the desktop-only helper
        ignoreAssetsPattern = "!.svn:!.git:!.ds_store:!*.scc:.*:<dir>_*:!CVS:!thumbs.db:!picasa.ini:!*~:!atspi_helper.py"
    }

    buildFeatures { buildConfig = false }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.19.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}
