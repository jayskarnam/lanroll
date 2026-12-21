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
