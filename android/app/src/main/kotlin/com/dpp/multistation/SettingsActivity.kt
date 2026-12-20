package com.dpp.multistation

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.view.Gravity
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

/** Настройки Android-приложения: автозапуск, сетевые режимы, батарея, геопозиция. */
class SettingsActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(48, 48, 48, 48)
        }
        box.addView(TextView(this).apply { text = "Настройки MultiStation"; textSize = 20f })

        val autostart = CheckBox(this).apply {
            text = "Запускать после перезагрузки"
            isChecked = Prefs.autostart(this@SettingsActivity)
            setOnCheckedChangeListener { _, v -> Prefs.setAutostart(this@SettingsActivity, v) }
        }
        box.addView(autostart)

        val metered = CheckBox(this).apply {
            text = "Разрешить обмен с устройствами по мобильной сети"
            isChecked = Prefs.allowMetered(this@SettingsActivity)
            setOnCheckedChangeListener { _, v -> Prefs.setAllowMetered(this@SettingsActivity, v) }
        }
        box.addView(metered)

        val saver = CheckBox(this).apply {
            text = "Синхронизировать при экономии трафика/энергии"
            isChecked = Prefs.allowDataSaver(this@SettingsActivity)
            setOnCheckedChangeListener { _, v -> Prefs.setAllowDataSaver(this@SettingsActivity, v) }
        }
        box.addView(saver)

        val location = CheckBox(this).apply {
            text = "Отправлять геопозицию в семью"
            isChecked = Prefs.locationShare(this@SettingsActivity)
            setOnCheckedChangeListener { _, v ->
                Prefs.setLocationShare(this@SettingsActivity, v)
                if (v) askLocationPermission()
            }
        }
        box.addView(location)

        val batteryInfo = TextView(this).apply {
            val pm = getSystemService(PowerManager::class.java)
            val ignoring = pm?.isIgnoringBatteryOptimizations(packageName) == true
            text = if (ignoring) "Батарея: ограничения сняты" else "Батарея: система может усыплять узел"
            setPadding(0, 24, 0, 0)
        }
        box.addView(batteryInfo)
        box.addView(Button(this).apply {
            text = "Отключить экономию батареи для MultiStation"
            setOnClickListener {
                try {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                        startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))
                    }
                } catch (_: Throwable) {
                    startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
                }
            }
        })

        val official = TextView(this).apply {
            text = if (NodeState.official) "Сборка: официальная" else "Сборка: неофициальная (ограниченные роли недоступны)"
            setPadding(0, 24, 0, 0)
            gravity = Gravity.START
        }
        box.addView(official)

        box.addView(Button(this).apply {
            text = "Назад"
            setOnClickListener { finish() }
        })
        setContentView(ScrollView(this).apply { addView(box) })
    }

    private fun askLocationPermission() {
        val need = listOf(
            Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.ACCESS_COARSE_LOCATION
        ).filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        if (need.isNotEmpty()) {
            requestPermissions(need.toTypedArray(), REQ_LOCATION)
        }
    }

    companion object {
        private const val REQ_LOCATION = 21
    }
}
