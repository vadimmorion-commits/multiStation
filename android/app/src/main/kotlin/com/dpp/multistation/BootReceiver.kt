package com.dpp.multistation

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Автозапуск после перезагрузки — только если пользователь включил его в настройках. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
        if (Prefs.autostart(context)) {
            DppService.start(context)
        }
    }
}

/** Настройки приложения (SharedPreferences). */
object Prefs {
    private const val NAME = "dpp_prefs"
    private const val KEY_AUTOSTART = "autostart"
    private const val KEY_ALLOW_METERED = "allow_metered"
    private const val KEY_ALLOW_DATA_SAVER = "allow_data_saver"
    private const val KEY_LOCATION_SHARE = "location_share"
    private const val KEY_SAF_FOLDER = "saf_folder"

    private fun prefs(context: Context) = context.getSharedPreferences(NAME, Context.MODE_PRIVATE)

    /** Автозапуск после перезагрузки: по умолчанию выключен. */
    fun autostart(context: Context): Boolean = prefs(context).getBoolean(KEY_AUTOSTART, false)
    fun setAutostart(context: Context, value: Boolean) =
        prefs(context).edit().putBoolean(KEY_AUTOSTART, value).apply()

    /** Peer API в мобильной (лимитной) сети: по умолчанию выключен. */
    fun allowMetered(context: Context): Boolean = prefs(context).getBoolean(KEY_ALLOW_METERED, false)
    fun setAllowMetered(context: Context, value: Boolean) =
        prefs(context).edit().putBoolean(KEY_ALLOW_METERED, value).apply()

    /** Синхронизация при экономии трафика: по умолчанию выключена. */
    fun allowDataSaver(context: Context): Boolean = prefs(context).getBoolean(KEY_ALLOW_DATA_SAVER, false)
    fun setAllowDataSaver(context: Context, value: Boolean) =
        prefs(context).edit().putBoolean(KEY_ALLOW_DATA_SAVER, value).apply()

    /** Отправка геопозиции: включается только при явном согласии в интерфейсе. */
    fun locationShare(context: Context): Boolean = prefs(context).getBoolean(KEY_LOCATION_SHARE, false)
    fun setLocationShare(context: Context, value: Boolean) =
        prefs(context).edit().putBoolean(KEY_LOCATION_SHARE, value).apply()

    /** Папка SAF для резервных копий и обмена (content://…tree/…), выбранная пользователем. */
    fun safFolder(context: Context): String? = prefs(context).getString(KEY_SAF_FOLDER, null)
    fun setSafFolder(context: Context, uri: String?) =
        prefs(context).edit().putString(KEY_SAF_FOLDER, uri).apply()
}
