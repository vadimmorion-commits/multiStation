plugins {
    id("com.android.application")
}

val dppVersion = "0.2.3"

android {
    namespace = "com.dpp.multistation"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.dpp.multistation"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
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
                storePassword = System.getenv("DPP_ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("DPP_ANDROID_KEY_ALIAS")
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
