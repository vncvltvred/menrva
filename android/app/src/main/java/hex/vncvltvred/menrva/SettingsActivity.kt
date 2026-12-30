package hex.vncvltvred.menrva

import android.content.Context
import android.os.Build
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.appcompat.app.AppCompatActivity
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.TextButton
import androidx.compose.material3.Switch as MaterialSwitch
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.core.view.WindowCompat
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import hex.vncvltvred.menrva.canvas.CanvasViewModel
import hex.vncvltvred.menrva.canvas.keptPlugins
import hex.vncvltvred.menrva.canvas.wideColorByDefault
import hex.vncvltvred.menrva.core.languageChoices
import hex.vncvltvred.menrva.core.languageChosen
import hex.vncvltvred.menrva.ui.MenuPlace
import hex.vncvltvred.menrva.ui.Pc
import hex.vncvltvred.menrva.ui.Switch
import hex.vncvltvred.menrva.ui.fittedInterfaceSize
import hex.vncvltvred.menrva.ui.kineticVerticalScroll
import hex.vncvltvred.menrva.ui.rememberScrollEdges
import hex.vncvltvred.menrva.ui.rememberScrollFling

/**
 * The app's own settings, apart from the canvas: what Android's page for the app links to as its
 * settings, and Help's Advanced settings opens (Mini's by that link). The canvas reads them again
 * when it comes back. An AppCompat activity, for its Language row ([AppLanguage]): picking a
 * language makes it again in that one.
 */
class SettingsActivity : AppCompatActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val prefs = getSharedPreferences("interface", Context.MODE_PRIVATE)
        val plugins = keptPlugins(this, prefs)
        Pc.accentGiven = Pc.accentOf(plugins)
        setContent {
            val context = LocalContext.current
            val dark = isSystemInDarkTheme()
            val pluginAccent = Pc.accentGiven
            val dynamic = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && pluginAccent == null) {
                try {
                    if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
                } catch (_: android.content.res.Resources.NotFoundException) {
                    null
                }
            } else null
            val appearance = SettingsAppearance.select(dynamic, pluginAccent)
            SideEffect {
                // This activity owns its own bars. The older and explicit-plugin
                // appearance stays dark, just as before.
                val lightBars = appearance.scheme != null && !dark
                val bars = WindowCompat.getInsetsController(window, window.decorView)
                bars.isAppearanceLightStatusBars = lightBars
                bars.isAppearanceLightNavigationBars = lightBars
            }
            val size = fittedInterfaceSize(plugins)
            val density = LocalDensity.current
            // left to right in every language, as the app is
            CompositionLocalProvider(
                LocalDensity provides Density(density.density * size, density.fontScale),
                androidx.compose.ui.platform.LocalLayoutDirection provides androidx.compose.ui.unit.LayoutDirection.Ltr,
            ) {
                CompositionLocalProvider(LocalSettingsAppearance provides appearance) {
                    val scheme = appearance.scheme
                    if (scheme == null) {
                        SettingsScreen(prefs) { finish() }
                    } else {
                        MaterialTheme(colorScheme = scheme) {
                            SettingsScreen(prefs) { finish() }
                        }
                    }
                }
            }
        }
    }
}

/** A row of the page. */
private sealed class Setting

/** A switch: its key in the preferences, its name, what it does, and where it starts. */
private class Toggle(val key: String, val label: String, val detail: String, val default: Boolean) : Setting()

/** A slider from [min] to [max]. */
private class Amount(val key: String, val detail: String, val min: Float, val max: Float, val default: Float) : Setting()

/** One of [options] (kept by its index). */
private class Choice(val key: String, val label: String, val options: List<String>, val default: Int) : Setting()

/** The app's language: System, or one picked for the app alone ([AppLanguage]). */
private object Language : Setting()

