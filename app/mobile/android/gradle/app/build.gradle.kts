// App module for the note-app Android host.
//
// The Rust shared library is built by `cargo ndk` into
// `app/src/main/jniLibs/<abi>/libnote_mobile.so`; this module only packages it.
// `externalNativeBuild` is intentionally empty: there is no CMakeLists.txt.

plugins {
    id("com.android.application")
}

android {
    namespace = "dev.gpui.mobile"
    compileSdk = 34

    defaultConfig {
        applicationId = "io.noteapp.mobile"
        minSdk = 26
        targetSdk = 34
        // Bumped per build: HyperOS reports a mismatched signature on an
        // already-installed package as "problem parsing the package", and a
        // fresh code makes the update unambiguous.
        versionCode = 2
        versionName = "0.1.1"

        ndk {
            abiFilters += listOf("arm64-v8a")
        }

        // Read by the manifest's `android.app.lib_name` meta-data.
        manifestPlaceholders["nativeLibraryName"] = "note_mobile"
    }

    signingConfigs {
        // A release build is the only practical way to get an installable APK
        // here: the debug one carries an 800 MB unstripped `.so`, so `adb
        // install` takes minutes. Signing with the standard debug keystore keeps
        // that APK installable without a real release key; a published build
        // would replace this with the project's own keystore.
        create("devSigning") {
            storeFile = file(System.getProperty("user.home") + "/.android/debug.keystore")
            storePassword = "android"
            keyAlias = "androiddebugkey"
            keyPassword = "android"
            // All three schemes on purpose. With `minSdk 26` Gradle drops the
            // v1 JAR signature, and some OEM package installers then refuse the
            // APK with a parse error. v1 costs nothing and removes that class
            // of failure; v2/v3 are what Android 9+ actually verifies.
            enableV1Signing = true
            enableV2Signing = true
            enableV3Signing = true
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("devSigning")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        debug {
            isDebuggable = true
            isJniDebuggable = true
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }

    sourceSets {
        getByName("main") {
            jniLibs.srcDirs("src/main/jniLibs")
        }
    }

    packaging {
        // cargo already strips release builds; stripping again breaks backtraces.
        jniLibs {
            keepDebugSymbols += listOf("*/arm64-v8a/libnote_mobile.so")
        }
    }

    lint {
        abortOnError = false
        checkReleaseBuilds = false
    }
}

dependencies {
    implementation("androidx.core:core:1.12.0")
}
