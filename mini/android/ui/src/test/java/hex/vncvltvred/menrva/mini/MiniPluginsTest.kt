package hex.vncvltvred.menrva.mini

import java.io.File
import hex.vncvltvred.menrva.canvas.partWords
import hex.vncvltvred.menrva.canvas.reachWords
import android.content.SharedPreferences
import hex.vncvltvred.menrva.canvas.Once
import hex.vncvltvred.menrva.canvas.PluginBrowse
import hex.vncvltvred.menrva.canvas.readKeptValues
import hex.vncvltvred.menrva.core.CanvasSessionInterface
import hex.vncvltvred.menrva.core.NoHandle
import hex.vncvltvred.menrva.core.PluginInfo
import hex.vncvltvred.menrva.core.PluginBrushControl
import hex.vncvltvred.menrva.core.PluginOffer
import hex.vncvltvred.menrva.core.Adjustment
import hex.vncvltvred.menrva.core.PluginAction
import hex.vncvltvred.menrva.core.PluginKind
import hex.vncvltvred.menrva.core.PluginBadge
import hex.vncvltvred.menrva.core.BadgeLine
import hex.vncvltvred.menrva.core.PluginLayerFilter
import hex.vncvltvred.menrva.core.PluginColour
import hex.vncvltvred.menrva.core.PluginFeature
import hex.vncvltvred.menrva.core.PluginControl
import hex.vncvltvred.menrva.core.PluginRegistryInterface
import hex.vncvltvred.menrva.core.PluginSlider
import hex.vncvltvred.menrva.core.PluginSwitch
import hex.vncvltvred.menrva.core.PluginPlace
import hex.vncvltvred.menrva.core.ArtworkStore
import hex.vncvltvred.menrva.core.FolderBroughtIn
import hex.vncvltvred.menrva.core.PluginFit
import hex.vncvltvred.menrva.core.PluginInterface
import hex.vncvltvred.menrva.core.PluginReach
import hex.vncvltvred.menrva.core.PluginSource
import hex.vncvltvred.menrva.core.Plugins
import hex.vncvltvred.menrva.core.SafeModeOffer
import hex.vncvltvred.menrva.core.NoticeKind
import hex.vncvltvred.menrva.core.PanelRow
import hex.vncvltvred.menrva.core.PluginChoice
import hex.vncvltvred.menrva.core.PluginMenuPlace
import hex.vncvltvred.menrva.core.PluginExport
import hex.vncvltvred.menrva.core.PluginTexture
import hex.vncvltvred.menrva.core.LayerInfo
import hex.vncvltvred.menrva.core.LayerOption
import hex.vncvltvred.menrva.core.LayerOptionRow
import hex.vncvltvred.menrva.core.LayerType
import hex.vncvltvred.menrva.core.ThumbnailImage
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.Color
import hex.vncvltvred.menrva.ui.layerLabelColour
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.roundToInt
import java.lang.reflect.Proxy

/** Mini's side of the one plugin store: the list, on and off kept for the Full interface, the canvas going by it, refused files logged. */
class MiniPluginsTest {
    /** The interface settings, in memory. */
    private class Prefs : SharedPreferences {
        val values = linkedMapOf<String, Any?>()
        override fun getAll(): Map<String, *> = values
        override fun getString(key: String, defValue: String?) = values[key] as? String ?: defValue
        override fun getStringSet(key: String, defValues: Set<String>?) = defValues
        override fun getInt(key: String, defValue: Int) = values[key] as? Int ?: defValue
        override fun getLong(key: String, defValue: Long) = values[key] as? Long ?: defValue
        override fun getFloat(key: String, defValue: Float) = values[key] as? Float ?: defValue
        override fun getBoolean(key: String, defValue: Boolean) = values[key] as? Boolean ?: defValue
        override fun contains(key: String) = key in values
        override fun registerOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
        override fun unregisterOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
        override fun edit(): SharedPreferences.Editor = object : SharedPreferences.Editor {
            override fun putString(key: String, value: String?) = also { values[key] = value }
            override fun putStringSet(key: String, values: Set<String>?) = this
            override fun putInt(key: String, value: Int) = also { values[key] = value }
            override fun putLong(key: String, value: Long) = also { values[key] = value }
            override fun putFloat(key: String, value: Float) = also { values[key] = value }
            override fun putBoolean(key: String, value: Boolean) = also { values[key] = value }
            override fun remove(key: String) = also { values.remove(key) }
            override fun clear() = also { values.clear() }
            override fun commit() = true
            override fun apply() = Unit
        }
    }

    private fun info(id: String, on: Boolean = false) = PluginInfo(
        id = id, name = id, description = "", source = PluginSource.FILE, holds = emptyList(), version = "1.0.0",
        publisher = "", experimental = false, on = on, onKey = "$id.on", problem = null, controls = emptyList(),
        brushControls = emptyList(), actions = emptyList(), kinds = emptyList(), layerKinds = emptyList(),
        permissions = emptyList(), features = emptyList(), top = emptyList(), api = 0u,
    )

    /** A store with [cards], keeping what it was told. */
    private open class Store(var cards: List<PluginInfo>) : Plugins(NoHandle) {
        val kept = mutableListOf<Pair<String, String>>()
        var refuses: String? = null
        override fun plugins() = cards
        override fun restricted() = true
        override fun safeModeOffer(): SafeModeOffer? = null
        override fun setOn(id: String, on: Boolean): Boolean {
            cards = cards.map { if (it.id == id) it.copy(on = on) else it }
            return true
        }
        override fun readKept(key: String, value: String) {
            kept += key to value
            cards = cards.map { if (it.onKey == key) it.copy(on = value == "true") else it }
        }
        override fun inspect(bytes: ByteArray) = PluginOffer(name = "Thing", message = "It can change brushes.", refused = refuses)
        override fun reach(id: String, here: PluginInterface, lacksHooks: List<String>, lacksPlaces: List<PluginPlace>, lacksParts: List<String>) =
            PluginFit(PluginReach.NOTHING, listOf("floating_panels", "pen"), emptyList())
        var interfaceSaid: PluginInterface? = null
        override fun setInterface(showing: PluginInterface) {
            interfaceSaid = showing
        }
        var bringIns = 0
        override fun galleryOpened(store: ArtworkStore): FolderBroughtIn {
            bringIns++
            return FolderBroughtIn(added = 1u, updated = 0u, copies = 0u, notice = null)
        }
        val videos = mutableListOf<Pair<String, String>>()
        override fun videoExported(path: String, name: String): Boolean {
            videos += path to name
            return true
        }
    }

    @Test
    fun theListIsTheOneStoreBothInterfacesAreGiven() {
        val store = Store(listOf(info("a"), info("b", on = true)))
        val once = Once<Plugins>()
        val full = once.get { store }
        val mini = once.get { error("a second store was made for the other interface") }
        assertSame(full, mini)
        assertEquals(listOf("a", "b"), MiniPlugins(mini, Prefs()) {}.list.map { it.id })
    }

    @Test
    fun aPluginTurnedOnInMiniIsOnInFull() {
        val prefs = Prefs()
        val mini = MiniPlugins(Store(listOf(info("a"))), prefs) {}
        mini.setOn(mini.list.single(), true)
        assertTrue(mini.list.single().on)
        // the Full interface's store, read from the same settings as it starts
        val full = Store(listOf(info("a")))
        readKeptValues(full, prefs.all)
        assertEquals(listOf("a.on" to "true"), full.kept)
        assertTrue(full.plugins().single().on)
    }

    @Test
    fun aSliderStepReadsNeitherThePluginsNorTheStoreAgainButTurningOneOnDoes() {
        val slider = PluginSlider("a.r", "Radius", 0f, 10f, 1f, 2f, 2f, 1f, "", null, emptyList(), true)
        var reads = 0
        val store = object : Store(listOf(info("a").copy(controls = listOf(PluginControl.Slider(slider))), info("b"))) {
            override fun plugins() = cards.also { reads++ }
            // lands on a whole step
            override fun setSlider(key: String, value: Float): Float? = if (key == "a.r") value.roundToInt().toFloat() else null
        }
        val asked = mutableListOf<String>()
        val registry = Proxy.newProxyInstance(PluginRegistryInterface::class.java.classLoader, arrayOf(PluginRegistryInterface::class.java)) { _, m, _ ->
            asked += m.name
            null
        } as PluginRegistryInterface
        val browse = PluginBrowse(registry, CoroutineScope(Dispatchers.Unconfined), tell = {}, offered = {}, installed = {}, keepOff = { true }, io = Dispatchers.Unconfined)
        val kept = mutableListOf<Float>()
        val mini = MiniPlugins(store, Prefs(), keepSlider = { _, _, landed -> kept += landed }) {}
        var canvas = 0
        // as the view model has it
        mini.changed = {
            canvas++
            browse.follow(mini.list, mini.restricted)
        }
        mini.setOn(mini.list.first { it.id == "b" }, true)
        assertTrue("turned on: the store is read again", asked.isNotEmpty())
        reads = 0
        asked.clear()
        canvas = 0
        for (step in 3..9) mini.setSlider(slider, step + 0.2f)
        assertEquals(0, reads)
        assertEquals(emptyList<String>(), asked)
        // its value shows, is kept, and the canvas goes by each
        assertEquals(9f, (mini.list.first { it.id == "a" }.controls.single() as PluginControl.Slider).control.value)
        assertEquals(listOf(3f, 4f, 5f, 6f, 7f, 8f, 9f), kept)
        assertEquals(7, canvas)
        // the view model goes by the same call
        val vm = File("src/main/java/hex/vncvltvred/menrva/mini/MiniViewModel.kt").readText()
        assertTrue(vm.contains("pluginBrowse.follow(plugins.list, plugins.restricted)"))
        mini.setOn(mini.list.first { it.id == "b" }, false)
        assertTrue(reads > 0 && asked.isNotEmpty())
    }

