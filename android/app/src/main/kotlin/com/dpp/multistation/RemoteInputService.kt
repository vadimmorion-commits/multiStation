package com.dpp.multistation

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.graphics.Color
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.MotionEvent
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.TextView
import org.json.JSONObject

/**
 * Ввод с другого устройства: жесты, «назад/домой/недавние» и текст в поле, где стоит курсор. Включается только
 * человеком в настройках телефона; вне подтверждённого сеанса ничего не делает и за экраном не следит.
 */
class RemoteInputService : AccessibilityService() {
    private val handler = Handler(Looper.getMainLooper())
    private val queue = ArrayDeque<Pair<Int, JSONObject>>()
    private var busy = false
    private var badge: TextView? = null

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) = Unit

    override fun onInterrupt() = Unit

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        leave()
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        leave()
        super.onDestroy()
    }

    /** Службу выключили: без неё сеанса нет. */
    private fun leave() {
        endSession()
        if (instance === this) instance = null
        RemoteControl.lost(RemoteControl.current)
    }

    /** Плашка поверх всех окон: кто управляет и «Отключить». Заодно не даёт экрану погаснуть. Главный поток. */
    fun showBadge(controller: String): Boolean {
        removeBadge()
        val density = resources.displayMetrics.density
        val view = TextView(this).apply {
            text = "● «${controller.take(24)}» управляет · Отключить"
            setTextColor(Color.WHITE)
            textSize = 13f
            val gap = (10 * density).toInt()
            setPadding(gap, gap / 2, gap, gap / 2)
            background = GradientDrawable().apply {
                setColor(Color.parseColor("#E6B3261E"))
                cornerRadius = 16 * density
            }
            contentDescription = "Отключить управление телефоном"
            setOnClickListener { RemoteControl.disconnect() }
        }
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
            y = (36 * density).toInt()
        }
        // Можно отодвинуть пальцем, если заслоняет нужное.
        var startY = 0f
        var startTop = 0
        var moved = false
        view.setOnTouchListener { touched, event ->
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    startY = event.rawY
                    startTop = params.y
                    moved = false
                }
                MotionEvent.ACTION_MOVE -> {
                    if (moved || kotlin.math.abs(event.rawY - startY) > 8 * density) {
                        moved = true
                        params.y = (startTop + event.rawY - startY).toInt().coerceAtLeast(0)
                        runCatching { getSystemService(WindowManager::class.java).updateViewLayout(touched, params) }
                    }
                }
                MotionEvent.ACTION_UP -> if (!moved) touched.performClick()
            }
            true
        }
        return try {
            getSystemService(WindowManager::class.java).addView(view, params)
            badge = view
            true
        } catch (_: Throwable) {
            false
        }
    }

    private fun removeBadge() {
        val view = badge ?: return
        badge = null
        runCatching { getSystemService(WindowManager::class.java).removeView(view) }
    }

    /** Конец сеанса: плашка снята, невыполненное забыто. Главный поток. */
    fun endSession() {
        queue.clear()
        busy = false
        handler.removeCallbacksAndMessages(null)
        removeBadge()
    }

    /** Команда из ядра (любой поток). */
    fun submit(id: Int, command: String) {
        val parsed = runCatching { JSONObject(command) }.getOrNull() ?: return
        handler.post {
            if (id != RemoteControl.current || badge == null || queue.size >= MAX_QUEUE) return@post
            queue.addLast(id to parsed)
            pump()
        }
    }

    /** По одной: новый жест отменил бы предыдущий. */
    private fun pump() {
        if (busy) return
        val (id, command) = queue.removeFirstOrNull() ?: return
        if (id != RemoteControl.current) return pump()
        busy = true
        val started = runCatching { run(command) }.getOrDefault(false)
        if (!started) finished(0)
    }

    private fun finished(pause: Long) {
        handler.postDelayed({
            busy = false
            pump()
        }, pause)
    }

    /** `true` — продолжение запланировано (жест или пауза после ввода). */
    private fun run(command: JSONObject): Boolean {
        val (width, height) = RemoteControl.screenSize(this)
        val (imageWidth, imageHeight) = RemoteControl.captureSize(this)
        val sx = width.toFloat() / imageWidth
        val sy = height.toFloat() / imageHeight
        fun x(value: Int) = (value * sx).coerceIn(0f, width - 1f)
        fun y(value: Int) = (value * sy).coerceIn(0f, height - 1f)
        return when (command.optString("c")) {
            "stroke" -> {
                val points = command.getJSONArray("points")
                val path = Path()
                for (i in 0 until points.length()) {
                    val point = points.getJSONArray(i)
                    if (i == 0) path.moveTo(x(point.getInt(0)), y(point.getInt(1)))
                    else path.lineTo(x(point.getInt(0)), y(point.getInt(1)))
                }
                gesture(path, command.optLong("ms", 60).coerceIn(1, MAX_STROKE_MS))
            }
            "scroll" -> {
                var dx = command.optInt("dx") * sx
                var dy = command.optInt("dy") * sy
                // Накопившуюся прокрутку — одним движением.
                while (queue.firstOrNull()?.second?.optString("c") == "scroll") {
                    val next = queue.removeFirst().second
                    dx += next.optInt("dx") * sx
                    dy += next.optInt("dy") * sy
                }
                scroll(x(command.optInt("x")), y(command.optInt("y")), dx, dy, width, height)
            }
            "text" -> {
                edit { value, from, to ->
                    val text = command.optString("text")
                    value.replaceRange(from, to, text) to from + text.length
                }
                finished(TEXT_PAUSE)
                true
            }
            "key" -> {
                key(command.optString("key"))
                finished(TEXT_PAUSE)
                true
            }
            else -> false
        }
    }

    private fun gesture(path: Path, duration: Long): Boolean {
        val gesture = GestureDescription.Builder()
            .addStroke(GestureDescription.StrokeDescription(path, 0, duration))
            .build()
        return dispatchGesture(gesture, object : GestureResultCallback() {
            override fun onCompleted(description: GestureDescription?) = finished(0)
            override fun onCancelled(description: GestureDescription?) = finished(0)
        }, handler)
    }

    /** Свайп вокруг указанной точки, не задевая края: от них начинаются системные жесты. */
    private fun scroll(x: Float, y: Float, dx: Float, dy: Float, width: Int, height: Int): Boolean {
        val left = width * 0.08f
        val right = width * 0.92f
        val top = height * 0.12f
        val bottom = height * 0.88f
        val moveX = dx.coerceIn(left - right, right - left)
        val moveY = dy.coerceIn(top - bottom, bottom - top)
        val fromX = (x - moveX / 2).coerceIn(maxOf(left, left - moveX), minOf(right, right - moveX))
        val fromY = (y - moveY / 2).coerceIn(maxOf(top, top - moveY), minOf(bottom, bottom - moveY))
        val path = Path().apply {
            moveTo(fromX, fromY)
            lineTo(fromX + moveX, fromY + moveY)
        }
        return gesture(path, SCROLL_MS)
    }

    private fun focusedField(): AccessibilityNodeInfo? =
        findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { it.isEditable }

    /**
     * Меняет текст поля с курсором. Поля паролей не трогаются: их содержимое службе не отдаётся, и набор затёр бы
     * введённое. Поля без поддержки замены текста (часть игр, терминалов, веб-страниц) остаются как есть.
     */
    private fun edit(change: (value: String, from: Int, to: Int) -> Pair<String, Int>?) {
        val node = focusedField() ?: return
        node.refresh()
        if (node.isPassword) return
        val value = if (node.isShowingHintText) "" else node.text?.toString() ?: ""
        val start = node.textSelectionStart.takeIf { it in 0..value.length } ?: value.length
        val end = node.textSelectionEnd.takeIf { it in 0..value.length } ?: value.length
        val (updated, cursor) = change(value, minOf(start, end), maxOf(start, end)) ?: return
        val set = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, updated)
        }
        if (!node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, set)) return
        val select = Bundle().apply {
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, cursor)
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, cursor)
        }
        node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, select)
    }

    private fun key(name: String) {
        when (name) {
            "back" -> performGlobalAction(GLOBAL_ACTION_BACK)
            "home" -> performGlobalAction(GLOBAL_ACTION_HOME)
            "recents" -> performGlobalAction(GLOBAL_ACTION_RECENTS)
            "backspace" -> edit { value, from, to ->
                when {
                    from != to -> value.removeRange(from, to).toString() to from
                    from == 0 -> null
                    else -> {
                        val previous = value.offsetByCodePoints(from, -1)
                        value.removeRange(previous, from).toString() to previous
                    }
                }
            }
            "delete" -> edit { value, from, to ->
                when {
                    from != to -> value.removeRange(from, to).toString() to from
                    from >= value.length -> null
                    else -> value.removeRange(from, value.offsetByCodePoints(from, 1)).toString() to from
                }
            }
            "enter" -> enter()
        }
    }

    /** «Ввод» клавиатуры (Android 11+), в многострочном поле — новая строка. */
    private fun enter() {
        val node = focusedField() ?: return
        if (!node.isMultiLine && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            node.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.id)
        } else if (node.isMultiLine) {
            edit { value, from, to -> value.replaceRange(from, to, "\n") to from + 1 }
        }
    }

    companion object {
        /** Включённая служба; `null` — в настройках телефона не включена. */
        @Volatile
        var instance: RemoteInputService? = null

        private const val MAX_QUEUE = 64
        private const val SCROLL_MS = 220L
        /** Начатый жест система доводит до конца, даже если сеанс уже закончен. */
        private const val MAX_STROKE_MS = 1500L
        private const val TEXT_PAUSE = 40L
    }
}