/** The groups of rows, each with its heading (none for "") */
private val Groups: List<Pair<String, List<Setting>>> get() = listOf(
    // the app's language first, as a system's own page for an app puts it
    "" to listOf(Language),
    "" to listOf(
        Toggle(CanvasViewModel.ORIENTATION_MEMORY, tr("Canvas Orientation Memory"), tr("An artwork opens zoomed and turned as it was left."), true),
        Toggle(CanvasViewModel.FIT_INSIDE, tr("Fit Canvas Inside Interface"), tr("A fitted canvas keeps clear of the top bar and the sidebar."), false),
    ),
    "" to listOf(
        Toggle(CanvasViewModel.NO_TIME_LAPSE, tr("Disable Time-lapse"), tr("New artworks don't record their time-lapse."), false),
        Toggle(CanvasViewModel.SIMPLIFIED_UNDOS, tr("Simplified Undos"), tr("Strokes made in an adjustment undo together once it is left."), true),
        Toggle(CanvasViewModel.KEEP_OFF_CANVAS, tr("Keep Paint Moved Off Canvas"), tr("Paint moved past the canvas's edge stays with its layer, to bring back later. Off, it is cut off."), false),
    ),
    tr("Maximum Speed Distance") to listOf(
        Amount(CanvasViewModel.SPEED_DISTANCE, tr("How far the pen moves before a brush's speed dynamics count it as fast."), 0.25f, 1f, 1f),
    ),
    tr("Drag and Drop export") to listOf(
        Choice(CanvasViewModel.DRAG_FORMAT, tr("Preferred file format"), CanvasViewModel.DRAG_FORMATS.map(::brandFormatLabel), 0),
        Choice(CanvasViewModel.DRAG_IMAGE_FORMAT, tr("Preferred image format"), CanvasViewModel.DRAG_IMAGE_FORMATS, 0),
    ),
    tr("Accessibility") to listOf(
        Toggle(CanvasViewModel.SINGLE_TOUCH_COMPANION, tr("Single Touch Gestures Companion"), tr("A floating bar of undo, redo, zoom, move and fit for one finger."), false),
        Toggle(CanvasViewModel.COLOR_NAMES, tr("Color Description Notifications"), tr("A message names the colour once it stops changing."), false),
        Toggle(CanvasViewModel.FEEDBACK_SOUNDS, tr("Feedback Sounds"), tr("Undo, redo, tools and panels click as they are used."), false),
        Toggle(
            CanvasViewModel.TAP_ASSISTANCE, tr("Tap Assistance - Initial Touch Location Support"),
            tr("A tap lands where the finger first touched, even if it drifts before lifting."), false,
        ),
    ),
    tr("Display") to listOf(
        Toggle(
            CanvasViewModel.WIDE_COLOR, tr("Wide Color"),
            tr("Display P3 canvases show their brightest colors. Turn off if the bars blur or colors look dull on this screen."),
            wideColorByDefault(),
        ),
    ),
)

