package com.dpp.multistation

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.util.DisplayMetrics
import android.view.Display
import java.io.OutputStream
import java.nio.ByteBuffer

/**
 * Управление этим телефоном с другого устройства семьи: общее состояние запроса. Решает всё узел (пароль, семья,
 * домашняя сеть, «ждём согласия», конец сеанса); здесь — вопрос человеку, захват экрана и ввод.
 */
object RemoteControl {
    /** События для узла (`DppCore.remoteEvent`). */
    const val GRANTED = 1
    const val DECLINED = 2
    const val DISCONNECT = 3
    const val LOST = 4

    const val CHANNEL_ASK = "dpp_remote_ask"
    const val CHANNEL_SESSION = "dpp_remote_session"
    private const val ASK_NOTIFICATION = 1201
    /** Уведомление с вопросом живёт не дольше, чем узел ждёт ответа. */
    private const val ASK_TIMEOUT_MS = 60_000L

    /** Длинная сторона передаваемого изображения не больше. */
    private const val MAX_SIDE = 1600f

    /** Номер идущего запроса или сеанса; 0 — нет. */
    @Volatile
    var current = 0
        private set

    @Volatile
    var controller = ""
        private set

    @Volatile
    private var appContext: Context? = null

    /** Открытое окно вопроса: убирается, когда запрос отменён. */
    @Volatile
    var consentScreen: RemoteConsentActivity? = null

    private val main = Handler(Looper.getMainLooper())

    fun channels(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java)
        if (manager.getNotificationChannel(CHANNEL_ASK) == null) {
            val ask = NotificationChannel(CHANNEL_ASK, "Запрос управления телефоном", NotificationManager.IMPORTANCE_HIGH)
            ask.enableVibration(true)
            manager.createNotificationChannel(ask)
        }
        if (manager.getNotificationChannel(CHANNEL_SESSION) == null) {
            val session = NotificationChannel(
                CHANNEL_SESSION, "Идёт управление телефоном", NotificationManager.IMPORTANCE_DEFAULT
            )
            session.setSound(null, null)
            session.enableVibration(false)
            manager.createNotificationChannel(session)
        }
    }

    /** Без уведомлений не спросить и не показать «Отключить»: тогда управление не принимается. */
    fun notificationsAllowed(context: Context): Boolean {
        channels(context)
        val manager = context.getSystemService(NotificationManager::class.java)
        return manager.areNotificationsEnabled() && listOf(CHANNEL_ASK, CHANNEL_SESSION).all {
            manager.getNotificationChannel(it)?.importance != NotificationManager.IMPORTANCE_NONE
        }
    }

    /** Настоящий размер экрана при нынешнем положении. */
    fun screenSize(context: Context): Pair<Int, Int> {
        val display = context.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        display.getRealMetrics(metrics)
        return metrics.widthPixels to metrics.heightPixels
    }

    /** Размер передаваемого изображения (чётные стороны). */
    fun captureSize(context: Context): Pair<Int, Int> {
        val (width, height) = screenSize(context)
        val factor = maxOf(1f, maxOf(width, height) / MAX_SIDE)
        return ((width / factor).toInt() / 2 * 2) to ((height / factor).toInt() / 2 * 2)
    }

    @Synchronized
    fun ask(context: Context, id: Int, name: String) {
        appContext = context.applicationContext
        current = id
        controller = name
        main.post {
            // Плашка прошлого сеанса не должна висеть, пока ждём ответа на новый запрос.
            RemoteInputService.instance?.endSession()
            showQuestion(id, name)
        }
    }

    private fun showQuestion(id: Int, name: String) {
        val context = appContext ?: return
        if (id != current) return
        channels(context)
        val intent = Intent(context, RemoteConsentActivity::class.java)
            .putExtra(RemoteConsentActivity.EXTRA_ID, id)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val open = PendingIntent.getActivity(
            context, id, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val note = Notification.Builder(context, CHANNEL_ASK)
            .setSmallIcon(android.R.drawable.ic_menu_view)
            .setContentTitle("«$name» просит управлять телефоном")
            .setContentText("Нажмите, чтобы разрешить или отклонить")
            .setContentIntent(open)
            .setCategory(Notification.CATEGORY_CALL)
            .setAutoCancel(false)
            .setOngoing(true)
            .setTimeoutAfter(ASK_TIMEOUT_MS)
            .build()
        context.getSystemService(NotificationManager::class.java).notify(ASK_NOTIFICATION, note)
        // Окно вопроса сразу: службе специальных возможностей это разрешено и из фона. Оставшееся от прошлого
        // запроса (вместе с системным вопросом поверх него) убирается. В уведомлении этого флага нет: нажатие на
        // него возвращает уже открытый вопрос, а не отклоняет его.
        val fresh = Intent(intent).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TASK)
        runCatching { (RemoteInputService.instance ?: context).startActivity(fresh) }
    }

    /** Уведомление с вопросом, на который отвечать уже нечего (например, после перезапуска программы). */
    fun clearStale(context: Context) {
        if (current == 0) context.getSystemService(NotificationManager::class.java).cancel(ASK_NOTIFICATION)
    }

    fun answered() {
        appContext?.getSystemService(NotificationManager::class.java)?.cancel(ASK_NOTIFICATION)
    }

    /** Отказ или отмена на телефоне. */
    fun decline(id: Int) {
        if (id != current) return
        answered()
        DppCore.remoteEvent(id, DECLINED)
    }

    /** Узел закончил запрос или сеанс: всё убрать. */
    @Synchronized
    fun stop(id: Int) {
        if (id != current) return
        current = 0
        val context = appContext ?: return
        answered()
        RemoteCaptureService.release()
        main.post {
            consentScreen?.takeIf { it.requestId == id }?.dismiss()
            // Новый запрос мог уже начаться: его не трогаем.
            if (current == 0) RemoteInputService.instance?.endSession()
        }
    }

    /** Служба программы останавливается: сеанс не остаётся без узла. */
    fun shutdown() {
        val id = current
        if (id != 0) stop(id)
    }

    /** Нажали «Отключить» (на плашке, в уведомлении) или погасили экран. */
    fun disconnect() {
        val id = current
        if (id != 0) DppCore.remoteEvent(id, DISCONNECT)
    }

    fun lost(id: Int) {
        if (id != 0 && id == current) DppCore.remoteEvent(id, LOST)
    }
}

