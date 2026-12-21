import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.plugin.mpp.apple.XCFramework

plugins {
    alias(libs.plugins.kotlin.multiplatform)
    alias(libs.plugins.kover)
}

kotlin {
    // The JVM target runs the tests and coverage; Android uses it too.
    // Java 17 bytecode, built with whatever JDK 17+ is installed.
    jvm {
        compilerOptions { jvmTarget.set(JvmTarget.JVM_17) }
    }

    val xcf = XCFramework("LanrollShared")
    listOf(iosArm64(), iosSimulatorArm64(), iosX64()).forEach {
        it.binaries.framework {
            baseName = "LanrollShared"
            isStatic = true
            xcf.add(this)
        }
    }

    compilerOptions {
        allWarningsAsErrors.set(false)
        optIn.add("kotlin.ExperimentalStdlibApi")
        optIn.add("kotlin.io.encoding.ExperimentalEncodingApi")
    }

    sourceSets {
        commonMain.dependencies {
            implementation(libs.serialization.json)
        }
        commonTest.dependencies {
            implementation(kotlin("test"))
        }
    }
}

kover {
    reports {
        verify {
            rule {
                // docs/TESTING.md: at least 95% of lines.
                minBound(95)
            }
        }
    }
}

tasks.withType<JavaCompile>().configureEach {
    options.release.set(17)
}
