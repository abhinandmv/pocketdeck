plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// One version for both apps: the desktop app's, in desktop/src-tauri/Cargo.toml. versionCode must always
// grow for Android to accept an update, so it's built from it: 1.2.3 → 10203.
val pocketDeckVersion: String = Regex("(?m)^version\\s*=\\s*\"([^\"]+)\"")
    .find(rootProject.file("../desktop/src-tauri/Cargo.toml").readText())!!.groupValues[1]
val pocketDeckVersionCode: Int = pocketDeckVersion.substringBefore('-').split(".").map(String::toInt)
    .let { (major, minor, patch) -> major * 10_000 + minor * 100 + patch }

android {
    namespace = "dev.abhinandmv.pocketdeck"
    compileSdk = 37

    defaultConfig {
        applicationId = "dev.abhinandmv.pocketdeck"
        minSdk = 24 // Android 7: old phones are the whole point
        targetSdk = 36
        versionCode = pocketDeckVersionCode
        versionName = pocketDeckVersion
    }

    // Release APKs are signed with the project's key, given only to the release workflow (GitHub
    // secrets). Android installs an update only if it's signed with the same key, so it never changes.
    val releaseKeystore = System.getenv("ANDROID_KEYSTORE_FILE")
    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = "pocketdeck"
                keyPassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
            }
        }
    }
    buildTypes {
        release {
            if (releaseKeystore != null) signingConfig = signingConfigs.getByName("release")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    lint {
        // Calls to APIs newer than minSdk crash old phones at runtime.
        fatal += "NewApi"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    // Pinned below the newest releases: those need compileSdk 37.1, and only android-37.0 is installed here.
    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.12.4")
    implementation("com.squareup.okhttp3:okhttp:5.5.1")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    // Coil 3.7 needs compileSdk 37.1 too (same reason as the BOM pin above).
    implementation("io.coil-kt.coil3:coil-compose:3.6.3")
    implementation("io.coil-kt.coil3:coil-gif:3.6.3")
    implementation("io.coil-kt.coil3:coil-video:3.6.3")
    testImplementation("junit:junit:4.13.2")
}
