package com.dpp.multistation

import android.app.Activity
import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.util.Log

/**
 * Захват экрана на время одного сеанса (MediaProjection) и уведомление с «Отключить». Разрешение системы берётся
 * заново каждый раз и не сохраняется.
 */
class RemoteCaptureService : Service() {
    private var requestId = 0
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var reader: ImageReader? = null
    private var size = 0 to 0
    private val handler = Handler(Looper.getMainLooper())
    private var listening = false

    /** Погасили экран — сеанс закончен: заблокированный телефон никто не должен открывать издалека. */
    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = RemoteControl.disconnect()
    }

    private val rotation = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) = Unit
        override fun onDisplayRemoved(displayId: Int) = Unit
        override fun onDisplayChanged(displayId: Int) = resize()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_DISCONNECT) {
            RemoteControl.disconnect()
            if (requestId == 0) stopSelf()
            return START_NOT_STICKY
        }
        val id = intent?.getIntExtra(EXTRA_ID, 0) ?: 0
        // startForeground — в любом случае: иначе система считает запуск службы ошибкой.
        try {
            RemoteControl.channels(this)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(NOTIFICATION_ID, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
            } else {
                startForeground(NOTIFICATION_ID, notification())
            }
        } catch (t: Throwable) {
            Log.e(TAG, "foreground", t)
            fail(id)
            return START_NOT_STICKY
        }
        // Повторный запуск для уже идущего захвата: второе разрешение не берётся.
        if (id != 0 && id == requestId) return START_NOT_STICKY
        // Пока служба запускалась, запрос могли отменить.
        if (id == 0 || id != RemoteControl.current || intent == null) {
            stopSelf(startId)
            return START_NOT_STICKY
        }
        requestId = id
        try {
            begin(intent)
            instance = this
            val badge = RemoteInputService.instance?.showBadge(RemoteControl.controller) ?: false
            if (badge) DppCore.remoteEvent(id, RemoteControl.GRANTED) else fail(id)
        } catch (t: Throwable) {
            Log.e(TAG, "capture", t)
            fail(id)
        }
        return START_NOT_STICKY
    }

    /** Захват или видимый знак не получились: сеанс не начинается. */
    private fun fail(id: Int) {
        RemoteControl.decline(id)
        close()
        stopSelf()
    }

    private fun begin(intent: Intent) {
        @Suppress("DEPRECATION")
        val data = intent.getParcelableExtra<Intent>(EXTRA_DATA) ?: throw IllegalStateException("no capture data")
        val manager = getSystemService(MediaProjectionManager::class.java)
        val taken = manager.getMediaProjection(intent.getIntExtra(EXTRA_CODE, Activity.RESULT_CANCELED), data)
            ?: throw IllegalStateException("no projection")
        projection = taken
        val id = requestId
        taken.registerCallback(object : MediaProjection.Callback() {
            override fun onStop() {
                // Отозвали в системе (значок в строке состояния, блокировка на новых Android).
                RemoteControl.lost(id)
            }
        }, handler)
        size = RemoteControl.captureSize(this)
        val images = ImageReader.newInstance(size.first, size.second, PixelFormat.RGBA_8888, 2)
        reader = images
        display = taken.createVirtualDisplay(
            "dpp-remote", size.first, size.second, resources.displayMetrics.densityDpi,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, images.surface, null, handler
        )
        getSystemService(DisplayManager::class.java).registerDisplayListener(rotation, handler)
        val filter = IntentFilter(Intent.ACTION_SCREEN_OFF)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(screenOff, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            registerReceiver(screenOff, filter)
        }
        listening = true
    }

    /** Повернули экран: изображение меняет стороны. */
    private fun resize() {
        synchronized(lock) {
            val target = display ?: return
            val wanted = RemoteControl.captureSize(this)
            if (wanted == size) return
            val images = ImageReader.newInstance(wanted.first, wanted.second, PixelFormat.RGBA_8888, 2)
            target.resize(wanted.first, wanted.second, resources.displayMetrics.densityDpi)
            target.surface = images.surface
            reader?.close()
            reader = images
            size = wanted
        }
    }

    private fun take(): Int = synchronized(lock) {
        val images = reader ?: return -1
        val image = images.acquireLatestImage() ?: return 0
        try {
            val plane = image.planes[0]
            DppCore.remoteFrame(plane.buffer, image.width, image.height, plane.rowStride)
            1
        } finally {
            image.close()
        }
    }

    private fun close() {
        if (instance === this) instance = null
        synchronized(lock) {
            display?.release()
            display = null
            reader?.close()
            reader = null
        }
        projection?.let { runCatching { it.stop() } }
        projection = null
        if (listening) {
            listening = false
            getSystemService(DisplayManager::class.java).unregisterDisplayListener(rotation)
            runCatching { unregisterReceiver(screenOff) }
        }
    }

    override fun onDestroy() {
        val id = requestId
        close()
        // Службу убрала система, а не узел.
        RemoteControl.lost(id)
        super.onDestroy()
    }

    private fun notification(): Notification {
        val stop = PendingIntent.getService(
            this, 0, Intent(this, RemoteCaptureService::class.java).setAction(ACTION_DISCONNECT),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val builder = Notification.Builder(this, RemoteControl.CHANNEL_SESSION)
            .setSmallIcon(android.R.drawable.ic_menu_view)
            .setContentTitle("Телефоном управляет «${RemoteControl.controller}»")
            .setContentText("Экран виден на том устройстве")
            .setOngoing(true)
            .addAction(
                Notification.Action.Builder(
                    android.graphics.drawable.Icon.createWithResource(this, android.R.drawable.ic_menu_close_clear_cancel),
                    "Отключить", stop
                ).build()
            )
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        }
        return builder.build()
    }

    companion object {
        private const val TAG = "DppRemote"
        private const val NOTIFICATION_ID = 1202
        private const val ACTION_DISCONNECT = "com.dpp.multistation.action.REMOTE_DISCONNECT"
        private const val EXTRA_ID = "request"
        private const val EXTRA_CODE = "code"
        private const val EXTRA_DATA = "data"
        private val lock = Any()

        @Volatile
        private var instance: RemoteCaptureService? = null

        fun start(context: Context, id: Int, resultCode: Int, data: Intent) {
            val intent = Intent(context, RemoteCaptureService::class.java)
                .putExtra(EXTRA_ID, id)
                .putExtra(EXTRA_CODE, resultCode)
                .putExtra(EXTRA_DATA, data)
            context.startForegroundService(intent)
        }

        fun grab(): Int = instance?.take() ?: -1

        private val main = Handler(Looper.getMainLooper())

        /**
         * Прекратить захват отменённого запроса. На главном потоке — после начатого там запуска; ещё не
         * запустившаяся служба сама увидит, что запрос отменён. `stopService` здесь нельзя: службу, не успевшую
         * вызвать startForeground, система считает ошибкой приложения.
         */
        fun release() {
            main.post {
                val running = instance ?: return@post
                if (running.requestId == RemoteControl.current) return@post
                running.requestId = 0
                running.close()
                running.stopSelf()
            }
        }
    }
}
