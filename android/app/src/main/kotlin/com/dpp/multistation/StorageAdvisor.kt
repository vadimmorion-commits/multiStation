package com.dpp.multistation

import android.app.AppOpsManager
import android.app.usage.StorageStatsManager
import android.app.usage.UsageStatsManager
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Process
import android.os.StatFs
import android.os.storage.StorageManager
import android.provider.MediaStore
import java.io.File
import java.security.MessageDigest
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Рекомендации по месту (А7): только чтение.
 * Считает отчёт о занятом месте, давно не открытые приложения и дубликаты
 * фото/видео/загрузок по SHA-256 через MediaStore. Ничего не удаляет и не
 * обращается в сеть; удаление — только системными экранами из StorageAdvisorActivity.
 */
object StorageAdvisor {
    enum class Kind(val label: String) {
        PHOTO("фото"),
        VIDEO("видео"),
        DOWNLOAD("загрузка"),
    }

    data class Item(
        val uri: Uri,
        val name: String,
        val size: Long,
        val dateModifiedMs: Long,
        val bucket: String,
        val kind: Kind,
    ) {
        /** MediaStore.createDeleteRequest принимает только фото, видео и аудио, не «Загрузки». */
        val systemDeletable: Boolean get() = kind != Kind.DOWNLOAD
    }

    data class Messenger(val name: String, val bytes: Long, val count: Int)

    data class Report(
        val totalBytes: Long,
        val freeBytes: Long,
        val imagesBytes: Long,
        val imagesCount: Int,
        val videosBytes: Long,
        val videosCount: Int,
        val downloadsBytes: Long,
        val downloadsCount: Int,
        val messenger: List<Messenger>,
        val installedCount: Int,
        val appsBytes: Long?,
        val appsError: String?,
    )

    data class IdleApp(
        val packageName: String,
        val label: String,
        val sizeBytes: Long,
        val lastUsedAtMs: Long?,
    )

    data class IdleReport(val apps: List<IdleApp>, val note: String?)

    data class DuplicateGroup(val hash: String, val items: List<Item>) {
        val size: Long get() = items.firstOrNull()?.size ?: 0L
        val recoverableBytes: Long get() = size * (items.size - 1).coerceAtLeast(0)
    }

    data class DuplicateResult(
        val groups: List<DuplicateGroup>,
        val checked: Int,
        val unreadable: Int,
    )

    private const val BUCKET = "bucket_display_name"
    private const val DAY_MS = 24L * 60 * 60 * 1000
    private const val USAGE_WINDOW_DAYS = 400L

