package com.dpp.multistation

/** Нативная часть ядра DPP (libdpp.so, модуль src/android.rs). */
object DppCore {
    init {
        System.loadLibrary("dpp")
    }

    /**
     * Запускает узел и возвращает локальный адрес с токеном
     * (`http://127.0.0.1:ПОРТ/?t=…`) или null при ошибке.
     */
    external fun start(dataDir: String, port: Int, peerPort: Int, name: String): String?

    external fun stop()

    external fun token(): String?

    external fun setDeviceInfo(osVersion: String, sdk: Int, model: String, official: Boolean)

    external fun setNetworkState(metered: Boolean, allowed: Boolean)

    external fun setPowerState(batteryPercent: Int, lowPower: Boolean)

    external fun setMediaBridge(bridge: Any)

    external fun setMediaStore(snapshot: String)

    external fun setSafFolder(uri: String?)

    external fun setInstallBridge(bridge: Any)

    external fun setApkPath(path: String)

    /** Контекст приложения для связи через интернет: без него она не включается. */
    external fun setAppContext(context: Any)

    /** Управление этим телефоном: мост для ядра, новый снимок экрана и то, что произошло с запросом. */
    external fun setRemoteBridge(bridge: Any)

    external fun remoteFrame(buffer: java.nio.ByteBuffer, width: Int, height: Int, stride: Int)

    external fun remoteEvent(id: Int, event: Int)
}

/** Общее состояние между сервисом и экраном. */
object NodeState {
    @Volatile
    var url: String? = null

    @Volatile
    var token: String? = null

    @Volatile
    var error: String? = null

    @Volatile
    var official: Boolean = false

    const val LOCAL_PORT = 3900
    const val PEER_PORT = 4000
}
