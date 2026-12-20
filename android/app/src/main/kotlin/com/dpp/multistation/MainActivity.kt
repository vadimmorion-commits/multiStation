package com.dpp.multistation

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.FrameLayout
import android.widget.TextView

/** Главный экран: локальный интерфейс узла в WebView. */
class MainActivity : Activity() {
    private var webView: WebView? = null
    private lateinit var status: TextView
    private val handler = Handler(Looper.getMainLooper())
    private var loaded = false

    private val waitForNode = object : Runnable {
        override fun run() {
            val url = NodeState.url
            val error = NodeState.error
            when {
                url != null -> {
                    status.visibility = android.view.View.GONE
                    if (!loaded) {
                        loaded = true
                        webView?.loadUrl(url)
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

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        askNotificationPermission()
        val container = FrameLayout(this)
        val web = WebView(this)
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
                val local = uri.host == "127.0.0.1" || uri.host == "localhost"
                if (local) return false
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, uri))
                } catch (_: Throwable) {
                }
                return true
            }
        }
        container.addView(web)
        status = TextView(this).apply {
            text = "Запуск узла…"
            setTextColor(Color.DKGRAY)
            textSize = 16f
            gravity = android.view.Gravity.CENTER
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
        container.addView(settingsButton, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT,
            android.view.Gravity.BOTTOM or android.view.Gravity.END
        ).apply { setMargins(24, 24, 24, 24) })
        applySystemBarInsets(container)
        setContentView(container)
        webView = web
        DppService.start(this)
    }

    private fun askNotificationPermission() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQ_NOTIFICATIONS)
        }
    }

    override fun onResume() {
        super.onResume()
        handler.post(waitForNode)
    }

    override fun onPause() {
        handler.removeCallbacks(waitForNode)
        super.onPause()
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
        private const val REQ_NOTIFICATIONS = 11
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
