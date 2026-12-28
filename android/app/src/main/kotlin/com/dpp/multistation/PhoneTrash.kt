package com.dpp.multistation

import android.app.Activity
import android.app.PendingIntent
import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import androidx.annotation.RequiresApi
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/**
 * Удаление фото и видео телефона через системную корзину (Android 11+). Каждое действие подтверждает система;
 * доступ MANAGE_MEDIA не запрашивается. Свой срок хранения (1 / 7 / 30 дней) касается только того, что убрала
 * в корзину эта программа: сама она помнит эти записи и по истечении срока просит удалить их насовсем.
 */
object PhoneTrash {
    const val REQ_TRASH = 21
    const val REQ_PURGE = 22
    private const val DAY = 86_400_000L
    private const val CHUNK = 500

    private var pending: List<Uri> = emptyList()
    private var pendingIds: List<String> = emptyList()
    @Volatile
    private var busy = false

    fun supported() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("phone_trash", Context.MODE_PRIVATE)
    private fun items(ctx: Context) = ctx.getSharedPreferences("phone_trash_items", Context.MODE_PRIVATE)

    fun days(ctx: Context) = prefs(ctx).getInt("days", 30)

    fun setDays(ctx: Context, days: Int) {
        if (days == 1 || days == 7 || days == 30) prefs(ctx).edit().putInt("days", days).putLong("declined", 0).apply()
    }

    fun info(ctx: Context): String = JSONObject()
        .put("supported", supported())
        .put("days", days(ctx))
        .put("count", items(ctx).all.size)
        .toString()

    /** Удалять можно взрослому, а ребёнку — только если это разрешил родитель (как удаление файлов на узле). */
    private fun allowed(): Boolean {
        val token = NodeState.token ?: return false
        return try {
            val conn = URL("http://127.0.0.1:${NodeState.LOCAL_PORT}/api/roles/policy").openConnection() as HttpURLConnection
            conn.connectTimeout = 3000
            conn.readTimeout = 5000
            conn.setRequestProperty("x-dpp-token", token)
            val root = JSONObject(conn.inputStream.bufferedReader().use { it.readText() })
            conn.disconnect()
            val policy = root.optJSONObject("policy")
            val child = policy?.optString("role") == "child" || root.optString("state") == "policy_not_received"
            !child || policy?.optJSONObject("restrictions")?.optBoolean("allow_file_delete") == true
        } catch (_: Throwable) {
            false
        }
    }

    /** Из идентификаторов страницы — только файлы медиатеки телефона: фото (content://) и видео (lm-…). */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun resolve(ctx: Context, json: String): LinkedHashMap<String, Uri> {
        val out = LinkedHashMap<String, Uri>()
        val arr = JSONArray(json)
        val images = MediaStore.Images.Media.EXTERNAL_CONTENT_URI.toString() + "/"
        val videos = MediaStore.Video.Media.EXTERNAL_CONTENT_URI.toString() + "/"
        val hashed = ArrayList<String>()
        for (i in 0 until arr.length()) {
            val id = arr.optString(i)
            val prefix = if (id.startsWith(images)) images else if (id.startsWith(videos)) videos else null
            if (prefix != null) {
                val tail = id.substring(prefix.length)
                if (tail.isNotEmpty() && tail.all { it.isDigit() }) out[id] = Uri.parse(id)
            } else if (id.startsWith("lm-")) {
                hashed.add(id)
            }
        }
        if (hashed.isNotEmpty()) {
            val wanted = hashed.toHashSet()
            val sha = MessageDigest.getInstance("SHA-256")
            ctx.contentResolver.query(
                MediaStore.Video.Media.EXTERNAL_CONTENT_URI, arrayOf(MediaStore.MediaColumns._ID), null, null, null
            )?.use { c ->
                while (c.moveToNext()) {
                    val uri = videos + c.getLong(0)
                    val hex = sha.digest(uri.toByteArray()).take(8).joinToString("") { "%02x".format(it) }
                    if ("lm-$hex" in wanted) out["lm-$hex"] = Uri.parse(uri)
                }
            }
        }
        return out
    }

    fun resolvable(ctx: Context, json: String): String =
        if (!supported() || Build.VERSION.SDK_INT < Build.VERSION_CODES.R) "[]"
        else JSONArray(runCatching { resolve(ctx, json).keys.toList() }.getOrDefault(emptyList<String>())).toString()

