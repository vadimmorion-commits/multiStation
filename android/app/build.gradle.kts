plugins {
    id("com.android.application")
}

val dppVersion: String = Regex("(?m)^version\\s*=\\s*\"([^\"]+)\"")
    .find(rootProject.file("../Cargo.toml").readText())
    ?.groupValues?.get(1)
    ?: error("version не найден в Cargo.toml")

android {
    namespace = "com.dpp.multistation"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.dpp.multistation"
        minSdk = 26
        targetSdk = 36
        versionCode = 2
        versionName = dppVersion
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    val keystorePath = System.getenv("DPP_ANDROID_KEYSTORE")
    if (!keystorePath.isNullOrBlank() && rootProject.file(keystorePath).isFile || !keystorePath.isNullOrBlank() && file(keystorePath).isFile) {
        signingConfigs {
            create("release") {
                storeFile = file(keystorePath!!)
                storePassword = System.getenv("DPP_ANDROID_STORE_PASSWORD") ?: System.getenv("DPP_ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("DPP_ANDROID_KEY_ALIAS") ?: "my-key-alias"
                keyPassword = System.getenv("DPP_ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
    }
}

val nativeRoot = rootProject.layout.projectDirectory.dir("../target")
val abis = mapOf(
    "arm64-v8a" to "aarch64-linux-android",
    "x86_64" to "x86_64-linux-android",
)
val jniOutDir = layout.buildDirectory.dir("jniLibs")

val copyNativeLibs = tasks.register("copyNativeLibs") {
    inputs.files(abis.values.map { nativeRoot.file("$it/release/libdpp.so") })
    outputs.dir(jniOutDir)
    doLast {
        val dest = jniOutDir.get().asFile
        dest.deleteRecursively()
        abis.forEach { (abi, triple) ->
            val src = nativeRoot.file("$triple/release/libdpp.so").asFile
            if (src.isFile) {
                val dir = dest.resolve(abi).apply { mkdirs() }
                src.copyTo(dir.resolve("libdpp.so"), overwrite = true)
            } else {
                logger.warn("missing native library for $abi: ${src.path}")
            }
        }
    }
}

tasks.named("preBuild") {
    dependsOn(copyNativeLibs)
}

android.sourceSets["main"].jniLibs.directories.add(jniOutDir.get().asFile.absolutePath)

dependencies {
    implementation("com.google.zxing:core:3.6.0")
    val camerax = "1.7.0"
    implementation("androidx.camera:camera-core:$camerax")
    implementation("androidx.camera:camera-camera2:$camerax")
    implementation("androidx.camera:camera-lifecycle:$camerax")
    implementation("androidx.camera:camera-view:$camerax")
}