/** То, что вызывает ядро (`src/android_remote.rs`). Имена и подписи методов менять только вместе с ним. */
class RemoteBridge(private val context: Context) {
    init {
        RemoteControl.clearStale(context)
    }

    /** 0 — можно, 1 — не включена служба ввода, 2 — выключены уведомления. */
    fun ready(): Int = when {
        RemoteInputService.instance == null -> 1
        !RemoteControl.notificationsAllowed(context) -> 2
        else -> 0
    }

    fun screen(): Int {
        val (width, height) = RemoteControl.captureSize(context)
        return (width shl 16) or height
    }

    fun ask(id: Int, controller: String): Int {
        RemoteControl.ask(context, id, controller)
        return 0
    }

    fun stop(id: Int): Int {
        RemoteControl.stop(id)
        return 0
    }

    fun grab(id: Int): Int = if (id == RemoteControl.current) RemoteCaptureService.grab() else -1

    /** Плитка RGBA → JPEG в `out`; длина или -1. */
    fun encode(pixels: ByteBuffer, width: Int, height: Int, quality: Int, out: ByteBuffer): Int {
        return try {
            val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            bitmap.copyPixelsFromBuffer(pixels)
            var written = 0
            val stream = object : OutputStream() {
                override fun write(b: Int) {
                    out.put(b.toByte())
                    written++
                }

                override fun write(b: ByteArray, off: Int, len: Int) {
                    out.put(b, off, len)
                    written += len
                }
            }
            val ok = bitmap.compress(Bitmap.CompressFormat.JPEG, quality, stream)
            bitmap.recycle()
            if (ok) written else -1
        } catch (_: Throwable) {
            -1
        }
    }

    fun act(id: Int, command: String): Int {
        if (id == RemoteControl.current) RemoteInputService.instance?.submit(id, command)
        return 0
    }
}