    /** Запрос «в корзину»: подтверждение показывает система. Вызывать не с главного потока. */
    fun trash(activity: Activity, json: String) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || busy || !allowed()) return
        val found = runCatching { resolve(activity, json) }.getOrNull() ?: return
        val ids = found.keys.toList().take(CHUNK)
        if (ids.isEmpty()) return
        val uris = ids.map { found.getValue(it) }
        launch(activity, REQ_TRASH, uris, ids) {
            MediaStore.createTrashRequest(activity.contentResolver, uris, true)
        }
    }

    /**
     * Удалить насовсем то, что убрала в корзину эта программа: [all] — всё («Очистить сейчас»), иначе только
     * с истёкшим сроком. После отказа сама не спрашивает сутки. Вызывать не с главного потока.
     */
    fun purge(activity: Activity, all: Boolean) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || busy) return
        val store = items(activity)
        if (store.all.isEmpty()) return
        val now = System.currentTimeMillis()
        if (!all && now - prefs(activity).getLong("declined", 0) < DAY) return
        val term = days(activity) * DAY
        val due = ArrayList<Uri>()
        val forget = store.edit()
        for ((key, value) in store.all) {
            val parts = (value as? String)?.split(':') ?: continue
            val at = parts.getOrNull(0)?.toLongOrNull() ?: continue
            val expires = parts.getOrNull(1)?.toLongOrNull() ?: 0L
            val uri = Uri.parse(key)
            // Восстановленное (или заново убранное кем-то другим) не трогаем и забываем.
            if (!stillOurs(activity.contentResolver, uri, expires, now)) forget.remove(key)
            else if (all || now - at >= term) due.add(uri)
        }
        forget.apply()
        if (due.isEmpty() || !allowed()) return
        val uris = due.take(CHUNK)
        launch(activity, REQ_PURGE, uris, emptyList()) {
            MediaStore.createDeleteRequest(activity.contentResolver, uris)
        }
    }

    /** Строка записи с учётом корзины: IS_TRASHED и DATE_EXPIRES (секунды). */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun state(resolver: ContentResolver, uri: Uri): Pair<Boolean, Long>? {
        val args = Bundle().apply { putInt(MediaStore.QUERY_ARG_MATCH_TRASHED, MediaStore.MATCH_INCLUDE) }
        val columns = arrayOf(MediaStore.MediaColumns.IS_TRASHED, MediaStore.MediaColumns.DATE_EXPIRES)
        return resolver.query(uri, columns, args, null)?.use { c ->
            if (c.moveToFirst()) (c.getInt(0) == 1) to c.getLong(1) else null
        }
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun stillOurs(resolver: ContentResolver, uri: Uri, expires: Long, now: Long): Boolean {
        // Срок неизвестен: не знаем, та ли это запись, поэтому насовсем не удаляем и забываем.
        if (expires == 0L) return false
        val row = runCatching { state(resolver, uri) }.getOrNull()
        // Не видно: либо уже удалено системой по её сроку, либо скрыто как корзинное.
        if (row == null) return now < expires * 1000
        return row.first && row.second == expires
    }

    private fun launch(activity: Activity, code: Int, uris: List<Uri>, ids: List<String>, make: () -> PendingIntent) {
        activity.runOnUiThread {
            if (busy || activity.isFinishing || activity.isDestroyed) return@runOnUiThread
            try {
                val intent = make()
                busy = true
                pending = uris
                pendingIds = ids
                activity.startIntentSenderForResult(intent.intentSender, code, null, 0, 0, 0)
            } catch (e: Throwable) {
                busy = false
                android.util.Log.e("MultiStation", "trash request failed", e)
            }
        }
    }

    /** Ответ системного окна. Возвращает идентификаторы убранного в корзину (для страницы). Не с главного потока. */
    fun result(ctx: Context, code: Int, ok: Boolean): List<String> {
        val uris = pending
        val ids = pendingIds
        pending = emptyList()
        pendingIds = emptyList()
        busy = false
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return emptyList()
        val edit = items(ctx).edit()
        if (code == REQ_TRASH && ok) {
            val now = System.currentTimeMillis()
            for (uri in uris) {
                val expires = runCatching { state(ctx.contentResolver, uri)?.second }.getOrNull() ?: 0L
                edit.putString(uri.toString(), "$now:$expires")
            }
        } else if (code == REQ_PURGE) {
            if (ok) uris.forEach { edit.remove(it.toString()) }
            else prefs(ctx).edit().putLong("declined", System.currentTimeMillis()).apply()
        }
        edit.apply()
        return if (code == REQ_TRASH && ok) ids else emptyList()
    }
}
