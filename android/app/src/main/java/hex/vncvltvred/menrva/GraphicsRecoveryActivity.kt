package hex.vncvltvred.menrva

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.View
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.TextView

/**
 * A software-rendered settings screen reachable independently of the canvas.
 * Never instantiate either painting model or open an artwork in this activity.
 */
class GraphicsRecoveryActivity : Activity() {
    private lateinit var modes: RadioGroup
    private lateinit var defer: CheckBox
    private lateinit var compatible: CheckBox
    private val choices = mutableMapOf<Int, RecoveryBackend>()

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val stored = GraphicsRecovery.read(this)
        val initial = if (savedInstanceState == null) stored else RecoveryConfig.decode(
            savedInstanceState.getString("backend"), savedInstanceState.getBoolean("defer"),
            savedInstanceState.getBoolean("conservative-compute"),
        )
        val body = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(24), dp(24), dp(24))
        }
        val scroll = ScrollView(this).apply { addView(body) }
        fun paragraph(text: String, size: Float = 16f): TextView = TextView(this).apply {
            this.text = text
            textSize = size
            setPadding(0, dp(8), 0, dp(8))
        }
        body.addView(paragraph(getString(R.string.app_name) + " · " + tr("Graphics Recovery"), 24f))
        body.addView(paragraph(tr("If the app closes while starting, try OpenGL ES and defer GPU warm-up. These controls do not erase artwork or change the currently running canvas.")))
        modes = RadioGroup(this).apply { orientation = RadioGroup.VERTICAL }
        listOf(
            RecoveryBackend.AUTOMATIC to tr("Automatic (existing driver selection)"),
            RecoveryBackend.OPEN_GL to tr("OpenGL ES only"),
            RecoveryBackend.VULKAN to tr("Vulkan only"),
        ).forEach { (backend, title) ->
            val row = RadioButton(this).apply {
                id = View.generateViewId()
                text = title
                minHeight = dp(48)
            }
            choices[row.id] = backend
            modes.addView(row)
            if (backend == initial.backend) modes.check(row.id)
        }
        body.addView(modes)
        defer = CheckBox(this).apply {
            text = tr("Defer GPU warm-up until a graphics operation needs it")
            minHeight = dp(48)
            isChecked = initial.deferWarmup
        }
        body.addView(defer)
        compatible = CheckBox(this).apply {
            text = tr("GPU compatibility profile (conservative rendering)")
            minHeight = dp(48)
            isChecked = initial.conservativeCompute
        }
        body.addView(compatible)
        body.addView(paragraph(tr("Still GPU-rendered. Uses simpler graphics paths to avoid some driver failures; some features or performance may be reduced. The graphics backend and warm-up choices stay independent. Enabling this setting does not change saved artwork.")))
        val suggestion = paragraph(tr("This graphics profile has recorded repeated driver crashes on the current system. Consider the GPU compatibility profile; it will not be enabled unless you select it."))
        fun refreshSuggestion() {
            val backend = choices[modes.checkedRadioButtonId]
            suggestion.visibility = if (!compatible.isChecked && backend != null &&
                GraphicsRecovery.recommendCompatibility(this, backend)
            ) View.VISIBLE else View.GONE
        }
        body.addView(suggestion)
        modes.setOnCheckedChangeListener { _, _ -> refreshSuggestion() }
        compatible.setOnCheckedChangeListener { _, _ -> refreshSuggestion() }
        refreshSuggestion()
        val status = paragraph(tr("Changes take effect on the next fresh app process. Save any open work before restarting."))
        body.addView(Button(this).apply {
            text = tr("Save recovery settings")
            setOnClickListener {
                val selected = choices[modes.checkedRadioButtonId] ?: return@setOnClickListener
                val saved = runCatching {
                    GraphicsRecovery.save(this@GraphicsRecoveryActivity, RecoveryConfig(selected, defer.isChecked, compatible.isChecked))
                }.getOrDefault(false)
                status.text = if (saved) {
                    tr("Saved. Close the app, then force stop it from App info and reopen the normal app. Do not clear storage.")
                } else {
                    tr("Recovery settings could not be saved. Try again before restarting.")
                }
            }
        })
        body.addView(status)
        body.addView(Button(this).apply {
            text = tr("Open app info")
            setOnClickListener {
                runCatching {
                    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
                }.onFailure {
                    status.text = tr("Open Android Settings, Apps, then App info manually. Do not clear storage.")
                }
            }
        })
        body.addView(paragraph(tr("If both drivers fail when an artwork is opened, a driver update or a device-specific rendering fix may still be required.")))
        setContentView(scroll)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putString("backend", choices[modes.checkedRadioButtonId]?.key)
        outState.putBoolean("defer", defer.isChecked)
        outState.putBoolean("conservative-compute", compatible.isChecked)
        super.onSaveInstanceState(outState)
    }
}