@Composable
private fun SettingsScreen(prefs: android.content.SharedPreferences, onDone: () -> Unit) {
    val appearance = LocalSettingsAppearance.current
    var licences by remember { mutableStateOf(false) }
    if (licences) return Licences { licences = false }
    Box(Modifier.fillMaxSize().background(appearance.background).safeDrawingPadding(), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 640.dp).fillMaxWidth().kineticVerticalScroll(rememberScrollState()).padding(24.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(APP_BRAND, color = appearance.ink, fontSize = 30.sp, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
                if (appearance.scheme != null) {
                    TextButton(onClick = onDone) {
                        Text(tr("Done"), color = appearance.accent, fontSize = 17.sp)
                    }
                } else {
                    Text(tr("Done"), color = appearance.accent, fontSize = 17.sp, modifier = Modifier.clickable(onClick = onDone).padding(8.dp))
                }
            }
            for ((heading, rows) in Groups) {
                Text(heading.uppercase(), color = appearance.dim, fontSize = 13.sp, modifier = Modifier.padding(start = 16.dp, top = 24.dp, bottom = 6.dp))
                Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(appearance.group)) {
                    rows.forEachIndexed { i, s ->
                        if (i > 0) Box(Modifier.padding(start = 16.dp).fillMaxWidth().height(1.dp).background(appearance.line))
                        when (s) {
                            is Toggle -> ToggleRow(prefs, s)
                            is Amount -> AmountRow(prefs, s)
                            is Choice -> ChoiceRow(prefs, s)
                            Language -> LanguageRow()
                        }
                    }
                }
            }
            // the licences of what the app is made with; and the app's log to share, with no canvas
            // to open for Help's (an artwork that closes the app as it opens, say)
            val context = androidx.compose.ui.platform.LocalContext.current
            val scope = androidx.compose.runtime.rememberCoroutineScope()
            Column(Modifier.padding(top = 24.dp).fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(appearance.group)) {
                Row(Modifier.fillMaxWidth().clickable { licences = true }.padding(horizontal = 16.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(tr("Licenses"), color = appearance.ink, fontSize = 17.sp, modifier = Modifier.weight(1f))
                    Text("›", color = appearance.dim, fontSize = 20.sp)
                }
                Box(Modifier.padding(start = 16.dp).fillMaxWidth().height(1.dp).background(appearance.line))
                Row(
                    Modifier.fillMaxWidth().clickable {
                        hex.vncvltvred.menrva.ui.shareLog(context, scope) {
                            android.widget.Toast.makeText(context, hex.vncvltvred.menrva.ui.LOG_NOT_READY, android.widget.Toast.LENGTH_LONG).show()
                        }
                    }.padding(horizontal = 16.dp, vertical = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(tr("Share Log"), color = appearance.accent, fontSize = 17.sp)
                }
            }
        }
    }
}

@Composable
private fun ToggleRow(prefs: android.content.SharedPreferences, s: Toggle) {
    val appearance = LocalSettingsAppearance.current
    var on by remember { mutableStateOf(prefs.getBoolean(s.key, s.default)) }
    val changed: (Boolean) -> Unit = {
        on = it
        prefs.edit().putBoolean(s.key, it).apply()
    }
    // The row owns the only action; the Material switch is its visible state.
    val interaction = if (appearance.scheme == null) {
        Modifier.clickable { changed(!on) }
    } else {
        Modifier.toggleable(value = on, role = Role.Switch, onValueChange = changed)
    }
    Row(
        Modifier.fillMaxWidth().then(interaction).padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(s.label, color = appearance.ink, fontSize = 17.sp)
            Text(s.detail, color = appearance.dim, fontSize = 13.sp)
        }
        if (appearance.scheme == null) {
            Switch(on, enabled = true)
        } else {
            MaterialSwitch(checked = on, onCheckedChange = null)
        }
    }
}

@Composable
private fun AmountRow(prefs: android.content.SharedPreferences, s: Amount) {
    val appearance = LocalSettingsAppearance.current
    var value by remember { mutableFloatStateOf(prefs.getFloat(s.key, s.default)) }
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp)) {
        if (appearance.scheme != null) {
            MaterialSettingsSlider(
                value = value,
                range = s.min..s.max,
                description = s.detail,
                onValueChange = { value = it },
                onValueChangeFinished = { prefs.edit().putFloat(s.key, value).apply() },
            )
        } else {
            // a thin track and a round knob; dragged anywhere along it
            val thumb = 14.dp
            Canvas(
                Modifier.fillMaxWidth().height(44.dp).pointerInput(s) {
                    val r = thumb.toPx()
                    fun at(x: Float) = s.min + ((x - r) / (size.width - 2 * r)).coerceIn(0f, 1f) * (s.max - s.min)
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        value = at(down.position.x)
                        drag(down.id) {
                            value = at(it.position.x)
                            it.consume()
                        }
                        prefs.edit().putFloat(s.key, value).apply()
                    }
                },
            ) {
                val r = thumb.toPx()
                val y = size.height / 2
                val x = r + (size.width - 2 * r) * (value - s.min) / (s.max - s.min)
                drawLine(appearance.controlTrack, Offset(r, y), Offset(size.width - r, y), 4.dp.toPx(), StrokeCap.Round)
                drawLine(appearance.accent, Offset(r, y), Offset(x, y), 4.dp.toPx(), StrokeCap.Round)
                drawCircle(appearance.ink, r, Offset(x, y))
            }
        }
        Text(s.detail, color = appearance.dim, fontSize = 13.sp, modifier = Modifier.padding(bottom = 4.dp))
    }
}

