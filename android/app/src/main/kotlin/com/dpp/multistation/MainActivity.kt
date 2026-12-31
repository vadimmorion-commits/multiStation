package com.dpp.multistation

import androidx.core.content.FileProvider
import android.provider.Settings
import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.MediaStore
import android.text.InputType
import android.util.Base64
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.webkit.CookieManager
import android.webkit.DownloadListener
import android.webkit.JavascriptInterface
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.MimeTypeMap
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLDecoder
import java.util.Locale
import java.util.concurrent.atomic.AtomicInteger

/** Главный экран: локальный интерфейс узла в WebView. */
class MainActivity : Activity() {
    private var webView: WebView? = null
    private lateinit var status: TextView
    private val handler = Handler(Looper.getMainLooper())
    private var loaded = false
    private var chromiumMajor = 0
    private var retryButton: Button? = null
    private var settingsButton: Button? = null
    private var pageReady = false
    @Volatile
    private var pageUrl: String? = null
    private var pendingScan: Pair<String, String>? = null
    /** Раздел, который просит открыть ярлык (долгое нажатие на значке): ждёт загрузки страницы. */
    private var pendingOpen: String? = null

    private var containerView: FrameLayout? = null
    private var fullscreenView: View? = null
    private var fullscreenCallback: WebChromeClient.CustomViewCallback? = null
    private var savedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    private var savedSystemUiVisibility = 0
    private val externalRequestBusy = java.util.concurrent.atomic.AtomicBoolean(false)
    @Volatile
    private var externalCancelCount = 0
    @Volatile
    private var externalCooldownUntil = 0L
    @Volatile
    private var externalBlockedUntilReload = false
    private var backCallback: OnBackInvokedCallback? = null
    private var backProbePending = false

    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private var cameraShot: Uri? = null
    private var permissionRequest: PermissionRequest? = null
    private var pendingLegacyDownload: (() -> Unit)? = null
    @Volatile
    private var pendingDownloadName: String? = null
    private val downloadIds = AtomicInteger(7000)

    private val waitForNode = object : Runnable {
        override fun run() {
            if (webView == null) return
            val url = NodeState.url
            val error = NodeState.error
            when {
                url != null -> {
                    // 0 — версию определить не удалось: не запираем приложение из-за этого.
                    if (chromiumMajor == 0 || chromiumMajor >= MIN_CHROMIUM_MAJOR) {
                        status.visibility = android.view.View.GONE
                        retryButton?.visibility = android.view.View.GONE
                        if (!loaded) {
                            loaded = true
                            // Открыли значком «Фото»/«Видео» или ярлыком: раздел в адресе, чтобы страница
                            // сразу показала его, без мелькания домашнего экрана.
                            val section = pendingOpen?.takeIf { it == "photos" || it == "videos" }
                            if (section != null) pendingOpen = null
                            webView?.loadUrl(
                                if (section == null) url
                                else Uri.parse(url).buildUpon().appendQueryParameter("open", section).build().toString()
                            )
                        }
                    } else {
                        showOldWebView()
                    }
                }
                error != null -> {
                    status.text = error
                    status.visibility = android.view.View.VISIBLE
                    retryButton?.visibility = android.view.View.VISIBLE
                    handler.postDelayed(this, 1000)
                }
                else -> handler.postDelayed(this, 100)
            }
        }
    }

