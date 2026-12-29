package com.dpp.multistation

import android.app.Activity
import android.content.Intent
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Вопрос «разрешить управлять телефоном?» и затем системное согласие на захват экрана. Задаётся перед каждым
 * сеансом; закрытие окна — отказ. Поверх экрана блокировки не показывается.
 */
class RemoteConsentActivity : Activity() {
    var requestId = 0
        private set
    private var answered = false
    private var asking = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        RemoteControl.consentScreen = this
        setFinishOnTouchOutside(false)
        show(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (intent.getIntExtra(EXTRA_ID, 0) != requestId) show(intent)
    }

    private fun show(intent: Intent) {
        requestId = intent.getIntExtra(EXTRA_ID, 0)
        if (requestId == 0 || requestId != RemoteControl.current) {
            answered = true
            finish()
            return
        }
        answered = false
        asking = false
        val gap = (16 * resources.displayMetrics.density).toInt()
        val title = TextView(this).apply {
            text = "Управление этим телефоном"
            textSize = 18f
            setPadding(0, 0, 0, gap)
        }
        val message = TextView(this).apply {
            text = "«${RemoteControl.controller}» хочет видеть экран этого телефона и управлять им: нажимать, " +
                "листать и набирать текст.\n\nРазрешайте, только если это вы или человек, которому вы доверяете " +
                "телефон. Прекратить можно в любой момент: «Отключить» на плашке или в шторке, либо погасить экран."
            textSize = 15f
        }
        val allow = Button(this).apply {
            text = "Разрешить"
            isEnabled = false
            // Чтобы не согласиться случайным касанием сразу после появления окна.
            postDelayed({ isEnabled = true }, 1200)
            filterTouchesWhenObscured = true
            setOnClickListener { askSystem() }
        }
        val decline = Button(this).apply {
            text = "Отклонить"
            setOnClickListener { refuse() }
        }
        val buttons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.END
            setPadding(0, gap, 0, 0)
            addView(decline)
            addView(allow)
        }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(gap, gap, gap, gap)
            addView(title)
            addView(message)
            addView(buttons)
        })
    }

    private fun askSystem() {
        if (requestId != RemoteControl.current) return finish()
        val manager = getSystemService(MediaProjectionManager::class.java)
        // Android 14+: только весь экран, без выбора «одно приложение».
        val intent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
        } else {
            manager.createScreenCaptureIntent()
        }
        asking = true
        try {
            @Suppress("DEPRECATION")
            startActivityForResult(intent, REQ_CAPTURE)
        } catch (_: Throwable) {
            refuse()
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != REQ_CAPTURE) return
        asking = false
        // Пока выбирали, запрос могли отменить: тогда захват не начинается.
        if (resultCode == RESULT_OK && data != null && requestId == RemoteControl.current) {
            answered = true
            RemoteControl.answered()
            try {
                RemoteCaptureService.start(this, requestId, resultCode, data)
            } catch (_: Throwable) {
                RemoteControl.decline(requestId)
            }
            finish()
        } else {
            refuse()
        }
    }

    private fun refuse() {
        answered = true
        RemoteControl.decline(requestId)
        finish()
    }

    override fun onDestroy() {
        if (isFinishing && !answered && !asking) RemoteControl.decline(requestId)
        if (RemoteControl.consentScreen === this) RemoteControl.consentScreen = null
        super.onDestroy()
    }

    companion object {
        const val EXTRA_ID = "request"
        private const val REQ_CAPTURE = 1
    }
}