/** Native continuous slider: Material owns touch, keys and accessibility progress actions. */
@Composable
internal fun MaterialSettingsSlider(
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    description: String,
    onValueChange: (Float) -> Unit,
    onValueChangeFinished: () -> Unit,
) {
    val appearance = LocalSettingsAppearance.current
    Slider(
        value = value,
        onValueChange = onValueChange,
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = description },
        valueRange = range,
        onValueChangeFinished = onValueChangeFinished,
        colors = SliderDefaults.colors(
            thumbColor = appearance.accent,
            activeTrackColor = appearance.accent,
            inactiveTrackColor = appearance.controlTrack,
        ),
    )
}

@Composable
private fun ChoiceRow(prefs: android.content.SharedPreferences, s: Choice) {
    var chosen by remember { mutableStateOf(prefs.getInt(s.key, s.default).coerceIn(s.options.indices)) }
    PickRow(s.label, s.options, chosen) { i ->
        chosen = i
        prefs.edit().putInt(s.key, i).apply()
    }
}

/**
 * Language: System, then each language the app is in, named in itself. A pick shows at once (the
 * page is made again in it) and is the app's from then on, as Android's own setting for the app.
 */
@Composable
private fun LanguageRow() {
    val context = androidx.compose.ui.platform.LocalContext.current
    val choices = remember { languageChoices() }
    val options = remember(choices) { listOf(tr("System")) + choices.map { it.name } }
    var chosen by remember { mutableStateOf(languageChosen(pickedLanguage(context))?.toInt()?.plus(1) ?: 0) }
    PickRow(tr("Language"), options, chosen) { i ->
        if (i == chosen) return@PickRow
        chosen = i
        AppLanguage.pick(context, choices.getOrNull(i - 1)?.tag)
    }
}

