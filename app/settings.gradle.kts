rootProject.name = "lanroll-app"

pluginManagement {
    repositories {
        gradlePluginPortal()
        google()
        // Google's official mirror of Maven Central, tried first: Maven Central
        // rate-limits busy shared networks (CI, cloud sandboxes).
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        mavenCentral()
    }
}

dependencyResolutionManagement {
    repositories {
        google()
        // Google's official mirror of Maven Central, tried first: Maven Central
        // rate-limits busy shared networks (CI, cloud sandboxes).
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        mavenCentral()
    }
}

include(":shared")

// The Android app needs the Android SDK. Machines that only build the shared code or
// the iPhone app don't have to install it.
val localSdk = file("local.properties").takeIf { it.isFile }?.readLines()?.any { it.startsWith("sdk.dir=") } == true
if (localSdk || System.getenv("ANDROID_HOME") != null || System.getenv("ANDROID_SDK_ROOT") != null) {
    include(":android")
} else {
    logger.lifecycle("No Android SDK found (ANDROID_HOME or app/local.properties): skipping :android")
}
