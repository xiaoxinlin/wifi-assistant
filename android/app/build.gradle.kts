import java.util.Base64
import java.util.Properties

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

// 发布签名：CI 里从环境变量读取，本地从 keystore.properties 读取；都没有就退回
// debug 签名，保证没有密钥的构建也能出包。
// 注意：不能用 `java.util.Properties` 全限定名——Kotlin DSL 里 `java` 会被
// 解析成 Java 插件扩展，必须像这样显式 import。
val keystoreProperties = Properties().apply {
    val f = rootProject.file("keystore.properties")
    if (f.exists()) f.inputStream().use { load(it) }
}
fun ksEnv(name: String): String? =
    keystoreProperties.getProperty(name) ?: System.getenv(name)

android {
    namespace = "dev.xiaoxinlin.wifiassistant"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "dev.xiaoxinlin.wifiassistant"
        minSdk = flutter.minSdkVersion
        // Pinned to 29 on purpose. Android 11+ masks the MAC addresses of LAN
        // neighbours for apps targeting API 30+, which would strip vendor
        // identification out of device discovery. This app is sideloaded (never
        // submitted to Play), so the old target is allowed; see
        // developer.android.com/about/versions/11/privacy/mac-address.
        targetSdk = 29
        // Uses the version code from pubspec.yaml.
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    signingConfigs {
        val ksB64 = ksEnv("KEYSTORE_B64")
        if (ksB64 != null) {
            // CI：把 base64 的 PKCS12 写到构建目录再引用
            val ksFile = File(rootProject.buildDir, "release-keystore.p12")
            ksFile.parentFile.mkdirs()
            ksFile.writeBytes(Base64.getDecoder().decode(ksB64))
            create("release") {
                storeFile = ksFile
                storePassword = ksEnv("KEYSTORE_PASSWORD")
                keyAlias = ksEnv("KEY_ALIAS")
                keyPassword = ksEnv("KEY_PASSWORD")
                storeType = "PKCS12"
            }
        }
    }

    buildTypes {
        release {
            signingConfig = if (ksEnv("KEYSTORE_B64") != null) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
            isMinifyEnabled = false
            isShrinkResources = false
        }
    }

    lint {
        // targetSdk 29 is a deliberate choice (see defaultConfig): this app is
        // sideloaded and never submitted to Play, so the store's minimum
        // target does not apply. The check is fatal for release builds.
        disable += "ExpiredTargetSdkVersion"
        // Asking to be left out of battery optimisation is the point of the
        // watch: a device that dozes misses every round.
        disable += "BatteryLife"
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}

dependencies {
    // Picking a picture or files, and asking for permissions, go through the
    // activity result APIs.
    implementation("androidx.activity:activity:1.9.3")
}
