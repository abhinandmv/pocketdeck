plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "dev.abhinandmv.pocketdeck"
    compileSdk = 37

    defaultConfig {
        applicationId = "dev.abhinandmv.pocketdeck"
        minSdk = 24 // Android 7: old phones are the whole point
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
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
}
