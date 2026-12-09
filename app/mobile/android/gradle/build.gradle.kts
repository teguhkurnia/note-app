// Root build script for the note-app Android host.
//
// The Rust shared library is built separately with `cargo ndk` and copied into
// `app/src/main/jniLibs`; Gradle only packages it into an APK. There is no
// CMake or ndk-build step — `externalNativeBuild` stays empty on purpose.

buildscript {
    repositories {
        google()
        mavenCentral()
    }
    dependencies {
        classpath("com.android.tools.build:gradle:9.1.0")
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.4.21")
    }
}

tasks.register("clean", Delete::class) {
    delete(rootProject.layout.buildDirectory)
}
