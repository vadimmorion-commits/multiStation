package com.dpp.multistation

import android.Manifest
import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PersistableBundle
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
    private lateinit var safLabel: TextView
    private lateinit var mediaLabel: TextView
    private lateinit var qrLabel: TextView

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
            setOnCheckedChangeListener { _, v ->
                Prefs.setAllowMetered(this@SettingsActivity, v)
                DppService.refreshState(this@SettingsActivity)
            }
        }
        box.addView(metered)

        val saver = CheckBox(this).apply {
            text = "Синхронизировать при экономии трафика/энергии"
            isChecked = Prefs.allowDataSaver(this@SettingsActivity)
            setOnCheckedChangeListener { _, v ->
                Prefs.setAllowDataSaver(this@SettingsActivity, v)
                DppService.refreshState(this@SettingsActivity)
            }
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

        box.addView(TextView(this).apply {
            text = "Папка для резервных копий и обмена (SAF)"
            setPadding(0, 32, 0, 0)
        })
        safLabel = TextView(this).apply {
            text = safStatus()
            setPadding(0, 8, 0, 0)
        }
        box.addView(safLabel)
        box.addView(Button(this).apply {
            text = "Выбрать папку"
            setOnClickListener {
                try {
                    startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), REQ_SAF)
                } catch (t: Throwable) {
                    safLabel.text = "Выбор папки недоступен: ${t.message}"
                }
            }
        })
        box.addView(Button(this).apply {
            text = "Проверить запись в папку"
            setOnClickListener { verifySaf() }
        })
        box.addView(Button(this).apply {
            text = "Очистить выбранную папку"
            setOnClickListener { clearSafFolder() }
        })

        box.addView(TextView(this).apply {
            text = "Разрешения запрашиваются только при нажатии кнопки. Без доступа к фото и видео медиатека пуста."
            textSize = 12f
            setPadding(0, 32, 0, 0)
        })
        mediaLabel = TextView(this).apply { text = mediaStatus() }
        box.addView(mediaLabel)
        box.addView(Button(this).apply {
            text = "Разрешить доступ к фото и видео"
            setOnClickListener { askMediaPermission() }
        })

        box.addView(TextView(this).apply {
            text = "Сканер QR-кода (приглашение в семью dpp://invite/… или код контакта dppc2.…): камера, ручной ввод или вставка из буфера."
            textSize = 12f
            setPadding(0, 32, 0, 0)
        })
        qrLabel = TextView(this).apply { text = "QR-код: ещё не сканировали" }
        box.addView(qrLabel)
        box.addView(Button(this).apply {
            text = "Открыть сканер QR-кода"
            setOnClickListener {
                startActivityForResult(Intent(this@SettingsActivity, QrScannerActivity::class.java), REQ_QR)
            }
        })

        box.addView(TextView(this).apply {
            text = "Рекомендации по месту: отчёт о занятом месте, давно не открытые приложения и дубликаты фото, видео и загрузок. Только чтение; удаление — только через системные окна Android."
            textSize = 12f
            setPadding(0, 32, 0, 0)
        })
        box.addView(Button(this).apply {
            text = "Открыть «Рекомендации по месту»"
            setOnClickListener {
                startActivity(Intent(this@SettingsActivity, StorageAdvisorActivity::class.java))
            }
        })

        box.addView(Button(this).apply {
            text = "Назад"
            setOnClickListener { finish() }
        })
        val root = ScrollView(this)
        applySystemBarInsets(root)
        root.addView(box)
        setContentView(root)
        applySystemBarIcons(window, true)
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

    private fun safStatus(): String {
        val uri = Prefs.safFolder(this) ?: return "Папка SAF: не выбрана"
        val p = contentResolver.persistedUriPermissions.firstOrNull { it.uri.toString() == uri }
        val access = when {
            p == null -> "доступ не сохранился — выберите папку заново"
            p.isWritePermission -> "запись разрешена"
            else -> "только чтение — выберите папку заново и разрешите запись"
        }
        return "Папка SAF: $uri ($access)"
    }

    private fun setSafFolder(uri: String?) {
        Prefs.setSafFolder(this, uri)
        try {
            DppCore.setSafFolder(uri)
        } catch (_: Throwable) {
        }
        safLabel.text = safStatus()
    }

    private fun clearSafFolder() {
        Prefs.safFolder(this)?.let { releaseSafPermission(it) }
        setSafFolder(null)
    }

    /** Снимает постоянный доступ ровно с теми правами, которые были сохранены. */
    private fun releaseSafPermission(uri: String) {
        val p = contentResolver.persistedUriPermissions.firstOrNull { it.uri.toString() == uri } ?: return
        var flags = 0
        if (p.isReadPermission) flags = flags or Intent.FLAG_GRANT_READ_URI_PERMISSION
        if (p.isWritePermission) flags = flags or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        try {
            contentResolver.releasePersistableUriPermission(p.uri, flags)
        } catch (_: SecurityException) {
        }
    }

    private fun verifySaf() {
        val uri = Prefs.safFolder(this)
        if (uri == null) {
            safLabel.text = "Папка SAF: не выбрана — сначала выберите папку"
            return
        }
        safLabel.text = "Папка SAF: $uri (проверяется запись…)"
        val app = applicationContext
        // Провайдер документов (облако, SD-карта) может отвечать секундами.
        Thread({
            val err = SafFolder.writeProbe(app, Uri.parse(uri))
            runOnUiThread {
                // Пока шла проверка, экран могли закрыть, а папку — сменить или очистить.
                if (isDestroyed || Prefs.safFolder(this) != uri) return@runOnUiThread
                safLabel.text = if (err == null) {
                    "Папка SAF: $uri (запись проверена)"
                } else {
                    "Папка SAF: $uri (запись не работает: $err)"
                }
            }
        }, "dpp-saf-probe").start()
    }

    private fun mediaStatus(): String =
        "Доступ к фото, видео и музыке: " + if (MediaStoreBridge.hasMediaPermission(this)) "разрешён" else "не разрешён"

    private fun askMediaPermission() {
        if (MediaStoreBridge.hasMediaPermission(this)) {
            MediaStoreBridge.push(this)
            mediaLabel.text = mediaStatus()
            return
        }
        val need = MediaStoreBridge.mediaPermissions()
            .filter { it != Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED }
        requestPermissions(need.toTypedArray(), REQ_MEDIA)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_MEDIA) {
            MediaStoreBridge.push(this)
            mediaLabel.text = mediaStatus()
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_SAF && resultCode == RESULT_OK) {
            val uri = data?.data ?: return
            val both = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            val granted = data.flags and both
            var taken = false
            try {
                contentResolver.takePersistableUriPermission(uri, if (granted != 0) granted else both)
                taken = true
            } catch (_: SecurityException) {
                try {
                    contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    taken = true
                } catch (_: SecurityException) {
                }
            }
            if (!taken) {
                safLabel.text = "Папка выбрана, но постоянный доступ не выдан системой"
                return
            }
            // Доступ к прежней папке больше не нужен — не копим разрешения.
            Prefs.safFolder(this)?.takeIf { it != uri.toString() }?.let { releaseSafPermission(it) }
            setSafFolder(uri.toString())
            verifySaf()
        }
        if (requestCode == REQ_QR && resultCode == RESULT_OK) {
            val code = data?.getStringExtra(QrScannerActivity.EXTRA_CODE)
            if (code != null) {
                val kind = data?.getStringExtra(QrScannerActivity.EXTRA_KIND) ?: QrScannerActivity.KIND_CONTACT
                val invite = kind == QrScannerActivity.KIND_INVITE
                val cm = getSystemService(ClipboardManager::class.java)
                val clip = ClipData.newPlainText(if (invite) "invite" else "dppc2", code)
                // Оба кода содержат секрет: Android 13+ не покажет его в предпросмотре буфера.
                clip.description.extras = PersistableBundle().apply {
                    putBoolean("android.content.extra.IS_SENSITIVE", true)
                }
                cm?.setPrimaryClip(clip)
                qrLabel.text = if (invite) {
                    "Распознано приглашение в семью (скопировано в буфер): ${code.take(48)}…"
                } else {
                    "Распознан код (скопирован в буфер): ${code.take(48)}…"
                }
            }
        }
    }

    companion object {
        private const val REQ_LOCATION = 21
        private const val REQ_SAF = 22
        private const val REQ_MEDIA = 23
        private const val REQ_QR = 24
    }
}
