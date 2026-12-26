package com.dpp.multistation

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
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
import android.widget.ScrollView
import android.widget.TextView
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * «Рекомендации по месту» (А7): спокойный отчёт без «чистильщика».
 * Только чтение и переходы в системные экраны; дубликаты удаляются
 * исключительно через системное окно подтверждения MediaStore.createDeleteRequest.
 */
class StorageAdvisorActivity : Activity() {
    private lateinit var reportStatus: TextView
    private lateinit var reportBody: TextView
    private lateinit var reportButton: Button
    private lateinit var idleStatus: TextView
    private lateinit var idleList: LinearLayout
    private lateinit var idleAccessButton: Button
    private lateinit var idleRefreshButton: Button
    private lateinit var dupStatus: TextView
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
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(16), dp(16), dp(24))
        }

        box.addView(TextView(this).apply {
            text = "Рекомендации по месту"
            textSize = 22f
            setTextColor(COLOR_TEXT)
            setTypeface(typeface, Typeface.BOLD)
        })
        box.addView(TextView(this).apply {
            text = "Всё считается только на этом телефоне и никуда не отправляется. MultiStation ничего не удаляет сам: приложения — только через системный экран сведений, дубликаты — только через системное окно подтверждения Android. Кэш чужих приложений, «ускорители» и «очистить всё» здесь не делаются."
            textSize = 13f
            setTextColor(COLOR_MUTED)
            setLineSpacing(0f, 1.3f)
            setPadding(0, dp(8), 0, dp(16))
        })

        box.addView(buildReportCard())
        box.addView(buildIdleCard())
        box.addView(buildDuplicatesCard())

        box.addView(TextView(this).apply {
            text = "Разрешения запрашиваются только при нажатии кнопок на этом экране, не при установке. Передача файлов на домашний узел и упорядочивание папок — в следующих версиях."
            textSize = 12f
            setTextColor(COLOR_MUTED)
            setLineSpacing(0f, 1.3f)
        })

        box.addView(Button(this).apply {
            text = "Назад"
            isAllCaps = false
            textSize = 14f
            minHeight = dp(48)
            setOnClickListener { finish() }
        })

        val root = ScrollView(this).apply {
            setBackgroundColor(COLOR_BG)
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
            box.setPadding(dp(16) + left, dp(16) + top, dp(16) + right, dp(24) + bottom)
            insets
        }
        root.addView(box)
        setContentView(root)
        applySystemBarIcons(window, true)
        root.requestApplyInsets()
    }

    private fun buildReportCard(): LinearLayout {
        val card = card("1. Отчёт о занятом месте")
        card.addView(mutedText("Только чтение. Память телефона, приложения, фото, видео, загрузки и папки WhatsApp/Telegram (фото и видео из медиатеки)."))
        reportStatus = mutedText("Отчёт ещё не построен.")
        card.addView(reportStatus)
        reportBody = bodyText()
        reportBody.fontFeatureSettings = "tnum"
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
        val card = card("2. Давно не открытые приложения")
        card.addView(mutedText("Приложения, которые вы не открывали больше 3 месяцев. Для этого нужен доступ «Статистика использования» — его включает сам пользователь в настройках Android, MultiStation только читает статистику. Удалить или отключить приложение можно только на системном экране «Сведения о приложении»."))
        idleStatus = mutedText()
        card.addView(idleStatus)
        idleAccessButton = primaryButton("Открыть «Статистика использования»")
        idleAccessButton.setOnClickListener { openUsageAccessSettings() }
        card.addView(idleAccessButton)
        idleRefreshButton = secondaryButton("Обновить список")
        idleRefreshButton.setOnClickListener { refreshIdleSection() }
        card.addView(idleRefreshButton)
        idleList = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        card.addView(idleList)
        return card
    }

    private fun buildDuplicatesCard(): LinearLayout {
        val card = card("3. Дубликаты фото, видео и загрузок")
        card.addView(mutedText("Сравнение по содержимому файла (SHA-256), а не по имени. Сначала файлы одного размера, затем хэш. Удаление — только на Android 11+ и только через системное окно подтверждения: сам MultiStation файлы не удаляет."))
        dupStatus = mutedText()
        card.addView(dupStatus)
        val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        dupButton = primaryButton("Найти дубликаты")
        dupButton.setOnClickListener { onFindDuplicates() }
        row.addView(
            dupButton,
            LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f),
        )
        dupCancelButton = secondaryButton("Отменить")
        dupCancelButton.visibility = View.GONE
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
                    reportBody.text = ""
                    return@post
                }
                renderReport(report)
            }
        }
    }

    private fun renderReport(report: StorageAdvisor.Report) {
        reportBuilt = true
        reportHadApps = report.appsBytes != null
        val lines = ArrayList<String>()
        val used = (report.totalBytes - report.freeBytes).coerceAtLeast(0L)
        lines.add("Память: занято ${StorageAdvisor.formatSize(used)} из ${StorageAdvisor.formatSize(report.totalBytes)} · свободно ${StorageAdvisor.formatSize(report.freeBytes)}")
        when {
            report.appsBytes != null ->
                lines.add("Приложения: ${StorageAdvisor.formatSize(report.appsBytes)} · учтено ${report.installedCount} шт.")
            report.appsError != null ->
                lines.add("Приложения: ${report.appsError} · видно приложению ${report.installedCount} шт.")
            else ->
                lines.add("Приложения: видно приложению ${report.installedCount} шт.; размер требует доступ «Статистика использования» (кнопка в разделе 2).")
        }
        lines.add("Фото: ${StorageAdvisor.formatSize(report.imagesBytes)} · ${filesText(report.imagesCount)}")
        lines.add("Видео: ${StorageAdvisor.formatSize(report.videosBytes)} · ${filesText(report.videosCount)}")
        lines.add("Загрузки: ${StorageAdvisor.formatSize(report.downloadsBytes)} · ${filesText(report.downloadsCount)}")
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            lines.add("В Android 10+ чужие загрузки не видны приложению через MediaStore: учитываются только файлы, созданные самим MultiStation.")
        }
        if (report.messenger.isEmpty()) {
            lines.add("WhatsApp и Telegram: фото и видео из их папок в медиатеке не найдены.")
        } else {
            for (m in report.messenger) {
                lines.add("${m.name} (фото и видео): ${StorageAdvisor.formatSize(m.bytes)} · ${filesText(m.count)}")
            }
        }
        val notes = ArrayList<String>()
        if (!MediaStoreBridge.hasMediaPermission(this)) {
            notes.add("Фото, видео, загрузки и папки мессенджеров не посчитаны: нет доступа к фото и видео.")
        } else if (isPartialMediaAccess()) {
            notes.add("Выбран частичный доступ к фото и видео — учтены только отмеченные файлы.")
        }
        if (report.appsBytes == null && report.appsError == null) {
            notes.add("Чтобы увидеть размер приложений, включите доступ «Статистика использования» в разделе 2.")
        }
        if (notes.isNotEmpty()) {
            lines.add("")
            for (n in notes) lines.add("• $n")
        }
        reportBody.text = lines.joinToString("\n")
        reportStatus.text = "Отчёт готов. Только чтение, данные никуда не отправлялись."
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
        idleStatus.text = if (report.note != null) "$head $report.note." else head
        for (app in report.apps) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, dp(12), 0, 0)
            }
            row.addView(TextView(this).apply {
                text = app.label
                textSize = 15f
                setTextColor(COLOR_TEXT)
                setTypeface(typeface, Typeface.BOLD)
            })
            row.addView(TextView(this).apply {
                text = "${StorageAdvisor.idleTimeText(app.lastUsedAtMs, now)} · занимает ${StorageAdvisor.formatSize(app.sizeBytes)}"
                textSize = 13f
                setTextColor(COLOR_MUTED)
                fontFeatureSettings = "tnum"
            })
            row.addView(Button(this).apply {
                text = "Открыть сведения о приложении"
                isAllCaps = false
                textSize = 13f
                minHeight = dp(48)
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
        dupList.removeAllViews()
        dupSummary.text = ""
        dupDeleteButton.visibility = View.GONE
        dupStates = mutableListOf()
        dupStatus.text = "Собираю список файлов…"
        val ctx = applicationContext
        executor.execute {
            val result = try {
                StorageAdvisor.findDuplicates(ctx, scanCancelled) { checked, total ->
                    main.post {
                        if (!scanCancelled.get() && !isFinishing && !isDestroyed) {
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
        dupStates.forEachIndexed { groupIndex, state ->
            val size = state.items.firstOrNull()?.size ?: 0L
            val recoverable = size * (state.items.size - 1).coerceAtLeast(0)
            val header = TextView(this).apply {
                text = "Совпадают по SHA-256: ${state.items.size} ${StorageAdvisor.plural(state.items.size.toLong(), "файл", "файла", "файлов")} · по ${StorageAdvisor.formatSize(size)} · можно освободить ${StorageAdvisor.formatSize(recoverable)}"
                textSize = 14f
                setTextColor(COLOR_TEXT)
                setTypeface(typeface, Typeface.BOLD)
                setLineSpacing(0f, 1.25f)
                setPadding(0, dp(16), 0, dp(4))
                fontFeatureSettings = "tnum"
            }
            dupList.addView(header)
            state.items.forEachIndexed { index, item ->
                val kept = index == state.keepIndex
                val label = buildString {
                    append(item.name.ifBlank { "Без имени" })
                    append("\n")
                    append("${dateFormat.format(Date(item.dateModifiedMs))} · ${StorageAdvisor.formatSize(item.size)} · ${item.bucket.ifBlank { item.kind.label }}")
                    when {
                        kept -> append("\nостаётся, не удаляется")
                        item.systemDeletable -> append("\nна удаление — отметить")
                        else -> append("\nиз «Загрузок»: системное окно удаляет только фото и видео — удалите вручную")
                    }
                }
                val box = CheckBox(this).apply {
                    text = label
                    textSize = 13f
                    setTextColor(if (kept) COLOR_MUTED else COLOR_TEXT)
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
                }
                dupList.addView(box)
                if (!kept) {
                    val keepButton = secondaryButton("Оставить этот")
                    keepButton.textSize = 13f
                    keepButton.setOnClickListener {
                        val oldKeep = state.keepIndex
                        state.keepIndex = index
                        state.selected[index] = false
                        if (oldKeep != index) state.selected[oldKeep] = state.items[oldKeep].systemDeletable
                        renderDuplicates()
                        updateDuplicateSummary()
                    }
                    dupList.addView(keepButton)
                }
            }
            if (groupIndex < dupStates.lastIndex) {
                dupList.addView(View(this).apply {
                    setBackgroundColor(COLOR_BORDER)
                    layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(1)).apply {
                        topMargin = dp(12)
                    }
                })
            }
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
            dupSummary.text = ""
            dupDeleteButton.visibility = View.GONE
            return
        }
        val selected = selectedForDelete()
        val count = selected.size
        val bytes = selected.sumOf { it.size }
        val files = StorageAdvisor.plural(count.toLong(), "файл", "файла", "файлов")
        dupSummary.text = "Групп дубликатов: ${dupStates.size}. Отмечено к удалению: $count $files · освободит около ${StorageAdvisor.formatSize(bytes)}. В каждой группе один файл остаётся."
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            dupDeleteButton.visibility = View.VISIBLE
            dupDeleteButton.isEnabled = count > 0
            dupDeleteButton.text = "Удалить отмеченные через системное подтверждение ($count)"
        } else {
            dupDeleteButton.visibility = View.GONE
            dupStatus.text = "Удаление дубликатов доступно на Android 11 и новее: MultiStation не удаляет файлы сам. На этой версии откройте файл в галерее и удалите вручную."
        }
    }

    private fun confirmDeleteSelected() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        val selected = selectedForDelete()
        if (selected.isEmpty()) return
        // Пока пользователь смотрел список, оставляемую копию могли удалить в другом приложении.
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
                // Снятые пользователем отметки сохраняются: ничего не отмечается заново само.
                val selected = BooleanArray(items.size) { it != newKeep && state.selected[left[it]] }
                remaining.add(GroupState(state.hash, items, newKeep, selected))
            }
        }
        dupStates = remaining
        dupStatus.text = if (deleted.isEmpty()) {
            "Удаление подтверждено в системном окне. Повторите поиск, чтобы обновить список."
        } else {
            "Система удалила выбранные файлы: ${deleted.size}. MultiStation сам ничего не удалял. Постройте отчёт заново, чтобы увидеть новые цифры."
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

    // --- Оформление ---

    private fun filesText(count: Int): String =
        "$count ${StorageAdvisor.plural(count.toLong(), "файл", "файла", "файлов")}"

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density + 0.5f).toInt()

    private fun card(title: String): LinearLayout {
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = GradientDrawable().apply {
                cornerRadius = dp(12).toFloat()
                setColor(COLOR_SURFACE)
                setStroke(dp(1), COLOR_BORDER)
            }
            setPadding(dp(16), dp(16), dp(16), dp(16))
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { bottomMargin = dp(16) }
        }
        card.addView(TextView(this).apply {
            text = title
            textSize = 17f
            setTextColor(COLOR_TEXT)
            setTypeface(typeface, Typeface.BOLD)
        })
        return card
    }

    private fun bodyText(text: String = ""): TextView = TextView(this).apply {
        this.text = text
        textSize = 14f
        setTextColor(COLOR_TEXT)
        setLineSpacing(0f, 1.3f)
        setPadding(0, dp(8), 0, 0)
    }

    private fun mutedText(text: String = ""): TextView = TextView(this).apply {
        this.text = text
        textSize = 13f
        setTextColor(COLOR_MUTED)
        setLineSpacing(0f, 1.3f)
        setPadding(0, dp(8), 0, 0)
    }

    private fun primaryButton(label: String): Button = Button(this).apply {
        text = label
        isAllCaps = false
        textSize = 14f
        minHeight = dp(48)
        setTextColor(Color.WHITE)
        backgroundTintList = ColorStateList(
            arrayOf(intArrayOf(-android.R.attr.state_enabled), intArrayOf()),
            intArrayOf(COLOR_DISABLED, COLOR_ACCENT),
        )
        layoutParams = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT,
        ).apply { topMargin = dp(12) }
    }

    private fun secondaryButton(label: String): Button = Button(this).apply {
        text = label
        isAllCaps = false
        textSize = 14f
        minHeight = dp(48)
        gravity = Gravity.CENTER
    }

    companion object {
        private const val REQ_MEDIA = 71
        private const val REQ_DELETE = 72

        private val COLOR_BG = Color.rgb(246, 247, 245)
        private val COLOR_SURFACE = Color.rgb(255, 255, 255)
        private val COLOR_TEXT = Color.rgb(27, 31, 28)
        private val COLOR_MUTED = Color.rgb(74, 85, 80)
        private val COLOR_BORDER = Color.rgb(221, 227, 223)
        private val COLOR_ACCENT = Color.rgb(31, 111, 74)
        private val COLOR_DISABLED = Color.rgb(184, 194, 188)
    }
}
