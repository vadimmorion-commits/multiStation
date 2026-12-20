package com.dpp.multistation

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.core.content.FileProvider
import java.io.File

/** Установка проверенного APK системным установщиком (этап F): пользователь подтверждает сам. */
class InstallBridge(private val context: Context) {
    /** 0 — установщик открыт, 1 — нужно разрешить установку из этого приложения, -1 — ошибка. */
    fun install(path: String): Int {
        return try {
            val apk = File(path)
            if (!apk.isFile) return -1
            if (!context.packageManager.canRequestPackageInstalls()) {
                val i = Intent(
                    Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:${context.packageName}")
                ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(i)
                return 1
            }
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", apk)
            val i = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, "application/vnd.android.package-archive")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(i)
            0
        } catch (t: Throwable) {
            -1
        }
    }
}
