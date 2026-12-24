package com.dpp.multistation

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ClipData
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Color
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.text.InputType
import android.util.Base64
import android.view.Gravity
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.DownloadListener
import android.webkit.JavascriptInterface
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.MimeTypeMap
import android.webkit.PermissionRequest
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
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLDecoder
import java.util.concurrent.atomic.AtomicInteger

/** Главный экран: локальный интерфейс узла в WebView. */
class MainActivity : Activity() {
    private var webView: WebView? = null
    private lateinit var status: TextView
    private val handler = Handler(Looper.getMainLooper())
    private var loaded = false
    private var chromiumMajor = 0
    private var retryButton: Button? = null
    private var pageReady = false
    private var pendingScan: Pair<String, String>? = null

    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private var permissionRequest: PermissionRequest? = null
    private var pendingLegacyDownload: (() -> Unit)? = null
    @Volatile
    private var pendingDownloadName: String? = null
    private val downloadIds = AtomicInteger(7000)

    private val waitForNode = object : Runnable {
        override fun run() {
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
                            webView?.loadUrl(url)
                        }
                    } else {
                        showOldWebView()
                    }
                }
                error != null -> {
                    status.text = error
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
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if ((applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0) {
            WebView.setWebContentsDebuggingEnabled(true)
        }
        askNotificationPermission()
        createDownloadChannel()
        val container = FrameLayout(this)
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
                val uri = request.url
                if (isNodeUrl(uri)) return false
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, uri))
                } catch (_: Throwable) {
                }
                return true
            }

            override fun onPageFinished(view: WebView, url: String?) {
                view.evaluateJavascript(DOWNLOAD_NAME_HOOK, null)
                pageReady = true
                val scan = pendingScan
                pendingScan = null
                if (scan != null) deliverScan(scan.first, scan.second)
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
        }
        web.addJavascriptInterface(BlobDownloadBridge(), "__dppDownload")
        web.addJavascriptInterface(ScannerBridge(), "__dppScanner")
        web.setDownloadListener(DownloadListener { url, _userAgent, contentDisposition, mimetype, contentLength ->
            handleDownload(url, contentDisposition, mimetype, contentLength)
        })
        container.addView(web)
        status = TextView(this).apply {
            text = "Запуск узла…"
            setTextColor(Color.DKGRAY)
            textSize = 16f
            gravity = Gravity.CENTER
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
            )
        }
        container.addView(status)
        val settingsButton = Button(this).apply {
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
        val buttons = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.END
            addView(retry)
            addView(settingsButton)
        }
        container.addView(buttons, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.BOTTOM or Gravity.END
        ).apply { setMargins(24, 24, 24, 24) })
        applySystemBarInsets(container)
        setContentView(container)
        webView = web
        DppService.start(this)
        // При пересоздании экрана та же ссылка-приглашение повторно не подставляется.
        if (savedInstanceState == null) handleDeepLink(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleDeepLink(intent)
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

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode == REQ_FILE_CHOOSER) {
            val cb = fileCallback
            fileCallback = null
            if (cb == null) return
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

    private inner class ScannerBridge {
        @JavascriptInterface
        fun scan() {
            runOnUiThread { openScanner(null) }
        }

        @JavascriptInterface
        fun scanInvite() {
            runOnUiThread { openScanner(QrScannerActivity.MODE_INVITE) }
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
        if (code.length > QrScannerActivity.INVITE_PREFIX.length) {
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
            if (name.isNotBlank()) pendingDownloadName = name
        }

        @JavascriptInterface
        fun onBlobData(dataUrl: String, name: String, mime: String?) {
            // Поток моста, не UI: декодирование большого файла не подвешивает экран.
            saveDataUrl(dataUrl, safeFileName(name), mime)
        }

        @JavascriptInterface
        fun onBlobError(message: String, name: String) {
            runOnUiThread { notifyDone(downloadIds.incrementAndGet(), safeFileName(name), "Ошибка загрузки: $message", false) }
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

    override fun onPause() {
        handler.removeCallbacks(waitForNode)
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        handler.post(waitForNode)
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        val web = webView
        if (web != null && web.canGoBack()) {
            web.goBack()
        } else {
            super.onBackPressed()
        }
    }

    companion object {
        private const val MIN_CHROMIUM_MAJOR = 111
        private const val REQ_NOTIFICATIONS = 11
        private const val REQ_FILE_CHOOSER = 12
        private const val REQ_WEB_PERMISSION = 13
        private const val REQ_WRITE_DOWNLOAD = 14
        private const val REQ_SCAN = 15
        private const val PROGRESS_STEP = 5
        private const val DOWNLOAD_CHANNEL = "dpp-downloads"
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

/** Edge-to-edge (targetSdk 36): нижний отступ под системную полосу навигации. */
internal fun applySystemBarInsets(root: android.view.View) {
    root.setOnApplyWindowInsetsListener { v, insets ->
        val bottom = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            insets.getInsets(android.view.WindowInsets.Type.systemBars()).bottom
        } else {
            @Suppress("DEPRECATION")
            insets.systemWindowInsetBottom
        }
        v.setPadding(0, 0, 0, bottom)
        insets
    }
}

/** Мажорная версия Chromium встроенного WebView (0, если определить не удалось). */
private fun webViewChromiumMajor(context: Context): Int =
    Regex("Chrome/(\\d+)").find(WebSettings.getDefaultUserAgent(context))?.groupValues?.get(1)?.toIntOrNull() ?: 0
