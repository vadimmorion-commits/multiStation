package com.dpp.multistation

import android.app.Activity
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle

/**
 * Отдельные значки «Фото» и «Видео» на домашнем экране: псевдонимы этой пустой Activity, выключенные, пока
 * их не включат в настройках. Каждое нажатие передаёт в основной экран dpp://open/<раздел>, в том числе
 * когда программа уже открыта (сам псевдоним основного экрана при этом просто вывел бы её вперёд).
 */
class SectionLauncherActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val alias = intent?.component?.className.orEmpty()
        val section = if (alias.endsWith(".VideosIcon")) "videos" else "photos"
        startActivity(
            Intent(this, MainActivity::class.java)
                .setAction(Intent.ACTION_VIEW)
                .setData(Uri.parse("dpp://open/$section"))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        )
        finish()
    }

    companion object {
        private fun component(ctx: Context, section: String?): ComponentName? {
            val alias = when (section) {
                "photos" -> "PhotosIcon"
                "videos" -> "VideosIcon"
                else -> return null
            }
            // Имя класса псевдонима идёт от пространства имён, а не от идентификатора приложения.
            return ComponentName(ctx.packageName, "${MainActivity::class.java.`package`?.name}.$alias")
        }

        fun isOn(ctx: Context, section: String): Boolean {
            val name = component(ctx, section) ?: return false
            return ctx.packageManager.getComponentEnabledSetting(name) ==
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED
        }

        fun set(ctx: Context, section: String?, on: Boolean) {
            val name = component(ctx, section) ?: return
            ctx.packageManager.setComponentEnabledSetting(
                name,
                if (on) PackageManager.COMPONENT_ENABLED_STATE_ENABLED
                else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP
            )
        }
    }
}
