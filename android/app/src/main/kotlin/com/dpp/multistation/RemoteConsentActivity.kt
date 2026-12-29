package com.dpp.multistation

import android.app.Activity
import android.content.Intent
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.MotionEvent
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast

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
        // Чужие окна поверх вопроса на это время убираются (Android 12+).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) window.setHideOverlayWindows(true)
        show(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (intent.getIntExtra(EXTRA_ID, 0) != requestId) show(intent)
    }

    private fun show(intent: Intent) {
        // Системный вопрос прошлого запроса не должен остаться поверх нового.
        closeSystemQuestion()
        requestId = intent.getIntExtra(EXTRA_ID, 0)
        if (requestId == 0 || requestId != RemoteControl.current) {
            // Нажали уведомление, оставшееся от прошлого раза.
            RemoteControl.clearStale(this)
            answered = true
            finish()
            return
        }
        answered = false
        val gap = (16 * resources.displayMetrics.density).toInt()
        val title = TextView(this).apply {
            text = "Управление этим телефоном"
            textSize = 18f
            setPadding(0, 0, 0, gap)
        }
        val message = TextView(this).apply {
            text = "«${RemoteControl.controller}» хочет видеть экран этого телефона и управлять им: нажимать, " +
                "листать и набирать текст.\n\nРазрешайте, только если это вы или человек, которому вы доверяете " +
                "телефон. Прекратить можно в любой момент: «Отключить» на плашке или в шторке, либо погасить экран. " +
                "Если 10 минут ничего не делать, сеанс закончится сам."
            textSize = 15f
        }
        val allow = Button(this).apply {
            text = "Разрешить"
            isEnabled = false
            // Чтобы не согласиться случайным касанием сразу после появления окна.
            postDelayed({ isEnabled = true }, 1200)
            filterTouchesWhenObscured = true
            // Окно, перекрытое хотя бы частично, тоже не в счёт: рядом с кнопкой могли подрисовать другой вопрос.
            setOnTouchListener { _, event -> partlyCovered(event) }
            setOnClickListener {
                it.isEnabled = false
                askSystem()
            }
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
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(gap, gap, gap, gap)
            addView(title)
            addView(message)
            addView(buttons)
        }
        // Крупный шрифт или повёрнутый экран: кнопки не должны уехать за край.
        setContentView(ScrollView(this).apply { addView(content) })
    }

    private fun partlyCovered(event: MotionEvent): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q ||
            event.flags and MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED == 0
        ) return false
        if (event.actionMasked == MotionEvent.ACTION_UP) {
            Toast.makeText(this, "Поверх окна есть чужой значок или окно: уберите его", Toast.LENGTH_LONG).show()
        }
        return true
    }

    private fun askSystem() {
        // Двойное касание не открывает два системных вопроса.
        if (asking || answered) return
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
        // Уже ответили (или запрос отменён): поздний ответ не в счёт.
        if (answered) return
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

    /** Запрос отменён или истёк: убрать и своё окно, и открытый системный вопрос о захвате. */
    fun dismiss() {
        answered = true
        closeSystemQuestion()
        finish()
    }

    private fun closeSystemQuestion() {
        if (!asking) return
        asking = false
        runCatching { finishActivity(REQ_CAPTURE) }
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
