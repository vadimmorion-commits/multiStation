package com.dpp.multistation

import android.Manifest
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.util.Size
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Мост к медиатеке Android (MediaStore): только чтение фото, видео и музыки.
 * Снимок списка передаётся в ядро (DppCore.setMediaStore), а файлы ядро
 * открывает через дескриптор (openFd вызывается из Rust по JNI).
 */
object MediaStoreBridge {
    @Volatile
    private var appContext: Context? = null

    /** Запоминает контекст и регистрирует мост в ядре. */
    fun install(context: Context) {
        appContext = context.applicationContext
        DppCore.setMediaBridge(this)
    }

    /** Разрешения на чтение фото, видео и музыки для текущей версии Android. */
    fun mediaPermissions(): Array<String> =
        when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE -> arrayOf(
                Manifest.permission.READ_MEDIA_IMAGES,
                Manifest.permission.READ_MEDIA_VIDEO,
                Manifest.permission.READ_MEDIA_AUDIO,
                Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED,
            )
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> arrayOf(
                Manifest.permission.READ_MEDIA_IMAGES,
                Manifest.permission.READ_MEDIA_VIDEO,
                Manifest.permission.READ_MEDIA_AUDIO,
            )
            else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
        }

    private fun granted(context: Context, permission: String): Boolean =
        context.packageManager.checkPermission(permission, context.packageName) == PackageManager.PERMISSION_GRANTED

    fun hasMediaPermission(context: Context): Boolean = mediaPermissions().any { granted(context, it) }

    fun canReadPhotos(context: Context): Boolean = granted(
        context,
        if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_IMAGES else Manifest.permission.READ_EXTERNAL_STORAGE
    )

    fun canReadVideo(context: Context): Boolean = granted(
        context,
        if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_VIDEO else Manifest.permission.READ_EXTERNAL_STORAGE
    )

    fun canReadAudio(context: Context): Boolean = granted(
        context,
        if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_AUDIO else Manifest.permission.READ_EXTERNAL_STORAGE
    )

    /** Пересобирает снимок MediaStore и отдаёт его ядру; без разрешения — пустой снимок. */
    fun push(context: Context? = appContext): Boolean {
        val ctx = context?.applicationContext ?: appContext ?: return false
        if (!hasMediaPermission(ctx)) {
            DppCore.setMediaStore("""{"images":[],"videos":[],"audios":[]}""")
            return false
        }
        return try {
            DppCore.setMediaStore(snapshot(ctx))
            true
        } catch (_: Throwable) {
            false
        }
    }

    private fun snapshot(ctx: Context): String {
        val images = JSONArray()
        val videos = JSONArray()
        val audios = JSONArray()
        query(ctx.contentResolver, MediaStore.Images.Media.EXTERNAL_CONTENT_URI, images, Kind.IMAGE)
        query(ctx.contentResolver, MediaStore.Video.Media.EXTERNAL_CONTENT_URI, videos, Kind.VIDEO)
        query(ctx.contentResolver, MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, audios, Kind.AUDIO)
        return JSONObject().put("images", images).put("videos", videos).put("audios", audios).toString()
    }

    private enum class Kind { IMAGE, VIDEO, AUDIO }

    /** Голосовые сообщения, записи звонков и системные звуки — не музыка. */
    private val notMusic = listOf(
        "voice notes", "voice messages", "voicenotes", "voice_messages", "/ringtones/", "/notifications/",
        "/alarms/", "/ui/", "call_rec", "callrecord", "call recordings"
    )

    private fun query(resolver: ContentResolver, collection: Uri, out: JSONArray, kind: Kind) {
        val projection = mutableListOf(
            MediaStore.MediaColumns._ID,
            MediaStore.MediaColumns.DISPLAY_NAME,
            MediaStore.MediaColumns.MIME_TYPE,
            MediaStore.MediaColumns.SIZE,
            MediaStore.MediaColumns.DATE_MODIFIED
        )
        // Настоящая папка файла: «DCIM/Camera». До Android 10 берётся из полного пути.
        @Suppress("DEPRECATION")
        val folderColumn = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) "relative_path" else MediaStore.MediaColumns.DATA
        projection.add(folderColumn)
        if (kind != Kind.IMAGE) projection.add("duration")
        @Suppress("DEPRECATION")
        if (kind == Kind.AUDIO) {
            projection.addAll(
                listOf(
                    MediaStore.Audio.Media.TITLE,
                    MediaStore.Audio.Media.ARTIST,
                    MediaStore.Audio.Media.ALBUM
                )
            )
        }
        @Suppress("DEPRECATION")
        if (kind == Kind.AUDIO && MediaStore.MediaColumns.DATA !in projection) projection.add(MediaStore.MediaColumns.DATA)
        val selection = if (kind == Kind.AUDIO) {
            "${MediaStore.Audio.Media.IS_RINGTONE}=0 AND ${MediaStore.Audio.Media.IS_NOTIFICATION}=0 AND " +
                "${MediaStore.Audio.Media.IS_ALARM}=0"
        } else null
        try {
            resolver.query(
                collection, projection.toTypedArray(), selection, null,
                "${MediaStore.MediaColumns.DATE_MODIFIED} DESC"
            )?.use { c ->
                fun text(name: String): String {
                    val i = c.getColumnIndex(name)
                    return if (i >= 0) c.getString(i) ?: "" else ""
                }
                while (c.moveToNext()) {
                    @Suppress("DEPRECATION")
                    if (kind == Kind.AUDIO) {
                        val path = text(MediaStore.MediaColumns.DATA).lowercase()
                        if (notMusic.any { path.contains(it) }) continue
                    }
                    val id = c.getLong(0)
                    val item = JSONObject()
                        .put("uri", ContentUris.withAppendedId(collection, id).toString())
                        .put("name", c.getString(1) ?: "")
                        .put("mime", c.getString(2) ?: "")
                        .put("size", c.getLong(3))
                        .put("mtime", c.getLong(4))
                    var folder = text(folderColumn)
                    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
                        folder = folder.substringBeforeLast('/', "").replace(Regex("^/storage/(emulated/\\d+|[^/]+)/?"), "")
                    }
                    folder = folder.trim('/')
                    // Корзина фоторамки — по имени папки, как раньше.
                    item.put("dir", folder).put("bucket", folder.substringAfterLast('/'))
                    val duration = c.getColumnIndex("duration")
                    if (duration >= 0) item.put("duration", c.getLong(duration) / 1000.0)
                    if (kind == Kind.AUDIO) {
                        item.put("title", text(MediaStore.Audio.Media.TITLE))
                            .put("artist", text(MediaStore.Audio.Media.ARTIST))
                            .put("album", text(MediaStore.Audio.Media.ALBUM))
                    }
                    out.put(item)
                }
            }
        } catch (_: SecurityException) {
        } catch (_: Throwable) {
        }
    }

    /** Уменьшенная копия фото в кэше приложения: сетке не нужны полные 12-мегапиксельные кадры. */
    private fun thumbnail(ctx: Context, uri: Uri): ParcelFileDescriptor? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return null
        val dir = File(ctx.cacheDir, "thumbs").apply { mkdirs() }
        // 512: такие уменьшенные копии Android обычно уже имеет; крупнее — разбирает оригинал заново.
        val file = File(dir, "${uri.path.orEmpty().replace('/', '_')}_512.jpg")
        if (!file.isFile || file.length() == 0L) {
            val bitmap = ctx.contentResolver.loadThumbnail(uri, Size(512, 512), null)
            val part = File(dir, "${file.name}.${Thread.currentThread().id}.part")
            part.outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, 82, it) }
            bitmap.recycle()
            part.renameTo(file)
        }
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    /** Открывает элемент MediaStore только на чтение и возвращает дескриптор (−1 — ошибка). */
    @Suppress("unused")
    fun openFd(uri: String): Int {
        val ctx = appContext ?: return -1
        return try {
            val parsed = Uri.parse(uri)
            val pfd = if (parsed.fragment == "thumb") {
                thumbnail(ctx, parsed.buildUpon().fragment(null).build()) ?: return -1
            } else {
                ctx.contentResolver.openFileDescriptor(parsed, "r") ?: return -1
            }
            try {
                pfd.detachFd()
            } catch (_: Throwable) {
                runCatching { pfd.close() }
                -1
            }
        } catch (_: Throwable) {
            -1
        }
    }

    /** 1 — элемент ещё есть в MediaStore, 0 — удалён или недоступен (уборка медиатеки). */
    @Suppress("unused")
    fun exists(uri: String): Int {
        val ctx = appContext ?: return 0
        val parsed = Uri.parse(uri)
        if (parsed.authority != "media") return 0
        return try {
            ctx.contentResolver.query(parsed, arrayOf(MediaStore.MediaColumns._ID), null, null, null)?.use { c ->
                if (c.moveToFirst()) 1 else 0
            } ?: 0
        } catch (_: Throwable) {
            0
        }
    }
}