/** A row naming a choice, its option [chosen] of [options] beside it, which opens a menu of them under it. */
@Composable
internal fun PickRow(label: String, options: List<String>, chosen: Int, onPick: (Int) -> Unit) {
    val appearance = LocalSettingsAppearance.current
    var open by remember { mutableStateOf(false) }
    val interaction = if (appearance.scheme == null) {
        Modifier.clickable { open = true }
    } else {
        Modifier.clickable(role = Role.Button) { open = true }
    }
    Row(Modifier.fillMaxWidth().then(interaction).padding(horizontal = 16.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(label, color = appearance.ink, fontSize = 17.sp, modifier = Modifier.weight(1f))
        // the menu opens under the value
        Box {
            Text(options.getOrElse(chosen) { "" }, color = appearance.dim, fontSize = 17.sp)
            if (open && appearance.scheme != null) {
                MaterialSettingsChoiceMenu(options, chosen, onDismiss = { open = false }) { i ->
                    open = false
                    onPick(i)
                }
            } else if (open) {
                val position = remember { MenuPlace { anchor, size -> IntOffset(anchor.right - size.width, anchor.bottom) } }
                // a long menu (the languages) opens scrolled to the chosen option, two rows above it in sight
                val scrolled = with(LocalDensity.current) { (48.dp * (chosen - 2).coerceAtLeast(0)).roundToPx() }
                Popup(position, onDismissRequest = { open = false }, properties = PopupProperties(focusable = true)) {
                    Surface(color = appearance.group, shape = RoundedCornerShape(4.dp), shadowElevation = 3.dp) {
                        Column(Modifier.widthIn(min = 112.dp, max = 280.dp).heightIn(max = 320.dp)
                            .kineticVerticalScroll(rememberScrollState(scrolled)).padding(vertical = 8.dp)) {
                            options.forEachIndexed { i, name ->
                                DropdownMenuItem(
                                    text = { Text(name, color = if (i == chosen) appearance.accent else appearance.ink, fontSize = 17.sp) },
                                    onClick = {
                                        open = false
                                        onPick(i)
                                    },
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

/**
 * Material's popup owns positioning, focus and dismissal. A selected radio indicator describes
 * the current choice; the menu item, rather than its indicator, owns the only selection action.
 */
@Composable
internal fun MaterialSettingsChoiceMenu(options: List<String>, chosen: Int, onDismiss: () -> Unit, onPick: (Int) -> Unit) {
    val appearance = LocalSettingsAppearance.current
    val scrolled = with(LocalDensity.current) { (48.dp * (chosen - 2).coerceAtLeast(0)).roundToPx() }
    DropdownMenu(
        expanded = true,
        onDismissRequest = onDismiss,
        modifier = Modifier.widthIn(min = 112.dp, max = 280.dp).heightIn(max = 320.dp),
        scrollState = rememberScrollState(scrolled),
        containerColor = appearance.group,
    ) {
        options.forEachIndexed { i, name ->
            DropdownMenuItem(
                text = { Text(name, color = if (i == chosen) appearance.accent else appearance.ink, fontSize = 17.sp) },
                onClick = { onPick(i) },
                leadingIcon = { RadioButton(selected = i == chosen, onClick = null) },
                modifier = Modifier.semantics {
                    role = Role.RadioButton
                    selected = i == chosen
                },
            )
        }
    }
}

/**
 * The licences of what the app is made with: the interface font's and icons', then the third-party
 * software's (assets/licenses.txt, written by tools/licenses.py), a paragraph a row.
 */
@Composable
private fun Licences(onBack: () -> Unit) {
    val appearance = LocalSettingsAppearance.current
    val context = androidx.compose.ui.platform.LocalContext.current
    val paragraphs = remember {
        fun asset(name: String) = runCatching { context.assets.open(name).bufferedReader().use { it.readText() } }.getOrDefault("")
        val gap = "\n\n"
        val text = tr("The interface font is Inter, by The Inter Project Authors, under the SIL Open Font License 1.1.") + gap +
            asset("fonts/Inter-OFL.txt").trim() + gap +
            "The app keeps Lucide icons (lucide.dev), by Lucide Icons and Contributors, under the ISC License." + gap +
            asset("icons/LICENSE-lucide.txt").trim() + gap + asset("licenses.txt")
        text.split(gap).map { it.trimEnd() }.filter { it.isNotBlank() }
    }
    androidx.activity.compose.BackHandler(onBack = onBack)
    Box(Modifier.fillMaxSize().background(appearance.background).safeDrawingPadding(), contentAlignment = Alignment.TopCenter) {
        androidx.compose.foundation.lazy.LazyColumn(
            Modifier.widthIn(max = 640.dp).fillMaxWidth().padding(horizontal = 24.dp),
            flingBehavior = rememberScrollFling(),
            overscrollEffect = rememberScrollEdges(),
        ) {
            item {
                Text(tr("‹ Settings"), color = appearance.accent, fontSize = 17.sp, modifier = Modifier.padding(top = 24.dp).clickable(onClick = onBack).padding(vertical = 8.dp))
                Text(tr("Licenses"), color = appearance.ink, fontSize = 30.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(top = 8.dp, bottom = 16.dp))
            }
            items(paragraphs.size) { i -> Text(paragraphs[i], color = appearance.dim, fontSize = 13.sp, modifier = Modifier.padding(bottom = 12.dp)) }
        }
    }
}
