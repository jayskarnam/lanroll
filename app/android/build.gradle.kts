import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.compose.compiler)
    alias(libs.plugins.kover)
}

android {
    namespace = "io.github.jayskarnam.lanroll"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.jayskarnam.lanroll"
        minSdk = 29
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    buildTypes {
        debug {
            // Installs next to a release build, so testing never touches real pairing keys.
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions.unitTests.isReturnDefaultValues = true
    packaging.resources.excludes += "/META-INF/{AL2.0,LGPL2.1}"
}

kotlin {
    compilerOptions { jvmTarget.set(JvmTarget.JVM_17) }
}

dependencies {
    implementation(project(":shared"))
    implementation(libs.coroutines.android)
    implementation(libs.okhttp)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.material3)
    implementation(libs.compose.icons)
    implementation(libs.activity.compose)
    implementation(libs.lifecycle.compose)
    implementation(libs.work)
    implementation(libs.print)
    implementation(libs.zxing)
    implementation(libs.zxing.embedded)

    testImplementation(kotlin("test-junit"))
    testImplementation(libs.coroutines.test)
    testImplementation(libs.okhttp.tls)
    testImplementation(libs.okhttp.mockwebserver)
    testImplementation(libs.serialization.json)
}

// The simulated-NAS test talks to a real server; see SimulatedNasTest and docs/apps/android.md.
tasks.withType<Test>().configureEach {
    inputs.property("lanrollSim", providers.environmentVariable("LANROLL_SIM_QR").orElse("").map { it.isNotEmpty() })
    System.getenv("LANROLL_SIM_QR")?.let { outputs.upToDateWhen { false } }
}

kover {
    reports {
        filters {
            // docs/TESTING.md: the gate covers the app's logic. `ui` is Compose screens and `platform`
            // is thin Android glue (Keystore, MediaStore, WorkManager) that needs a phone to run,
            // the same split as Views/ and Platform/ in the iPhone app.
            includes { classes("io.github.jayskarnam.lanroll.kit.*") }
        }
        verify { rule { minBound(95) } }
    }
}
