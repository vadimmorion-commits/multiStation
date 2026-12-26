package com.dpp.multistation

import android.Manifest
import android.app.Activity
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Bundle
import android.text.InputType
import android.util.Base64
import android.view.Gravity
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.Executors

/**
 * Сканер QR-кода (этап E + А2): камера, ручной ввод и вставка из буфера.
 * Принимает приглашение в семью (dpp://invite/…) и код контакта (dppc2.…).
 */
class QrScannerActivity : Activity(), LifecycleOwner {
    private val registry = LifecycleRegistry(this)
    override fun getLifecycle(): Lifecycle = registry

    private lateinit var status: TextView
    private lateinit var resultView: TextView
    private lateinit var input: EditText
    private lateinit var previewView: PreviewView
    private val executor = Executors.newSingleThreadExecutor()
    private var analyzer: QrAnalyzer? = null
    private var accepted: String? = null
    private var acceptedKind: String = KIND_CONTACT
    private var inviteOnly: Boolean = false

    private data class InviteInfo(val name: String, val url: String, val expiresAt: Long)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        registry.handleLifecycleEvent(Lifecycle.Event.ON_CREATE)
        inviteOnly = intent?.getStringExtra(EXTRA_MODE) == MODE_INVITE
        val dp = resources.displayMetrics.density
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding((20 * dp).toInt(), (20 * dp).toInt(), (20 * dp).toInt(), (20 * dp).toInt())
            setBackgroundColor(Color.WHITE)
        }
        box.addView(TextView(this).apply {
            text = "Сканер QR-кода"
            textSize = 22f
            setTextColor(Color.rgb(20, 20, 20))
        })
        status = TextView(this).apply {
            text = initialStatus()
            textSize = 15f
            setTextColor(Color.rgb(70, 70, 70))
            setPadding(0, (8 * dp).toInt(), 0, (8 * dp).toInt())
        }
        box.addView(status)
        previewView = PreviewView(this)
        box.addView(previewView, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, (300 * dp).toInt()))
        resultView = TextView(this).apply {
            textSize = 14f
            setTextColor(Color.rgb(20, 20, 20))
            setTextIsSelectable(true)
            setPadding(0, (8 * dp).toInt(), 0, (8 * dp).toInt())
        }
        box.addView(resultView)
        input = EditText(this).apply {
            hint = if (inviteOnly) "dpp://invite/…" else "dpp://invite/… или dppc2.…"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            textSize = 15f
        }
        box.addView(input)
        box.addView(row(
            "Вставить из буфера" to { pasteFromClipboard() },
            "Принять введённый код" to { acceptManual() },
        ))
        box.addView(row(
            "Сканировать снова" to { resumeScanning() },
            "Готово" to { finishWithResult() },
        ))
        val root = ScrollView(this)
        applySystemBarInsets(root)
        root.addView(box)
        setContentView(root)
        applySystemBarIcons(window, true)
        if (savedInstanceState != null) {
            input.setText(savedInstanceState.getString(STATE_INPUT, ""))
            input.setSelection(input.text.length)
            savedInstanceState.getCharSequence(STATE_STATUS)?.let { status.text = it }
            // Вид кода и сводка выводятся из самого кода заново (заодно перепроверяется срок приглашения).
            savedInstanceState.getString(STATE_ACCEPTED)?.let { handleText(it) }
        }
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            startCamera()
        } else {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), REQ_CAMERA)
        }
    }

    private fun row(vararg buttons: Pair<String, () -> Unit>): LinearLayout =
        LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            buttons.forEach { (label, action) ->
                addView(Button(this@QrScannerActivity).apply {
                    text = label
                    textSize = 13f
                    isAllCaps = false
                    setOnClickListener { action() }
                }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            }
        }

    private fun initialStatus(): String =
        if (inviteOnly) {
            "Наведите камеру на QR-код приглашения в семью (dpp://invite/…)"
        } else {
            "Наведите камеру на QR-код приглашения в семью или код контакта (dppc2.…)"
        }

    override fun onStart() {
        super.onStart()
        registry.handleLifecycleEvent(Lifecycle.Event.ON_START)
    }

    override fun onResume() {
        super.onResume()
        registry.handleLifecycleEvent(Lifecycle.Event.ON_RESUME)
    }

    override fun onPause() {
        registry.handleLifecycleEvent(Lifecycle.Event.ON_PAUSE)
        super.onPause()
    }

    override fun onStop() {
        registry.handleLifecycleEvent(Lifecycle.Event.ON_STOP)
        super.onStop()
    }

    override fun onDestroy() {
        registry.handleLifecycleEvent(Lifecycle.Event.ON_DESTROY)
        executor.shutdown()
        super.onDestroy()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        // Огромная вставка из буфера не поместится в Bundle (TransactionTooLargeException).
        val typed = input.text.toString()
        if (typed.length <= MAX_SAVED_INPUT) outState.putString(STATE_INPUT, typed)
        outState.putString(STATE_ACCEPTED, accepted)
        outState.putCharSequence(STATE_STATUS, status.text)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_CAMERA) {
            if (grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
                startCamera()
            } else {
                status.text = "Камера не разрешена — введите код вручную или вставьте из буфера"
            }
        }
    }

    private fun startCamera() {
        val future = ProcessCameraProvider.getInstance(this)
        future.addListener({
            try {
                val provider = future.get()
                val preview = Preview.Builder().build().also { it.setSurfaceProvider(previewView.surfaceProvider) }
                val analysis = ImageAnalysis.Builder()
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .build()
                val a = QrAnalyzer { text -> runOnUiThread { onScanned(text) } }
                a.paused = accepted != null
                analyzer = a
                analysis.setAnalyzer(executor, a)
                provider.unbindAll()
                provider.bindToLifecycle(this, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
            } catch (t: Throwable) {
                status.text = "Камера недоступна (${t.message ?: t.javaClass.simpleName}) — введите код вручную"
            }
        }, ContextCompat.getMainExecutor(this))
    }

    private fun onScanned(raw: String) {
        handleText(raw)
    }

    private fun acceptManual() {
        val text = input.text.toString().trim()
        if (text.isEmpty()) {
            status.text = "Введите код: dpp://invite/… или dppc2.…"
            return
        }
        handleText(text)
    }

    private fun pasteFromClipboard() {
        val cm = getSystemService(ClipboardManager::class.java)
        val text = cm?.primaryClip?.getItemAt(0)?.coerceToText(this)?.toString().orEmpty()
        if (text.isBlank()) {
            status.text = "Буфер обмена пуст"
        } else {
            input.setText(text.trim())
            acceptManual()
        }
    }

    private fun handleText(raw: String) {
        val s = raw.trim()
        val inviteStart = s.indexOf(INVITE_PREFIX)
        if (inviteStart >= 0) {
            val code = s.substring(inviteStart).takeWhile { !it.isWhitespace() }
            val info = parseInvite(code)
            if (info == null) {
                reject("Это не приглашение в семью (dpp://invite/…): код повреждён или в нём нет обязательных полей")
                return
            }
            if (info.expiresAt <= System.currentTimeMillis() / 1000L) {
                reject("Срок действия приглашения истёк — попросите владельца семьи показать новый код")
                return
            }
            showCode(KIND_INVITE, code, describeInvite(info))
            return
        }
        val contactStart = s.indexOf(PREFIX)
        if (contactStart >= 0) {
            val code = s.substring(contactStart).takeWhile { !it.isWhitespace() }
            if (decodePayload(code) != null) {
                if (inviteOnly) {
                    reject("Это код контакта (dppc2.…), а нужен код приглашения в семью dpp://invite/…")
                    return
                }
                showCode(KIND_CONTACT, code, describeContact(code))
                return
            }
        }
        reject(
            if (inviteOnly) {
                "Это не приглашение в семью — нужен код dpp://invite/… из формы «Войти в семью»"
            } else {
                "Это не приглашение (dpp://invite/…) и не код контакта (dppc2.…) — наведите камеру ещё раз"
            }
        )
    }

    private fun reject(message: String) {
        accepted = null
        acceptedKind = KIND_CONTACT
        resultView.text = ""
        analyzer?.paused = false
        status.text = message
    }

    private fun showCode(kind: String, code: String, summary: String) {
        accepted = code
        acceptedKind = kind
        analyzer?.paused = true
        resultView.text = summary
        status.text = if (kind == KIND_INVITE) "Приглашение в семью распознано" else "Код распознан"
    }

    private fun resumeScanning() {
        accepted = null
        acceptedKind = KIND_CONTACT
        resultView.text = ""
        input.setText("")
        analyzer?.paused = false
        status.text = initialStatus()
    }

    private fun finishWithResult() {
        val code = accepted
        if (code != null) {
            setResult(
                RESULT_OK,
                Intent()
                    .putExtra(EXTRA_CODE, code)
                    .putExtra(EXTRA_KIND, acceptedKind)
            )
        } else {
            setResult(RESULT_CANCELED)
        }
        finish()
    }

    /** Разбор приглашения dpp://invite/<base64url(json)>[.network_key]; null — код не приглашение. */
    private fun parseInvite(code: String): InviteInfo? {
        if (!code.startsWith(INVITE_PREFIX)) return null
        var core = code
        val dot = code.lastIndexOf('.')
        if (dot > 0) {
            val left = code.substring(0, dot)
            val tail = code.substring(dot + 1)
            if (tail.length >= NETWORK_KEY_MIN && !left.contains('.')) core = left
        }
        val payload = core.removePrefix(INVITE_PREFIX)
        if (payload.isEmpty()) return null
        val bytes = decodeBase64Url(payload) ?: return null
        val obj = try {
            JSONObject(String(bytes, Charsets.UTF_8))
        } catch (_: Throwable) {
            return null
        }
        if (obj.optString("network_id").isEmpty() || obj.optString("invite_secret").isEmpty() ||
            obj.optString("url").isEmpty()
        ) {
            return null
        }
        return InviteInfo(
            name = obj.optString("network_name"),
            url = obj.optString("url"),
            expiresAt = obj.optLong("expires_at", 0L),
        )
    }

    private fun decodeBase64Url(payload: String): ByteArray? =
        try {
            Base64.decode(payload, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
        } catch (_: IllegalArgumentException) {
            try {
                java.util.Base64.getUrlDecoder().decode(payload)
            } catch (_: IllegalArgumentException) {
                null
            }
        }

    private fun describeInvite(info: InviteInfo): String {
        val until = SimpleDateFormat("dd.MM.yyyy HH:mm", Locale.getDefault()).format(Date(info.expiresAt * 1000L))
        return buildString {
            append("Приглашение в семью «").append(info.name.ifEmpty { "без названия" }).append("»\n")
            append("Адрес узла: ").append(info.url).append("\n")
            append("Действует до: ").append(until)
        }
    }

    private fun decodePayload(code: String): String? {
        if (!code.startsWith(PREFIX)) return null
        val bytes = try {
            Base64.decode(code.removePrefix(PREFIX), Base64.DEFAULT)
        } catch (_: IllegalArgumentException) {
            return null
        }
        val text = String(bytes, Charsets.UTF_8)
        val obj = try {
            JSONObject(text)
        } catch (_: Throwable) {
            return null
        }
        val addresses = obj.optJSONArray("addresses")
        if (obj.optString("public_key").isEmpty() || obj.optString("secret").isEmpty() ||
            addresses == null || addresses.length() == 0
        ) {
            return null
        }
        return text
    }

    private fun describeContact(code: String): String {
        val payload = decodePayload(code) ?: return code
        val obj = JSONObject(payload)
        val addresses = obj.optJSONArray("addresses")
        val list = (0 until (addresses?.length() ?: 0)).mapNotNull { addresses?.optString(it) }
        return buildString {
            append("Код: ").append(code).append("\n")
            append("Адреса семьи: ").append(if (list.isEmpty()) "—" else list.joinToString(", ")).append("\n")
            append("Ключ контактов: ").append(obj.optString("public_key").take(24)).append("…")
        }
    }

    private class QrAnalyzer(private val onFound: (String) -> Unit) : ImageAnalysis.Analyzer {
        private val reader = MultiFormatReader().apply {
            setHints(
                mapOf(
                    DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
                    DecodeHintType.TRY_HARDER to true,
                )
            )
        }

        @Volatile
        var paused: Boolean = false

        override fun analyze(image: ImageProxy) {
            try {
                if (paused) return
                val plane = image.planes[0]
                val buffer = plane.buffer
                val data = ByteArray(buffer.remaining())
                buffer.get(data)
                val source = PlanarYUVLuminanceSource(
                    data, plane.rowStride, image.height, 0, 0, image.width, image.height, false
                )
                val bitmap = BinaryBitmap(HybridBinarizer(source))
                val result = try {
                    reader.decodeWithState(bitmap)
                } catch (_: ReaderException) {
                    null
                } finally {
                    reader.reset()
                }
                if (result != null) {
                    paused = true
                    onFound(result.text)
                }
            } catch (_: Throwable) {
            } finally {
                image.close()
            }
        }
    }

    companion object {
        const val EXTRA_CODE = "code"
        const val EXTRA_KIND = "kind"
        const val EXTRA_MODE = "mode"
        const val KIND_CONTACT = "contact"
        const val KIND_INVITE = "invite"
        const val MODE_INVITE = "invite"
        const val INVITE_PREFIX = "dpp://invite/"
        private const val PREFIX = "dppc2."
        private const val NETWORK_KEY_MIN = 16
        private const val REQ_CAMERA = 41
        private const val STATE_INPUT = "qr_input"
        private const val STATE_ACCEPTED = "qr_accepted"
        private const val STATE_STATUS = "qr_status"
        private const val MAX_SAVED_INPUT = 8192
    }
}
