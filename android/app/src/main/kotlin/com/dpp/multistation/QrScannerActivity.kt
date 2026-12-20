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
import java.util.concurrent.Executors

/** Сканер QR-кода (этап E): камера + разбор кода dppc2.…, ручной ввод и вставка из буфера. */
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

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        registry.handleLifecycleEvent(Lifecycle.Event.ON_CREATE)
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
            text = "Наведите камеру на QR-код"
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
            hint = "dppc2.…"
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
        val code = extractCode(raw)
        if (code == null) {
            status.text = "Это не код dppc2.… — наведите камеру ещё раз"
            analyzer?.paused = false
            return
        }
        showCode(code)
    }

    private fun acceptManual() {
        val code = extractCode(input.text.toString())
        if (code == null) {
            status.text = "Неверный код: нужен код вида dppc2.… из контактов"
            return
        }
        showCode(code)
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

    private fun showCode(code: String) {
        accepted = code
        analyzer?.paused = true
        resultView.text = describe(code)
        status.text = "Код распознан"
    }

    private fun resumeScanning() {
        accepted = null
        resultView.text = ""
        input.setText("")
        analyzer?.paused = false
        status.text = "Наведите камеру на QR-код"
    }

    private fun finishWithResult() {
        val code = accepted
        if (code != null) {
            setResult(RESULT_OK, Intent().putExtra(EXTRA_CODE, code))
        } else {
            setResult(RESULT_CANCELED)
        }
        finish()
    }

    private fun extractCode(raw: String): String? {
        val s = raw.trim()
        val start = s.indexOf(PREFIX)
        if (start < 0) return null
        val code = s.substring(start).takeWhile { !it.isWhitespace() }
        return if (decodePayload(code) != null) code else null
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

    private fun describe(code: String): String {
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
        private const val PREFIX = "dppc2."
        private const val REQ_CAMERA = 41
    }
}
