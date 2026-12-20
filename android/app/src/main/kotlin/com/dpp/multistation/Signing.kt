package com.dpp.multistation

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import java.security.MessageDigest

/** Подлинность сборки: отпечаток сертификата, которым подписан APK. */
object Signing {
    /**
     * Отпечаток SHA-256 сертификата официального релиза (hex, нижний регистр).
     * Заполняется владельцем при выпуске подписанного APK; пусто — сборка неофициальная.
     */
    const val OFFICIAL_CERT_SHA256 = "0ce4fd246ee0b857d8dae5cf26c4a348e7686fadcc15d4434a5ddf5cc8924250"

    fun isOfficial(context: Context): Boolean {
        if (OFFICIAL_CERT_SHA256.isEmpty()) return false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val info = context.packageManager.getPackageInfo(
                context.packageName,
                PackageManager.GET_SIGNING_CERTIFICATES
            )
            val certs = info.signingInfo?.apkContentsSigners ?: return false
            return certs.any { hex(MessageDigest.getInstance("SHA-256").digest(it.toByteArray())) == OFFICIAL_CERT_SHA256 }
        }
        @Suppress("DEPRECATION")
        val info = context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_SIGNATURES)
        @Suppress("DEPRECATION")
        val certs = info.signatures ?: return false
        return certs.any { hex(MessageDigest.getInstance("SHA-256").digest(it.toByteArray())) == OFFICIAL_CERT_SHA256 }
    }

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }
}