    /** Есть ли у приложения доступ «Статистика использования» (PACKAGE_USAGE_STATS, включает пользователь). */
    fun hasUsageAccess(context: Context): Boolean {
        val appOps = context.getSystemService(AppOpsManager::class.java) ?: return false
        val mode = try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                appOps.unsafeCheckOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
            } else {
                appOps.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
            }
        } catch (_: Throwable) {
            return false
        }
        return mode == AppOpsManager.MODE_ALLOWED
    }

    fun formatSize(bytes: Long): String {
        if (bytes < 1024) return "$bytes Б"
        val units = arrayOf("КБ", "МБ", "ГБ", "ТБ")
        var value = bytes.toDouble() / 1024.0
        var unit = 0
        while (value >= 1024.0 && unit < units.lastIndex) {
            value /= 1024.0
            unit++
        }
        val text = if (value >= 100.0) {
            String.format(Locale.ROOT, "%.0f", value)
        } else {
            String.format(Locale.ROOT, "%.1f", value)
        }
        return text.replace('.', ',') + " " + units[unit]
    }

    fun plural(n: Long, one: String, few: String, many: String): String {
        val mod100 = n % 100
        val mod10 = n % 10
        return when {
            mod100 in 11..14 -> many
            mod10 == 1L -> one
            mod10 in 2..4 -> few
            else -> many
        }
    }

    fun idleTimeText(lastUsedAtMs: Long?, nowMs: Long): String {
        if (lastUsedAtMs == null || lastUsedAtMs <= 0L) return "запусков в статистике Android не видно"
        val days = ((nowMs - lastUsedAtMs) / DAY_MS).coerceAtLeast(0)
        if (days < 30) {
            return "не открывали $days ${plural(days, "день", "дня", "дней")}"
        }
        val months = days / 30
        return "не открывали $months ${plural(months, "месяц", "месяца", "месяцев")}"
    }

    /** Отчёт о занятом месте: только чтение, всё считается на телефоне. */
    fun buildReport(context: Context): Report {
        val stat = StatFs(Environment.getDataDirectory().absolutePath)
        val total = stat.totalBytes
        val free = stat.availableBytes

        val images = queryCollection(context, MediaStore.Images.Media.EXTERNAL_CONTENT_URI, Kind.PHOTO)
        val videos = queryCollection(context, MediaStore.Video.Media.EXTERNAL_CONTENT_URI, Kind.VIDEO)
        val downloads = queryDownloads(context)

        val messengerMap = linkedMapOf<String, LongArray>()
        for (item in images + videos) {
            val name = messengerOf(item.bucket) ?: continue
            val acc = messengerMap.getOrPut(name) { LongArray(2) }
            acc[0] += item.size
            acc[1]++
        }
        val messenger = messengerMap.map { (name, acc) -> Messenger(name, acc[0], acc[1].toInt()) }

        val applications = try {
            context.packageManager.getInstalledApplications(0)
        } catch (_: Throwable) {
            emptyList()
        }
        var appsBytes: Long? = null
        var appsError: String? = null
        if (hasUsageAccess(context)) {
            val stats = context.getSystemService(StorageStatsManager::class.java)
            if (stats == null) {
                appsError = "Служба статистики хранилища недоступна"
            } else {
                val seenUid = HashSet<Int>()
                var sum = 0L
                var failed = 0
                for (app in applications) {
                    if (!seenUid.add(app.uid)) continue
                    try {
                        val s = stats.queryStatsForUid(StorageManager.UUID_DEFAULT, app.uid)
                        sum += s.appBytes + s.dataBytes
                    } catch (_: Throwable) {
                        failed++
                    }
                }
                if (failed > 0 && sum == 0L) {
                    appsError = "Не удалось получить размеры приложений"
                } else {
                    appsBytes = sum
                }
            }
        }

        return Report(
            totalBytes = total,
            freeBytes = free,
            imagesBytes = images.sumOf { it.size },
            imagesCount = images.size,
            videosBytes = videos.sumOf { it.size },
            videosCount = videos.size,
            downloadsBytes = downloads.sumOf { it.size },
            downloadsCount = downloads.size,
            messenger = messenger,
            installedCount = applications.size,
            appsBytes = appsBytes,
            appsError = appsError,
        )
    }

    /** Давно не открытые приложения (нужен доступ «Статистика использования»). Удаляет только пользователь. */
    fun findIdleApps(
        context: Context,
        minDays: Long = 90L,
        limit: Int = 10,
        nowMs: Long = System.currentTimeMillis(),
    ): IdleReport {
        if (!hasUsageAccess(context)) {
            return IdleReport(emptyList(), "Нет доступа «Статистика использования»")
        }
        val usm = context.getSystemService(UsageStatsManager::class.java)
            ?: return IdleReport(emptyList(), "Служба статистики использования недоступна")
        val lastUsed = HashMap<String, Long>()
        try {
            // Дневные записи Android хранит лишь несколько дней: берём все интервалы, иначе недавно
            // открытое приложение выглядело бы заброшенным.
            val intervals = intArrayOf(
                UsageStatsManager.INTERVAL_DAILY,
                UsageStatsManager.INTERVAL_WEEKLY,
                UsageStatsManager.INTERVAL_MONTHLY,
                UsageStatsManager.INTERVAL_YEARLY,
            )
            for (interval in intervals) {
                val stats = usm.queryUsageStats(interval, nowMs - USAGE_WINDOW_DAYS * DAY_MS, nowMs) ?: continue
                for (s in stats) {
                    val prev = lastUsed[s.packageName] ?: 0L
                    if (s.lastTimeUsed > prev) lastUsed[s.packageName] = s.lastTimeUsed
                }
            }
        } catch (_: Throwable) {
            return IdleReport(emptyList(), "Android не отдал статистику использования")
        }
        val note = if (lastUsed.isEmpty()) "Android пока не накопил статистику использования" else null

        val pm = context.packageManager
        val statsManager = context.getSystemService(StorageStatsManager::class.java)
        val cutoff = nowMs - minDays * DAY_MS
        val candidates = ArrayList<IdleApp>()
        val applications = try {
            pm.getInstalledApplications(0)
        } catch (_: Throwable) {
            emptyList()
        }
        val seenUid = HashSet<Int>()
        for (app in applications) {
            if (app.packageName == context.packageName) continue
            if (!isUserFacing(pm, app)) continue
            val used = lastUsed[app.packageName] ?: 0L
            if (used > cutoff) continue
            // Недавно установленное и ещё не открытое приложение не «заброшено».
            val installedAt = try {
                pm.getPackageInfo(app.packageName, 0).firstInstallTime
            } catch (_: Throwable) {
                0L
            }
            if (installedAt > cutoff) continue
            val size = packageBytes(statsManager, app.uid) ?: continue
            if (size <= 0L) continue
            if (!seenUid.add(app.uid)) continue
            val label = try {
                pm.getApplicationLabel(app).toString()
            } catch (_: Throwable) {
                app.packageName
            }
            candidates.add(IdleApp(app.packageName, label, size, if (used > 0L) used else null))
        }
        candidates.sortWith(compareByDescending<IdleApp> { it.sizeBytes }.thenBy { it.label.lowercase(Locale.ROOT) })
        return IdleReport(candidates.take(limit), note)
    }

    /**
     * Дубликаты фото, видео и загрузок: сравнение по содержимому (SHA-256), не по имени.
     * Сначала файлы группируются по размеру, затем хэшируются только кандидаты из групп
     * с одинаковым размером. Возвращает группы из двух и более одинаковых файлов.
     */
    fun findDuplicates(
        context: Context,
        cancelled: AtomicBoolean,
        onProgress: (checked: Int, total: Int) -> Unit,
    ): DuplicateResult {
        val media = queryCollection(context, MediaStore.Images.Media.EXTERNAL_CONTENT_URI, Kind.PHOTO) +
            queryCollection(context, MediaStore.Video.Media.EXTERNAL_CONTENT_URI, Kind.VIDEO)
        val all = media + withoutMediaCopies(context, queryDownloads(context), media)
        val bySize = all.filter { it.size > 0L }.groupBy { it.size }.filterValues { it.size >= 2 }
        val candidates = bySize.values.flatten()
        val total = candidates.size
        if (total == 0) return DuplicateResult(emptyList(), 0, 0)

        val byHash = HashMap<String, MutableList<Item>>()
        var checked = 0
        var unreadable = 0
        for (item in candidates) {
            if (cancelled.get() || Thread.currentThread().isInterrupted) break
            val hash = sha256(context, item.uri)
            checked++
            if (hash == null) {
                unreadable++
            } else {
                byHash.getOrPut(hash) { ArrayList() }.add(item)
            }
            onProgress(checked, total)
        }
        val groups = byHash.entries
            .filter { it.value.size >= 2 }
            .map { entry ->
                val sorted = entry.value.sortedWith(compareBy<Item>({ it.dateModifiedMs }, { it.name }))
                DuplicateGroup(entry.key, sorted)
            }
            .sortedByDescending { it.recoverableBytes }
        return DuplicateResult(groups, checked, unreadable)
    }

    /**
     * Фото или видео из «Загрузок» приходит дважды: из Images/Video и из Downloads. Это один файл;
     * без отсева он выглядел бы «дубликатом самого себя», и удаление копии стёрло бы единственный файл.
     */
    private fun withoutMediaCopies(context: Context, downloads: List<Item>, media: List<Item>): List<Item> {
        if (downloads.isEmpty()) return downloads
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            // Downloads, Images и Video — представления одной таблицы: _ID общий.
            val ids = media.mapTo(HashSet()) { ContentUris.parseId(it.uri) }
            return downloads.filter { ContentUris.parseId(it.uri) !in ids }
        }
        // Android 8–9: «Загрузки» читаются с диска, сравниваем по пути.
        val paths = HashSet<String>()
        mediaPaths(context, MediaStore.Images.Media.EXTERNAL_CONTENT_URI, paths)
        mediaPaths(context, MediaStore.Video.Media.EXTERNAL_CONTENT_URI, paths)
        return downloads.filter { item -> item.uri.path?.let { normalizedPath(it) } !in paths }
    }

    @Suppress("DEPRECATION")
    private fun mediaPaths(context: Context, collection: Uri, out: MutableSet<String>) {
        try {
            context.contentResolver.query(collection, arrayOf(MediaStore.MediaColumns.DATA), null, null, null)?.use { c ->
                while (c.moveToNext()) c.getString(0)?.let { out.add(normalizedPath(it)) }
            }
        } catch (_: Throwable) {
        }
    }

    private fun normalizedPath(path: String): String =
        runCatching { File(path).canonicalPath }.getOrDefault(path).lowercase(Locale.ROOT)

    /** Файл на месте и того же размера, что при поиске. */
    fun isUnchanged(context: Context, item: Item): Boolean = try {
        context.contentResolver.openFileDescriptor(item.uri, "r")?.use { it.statSize == item.size } ?: false
    } catch (_: Throwable) {
        false
    }

    private fun isUserFacing(pm: PackageManager, app: ApplicationInfo): Boolean {
        val launcher = try {
            pm.getLaunchIntentForPackage(app.packageName)
        } catch (_: Throwable) {
            null
        }
        if (launcher != null) return true
        return (app.flags and ApplicationInfo.FLAG_SYSTEM) == 0
    }

    private fun packageBytes(stats: StorageStatsManager?, uid: Int): Long? {
        if (stats == null) return null
        return try {
            val s = stats.queryStatsForUid(StorageManager.UUID_DEFAULT, uid)
            s.appBytes + s.dataBytes
        } catch (_: Throwable) {
            null
        }
    }

    private fun messengerOf(bucket: String): String? {
        val lower = bucket.lowercase(Locale.ROOT)
        return when {
            lower.contains("whatsapp") -> "WhatsApp"
            lower.contains("telegram") -> "Telegram"
            else -> null
        }
    }

    private fun queryDownloads(context: Context): List<Item> = try {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            queryCollection(context, MediaStore.Downloads.EXTERNAL_CONTENT_URI, Kind.DOWNLOAD)
        } else {
            legacyDownloads()
        }
    } catch (_: SecurityException) {
        emptyList()
    } catch (_: Throwable) {
        emptyList()
    }

    @Suppress("DEPRECATION")
    private fun legacyDownloads(): List<Item> {
        val dir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
        if (!dir.isDirectory) return emptyList()
        val result = ArrayList<Item>()
        dir.walkTopDown().maxDepth(2).forEach { file ->
            if (file.isFile) {
                result.add(
                    Item(
                        uri = Uri.fromFile(file),
                        name = file.name,
                        size = file.length(),
                        dateModifiedMs = file.lastModified(),
                        bucket = "Download",
                        kind = Kind.DOWNLOAD,
                    )
                )
            }
        }
        return result
    }

    private fun queryCollection(context: Context, collection: Uri, kind: Kind): List<Item> {
        val resolver = context.contentResolver
        val result = ArrayList<Item>()
        val full = arrayOf(
            MediaStore.MediaColumns._ID,
            MediaStore.MediaColumns.DISPLAY_NAME,
            BUCKET,
            MediaStore.MediaColumns.SIZE,
            MediaStore.MediaColumns.DATE_MODIFIED,
        )
        if (queryInto(resolver, collection, full, kind, result)) return result
        result.clear()
        val minimal = arrayOf(
            MediaStore.MediaColumns._ID,
            MediaStore.MediaColumns.DISPLAY_NAME,
            MediaStore.MediaColumns.SIZE,
            MediaStore.MediaColumns.DATE_MODIFIED,
        )
        queryInto(resolver, collection, minimal, kind, result)
        return result
    }

    private fun queryInto(
        resolver: ContentResolver,
        collection: Uri,
        projection: Array<String>,
        kind: Kind,
        out: MutableList<Item>,
    ): Boolean {
        return try {
            resolver.query(collection, projection, null, null, "${MediaStore.MediaColumns.DATE_MODIFIED} DESC")?.use { c ->
                val idCol = c.getColumnIndex(MediaStore.MediaColumns._ID)
                val nameCol = c.getColumnIndex(MediaStore.MediaColumns.DISPLAY_NAME)
                val bucketCol = c.getColumnIndex(BUCKET)
                val sizeCol = c.getColumnIndex(MediaStore.MediaColumns.SIZE)
                val dateCol = c.getColumnIndex(MediaStore.MediaColumns.DATE_MODIFIED)
                while (c.moveToNext()) {
                    val id = if (idCol >= 0) c.getLong(idCol) else continue
                    val name = if (nameCol >= 0) c.getString(nameCol) ?: "" else ""
                    val bucket = if (bucketCol >= 0) c.getString(bucketCol) ?: "" else ""
                    if (sizeCol >= 0 && c.isNull(sizeCol)) continue
                    val size = if (sizeCol >= 0) c.getLong(sizeCol) else 0L
                    val dateSec = if (dateCol >= 0) c.getLong(dateCol) else 0L
                    out.add(
                        Item(
                            uri = ContentUris.withAppendedId(collection, id),
                            name = name,
                            size = size,
                            dateModifiedMs = dateSec * 1000L,
                            bucket = bucket,
                            kind = kind,
                        )
                    )
                }
            }
            true
        } catch (_: SecurityException) {
            true
        } catch (_: Throwable) {
            false
        }
    }

    private fun sha256(context: Context, uri: Uri): String? {
        return try {
            val digest = MessageDigest.getInstance("SHA-256")
            val input = context.contentResolver.openInputStream(uri) ?: return null
            input.use { stream ->
                val buffer = ByteArray(256 * 1024)
                while (true) {
                    if (Thread.currentThread().isInterrupted) return null
                    val read = stream.read(buffer)
                    if (read < 0) break
                    if (read > 0) digest.update(buffer, 0, read)
                }
            }
            digest.digest().joinToString("") { String.format(Locale.ROOT, "%02x", it) }
        } catch (_: Throwable) {
            null
        }
    }
}
