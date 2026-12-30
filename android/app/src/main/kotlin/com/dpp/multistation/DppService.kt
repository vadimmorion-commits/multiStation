package com.dpp.multistation

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.location.Location
import android.location.LocationManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import android.os.SystemClock
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import org.json.JSONArray
import org.json.JSONObject

/** Держит узел DPP запущенным в фоне, пока приложение живёт в шторке. */
class DppService : Service() {
    @Volatile
    private var worker: Thread? = null
    private val stopFlag = java.util.concurrent.atomic.AtomicBoolean(false)
    private var multicastLock: android.net.wifi.WifiManager.MulticastLock? = null
    private var connectivity: ConnectivityManager? = null
    private var lastNotifiedId: String? = null
    private var locationListener: android.location.LocationListener? = null

    private val networkCallback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) = pushNetworkState()
        override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) = pushNetworkState()
        override fun onLost(network: Network) = pushNetworkState()
    }

    private val saverReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = pushNetworkState()
    }

    private val batteryReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            pushPowerState(intent)
            if (intent.action == PowerManager.ACTION_POWER_SAVE_MODE_CHANGED) pushNetworkState()
        }
    }

    override fun onCreate() {
        super.onCreate()
        val manager = getSystemService(NotificationManager::class.java)
        createChannel(manager, CHANNEL_NODE, "Узел MultiStation", NotificationManager.IMPORTANCE_LOW, false)
        createChannel(manager, CHANNEL_EVENTS, "События и уведомления", NotificationManager.IMPORTANCE_DEFAULT, true)
        createChannel(manager, CHANNEL_SILENT, "Тихие уведомления", NotificationManager.IMPORTANCE_LOW, false)
        val version = Build.VERSION.RELEASE
        val official = Signing.isOfficial(this)
        NodeState.official = official
        DppCore.setDeviceInfo(version, Build.VERSION.SDK_INT, Build.MODEL, official)
        MediaStoreBridge.install(this)
        DppCore.setInstallBridge(InstallBridge(this))
        DppCore.setApkPath(applicationInfo.sourceDir)
        DppCore.setAppContext(applicationContext)
        DppCore.setRemoteBridge(RemoteBridge(applicationContext))
        Prefs.safFolder(this)?.let { DppCore.setSafFolder(it) }
        lastNotifiedId = getSharedPreferences("dpp_prefs", MODE_PRIVATE).getString("last_notified", null)
        try {
            val wifi = applicationContext.getSystemService(android.net.wifi.WifiManager::class.java)
            multicastLock = wifi.createMulticastLock("dpp-discovery").apply {
                setReferenceCounted(false)
                acquire()
            }
        } catch (_: Throwable) {
        }
        connectivity = getSystemService(ConnectivityManager::class.java)
        try {
            connectivity?.registerDefaultNetworkCallback(networkCallback)
        } catch (_: Throwable) {
        }
        registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        registerReceiver(batteryReceiver, IntentFilter(Intent.ACTION_BATTERY_CHANGED).apply {
            addAction(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED)
        })
        val saverFilter = IntentFilter(ConnectivityManager.ACTION_RESTRICT_BACKGROUND_CHANGED)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(saverReceiver, saverFilter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            registerReceiver(saverReceiver, saverFilter)
        }
        pushNetworkState()
        pushPowerState(Intent(Intent.ACTION_BATTERY_CHANGED))
    }

    private fun createChannel(manager: NotificationManager, id: String, title: String, importance: Int, vibrate: Boolean) {
        if (manager.getNotificationChannel(id) == null) {
            val ch = NotificationChannel(id, title, importance)
            if (vibrate) {
                ch.enableVibration(true)
                ch.vibrationPattern = longArrayOf(0, 300, 150, 300)
            } else {
                ch.setSound(null, null)
                ch.enableVibration(false)
            }
            manager.createNotificationChannel(ch)
        }
    }

    /** Состояние сети: peer API на лимитной сети и при экономии трафика только с разрешения. */
    private fun pushNetworkState() {
        val cm = connectivity ?: return
        val caps = cm.activeNetwork?.let { cm.getNetworkCapabilities(it) }
        val metered = caps != null && !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
        val saving = cm.restrictBackgroundStatus == ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED ||
            getSystemService(PowerManager::class.java)?.isPowerSaveMode == true
        val allowed = (!metered || Prefs.allowMetered(this)) && (!saving || Prefs.allowDataSaver(this))
        DppCore.setNetworkState(metered, allowed)
    }

    private fun pushPowerState(intent: Intent) {
        // Событие режима экономии не несёт уровня заряда: берём его из «липкого» события батареи.
        val battery = if (intent.hasExtra("level")) intent
        else registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED)) ?: intent
        val level = battery.getIntExtra("level", -1)
        val scale = battery.getIntExtra("scale", 100)
        val percent = if (level >= 0 && scale > 0) level * 100 / scale else -1
        val power = getSystemService(PowerManager::class.java)
        DppCore.setPowerState(percent, power?.isPowerSaveMode == true)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        startForeground(NOTIFICATION_ID, buildNotification())
        if (intent?.action == ACTION_REFRESH) pushNetworkState()
        if (worker == null) {
            stopFlag.set(false)
            NodeState.error = null
            worker = Thread({
                try {
                    val dataDir = File(filesDir, "dpp").apply { mkdirs() }
                    val name = "${Build.MODEL}-android"
                    val url = DppCore.start(dataDir.absolutePath, NodeState.LOCAL_PORT, NodeState.PEER_PORT, name)
                    if (url != null) {
                        NodeState.token = DppCore.token()
                        NodeState.url = url
                        backgroundLoop()
                    } else {
                        NodeState.error = "Не удалось запустить узел (порты ${NodeState.LOCAL_PORT}/${NodeState.PEER_PORT} заняты?)"
                        Log.e("DppService", "node start returned no address")
                        worker = null // следующая попытка запустит узел заново
                    }
                } catch (t: Throwable) {
                    NodeState.error = "Ошибка запуска узла: ${t.message}"
                    Log.e("DppService", "node failed", t)
                    worker = null
                }
            }, "dpp-node").also { it.start() }
        }
        return START_STICKY
    }

    /** Фоновая часть ядра Android-обвязки: уведомления узла и отправка геопозиции. */
    private fun backgroundLoop() {
        var lastLocation = 0L
        var lastMedia = 0L
        var first = true
        while (!stopFlag.get()) {
            try {
                pollNotifications()
                val now = SystemClock.elapsedRealtime()
                if (first || now - lastLocation >= LOCATION_POLL_MS) {
                    lastLocation = now
                    pollLocation()
                }
                if (first || now - lastMedia >= MEDIA_POLL_MS) {
                    lastMedia = now
                    MediaStoreBridge.push(this)
                }
                first = false
            } catch (_: Throwable) {
            }
            for (i in 0 until LOOP_STEP_SECONDS) {
                if (stopFlag.get()) break
                Thread.sleep(1000)
            }
        }
    }

    private var batteryReported: Boolean? = null

    private fun api(path: String, method: String = "GET", body: String? = null): String? {
        val token = NodeState.token ?: return null
        val conn = URL("http://127.0.0.1:${NodeState.LOCAL_PORT}$path").openConnection() as HttpURLConnection
        conn.requestMethod = method
        conn.connectTimeout = 3000
        conn.readTimeout = 5000
        conn.setRequestProperty("x-dpp-token", token)
        if (body != null) {
            conn.doOutput = true
            conn.setRequestProperty("Content-Type", "application/json")
            conn.outputStream.use { it.write(body.toByteArray()) }
        }
        return try {
            if (conn.responseCode in 200..299) conn.inputStream.bufferedReader().use { it.readText() } else null
        } finally {
            conn.disconnect()
        }
    }

    /** Опрос `/api/notifications`: новые записи показываются системным уведомлением. */
    private fun pollNotifications() {
        // Для рекомендаций: может ли система усыплять приложение в фоне.
        val power = getSystemService(android.os.PowerManager::class.java)
        val optimized = power != null && !power.isIgnoringBatteryOptimizations(packageName)
        if (optimized != batteryReported) {
            if (api("/api/tips", "POST", "{\"battery_optimized\":$optimized}") != null) batteryReported = optimized
        }
        val text = api("/api/notifications") ?: return
        val items = JSONObject(text).optJSONArray("notifications")
            ?: JSONObject(text).optJSONArray("items")
            ?: (if (text.trimStart().startsWith("[")) JSONArray(text) else null)
            ?: return
        if (items.length() == 0) return
        val first = items.getJSONObject(0)
        val id = first.optString("notification_id", "")
        if (id.isEmpty() || id == lastNotifiedId) return
        val seen = lastNotifiedId
        // Показываем только то, что появилось после прошлого опроса (первый запуск — без лавины старых).
        if (seen != null) {
            val manager = getSystemService(NotificationManager::class.java)
            val rules = runCatching { JSONObject(api("/api/notifications/rules") ?: "{}") }.getOrNull()
            val mode = rules?.optString("mode", "all") ?: "all"
            val channel = if (mode == "silent") CHANNEL_SILENT else CHANNEL_EVENTS
            for (i in 0 until items.length()) {
                val n = items.getJSONObject(i)
                val nid = n.optString("notification_id", "")
                if (nid == seen || nid.isEmpty()) break
                val note = Notification.Builder(this, channel)
                    .setContentTitle(n.optString("title", "MultiStation"))
                    .setContentText(n.optString("body", ""))
                    .setSmallIcon(android.R.drawable.stat_notify_chat)
                    .setAutoCancel(true)
                    .build()
                manager.notify(nid.hashCode(), note)
            }
        }
        lastNotifiedId = id
        getSharedPreferences("dpp_prefs", MODE_PRIVATE).edit().putString("last_notified", id).apply()
    }

    /** Геопозиция: только при включённой пользователем отправке и разрешении на местоположение. */
    private fun pollLocation() {
        if (!Prefs.locationShare(this)) return
        val share = api("/api/location/share") ?: return
        if (!JSONObject(share).optBoolean("enabled", false)) return
        val granted = checkSelfPermission(android.Manifest.permission.ACCESS_FINE_LOCATION) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED ||
            checkSelfPermission(android.Manifest.permission.ACCESS_COARSE_LOCATION) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED
        if (!granted) return
        val lm = getSystemService(LocationManager::class.java) ?: return
        val provider = listOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER)
            .firstOrNull { lm.isProviderEnabled(it) } ?: return
        val loc: Location? = try {
            @Suppress("DEPRECATION")
            lm.getLastKnownLocation(provider)
        } catch (_: SecurityException) {
            null
        }
        if (loc == null) {
            requestSingleUpdate(lm)
            return
        }
        if (System.currentTimeMillis() - loc.time > 30 * 60 * 1000L) {
            requestSingleUpdate(lm)
        }
        reportLocation(loc)
    }

    private fun requestSingleUpdate(lm: LocationManager) {
        if (locationListener != null) return
        val listener = object : android.location.LocationListener {
            override fun onLocationChanged(location: Location) {
                reportLocation(location)
                runCatching { lm.removeUpdates(this) }
                locationListener = null
            }
        }
        locationListener = listener
        try {
            val provider = listOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER)
                .firstOrNull { lm.isProviderEnabled(it) } ?: return
            @Suppress("DEPRECATION")
            lm.requestSingleUpdate(provider, listener, android.os.Looper.getMainLooper())
        } catch (_: SecurityException) {
            locationListener = null
        }
    }

    private fun reportLocation(loc: Location) {
        val body = JSONObject()
            .put("lat", loc.latitude)
            .put("lon", loc.longitude)
            .put("accuracy_m", loc.accuracy.toDouble())
            .put("recorded_at", loc.time / 1000)
            .toString()
        api("/api/location/report", "POST", body)
    }

    override fun onDestroy() {
        stopFlag.set(true)
        worker = null
        RemoteControl.shutdown()
        NodeState.url = null
        try {
            connectivity?.unregisterNetworkCallback(networkCallback)
        } catch (_: Throwable) {
        }
        try {
            unregisterReceiver(batteryReceiver)
        } catch (_: Throwable) {
        }
        try {
            unregisterReceiver(saverReceiver)
        } catch (_: Throwable) {
        }
        locationListener?.let {
            runCatching { getSystemService(LocationManager::class.java)?.removeUpdates(it) }
        }
        multicastLock?.let { runCatching { it.release() } }
        try {
            DppCore.stop()
        } catch (_: Throwable) {
        }
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun buildNotification(): Notification =
        Notification.Builder(this, CHANNEL_NODE)
            .setContentTitle("MultiStation")
            .setContentText("Узел работает локально")
            .setSmallIcon(android.R.drawable.stat_sys_download_done)
            .setOngoing(true)
            .build()

    companion object {
        const val CHANNEL_NODE = "dpp_node"
        const val CHANNEL_EVENTS = "dpp_events"
        const val CHANNEL_SILENT = "dpp_silent"
        private const val NOTIFICATION_ID = 1001
        private const val LOOP_STEP_SECONDS = 15
        private const val LOCATION_POLL_MS = 30_000L
        private const val MEDIA_POLL_MS = 120_000L

        fun start(context: Context) {
            val intent = Intent(context, DppService::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        const val ACTION_REFRESH = "com.dpp.multistation.action.REFRESH_STATE"

        fun refreshState(context: Context) {
            val intent = Intent(context, DppService::class.java).setAction(ACTION_REFRESH)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }
    }
}
