package com.dpp.multistation

import android.Manifest
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import org.json.JSONArray
import org.json.JSONObject

/**
 * Мост к медиатеке Android (MediaStore): только чтение фото и видео.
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

    /** Разрешения на чтение фото и видео для текущей версии Android. */
    fun mediaPermissions(): Array<String> =
        when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE -> arrayOf(
                Manifest.permission.READ_MEDIA_IMAGES,
                Manifest.permission.READ_MEDIA_VIDEO,
                Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED,
            )
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU ->
                arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
            else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
        }

    fun hasMediaPermission(context: Context): Boolean {
        val pm = context.packageManager
        return mediaPermissions().any { pm.checkPermission(it, context.packageName) == PackageManager.PERMISSION_GRANTED }
    }

    /** Пересобирает снимок MediaStore и отдаёт его ядру; без разрешения — пустой снимок. */
    fun push(context: Context? = appContext): Boolean {
        val ctx = context?.applicationContext ?: appContext ?: return false
        if (!hasMediaPermission(ctx)) {
            DppCore.setMediaStore("""{"images":[],"videos":[]}""")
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
        query(ctx.contentResolver, MediaStore.Images.Media.EXTERNAL_CONTENT_URI, images)
        query(ctx.contentResolver, MediaStore.Video.Media.EXTERNAL_CONTENT_URI, videos)
        return JSONObject().put("images", images).put("videos", videos).toString()
    }

    private fun query(resolver: ContentResolver, collection: Uri, out: JSONArray) {
        val projection = arrayOf(
            MediaStore.MediaColumns._ID,
            MediaStore.MediaColumns.DISPLAY_NAME,
            "bucket_display_name",
            MediaStore.MediaColumns.MIME_TYPE,
            MediaStore.MediaColumns.SIZE,
            MediaStore.MediaColumns.DATE_MODIFIED
        )
        try {
            resolver.query(collection, projection, null, null, "${MediaStore.MediaColumns.DATE_MODIFIED} DESC")?.use { c ->
                while (c.moveToNext()) {
                    val id = c.getLong(0)
                    out.put(
                        JSONObject()
                            .put("uri", ContentUris.withAppendedId(collection, id).toString())
                            .put("name", c.getString(1) ?: "")
                            .put("bucket", c.getString(2) ?: "")
                            .put("mime", c.getString(3) ?: "")
                            .put("size", c.getLong(4))
                            .put("mtime", c.getLong(5))
                    )
                }
            }
        } catch (_: SecurityException) {
        } catch (_: Throwable) {
        }
    }

    /** Открывает элемент MediaStore только на чтение и возвращает дескриптор (−1 — ошибка). */
    @Suppress("unused")
    fun openFd(uri: String): Int {
        val ctx = appContext ?: return -1
        return try {
            val pfd = ctx.contentResolver.openFileDescriptor(Uri.parse(uri), "r") ?: return -1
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