    /** Старый Android System WebView (Chromium < 111) не разбирает современный JS веб-интерфейса. */
    private fun showOldWebView() {
        status.text = "Веб-интерфейсу MultiStation нужен современный Android System WebView " +
            "(Chromium $MIN_CHROMIUM_MAJOR или новее).\n\nСейчас установлен Chromium $chromiumMajor.\n\n" +
            "Обновите «Android System WebView» или «Chrome» в Google Play, затем нажмите «Проверить снова»."
        status.visibility = android.view.View.VISIBLE
        retryButton?.visibility = android.view.View.VISIBLE
        settingsButton?.visibility = View.VISIBLE
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val callback = OnBackInvokedCallback {
                Log.i(TAG, "back: OnBackInvokedCallback")
                if (!handleBackNavigation()) finish()
            }
            backCallback = callback
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                OnBackInvokedDispatcher.PRIORITY_DEFAULT, callback
            )
        }
        if ((applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0) {
            WebView.setWebContentsDebuggingEnabled(true)
        }
        askNotificationPermission()
        createDownloadChannel()
        val container = FrameLayout(this)
        container.setBackgroundColor(Color.parseColor(DEFAULT_CHROME_COLOR))
        val web = WebView(this)
        chromiumMajor = webViewChromiumMajor(this)
        web.layoutParams = FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
        )
        web.settings.javaScriptEnabled = true
        web.settings.domStorageEnabled = true
        web.settings.allowFileAccess = false
        web.settings.allowContentAccess = false
        web.settings.mediaPlaybackRequiresUserGesture = false
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val uri = request.url ?: return true
                if (isNodeUrl(uri)) return false
                val scheme = uri.scheme?.lowercase(Locale.ROOT)
                if (!request.isForMainFrame) {
                    // Вложенный фрейм никогда не запускает внешние приложения: http/https грузится в нём, прочее блокируется.
                    return scheme != "http" && scheme != "https"
                }
                // Из главной страницы внешнее приложение открывается только по жесту пользователя и только http/https.
                if (!request.hasGesture()) return true
                if (scheme != "http" && scheme != "https") return true
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, uri))
                } catch (_: Throwable) {
                }
                return true
            }

            override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
                pageUrl = url
                if (fullscreenView == null) {
                    window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                }
                externalCancelCount = 0
                externalCooldownUntil = 0L
                externalBlockedUntilReload = false
            }

            override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
                pageUrl = url
            }

            override fun onPageFinished(view: WebView, url: String?) {
                if (url != null) pageUrl = url
                view.evaluateJavascript(DOWNLOAD_NAME_HOOK, null)
                view.evaluateJavascript(CHROME_HOOK_JS, null)
                pageReady = true
                if (url != null && isNodeUrl(Uri.parse(url))) settingsButton?.visibility = View.GONE
                val scan = pendingScan
                pendingScan = null
                if (scan != null) deliverScan(scan.first, scan.second)
                val open = pendingOpen
                pendingOpen = null
                if (open != null) deliverOpen(open)
            }

            override fun onRenderProcessGone(view: WebView?, detail: RenderProcessGoneDetail?): Boolean {
                if (view !== webView) return true
                handleRenderProcessGone(view)
                return true
            }
        }
        web.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(
                view: WebView,
                callback: ValueCallback<Array<Uri>>,
                params: FileChooserParams
            ): Boolean = openFileChooser(callback, params)

            override fun onJsAlert(view: WebView, url: String?, message: String?, result: JsResult): Boolean {
                AlertDialog.Builder(this@MainActivity)
                    .setMessage(message ?: "")
                    .setPositiveButton(android.R.string.ok) { _, _ -> result.confirm() }
                    .setOnCancelListener { result.cancel() }
                    .show()
                return true
            }

            override fun onJsConfirm(view: WebView, url: String?, message: String?, result: JsResult): Boolean {
                AlertDialog.Builder(this@MainActivity)
                    .setMessage(message ?: "")
                    .setPositiveButton(android.R.string.ok) { _, _ -> result.confirm() }
                    .setNegativeButton(android.R.string.cancel) { _, _ -> result.cancel() }
                    .setOnCancelListener { result.cancel() }
                    .show()
                return true
            }

            override fun onJsPrompt(
                view: WebView,
                url: String?,
                message: String?,
                defaultValue: String?,
                result: JsPromptResult
            ): Boolean {
                val input = EditText(this@MainActivity).apply {
                    inputType = InputType.TYPE_CLASS_TEXT
                    if (!defaultValue.isNullOrEmpty()) {
                        setText(defaultValue)
                        setSelection(text.length)
                    }
                }
                AlertDialog.Builder(this@MainActivity)
                    .setMessage(message ?: "")
                    .setView(input)
                    .setPositiveButton(android.R.string.ok) { _, _ -> result.confirm(input.text.toString()) }
                    .setNegativeButton(android.R.string.cancel) { _, _ -> result.cancel() }
                    .setOnCancelListener { result.cancel() }
                    .show()
                return true
            }

            override fun onPermissionRequest(request: PermissionRequest) {
                handlePermissionRequest(request)
            }

            override fun onShowCustomView(view: View, callback: WebChromeClient.CustomViewCallback) {
                enterFullscreen(view, callback)
            }

            override fun onHideCustomView() {
                exitFullscreen()
            }
        }
        web.addJavascriptInterface(BlobDownloadBridge(), "__dppDownload")
        web.addJavascriptInterface(ScannerBridge(), "__dppScanner")
        web.addJavascriptInterface(MediaBridge(), "__dppMedia")
        web.addJavascriptInterface(ChromeBridge(), "__dppChrome")
        web.addJavascriptInterface(RemoteSetupBridge(), "__dppRemote")
        web.setDownloadListener(DownloadListener { url, _userAgent, contentDisposition, mimetype, contentLength ->
            handleDownload(url, contentDisposition, mimetype, contentLength)
        })
        container.addView(web)
        status = TextView(this).apply {
            text = "Запуск узла…"
            setTextColor(Color.LTGRAY) // фон тёмный: тёмно-серый текст выглядел как пустой чёрный экран
            textSize = 16f
            gravity = Gravity.CENTER
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
            )
        }
        container.addView(status)
        // Только пока интерфейс не загрузился: дальше эти настройки открываются из его раздела «Настройки».
        val settings = Button(this).apply {
            text = "Настройки"
            textSize = 12f
            alpha = 0.75f
            setOnClickListener { startActivity(Intent(this@MainActivity, SettingsActivity::class.java)) }
        }
        val retry = Button(this).apply {
            text = "Проверить снова"
            textSize = 12f
            alpha = 0.75f
            visibility = android.view.View.GONE
            setOnClickListener { recreate() }
        }
        retryButton = retry
        settingsButton = settings
        val buttons = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.END
            addView(retry)
            addView(settings)
        }
        container.addView(buttons, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.BOTTOM or Gravity.END
        ).apply { setMargins(24, 24, 24, 24) })
        applySystemBarInsets(container) { fullscreenView != null }
        setContentView(container)
        containerView = container
        webView = web
        applyChromeColor(DEFAULT_CHROME_COLOR)
        DppService.start(this)
        // При пересоздании экрана та же ссылка-приглашение повторно не подставляется.
        if (savedInstanceState == null) {
            handleDeepLink(intent)
            handleOpenSection(intent)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleDeepLink(intent)
        handleOpenSection(intent)
    }

    /** Ярлык приложения («Фото», «Видео», «Чаты»): dpp://open/<раздел>, только из списка. */
    private fun handleOpenSection(intent: Intent?) {
        val data = intent?.data ?: return
        if (data.scheme != "dpp" || data.host != "open") return
        val section = data.pathSegments?.firstOrNull()?.lowercase(Locale.US) ?: return
        if (section != "photos" && section != "videos" && section != "chats") return
        deliverOpen(section)
    }

    private fun deliverOpen(section: String) {
        val allowed = when (section) {
            "photos", "videos", "chats" -> section
            else -> return
        }
        val web = webView
        if (web == null || !pageReady) {
            pendingOpen = allowed
            return
        }
        // Галерея: «Назад» из сетки закрывает программу, а не ведёт по прежним экранам.
        if (allowed != "chats") web.clearHistory()
        val sec = JSONObject.quote(allowed)
        val js = "(function(){var d={section:$sec};window.__dppLastOpen=d;" +
            "try{window.dispatchEvent(new CustomEvent('dpp:open',{detail:d}))}catch(_){}" +
            "if(typeof window.__dppOnOpen==='function'){try{window.__dppOnOpen(d)}catch(_){}}})();"
        web.evaluateJavascript(js, null)
    }

    /** Только интерфейс своего узла: на других портах localhost могут слушать чужие приложения. */
    private fun isNodeUrl(uri: Uri): Boolean {
        val nodePort = NodeState.url?.let { Uri.parse(it).port } ?: NodeState.LOCAL_PORT
        return uri.scheme == "http" && (uri.host == "127.0.0.1" || uri.host == "localhost") && uri.port == nodePort
    }

    // --- Выбор файлов (<input type="file">) ---

    private fun openFileChooser(callback: ValueCallback<Array<Uri>>, params: WebChromeClient.FileChooserParams): Boolean {
        fileCallback?.onReceiveValue(null)
        fileCallback = null
        cameraShot = null
        // <input capture>: сразу камера, а не список файлов.
        if (params.isCaptureEnabled) return openCamera(callback)
        val mimes = mutableListOf<String>()
        var wildcard = params.acceptTypes.isEmpty()
        for (raw in params.acceptTypes) {
            val a = raw.trim().lowercase()
            if (a.isEmpty()) continue
            if (a.contains("/")) {
                if (a == "*/*") wildcard = true else mimes.add(a)
            } else {
                val m = MimeTypeMap.getSingleton().getMimeTypeFromExtension(a.removePrefix("."))
                if (m != null) mimes.add(m) else wildcard = true
            }
        }
        val intent = Intent(Intent.ACTION_GET_CONTENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
            if (!wildcard && mimes.isNotEmpty()) putExtra(Intent.EXTRA_MIME_TYPES, mimes.distinct().toTypedArray())
            if (params.mode == WebChromeClient.FileChooserParams.MODE_OPEN_MULTIPLE) {
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
            }
        }
        return try {
            fileCallback = callback
            startActivityForResult(Intent.createChooser(intent, "Выбрать файл"), REQ_FILE_CHOOSER)
            true
        } catch (_: Throwable) {
            fileCallback = null
            false
        }
    }

    /** Снимок камерой для вложения в чат: камера пишет в файл в кэше, страница получает его как выбранный. */
    private fun openCamera(callback: ValueCallback<Array<Uri>>): Boolean {
        fileCallback = callback
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), REQ_CAMERA_SHOT)
        } else {
            startCamera()
        }
        return true
    }

    private fun startCamera() {
        try {
            val dir = File(cacheDir, "camera").apply { mkdirs() }
            // Прежние снимки уже загружены в программу: в кэше не копятся.
            dir.listFiles()?.forEach { it.delete() }
            val file = File(dir, "photo-${System.currentTimeMillis()}.jpg")
            val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
            val intent = Intent(MediaStore.ACTION_IMAGE_CAPTURE)
                .putExtra(MediaStore.EXTRA_OUTPUT, uri)
                .addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
            intent.clipData = ClipData.newRawUri("", uri)
            cameraShot = uri
            startActivityForResult(intent, REQ_FILE_CHOOSER)
        } catch (_: Throwable) {
            cameraShot = null
            fileCallback?.onReceiveValue(null)
            fileCallback = null
        }
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode == REQ_FILE_CHOOSER) {
            val cb = fileCallback
            fileCallback = null
            val shot = cameraShot
            cameraShot = null
            if (cb == null) return
            if (shot != null) {
                cb.onReceiveValue(if (resultCode == RESULT_OK) arrayOf(shot) else null)
                return
            }
            val uris: Array<Uri>? = if (resultCode == RESULT_OK && data != null) {
                val clip: ClipData? = data.clipData
                if (clip != null && clip.itemCount > 0) {
                    Array(clip.itemCount) { clip.getItemAt(it).uri }
                } else {
                    data.data?.let { arrayOf(it) }
                }
            } else null
            cb.onReceiveValue(uris)
            return
        }
        if (requestCode == PhoneTrash.REQ_TRASH || requestCode == PhoneTrash.REQ_PURGE) {
            val ok = resultCode == RESULT_OK
            Thread {
                val ids = PhoneTrash.result(this, requestCode, ok)
                if (ok) MediaStoreBridge.push(this)
                val detail = JSONObject().put("ids", org.json.JSONArray(ids)).toString()
                runOnUiThread {
                    webView?.evaluateJavascript(
                        "window.dispatchEvent(new CustomEvent('dpp:trash',{detail:$detail}))", null
                    )
                }
            }.start()
            return
        }
        if (requestCode == REQ_SCAN) {
            if (resultCode == RESULT_OK && data != null) {
                val code = data.getStringExtra(QrScannerActivity.EXTRA_CODE)
                val kind = data.getStringExtra(QrScannerActivity.EXTRA_KIND) ?: QrScannerActivity.KIND_CONTACT
                if (!code.isNullOrEmpty()) deliverScan(kind, code)
            }
            return
        }
        super.onActivityResult(requestCode, resultCode, data)
    }

    // --- Сканер QR (приглашение в семью dpp://invite/… и код контакта dppc2.…) ---

    /** Пользователь ушёл включать «Доступ ко всем файлам»: по возвращении сообщить странице. */
    private var awaitingFilesAccess = false

    private inner class ChromeBridge {
        /** Цвет фона страницы (--bg-canvas темы) — им красятся поля под системными полосами. */
        @JavascriptInterface
        fun setBackground(color: String) {
            runOnUiThread { if (fromNodePage()) applyChromeColor(color) }
        }

        /** Держать экран горизонтально (управление компьютером), даже если поворот телефона выключен. */
        @JavascriptInterface
        fun setLandscape(on: Boolean) {
            runOnUiThread { if (fromNodePage()) applyLandscape(on) }
        }
    }

    /** Чего не хватает для управления этим телефоном: открыть нужный экран системы (включает сам человек). */
    private inner class RemoteSetupBridge {
        @JavascriptInterface
        fun openAccessibility() {
            runOnUiThread {
                if (fromNodePage()) runCatching { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
            }
        }

        @JavascriptInterface
        fun openNotifications() {
            runOnUiThread {
                if (fromNodePage()) {
                    runCatching {
                        startActivity(
                            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                                .putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
                        )
                    }
                }
            }
        }

        /** «Сведения о приложении»: там разрешают «настройки с ограниченным доступом». */
        @JavascriptInterface
        fun openAppInfo() {
            runOnUiThread {
                if (fromNodePage()) {
                    runCatching {
                        startActivity(
                            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))
                        )
                    }
                }
            }
        }
    }

    private var forcedLandscape = false

    private fun applyLandscape(on: Boolean) {
        forcedLandscape = on
        val wanted = if (on) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        if (fullscreenView == null) {
            requestedOrientation = wanted
        } else {
            // Во весь экран: прежнее положение вернётся при выходе.
            savedOrientation = wanted
            requestedOrientation = if (on) wanted else ActivityInfo.SCREEN_ORIENTATION_SENSOR
        }
    }

    private fun applyChromeColor(value: String) {
        val color = try {
            Color.parseColor(value.trim())
        } catch (_: Throwable) {
            return
        }
        containerView?.setBackgroundColor(color)
        try {
            window?.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(color))
        } catch (_: Throwable) {
        }
        val luminance = (0.299 * Color.red(color) + 0.587 * Color.green(color) + 0.114 * Color.blue(color)) / 255.0
        applySystemBarIcons(window, luminance > 0.55)
    }

    private inner class ScannerBridge {
        /** Системные настройки приложения (автозапуск, батарея, папка, разрешения). Только для интерфейса узла. */
        @JavascriptInterface
        fun openSettings() {
            val page = pageUrl ?: return
            if (!isNodeUrl(Uri.parse(page))) return
            runOnUiThread { startActivity(Intent(this@MainActivity, SettingsActivity::class.java)) }
        }

        @JavascriptInterface
        fun scan() {
            runOnUiThread { if (fromNodePage()) openScanner(null) }
        }

        @JavascriptInterface
        fun scanInvite() {
            runOnUiThread { if (fromNodePage()) openScanner(QrScannerActivity.MODE_INVITE) }
        }
    }

    private fun openScanner(mode: String?) {
        val intent = Intent(this, QrScannerActivity::class.java)
        if (mode != null) intent.putExtra(QrScannerActivity.EXTRA_MODE, mode)
        try {
            startActivityForResult(intent, REQ_SCAN)
        } catch (_: Throwable) {
        }
    }

    private fun handleDeepLink(intent: Intent?) {
        if (intent == null || intent.action != Intent.ACTION_VIEW) return
        val data = intent.dataString ?: return
        val start = data.indexOf(QrScannerActivity.INVITE_PREFIX)
        if (start < 0) return
        val code = data.substring(start).takeWhile { !it.isWhitespace() }
        if (code.length > QrScannerActivity.INVITE_PREFIX.length && code.length <= 4096) {
            deliverScan(QrScannerActivity.KIND_INVITE, code)
        }
    }

    private fun deliverScan(kind: String, code: String) {
        val web = webView
        if (web == null || !pageReady) {
            pendingScan = kind to code
            return
        }
        val k = JSONObject.quote(kind)
        val c = JSONObject.quote(code)
        val js = "(function(){var d={kind:$k,code:$c};window.__dppLastScan=d;" +
            "try{window.dispatchEvent(new CustomEvent('dpp:scan',{detail:d}))}catch(_){}" +
            "if(typeof window.__dppOnScan==='function'){try{window.__dppOnScan(d)}catch(_){}}})();"
        web.evaluateJavascript(js, null)
        if (kind == QrScannerActivity.KIND_INVITE) {
            web.evaluateJavascript(inviteFillJs(code), null)
        }
    }

    /** Открывает раздел «Сеть и каналы» и подставляет код в поле формы «Войти в семью». */
    private fun inviteFillJs(code: String): String {
        val c = JSONObject.quote(code)
        return "(function(){var code=$c;var tries=0;" +
            "function findInput(){var el=document.querySelector('[data-testid=\"family-join\"] input');if(el)return el;" +
            "var list=document.querySelectorAll('input');" +
            "for(var i=0;i<list.length;i++){var p=(list[i].placeholder||'')+' '+(list[i].getAttribute('aria-label')||'');" +
            "if(p.indexOf('dpp://invite')>=0||p.indexOf('Код приглашения')>=0||p.indexOf('Invite code')>=0)return list[i]}" +
            "return null}" +
            "function fire(el){var set=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set;" +
            "set.call(el,code);el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new Event('change',{bubbles:true}));" +
            "try{el.focus()}catch(_){};try{el.scrollIntoView({block:'center'})}catch(_){}}" +
            "function goNetwork(){if(findInput())return true;" +
            "var els=document.querySelectorAll('nav button,nav a,aside button,aside a,[data-nav]');" +
            "for(var i=0;i<els.length;i++){var e=els[i];var t=(e.textContent||'').replace(/\\s+/g,' ').trim();" +
            "if(e.getAttribute('data-nav')==='network'||t.indexOf('Сеть и каналы')>=0||t.indexOf('Network & Channels')>=0){e.click();return true}}" +
            "return false}" +
            "goNetwork();" +
            "var iv=setInterval(function(){tries++;if(findInput()){clearInterval(iv);fire(findInput());return}" +
            "if(tries%10===0)goNetwork();if(tries>=150)clearInterval(iv)},100)})();"
    }

    // --- Разрешения WebView (микрофон, камера) ---

    private fun handlePermissionRequest(request: PermissionRequest) {
        permissionRequest?.deny()
        permissionRequest = null
        if (!isNodeUrl(request.origin)) {
            request.deny()
            return
        }
        var supported = false
        val missing = mutableListOf<String>()
        for (res in request.resources) {
            when (res) {
                PermissionRequest.RESOURCE_AUDIO_CAPTURE -> {
                    supported = true
                    if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                        missing.add(Manifest.permission.RECORD_AUDIO)
                    }
                }
                PermissionRequest.RESOURCE_VIDEO_CAPTURE -> {
                    supported = true
                    if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
                        missing.add(Manifest.permission.CAMERA)
                    }
                }
            }
        }
        if (!supported) {
            request.deny()
            return
        }
        if (missing.isEmpty()) {
            grantWebResources(request)
        } else {
            permissionRequest = request
            requestPermissions(missing.distinct().toTypedArray(), REQ_WEB_PERMISSION)
        }
    }

    private fun grantWebResources(request: PermissionRequest) {
        val allowed = mutableListOf<String>()
        for (res in request.resources) {
            when (res) {
                PermissionRequest.RESOURCE_AUDIO_CAPTURE ->
                    if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) allowed.add(res)
                PermissionRequest.RESOURCE_VIDEO_CAPTURE ->
                    if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) allowed.add(res)
            }
        }
        if (allowed.isEmpty()) request.deny() else request.grant(allowed.toTypedArray())
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        when (requestCode) {
            REQ_SCAN_ACCESS -> publishAccess()
            REQ_CAMERA_SHOT -> {
                if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                    startCamera()
                } else {
                    fileCallback?.onReceiveValue(null)
                    fileCallback = null
                }
            }
            REQ_WEB_PERMISSION -> {
                val req = permissionRequest
                permissionRequest = null
                if (req != null) grantWebResources(req)
            }
            REQ_WRITE_DOWNLOAD -> {
                val job = pendingLegacyDownload
                pendingLegacyDownload = null
                if (job != null) {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q ||
                        checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
                    ) {
                        job()
                    } else {
                        notifyDone(downloadIds.incrementAndGet(), "Загрузка", "Нет доступа к папке «Загрузки»", false)
                    }
                }
            }
        }
    }

    // --- Загрузки (<a download>, blob:, data:, http) ---

    private fun handleDownload(url: String, contentDisposition: String?, mimetype: String?, contentLength: Long) {
        val suggested = pendingDownloadName
        pendingDownloadName = null
        val guessed = URLUtil.guessFileName(url, contentDisposition, mimetype)
        val name = safeFileName(
            suggested?.takeIf { it.isNotBlank() }
                ?: if (guessed.isBlank() || guessed.contains(';') || guessed.startsWith("blob-") || guessed.startsWith("data")) {
                    "download" + (MimeTypeMap.getSingleton().getExtensionFromMimeType(mimetype)?.let { ".$it" } ?: "")
                } else guessed
        )
        when {
            url.startsWith("data:") -> saveDataUrl(url, name, mimetype)
            url.startsWith("blob:") -> fetchBlob(url, name, mimetype)
            else -> downloadHttp(url, name, mimetype, contentLength)
        }
    }

    private inner class BlobDownloadBridge {
        @JavascriptInterface
        fun suggestName(name: String) {
            if (fromNodePage() && name.isNotBlank()) pendingDownloadName = name
        }

        @JavascriptInterface
        fun onBlobData(dataUrl: String, name: String, mime: String?) {
            // Поток моста, не UI: декодирование большого файла не подвешивает экран.
            if (fromNodePage()) saveDataUrl(dataUrl, safeFileName(name), mime)
        }

        @JavascriptInterface
        fun onBlobError(message: String, name: String) {
            runOnUiThread { if (fromNodePage()) notifyDone(downloadIds.incrementAndGet(), safeFileName(name), "Ошибка загрузки: $message", false) }
        }
    }

    private fun fetchBlob(url: String, name: String, mime: String?) {
        val web = webView ?: return
        val u = JSONObject.quote(url)
        val n = JSONObject.quote(name)
        val m = JSONObject.quote(mime ?: "")
        val js = "(function(){fetch($u).then(function(r){return r.blob()}).then(function(b){" +
            "var fr=new FileReader();fr.onload=function(){window.__dppDownload.onBlobData(String(fr.result),$n,$m)};" +
            "fr.onerror=function(){window.__dppDownload.onBlobError('read',"+ n +")};fr.readAsDataURL(b);})" +
            ".catch(function(e){window.__dppDownload.onBlobError(String(e),"+ n +")});})()"
        web.evaluateJavascript(js, null)
    }

    private fun saveDataUrl(dataUrl: String, name: String, mimeHint: String?) {
        val comma = dataUrl.indexOf(',')
        if (comma < 0) {
            notifyDone(downloadIds.incrementAndGet(), name, "Ошибка загрузки: некорректные данные", false)
            return
        }
        val meta = dataUrl.substring(0, comma)
        val payload = dataUrl.substring(comma + 1)
        val mime = mimeHint?.takeIf { it.isNotBlank() && it != "application/octet-stream" }
            ?: meta.removePrefix("data:").substringBefore(';').takeIf { it.isNotBlank() }
        val bytes = try {
            if (meta.contains(";base64")) Base64.decode(payload, Base64.DEFAULT)
            else URLDecoder.decode(payload, "UTF-8").toByteArray(Charsets.UTF_8)
        } catch (_: Throwable) {
            notifyDone(downloadIds.incrementAndGet(), name, "Ошибка загрузки: не удалось декодировать", false)
            return
        }
        runOnUiThread { ensureLegacyWrite { startBytesSave(name, mime, bytes) } }
    }

    private fun startBytesSave(name: String, mime: String?, bytes: ByteArray) {
        val id = downloadIds.incrementAndGet()
        notifyProgress(id, name, 0)
        val app = applicationContext
        Thread {
            var ok = false
            var message = "Сохранено в «Загрузки»"
            try {
                ByteArrayInputStream(bytes).use { input ->
                    ok = saveStream(app, name, mime, input, bytes.size.toLong()) { pct -> notifyProgress(id, name, pct) }
                    if (!ok) message = "Не удалось сохранить файл"
                }
            } catch (e: Throwable) {
                message = "Ошибка загрузки: ${e.message ?: e.javaClass.simpleName}"
            }
            notifyDone(id, name, message, ok, app)
        }.start()
    }

    private fun downloadHttp(url: String, name: String, mime: String?, contentLength: Long) {
        ensureLegacyWrite { startHttpDownload(url, name, mime, contentLength) }
    }

    private fun startHttpDownload(url: String, name: String, mime: String?, contentLength: Long) {
        val id = downloadIds.incrementAndGet()
        notifyProgress(id, name, 0)
        val app = applicationContext
        Thread {
            var ok = false
            var message = "Сохранено в «Загрузки»"
            try {
                val urlObj = URL(url)
                val conn = (urlObj.openConnection() as HttpURLConnection).apply {
                    connectTimeout = 15000
                    readTimeout = 30000
                    instanceFollowRedirects = true
                }
                // Токен уходит только своему узлу и не переезжает по перенаправлению.
                NodeState.token?.takeIf { isNodeUrl(Uri.parse(url)) && it.isNotBlank() }?.let {
                    conn.instanceFollowRedirects = false
                    conn.setRequestProperty("x-dpp-token", it)
                }
                CookieManager.getInstance().getCookie(urlObj.toString())?.let { conn.setRequestProperty("Cookie", it) }
                val code = conn.responseCode
                if (code !in 200..299) throw IOException("HTTP $code")
                val total = if (conn.contentLengthLong > 0) conn.contentLengthLong else contentLength
                conn.inputStream.use { input ->
                    ok = saveStream(app, name, mime, input, total) { pct -> notifyProgress(id, name, pct) }
                    if (!ok) message = "Не удалось сохранить файл"
                }
                conn.disconnect()
            } catch (e: Throwable) {
                message = "Ошибка загрузки: ${e.message ?: e.javaClass.simpleName}"
            }
            notifyDone(id, name, message, ok, app)
        }.start()
    }

    private fun ensureLegacyWrite(job: () -> Unit) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q &&
            checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED
        ) {
            pendingLegacyDownload = job
            requestPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE), REQ_WRITE_DOWNLOAD)
        } else {
            job()
        }
    }

    /** Сохраняет поток в «Загрузки»: MediaStore на Android 10+, файл в общей папке на 8–9. */
    private fun saveStream(
        ctx: Context,
        name: String,
        mime: String?,
        input: InputStream,
        total: Long,
        report: (Int) -> Unit
    ): Boolean {
        val type = mime?.takeIf { it.isNotBlank() } ?: "application/octet-stream"
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, name)
                put(MediaStore.Downloads.MIME_TYPE, type)
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val uri = ctx.contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: return false
            try {
                val out = ctx.contentResolver.openOutputStream(uri) ?: return false
                out.use { copyWithProgress(input, it, total, report) }
                values.clear()
                values.put(MediaStore.Downloads.IS_PENDING, 0)
                ctx.contentResolver.update(uri, values, null, null)
                return true
            } catch (_: Throwable) {
                try {
                    ctx.contentResolver.delete(uri, null, null)
                } catch (_: Throwable) {
                }
                return false
            }
        }
        val dir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
        if (!dir.exists()) dir.mkdirs()
        val file = uniqueFile(dir, name)
        file.outputStream().use { copyWithProgress(input, it, total, report) }
        MediaScannerConnection.scanFile(ctx, arrayOf(file.absolutePath), arrayOf(type), null)
        return true
    }

    private fun uniqueFile(dir: File, name: String): File {
        var f = File(dir, name)
        if (!f.exists()) return f
        val dot = name.lastIndexOf('.')
        val stem = if (dot > 0) name.substring(0, dot) else name
        val ext = if (dot > 0) name.substring(dot) else ""
        var i = 1
        while (f.exists()) {
            f = File(dir, "$stem ($i)$ext")
            i++
        }
        return f
    }

    private fun copyWithProgress(input: InputStream, out: java.io.OutputStream, total: Long, report: (Int) -> Unit) {
        val buf = ByteArray(64 * 1024)
        var done = 0L
        var lastPct = -1
        while (true) {
            val n = input.read(buf)
            if (n <= 0) break
            out.write(buf, 0, n)
            done += n
            if (total > 0) {
                val pct = ((done * 100) / total).toInt().coerceIn(0, 99)
                if (lastPct < 0 || pct - lastPct >= PROGRESS_STEP) {
                    lastPct = pct
                    report(pct)
                }
            }
        }
        out.flush()
    }

    private fun safeFileName(raw: String): String {
        val base = raw.substringAfterLast('/').substringAfterLast('\\').trim()
        val cleaned = base.replace(Regex("[\\\\/:*?\"<>|\\u0000-\\u001f]"), "_").trim('.', ' ')
        return if (cleaned.isEmpty()) "download-${System.currentTimeMillis()}" else cleaned
    }

    private fun createDownloadChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            val ch = NotificationChannel(DOWNLOAD_CHANNEL, "Загрузки", NotificationManager.IMPORTANCE_LOW)
            ch.description = "Скачанные файлы"
            nm.createNotificationChannel(ch)
        }
    }

    private fun notifyProgress(id: Int, name: String, pct: Int) {
        try {
            val nm = getSystemService(NotificationManager::class.java)
            val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O)
                Notification.Builder(this, DOWNLOAD_CHANNEL) else @Suppress("DEPRECATION") Notification.Builder(this)
            val n = builder
                .setSmallIcon(android.R.drawable.stat_sys_download)
                .setContentTitle(name)
                .setContentText("Загрузка… $pct%")
                .setProgress(100, pct, false)
                .setOnlyAlertOnce(true)
                .setOngoing(true)
                .build()
            nm.notify(id, n)
        } catch (_: Throwable) {
        }
    }

    private fun notifyDone(id: Int, name: String, message: String, ok: Boolean, ctx: Context? = null) {
        val c = ctx ?: applicationContext
        try {
            val nm = c.getSystemService(NotificationManager::class.java)
            val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O)
                Notification.Builder(c, DOWNLOAD_CHANNEL) else @Suppress("DEPRECATION") Notification.Builder(c)
            val n = builder
                .setSmallIcon(if (ok) android.R.drawable.stat_sys_download_done else android.R.drawable.stat_notify_error)
                .setContentTitle(name)
                .setContentText(message)
                .setAutoCancel(true)
                .build()
            nm.notify(id, n)
        } catch (_: Throwable) {
        }
    }

    private fun askNotificationPermission() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQ_NOTIFICATIONS)
        }
    }

    private fun enterFullscreen(view: View, callback: WebChromeClient.CustomViewCallback) {
        if (fullscreenView != null) exitFullscreen()
        fullscreenView = view
        fullscreenCallback = callback
        savedOrientation = requestedOrientation
        @Suppress("DEPRECATION")
        savedSystemUiVisibility =
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) window.decorView.systemUiVisibility else 0
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        requestedOrientation =
            if (forcedLandscape) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_SENSOR
        hideSystemBars()
        view.setBackgroundColor(android.graphics.Color.BLACK)
        containerView?.setPadding(0, 0, 0, 0)
        containerView?.addView(
            view,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
    }

    private fun exitFullscreen() {
        val view = fullscreenView ?: return
        val callback = fullscreenCallback
        fullscreenView = null
        fullscreenCallback = null
        (view.parent as? ViewGroup)?.removeView(view)
        containerView?.requestApplyInsets()
        restoreKeepScreenAfterFullscreen()
        showSystemBars()
        requestedOrientation = savedOrientation
        if (callback != null) {
            try {
                callback.onCustomViewHidden()
            } catch (_: Throwable) {
            }
        }
    }

    private fun hideSystemBars() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val controller = window.insetsController ?: return
            controller.systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller.hide(WindowInsets.Type.systemBars())
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_FULLSCREEN or
                View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or
                View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
                View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or
                View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
        }
    }

    private fun showSystemBars() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.insetsController?.show(WindowInsets.Type.systemBars())
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = savedSystemUiVisibility
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && fullscreenView != null) hideSystemBars()
    }

    /** WebView снимает KEEP_SCREEN_ON при паузе видео, но в полном экране экран должен оставаться включённым. */
    override fun onWindowAttributesChanged(params: WindowManager.LayoutParams?) {
        super.onWindowAttributesChanged(params)
        if (fullscreenView != null && params != null &&
            (params.flags and WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) == 0
        ) {
            window.decorView.post {
                if (fullscreenView != null) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            }
        }
    }

    /**
     * После выхода из полного экрана WebView перестаёт сам снимать KEEP_SCREEN_ON при паузе,
     * поэтому флаг снимается сразу, а дальше им управляет обработчик play/pause/ended в странице.
     */
    private fun restoreKeepScreenAfterFullscreen() {
        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        webView?.evaluateJavascript(KEEP_SCREEN_HOOK, null)
    }

    // --- Доступ к медиа и файлам (кнопки поиска в интерфейсе узла) ---

    private fun fromNodePage(): Boolean = pageUrl?.let { isNodeUrl(Uri.parse(it)) } == true

    private fun canReadAllFiles(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) Environment.isExternalStorageManager()
        else checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED

    private fun accessJson(): String = JSONObject()
        .put("media", MediaStoreBridge.hasMediaPermission(this))
        .put("photos", MediaStoreBridge.canReadPhotos(this))
        .put("video", MediaStoreBridge.canReadVideo(this))
        .put("audio", MediaStoreBridge.canReadAudio(this))
        .put("files", canReadAllFiles())
        .toString()

    /** Обновляет список медиа в узле и только потом сообщает странице итог. */
    private fun publishAccess() {
        Thread {
            MediaStoreBridge.push(this)
            runOnUiThread {
                webView?.evaluateJavascript(
                    "window.dispatchEvent(new CustomEvent('dpp:access',{detail:${accessJson()}}))", null
                )
            }
        }.start()
    }

    private fun prepareAccess(what: String) {
        if (what == "files" && !canReadAllFiles()) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                awaitingFilesAccess = true
                val own = Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:$packageName")
                )
                try {
                    startActivity(own)
                } catch (_: Throwable) {
                    runCatching { startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)) }
                }
            } else {
                requestPermissions(arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE), REQ_SCAN_ACCESS)
            }
            return
        }
        val missing = MediaStoreBridge.mediaPermissions()
            .filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        val complete = MediaStoreBridge.canReadPhotos(this) && MediaStoreBridge.canReadVideo(this) &&
            MediaStoreBridge.canReadAudio(this)
        // Кнопка поиска спрашивает, только пока нет никакого доступа; «media-ask» — явная просьба добрать остальное.
        val ask = (what == "media" && !MediaStoreBridge.hasMediaPermission(this)) || (what == "media-ask" && !complete)
        if (ask && missing.isNotEmpty()) {
            requestPermissions(missing.toTypedArray(), REQ_SCAN_ACCESS)
        } else {
            publishAccess()
        }
    }

    /** Открывает найденный документ или книгу установленным приложением. */
    private fun openDocument(id: String) {
        if (!id.matches(Regex("doc-[0-9a-f]{16}"))) return
        Thread {
            var message = "Не удалось открыть файл."
            try {
                val conn = URL("http://127.0.0.1:${NodeState.LOCAL_PORT}/api/docs/$id/path")
                    .openConnection() as HttpURLConnection
                conn.setRequestProperty("x-dpp-token", NodeState.token ?: "")
                if (conn.responseCode == 200) {
                    val info = JSONObject(conn.inputStream.bufferedReader().use { it.readText() })
                    val file = File(info.getString("path"))
                    val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
                    val intent = Intent(Intent.ACTION_VIEW)
                        .setDataAndType(uri, info.getString("mime"))
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    runOnUiThread {
                        try {
                            startActivity(intent)
                        } catch (_: ActivityNotFoundException) {
                            showOpenFailed(
                                "На телефоне нет приложения, которое открывает «${file.name}». " +
                                    "Установите читалку для этого формата и повторите."
                            )
                        }
                    }
                    return@Thread
                }
                message = "Файл не найден. Запустите поиск ещё раз."
            } catch (_: Throwable) {
            }
            runOnUiThread { showOpenFailed(message) }
        }.start()
    }

    private fun showOpenFailed(message: String) {
        if (isFinishing || isDestroyed) return
        AlertDialog.Builder(this)
            .setTitle("Не открылось")
            .setMessage(message)
            .setPositiveButton(android.R.string.ok, null)
            .show()
    }

    private inner class MediaBridge {
        @JavascriptInterface
        fun accessState(): String = accessJson()

        @JavascriptInterface
        fun prepareScan(what: String?) {
            runOnUiThread { if (fromNodePage()) prepareAccess(what ?: "media") }
        }

        @JavascriptInterface
        fun openAppSettings() {
            runOnUiThread {
                if (fromNodePage()) {
                    startActivity(
                        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))
                    )
                }
            }
        }

        @JavascriptInterface
        fun openFile(id: String?) {
            runOnUiThread { if (fromNodePage() && id != null) openDocument(id) }
        }

        /** Экран «Рекомендации по месту» (поиск крупного, дубли, переход к приложениям). Сам ничего не удаляет. */
        @JavascriptInterface
        fun openStorageAdvisor(theme: String?) {
            runOnUiThread {
                if (fromNodePage()) startActivity(storageAdvisorIntent(theme))
            }
        }

        /** Корзина телефона: срок хранения и сколько убранного этой программой ещё лежит. */
        @JavascriptInterface
        fun trashInfo(): String = if (onNodePage()) PhoneTrash.info(this@MainActivity) else "{}"

        @JavascriptInterface
        fun trashResolvable(json: String?): String =
            if (json == null || !onNodePage()) "[]" else PhoneTrash.resolvable(this@MainActivity, json)

        @JavascriptInterface
        fun trashMedia(json: String?) {
            if (json == null || json.length > 200_000) return
            runOnUiThread { if (fromNodePage()) Thread { PhoneTrash.trash(this@MainActivity, json) }.start() }
        }

        @JavascriptInterface
        fun setTrashDays(days: Int) {
            runOnUiThread { if (fromNodePage()) PhoneTrash.setDays(this@MainActivity, days) }
        }

        @JavascriptInterface
        fun emptyTrash() {
            runOnUiThread { if (fromNodePage()) Thread { PhoneTrash.purge(this@MainActivity, true) }.start() }
        }

        private fun onNodePage(): Boolean = pageUrl?.let { isNodeUrl(Uri.parse(it)) } == true

        /** Включены ли отдельные значки «Фото» и «Видео» на домашнем экране. */
        @JavascriptInterface
        fun shortcutIcons(): String = JSONObject()
            .put("photos", SectionLauncherActivity.isOn(this@MainActivity, "photos"))
            .put("videos", SectionLauncherActivity.isOn(this@MainActivity, "videos"))
            .toString()

        @JavascriptInterface
        fun setShortcutIcon(section: String?, on: Boolean) {
            runOnUiThread { if (fromNodePage()) SectionLauncherActivity.set(this@MainActivity, section, on) }
        }

        /** Системное окно «Поделиться» для выбранных файлов (только со страницы своего узла). */
        @JavascriptInterface
        fun shareFiles(payload: String?) {
            if (payload == null || payload.length > 200_000) return
            runOnUiThread { if (fromNodePage()) shareFilesFromNode(payload) }
        }

        @JavascriptInterface
        fun keepScreen(on: Boolean) {
            handler.post {
                if (fullscreenView != null || !fromNodePage()) return@post
                if (on) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            }
        }

        /** Портал кинотеатра: только веб-версия Media Station X и только со страницы своего узла. */
        @JavascriptInterface
        fun openPortal(url: String?): Boolean {
            val page = pageUrl
            if (page == null || !isNodeUrl(Uri.parse(page))) return false
            if (url == null || !url.startsWith(PortalActivity.WEB_APP)) return false
            handler.post {
                if (!isFinishing && !isDestroyed) {
                    startActivity(Intent(this@MainActivity, PortalActivity::class.java).putExtra(PortalActivity.EXTRA_URL, url))
                }
            }
            return true
        }

        @JavascriptInterface
        fun openExternal(url: String?): Boolean {
            val page = pageUrl
            if (page == null || !isNodeUrl(Uri.parse(page))) return false
            if (externalBlockedUntilReload) return false
            if (SystemClock.elapsedRealtime() < externalCooldownUntil) return false
            val link = ExternalLinkPolicy.parse(url, NodeState.token) ?: return false
            if (!externalRequestBusy.compareAndSet(false, true)) return false
            handler.post {
                if (isFinishing || isDestroyed) {
                    externalRequestBusy.set(false)
                    return@post
                }
                if (externalBlockedUntilReload || SystemClock.elapsedRealtime() < externalCooldownUntil) {
                    externalRequestBusy.set(false)
                    return@post
                }
                confirmExternalMedia(link)
            }
            return true
        }
    }

    /**
     * «Поделиться» в другое приложение: копирует только выбранные файлы во временную папку, отдаёт их через
     * FileProvider и открывает системное окно выбора (ACTION_SEND / ACTION_SEND_MULTIPLE) с временным правом чтения.
     */
    private fun shareFilesFromNode(payload: String) {
        Thread {
            var error: String? = null
            val uris = ArrayList<Uri>()
            var singleMime = "*/*"
            try {
                val arr = org.json.JSONArray(payload)
                val dir = File(cacheDir, "share")
                if (dir.exists()) dir.deleteRecursively()
                if (!dir.mkdirs()) throw IOException("нет папки для временных файлов")
                val base = "http://127.0.0.1:${NodeState.LOCAL_PORT}"
                for (i in 0 until arr.length().coerceAtMost(20)) {
                    val item = arr.optJSONObject(i) ?: continue
                    val url = item.optString("url")
                    if (!url.startsWith("/api/")) continue
                    val name = safeFileName(item.optString("title").ifBlank { "file" })
                    val conn = URL(base + url).openConnection() as HttpURLConnection
                    conn.connectTimeout = 5000
                    conn.readTimeout = 30000
                    conn.setRequestProperty("x-dpp-token", NodeState.token ?: "")
                    if (conn.responseCode != 200) {
                        conn.disconnect()
                        continue
                    }
                    val out = File(dir, "$i-$name")
                    conn.inputStream.use { input -> out.outputStream().use { o -> input.copyTo(o) } }
                    conn.disconnect()
                    uris.add(FileProvider.getUriForFile(this, "$packageName.files", out))
                    if (singleMime == "*/*") {
                        singleMime = MimeTypeMap.getSingleton()
                            .getMimeTypeFromExtension(out.extension.lowercase(Locale.US)) ?: "*/*"
                    }
                }
                if (uris.isEmpty()) error = "файлы не найдены"
            } catch (e: Throwable) {
                error = e.message ?: "не удалось подготовить файлы"
            }
            runOnUiThread {
                if (error != null) {
                    Toast.makeText(this, "Поделиться не получилось: $error", Toast.LENGTH_SHORT).show()
                    return@runOnUiThread
                }
                val send = if (uris.size == 1) {
                    Intent(Intent.ACTION_SEND).apply {
                        type = singleMime
                        putExtra(Intent.EXTRA_STREAM, uris[0])
                    }
                } else {
                    Intent(Intent.ACTION_SEND_MULTIPLE).apply {
                        type = "*/*"
                        putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
                    }
                }
                send.clipData = ClipData.newUri(contentResolver, "dpp", uris[0]).apply {
                    for (u in uris) addItem(ClipData.Item(u))
                }
                send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                try {
                    startActivity(Intent.createChooser(send, "Поделиться"))
                } catch (_: Throwable) {
                    Toast.makeText(this, "На телефоне нет приложений для «Поделиться»", Toast.LENGTH_SHORT).show()
                }
            }
        }.start()
    }

    private fun confirmExternalMedia(link: ValidatedExternalLink) {
        val shown = link.uri.toString().let { if (it.length > 300) it.take(300) + "…" else it }
        var opened = false
        val dialog = AlertDialog.Builder(this)
            .setTitle("Открыть во внешнем плеере?")
            .setMessage("Домен: ${link.host}\n$shown\n\nСсылка откроется в другом приложении (например, VLC).")
            .setPositiveButton("Открыть") { _, _ ->
                opened = true
                externalCancelCount = 0
                externalCooldownUntil = 0L
                launchExternalMedia(link.uri)
            }
            .setNegativeButton(android.R.string.cancel, null)
            .setOnDismissListener {
                externalRequestBusy.set(false)
                if (!opened) {
                    val count = externalCancelCount + 1
                    externalCancelCount = count
                    if (count >= MAX_EXTERNAL_CANCELS) {
                        externalBlockedUntilReload = true
                        externalCooldownUntil = 0L
                    } else {
                        externalCooldownUntil = SystemClock.elapsedRealtime() +
                            if (count == 1) EXTERNAL_CANCEL_PAUSE_1 else EXTERNAL_CANCEL_PAUSE_2
                    }
                }
            }
            .create()
        dialog.show()
    }

    private fun launchExternalMedia(uri: Uri) {
        val intent = Intent(Intent.ACTION_VIEW).apply { setDataAndType(uri, "video/*") }
        try {
            startActivity(intent)
        } catch (_: ActivityNotFoundException) {
            showPlayerMissing()
        } catch (e: Throwable) {
            AlertDialog.Builder(this)
                .setTitle("Не удалось открыть плеер")
                .setMessage(e.message ?: "Система не позволила открыть внешнее приложение.")
                .setPositiveButton(android.R.string.ok, null)
                .show()
        }
    }

    private fun showPlayerMissing() {
        AlertDialog.Builder(this)
            .setTitle("Плеер не найден")
            .setMessage("На устройстве нет приложения для просмотра видео по ссылке. Установите видеоплеер (например, VLC) и повторите.")
            .setPositiveButton(android.R.string.ok, null)
            .show()
    }

    override fun onPause() {
        handler.removeCallbacks(waitForNode)
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        handler.post(waitForNode)
        // Истёк срок хранения в корзине: спросить при открытии программы (не в фоне). Узел мог ещё не подняться.
        handler.postDelayed({
            if (!isFinishing && !isDestroyed && hasWindowFocus()) Thread { PhoneTrash.purge(this, false) }.start()
        }, 4000)
        if (awaitingFilesAccess) {
            awaitingFilesAccess = false
            publishAccess()
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        Log.i(TAG, "back: onBackPressed")
        if (handleBackNavigation()) return
        super.onBackPressed()
    }

    /**
     * Общая логика «Назад»: выйти из полного экрана, закрыть окно/меню, вернуться на предыдущий раздел,
     * и только на корне выйти из приложения. WebView.canGoBack() не видит записи history.pushState,
     * поэтому решение принимает сама страница (BACK_JS).
     */
    private fun handleBackNavigation(): Boolean {
        if (fullscreenView != null) {
            exitFullscreen()
            return true
        }
        val web = webView
        if (web == null || !pageReady) return false
        if (web.canGoBack()) {
            web.goBack()
            return true
        }
        if (backProbePending) return true
        backProbePending = true
        web.evaluateJavascript(BACK_JS) { raw ->
            backProbePending = false
            val action = raw?.trim()?.trim('"') ?: "exit"
            Log.i(TAG, "back: page=$action")
            if (action == "exit" && !isFinishing && !isDestroyed) finish()
        }
        return true
    }

    /**
     * Падение процесса WebView не должно закрывать приложение и узел: Activity остаётся,
     * мёртвый WebView уничтожается, показывается сообщение и кнопка «Проверить снова».
     */
    private fun handleRenderProcessGone(view: WebView?) {
        webView = null
        pageReady = false
        pageUrl = null
        handler.removeCallbacks(waitForNode)
        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (fullscreenView != null) {
            val callback = fullscreenCallback
            val fullscreen = fullscreenView
            fullscreenView = null
            fullscreenCallback = null
            (fullscreen?.parent as? ViewGroup)?.removeView(fullscreen)
            showSystemBars()
            requestedOrientation = savedOrientation
            containerView?.requestApplyInsets()
            if (callback != null) {
                try {
                    callback.onCustomViewHidden()
                } catch (_: Throwable) {
                }
            }
        }
        try {
            (view?.parent as? ViewGroup)?.removeView(view)
            view?.destroy()
        } catch (_: Throwable) {
        }
        status.text = "Веб-интерфейс остановился из-за сбоя системного WebView.\n\nУзел продолжает работать. Нажмите «Проверить снова», чтобы открыть его заново."
        status.visibility = View.VISIBLE
        retryButton?.visibility = View.VISIBLE
        settingsButton?.visibility = View.VISIBLE
    }

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            backCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
        }
        backCallback = null
        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val web = webView
        webView = null
        pageReady = false
        if (web != null) {
            try {
                (web.parent as? ViewGroup)?.removeView(web)
                web.stopLoading()
                web.destroy()
            } catch (_: Throwable) {
            }
        }
        super.onDestroy()
    }

    companion object {
        private const val MIN_CHROMIUM_MAJOR = 111
        private const val REQ_NOTIFICATIONS = 11
        private const val REQ_FILE_CHOOSER = 12
        private const val REQ_WEB_PERMISSION = 13
        private const val REQ_WRITE_DOWNLOAD = 14
        private const val REQ_SCAN = 15
        private const val REQ_SCAN_ACCESS = 16
        private const val REQ_CAMERA_SHOT = 17
        private const val TAG = "DppMain"
        /** Закрыть верхнее окно/меню (Escape), иначе шаг назад по разделам SPA, иначе 'exit'. */
        private const val BACK_JS =
            "(function(){try{" +
                "var d=document.querySelector('[role=\"dialog\"],[data-testid=\"shell-picker\"],[data-testid=\"drawer-close\"],[data-testid=\"notif-scrim\"],[data-testid=\"dock-more\"]');" +
                "if(d){if(d.id!=='call-box')window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true}));return 'overlay';}" +
                "var s=window.history.state&&window.history.state.ms;" +
                "if(s&&typeof s.depth==='number'&&s.depth>0){window.history.back();return 'history';}" +
                "return 'exit';}catch(e){return 'exit';}})()"
        private const val DEFAULT_CHROME_COLOR = "#0c1017"
        /** Следит за темой интерфейса (html[data-theme]) и отдаёт в оболочку цвет --bg-canvas. */
        private const val CHROME_HOOK_JS =
            "(function(){try{if(window.__dppChromeHook)return;window.__dppChromeHook=true;" +
                "function send(){try{var c=getComputedStyle(document.documentElement).getPropertyValue('--bg-canvas').trim();" +
                "if(c&&c!==window.__dppChromeColor&&window.__dppChrome){window.__dppChromeColor=c;window.__dppChrome.setBackground(c);}}catch(e){}}" +
                "send();new MutationObserver(send).observe(document.documentElement,{attributes:true,attributeFilter:['data-theme','style','class']});}catch(e){}})()"
        private const val MAX_EXTERNAL_CANCELS = 3
        private const val EXTERNAL_CANCEL_PAUSE_1 = 1500L
        private const val EXTERNAL_CANCEL_PAUSE_2 = 4000L
        private const val PROGRESS_STEP = 5
        private const val DOWNLOAD_CHANNEL = "dpp-downloads"
        // Помимо событий play/pause/ended слушаем emptied/abort/error/loadstart (смена src, load(), ошибка)
        // и раз в секунду перепроверяем живые <video>: удалённый из DOM элемент не шлёт pause в document.
        private const val KEEP_SCREEN_HOOK =
            "(function(){function p(){var v=document.getElementsByTagName('video');" +
                "for(var i=0;i<v.length;i++){var x=v[i];" +
                "if(x.paused||x.ended||x.error)continue;" +
                "if(!(x.currentSrc||x.src||x.srcObject||x.querySelector('source')))continue;return true}return false}" +
                "function h(){var on=false;try{on=p()}catch(_){on=false}try{window.__dppMedia.keepScreen(on)}catch(_){}}" +
                "if(!window.__dppKeepScreenHook){window.__dppKeepScreenHook=true;" +
                "var e=['play','playing','pause','ended','emptied','abort','error','loadstart'];" +
                "for(var i=0;i<e.length;i++){document.addEventListener(e[i],h,true)}" +
                "window.__dppKeepScreenTimer=setInterval(h,1000)}h()})();"
        private const val DOWNLOAD_NAME_HOOK =
            "(function(){if(window.__dppNameHook)return;window.__dppNameHook=true;window.__dppBlobs=window.__dppBlobs||{};" +
                "var _cu=URL.createObjectURL;URL.createObjectURL=function(b){var u=_cu.call(URL,b);try{window.__dppBlobs[u]=b}catch(_){};return u};" +
                "document.addEventListener('click',function(e){var a=e.target&&e.target.closest?e.target.closest('a[download]'):null;if(!a)return;" +
                "var n=a.getAttribute('download');if(!n){try{n=new URL(a.href,location.href).pathname.split('/').pop()}catch(_){}}n=n||'';" +
                "if(n&&window.__dppDownload&&window.__dppDownload.suggestName){try{window.__dppDownload.suggestName(decodeURIComponent(n))}catch(_){}}" +
                "var b=window.__dppBlobs[a.href];if(a.href.indexOf('blob:')===0&&b){e.preventDefault();e.stopPropagation();" +
                "var fr=new FileReader();fr.onload=function(){delete window.__dppBlobs[a.href];window.__dppDownload.onBlobData(String(fr.result),n||'download',b.type||'')};" +
                "fr.onerror=function(){delete window.__dppBlobs[a.href];window.__dppDownload.onBlobError('read',n||'download')};fr.readAsDataURL(b)}},true)})();"
    }
}

