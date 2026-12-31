package com.dpp.multistation

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * «Рекомендации по месту» (А7): спокойный отчёт без «чистильщика».
 * Тематизация: принимает цвета активной темы через Intent extras (createIntent),
 * а если extras не переданы — автоматически выбирает тёмную или светлую палитру системы
 * (никогда не принудительно белый экран поверх тёмной темы!).
 *
 * Вся логика, разрешения, проверка MediaStore и безопасное удаление через
 * MediaStore.createDeleteRequest полностью сохранены.
 */
class StorageAdvisorActivity : Activity() {

    private data class ThemePalette(
        val bg: Int,
        val surface: Int,
        val subtle: Int,
        val text: Int,
        val muted: Int,
        val border: Int,
        val accent: Int,
        val accentText: Int,
        val warn: Int,
        val danger: Int,
        val disabled: Int,
        val isLight: Boolean,
    )

    private lateinit var theme: ThemePalette

    private lateinit var reportStatus: TextView
    private lateinit var reportBarBox: LinearLayout
    private lateinit var reportRowsBox: LinearLayout
    private lateinit var reportBody: TextView
    private lateinit var reportButton: Button
    private lateinit var idleStatus: TextView
    private lateinit var idleList: LinearLayout
    private lateinit var idleAccessButton: Button
    private lateinit var idleRefreshButton: Button
    private lateinit var dupStatus: TextView
    private lateinit var dupProgress: ProgressBar
    private lateinit var dupButton: Button
    private lateinit var dupCancelButton: Button
    private lateinit var dupSummary: TextView
    private lateinit var dupDeleteButton: Button
    private lateinit var dupList: LinearLayout

    private val main = Handler(Looper.getMainLooper())
    private val executor = Executors.newSingleThreadExecutor()
    private val scanCancelled = AtomicBoolean(false)

    private var scanning = false
    private var reportLoading = false
    private var reportBuilt = false
    private var reportHadApps = false
    private var idleLoading = false
    private var idleLoaded = false
    private var refreshIdleOnResume = false
    private var lastUsageAccess = false
    private var pendingAfterPermission: (() -> Unit)? = null
    private var dupStates: MutableList<GroupState> = mutableListOf()
    private var pendingDeleteUris: Set<Uri> = emptySet()