    @Test
    fun theCanvasGoesByThePluginsAndAgainAfterEachChange() {
        val store = Store(listOf(info("brushes")))
        val given = mutableListOf<Any?>()
        val session = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, args ->
            if (m.name == "usePlugins") given += args?.get(0)
            null
        } as CanvasSessionInterface
        val mini = MiniPlugins(store, Prefs()) {}
        mini.changed = { mini.apply(session) }
        mini.apply(session)
        assertEquals(1, given.size)
        assertSame(store, given.single())
        // a brush engine turned on reaches the open canvas at once: its strokes draw through it
        mini.setOn(mini.list.single(), true)
        assertEquals(2, given.size)
        assertSame(store, given.last())
    }

    @Test
    fun aRefusedFileIsLoggedInOneLineAndAnUnreadOneToo() {
        val store = Store(emptyList()).apply { refuses = "This isn't a plugin file." }
        val log = mutableListOf<String>()
        val mini = MiniPlugins(store, Prefs()) { log += it }
        val said = mini.offerFile(byteArrayOf(1, 2, 3), "another app's Share") { why -> refusedLine("another app's Share", "x.zip", 3, byteArrayOf(1, 2, 3), why) }
        assertEquals("This isn't a plugin file.", said)
        assertNull(mini.offer)
        assertEquals(1, log.size)
        assertTrue(log.single(), log.single().contains("another app's Share") && log.single().contains("plugins") && log.single().contains("This isn't a plugin file."))
        assertEquals("This file can't be read.", mini.offerFile(null, "the Plugins page's Import (picker)") { why -> "refused: $why" })
        assertEquals("refused: it can't be read", log.last())
        // one that can come in waits on its question, nothing logged
        store.refuses = null
        assertNull(mini.offerFile(byteArrayOf(1), "the Plugins page's Import (picker)") { error("logged") })
        assertEquals("Thing", mini.offer?.name)
        assertEquals(2, log.size)
    }

    @Test
    fun theCardSaysHowMuchOfAPluginThisInterfaceHasAndWhatItLacks() {
        val mini = MiniPlugins(Store(listOf(info("layout"))), Prefs()) {}
        val fit = mini.reach(mini.list.single())
        assertEquals(PluginReach.NOTHING, fit.reach)
        val miniSide = PluginInterface.POCKET
        assertEquals("Needs the Full interface: floating panels, pen buttons.", reachWords(fit, miniSide))
        assertEquals(
            "Some of it needs the Full interface: keyboard shortcuts.",
            reachWords(PluginFit(PluginReach.PART, listOf("key_shortcut"), emptyList()), miniSide),
        )
        assertEquals("Works in Mini.", reachWords(PluginFit(PluginReach.ALL, emptyList(), emptyList()), miniSide))
        // made for one interface alone, the other's card says so
        val fullOnly = PluginFit(PluginReach.NOTHING, emptyList(), listOf(PluginInterface.FULL))
        assertEquals("Made for the Full interface.", reachWords(fullOnly, miniSide))
        val miniOnly = PluginFit(PluginReach.NOTHING, emptyList(), listOf(PluginInterface.POCKET))
        assertEquals("Made for the Mini interface.", reachWords(miniOnly, PluginInterface.FULL))
        // the Full interface says nothing of a plugin it has all of
        assertNull(reachWords(PluginFit(PluginReach.ALL, emptyList(), listOf(PluginInterface.FULL, PluginInterface.POCKET)), PluginInterface.FULL))
        // a part without words of its own still reads as words
        assertEquals("some new part", partWords("some_new_part"))
        assertEquals(listOf(PluginPlace.PEN), MINI_LACKS_PLACES)
    }

    @Test
    fun adjustmentsShowThePluginsFiltersAndActionsInAGroupOfTheirOwn() {
        val store = object : Store(emptyList()) {
            override fun filters() = listOf(info("blur").copy(name = "Soft Blur"))
            override fun actionsIn(place: PluginPlace) =
                if (place == PluginPlace.ADJUSTMENTS) listOf(PluginAction("tone.flatten", "Flatten Tones", place)) else emptyList()
        }
        assertEquals(
            listOf(AdjustPluginRow.Filter("blur", "Soft Blur"), AdjustPluginRow.Action("tone.flatten", "Flatten Tones")),
            adjustPluginRows(store),
        )
        // none offered, no group
        assertEquals(emptyList<AdjustPluginRow>(), adjustPluginRows(Store(emptyList())))
        // a filter's card: HSB's header and foot, a row for each slider and switch, none for a file
        val slider = PluginControl.Slider(PluginSlider("r", "Radius", 0f, 10f, 1f, 2f, 2f, 1f, "", null, emptyList(), true))
        val switch = PluginControl.Switch(PluginSwitch("w", "Wrap", false, false))
        val hsb = adjustCard(Adjustment.HSB)!!
        assertEquals(hsb.height.value, pluginFilterCard(List(3) { slider }).height.value, 0.01f)
        assertEquals(listOf(GuideSize.RowPitch, AdjustSize.SwitchRow), pluginFilterRows(listOf(slider, switch)))
        assertEquals(hsb.height.value - GuideSize.RowPitch.value * 3, pluginFilterCard(emptyList()).height.value, 0.01f)
        // Mini no longer says it lacks them, and the sheet and its filter card go by them
        assertTrue("filters" !in MINI_LACKS_PARTS && PluginPlace.ADJUSTMENTS !in MINI_LACKS_PLACES)
        val tools = File("src/main/java/hex/vncvltvred/menrva/mini/MiniTools.kt").readText()
        assertTrue(tools.contains("adjustPluginRows(vm.plugins.plugins)") && tools.contains("session.pluginFilterStart(vm.plugins.plugins, id, dir)"))
        val adjust = File("src/main/java/hex/vncvltvred/menrva/mini/MiniAdjust.kt").readText()
        assertTrue(adjust.contains("Adjustment.PLUGIN -> {") && adjust.contains("session.pluginFilterSwitch(s.key, it)"))
    }

    @Test
    fun layersPlusOffersThePluginsKindsAndFilterLayersAndTheirActionsJoinTheLayerMenus() {
        val store = object : Store(emptyList()) {
            override fun layerKinds() = listOf(PluginKind("panel", "Comic Panel", null, emptyList()))
            override fun layerFilters() = listOf(PluginLayerFilter("blur", "Soft Blur", "Blurs"), PluginLayerFilter("ink", "Ink Lines", "Lines"), PluginLayerFilter("glow", "Glow", "Blurs"))
        }
        assertEquals(listOf(NewLayerRow.Plain, NewLayerRow.Kind("panel", "Comic Panel"), NewLayerRow.Filter), newLayerRows(store))
        assertEquals(listOf("Layer", "Comic Panel", "Filter Layer"), newLayerRows(store).map { it.label })
        // the filters a section for each group, in the order they came
        assertEquals(listOf(listOf("blur" to "Soft Blur", "glow" to "Glow"), listOf("ink" to "Ink Lines")), filterLayerSections(store))
        // a kind alone: no Filter Layer; neither: + adds a layer at once
        val kindOnly = object : Store(emptyList()) {
            override fun layerKinds() = listOf(PluginKind("panel", "Comic Panel", null, emptyList()))
        }
        assertEquals(listOf(NewLayerRow.Plain, NewLayerRow.Kind("panel", "Comic Panel")), newLayerRows(kindOnly))
        assertEquals(emptyList<NewLayerRow>(), newLayerRows(Store(emptyList())))
        // Mini no longer says it lacks them, and the sheet goes by them
        assertTrue("layer_kinds" !in MINI_LACKS_PARTS && PluginPlace.LAYER !in MINI_LACKS_PLACES && PluginPlace.LAYERS !in MINI_LACKS_PLACES)
        val layers = File("src/main/java/hex/vncvltvred/menrva/mini/MiniLayers.kt").readText()
        assertTrue(layers.contains("newLayerRows(vm.plugins.plugins)") && layers.contains("session.addPluginLayer(row.key)") && layers.contains("vm.addFilterLayer(id)"))
        assertTrue(layers.contains("pluginMenuItems(vm, PluginPlace.LAYER)") && layers.contains("pluginMenuItems(vm, PluginPlace.LAYERS)"))
    }

    @Test
    fun everyHookTheCoreKnowsReachesMiniOrIsListedAsLacking() {
        val core = File("../../../crates/core/src/plugin_run.rs").readText()
        val names = core.substringAfter("pub(crate) const HOOK_NAMES").substringBefore("];")
            .let { Regex("\"([a-z_]+)\"").findAll(it).map { m -> m.groupValues[1] }.toList() }
        assertTrue(names.size >= 42)
        for (name in names) assertTrue("$name: neither reaching Mini nor lacking", name in MINI_HOOKS || name in MINI_LACKS_HOOKS)
        assertTrue((MINI_HOOKS intersect MINI_LACKS_HOOKS.toSet()).isEmpty())
        assertEquals(names.toSet(), (MINI_HOOKS + MINI_LACKS_HOOKS).toSet())
        // the folder plugins' hooks reach Mini
        assertTrue(MINI_HOOKS.containsAll(listOf("artwork_saved", "gallery_opened", "video_exported")))
    }

    @Test
    fun theGalleryBringsInWhatPluginsKeepInTheirFoldersAndTimeLapsesGoThere() {
        val store = Store(listOf(info("folder", on = true)))
        val mini = MiniPlugins(store, Prefs()) {}
        assertEquals(PluginInterface.POCKET, store.interfaceSaid)
        assertEquals(1u, mini.bringIn(ArtworkStore(NoHandle))?.added)
        assertEquals(1, store.bringIns)
        mini.videoExported("/x/lapse.mp4", "Cat")
        assertEquals(listOf("/x/lapse.mp4" to "Cat"), store.videos)
        // the gallery runs it as the app starts, comes back to the front on it, and a canvas closes
        val vm = File("src/main/java/hex/vncvltvred/menrva/mini/MiniViewModel.kt").readText()
        assertEquals(3, Regex("\\bgalleryShown\\(\\)").findAll(vm).count() - 1)
        assertTrue(vm.contains("plugins.bringIn(store)"))
        assertTrue(vm.contains("exports.timeLapseMade = { path, name -> plugins.videoExported(path, name) }"))
        assertTrue(File("src/main/java/hex/vncvltvred/menrva/mini/MiniExport.kt").readText().contains("timeLapseMade(it.path, s.name())"))
    }

    @Test
    fun aFingerPaintsOnA3dModelOnlyWhilePrefsSaysSo() {
        assertEquals(false, miniTouchSettings(MiniDelays()).modelFingerPaint)
        assertEquals(true, miniTouchSettings(MiniDelays(), modelFinger = true).modelFingerPaint)
    }

    @Test
    fun aPanelSliderLandsOnItsStepsAndAChoiceGoesRound() {
        assertEquals(0.5f, sliderFraction(0f, 10f, 5f))
        assertEquals(4f, sliderValueAt(0f, 10f, 2f, 0.45f))
        assertEquals(0, nextChoice(2, 3))
        assertEquals(1, nextChoice(0, 3))
    }

    @Test
    fun aBrushAPluginDrawsOpensThatPluginsOwnStudio() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val open = File("$dir/MiniViewModel.kt").readText().substringAfter("fun openStudio() {").substringBefore("\n    }\n")
        // the plugin's studio is asked for first, and only a brush no plugin draws opens the app's own
        val asked = open.indexOf("session?.brushStudioAction()?.let {")
        assertTrue(asked >= 0 && asked < open.indexOf("open(Panel.Studio)"))
        assertTrue(open.contains("runPluginAction(it)\n            return"))
        // the current brush's tap goes that way; nothing opens the studio past it
        val brushes = File("$dir/MiniBrushes.kt").readText()
        val library = brushes.substringAfter("private fun LibraryPage(", "").substringBefore("\n}\n", "")
        // A refresh can change the active brush between composition and the tap.
        assertTrue(library.contains("if (session.currentBrush().id == b.id) vm.openStudio() else vm.selectBrush(b.id)"))
        val elsewhere = File(dir).listFiles()!!.filter { it.name.endsWith(".kt") }.sumOf { Regex("open\\(Panel\\.Studio\\)").findAll(it.readText()).count() }
        assertEquals(1, elsewhere)
    }

    @Test
    fun theStudioShowsRandomiseWhileAPluginSetsBrushesAtRandom() {
        val store = object : Store(emptyList()) {
            var answer: Boolean? = true
            override fun randomisesBrushes() = answer ?: error("the plugin stopped")
        }
        assertEquals(true, studioRandomises(store))
        store.answer = false
        assertEquals(false, studioRandomises(store))
        store.answer = null
        assertEquals(false, studioRandomises(store))
        assertTrue("randomise_brush" in MINI_HOOKS)
        // the button stands beside Cancel only then, and what it sets redraws the pages and the pad
        val studio = File("src/main/java/hex/vncvltvred/menrva/mini/MiniBrushes.kt").readText()
            .substringAfter("fun BrushStudio(").substringBefore("\n}\n")
        assertTrue(studio.contains("val randomises = remember { studioRandomises(vm.plugins.plugins) }"))
        assertTrue(studio.contains("if (randomises) {"))
        val random = studio.substringAfter("if (randomises) {").substringBefore("Spacer(Modifier.width(9.dp))")
        assertTrue(random.contains("taperOwner.revoke()\n                            if (session.studioRandomise()) tick++"))
        assertTrue(studio.contains("val values = remember(tick) {"))
    }

    @Test
    fun theLibrariesPlusOffersImportFromFiles() {
        var made = 0
        var imported = 0
        val menu = librariesAddMenu(create = { made++ }, import = { imported++ })
        assertEquals(listOf(listOf("Create new library", "Import from Files")), menu.map { s -> s.map { it.label } })
        menu[0][1].act()
        assertEquals(0 to 1, made to imported)
        menu[0][0].act()
        assertEquals(1 to 1, made to imported)
        // the half sheet's + opens it (and a library page's, MiniLibraryAddTest); the picked file is taken as brushes,
        // joined at once to the open canvas's library
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val sheet = File("$dir/MiniBrushes.kt").readText().substringAfter("fun BrushLibrarySheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("uri -> uri?.let { vm.importBrushFile(it) }") && sheet.contains("val importFile = { runCatching { files.launch(arrayOf(\"*/*\")) }; Unit }"))
        assertTrue(sheet.contains("import = importFile,") && sheet.contains("LibraryPage(vm, session, rev, importFile)"))
        val import = File("$dir/MiniViewModel.kt").readText().substringAfter("fun importBrushFile(").substringBefore("\n    }\n")
        assertTrue(import.contains("keepBrushFile(f, providedName(context, uri))") && import.contains("else if (session != null) addPendingBrushes()"))
    }

    @Test
    fun brushFilesGoByThePluginsBrushEnginesBeforeJoiningTheLibrary() {
        val pending = File("src/main/java/hex/vncvltvred/menrva/mini/MiniViewModel.kt").readText()
            .substringAfter("private fun addPendingBrushes() {").substringBefore("\n    }\n")
        val engines = pending.indexOf("runCatching { s.makeEngineBrushes(read, null) }")
        assertTrue(engines >= 0 && engines < pending.indexOf("s.addBrushesRead(read, 0uL)"))
    }

    private val penRows = listOf(PluginBrushControl("pen.nib", "Nib", listOf("Round", "Flat")), PluginBrushControl("pen.ink", "Ink", listOf("Wet", "Dry", "Dusty")))

    @Test
    fun onlyPluginsThatAreOnAndWorkAddBrushRows() {
        val on = info("pen", on = true).copy(brushControls = penRows)
        assertEquals(penRows, miniBrushControls(listOf(on, info("off").copy(brushControls = penRows), on.copy(id = "bad", problem = "broken"))))
        assertEquals(emptyList<PluginBrushControl>(), miniBrushControls(listOf(info("off").copy(brushControls = penRows))))
    }

    @Test
    fun theStudioShowsThePluginsBrushRowsAtTheFootOfProperties() {
        val rows = penRows
        assertEquals(MINI_STUDIO, studioPages(emptyList()))
        val pages = studioPages(rows)
        assertEquals(MINI_STUDIO.map { it.name }, pages.map { it.name })
        val props = pages.first { it.name == "Properties" }.sections
        val own = MINI_STUDIO.first { it.name == "Properties" }.sections.size
        assertEquals(listOf("Nib", "Ink"), props.drop(own).map { it.title })
        val nib = props[own].rows.single() as StudioRow.Choice
        assertEquals("pen.nib" to listOf("Round", "Flat"), nib.key to nib.options)
        // every other page as it was, and their values read with the studio's own
        assertTrue(pages.zip(MINI_STUDIO).all { (a, b) -> a.name == "Properties" || a === b })
        assertEquals((MINI_STUDIO_KEYS + listOf("pen.nib", "pen.ink")).sorted(), studioKeys(pages).sorted())
        assertTrue("brush_controls" !in MINI_LACKS_PARTS)
    }

    @Test
    fun theOpenStudioGoesByThePagesWithThePluginsRows() {
        val studio = File("src/main/java/hex/vncvltvred/menrva/mini/MiniBrushes.kt").readText()
            .substringAfter("fun BrushStudio(").substringBefore("\n}\n")
        assertTrue(studio.contains("val pages = remember { studioPages(miniBrushControls(vm.plugins.list)) }"))
        assertTrue(studio.contains("val values = remember(tick) { keys.zip(session.studioSettings(keys)).toMap() }"))
        assertTrue(studio.contains("StudioPagePane(pages[page], maxWidth, maxHeight) {"))
    }

    @Test
    fun theLayersPlusShowsEachKindsBadgeAndTheFilterLayersBadge() {
        val drawn = PluginBadge(listOf(BadgeLine(listOf(0f, 0f, 1f, 1f), false)), emptyList())
        val plug = PluginBadge(emptyList(), listOf(0.5f, 0.5f))
        val filter = PluginBadge(emptyList(), listOf(0.25f, 0.75f))
        val store = object : Store(emptyList()) {
            override fun layerKinds() = listOf(PluginKind("panel", "Comic Panel", drawn, emptyList()), PluginKind("vector", "Vector", null, emptyList()))
        }
        // the core's badges stand in: its own functions can't run here
        fun badge(row: NewLayerRow, p: Plugins = store) = newLayerBadge(row, p, kindBadge = { it.badge ?: plug }, filterBadge = { filter })
        assertNull(badge(NewLayerRow.Plain))
        assertEquals(drawn, badge(NewLayerRow.Kind("panel", "Comic Panel")))
        assertEquals(plug, badge(NewLayerRow.Kind("vector", "Vector")))
        assertEquals(filter, badge(NewLayerRow.Filter))
        // a kind no plugin adds now, or a store that fails to say: no badge
        assertNull(badge(NewLayerRow.Kind("gone", "Gone")))
        val failing = object : Store(emptyList()) {
            override fun layerKinds(): List<PluginKind> = error("the plugin stopped")
        }
        assertNull(badge(NewLayerRow.Kind("panel", "Comic Panel"), failing))
    }

    @Test
    fun theLayersPlusMenuGivesEachRowItsBadge() {
        val add = File("src/main/java/hex/vncvltvred/menrva/mini/MiniLayers.kt").readText()
            .substringAfter("RoundButton(PcIcons.Add, \"Add a Layer\") {").substringBefore("addLayerRow(vm, session, row, at, screenHeight) }")
        assertTrue(add.contains("val icon = if (row == NewLayerRow.Plain) PcIcons.MenuNewLayer else null"))
        assertTrue(add.contains("MenuItem(row.label, icon, badge = newLayerBadge(row, vm.plugins.plugins))"))
    }

    @Test
    fun aMenuRowDrawsItsBadgeInItsGlyphsPlace() {
        // the Full interface's menu badge (28.8 by 22.4, lines 2.4) at the glyphs' 24 across
        val scale = 24f / 28.8f
        assertEquals(24f, MenuSize.BadgeWidth.value, 0.01f)
        assertEquals(22.4f * scale, MenuSize.BadgeHeight.value, 0.01f)
        assertEquals(2.4f * scale, MenuSize.BadgeLine.value, 0.01f)
        val row = File("src/main/java/hex/vncvltvred/menrva/mini/MiniMenus.kt").readText()
            .substringAfter("fun MenuLayer(").substringBefore("\n}\n")
        val glyph = row.substringAfter("Box(Modifier.size(MenuSize.IconBox), contentAlignment = Alignment.Center) {").substringBefore("Spacer(Modifier.width(6.dp))")
        assertTrue(glyph.contains("val badge = item.badge\n"))
        assertTrue(glyph.contains("if (badge != null) {"))
        assertTrue(glyph.contains("Canvas(Modifier.size(MenuSize.BadgeWidth, MenuSize.BadgeHeight)) { badgeDrawing(badge, ink, MenuSize.BadgeLine.toPx()) }"))
        assertEquals(null, MenuItem("Layer") {}.badge)
    }

    @Test
    fun aPluginsLayerShowsItsKindsBadgeOnItsThumbnailAsInTheFullInterface() {
        val thumb = File("src/main/java/hex/vncvltvred/menrva/mini/MiniLayers.kt").readText()
            .substringAfter("private fun LayerThumb(").substringBefore("\n}\n")
        assertTrue(thumb.contains("l.pluginBadge?.let { ThumbnailBadge(it) }"))
        // both interfaces draw badges by the one shared drawing
        val full = File("../../../android/app/src/main/java/hex/vncvltvred/menrva/ui/LayersPanel.kt").readText()
        assertTrue(full.contains("l.pluginBadge?.let { ThumbnailBadge(it) }") && !full.contains("fun DrawScope.badgeDrawing("))
    }

    @Test
    fun aLabelIsItsColourMadeOpaque() {
        assertNull(layerLabelColour(null))
        assertEquals(Color(0xFF3366CC), layerLabelColour(0x3366CCu))
        assertEquals(Color(0xFFFF0000), layerLabelColour(0xFF0000u))
        assertEquals(Color.Black, layerLabelColour(0u))
    }

    @Test
    fun theLayerLabelHookReachesMini() {
        assertTrue("layer_label" in MINI_HOOKS && "layer_label" !in MINI_LACKS_HOOKS)
    }

    @Test
    fun aLayersRowShowsItsLabelDownItsLeftEdgeAsInTheFullInterface() {
        val line = File("src/main/java/hex/vncvltvred/menrva/mini/MiniLayers.kt").readText()
            .substringAfter("private fun LayerLine(").substringBefore("\n}\n")
        // over the row's fill, so the current layer's blue doesn't hide it; a group's row too
        assertTrue(line.contains(".clip(SmoothCornerShape(12.dp)).background(fill).labelled(l).clickable(onClick = onTap)"))
        // the Full interface's rows, a group's and a mask's among them, by the one shared strip
        val full = File("../../../android/app/src/main/java/hex/vncvltvred/menrva/ui/LayersPanel.kt").readText()
        assertEquals(3, Regex("\\.labelled\\(l\\)").findAll(full).count())
        assertTrue(!full.contains("fun Modifier.labelled("))
    }

    /** A store with a picker plugin on: its answers, and what it was asked. */
    private class PickerStore(val on: Boolean = true, val triangle: Boolean = false) : Store(emptyList()) {
        override fun pickerOn() = on
        override fun colourTriangle() = triangle
        override fun pickerPick(x: Float, y: Float) = listOf(x * 2f, y / 2f)
        override fun pickerPoint(s: Float, v: Float) = listOf(v, s)
        override fun pickerHue(x: Float, y: Float) = if (x > 0.9f) y else null
        override fun pickerHuePoint(h: Float) = listOf(1f, h)
    }

    private val triangle = ClassicTriangle(picture = { _, n -> ByteArray(n.toInt()) }, sv = { x, y -> listOf(y, x) }, point = { s, v -> listOf(s / 2f, v / 2f) })

    @Test
    fun classicGoesByAPickerPluginElseATriangleElseItsOwnSquare() {
        val drawn = mutableListOf<Pair<Float, UInt>>()
        val picker = classicSquare(PickerStore(triangle = true), { h, n -> drawn += h to n; ByteArray(4) }, triangle)!!
        assertEquals(4, picker.picture(0.25f, 8)?.size)
        assertEquals(listOf(0.25f to 8u), drawn)
        assertEquals(listOf(0.4f, 0.15f), picker.pick(0.2f, 0.3f))
        assertEquals(listOf(0.7f, 0.1f), picker.point(0.1f, 0.7f))
        assertEquals(0.5f, picker.hue(0.95f, 0.5f))
        assertEquals(listOf(1f, 0.3f), picker.huePoint(0.3f))
        // a triangle a plugin asks for: the core's, no hue ring
        val tri = classicSquare(PickerStore(on = false, triangle = true), { _, _ -> error("no picker is on") }, triangle)!!
        assertEquals(6, tri.picture(0.5f, 6)?.size)
        assertEquals(listOf(0.3f, 0.2f), tri.pick(0.2f, 0.3f))
        assertNull(tri.hue(0.95f, 0.5f))
        assertNull(tri.huePoint(0.3f))
        // neither, or a store that fails to say: the app's own square
        assertNull(classicSquare(PickerStore(on = false), { _, _ -> null }, triangle))
        val failing = object : Store(emptyList()) {
            override fun pickerOn(): Boolean = error("the plugin stopped")
        }
        assertNull(classicSquare(failing, { _, _ -> null }, triangle))
    }

    @Test
    fun classicsKnobSitsWhereItsSquareSays() {
        assertEquals(listOf(0.2f, 0.3f), classicKnob(null, 0.2f, 0.7f))
        val picker = classicSquare(PickerStore(), { _, _ -> null }, triangle)
        assertEquals(listOf(0.7f, 0.2f), classicKnob(picker, 0.2f, 0.7f))
        // a plugin that says nothing: where the app's own square has it
        val silent = ClassicSquare(picture = { _, _ -> null }, pick = { _, _ -> null }, point = { _, _ -> null })
        assertEquals(listOf(0.2f, 0.3f), classicKnob(silent, 0.2f, 0.7f))
    }

    @Test
    fun aTouchOnClassicPicksAsItsSquareSays() {
        // the app's own: saturation across, brightness up, kept on the square
        assertEquals(listOf(0.1f, 0.25f, 0f), classicTouch(null, 0.25f, 1.5f, false, 0.1f, 0.5f, 0.5f))
        val picker = classicSquare(PickerStore(), { _, _ -> null }, triangle)
        assertEquals(listOf(0.1f, 0.4f, 0.15f), classicTouch(picker, 0.2f, 0.3f, false, 0.1f, 0.5f, 0.5f))
        // begun on its hue ring: the hue alone moves; off it, nothing
        assertTrue(classicRing(picker, 0.95f, 0.6f) && !classicRing(picker, 0.5f, 0.6f) && !classicRing(null, 0.95f, 0.6f))
        assertEquals(listOf(0.6f, 0.5f, 0.5f), classicTouch(picker, 0.95f, 0.6f, true, 0.1f, 0.5f, 0.5f))
        assertNull(classicTouch(picker, 0.5f, 0.6f, true, 0.1f, 0.5f, 0.5f))
    }

    @Test
    fun thePickerAndTriangleHooksReachMini() {
        for (hook in listOf("picker", "colour_triangle")) assertTrue(hook, hook in MINI_HOOKS && hook !in MINI_LACKS_HOOKS)
    }

    @Test
    fun bothColourPanelsClassicGoesByThePlugins() {
        val colours = File("src/main/java/hex/vncvltvred/menrva/mini/MiniColours.kt").readText()
        assertTrue(colours.contains("ColourTab.Classic -> ClassicPicker(hue, hsv[1], hsv[2], remember(vm.plugins.list) { classicSquare(vm.plugins.plugins, session::pickerPicture) }, pick)"))
        assertTrue(colours.contains("ColourTab.Classic -> ClassicPicker(h, s, v, remember(vm.plugins.list) { classicSquare(vm.plugins.plugins, { hue, n -> vm.session?.pickerPicture(hue, n) }) }, pick)"))
        val picker = colours.substringAfter("private fun ClassicPicker(").substringBefore("\n}\n")
        assertTrue(picker.contains("classicTouch(square, x, y, ring, hue, saturation, brightness)") && picker.contains("classicKnob(plugin, s, v)"))
        // the hue on the plugin's own ring: no hue slider under the square
        assertTrue(picker.contains("if (!ringed) {"))
    }

    @Test
    fun aNoticeAPluginHidesGoesByUnseenButOneOfSomethingWrongNever() {
        val hidden = mutableSetOf<NoticeKind>()
        val store = object : Store(emptyList()) {
            var fails = false
            override fun showsNotice(kind: NoticeKind): Boolean = if (fails) error("the plugin stopped") else kind !in hidden
        }
        assertTrue(NoticeKind.entries.all { noticeShows(store, it) })
        hidden += listOf(NoticeKind.STEP, NoticeKind.DONE, NoticeKind.PROBLEM)
        assertEquals(listOf(NoticeKind.PROBLEM), NoticeKind.entries.filter { noticeShows(store, it) })
        store.fails = true
        assertTrue(NoticeKind.entries.all { noticeShows(store, it) })
    }

    @Test
    fun theMessageBarAsksBeforeTellingAStepOrSomethingDone() {
        val vm = File("src/main/java/hex/vncvltvred/menrva/mini/MiniViewModel.kt").readText()
        val step = vm.substringAfter("fun step(name: String?, verb: String) {").substringBefore("\n    }\n")
        assertTrue(step.contains("if (name == null || !noticeShows(plugins.plugins, hex.vncvltvred.menrva.core.NoticeKind.STEP)) return"))
        val say = vm.substringAfter("fun say(bold: String, rest: String,").substringBefore("\n    }\n")
        assertTrue(say.contains("if (!noticeShows(plugins.plugins, kind)) return"))
        // what was done says so; what went wrong goes on saying it
        assertEquals(2, Regex("say\\(tr\\(\"Frames\"\\), tr\\(\"saved to timeline\"\\), hex.vncvltvred.menrva.core.NoticeKind.DONE\\)").findAll(vm).count())
        assertTrue(vm.contains("after.words.substringAfterLast(' '), hex.vncvltvred.menrva.core.NoticeKind.DONE)"))
    }

    @Test
    fun theNoticeHooksReachMini() {
        for (hook in listOf("hide_notices", "hide_undo_notice")) assertTrue(hook, hook in MINI_HOOKS && hook !in MINI_LACKS_HOOKS)
    }

    @Test
    fun aFramesOptionsOfferInBetweenBeforeTheLastFrameAndThePluginsFrameActions() {
        val store = object : Store(emptyList()) {
            var tweens: Boolean? = true
            override fun tweens() = tweens ?: error("the plugin stopped")
            override fun actionsIn(place: PluginPlace) =
                if (place == PluginPlace.FRAME) listOf(PluginAction("onion.mark", "Mark Frame", PluginPlace.FRAME)) else emptyList()
        }
        val action = FramePluginRow.Action("onion.mark", "Mark Frame")
        assertEquals(listOf(FramePluginRow.Inbetween, action), framePluginRows(store, beforeLast = true))
        assertEquals(listOf("In-between", "Mark Frame"), framePluginRows(store, beforeLast = true).map { it.label })
        // the last frame has none after it; a plugin off this hook, or failing to say, offers none
        assertEquals(listOf<FramePluginRow>(action), framePluginRows(store, beforeLast = false))
        store.tweens = false
        assertEquals(listOf<FramePluginRow>(action), framePluginRows(store, beforeLast = true))
        store.tweens = null
        assertEquals(listOf<FramePluginRow>(action), framePluginRows(store, beforeLast = true))
        // the card grows a line and a row for each
        assertEquals(AssistSize.SheetHeight + (GuideSize.Line + AssistSize.SwitchRow) * 2, frameOptionsHeight(2))
    }

    @Test
    fun theFrameOptionsShowThePluginsRowsAndEachDoesItsPart() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val anim = File("$dir/MiniAnimation.kt").readText()
        assertTrue(anim.contains("framePluginRows(vm.plugins.plugins, vm.frameBeforeLast())") && anim.contains("frameOptionsHeight(extra.size)), extra)"))
        val sheet = anim.substringAfter("private fun FrameOptionsSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("FramePluginRow.Inbetween -> vm.addInbetween(); is FramePluginRow.Action -> vm.runFrameAction(row.key)"))
        val vm = File("$dir/MiniViewModel.kt").readText()
        assertTrue(vm.substringAfter("fun addInbetween() {").substringBefore("\n    }\n").contains("s.addInbetween(id)"))
        val run = vm.substringAfter("fun runFrameAction(key: String) {").substringBefore("\n    }\n")
        assertTrue(run.indexOf("session?.selectLayer(id)") in 0 until run.indexOf("runPluginAction(key)"))
    }

    @Test
    fun framesActionsAndInBetweenReachMini() {
        assertTrue(PluginPlace.FRAME !in MINI_LACKS_PLACES)
        assertTrue("inbetween" in MINI_HOOKS && "inbetween" !in MINI_LACKS_HOOKS)
    }

    @Test
    fun aPanelsRowOfColoursIsItsDiscsTheChosenOneRinged() {
        val row = PanelRow.Colours("Colour", listOf(0xE5484Du, 0x3E7BFAu, 0x12000000u), 1u)
        assertEquals(listOf(PanelDisc(Color(0xFFE5484D), false), PanelDisc(Color(0xFF3E7BFA), true), PanelDisc(Color(0xFF000000), false)), panelDiscs(row))
        // none chosen, or one past its colours: none ringed
        assertTrue(panelDiscs(row.copy(chosen = null)).none { it.chosen })
        assertTrue(panelDiscs(row.copy(chosen = 3u)).none { it.chosen })
    }

    @Test
    fun aPanelsDiscsGoOnLinesAsThePhoneHasRoomForThem() {
        // a 360-wide phone's panel has 302 for them: a label's eight colours on one line, ten at most
        assertEquals(10, discsPerLine(302.dp, PanelDiscSize.ColourBox))
        assertEquals(1, discsPerLine(20.dp, PanelDiscSize.ColourBox))
        assertEquals(1, discsPerLine(100.dp, 0.dp))
        // brushes 34 across, 4 apart, none after the last
        val pitch = PanelDiscSize.Brush + PanelDiscSize.BrushGap
        assertEquals(2, discsPerLine(72.dp + PanelDiscSize.BrushGap, pitch))
        assertEquals(1, discsPerLine(71.dp + PanelDiscSize.BrushGap, pitch))
    }

    private val pluginsUi = "src/main/java/hex/vncvltvred/menrva/mini/MiniPluginsUi.kt"

    @Test
    fun aPanelShowsItsRowOfColoursAndTellsThePluginTheOneTapped() {
        val ui = File(pluginsUi).readText()
        val sheet = ui.substringAfter("fun PluginPanelSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("is PanelRow.Colours -> PanelColoursRow(row) { vm.touchPluginPanel(i, it.toFloat()) }"))
        val colours = ui.substringAfter("private fun PanelColoursRow(").substringBefore("\n}\n")
        assertTrue(colours.contains("val discs = panelDiscs(row)") && colours.contains(".clickable { onPick(at) }"))
        assertTrue(colours.contains("val perLine = discsPerLine(maxWidth, PanelDiscSize.ColourBox)") && colours.contains("discs.withIndex().chunked(perLine)"))
    }

    @Test
    fun aPanelShowsItsRowsOfSmallButtonsAndIsLowWhilePicturesAreArrangedOverTheCanvas() {
        val sheet = File(pluginsUi).readText().substringAfter("fun PluginPanelSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("is PanelRow.Buttons -> hex.vncvltvred.menrva.ui.PanelButtonsRow(row.label, row.buttons,"))
        assertTrue(sheet.contains("detents = pluginPanelDetents(arranging)"))
        assertEquals(listOf(Detent.Half, Detent.Full), pluginPanelDetents(false))
        assertEquals("the canvas in reach over it", listOf(Detent.Small, Detent.Half), pluginPanelDetents(true))
    }

    @Test
    fun aPanelShowsItsRowsOfBrushesAndKeysAndTellsThePluginOfATap() {
        val ui = File(pluginsUi).readText()
        val sheet = ui.substringAfter("fun PluginPanelSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("is PanelRow.Brushes -> PanelBrushesRow(vm, row) { vm.touchPluginPanel(i, it.toFloat()) }"))
        assertTrue(sheet.contains("is PanelRow.Keys -> PanelKeysRow(row) { vm.touchPluginPanel(i, 1f) }"))
        val brushes = ui.substringAfter("private fun PanelBrushesRow(").substringBefore("\n}\n")
        assertTrue(brushes.contains("PanelBrushDisc(vm, b, row.chosen?.toInt() == at) { onPick(at) }"))
        assertTrue(ui.substringAfter("private fun PanelBrushDisc(").substringBefore("\n}\n").contains("s.brushPreview(b.set, b.index, pixels.first, pixels.second)"))
        val keys = ui.substringAfter("private fun PanelKeysRow(").substringBefore("\n}\n")
        assertTrue(keys.contains("GroupRow(row.label, onClick = onClick) { Text(row.keys"))
    }

    private val svg = PluginExport("vector.svg", "SVG (vector layers)", "svg", "image/svg+xml")

    @Test
    fun shareImageEndsWithTheFilesPluginsMakeOfTheArtwork() {
        val sections = shareSections(listOf(svg))
        assertEquals(SHARE_SECTIONS.map { it.first }, sections.map { it.first })
        assertEquals(SHARE_SECTIONS[0].second.map { it.label } + "SVG (vector layers)", sections[0].second.map { it.label })
        assertSame(svg, (sections[0].second.last() as ShareRow.Plugin).export)
        assertEquals(SHARE_SECTIONS[1].second.map { it.label }, sections[1].second.map { it.label })
        // none while no plugin makes one
        assertEquals(SHARE_SECTIONS.map { s -> s.second.map { it.label } }, shareSections(emptyList()).map { s -> s.second.map { it.label } })
    }

    @Test
    fun aSessionThatFailsToSayOffersNoPluginExports() {
        val says = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, _ ->
            if (m.name == "pluginExports") listOf(svg) else null
        } as CanvasSessionInterface
        assertEquals(listOf(svg), pluginExportsOf(says))
        val fails = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, _, _ ->
            error("the plugin stopped")
        } as CanvasSessionInterface
        assertEquals(emptyList<PluginExport>(), pluginExportsOf(fails))
        assertEquals(emptyList<PluginExport>(), pluginExportsOf(null))
    }

    @Test
    fun aPluginsFileIsNamedAfterTheArtworkWithThePluginsExtension() {
        assertEquals("My_Cat.svg", pluginExportFileName("My Cat", svg))
        assertEquals("My_Cat.svg", pluginExportFileName("My Cat", svg.copy(extension = ".svg")))
        assertEquals("My_Cat.bin", pluginExportFileName("My Cat", svg.copy(extension = "")))
    }

    @Test
    fun aPluginsFileIsSharedAsTheKindItSays() {
        assertEquals("image/svg+xml", shareType(listOf("My_Cat.svg"), svg.mime))
        // without the maker's word: by the extension, one for all or any
        assertEquals("image/png", shareType(listOf("a.png", "b.png")))
        assertEquals("*/*", shareType(listOf("a.png", "b.pdf")))
        assertEquals("image/png", shareType(listOf("a.png"), " "))
    }

    @Test
    fun theShareTabOffersThePluginsFilesAndATapSharesOne() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        assertTrue(File("$dir/MiniTools.kt").readText().contains("ActionsTab.Share -> shareSections(pluginExportsOf(session), exportsSvgOf(session)).map { (header, rows) ->"))
        val export = File("$dir/MiniExport.kt").readText()
        assertTrue(export.substringAfter("fun shareRow(").substringBefore("\n}\n").contains("is ShareRow.Plugin -> vm.exports.sharePlugin(s, row.export)"))
        val share = export.substringAfter("fun sharePlugin(").substringBefore("\n    }\n")
        assertTrue(share.contains("mime = e.mime") && share.contains("s.exportPlugin(e.key, it.path)"))
        assertTrue(export.contains("runCatching { shareFiles(app, files, mime) }"))
    }

    @Test
    fun aFilterLayersSettingsShowAsTheCardTheCoreOpened() {
        assertEquals(Adjustment.PLUGIN to "Soft Blur", filterLayerOpened(Adjustment.PLUGIN, "Soft Blur"))
        assertEquals(Adjustment.PLUGIN to "Filter Layer", filterLayerOpened(Adjustment.PLUGIN, null))
        // a filter the app's own editors edit: their card, by the list's name
        assertEquals(Adjustment.CURVES to "Curves", filterLayerOpened(Adjustment.CURVES, null))
        assertEquals(Adjustment.GRADIENT_MAP to "Gradient Map", filterLayerOpened(Adjustment.GRADIENT_MAP, null))
        assertNull(filterLayerOpened(null, "Soft Blur"))
    }

    @Test
    fun aFilterLayerAddedOpensItsSettingsAtOnce() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val layers = File("$dir/MiniLayers.kt").readText().substringAfter("private fun addLayerRow(").substringBefore("\n}\n")
        assertTrue(layers.contains("MenuItem(label) { vm.addFilterLayer(id) }"))
        val vm = File("$dir/MiniViewModel.kt").readText()
        val add = vm.substringAfter("fun addFilterLayer(id: String) {").substringBefore("\n    }\n")
        assertTrue(add.contains("s.addFilterLayer(id)") && add.contains("openFilterLayerSettings(added, choose = false)"))
        val open = vm.substringAfter("fun openFilterLayerSettings(layer: ULong? = null, choose: Boolean = layer != null) {").substringBefore("\n    }\n") // i18n: literal — source assertion
        assertTrue(open.indexOf("s.captureFilterLayerSettings(layer, choose)") in 0 until open.indexOf("filterLayerAsked = request"))
        assertTrue(open.contains("retireFilterLayerSettingsRequest()") && open.contains("open(Panel.Adjustments)"))
        assertTrue(!open.contains("s.selectLayer"))
        assertTrue(vm.contains("retired?.destroy()") && vm.contains("if (p != Panel.Adjustments) retireFilterLayerSettingsRequest()"))
    }

    @Test
    fun adjustmentsOpenTheSettingsOfAFilterLayerAskedFor() {
        val sheet = File("src/main/java/hex/vncvltvred/menrva/mini/MiniTools.kt").readText()
            .substringAfter("fun AdjustmentsSheet(").substringBefore("\n}\n")
        val asked = sheet.substringAfter("LaunchedEffect(vm.filterLayerAsked) {").substringBefore("\n    }\n")
        assertTrue(asked.contains("vm.filterLayerAsked = null") && asked.contains("if (open != null || !session.openFilterLayerSettings(request)) return@LaunchedEffect"))
        assertTrue(asked.contains("finally {") && asked.contains("request.destroy()"))
        assertTrue(asked.contains("filterLayerOpened(shown.adjustment, shown.plugin?.name)") && asked.contains("open = opened"))
    }

    @Test
    fun aFilterLayersOptionsOfferItsSettingsAndNothingForPaint() {
        assertEquals(listOf("Rename", "Filter Settings", "Mask", "Clipping Mask", "Merge Down", "Combine Down"), layerOptionNames(text = false, filter = true))
        assertEquals(TEXT_LAYER_OPTIONS, layerOptionNames(text = true, filter = false))
        assertEquals(LAYER_OPTIONS.map { it.first }, layerOptionNames(text = false, filter = false))
        val layers = File("src/main/java/hex/vncvltvred/menrva/mini/MiniLayers.kt").readText()
        assertTrue(layers.contains("?: if (group) GROUP_OPTIONS else layerOptionNames(l.text, l.filter != null)"))
        assertTrue(layers.contains("\"Filter Settings\" -> vm.openFilterLayerSettings(l.id)"))
    }

    @Test
    fun theCanvasIsHeardWhileAPluginMakesTheStrokesSound() {
        val store = object : Store(emptyList()) {
            var makes: Boolean? = true
            override fun makesStrokeSound() = makes ?: error("the plugin stopped")
        }
        assertTrue(makesStrokeSound(store))
        store.makes = false
        assertTrue(!makesStrokeSound(store))
        // a plugin failing to say makes none
        store.makes = null
        assertTrue(!makesStrokeSound(store))
        // heard only from the open canvas, with the app in front
        val session = Any()
        assertSame(session, hex.vncvltvred.menrva.canvas.strokeSoundHeard(session, inFront = true, onCanvas = true))
        assertNull(hex.vncvltvred.menrva.canvas.strokeSoundHeard(session, inFront = false, onCanvas = true))
        assertNull(hex.vncvltvred.menrva.canvas.strokeSoundHeard(session, inFront = true, onCanvas = false))
    }

    @Test
    fun theStrokesSoundFollowsTheCanvasThePluginsAndTheAppInFront() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val vm = File("$dir/MiniViewModel.kt").readText()
        val follow = vm.substringAfter("private fun followStrokeSound() {").substringBefore("\n    }\n")
        assertTrue(follow.contains("strokeSoundOn = makesStrokeSound(plugins.plugins)"))
        assertTrue(follow.contains("strokeSound.follow(hex.vncvltvred.menrva.canvas.strokeSoundHeard(session, inFront, screen is MiniScreen.Canvas), strokeSoundOn)"))
        // each change of the plugins, the canvas opened and left, and the app coming and going (the end stops it)
        assertEquals(4, Regex("\\bfollowStrokeSound\\(\\)").findAll(vm).count() - 1)
        assertTrue(vm.substringAfter("override fun onCleared() {").substringBefore("\n    }\n").contains("strokeSound.follow(null, false)"))
        // a touch wakes it, and a hovering pen is told only while it plays
        val view = File("$dir/MiniCanvasView.kt").readText()
        assertTrue(view.substringAfter("MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {").substringBefore("\n            }\n").contains("onDown()"))
        assertTrue(view.contains("if (over && hoverHeard()) session.soundHover(e.x, e.y)"))
        val screen = File("$dir/MiniCanvasScreen.kt").readText()
        assertTrue(screen.contains("v.onDown = { vm.canvasTouched() }") && screen.contains("v.hoverHeard = { vm.strokeSoundOn }"))
    }

    @Test
    fun theStrokeSoundHookReachesMini() {
        assertTrue("stroke_sound" in MINI_HOOKS && "stroke_sound" !in MINI_LACKS_HOOKS)
    }

    @Test
    fun theLibrarysStrokesTakeTheColourAPluginGivesThem() {
        assertEquals(Color(0xFF3366CC), previewTint(0x3366CCu))
        assertNull(previewTint(null))
        val tints = Color(0xFF00FF00) to Color(0xFFFF0000)
        // each brush's, and the brush in use's on the accent
        assertEquals(Color(0xFF00FF00), libraryInk(MiniLight, false, tints))
        assertEquals(Color(0xFFFF0000), libraryInk(MiniDark, true, tints))
        // none given: as the interface draws them
        for (c in listOf(MiniLight, MiniDark)) for (chosen in listOf(false, true)) assertEquals(previewInk(c, chosen), libraryInk(c, chosen, null to null))
    }

    @Test
    fun theTintsAreAskedOfTheSessionAndNoneWhileItFailsToSay() {
        val says = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, args ->
            // its name carries a suffix on the JVM: it returns an unsigned number
            if (m.name.startsWith("brushPreviewColour")) (if (args?.get(0) == true) 0xFF0000u else 0x00FF00u) else null
        } as CanvasSessionInterface
        assertEquals(Color(0xFF00FF00) to Color(0xFFFF0000), previewTints(says))
        val fails = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, _, _ ->
            error("the plugin stopped")
        } as CanvasSessionInterface
        assertEquals(null to null, previewTints(fails))
        assertEquals(null to null, previewTints(null))
    }

    @Test
    fun bothTheLibrarysRowsAndItsCardsDrawTheirStrokesInThePluginsColour() {
        val brushes = File("src/main/java/hex/vncvltvred/menrva/mini/MiniBrushes.kt").readText()
        assertEquals(2, Regex("ColorFilter\\.tint\\(libraryInk\\(c, on, tints\\)\\)").findAll(brushes).count())
        assertTrue(!brushes.contains("ColorFilter.tint(previewInk(c, on))"))
        assertTrue(brushes.substringAfter("private fun LibraryPage(").substringBefore("\n}\n").contains("val tints = remember(rev, vm.plugins.list) { previewTints(session) }"))
        assertTrue(brushes.substringAfter("private fun LibraryCard(").substringBefore("\n}\n").contains("val tints = remember(session) { previewTints(session) }"))
    }

    @Test
    fun theBrushPreviewColourHookReachesMini() {
        assertTrue("brush_preview_colour" in MINI_HOOKS && "brush_preview_colour" !in MINI_LACKS_HOOKS)
    }

    private val squareChoice = PluginChoice("square", "Square", "M3 3L21 3L21 21L3 21Z", chosen = false)
    private val triangleChoice = PluginChoice("triangle", "Triangle", "M12 4L20 20L4 20Z", chosen = true)

    @Test
    fun classicsCornerOffersThePluginsMenuChoices() {
        val asked = mutableListOf<PluginMenuPlace>()
        val store = object : Store(emptyList()) {
            var fails = false
            override fun menuChoices(place: PluginMenuPlace): List<PluginChoice> {
                asked += place
                return if (fails) error("the plugin stopped") else listOf(squareChoice, triangleChoice)
            }
        }
        assertEquals(listOf(squareChoice, triangleChoice), classicMenuChoices(store))
        assertEquals(listOf(PluginMenuPlace.CLASSIC), asked)
        store.fails = true
        assertEquals(emptyList<PluginChoice>(), classicMenuChoices(store))
    }

    @Test
    fun classicsMenuRowsShowEachChoiceTheOneStandingInTheAccentAndATapChoosesIt() {
        val chose = mutableListOf<String>()
        val drawn = mutableListOf<String>()
        val items = classicMenuItems(listOf(squareChoice, triangleChoice), icon = { drawn += it; null }) { chose += it }
        assertEquals(listOf("Square", "Triangle"), items.map { it.label })
        assertEquals(listOf(false, true), items.map { it.chosen })
        assertEquals(listOf(squareChoice.icon, triangleChoice.icon), drawn)
        items[0].act()
        assertEquals(listOf("square"), chose)
        // a chosen row's ink is the accent
        val menus = File("src/main/java/hex/vncvltvred/menrva/mini/MiniMenus.kt").readText()
        assertTrue(menus.contains("val ink = if (item.danger) k.danger else if (item.chosen) LocalMiniColors.current.accent else k.ink"))
    }

    @Test
    fun classicShowsTheMenuButtonAtItsCornerWhilePluginsOfferChoices() {
        val colours = File("src/main/java/hex/vncvltvred/menrva/mini/MiniColours.kt").readText()
        assertTrue(colours.contains("ClassicMenuButton(vm, remember(vm.plugins.list) { classicMenuChoices(vm.plugins.plugins) })"))
        assertTrue(colours.substringAfter("private fun ClassicPicker(").substringBefore("\n}\n").contains("            corner()\n"))
        val button = colours.substringAfter("private fun BoxScope.ClassicMenuButton(").substringBefore("\n}\n")
        assertTrue(button.contains("if (choices.isEmpty()) return") && button.contains("glassMenu(listOf(classicMenuItems(choices) { vm.plugins.choose(it) }), a, screenHeight)"))
        // both interfaces draw a choice's icon by the one shared drawing
        val full = File("../../../android/app/src/main/java/hex/vncvltvred/menrva/ui/ColorPanel.kt").readText()
        assertTrue(full.contains("pluginChoiceIcon(choice.icon)") && !full.contains("fun choiceIcon("))
    }

    @Test
    fun aPluginsMenuReachesMini() {
        assertTrue("menu" !in MINI_LACKS_PARTS)
    }

    @Test
    fun aTapAtEitherEndOfAValueLineStepsAUnitWhileAPluginSaysSo() {
        // a 270-wide track, 18 at either end: where it lands without the plugin
        assertEquals(0.05f, valueTap(13.5f, 270f, 0.5f, steps = false, end = 18f, unit = PERCENT_STEP), 1e-6f)
        // with it, a unit down at the left end and up at the right, from the unit nearest (51% shown: 52%)
        assertEquals(0.49f, valueTap(13.5f, 270f, 0.5f, steps = true, end = 18f, unit = PERCENT_STEP), 1e-6f)
        assertEquals(0.52f, valueTap(260f, 270f, 0.5098f, steps = true, end = 18f, unit = PERCENT_STEP), 1e-6f)
        assertEquals(11, (valueTap(260f, 270f, 10f / 255f, steps = true, end = 18f, unit = LEVEL_STEP) * 255f).roundToInt())
        // the middle still sets where it lands; the ends stay within the track
        assertEquals(0.5f, valueTap(135f, 270f, 0.2f, steps = true, end = 18f, unit = HUE_STEP), 1e-6f)
        assertEquals(0f, valueTap(1f, 270f, 0f, steps = true, end = 18f, unit = HUE_STEP))
        assertEquals(1f, valueTap(269f, 270f, 1f, steps = true, end = 18f, unit = LEVEL_STEP))
    }

    @Test
    fun theColourPanelGoesByWhatAPluginSaysOfItsStepsAndTheColourBefore() {
        val store = object : Store(emptyList()) {
            var says: Boolean? = true
            override fun colourSteps() = says ?: error("the plugin stopped")
            override fun colourBefore() = says ?: error("the plugin stopped")
        }
        assertTrue(colourSteps(store) && colourBefore(store))
        store.says = false
        assertTrue(!colourSteps(store) && !colourBefore(store))
        store.says = null
        assertTrue(!colourSteps(store) && !colourBefore(store))
    }

    @Test
    fun absoluteHueTapsMapTheTrackButAnEndStepUsesDegrees() {
        // A nonlinear mapping stands in for the core in local JVM tests.
        fun mapped(x: Float, steps: Boolean) =
            valueTap(x, 200f, 180f / 360f, steps, 18f, HUE_STEP) { it * it }
        assertEquals(0.25f, mapped(100f, true), 1e-6f)
        assertEquals(0.0025f, mapped(10f, false), 1e-6f)
        assertEquals(179f, mapped(10f, true) * 360f, 1e-4f)
        assertEquals(181f, mapped(190f, true) * 360f, 1e-4f)
    }

    @Test
    fun valuesLinesStepByTheirUnitsWhileAPluginSaysSo() {
        val colours = File("src/main/java/hex/vncvltvred/menrva/mini/MiniColours.kt").readText()
        assertTrue(colours.contains("ColourTab.Value -> ValuePicker(rgb, hue, hsv[1], hsv[2], steps, pick)"))
        // the onion skins', a gradient stop's and a plugin's colour's too
        assertTrue(colours.contains("ColourTab.Value -> ValuePicker(rgb, h, s, v, remember(vm.plugins.list) { colourSteps(vm.plugins.plugins) }, pick)"))
        assertTrue(colours.contains("val steps = remember(vm.plugins.list) { colourSteps(vm.plugins.plugins) }"))
        val picker = colours.substringAfter("private fun ValuePicker(").substringBefore("\n}\n")
        assertTrue(picker.contains("HUE_STEP, steps, huePosition(HueControl.SLIDER, h), ::sliderHue)"))
        val classic = colours.substringAfter("private fun HueTrack(").substringBefore("\n}\n")
        assertTrue(classic.contains("huePosition(HueControl.SLIDER, h)"))
        assertTrue(classic.contains("hue(sliderHue(ch.position.x / size.width))"))
        assertTrue(classic.contains("hue(sliderHue(p.x / size.width))"))
        assertEquals(2, Regex("PERCENT_STEP, steps\\)").findAll(picker).count())
        assertEquals(3, Regex("LEVEL_STEP, steps\\)").findAll(picker).count())
        val line = colours.substringAfter("private fun ValueLineRow(").substringBefore("\n}\n")
        assertTrue(line.contains("detectTapGestures { p -> change(valueTap(p.x, size.width.toFloat(), now, stepping, ValueStepEnd.toPx(), unit, read)) }"))
        assertTrue(line.contains("change(read((ch.position.x / size.width).coerceIn(0f, 1f)))"))
        assertTrue(line.contains("trackColourAt(stops, position)"))
    }

    @Test
    fun theSwatchShowsTheColourBeforeBesideTheColourNowWhileAPluginSaysSo() {
        val colours = File("src/main/java/hex/vncvltvred/menrva/mini/MiniColours.kt").readText()
        assertTrue(colours.contains("val opened = remember { rgbOf(session.color()) }"))
        val pickers = colours.substringAfter("private fun ColumnScope.ColourPickers(").substringBefore("\n}\n")
        assertTrue(pickers.contains("val before = remember(vm.plugins.list) { colourBefore(vm.plugins.plugins) }"))
        assertTrue(pickers.contains("BeforeSwatch(rgbColour(opened), rgbColour(rgb)) {") && pickers.contains("session.setColor(((opened shr 16) and 0xFF) / 255f"))
    }

    @Test
    fun theColourPanelHookReachesMini() {
        assertTrue("colour_panel" in MINI_HOOKS && "colour_panel" !in MINI_LACKS_HOOKS)
    }

    @Test
    fun aFileOrFolderRowShowsWhatIsPickedAndClearElseImportOrChoose() {
        assertEquals("brush.wav" to "Clear", pickedRowEnd("brush.wav", folder = false))
        assertEquals(null to "Import", pickedRowEnd(null, folder = false))
        assertEquals(null to "Choose", pickedRowEnd(null, folder = true))
        val picture = hex.vncvltvred.menrva.core.PluginFile("grain", "Grain", hex.vncvltvred.menrva.core.PluginFileKind.PICTURE, null)
        assertEquals(listOf("image/*"), pickedFileTypes(picture).toList())
        assertEquals(listOf("audio/*"), pickedFileTypes(picture.copy(accepts = hex.vncvltvred.menrva.core.PluginFileKind.SOUND)).toList())
    }

    @Test
    fun aPictureSoundOrFolderPickedIsKeptWithThePluginAndClearLetsItGo() {
        val store = object : Store(emptyList()) {
            val told = mutableListOf<String>()
            var fails = false
            override fun setPictureFile(key: String, name: String, bytes: ByteArray) = if (fails) error("full") else { told += "picture $key $name ${bytes.size}"; true }
            override fun setSoundFile(key: String, name: String, wav: ByteArray) = if (fails) error("full") else { told += "sound $key $name ${wav.size}"; true }
            override fun setFolder(key: String, location: String, name: String) = if (fails) error("full") else { told += "folder $key $name"; true }
            override fun clearFile(key: String): Boolean { told += "clear $key"; return true }
        }
        var changes = 0
        val mini = MiniPlugins(store, Prefs()) {}
        mini.changed = { changes++ }
        assertTrue(mini.keepPicture("grain", "paper.png", ByteArray(3)) && mini.keepSound("pen", "pen.wav", ByteArray(5)) && mini.keepFolder("box", "content://x", "Box"))
        mini.filesKept()
        mini.clearFile("pen")
        assertEquals(listOf("picture grain paper.png 3", "sound pen pen.wav 5", "folder box Box", "clear pen"), store.told)
        assertEquals(2, changes)
        // one that can't be kept says so, and nothing breaks
        store.fails = true
        assertTrue(!mini.keepPicture("grain", "paper.png", ByteArray(3)) && !mini.keepSound("pen", "pen.wav", ByteArray(5)) && !mini.keepFolder("box", "content://x", "Box"))
    }

    @Test
    fun theCardShowsFileAndFolderControlsAndTheirPicksGoToThePlugin() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val ui = File("$dir/MiniPluginsUi.kt").readText()
        val row = ui.substringAfter("private fun ControlRow(").substringBefore("\n}\n")
        assertTrue(row.contains("is PluginControl.File -> PluginFileRow(vm, control.control)") && row.contains("is PluginControl.Folder -> PluginFolderRow(vm, control.control)"))
        assertTrue(ui.substringAfter("private fun PluginFileRow(").substringBefore("\n}\n").contains("vm.pickPluginFile(file, it)"))
        assertTrue(ui.substringAfter("private fun PluginFolderRow(").substringBefore("\n}\n").contains("vm.pickPluginFolder(folder.key, it)"))
        val vm = File("$dir/MiniViewModel.kt").readText()
        val pick = vm.substringAfter("fun pickPluginFile(").substringBefore("\n    }\n")
        assertTrue(pick.contains("plugins.keepPicture(file.key,") && pick.contains("decodedSound(app, uri)") && pick.contains("plugins.keepSound(file.key,"))
        assertTrue(vm.substringAfter("fun pickPluginFolder(").substringBefore("\n    }\n").contains("plugins.keepFolder(key, tree.toString(),"))
    }

    private fun optionRow(o: LayerOption, label: String, enabled: Boolean = true, on: Boolean? = null) = LayerOptionRow(o, label, enabled, on)

    @Test
    fun aPluginLayersOptionsAreTheCoresForItsStrokes() {
        val core = listOf(
            optionRow(LayerOption.RENAME, "Rename"), optionRow(LayerOption.SELECT, "Select"), optionRow(LayerOption.COPY, "Copy"),
            optionRow(LayerOption.MASK, "Mask"), optionRow(LayerOption.CLIPPING_MASK, "Clipping Mask", on = false),
            optionRow(LayerOption.CLEAR, "Clear"), optionRow(LayerOption.RECOLOUR, "Recolour"), optionRow(LayerOption.APPLY_BRUSH, "Apply Brush"),
            optionRow(LayerOption.RASTERIZE, "Rasterize"), optionRow(LayerOption.REFERENCE, "Reference layer", on = false),
            optionRow(LayerOption.MERGE_DOWN, "Merge Down"), optionRow(LayerOption.COMBINE_DOWN, "Combine Down"),
        )
        val shown = pluginLayerOptions(core)
        // the core's rows in its order, Reference called as Mini's other menus call it
        assertEquals(core.map { it.option }, shown.map { it.first })
        assertEquals(
            listOf("Rename", "Select", "Copy", "Mask", "Clipping Mask", "Clear", "Recolour", "Apply Brush", "Rasterize", "Reference", "Merge Down", "Combine Down"),
            shown.map { it.second },
        )
        // a row that can't be chosen is left out
        assertEquals(listOf(LayerOption.SELECT), pluginLayerOptions(listOf(optionRow(LayerOption.SELECT, "Select"), optionRow(LayerOption.RECOLOUR, "Recolour", enabled = false))).map { it.first })
    }

    /** A canvas that keeps the commands it is given, in order (the core isn't loaded in these tests), answering [answers] by name. */
    private class Commands(val answers: Map<String, Any?> = emptyMap()) {
        val calls = mutableListOf<String>()
        val session = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, args ->
            // Kotlin's unsigned arguments give the method a suffixed name
            val name = m.name.substringBefore('-')
            calls += name + (args ?: emptyArray()).joinToString(", ", "(", ")")
            answers[name] ?: when (m.returnType) {
                Boolean::class.javaPrimitiveType -> false
                Long::class.javaPrimitiveType -> 0L
                else -> null
            }
        } as CanvasSessionInterface
    }

    private fun pluginLayer(alphaLock: Boolean = false, assisted: Boolean = false, reference: Boolean = false) = LayerInfo(
        id = 7u, name = "Vectors", visible = true, opacity = 1f, blend = 0u, alphaLock = alphaLock, clipped = false, locked = false,
        current = true, picked = false, reference = reference, `private` = false, assisted = assisted, kind = LayerType.PAINT, parent = null,
        collapsed = false, text = false, pluginKind = "vectors.strokes", depth = 0u, soloedOut = false, canMerge = true, canCombine = true, canClip = true,
    )

    @Test
    fun aPluginLayersOptionsRunTheCoresCommandsOnItsStrokes() {
        fun run(o: LayerOption, l: LayerInfo = pluginLayer(), answers: Map<String, Any?> = emptyMap()): Pair<LayerOptionAfter, List<String>> {
            val c = Commands(answers)
            return layerOptionCommand(o, c.session, l) to c.calls
        }
        // Recolour: the paint colour alone; Apply Brush: the brush, its size and opacity, not the colour
        assertEquals(LayerOptionAfter.Changed to listOf("selectLayer(7)", "restylePluginItems(true, false, false, false)"), run(LayerOption.RECOLOUR))
        assertEquals(LayerOptionAfter.Changed to listOf("selectLayer(7)", "restylePluginItems(false, true, true, true)"), run(LayerOption.APPLY_BRUSH))
        assertEquals(LayerOptionAfter.Changed to listOf("rasterizeLayer(7)"), run(LayerOption.RASTERIZE))
        assertEquals(LayerOptionAfter.Changed to listOf("selectLayer(7)", "clearLayer()"), run(LayerOption.CLEAR))
        assertEquals(LayerOptionAfter.Changed to listOf("selectLayerContents(7)"), run(LayerOption.SELECT))
        // the switches turn over
        assertEquals(listOf("setGuideAssisted(true)"), run(LayerOption.DRAWING_ASSIST).second)
        assertEquals(listOf("setGuideAssisted(false)"), run(LayerOption.DRAWING_ASSIST, pluginLayer(assisted = true)).second)
        assertEquals(listOf("setLayerReference(7, true)"), run(LayerOption.REFERENCE).second)
        assertEquals(listOf("setLayerReference(7, false)"), run(LayerOption.REFERENCE, pluginLayer(reference = true)).second)
        assertEquals(listOf("mergeMask(7)"), run(LayerOption.MERGE_MASK).second)
        // Rename is the row's to do; Copy hands over what it copied, to paste
        assertEquals(LayerOptionAfter.Rename to emptyList<String>(), run(LayerOption.RENAME))
        val copied = ThumbnailImage(1u, 1u, byteArrayOf(1, 2, 3, 4))
        assertEquals(LayerOptionAfter.Copied(copied) to listOf("copyLayer()"), run(LayerOption.COPY, answers = mapOf("copyLayer" to copied)))
    }

    @Test
    fun aPluginLayersTapOpensTheCoresOptionsAndCopyKeepsWhatItCopied() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val sheet = File("$dir/MiniLayers.kt").readText().substringAfter("fun LayersSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("val coreRows = if (!group && l.pluginKind != null) pluginLayerOptions(session.layerOptions(l.id)) else null"))
        assertTrue(sheet.contains("val names = coreRows?.map { it.second } ?: if (group) GROUP_OPTIONS else layerOptionNames(l.text, l.filter != null)"))
        assertTrue(sheet.contains("MenuItem(label) { vm.layerOptionDone(l, layerOptionCommand(option, session, l)) { renaming = l.id } }"))
        val done = File("$dir/MiniViewModel.kt").readText().substringAfter("fun layerOptionDone(").substringBefore("\n    }\n")
        assertTrue(done.contains("is LayerOptionAfter.Copied -> after.image?.let { clipboard = it }") && done.contains("LayerOptionAfter.Changed -> changed()"))
        assertTrue(done.contains("LayerOptionAfter.Rename -> rename()"))
    }

    @Test
    fun aPaintOrTextLayersCopyKeepsWhatItCopiedToPaste() {
        val copied = ThumbnailImage(2u, 1u, byteArrayOf(1, 2, 3, 4, 5, 6, 7, 8))
        val paint = pluginLayer().copy(pluginKind = null)
        fun run(name: String, answers: Map<String, Any?> = emptyMap()): Pair<LayerOptionAfter, List<String>> {
            val c = Commands(answers)
            return LAYER_OPTIONS.toMap().getValue(name)(c.session, paint) to c.calls
        }
        // Copy hands over what it copied, to be kept for Paste (it was thrown away), and changes nothing
        assertEquals(LayerOptionAfter.Copied(copied) to listOf("copyLayer()"), run("Copy", mapOf("copyLayer" to copied)))
        // nothing to copy: nothing kept
        assertEquals(LayerOptionAfter.Copied(null) to listOf("copyLayer()"), run("Copy"))
        // Rename is the row's; every other option changes the canvas, by the same commands as before
        assertEquals(LayerOptionAfter.Rename to emptyList<String>(), run("Rename"))
        assertEquals(LayerOptionAfter.Changed to listOf("selectLayerContents(7)"), run("Select"))
        assertEquals(LayerOptionAfter.Changed to listOf("clearLayer()"), run("Clear"))
        assertEquals(LayerOptionAfter.Changed to listOf("setLayerAlphaLock(7, true)"), run("Alpha Lock"))
        assertEquals(LayerOptionAfter.Changed to listOf("mergeDown(7)"), run("Merge Down"))
        for (name in LAYER_OPTIONS.map { it.first } - setOf("Rename", "Copy")) assertEquals(name, LayerOptionAfter.Changed, run(name).first)
    }

    @Test
    fun aPaintTextOrFilterLayersMenuHandsWhatEachOptionDidToTheViewModel() {
        // the sheet's plain, text and filter menus hand what each option did to the view model, as a plugin layer's do
        val sheet = File("src/main/java/hex/vncvltvred/menrva/mini/MiniLayers.kt").readText().substringAfter("fun LayersSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("else -> acts[name]?.let { act -> vm.layerOptionDone(l, act(session, l)) { renaming = l.id } }"))
        assertTrue(sheet.contains("MenuItem(tr(name)) { vm.layerOptionDone(l, act(session, l)) { renaming = l.id } }"))
        assertTrue(!sheet.contains("act(session, l); changed()") && !sheet.contains("acts[name]?.invoke(session, l)"))
    }

    private fun ringColours(n: Int, chosen: UInt? = null) = PanelRow.Colours("Recent", (1..n).map { 0x101010u * it.toUInt() }, chosen)

    private fun ringBrushes(n: Int) = PanelRow.Brushes("Brushes", (1..n).map { hex.vncvltvred.menrva.core.PanelBrush(1u, it.toUInt(), "Brush $it") }, null)

    @Test
    fun aRingPanelIsARingRoundTheScreensMiddleMadeSmallerWhereThePhoneIsNarrower() {
        // a phone 390 x 844: a ring of colours and one of brushes fits as it is, round the screen's middle
        val two = miniRing(listOf(ringColours(8), ringBrushes(6)), null, 390.dp, 844.dp)
        assertEquals(1f, two.scale, 0f)
        assertEquals(195f, two.middle.x.value, 1e-3f)
        assertEquals(422f, two.middle.y.value, 1e-3f)
        // the outer row's brushes (52 across) 58 out past the first row's 62, the backdrop 12 past them
        assertEquals(62f + 58f + 26f + 12f, two.reach.value, 1e-3f)
        assertEquals(listOf(8, 6), listOf(0, 1).map { r -> two.spots.count { it.row == r } })
        // the first colour at the top, the rest clockwise; colours 34 across, brushes 52
        val first = two.spots.first()
        assertEquals(0 to 0, first.row to first.index)
        assertEquals(195f, first.x.value, 1e-3f)
        assertEquals(422f - 62f, first.y.value, 1e-3f)
        assertTrue(two.spots[2].x > first.x && kotlin.math.abs(two.spots[2].y.value - 422f) < 1e-3f)
        assertEquals(listOf(34f, 52f), listOf(0, 1).map { r -> two.spots.first { it.row == r }.size.value })
        // three rows reach further than a phone is wide: all of it smaller alike, the outer ring kept on the screen
        val rows = listOf(ringColours(12), ringColours(12), ringBrushes(8))
        val three = miniRing(rows, null, 390.dp, 844.dp)
        assertEquals(390f / (2f * (62f + 2 * 58f + 26f + 12f)), three.scale, 1e-4f)
        assertEquals(195f, three.reach.value, 1e-3f)
        for (s in three.spots) assertTrue("$s", s.x - s.size / 2 >= 0.dp && s.x + s.size / 2 <= 390.dp && s.y - s.size / 2 >= 0.dp)
        // and on its side (844 x 390), by its height
        val side = miniRing(rows, null, 844.dp, 390.dp)
        assertEquals(three.scale, side.scale, 1e-6f)
        assertEquals(422f, side.middle.x.value, 1e-3f)
        // on every ring no item touches the next
        for (layout in listOf(two, three)) {
            for (r in rows.indices) {
                val ring = layout.spots.filter { it.row == r }
                for (i in ring.indices) {
                    val a = ring[i]
                    val b = ring[(i + 1) % ring.size]
                    if (a !== b) assertTrue("$a $b", kotlin.math.hypot((a.x - b.x).value, (a.y - b.y).value) > a.size.value)
                }
            }
        }
        // where it was asked for (a pen's place, were there pen buttons), moved in from the edges
        val near = miniRing(listOf(ringColours(4)), androidx.compose.ui.unit.DpOffset(10.dp, 10.dp), 390.dp, 844.dp)
        assertEquals(near.reach.value, near.middle.x.value, 1e-3f)
        assertEquals(near.reach.value, near.middle.y.value, 1e-3f)
        // a row of another kind holds nothing on a ring
        assertEquals(emptyList<RingSpot>(), miniRing(listOf(PanelRow.Text("Words")), null, 390.dp, 844.dp).spots)
    }

    @Test
    fun theCanvasShowsARingPanelAsARingWhoseTapsReachThePluginAndATapOffItClosesIt() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        assertTrue(File("$dir/MiniCanvasScreen.kt").readText().contains("vm.plugins.panel?.let { if (it.ring) PluginRingPanel(vm, it) else PluginPanelSheet(vm, it) }"))
        val ring = File("$dir/MiniPluginsUi.kt").readText().substringAfter("fun PluginRingPanel(").substringBefore("\n}\n")
        assertTrue(ring.contains("val ring = miniRing(panel.rows, at, maxWidth, maxHeight)"))
        assertTrue(ring.contains("val tap = { vm.touchPluginPanel(spot.row, spot.index.toFloat()) }"))
        assertTrue(ring.contains("awaitFirstDown().consume()\n                vm.plugins.closePanel()"))
        // one way of placing a ring for both interfaces: the Full one's, shared
        assertTrue(File("build.gradle.kts").readText().contains("\"hex/vncvltvred/menrva/ui/PluginRingPlaces.kt\","))
        val full = File("../../../android/app/src/main/java/hex/vncvltvred/menrva/ui/PluginRing.kt").readText()
        assertTrue(!full.contains("fun ringRadius(") && full.contains("ringMiddle(want, reach, maxWidth, maxHeight)"))
    }

    @Test
    fun severalReferenceWindowsOpenAsAPluginLetsEachFromTheOneWhosePlusWasTapped() {
        // the hook reaches Mini now
        assertTrue("reference_windows" in MINI_HOOKS && "reference_windows" !in MINI_LACKS_HOOKS)
        // as many as the plugins on say, 1 to 8; 1 when they fail to say
        fun allowed(n: UInt?) = referenceWindowsLet(object : Store(emptyList()) {
            override fun referenceWindows(): UInt = n ?: error("the plugin stopped")
        })
        assertEquals(listOf(1, 3, 8, 8, 1, 1), listOf(1u, 3u, 8u, 20u, 0u, null).map { allowed(it) })
        // another opens from the window whose + was tapped: shown, the canvas whole, its size, 24 down and right of it
        val from = hex.vncvltvred.menrva.core.ReferenceWindowState(
            shown = true, shows = hex.vncvltvred.menrva.core.ReferenceShows.IMAGE, sized = true, width = 300f, height = 250f,
            placed = true, x = 18f, y = 400f, canvasView = hex.vncvltvred.menrva.core.ReferenceView(2f, 5f, 6f),
            imageView = hex.vncvltvred.menrva.core.ReferenceView(3f, 1f, 1f),
        )
        val whole = hex.vncvltvred.menrva.core.ReferenceView(1f, 0f, 0f)
        assertEquals(
            from.copy(shows = hex.vncvltvred.menrva.core.ReferenceShows.CANVAS, x = 42f, y = 424f, canvasView = whole, imageView = whole),
            referenceAdded(from),
        )
        // from one not placed yet: shown, placed as the first window is when laid out
        val unplaced = referenceAdded(from.copy(shown = false, placed = false, x = 5f, y = 5f))
        assertTrue(unplaced.shown && !unplaced.placed && unplaced.x == 0f && unplaced.y == 0f)
        // + is a disc as Close's, 8 to its left; on the narrowest window (282) well clear of the title
        val s = ReferenceSize
        val plusLeft = 282.dp - s.CloseEnd - s.Close - s.PlusGap - s.Close
        assertEquals(176f, plusLeft.value, 1e-3f)
        assertTrue(plusLeft + s.Close + s.PlusGap <= 282.dp - s.CloseEnd - s.Close)
    }

    @Test
    fun eachReferenceWindowIsKeptByItsPlaceAndItsPlusAndCloseOpenAndCloseThem() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val ref = File("$dir/MiniReference.kt").readText()
        // every call to the core goes by the window's place (0 the artwork's own, which the core keeps as before)
        for (call in listOf(
            "s.referenceWindowAt(index.toUInt())", "session?.setReferenceWindowAt(index.toUInt(), state())", "session?.clearReferencePictureAt(index.toUInt())",
            "s.setReferencePictureAt(index.toUInt(), png.toByteArray())", "s.referencePictureAt(index.toUInt())",
        )) assertTrue(call, ref.contains(call))
        for (own in listOf("s.referenceWindow()", "setReferenceWindow(state())", "clearReferencePicture()", "s.setReferencePicture(", "s.referencePicture()")) assertTrue(own, !ref.contains(own))
        // each window shows; Close closes it (the artwork's own: Reference off), + opens another while more may be
        assertTrue(ref.contains("for (w in vm.references) key(w) { ReferenceWindowOf(vm, w) }"))
        assertTrue(ref.contains(".clickable { vm.closeReference(w) }") && !ref.contains(".clickable { w.changeOn(false) }"))
        assertTrue(ref.contains("if (vm.references.size < vm.referenceWindowsAllowed) {") && ref.contains(".clickable { vm.addReference(w) }"))
        val vm = File("$dir/MiniViewModel.kt").readText()
        // the artwork's windows read as it opens and let go as it closes; each kept up with the canvas
        assertTrue(vm.contains("reference.open(made.first)\n            readMoreReferences(made.first)") && vm.contains("reference.close()\n        readMoreReferences(null)"))
        assertTrue(vm.contains("references.forEach { it.refresh() }"))
        // the number allowed read as the plugins change and as an artwork opens
        assertEquals(2, Regex("referenceWindowsAllowed = referenceWindowsLet\\(plugins\\.plugins\\)").findAll(vm).count())
        val add = vm.substringAfter("fun addReference(").substringBefore("\n    }\n")
        assertTrue(add.contains("if (references.size >= referenceWindowsAllowed) return") && add.contains("s.addReferenceWindow(referenceAdded(from.state()))"))
        val close = vm.substringAfter("fun closeReference(").substringBefore("\n    }\n")
        assertTrue(close.contains("if (w.index == 0) return w.changeOn(false)") && close.contains("s.removeReferenceWindow(w.index.toUInt())") && close.contains("readMoreReferences(s)"))
    }

    private fun texture(value: Int, own: List<String> = listOf("paper.one", "paper.two")) =
        PluginTexture(key = "paper.grain", label = "Grain", own = own, value = value, starts = 0)

    @Test
    fun aTexturesSheetOffersTheGrainsThenThePluginsPicturesThenOneMore() {
        val grains = listOf("Blank", "Paper", "Canvas")
        val named = mapOf("paper.one" to "cat.png")
        val tiles = textureTiles(texture(0), grains) { named[it] }
        assertEquals(
            listOf(TextureTile("Blank", 0, null), TextureTile("Paper", 1, null), TextureTile("Canvas", 2, null), TextureTile("cat.png", -1, "paper.one"), TextureTile("Add a picture", null, null)),
            tiles,
        )
        // a picture added goes into the first with none, and is chosen as it
        assertEquals("paper.two" to -2, textureFreeFile(texture(0)) { named[it] })
        // every picture picked: no tile adds one
        val all = mapOf("paper.one" to "cat.png", "paper.two" to "dog.png")
        assertEquals(listOf(-1, -2), textureTiles(texture(0), grains) { all[it] }.mapNotNull { t -> t.value?.takeIf { it < 0 } })
        assertTrue(textureTiles(texture(0), grains) { all[it] }.none { it.value == null })
        assertNull(textureFreeFile(texture(0)) { all[it] })
    }

    @Test
    fun aTextureControlsRowNamesWhatItHasChosen() {
        val grains = listOf("Blank", "Paper", "Canvas")
        val named = mapOf("paper.one" to "cat.png")
        assertEquals("Canvas", textureName(texture(2), grains) { named[it] })
        assertEquals("cat.png", textureName(texture(-1), grains) { named[it] })
        assertEquals("None", textureName(texture(0), grains) { named[it] })
        // a picture since deleted, a grain past the list: None
        assertEquals("None", textureName(texture(-2), grains) { named[it] })
        assertEquals("None", textureName(texture(9), grains) { named[it] })
        // the grains still being read: nothing yet, not None
        assertEquals("", textureName(texture(2), emptyList()) { named[it] })
    }

    @Test
    fun aTextureIsFoundWhereverThePluginKeepsItAndItsPicturesByTheirControls() {
        val grain = PluginControl.Texture(texture(0))
        val file = PluginControl.File(hex.vncvltvred.menrva.core.PluginFile(key = "paper.one", label = "Picture", accepts = hex.vncvltvred.menrva.core.PluginFileKind.PICTURE, chosen = "cat.png"))
        val feature = hex.vncvltvred.menrva.core.PluginFeature(control = PluginSwitch(key = "paper.f", label = "Paper", on = true, starts = false), description = "", controls = listOf(grain), actions = emptyList())
        val list = listOf(info("paper").copy(controls = listOf(file), features = listOf(feature)))
        assertEquals(texture(0), pluginTexture(list, "paper.grain"))
        assertNull(pluginTexture(list, "paper.other"))
        assertEquals("cat.png", pluginPictureName(list, "paper.one"))
        assertNull(pluginPictureName(list, "paper.two"))
    }

    @Test
    fun aTextureChosenIsKeptAsTheFullInterfaceKeepsItAndTheCanvasTold() {
        val store = object : Store(emptyList()) {
            var landed: Int? = 3
            var fails = false
            override fun setTexture(key: String, value: Int): Int? = if (fails) error("gone") else landed
        }
        val prefs = Prefs()
        var changes = 0
        val mini = MiniPlugins(store, prefs) {}
        mini.changed = { changes++ }
        assertTrue(mini.setTexture("paper.grain", 7))
        assertEquals(3, prefs.values["paper.grain"])
        assertEquals(1, changes)
        // a key no texture has, or a plugin that stopped: nothing kept, nothing told
        store.landed = null
        assertTrue(!mini.setTexture("paper.other", 1))
        store.fails = true
        assertTrue(!mini.setTexture("paper.grain", 1))
        assertEquals(1, changes)
        assertEquals(listOf("paper.grain"), prefs.values.keys.toList())
    }

    @Test
    fun theCardAndPanelsShowTextureControlsAndTheSheetChoosesOrAdds() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val ui = File("$dir/MiniPluginsUi.kt").readText()
        assertTrue(ui.substringAfter("private fun ControlRow(").substringBefore("\n}\n").contains("is PluginControl.Texture -> PluginTextureRow(vm, control.control)"))
        assertTrue(ui.substringAfter("fun PluginPanelSheet(").substringBefore("\n}\n").contains("is PanelRow.Control -> pluginTexture(vm.plugins.list, row.key)?.let { PluginTextureRow(vm, it) }"))
        assertTrue(ui.substringAfter("private fun PluginTextureRow(").substringBefore("\n}\n").contains("GroupRow(texture.label, onClick = { vm.texturesFor = texture.key })"))
        val sheet = ui.substringAfter("fun TexturesSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("vm.plugins.setTexture(control.key, value)") && sheet.contains("vm.pickPluginTexture(control.key, free.first, free.second, uri)"))
        assertTrue(sheet.contains("vm.plugins.clearFile(file)"))
        assertTrue(File("$dir/MiniCanvasScreen.kt").readText().contains("vm.texturesFor?.let { TexturesSheet(vm, it) }"))
        val pick = File("$dir/MiniViewModel.kt").readText().substringAfter("fun pickPluginTexture(").substringBefore("\n    }\n")
        assertTrue(pick.contains("plugins.keepPicture(file,") && pick.contains("plugins.setTexture(texture, value)"))
    }

    @Test
    fun theGalleryOffersTheKindsOfArtworkThePluginsOnMake() {
        val vectors = hex.vncvltvred.menrva.core.PluginKind(key = "vec.drawing", label = "Vector drawing", badge = null, exports = emptyList())
        val store = object : Store(emptyList()) {
            var fails = false
            override fun kinds() = if (fails) error("stopped") else listOf(vectors)
        }
        assertEquals(listOf(vectors), artworkKinds(store))
        // plugins failing to say offer none
        store.fails = true
        assertEquals(emptyList<Any>(), artworkKinds(store))
        // Mini lacks no part but keys now
        assertEquals(listOf("keys"), MINI_LACKS_PARTS)
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val sheet = File("$dir/MiniGalleryScreen.kt").readText().substringAfter("private fun NewCanvasSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("val kinds = remember { artworkKinds(vm.plugins.plugins) }"))
        assertTrue(sheet.contains("GroupRow(kind.label, onClick = { vm.newKindCanvas(kind.key, screenWidth, screenHeight) })"))
        val make = File("$dir/MiniViewModel.kt").readText().substringAfter("fun newKindCanvas(").substringBefore("\n    }\n")
        assertTrue(make.contains("failed = { tell(tr(\"The plugin couldn't make this artwork.\")) }"))
        assertTrue(make.contains("plugins.plugins.openCanvas(kind, w.toUInt(), h.toUInt(), null)") && make.contains("!s.attachPluginCanvas(kind, made)"))
    }

    @Test
    fun aPluginsArtworkOpensWithItsPluginOnceSafeModeIsAnswered() {
        fun opened(kind: String?, asking: Boolean = false, opens: Boolean = true): Pair<Boolean, List<String>> {
            val c = Commands(mapOf("pluginKind" to kind, "openPluginArtwork" to opens))
            return openWithPlugin(c.session, Store(emptyList()), asking) to c.calls.map { it.substringBefore('(') }
        }
        assertEquals(true to listOf("pluginKind", "openPluginArtwork"), opened("vec.drawing"))
        // its plugin off or gone: it shows what it last drew
        assertEquals(false to listOf("pluginKind", "openPluginArtwork"), opened("vec.drawing", opens = false))
        // any other artwork, or safe mode's question still asked: no plugin runs
        assertEquals(false to listOf("pluginKind"), opened(null))
        assertEquals(false to emptyList<String>(), opened("vec.drawing", asking = true))
        val failing = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, _, _ -> error("gone") } as CanvasSessionInterface
        assertTrue(!openWithPlugin(failing, Store(emptyList()), false))
        val vm = File("src/main/java/hex/vncvltvred/menrva/mini/MiniViewModel.kt").readText()
        assertTrue(vm.contains("openReviewedArtwork { store.captureMobileOpen(artwork) }"))
        assertTrue(vm.contains("openReviewedArtwork { store.captureMobileOpenAt(dir) }"))
        assertTrue(vm.contains("val s = store.openMobileReviewed(owned)"))
        assertTrue(vm.contains("openWithPlugin(s, plugins.plugins, plugins.safeModeOffer != null)"))
    }

    @Test
    fun aPluginsArtworkSharesAsSvgBeforeThePluginsFiles() {
        val vectors = PluginExport(key = "vec.layer.svg", label = "SVG (vector layers)", extension = "svg", mime = "image/svg+xml")
        val sections = shareSections(listOf(vectors), svg = true)
        assertEquals(SHARE_SECTIONS[0].second.map { it.label } + "SVG" + "SVG (vector layers)", sections[0].second.map { it.label })
        assertTrue(sections[0].second.dropLast(1).last() is ShareRow.Svg)
        assertEquals(SHARE_SECTIONS[1].second.map { it.label }, sections[1].second.map { it.label })
        assertTrue(shareSections(emptyList()).flatMap { it.second }.none { it is ShareRow.Svg })
        // asked of the session: a plugin's artwork says so; one that fails to say has none
        assertTrue(exportsSvgOf(Commands(mapOf("exportsSvg" to true)).session))
        assertTrue(!exportsSvgOf(Commands().session) && !exportsSvgOf(null))
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val export = File("$dir/MiniExport.kt").readText()
        assertTrue(export.substringAfter("fun shareRow(").substringBefore("\n}\n").contains("is ShareRow.Svg -> vm.exports.shareSvg(s)"))
        val share = export.substringAfter("fun shareSvg(").substringBefore("\n    }\n")
        assertTrue(share.contains("mime = \"image/svg+xml\"") && share.contains("s.exportSvg(it.path)"))
    }

    /** A store whose plugin shows [drawn], a panel it draws itself, keeping what it was told of it. */
    private class Drawing(var drawn: hex.vncvltvred.menrva.core.DrawnPanel?) : Store(emptyList()) {
        val told = mutableListOf<String>()
        var fails = false
        override fun panel(): hex.vncvltvred.menrva.core.PluginPanel? = null
        override fun takeControlsSet(): List<PluginControl> = emptyList()
        override fun closePanel() {
            told += "close"
            drawn = null
        }
        override fun drawnPanel() = if (fails) error("stopped") else drawn
        override fun drawnPanelImage(asset: String): ByteArray? {
            told += "image $asset"
            return byteArrayOf(1)
        }
        override fun drawnPanelPointer(pointer: hex.vncvltvred.menrva.core.DrawnPointer, x: Float, y: Float, pressure: Float?): Boolean {
            told += "pointer $pointer $x $y $pressure"
            return true
        }
        override fun drawnPanelSize(width: Float, height: Float) {
            told += "size $width $height"
        }
    }

    private val dial = hex.vncvltvred.menrva.core.DrawnPanel(plugin = "dial", id = "main", title = "Dial", width = 300f, height = 200f, ops = emptyList())

    @Test
    fun aPanelAPluginDrawsShowsAfterItRanAndGoesAtDone() {
        val store = Drawing(dial)
        val mini = MiniPlugins(store, Prefs()) {}
        assertNull(mini.drawnPanel)
        mini.ran()
        assertEquals(dial, mini.drawnPanel)
        // its touches and the size it is laid out at go to its plugin
        mini.touchDrawn(hex.vncvltvred.menrva.core.DrawnPointer.DOWN, 10f, 20f, 0.5f)
        mini.sizeDrawn(280f, 200f)
        mini.closePanel()
        assertNull(mini.drawnPanel)
        assertEquals(listOf("pointer DOWN 10.0 20.0 0.5", "size 280.0 200.0", "close"), store.told)
        // a plugin failing to say shows none
        store.drawn = dial
        store.fails = true
        mini.ran()
        assertNull(mini.drawnPanel)
    }

    @Test
    fun aDrawnPanelsImagesAreReadOnceEachUntilItGoes() {
        val store = Drawing(dial)
        val mini = MiniPlugins(store, Prefs()) {}
        mini.ran()
        val decoded = mutableListOf<Int>()
        val none = { b: ByteArray -> decoded += b.size; null }
        assertNull(mini.drawnImage("dial", "knob.png", none))
        // one that doesn't decode is kept as none, not read again
        assertNull(mini.drawnImage("dial", "knob.png", none))
        mini.drawnImage("dial", "face.png", none)
        assertEquals(listOf("image knob.png", "image face.png"), store.told)
        assertEquals(listOf(1, 1), decoded)
        // the panel gone, its images go with it
        mini.closePanel()
        store.drawn = dial
        mini.ran()
        mini.drawnImage("dial", "knob.png", none)
        assertEquals(listOf("image knob.png", "image face.png", "close", "image knob.png"), store.told)
    }

    @Test
    fun aPanelAPluginDrawsIsAsWideAsItAsksUnlessThePhoneIsNarrower() {
        assertEquals(300f, pluginPanelWidth(300f, 358f))
        assertEquals(358f, pluginPanelWidth(500f, 358f))
        // no room known yet: as asked
        assertEquals(300f, pluginPanelWidth(300f, 0f))
    }

    @Test
    fun theCanvasShowsADrawnPanelInASheetPaintedAsTheFullInterfacePaintsIt() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        assertTrue(File("$dir/MiniCanvasScreen.kt").readText().contains("vm.plugins.drawnPanel?.let { DrawnPanelSheet(vm, it) }"))
        val sheet = File("$dir/MiniPluginsUi.kt").readText().substringAfter("fun DrawnPanelSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("vm.plugins::sizeDrawn, vm.plugins::touchDrawn") && sheet.contains("width = pluginPanelWidth(panel.width, room).dp"))
        assertTrue(sheet.contains("GroupRow(tr(\"Done\"), onClick = { vm.plugins.closePanel() })"))
        // the one painter, shared from the Full interface, holding nothing of its view model
        assertTrue(File("build.gradle.kts").readText().contains("\"hex/vncvltvred/menrva/ui/DrawnPanel.kt\","))
        val painter = File("../../../android/app/src/main/java/hex/vncvltvred/menrva/ui/DrawnPanel.kt").readText()
        assertTrue(painter.contains("fun DrawnPicture(") && !painter.contains("CanvasViewModel"))
    }

    /** A store whose plugin shows [page], a panel of its own page, keeping what its page did. */
    private class Paging(var page: hex.vncvltvred.menrva.core.WebPanel?) : Store(emptyList()) {
        val told = mutableListOf<String>()
        var posts = listOf<String>()
        var fails = false
        override fun panel(): hex.vncvltvred.menrva.core.PluginPanel? = null
        override fun takeControlsSet(): List<PluginControl> = emptyList()
        override fun drawnPanel(): hex.vncvltvred.menrva.core.DrawnPanel? = null
        override fun closePanel() {
            page = null
        }
        override fun webPanel() = page
        override fun takeWebScripts() = posts.also { posts = emptyList() }
        override fun webPanelRequest(url: String): hex.vncvltvred.menrva.core.WebAnswer =
            if (fails) error("stopped") else hex.vncvltvred.menrva.core.WebAnswer.Missing.also { told += "request $url" }
        override fun webPanelNavigates(url: String): Boolean = if (fails) error("stopped") else true.also { told += "go $url" }
        override fun webPanelLoading() {
            if (fails) error("stopped")
            told += "loading"
        }
        override fun webPanelLoaded(): List<String> = if (fails) error("stopped") else listOf("waited();")
        override fun webPanelMessage(text: String): Boolean = if (fails) error("stopped") else true.also { told += "post $text" }
    }

    private val notes = hex.vncvltvred.menrva.core.WebPanel(
        plugin = "notes", id = "main", title = "Notes", width = 320f, height = 480f, originHost = "notes.invalid", page = "index.html",
        pageUrl = "https://notes.invalid/index.html", policy = "default-src 'self'", bridge = "window.craft = {};",
    )

    @Test
    fun aWebPanelShowsAfterItsPluginRanItsPostsReachThePageAndDoneClosesIt() {
        val store = Paging(notes)
        val mini = MiniPlugins(store, Prefs()) {}
        val ran = mutableListOf<String>()
        mini.webHost.runs = { ran += it }
        store.posts = listOf("craft.got(1);")
        mini.ran()
        assertEquals(notes, mini.webPanel)
        assertEquals(listOf("craft.got(1);"), ran)
        mini.closePanel()
        assertNull(mini.webPanel)
        // a plugin failing to say shows none
        val failing = object : Store(emptyList()) {
            override fun panel(): hex.vncvltvred.menrva.core.PluginPanel? = null
            override fun takeControlsSet(): List<PluginControl> = emptyList()
            override fun webPanel(): hex.vncvltvred.menrva.core.WebPanel? = error("stopped")
        }
        val other = MiniPlugins(failing, Prefs()) {}
        other.ran()
        assertNull(other.webPanel)
    }

    @Test
    fun aWebPanelsPageReachesOnlyWhatTheStoreAnswers() {
        val store = Paging(notes)
        val host = MiniPlugins(store, Prefs()) {}.webHost
        assertEquals(hex.vncvltvred.menrva.core.WebAnswer.Missing, host.request("https://notes.invalid/a.css"))
        assertTrue(host.navigates("https://notes.invalid/b.html"))
        host.loading()
        assertEquals(listOf("waited();"), host.loaded())
        host.message("{\"saved\":true}")
        assertEquals(listOf("request https://notes.invalid/a.css", "go https://notes.invalid/b.html", "loading", "post {\"saved\":true}"), store.told)
        // a plugin that fails answers nothing and lets the page go nowhere
        store.fails = true
        assertEquals(hex.vncvltvred.menrva.core.WebAnswer.Blocked, host.request("https://notes.invalid/a.css"))
        assertTrue(!host.navigates("https://notes.invalid/b.html"))
        assertEquals(emptyList<String>(), host.loaded())
        host.loading()
        host.message("x")
    }

    @Test
    fun theCanvasShowsAWebPanelInASheetThroughTheWebViewTheFullInterfaceUses() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        assertTrue(File("$dir/MiniCanvasScreen.kt").readText().contains("vm.plugins.webPanel?.let { WebPanelSheet(vm, it) }"))
        val sheet = File("$dir/MiniPluginsUi.kt").readText().substringAfter("fun WebPanelSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("WebPanelPage(vm.plugins.webHost, panel, pluginPanelWidth(panel.width, wide).dp, pluginPanelWidth(panel.height, tall).dp)"))
        assertTrue(sheet.contains("GroupRow(tr(\"Done\"), onClick = { vm.plugins.closePanel() })"))
        val gradle = File("build.gradle.kts").readText()
        assertTrue(gradle.contains("\"hex/vncvltvred/menrva/ui/WebPanel.kt\",") && gradle.contains("implementation(libs.androidx.webkit)"))
        // the one WebView, held as it was: no files, its own pages only, the bridge on its origin alone
        val page = File("../../../android/app/src/main/java/hex/vncvltvred/menrva/ui/WebPanel.kt").readText()
        assertTrue(!page.contains("CanvasViewModel") && page.contains("settings.allowFileAccess = false") && page.contains("settings.allowContentAccess = false"))
        assertTrue(page.contains("!host.navigates(request.url.toString())") && page.contains("setOf(\"https://\${panel.originHost}\")"))
    }

    /** A plugin of one feature, `look`, on, with a switch, a colour of three sliders and one slider besides, as the core tells it: its controls all of them, the feature's what comes under it. */
    private fun coloured(): PluginInfo {
        val part = { key: String, most: Float, value: Float -> PluginSlider(key, key, 0f, most, 0.01f, value, value, 1f, "", null, emptyList(), true) }
        val feature = PluginSwitch("a.look", "Look", true, false)
        val under = listOf(
            PluginControl.Colour(PluginColour("a.tint", "Colour", part("a.h", 360f, 120f), part("a.s", 1f, 1f), part("a.b", 1f, 0.5f))),
            PluginControl.Slider(part("a.size", 1f, 0.25f)),
        )
        return info("a", on = true).copy(
            controls = listOf(PluginControl.Switch(feature)) + under,
            features = listOf(PluginFeature(feature, "", under, emptyList())),
        )
    }

    @Test
    fun aFeaturesSettingsShowOnceOnTheCard() {
        val card = coloured()
        assertEquals(card.controls, cardControls(card))
        val off = card.features.single().let { it.copy(control = it.control.copy(on = false)) }
        assertEquals(listOf(PluginControl.Switch(off.control)), cardControls(card.copy(features = listOf(off))))
        val plain = info("b").copy(controls = card.controls)
        assertEquals(card.controls, cardControls(plain))
    }

    @Test
    fun aColourSetOnTheWheelIsKeptAsItsSlidersAndShowsAtOnce() {
        var reads = 0
        val told = mutableListOf<Triple<Float, Float, Float>>()
        val card = coloured()
        val before = requireNotNull(pluginColour(listOf(card), "a.tint"))
        val store = object : Store(listOf(card, info("b"))) {
            override fun plugins() = cards.also { reads++ }
            override fun setSlider(key: String, value: Float): Float? = value
            override fun setColour(key: String, hue: Float, saturation: Float, brightness: Float): List<PluginControl> {
                if (key != "a.tint") return emptyList()
                told += Triple(hue, saturation, brightness)
                // the saturation as it was: not told again
                return listOf(PluginControl.Slider(before.hue.copy(value = hue * 360f)), PluginControl.Slider(before.brightness.copy(value = brightness)))
            }
        }
        val kept = mutableListOf<Pair<String, Float>>()
        val mini = MiniPlugins(store, Prefs(), keepSlider = { _, slider, landed -> kept += slider.key to landed }) {}
        var changes = 0
        mini.changed = { changes++ }
        reads = 0
        mini.setColour("a.tint", 0.5f, 1f, 0.75f)
        assertEquals(listOf(Triple(0.5f, 1f, 0.75f)), told)
        assertEquals(listOf("a.h" to 180f, "a.b" to 0.75f), kept)
        // on the card and under its feature, no plugin read again for a step of a drag
        for (shown in listOf(mini.list[0].controls, mini.list[0].features[0].controls)) {
            val now = shown.filterIsInstance<PluginControl.Colour>().single().control
            assertEquals(listOf(180f, 1f, 0.75f), listOf(now.hue.value, now.saturation.value, now.brightness.value))
        }
        assertEquals(0 to 1, reads to changes)
        mini.setColour("none", 0f, 0f, 0f)
        assertEquals(1, changes)
        // a slider under a feature shows where it landed there too
        val size = card.controls.filterIsInstance<PluginControl.Slider>().single().control
        mini.setSlider(size, 0.5f)
        assertEquals(0.5f, mini.list[0].features[0].controls.filterIsInstance<PluginControl.Slider>().single().control.value, 0f)
        assertEquals(0, reads)
    }

    @Test
    fun aColourRowOpensTheWheelOverTheCard() {
        val dir = "src/main/java/hex/vncvltvred/menrva/mini"
        val ui = File("$dir/MiniPluginsUi.kt").readText()
        assertTrue(ui.substringAfter("private fun ControlRow(").substringBefore("\n}\n").contains("is PluginControl.Colour -> PluginColourRow(vm, control.control)"))
        assertTrue(File("$dir/MiniCanvasScreen.kt").readText().contains("vm.colourFor?.let { PluginColourWheel(vm, it) }"))
        // it goes with the panel it came up over
        val opens = File("$dir/MiniViewModel.kt").readText()
        assertTrue(opens.contains("        texturesFor = null\n        colourFor = null\n"))
    }
}