/**
 * Edge-to-edge (targetSdk 36): отступы под системные полосы со всех сторон и под клавиатуру (IME),
 * иначе в портрете шапка уходит под статус-бар, в ландшафте контент — под боковую полосу навигации,
 * а клавиатура перекрывает нижние поля ввода. В полноэкранном режиме отступов нет.
 */
internal fun applySystemBarInsets(root: android.view.View, isFullscreen: () -> Boolean = { false }) {
    root.setOnApplyWindowInsetsListener { v, insets ->
        val left: Int
        val top: Int
        val right: Int
        val bottom: Int
        if (isFullscreen()) {
            left = 0
            top = 0
            right = 0
            bottom = 0
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val bars = insets.getInsets(
                android.view.WindowInsets.Type.systemBars() or android.view.WindowInsets.Type.ime()
            )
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
        v.setPadding(left, top, right, bottom)
        insets
    }
}

/** «Рекомендации по месту» в цветах темы страницы; без них экран берёт тёмное/светлое из системы. */
private fun android.content.Context.storageAdvisorIntent(theme: String?): Intent = try {
    val t = JSONObject(theme.orEmpty())
    fun color(name: String) = Color.parseColor(t.getString(name))
    StorageAdvisorActivity.createIntent(
        this,
        bg = color("bg"),
        surface = color("surface"),
        subtle = color("subtle"),
        text = color("text"),
        muted = color("muted"),
        border = color("border"),
        accent = color("accent"),
        accentText = color("accentText"),
        isLight = t.getBoolean("isLight"),
        warn = color("warn"),
        danger = color("danger"),
    )
} catch (_: Exception) {
    Intent(this, StorageAdvisorActivity::class.java)
}

/**
 * Значки системных полос: light = true — тёмные значки на светлом фоне (светлые экраны),
 * false — светлые значки на тёмном фоне (тема интерфейса). Без этого на Android 15+ (edge-to-edge)
 * значки остаются белыми на белом фоне и не видны.
 */
internal fun applySystemBarIcons(window: android.view.Window?, light: Boolean) {
    if (window == null) return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        val controller = window.insetsController ?: return
        val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
            WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
        controller.setSystemBarsAppearance(if (light) mask else 0, mask)
    } else {
        @Suppress("DEPRECATION")
        val flags = window.decorView.systemUiVisibility
        @Suppress("DEPRECATION")
        val mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
        @Suppress("DEPRECATION")
        window.decorView.systemUiVisibility = if (light) flags or mask else flags and mask.inv()
    }
}

/** Мажорная версия Chromium встроенного WebView (0, если определить не удалось). */
private fun webViewChromiumMajor(context: Context): Int =
    Regex("Chrome/(\\d+)").find(WebSettings.getDefaultUserAgent(context))?.groupValues?.get(1)?.toIntOrNull() ?: 0