    private class GroupState(
        val hash: String,
        var items: List<StorageAdvisor.Item>,
        var keepIndex: Int,
        val selected: BooleanArray,
    )

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        theme = resolveTheme(intent)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.LOLLIPOP) {
            window.statusBarColor = theme.bg
            window.navigationBarColor = theme.bg
        }

        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(12), dp(16), dp(28))
        }

        // Компактная шапка с кнопкой «Назад» в стиле приложения
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { bottomMargin = dp(12) }
        }
        val backBtn = secondaryButton("←", compact = true).apply {
            contentDescription = "Назад"
            layoutParams = LinearLayout.LayoutParams(dp(44), dp(44)).apply {
                marginEnd = dp(12)
            }
            setOnClickListener { finish() }
        }
        val titleWrap = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        titleWrap.addView(TextView(this).apply {
            text = "Рекомендации по месту"
            textSize = 20f
            setTextColor(theme.text)
            setTypeface(typeface, Typeface.BOLD)
        })
        titleWrap.addView(TextView(this).apply {
            text = "Только чтение на этом телефоне"
            textSize = 12f
            setTextColor(theme.muted)
        })
        header.addView(backBtn)
        header.addView(titleWrap)
        box.addView(header)

        // Длинное пояснение свёрнуто по умолчанию, но полностью сохранено
        box.addView(
            collapsibleHint(
                title = "Как это работает: без автоудаления и «ускорителей»",
                body = "Всё считается только на этом телефоне и никуда не отправляется. MultiStation ничего не удаляет сам: приложения — только через системный экран сведений, дубликаты — только через системное окно подтверждения Android. Кэш чужих приложений, «ускорители» и «очистить всё» здесь не делаются. Разрешения запрашиваются только при нажатии кнопок на этом экране."
            )
        )

        box.addView(buildReportCard())
        box.addView(buildIdleCard())
        box.addView(buildDuplicatesCard())

        box.addView(TextView(this).apply {
            text = "Передача файлов на домашний узел и упорядочивание папок — в следующих версиях."
            textSize = 12f
            setTextColor(theme.muted)
            setLineSpacing(0f, 1.3f)
            setPadding(dp(2), 0, dp(2), dp(12))
        })

        box.addView(secondaryButton("Назад").apply {
            setOnClickListener { finish() }
        })

        val root = ScrollView(this).apply {
            setBackgroundColor(theme.bg)
        }
        root.setOnApplyWindowInsetsListener { _, insets ->
            val left: Int
            val top: Int
            val right: Int
            val bottom: Int
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val bars = insets.getInsets(android.view.WindowInsets.Type.systemBars())
                left = bars.left
                top = bars.top
                right = bars.right
                bottom = bars.bottom
            } else {
                @Suppress("DEPRECATION")
                left = insets.systemWindowInsetLeft
                @Suppress("DEPRECATION")
                top = insets.systemWindowInsetTop
                @Suppress("DEPRECATION")
                right = insets.systemWindowInsetRight
                @Suppress("DEPRECATION")
                bottom = insets.systemWindowInsetBottom
            }
            box.setPadding(dp(16) + left, dp(12) + top, dp(16) + right, dp(28) + bottom)
            insets
        }
        root.addView(box)
        setContentView(root)
        applySystemBarIcons(window, theme.isLight)
        root.requestApplyInsets()
    }

    private fun buildReportCard(): LinearLayout {
        val card = card("1. Отчёт о занятом месте", step = "1")
        card.addView(
            collapsibleHint(
                title = "Что входит в отчёт",
                body = "Только чтение. Память телефона, приложения, фото, видео, загрузки и папки WhatsApp/Telegram (фото и видео из медиатеки).",
                inCard = true
            )
        )
        reportStatus = mutedText("Отчёт ещё не построен.")
        card.addView(reportStatus)

        reportBarBox = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            visibility = View.GONE
            background = roundedShape(theme.subtle, dp(6))
            setPadding(dp(2), dp(2), dp(2), dp(2))
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                dp(12),
            ).apply { topMargin = dp(10) }
        }
        card.addView(reportBarBox)

        reportRowsBox = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(8) }
        }
        card.addView(reportRowsBox)

        reportBody = bodyText()
        reportBody.fontFeatureSettings = "tnum"
        reportBody.visibility = View.GONE
        card.addView(reportBody)

        reportButton = primaryButton("Построить отчёт")
        reportButton.setOnClickListener {
            if (reportLoading) return@setOnClickListener
            if (MediaStoreBridge.hasMediaPermission(this)) {
                startReport()
            } else {
                pendingAfterPermission = { startReport() }
                requestMediaPermission()
            }
        }
        card.addView(reportButton)
        return card
    }

    private fun buildIdleCard(): LinearLayout {
        val card = card("2. Давно не открытые приложения", step = "2")
        card.addView(
            collapsibleHint(
                title = "Зачем нужен доступ «Статистика использования»",
                body = "Приложения, которые вы не открывали больше 3 месяцев. Доступ включает сам пользователь в настройках Android, MultiStation только читает статистику. Удалить или отключить приложение можно только на системном экране «Сведения о приложении».",
                inCard = true
            )
        )
        idleStatus = mutedText()
        card.addView(idleStatus)
        idleAccessButton = primaryButton("Открыть «Статистика использования»")
        idleAccessButton.setOnClickListener { openUsageAccessSettings() }
        card.addView(idleAccessButton)
        idleRefreshButton = secondaryButton("Обновить список").apply {
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(10) }
        }
        idleRefreshButton.setOnClickListener { refreshIdleSection() }
        card.addView(idleRefreshButton)
        idleList = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        card.addView(idleList)
        return card
    }

    private fun buildDuplicatesCard(): LinearLayout {
        val card = card("3. Дубликаты фото, видео и загрузок", step = "3")
        card.addView(
            collapsibleHint(
                title = "Как ищутся дубликаты (SHA-256)",
                body = "Сравнение по содержимому файла (SHA-256), а не по имени. Сначала файлы одного размера, затем хэш. Удаление — только на Android 11+ и только через системное окно подтверждения: сам MultiStation файлы не удаляет.",
                inCard = true
            )
        )
        dupStatus = mutedText()
        card.addView(dupStatus)

        dupProgress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            progress = 0
            visibility = View.GONE
            progressTintList = ColorStateList.valueOf(theme.accent)
            progressBackgroundTintList = ColorStateList.valueOf(theme.subtle)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                dp(8),
            ).apply { topMargin = dp(8) }
        }
        card.addView(dupProgress)

        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(10) }
        }
        dupButton = primaryButton("Найти дубликаты").apply {
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        dupButton.setOnClickListener { onFindDuplicates() }
        row.addView(dupButton)

        dupCancelButton = secondaryButton("Отменить").apply {
            visibility = View.GONE
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { marginStart = dp(8) }
        }
        dupCancelButton.setOnClickListener {
            if (scanning) {
                scanCancelled.set(true)
                dupStatus.text = "Останавливаю поиск…"
                dupCancelButton.isEnabled = false
            }
        }
        row.addView(dupCancelButton)
        card.addView(row)

        dupList = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        card.addView(dupList)

        dupSummary = bodyText()
        dupSummary.fontFeatureSettings = "tnum"
        dupSummary.visibility = View.GONE
        card.addView(dupSummary)

        dupDeleteButton = primaryButton("Удалить отмеченные через системное подтверждение")
        dupDeleteButton.visibility = View.GONE
        dupDeleteButton.setOnClickListener { confirmDeleteSelected() }
        card.addView(dupDeleteButton)
        return card
    }

    // --- Раздел 1: отчёт ---

    private fun startReport() {
        if (reportLoading) return
        reportLoading = true
        reportButton.isEnabled = false
        reportStatus.text = "Считаю отчёт…"
        val ctx = applicationContext
        executor.execute {
            val report = try {
                StorageAdvisor.buildReport(ctx)
            } catch (_: Throwable) {
                null
            }
            main.post {
                if (isFinishing || isDestroyed) return@post
                reportLoading = false
                reportButton.isEnabled = true
                if (report == null) {
                    reportStatus.text = "Не удалось построить отчёт."
                    reportBarBox.visibility = View.GONE
                    reportRowsBox.removeAllViews()
                    reportBody.visibility = View.GONE
                    return@post
                }
                renderReport(report)
            }
        }
    }

    private fun renderReport(report: StorageAdvisor.Report) {
        reportBuilt = true
        reportHadApps = report.appsBytes != null
        val used = (report.totalBytes - report.freeBytes).coerceAtLeast(0L)
        val totalSafe = report.totalBytes.coerceAtLeast(1L)

        // Визуальная полоска памяти
        reportBarBox.removeAllViews()
        reportBarBox.visibility = View.VISIBLE
        val barSegments = listOf(
            Triple(report.appsBytes ?: 0L, theme.accent, "Приложения"),
            Triple(report.videosBytes, Color.rgb(56, 189, 248), "Видео"),
            Triple(report.imagesBytes, Color.rgb(167, 139, 250), "Фото"),
            Triple(report.downloadsBytes, theme.warn, "Загрузки"),
        )
        for ((bytes, color, _) in barSegments) {
            if (bytes <= 0L) continue
            val weight = (bytes.toFloat() / totalSafe.toFloat()).coerceAtLeast(0.02f)
            reportBarBox.addView(View(this).apply {
                background = roundedShape(color, dp(4))
                layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, weight).apply {
                    marginEnd = dp(2)
                }
            })
        }
        val freeWeight = (report.freeBytes.toFloat() / totalSafe.toFloat()).coerceAtLeast(0.02f)
        reportBarBox.addView(View(this).apply {
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, freeWeight)
        })

        // Компактные строки категорий в стиле приложения
        reportRowsBox.removeAllViews()
        addMetricRow(reportRowsBox, "Занято / свободно", "${StorageAdvisor.formatSize(used)} из ${StorageAdvisor.formatSize(report.totalBytes)}", theme.text, "свободно ${StorageAdvisor.formatSize(report.freeBytes)}")
        when {
            report.appsBytes != null ->
                addMetricRow(reportRowsBox, "Приложения (${report.installedCount} шт.)", StorageAdvisor.formatSize(report.appsBytes), theme.accent)
            report.appsError != null ->
                addMetricRow(reportRowsBox, "Приложения (${report.installedCount} шт.)", report.appsError, theme.warn)
            else ->
                addMetricRow(reportRowsBox, "Приложения (${report.installedCount} шт.)", "нужен доступ", theme.muted, "раздел 2")
        }
        addMetricRow(reportRowsBox, "Фото (${filesText(report.imagesCount)})", StorageAdvisor.formatSize(report.imagesBytes), Color.rgb(167, 139, 250))
        addMetricRow(reportRowsBox, "Видео (${filesText(report.videosCount)})", StorageAdvisor.formatSize(report.videosBytes), Color.rgb(56, 189, 248))
        addMetricRow(reportRowsBox, "Загрузки (${filesText(report.downloadsCount)})", StorageAdvisor.formatSize(report.downloadsBytes), theme.warn)
        for (m in report.messenger) {
            addMetricRow(reportRowsBox, "${m.name} (${filesText(m.count)})", StorageAdvisor.formatSize(m.bytes), theme.accent)
        }

        val notes = ArrayList<String>()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            notes.add("В Android 10+ чужие загрузки не видны через MediaStore: учитываются только файлы, созданные самим MultiStation.")
        }
        if (report.messenger.isEmpty()) {
            notes.add("WhatsApp и Telegram: фото и видео из их папок в медиатеке не найдены.")
        }
        if (!MediaStoreBridge.hasMediaPermission(this)) {
            notes.add("Фото, видео, загрузки и папки мессенджеров не посчитаны: нет доступа к фото и видео.")
        } else if (isPartialMediaAccess()) {
            notes.add("Выбран частичный доступ к фото и видео — учтены только отмеченные файлы.")
        }
        if (report.appsBytes == null && report.appsError == null) {
            notes.add("Чтобы увидеть размер приложений, включите доступ «Статистика использования» в разделе 2.")
        }
        if (notes.isNotEmpty()) {
            reportBody.visibility = View.VISIBLE
            reportBody.text = notes.joinToString("\n") { "• $it" }
            reportBody.setTextColor(theme.muted)
            reportBody.textSize = 12f
        } else {
            reportBody.visibility = View.GONE
        }
        reportStatus.text = "Отчёт готов. Только чтение, данные никуда не отправлялись."
    }

    private fun addMetricRow(parent: LinearLayout, title: String, value: String, dotColor: Int, sub: String? = null) {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = roundedShape(theme.subtle, dp(10), theme.border)
            setPadding(dp(12), dp(9), dp(12), dp(9))
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(6) }
        }
        row.addView(View(this).apply {
            background = roundedShape(dotColor, dp(5))
            layoutParams = LinearLayout.LayoutParams(dp(9), dp(9)).apply { marginEnd = dp(10) }
        })
        val labelWrap = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        labelWrap.addView(TextView(this).apply {
            text = title
            textSize = 13f
            setTextColor(theme.text)
        })
        if (sub != null) {
            labelWrap.addView(TextView(this).apply {
                text = sub
                textSize = 11f
                setTextColor(theme.muted)
                fontFeatureSettings = "tnum"
            })
        }
        row.addView(labelWrap)
        row.addView(TextView(this).apply {
            text = value
            textSize = 13f
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(theme.text)
            fontFeatureSettings = "tnum"
        })
        parent.addView(row)
    }

    // --- Раздел 2: давно не открытые приложения ---

    private fun refreshIdleSection() {
        if (idleLoading) return
        if (!StorageAdvisor.hasUsageAccess(this)) {
            idleLoaded = true
            idleAccessButton.visibility = View.VISIBLE
            idleRefreshButton.visibility = View.GONE
            idleList.removeAllViews()
            idleStatus.text = "Доступ «Статистика использования» выключен. Включите его для MultiStation в настройках Android — MultiStation только читает статистику и ничего не удаляет."
            return
        }
        idleLoading = true
        idleAccessButton.visibility = View.GONE
        idleRefreshButton.visibility = View.VISIBLE
        idleRefreshButton.isEnabled = false
        idleStatus.text = "Ищу приложения, которые не открывали больше 3 месяцев…"
        idleList.removeAllViews()
        val ctx = applicationContext
        executor.execute {
            val report = try {
                StorageAdvisor.findIdleApps(ctx)
            } catch (_: Throwable) {
                null
            }
            main.post {
                if (isFinishing || isDestroyed) return@post
                idleLoading = false
                idleRefreshButton.isEnabled = true
                if (report == null) {
                    idleStatus.text = "Не удалось получить статистику использования."
                    return@post
                }
                renderIdle(report)
            }
        }
    }

    private fun renderIdle(report: StorageAdvisor.IdleReport) {
        val now = System.currentTimeMillis()
        if (report.apps.isEmpty()) {
            idleStatus.text = report.note ?: "Давно не открытых приложений с занятым местом не нашлось."
            return
        }
        val head = "По статистике Android не открывали больше 3 месяцев: ${report.apps.size} (показаны самые крупные)."
        idleStatus.text = if (report.note != null) "$head ${report.note}." else head
        for (app in report.apps) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                background = roundedShape(theme.subtle, dp(10), theme.border)
                setPadding(dp(12), dp(10), dp(12), dp(10))
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                ).apply { topMargin = dp(8) }
            }
            row.addView(TextView(this).apply {
                text = app.label
                textSize = 14f
                setTextColor(theme.text)
                setTypeface(typeface, Typeface.BOLD)
            })
            row.addView(TextView(this).apply {
                text = "${StorageAdvisor.idleTimeText(app.lastUsedAtMs, now)} · ${StorageAdvisor.formatSize(app.sizeBytes)}"
                textSize = 12f
                setTextColor(theme.muted)
                fontFeatureSettings = "tnum"
                setPadding(0, dp(2), 0, dp(8))
            })
            row.addView(secondaryButton("Открыть сведения о приложении").apply {
                textSize = 13f
                setOnClickListener { openAppDetails(app.packageName) }
            })
            idleList.addView(row)
        }
    }

    private fun openAppDetails(pkg: String) {
        refreshIdleOnResume = true
        try {
            startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$pkg")))
        } catch (t: Throwable) {
            idleStatus.text = "Не удалось открыть сведения о приложении: ${t.message ?: t.javaClass.simpleName}"
        }
    }

    private fun openUsageAccessSettings() {
        val candidates = ArrayList<Intent>()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            candidates.add(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS, Uri.parse("package:$packageName")))
        }
        candidates.add(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS))
        for (intent in candidates) {
            try {
                startActivity(intent)
                return
            } catch (_: Throwable) {
            }
        }
        idleStatus.text = "Экран «Статистика использования» недоступен на этом устройстве."
    }

    // --- Раздел 3: дубликаты ---

    private fun onFindDuplicates() {
        if (scanning) return
        if (MediaStoreBridge.hasMediaPermission(this)) {
            startDuplicateScan()
        } else {
            pendingAfterPermission = {
                if (MediaStoreBridge.hasMediaPermission(this)) {
                    startDuplicateScan()
                } else {
                    dupStatus.text = "Без доступа к фото и видео дубликаты не найти: нажмите «Найти дубликаты» ещё раз и разрешите доступ."
                }
            }
            requestMediaPermission()
        }
    }

    private fun startDuplicateScan() {
        if (scanning) return
        scanning = true
        scanCancelled.set(false)
        dupButton.isEnabled = false
        dupCancelButton.isEnabled = true
        dupCancelButton.visibility = View.VISIBLE
        dupProgress.visibility = View.VISIBLE
        dupProgress.isIndeterminate = true
        dupList.removeAllViews()
        dupSummary.visibility = View.GONE
        dupDeleteButton.visibility = View.GONE
        dupStates = mutableListOf()
        dupStatus.text = "Собираю список файлов…"
        val ctx = applicationContext
        executor.execute {
            val result = try {
                StorageAdvisor.findDuplicates(ctx, scanCancelled) { checked, total ->
                    main.post {
                        if (!scanCancelled.get() && !isFinishing && !isDestroyed) {
                            dupProgress.isIndeterminate = false
                            dupProgress.progress = if (total > 0) (checked * 100 / total).coerceIn(0, 100) else 0
                            dupStatus.text = "Проверяю содержимое: $checked из $total файлов…"
                        }
                    }
                }
            } catch (_: Throwable) {
                null
            }
            main.post {
                if (isFinishing || isDestroyed) return@post
                scanning = false
                dupButton.isEnabled = true
                dupCancelButton.visibility = View.GONE
                dupProgress.visibility = View.GONE
                if (scanCancelled.get()) {
                    dupStatus.text = "Поиск отменён — ничего не удалено."
                    return@post
                }
                if (result == null) {
                    dupStatus.text = "Не удалось прочитать медиатеку."
                    return@post
                }
                dupStates = result.groups.map { g ->
                    GroupState(g.hash, g.items, 0, BooleanArray(g.items.size) { it != 0 && g.items[it].systemDeletable })
                }.toMutableList()
                val details = ArrayList<String>()
                if (result.unreadable > 0) details.add("не удалось прочитать файлов: ${result.unreadable}")
                if (isPartialMediaAccess()) details.add("учитываются только выбранные файлы (частичный доступ)")
                val suffix = if (details.isEmpty()) "" else " (${details.joinToString("; ")})"
                dupStatus.text = if (dupStates.isEmpty()) {
                    "Дубликатов не найдено: проверено ${result.checked} ${StorageAdvisor.plural(result.checked.toLong(), "файл", "файла", "файлов")} с одинаковым размером$suffix."
                } else {
                    "Найдено групп дубликатов: ${dupStates.size}; проверено ${result.checked} файлов-кандидатов$suffix."
                }
                renderDuplicates()
                updateDuplicateSummary()
            }
        }
    }

    private fun renderDuplicates() {
        dupList.removeAllViews()
        val dateFormat = SimpleDateFormat("dd.MM.yyyy", Locale.getDefault())
        dupStates.forEach { state ->
            val size = state.items.firstOrNull()?.size ?: 0L
            val recoverable = size * (state.items.size - 1).coerceAtLeast(0)
            val groupCard = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                background = roundedShape(theme.subtle, dp(12), theme.border)
                setPadding(dp(12), dp(12), dp(12), dp(12))
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                ).apply { topMargin = dp(12) }
            }
            groupCard.addView(TextView(this).apply {
                text = "Одинаковые файлы: ${state.items.size} · по ${StorageAdvisor.formatSize(size)} · можно освободить ${StorageAdvisor.formatSize(recoverable)}"
                textSize = 13f
                setTextColor(theme.text)
                setTypeface(typeface, Typeface.BOLD)
                setLineSpacing(0f, 1.25f)
                setPadding(0, 0, 0, dp(6))
                fontFeatureSettings = "tnum"
            })
            state.items.forEachIndexed { index, item ->
                val kept = index == state.keepIndex
                val itemBox = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    background = roundedShape(
                        if (kept) withAlpha(theme.accent, 34) else theme.surface,
                        dp(10),
                        if (kept) withAlpha(theme.accent, 110) else theme.border,
                    )
                    setPadding(dp(10), dp(6), dp(10), dp(8))
                    layoutParams = LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT,
                    ).apply { topMargin = dp(6) }
                }
                val label = buildString {
                    append(item.name.ifBlank { "Без имени" })
                    append("\n")
                    append("${dateFormat.format(Date(item.dateModifiedMs))} · ${StorageAdvisor.formatSize(item.size)} · ${item.bucket.ifBlank { item.kind.label }}")
                    when {
                        kept -> append("\nостаётся, не удаляется")
                        item.systemDeletable -> append("\nна удаление — отметить")
                        else -> append("\nиз «Загрузок»: удалите вручную в файлах")
                    }
                }
                itemBox.addView(CheckBox(this).apply {
                    text = label
                    textSize = 13f
                    setTextColor(if (kept) theme.muted else theme.text)
                    buttonTintList = ColorStateList.valueOf(theme.accent)
                    setLineSpacing(0f, 1.25f)
                    minHeight = dp(48)
                    isChecked = !kept && state.selected[index]
                    isEnabled = !kept && item.systemDeletable
                    setOnCheckedChangeListener { _, checked ->
                        if (index != state.keepIndex) {
                            state.selected[index] = checked
                            updateDuplicateSummary()
                        }
                    }
                })
                if (!kept) {
                    itemBox.addView(secondaryButton("Оставить этот").apply {
                        textSize = 12f
                        setOnClickListener {
                            val oldKeep = state.keepIndex
                            state.keepIndex = index
                            state.selected[index] = false
                            if (oldKeep != index) state.selected[oldKeep] = state.items[oldKeep].systemDeletable
                            renderDuplicates()
                            updateDuplicateSummary()
                        }
                    })
                }
                groupCard.addView(itemBox)
            }
            dupList.addView(groupCard)
        }
    }

    private fun selectedForDelete(): List<StorageAdvisor.Item> {
        val result = ArrayList<StorageAdvisor.Item>()
        for (state in dupStates) {
            state.items.forEachIndexed { index, item ->
                if (index != state.keepIndex && state.selected[index]) result.add(item)
            }
        }
        return result
    }

    private fun updateDuplicateSummary() {
        if (dupStates.isEmpty()) {
            dupSummary.visibility = View.GONE
            dupDeleteButton.visibility = View.GONE
            return
        }
        val selected = selectedForDelete()
        val count = selected.size
        val bytes = selected.sumOf { it.size }
        val files = StorageAdvisor.plural(count.toLong(), "файл", "файла", "файлов")
        dupSummary.visibility = View.VISIBLE
        dupSummary.text = "Групп дубликатов: ${dupStates.size}. Отмечено к удалению: $count $files · ~${StorageAdvisor.formatSize(bytes)}. По одному файлу в группе остаётся."
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            dupDeleteButton.visibility = View.VISIBLE
            dupDeleteButton.isEnabled = count > 0
            dupDeleteButton.text = "Удалить отмеченные через системное подтверждение ($count)"
        } else {
            dupDeleteButton.visibility = View.GONE
            dupStatus.text = "Удаление дубликатов доступно на Android 11 и новее: MultiStation не удаляет файлы сам."
        }
    }

    private fun confirmDeleteSelected() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        val selected = selectedForDelete()
        if (selected.isEmpty()) return
        val keepers = dupStates
            .filter { state -> state.items.indices.any { it != state.keepIndex && state.selected[it] } }
            .map { it.items[it.keepIndex] }
        dupDeleteButton.isEnabled = false
        val ctx = applicationContext
        executor.execute {
            val intact = keepers.all { StorageAdvisor.isUnchanged(ctx, it) }
            main.post {
                if (isFinishing || isDestroyed) return@post
                dupDeleteButton.isEnabled = true
                if (intact) {
                    requestDelete(selected)
                } else {
                    dupStatus.text = "Файл, который должен остаться, изменён или удалён — ничего не удалено. Повторите поиск дубликатов."
                }
            }
        }
    }

    private fun requestDelete(selected: List<StorageAdvisor.Item>) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        val uris = ArrayList<Uri>(selected.map { it.uri })
        pendingDeleteUris = uris.toHashSet()
        try {
            val request = MediaStore.createDeleteRequest(contentResolver, uris)
            startIntentSenderForResult(request.intentSender, REQ_DELETE, null, 0, 0, 0)
        } catch (t: Throwable) {
            pendingDeleteUris = emptySet()
            dupStatus.text = "Система не открыла окно подтверждения удаления: ${t.message ?: t.javaClass.simpleName}"
        }
    }

    private fun applyDeleted(deleted: Set<Uri>) {
        val remaining = ArrayList<GroupState>()
        for (state in dupStates) {
            val keptUri = state.items.getOrNull(state.keepIndex)?.uri
            val left = state.items.indices.filter { state.items[it].uri !in deleted }
            val items = left.map { state.items[it] }
            if (items.size >= 2) {
                val newKeep = items.indexOfFirst { it.uri == keptUri }.let { if (it >= 0) it else 0 }
                val selected = BooleanArray(items.size) { it != newKeep && state.selected[left[it]] }
                remaining.add(GroupState(state.hash, items, newKeep, selected))
            }
        }
        dupStates = remaining
        dupStatus.text = if (deleted.isEmpty()) {
            "Удаление подтверждено в системном окне. Повторите поиск, чтобы обновить список."
        } else {
            "Система удалила выбранные файлы: ${deleted.size}. MultiStation сам ничего не удалял. Постройте отчёт заново."
        }
        renderDuplicates()
        updateDuplicateSummary()
    }

    // --- Разрешения и возвраты ---

    private fun requestMediaPermission() {
        val need = MediaStoreBridge.mediaPermissions()
            .filter { it != Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED }
        requestPermissions(need.toTypedArray(), REQ_MEDIA)
    }

    private fun isPartialMediaAccess(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return false
        val pm = packageManager
        val full = pm.checkPermission(Manifest.permission.READ_MEDIA_IMAGES, packageName) == PackageManager.PERMISSION_GRANTED ||
            pm.checkPermission(Manifest.permission.READ_MEDIA_VIDEO, packageName) == PackageManager.PERMISSION_GRANTED
        val partial = pm.checkPermission(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED, packageName) == PackageManager.PERMISSION_GRANTED
        return partial && !full
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_MEDIA) {
            val action = pendingAfterPermission
            pendingAfterPermission = null
            action?.invoke()
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_DELETE) {
            val deleted = pendingDeleteUris
            pendingDeleteUris = emptySet()
            if (resultCode == RESULT_OK) {
                applyDeleted(deleted)
            } else {
                dupStatus.text = "Удаление отменено в системном окне — ничего не удалено."
            }
        }
    }

    override fun onResume() {
        super.onResume()
        val hasAccess = StorageAdvisor.hasUsageAccess(this)
        if (!idleLoaded || hasAccess != lastUsageAccess || refreshIdleOnResume) {
            refreshIdleOnResume = false
            lastUsageAccess = hasAccess
            refreshIdleSection()
        }
        if (reportBuilt && !reportHadApps && hasAccess) {
            reportStatus.text = "Доступ «Статистика использования» включён — нажмите «Построить отчёт», чтобы учесть размер приложений."
        }
    }

    override fun onDestroy() {
        scanCancelled.set(true)
        executor.shutdownNow()
        super.onDestroy()
    }

    // --- Оформление в цветах текущей темы ---

    private fun resolveTheme(intent: Intent?): ThemePalette {
        val systemDark = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        val fallbackLight = !systemDark

        val bg = intent?.getIntExtra(EXTRA_BG, 0)?.takeIf { it != 0 }
        val isLight = if (intent?.hasExtra(EXTRA_IS_LIGHT) == true) {
            intent.getBooleanExtra(EXTRA_IS_LIGHT, fallbackLight)
        } else {
            fallbackLight
        }

        val def = if (isLight) {
            ThemePalette(
                bg = Color.rgb(244, 246, 248),
                surface = Color.rgb(255, 255, 255),
                subtle = Color.rgb(236, 240, 243),
                text = Color.rgb(20, 24, 28),
                muted = Color.rgb(86, 98, 108),
                border = Color.rgb(216, 222, 228),
                accent = Color.rgb(31, 111, 74),
                accentText = Color.WHITE,
                warn = Color.rgb(180, 110, 12),
                danger = Color.rgb(185, 42, 42),
                disabled = Color.rgb(190, 198, 204),
                isLight = true,
            )
        } else {
            ThemePalette(
                bg = Color.rgb(11, 17, 24),
                surface = Color.rgb(18, 26, 36),
                subtle = Color.rgb(26, 36, 48),
                text = Color.rgb(236, 241, 246),
                muted = Color.rgb(148, 163, 180),
                border = Color.rgb(42, 54, 68),
                accent = Color.rgb(86, 199, 242),
                accentText = Color.rgb(10, 20, 30),
                warn = Color.rgb(245, 178, 66),
                danger = Color.rgb(248, 113, 113),
                disabled = Color.rgb(55, 68, 82),
                isLight = false,
            )
        }

        return def.copy(
            bg = bg ?: def.bg,
            surface = intent?.getIntExtra(EXTRA_SURFACE, 0)?.takeIf { it != 0 } ?: def.surface,
            subtle = intent?.getIntExtra(EXTRA_SUBTLE, 0)?.takeIf { it != 0 } ?: def.subtle,
            text = intent?.getIntExtra(EXTRA_TEXT, 0)?.takeIf { it != 0 } ?: def.text,
            muted = intent?.getIntExtra(EXTRA_MUTED, 0)?.takeIf { it != 0 } ?: def.muted,
            border = intent?.getIntExtra(EXTRA_BORDER, 0)?.takeIf { it != 0 } ?: def.border,
            accent = intent?.getIntExtra(EXTRA_ACCENT, 0)?.takeIf { it != 0 } ?: def.accent,
            accentText = intent?.getIntExtra(EXTRA_ACCENT_TEXT, 0)?.takeIf { it != 0 } ?: def.accentText,
            warn = intent?.getIntExtra(EXTRA_WARN, 0)?.takeIf { it != 0 } ?: def.warn,
            danger = intent?.getIntExtra(EXTRA_DANGER, 0)?.takeIf { it != 0 } ?: def.danger,
        )
    }

    private fun withAlpha(color: Int, alpha: Int): Int =
        Color.argb(alpha.coerceIn(0, 255), Color.red(color), Color.green(color), Color.blue(color))

    private fun roundedShape(fill: Int, radiusPx: Int, stroke: Int = 0): GradientDrawable =
        GradientDrawable().apply {
            cornerRadius = radiusPx.toFloat()
            setColor(fill)
            if (stroke != 0) setStroke(dp(1), stroke)
        }

    private fun collapsibleHint(title: String, body: String, inCard: Boolean = false): LinearLayout {
        var expanded = false
        val wrap = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            if (!inCard) {
                background = roundedShape(theme.surface, dp(12), theme.border)
                setPadding(dp(14), dp(10), dp(14), dp(10))
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                ).apply { bottomMargin = dp(14) }
            } else {
                setPadding(0, dp(6), 0, dp(2))
            }
        }
        val titleView = TextView(this).apply {
            text = "▸ $title"
            textSize = 12f
            setTextColor(if (inCard) theme.muted else theme.text)
            if (!inCard) setTypeface(typeface, Typeface.BOLD)
            setPadding(0, dp(4), 0, dp(4))
        }
        val bodyView = TextView(this).apply {
            text = body
            textSize = 12f
            setTextColor(theme.muted)
            setLineSpacing(0f, 1.32f)
            visibility = View.GONE
            setPadding(dp(12), dp(2), 0, dp(4))
        }
        titleView.setOnClickListener {
            expanded = !expanded
            bodyView.visibility = if (expanded) View.VISIBLE else View.GONE
            titleView.text = "${if (expanded) "▾" else "▸"} $title"
        }
        wrap.addView(titleView)
        wrap.addView(bodyView)
        return wrap
    }

    private fun filesText(count: Int): String =
        "$count ${StorageAdvisor.plural(count.toLong(), "файл", "файла", "файлов")}"

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density + 0.5f).toInt()

    private fun card(title: String, step: String): LinearLayout {
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = roundedShape(theme.surface, dp(14), theme.border)
            setPadding(dp(16), dp(14), dp(16), dp(16))
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { bottomMargin = dp(14) }
        }
        val head = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        head.addView(TextView(this).apply {
            text = step
            textSize = 12f
            gravity = Gravity.CENTER
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(theme.accent)
            background = roundedShape(withAlpha(theme.accent, 36), dp(8))
            layoutParams = LinearLayout.LayoutParams(dp(26), dp(26)).apply { marginEnd = dp(10) }
        })
        head.addView(TextView(this).apply {
            text = title
            textSize = 16f
            setTextColor(theme.text)
            setTypeface(typeface, Typeface.BOLD)
        })
        card.addView(head)
        return card
    }

    private fun bodyText(text: String = ""): TextView = TextView(this).apply {
        this.text = text
        textSize = 13f
        setTextColor(theme.text)
        setLineSpacing(0f, 1.3f)
        setPadding(0, dp(8), 0, 0)
    }

    private fun mutedText(text: String = ""): TextView = TextView(this).apply {
        this.text = text
        textSize = 13f
        setTextColor(theme.muted)
        setLineSpacing(0f, 1.3f)
        setPadding(0, dp(8), 0, 0)
    }

    private fun primaryButton(label: String): Button = Button(this).apply {
        text = label
        isAllCaps = false
        isSingleLine = false
        gravity = Gravity.CENTER
        textSize = 14f
        setTypeface(typeface, Typeface.BOLD)
        minHeight = dp(48)
        setPadding(dp(16), dp(10), dp(16), dp(10))
        setTextColor(theme.accentText)
        background = roundedShape(theme.accent, dp(12))
        stateListAnimator = null
        layoutParams = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT,
        ).apply { topMargin = dp(12) }
    }

    private fun secondaryButton(label: String, compact: Boolean = false): Button = Button(this).apply {
        text = label
        isAllCaps = false
        isSingleLine = false
        gravity = Gravity.CENTER
        textSize = 13f
        minHeight = if (compact) dp(44) else dp(46)
        setPadding(if (compact) dp(8) else dp(14), dp(8), if (compact) dp(8) else dp(14), dp(8))
        setTextColor(theme.text)
        background = roundedShape(theme.subtle, dp(10), theme.border)
        stateListAnimator = null
    }

    companion object {
        private const val REQ_MEDIA = 71
        private const val REQ_DELETE = 72

        const val EXTRA_BG = "theme_bg"
        const val EXTRA_SURFACE = "theme_surface"
        const val EXTRA_SUBTLE = "theme_subtle"
        const val EXTRA_TEXT = "theme_text"
        const val EXTRA_MUTED = "theme_muted"
        const val EXTRA_BORDER = "theme_border"
        const val EXTRA_ACCENT = "theme_accent"
        const val EXTRA_ACCENT_TEXT = "theme_accent_text"
        const val EXTRA_WARN = "theme_warn"
        const val EXTRA_DANGER = "theme_danger"
        const val EXTRA_IS_LIGHT = "theme_is_light"

        /** Удобная фабрика запуска из WebView-моста с цветами текущей темы MultiStation. */
        fun createIntent(
            context: Context,
            bg: Int,
            surface: Int,
            subtle: Int,
            text: Int,
            muted: Int,
            border: Int,
            accent: Int,
            accentText: Int,
            isLight: Boolean,
            warn: Int = 0,
            danger: Int = 0,
        ): Intent = Intent(context, StorageAdvisorActivity::class.java).apply {
            putExtra(EXTRA_BG, bg)
            putExtra(EXTRA_SURFACE, surface)
            putExtra(EXTRA_SUBTLE, subtle)
            putExtra(EXTRA_TEXT, text)
            putExtra(EXTRA_MUTED, muted)
            putExtra(EXTRA_BORDER, border)
            putExtra(EXTRA_ACCENT, accent)
            putExtra(EXTRA_ACCENT_TEXT, accentText)
            putExtra(EXTRA_IS_LIGHT, isLight)
            if (warn != 0) putExtra(EXTRA_WARN, warn)
            if (danger != 0) putExtra(EXTRA_DANGER, danger)
        }
    }
}
