package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.tr
import android.app.Application
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.unit.dp
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import hex.vncvltvred.menrva.canvas.PENDING_BRUSH_FOLDER
import hex.vncvltvred.menrva.canvas.dropUnreadPendingBrushFiles
import hex.vncvltvred.menrva.canvas.keepPendingBrushFile
import hex.vncvltvred.menrva.canvas.keptOfSecond
import hex.vncvltvred.menrva.canvas.putBackPendingBrushFile
import hex.vncvltvred.menrva.canvas.takeFrames
import hex.vncvltvred.menrva.canvas.takePendingBrushFile
import hex.vncvltvred.menrva.canvas.secondRgbOf
import hex.vncvltvred.menrva.core.Interpolation
import hex.vncvltvred.menrva.core.GuideSettings
import hex.vncvltvred.menrva.core.AnimationSettings
import hex.vncvltvred.menrva.core.ArtworkStore
import hex.vncvltvred.menrva.core.GalleryCreationDestination
import hex.vncvltvred.menrva.core.FilterLayerSettingsRequest
import hex.vncvltvred.menrva.core.GalleryEntry
import hex.vncvltvred.menrva.core.GalleryMobileDragRow
import hex.vncvltvred.menrva.core.GalleryMobileEarlierCopy
import hex.vncvltvred.menrva.core.GalleryMobileOpen
import hex.vncvltvred.menrva.core.GalleryMobilePick
import hex.vncvltvred.menrva.core.animationNextDue
import hex.vncvltvred.menrva.core.animationNextStep
import hex.vncvltvred.menrva.core.CanvasPreset
import hex.vncvltvred.menrva.core.BarsStep
import hex.vncvltvred.menrva.core.CanvasSession
import hex.vncvltvred.menrva.core.Gradients
import hex.vncvltvred.menrva.core.CropShown
import hex.vncvltvred.menrva.core.GuideInfo
import hex.vncvltvred.menrva.core.GuideType
import hex.vncvltvred.menrva.core.ThumbnailImage
import hex.vncvltvred.menrva.core.ToolKind
import hex.vncvltvred.menrva.core.TransformBox
import hex.vncvltvred.menrva.core.TransformHandle
import hex.vncvltvred.menrva.core.TransformKind
import hex.vncvltvred.menrva.core.addSystemTextFonts
import hex.vncvltvred.menrva.core.autoBarsStep
import hex.vncvltvred.menrva.core.convertColor
import hex.vncvltvred.menrva.core.localizedHistoryStepName
import hex.vncvltvred.menrva.core.presetHeight
import hex.vncvltvred.menrva.core.presetWidth
import hex.vncvltvred.menrva.core.saveFailureToTell
import hex.vncvltvred.menrva.core.textBox
import hex.vncvltvred.menrva.core.textStyleFaces
import hex.vncvltvred.menrva.gallery.GalleryCaptureKind
import hex.vncvltvred.menrva.gallery.PaletteSource
import hex.vncvltvred.menrva.gallery.PaletteSourceTooLarge
import hex.vncvltvred.menrva.gallery.captureGallerySource
import hex.vncvltvred.menrva.ui.CameraCaptureCoordinator
import hex.vncvltvred.menrva.ui.CameraCaptureRequest
import hex.vncvltvred.menrva.ui.CameraPurpose
import hex.vncvltvred.menrva.ui.PalettePickCoordinator
import hex.vncvltvred.menrva.ui.PalettePickKind
import hex.vncvltvred.menrva.ui.GalleryPickCoordinator
import hex.vncvltvred.menrva.ui.GalleryPickDestination
import hex.vncvltvred.menrva.ui.GalleryPickKind
import hex.vncvltvred.menrva.ui.GalleryPickRequest
import hex.vncvltvred.menrva.ui.CanvasAboutWrites
import hex.vncvltvred.menrva.ui.CanvasInfoOwner
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** The eyedropper's ring at window pixel ([x], [y]), with the colour under it (0xRRGGBB) once read. */
data class PickRing(val x: Float, val y: Float, val rgb: Int?)

/** What is open over the canvas: one panel at a time, as on the phone. */
enum class Panel { Brushes, Studio, Layers, Colours, Adjustments, Selection, Transform, Actions }

/**
 * Mini's state: the gallery of the artworks in the app's own folder, the artwork open on the
 * canvas (which outlives configuration changes), and what the interface shows over it. What the
 * canvas does is the core's: this only forwards and reads it back.
 */
class MiniViewModel(app: Application) : AndroidViewModel(app) {
    internal val cameraCaptures = CameraCaptureCoordinator()
    internal val palettePicks = PalettePickCoordinator()
    internal val galleryPicks = GalleryPickCoordinator<GalleryCreationDestination> { it.destroy() }

    // (a stack emptied stays, "0 artworks", as the phone keeps it)
    private val store = ArtworkStore.openKeepingEmptyStacks(File(app.filesDir, "artworks").path)
    private val prefs = MiniPrefs(app)

    /** Where the brush libraries are kept. */
    private val brushesDir = File(app.filesDir, "brushes").path

    /** The brush library, kept as it changes. */
    private val keepBrushes = MiniKeepBrushes(brushesDir, viewModelScope) { tellSaving(tr("The brush library couldn't be kept. The storage may be full.")) }

    /** The open canvas's brush library changed (a brush, a set or a library made, edited, renamed or deleted): kept, and what shows read again. */
    fun libraryChanged() {
        session?.let(keepBrushes::changed)
        changed()
    }

    /** A native library rename is itself durable on success. Refresh its
     * title from the actual index, and never make a failed rename a keep. */
    internal fun renameLibrary(s: CanvasSession, id: ULong, expected: String, typed: String) {
        if (session !== s) return
        when (renameReviewedLibrary(s, id, expected, typed)) {
            LibraryRenameResult.Unchanged -> Unit
            LibraryRenameResult.Renamed -> revision++
            LibraryRenameResult.Refused -> {
                revision++
                tell(tr("The library couldn't be renamed."))
            }
        }
    }

    /** The plugins: the one store both interfaces use, so a switch keeps them, whether each is on and their settings. */
    val plugins = MiniPlugins(
        hex.vncvltvred.menrva.canvas.PluginStore.plugins(app),
        hex.vncvltvred.menrva.canvas.PluginStore.prefs(app),
    ) { line -> hex.vncvltvred.menrva.AppLog.w("import", line) }

    /** The plugin store (Actions › Plugins › Browse plugins): its downloads offered on the import question a file gets, installed as an import is. */
    val pluginBrowse = hex.vncvltvred.menrva.canvas.PluginBrowse(
        hex.vncvltvred.menrva.canvas.PluginStore.registry(app),
        viewModelScope,
        tell = { tell(it) },
        offered = { o -> alert = AlertShown(o.name, o.message, tr("Install"), danger = false) { acceptStorePlugin() } },
        installed = { plugins.filesKept() },
        keepOff = { key -> hex.vncvltvred.menrva.canvas.PluginValues.keepOffNow(hex.vncvltvred.menrva.canvas.PluginStore.prefs(app), key) },
    ).also { it.start() }

    /** The store's download offered, accepted: installed (off), and shows at once. */
    fun acceptStorePlugin() {
        pluginBrowse.accept()?.let { tell(it) }
    }

    /** Remove on a plugin's store page: asked as on its card. */
    fun askRemoveStorePlugin(id: String) {
        plugins.list.firstOrNull { it.id == id }?.let { askRemovePlugin(this, it) }
    }

    /** Version 2 plugins' asks for files picked or saved (files.pick, files.save): the system's pickers (the activity sets their opener), one at a time, each answered once, off the main thread. */
    val pluginFiles = hex.vncvltvred.menrva.canvas.PluginFilePicks<android.net.Uri> { ask, uris -> viewModelScope.launch(Dispatchers.IO) { pluginFileHands.answer(ask, uris) } }
    private val pluginFileHands by lazy { hex.vncvltvred.menrva.canvas.PluginFileHands(getApplication(), plugins.plugins) }

    /** A plugin's ask for files: the system's picker shown on the main thread, or the clipboard's pictures taken. */
    private fun askPluginFile(ask: hex.vncvltvred.menrva.canvas.PluginFileAsk): Boolean {
        val pick = (ask as? hex.vncvltvred.menrva.canvas.PluginFileAsk.Pick)?.pick
        if (pick?.from == hex.vncvltvred.menrva.core.PluginPickFrom.CLIPBOARD) {
            viewModelScope.launch(Dispatchers.IO) { pluginFileHands.answer(ask, pluginFileHands.clipboardPictures()) }
        } else {
            viewModelScope.launch { pluginFiles.ask(ask) }
        }
        return true
    }

    /** Opens the system's folder picker for a plugin's ask (the activity's), true if it opened; none while there is no activity. */
    var openPluginFolderPicker: (() -> Boolean)? = null
    private var pluginFolderAsk: Pair<String, ULong>? = null

    /** The strokes' sound (a plugin's), played while an artwork is open, its canvas shows and the app is in front (made before the plugins can be heard to change). */
    private val strokeSound = hex.vncvltvred.menrva.canvas.StrokeSound()

    /**
     * Whether a plugin makes the strokes' sound, as last asked: only then does a hovering pen tell
     * the canvas where it is (each hover would otherwise wait on the canvas for nothing).
     */
    var strokeSoundOn = false
        private set

    /** How many Reference windows may be open at once, as the plugins on say (the `reference_windows` hook); 1 without one. */
    var referenceWindowsAllowed by mutableIntStateOf(1)
        private set

    init {
        // every change: the open canvas goes by the plugins again (brush engines, layer kinds, filters, hooks)
        plugins.changed = {
            session?.let { s ->
                plugins.apply(s)
                changed()
            }
            followStrokeSound()
            referenceWindowsAllowed = referenceWindowsLet(plugins.plugins)
            // the plugin store's cards and page say whether each is installed, and on
            pluginBrowse.follow(plugins.list, plugins.restricted)
        }
        plugins.plugins.usePlatform(
            hex.vncvltvred.menrva.canvas.AndroidPluginPlatform(
                wakeUp = { viewModelScope.launch { pluginsWoke() } },
                askFolder = { plugin, request -> viewModelScope.launch { askPluginFolder(plugin, request) }; true },
                askFile = ::askPluginFile,
            ),
        )
    }

    /** What version 2 plugins changed off this thread: their panel, the controls they set, and the app's commands they ran (QuickMenu's). */
    private fun pluginsWoke() {
        plugins.ran()
        session?.takeFailure()?.let { tell(it) }
        for (command in plugins.plugins.takeCommands()) {
            if (command is hex.vncvltvred.menrva.core.AppCommand.Quick) runQuick(command.action)
        }
        if (session != null) changed()
    }

    /** A plugin's action [key] run on the artwork, off the main thread (it may take seconds): Actions closes so what it does shows. */
    fun runPluginAction(key: String) {
        val s = session ?: return
        panel = null
        viewModelScope.launch {
            withContext(Dispatchers.Default) { runCatching { plugins.plugins.runAction(key, s) } }
            plugins.ran()
            // (left meanwhile: the session is closed)
            if (session !== s) return@launch
            s.takeFailure()?.let { tell(it) }
            changed()
        }
    }

    /** Row [row] of a plugin's panel touched with [value], told to it off the main thread. */
    fun touchPluginPanel(row: Int, value: Float) {
        val s = session ?: return
        viewModelScope.launch {
            withContext(Dispatchers.Default) { runCatching { plugins.plugins.panelTouched(row.toUInt(), value, s) } }
            plugins.ran()
            if (session !== s) return@launch
            s.takeFailure()?.let { tell(it) }
            changed()
        }
    }

    /** Asks about the plugin file at [uri] from [from]: nothing in it runs until it is accepted; one that can't come in logs why in one line and is told. */
    fun offerPlugin(uri: android.net.Uri, from: String = "the Plugins page's Import (picker)") { // i18n: literal (where it came from, for the log)
        val app: Application = getApplication()
        viewModelScope.launch {
            val most = hex.vncvltvred.menrva.core.pluginFileMostBytes().toLong() + 1
            val read = withContext(Dispatchers.IO) {
                val bytes = runCatching {
                    app.contentResolver.openInputStream(uri)?.use { input ->
                        val out = java.io.ByteArrayOutputStream()
                        val chunk = ByteArray(64 * 1024)
                        while (out.size() < most) {
                            val n = input.read(chunk)
                            if (n < 0) break
                            out.write(chunk, 0, n)
                        }
                        out.toByteArray()
                    }
                }.getOrNull()
                val size = runCatching { app.contentResolver.openAssetFileDescriptor(uri, "r")?.use { it.length.takeIf { l -> l >= 0 } } }.getOrNull()
                Triple(bytes, providedName(app, uri), size to (readHead(app, uri, 32) ?: ByteArray(0)))
            }
            val (bytes, name, facts) = read
            plugins.offerFile(bytes, from) { why -> refusedLine(from, name, facts.first, facts.second, why) }?.let { tell(it) }
            // nothing in it runs until it is accepted; a tap beside the question keeps it out
            plugins.offer?.let { o -> alert = AlertShown(o.name, o.message, tr("Import"), danger = false) { acceptPlugin() } }
        }
    }

    /** Safe mode's question: start with the plugins that were running off (kept off), or as usual. */
    private fun askSafeMode(o: hex.vncvltvred.menrva.core.SafeModeOffer) {
        alert = AlertShown(
            tr("Start with plugins off?"), o.message, tr("Turn off"), danger = false,
            other = tr("Keep on"), onOther = { plugins.answerSafeMode(false) },
        ) { plugins.answerSafeMode(true) }
    }

    /** The plugin offered, accepted: it is imported and shows at once. */
    fun acceptPlugin() {
        plugins.accept()?.let { tell(it) }
    }

    /** A version 2 plugin asked for a folder (files.pick_folder): the system's folder picker, one at a time; what is picked, or nothing, always goes back. */
    private fun askPluginFolder(plugin: String, request: ULong) {
        if (pluginFolderAsk != null) {
            plugins.plugins.folderPicked(plugin, request, null, "")
            return
        }
        pluginFolderAsk = plugin to request
        if (openPluginFolderPicker?.invoke() != true) pluginFolderPicked(null)
    }

    /** The folder picked at [tree] for the plugin that asked (none: cancelled): its permission kept, then granted to the plugin. */
    fun pluginFolderPicked(tree: android.net.Uri?) {
        val (plugin, request) = pluginFolderAsk ?: return
        pluginFolderAsk = null
        val app: Application = getApplication()
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                val kept = tree != null && runCatching { app.contentResolver.takePersistableUriPermission(tree, hex.vncvltvred.menrva.canvas.SystemFolders.KEPT) }.isSuccess
                if (kept && tree != null) {
                    plugins.plugins.folderPicked(plugin, request, tree.toString(), hex.vncvltvred.menrva.canvas.SystemFolders.shownName(app, tree) ?: tr("Folder"))
                } else {
                    plugins.plugins.folderPicked(plugin, request, null, "")
                }
            }
            plugins.read()
        }
    }

    /**
     * A picture or a sound picked at [uri] for a plugin's file control [file] (as it [PluginFile.accepts]): read off
     * the main thread (a sound Android can play, a minute of it at most), then kept with the plugin; told if it can't be used.
     */
    fun pickPluginFile(file: hex.vncvltvred.menrva.core.PluginFile, uri: android.net.Uri) {
        val app: Application = getApplication()
        val picture = file.accepts == hex.vncvltvred.menrva.core.PluginFileKind.PICTURE
        viewModelScope.launch {
            val kept = withContext(Dispatchers.IO) {
                val name = providedName(app, uri)
                if (picture) {
                    val bytes = runCatching { app.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() ?: return@withContext false
                    plugins.keepPicture(file.key, name ?: tr("Picture"), bytes)
                } else {
                    val wav = hex.vncvltvred.menrva.canvas.decodedSound(app, uri) ?: return@withContext false
                    plugins.keepSound(file.key, name ?: tr("Recording"), wav)
                }
            }
            if (kept) plugins.filesKept() else tell(if (picture) tr("This picture couldn't be used. Pick a PNG or a JPEG.") else tr("This sound couldn't be used."))
        }
    }

    /** The texture control whose Textures sheet is open (its key), over the card or the panel that showed it. */
    var texturesFor by mutableStateOf<String?>(null)

    /** The plugin colour whose wheel is open, over the card or the panel that showed it. */
    var colourFor by mutableStateOf<PluginColourAsked?>(null)

    /** The app's grains a texture control offers, in the order of their values (the first, Blank, for none), with their pictures: read once, off the main thread; empty until then. */
    var textureGrains by mutableStateOf<List<Pair<String, ImageBitmap?>>>(emptyList())
        private set
    private var textureGrainsRead = false

    fun readTextureGrains() {
        if (textureGrainsRead) return
        textureGrainsRead = true
        viewModelScope.launch {
            textureGrains = withContext(Dispatchers.Default) {
                runCatching { hex.vncvltvred.menrva.core.sourceLibrary(true).map { it.name to greyPicture(it.pixels) } }.getOrDefault(emptyList())
            }
        }
    }

    /** A picture picked at [uri] into a plugin's file control [file], then chosen for its texture control [texture] as [value]; told if it can't be used. */
    fun pickPluginTexture(texture: String, file: String, value: Int, uri: android.net.Uri) {
        val app: Application = getApplication()
        viewModelScope.launch {
            val kept = withContext(Dispatchers.IO) {
                val bytes = runCatching { app.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() ?: return@withContext false
                plugins.keepPicture(file, providedName(app, uri) ?: tr("Picture"), bytes)
            }
            if (!kept) tell(tr("This picture couldn't be used. Pick a PNG or a JPEG.")) else if (!plugins.setTexture(texture, value)) plugins.filesKept()
        }
    }

    /** A folder picked at [tree] for a plugin's folder control [key]: its permission kept, then kept with the plugin; told if it can't be used. */
    fun pickPluginFolder(key: String, tree: android.net.Uri) {
        val app: Application = getApplication()
        viewModelScope.launch {
            val kept = withContext(Dispatchers.IO) {
                runCatching { app.contentResolver.takePersistableUriPermission(tree, hex.vncvltvred.menrva.canvas.SystemFolders.KEPT) }
                    .onFailure { Log.e(TAG, "keeping a folder's permission", it) }
                    .isSuccess && plugins.keepFolder(key, tree.toString(), hex.vncvltvred.menrva.canvas.SystemFolders.shownName(app, tree) ?: tr("Folder"))
            }
            if (kept) plugins.filesKept() else tell(tr("This folder couldn't be used."))
        }
    }

    var screen by mutableStateOf<MiniScreen>(MiniScreen.Gallery)
        private set

    var items by mutableStateOf<List<GalleryItem>>(emptyList(), referentialEqualityPolicy())
        private set

    var galleryListingPending by mutableStateOf(false)
        private set
    var galleryListingIncomplete by mutableStateOf(false)
        private set
    var galleryVisit by mutableStateOf(Any())
        private set
    var galleryRowsOwner by mutableStateOf(Any())
        private set
    private val galleryListings = MiniGalleryListingOwner()

    /** Clone is open: the cluster's Paint button shows its glyph, lit. */
    var cloning by mutableStateOf(false)

    /** The stack the gallery shows the artworks of (a tap on its cell); none: the gallery itself. */
    var openStack by mutableStateOf<GalleryItem?>(null)
        private set

    private fun beginGalleryListing(): MiniGalleryListingOwner.Request? {
        val request = galleryListings.begin(galleryVisit, openStack?.dir, screen, session) ?: return null
        galleryListingPending = true
        return request
    }

    private fun invalidateGalleryListing() {
        galleryListings.invalidate()
        galleryListingPending = false
    }

    private fun publishGalleryItems(rows: List<GalleryItem>) {
        closeGallerySwipePopup(gallerySwipeOwner.shown)
        galleryRowsOwner = Any()
        items = rows
    }

    /** A retained row callback belongs to the exact published list. */
    internal fun ownsGalleryRow(owner: Any, item: GalleryItem): Boolean =
        screen == MiniScreen.Gallery && session == null && galleryRowsOwner === owner &&
            items.any { it === item }

    /** Review the native source off Main on the actual explicit row tap,
     * not at confirmation time, and never publish it into a different list. */
    internal fun reviewGalleryRow(owner: Any, item: GalleryItem, accepted: (GalleryMobilePick?) -> Unit) {
        val entry = item.nativeEntry
        if (!ownsGalleryRow(owner, item) || entry == null) {
            accepted(null)
            return
        }
        viewModelScope.launch {
            // A cancelled withContext can discard its returned value. Keep
            // the native acquisition in our own slot until Main takes it.
            val pending = java.util.concurrent.atomic.AtomicReference<GalleryMobilePick?>()
            try {
                withContext(Dispatchers.IO) {
                    pending.set(runCatching { store.captureMobileGalleryPick(entry) }
                        .onFailure { Log.e(TAG, "reviewing gallery row", it) }.getOrNull())
                }
                if (!ownsGalleryRow(owner, item)) {
                    accepted(null)
                } else {
                    val review = pending.getAndSet(null)
                    if (review == null) tell(tr("the folder can't be read"))
                    accepted(review)
                }
            } finally {
                pending.getAndSet(null)?.destroy()
            }
        }
    }

    internal fun ownsGalleryPicks(owner: Any, picks: List<MiniGalleryPicked<GalleryMobilePick>>): Boolean {
        if (picks.isEmpty() || screen != MiniScreen.Gallery || session != null || galleryRowsOwner !== owner) return false
        val rows = items.associateBy { it.dir }
        return picks.all { rows[it.item.dir] === it.item }
    }

    internal fun previewGalleryArtworks(owner: Any, picks: List<MiniGalleryPicked<GalleryMobilePick>>, accepted: (List<GalleryItem>) -> Unit) {
        if (!ownsGalleryPicks(owner, picks)) return
        val byDir = picks.associateBy { it.item.dir }
        val ordered = items.mapNotNull { byDir[it.dir] }
        val batch = MiniGalleryPickBatch.borrow(ordered) ?: return
        batch.launchIn(viewModelScope) { held ->
            val current = withContext(Dispatchers.IO) { held.all { store.mobileGalleryPickCurrent(it.native) } }
            if (current && ownsGalleryPicks(owner, picks)) {
                accepted(held.flatMap { if (it.item.isStack) it.item.artworks else listOf(it.item) })
            } else if (ownsGalleryPicks(owner, picks)) {
                tell(tr("the folder can't be read"))
            }
        }
    }

    /** Only the immutable admitted folder goes to IO. Changing route and
     * showing or declaring the listing incomplete are Main-only actions. */
    private suspend fun readGalleryListing(request: MiniGalleryListingOwner.Request) {
        val page = withContext(Dispatchers.IO) {
            runCatching {
                val listing = store.listWithStatus(request.folder)
                MiniGalleryPage(galleryItems(listing.entries), listing.complete, listing.emptyStack, listing.missingStack)
            }.onFailure { Log.e(TAG, "reading the gallery", it) }.getOrNull()
        }
        val outcome = galleryListings.finish(request, galleryVisit, openStack?.dir, screen, session, page) ?: return
        galleryListingPending = false
        when (outcome) {
            MiniGalleryListingOwner.Outcome.ReturnToRoot -> navigateGallery(null)
            MiniGalleryListingOwner.Outcome.Unreadable -> galleryListingIncomplete = true
            is MiniGalleryListingOwner.Outcome.Show -> {
                galleryListingIncomplete = outcome.incomplete
                publishGalleryItems(outcome.rows)
            }
        }
    }

    /** An accepted mutation refreshes the then-visible page, never the folder
     * which was showing when the earlier mutation began. */
    private suspend fun refreshAfterGalleryMutation() {
        beginGalleryListing()?.let { readGalleryListing(it) }
    }

    /** Called on Main at operation admission, not by a delayed decode or each batch member. */
    private fun creationDestination(): GalleryCreationDestination? =
        store.captureNewArtworkDestination(openStack?.dir)

    /** A failed allocation must not leak the newly constructed native session or open a blank path. */
    private fun reserveNewSession(destination: GalleryCreationDestination, make: () -> CanvasSession): Pair<CanvasSession, String> {
        val created = make()
        try {
            return created to store.reserveNewArtwork(destination)
        } catch (failure: Exception) {
            created.close()
            throw failure
        }
    }

    private fun startNew(
        then: () -> Unit = {}, failed: () -> Unit = { tell(tr("This artwork couldn't be saved.")) },
        picked: GalleryPickDestination<GalleryCreationDestination>? = null, make: () -> CanvasSession,
    ) {
        if (busy || session != null || earlierCopyBusy) {
            picked?.close()
            if (picked != null) failed()
            return
        }
        val destination = if (picked != null) picked.take() else creationDestination()
        if (destination == null) {
            tell(tr("the folder can't be read"))
            return
        }
        start(then, failed, settled = { destination.destroy() }) {
            reserveNewSession(destination, make)
        }
    }

    /** The open artwork's session, while [screen] is the canvas. */
    var session by mutableStateOf<CanvasSession?>(null)
        private set

    /** Opening or making an artwork: further taps wait. */
    var busy by mutableStateOf(false)
        private set

    /** The light interface (Actions › Prefs); off, the interface is dark. */
    var lightInterface by mutableStateOf(prefs.lightInterface)
        private set

    /** The side bar's lower slider shows (Actions › Prefs). */
    var pressureSlider by mutableStateOf(prefs.pressureSlider)
        private set

    var rightHanded by mutableStateOf(prefs.rightHanded)
        private set

    /** Project canvas (Actions › Prefs): the artwork alone on a second display while one is connected. */
    var projectCanvas by mutableStateOf(prefs.projectCanvas)
        private set

    /** Brush cursor (Actions › Prefs): the brush's outline under the finger while it paints. */
    var brushCursor by mutableStateOf(prefs.brushCursor)
        private set

    /** Where the brush cursor shows, while it does. */
    var cursor by mutableStateOf<BrushCursorAt?>(null)
        private set

    // The picker and its tab outlive a rotation, like a palette name being typed in it.
    internal var backgroundPick by mutableStateOf<BackgroundPick?>(null)
        private set

    internal fun pickBackground(s: CanvasSession) {
        if (session !== s || panel != Panel.Layers || backgroundPick != null) return
        val bg = s.background()
        backgroundPick = BackgroundPick(s, rgbOf(listOf(bg.r, bg.g, bg.b)))
    }

    internal fun endBackgroundPick(pick: BackgroundPick) {
        if (backgroundPick !== pick) return
        backgroundPick = null
        if (pick.tab == ColourTab.Palettes) palettes.finishActiveRename()
        if (pick.finish(session)) changed()
    }

    /** The panel open over the canvas, if any. Edits close on actual transitions, not view disposal. */
    private var shownPanel by mutableStateOf<Panel?>(null)
    var panel: Panel?
        get() = shownPanel
        private set(value) {
            val closesStudio = shownPanel == Panel.Studio && value != Panel.Studio
            val closesPaletteRename = shownPanel == Panel.Colours && value != Panel.Colours
            if (closesPaletteRename) palettes.finishActiveRename()
            if (value != Panel.Layers) backgroundPick?.let(::endBackgroundPick)
            shownPanel = value
            if (closesStudio) studioVisits.current(session)?.let {
                if (finishStudioVisit(it, StudioExit.PanelClose)) libraryChanged()
            }
        }

    /** The tool cluster shows both rows. */
    var clusterExpanded by mutableStateOf(false)

    /** The message bar's words (a bold verb, then what it did), while it shows. */
    var message by mutableStateOf<Pair<String, String>?>(null)
        private set

    /** The notice over either screen (see [NoticeCard]): a save or the graphics gone wrong, while it shows. */
    var notice by mutableStateOf<Notice?>(null)
        private set
    private var notices = 0L

    /** Tells [words] in the notice, in place of any there. */
    fun tell(words: String) {
        notice = Notice(words, ++notices)
    }

    /** The notice [n] has been read (or tapped away). */
    fun noticeGone(n: Notice) {
        if (notice == n) notice = null
    }

    /** Bumped whenever the canvas changes in a way the interface reads back (tool, brush, layers, colour). */
    var revision by mutableIntStateOf(0)
        private set

    /** Bumped after every touch on the canvas: what sits on it in window pixels (the pucks) is placed again. */
    var viewTick by mutableIntStateOf(0)
        private set

    /**
     * The brush colour, the masks' and the second colour: one store for the app, the full
     * interface's too (the core's, in the app's `colour` file), so a switch between the two keeps
     * them, and so does the next start. Each canvas opens on them; a change is kept as it is heard of.
     */
    private val keptColours = hex.vncvltvred.menrva.core.KeptColours.shared(File(app.filesDir, "colour").path)

    /** The brush colour (0xRRGGBB) the open canvas was given, or last kept with: a change from it is kept. */
    private var keptRgb = -1

    private var secondaryState by mutableIntStateOf(secondRgbOf(keptColours.second()))

    /** The secondary colour (0xRRGGBB), the swatch beside the colour in use; kept with the others. */
    var secondary: Int
        get() = secondaryState
        set(v) {
            secondaryState = v
            keptColours.keepSecond(keptOfSecond(v))
        }

    /** The new-canvas sheet is open over the gallery. */
    var newCanvasOpen by mutableStateOf(false)

    /** Canvas presets made in the custom canvas editor (after the standard ones), and the editor open. */
    private val presetStore = PresetStore(app)
    var userPresets by mutableStateOf(presetStore.presets())
        private set
    var customCanvasOpen by mutableStateOf(false)
        private set

    /** The new-canvas sheet's +: the custom canvas editor. */
    fun openCustomCanvas() {
        customCanvasOpen = true
    }

    /** The editor's Cancel: back to the gallery, the new-canvas sheet closed too. */
    fun closeCustomCanvas() {
        customCanvasOpen = false
        newCanvasOpen = false
    }

    /** What the editor opens with: the last canvas made in it. */
    fun customCanvasStart(): CanvasPreset = presetStore.start()

    /** The editor's Done: [p] kept as a preset at the end of the list, and made into an artwork (its background, profile and time-lapse settings too). */
    fun finishCustomCanvas(p: CanvasPreset) {
        closeCustomCanvas()
        userPresets = userPresets + p
        presetStore.keep(userPresets, p)
        val bg = p.background.toInt()
        val rgb = listOf(((bg shr 16) and 255) / 255f, ((bg shr 8) and 255) / 255f, (bg and 255) / 255f)
        startNew(then = { timeLapse.setSettings(hex.vncvltvred.menrva.core.TimeLapseSettings(p.timeLapseResolution, p.timeLapseQuality, p.timeLapseHevc)) }) {
            val s = CanvasSession.newCustomUntitled(presetWidth(p).coerceAtLeast(1u), presetHeight(p).coerceAtLeast(1u), p.dpi, rgb, !p.backgroundHidden)
            s.setNewProfile(p.profile)
            s
        }
    }

    private var messageJob: Job? = null

    /** The artwork's Reference window (Actions › Canvas › Reference). */
    val reference = MiniReference(viewModelScope, app)

    /** The Reference windows opened besides the artwork's own, in order (1 on), while a plugin lets several be open. */
    val moreReferences = mutableStateListOf<MiniReference>()

    /** Every Reference window: the artwork's own first. */
    val references: List<MiniReference> get() = listOf(reference) + moreReferences

    /** The Reference windows the artwork [s] has besides its own, as it left them (none: [s] null, no artwork open). */
    private fun readMoreReferences(s: CanvasSession?) {
        moreReferences.forEach { it.close() }
        moreReferences.clear()
        if (s == null) return
        val count = runCatching { s.referenceWindowCount().toInt() }.getOrDefault(1)
        for (i in 1 until count) moreReferences.add(MiniReference(viewModelScope, getApplication(), i).also { it.open(s) })
    }

    /** Another Reference window, opened by [from]'s +: a little down and right of it, showing the canvas, while a plugin lets more be open. */
    fun addReference(from: MiniReference) {
        val s = session ?: return
        if (references.size >= referenceWindowsAllowed) return
        val index = runCatching { s.addReferenceWindow(referenceAdded(from.state())) }.getOrNull() ?: return
        moreReferences.add(MiniReference(viewModelScope, getApplication(), index.toInt()).also { it.open(s) })
    }

    /** [w]'s Close: the artwork's own hides (Reference off); one opened besides it goes, its picture with it. */
    fun closeReference(w: MiniReference) {
        if (w.index == 0) return w.changeOn(false)
        val s = session ?: return
        runCatching { s.removeReferenceWindow(w.index.toUInt()) }
        // those after it each take the index before theirs: read again as the artwork has them
        readMoreReferences(s)
    }

    /** The artwork's time-lapse, and its replay open over everything (Actions › Video). */
    val timeLapse = MiniTimeLapse(viewModelScope)

    /** Actions › Share: the exports of the open artwork and what is open of them. */
    val exports = MiniExports(viewModelScope, app) { bold, rest -> say(bold, rest) }.also { it.dirOf = { (screen as? MiniScreen.Canvas)?.dir } }
    var replaying by mutableStateOf(false)

    /** Text being edited (Add text, a text layer's Edit Text), its edit menu and Edit style's sheet. */
    val text = MiniTextEdit(viewModelScope, app).also { t ->
        t.ended = { changed() }
        t.said = { bold, rest -> say(bold, rest) }
    }

    /** The palettes, kept by the shared core (Colours › Palettes). */
    val palettes = MiniPaletteStore(viewModelScope, app) { bold, rest -> say(bold, rest) }

    /** The gradients Gradient Map maps by, kept as the tablet keeps them. */
    val gradients: Gradients = Gradients.open(File(app.filesDir, "gradients.json").path)

    /** The colours painted with lately, newest first (Colours › History), kept as the tablet keeps them. */
    val colourHistory: hex.vncvltvred.menrva.core.ColourHistory =
        hex.vncvltvred.menrva.core.ColourHistory.open(File(app.filesDir, "colour-history.json").path)
    var history by mutableStateOf(colourHistory.colours().map { it.toInt() })
        private set

    /** History's Clear: the row empties at once. */
    fun clearHistory() {
        colourHistory.clear()
        history = emptyList()
    }

    /** A colour chosen where choosing counts as using it (the onion skins', a gradient stop's): to History's front. */
    fun usedColour(rgb: Int) {
        colourHistory.used((rgb and 0xFFFFFF).toUInt())
        history = colourHistory.colours().map { it.toInt() }
    }

    /** The menu open over everything, if any, and the alert asking before something goes. */
    private val gallerySwipeOwner = MiniGallerySwipeOwner<GalleryMobilePick>()
    private var shownMenu by mutableStateOf<MenuShown?>(null, referentialEqualityPolicy())
    private var shownAlert by mutableStateOf<AlertShown?>(null, referentialEqualityPolicy())
    var menu: MenuShown?
        get() = shownMenu
        set(value) {
            if (value !== shownMenu) gallerySwipeOwner.retire(shownMenu)
            shownMenu = value
        }
    var alert: AlertShown?
        get() = shownAlert
        set(value) {
            if (value !== shownAlert) gallerySwipeOwner.retire(shownAlert)
            shownAlert = value
        }

    internal fun showGallerySwipeMenu(owner: Any, host: Any, picks: List<MiniGalleryPicked<GalleryMobilePick>>, shown: MenuShown): Boolean {
        if (!ownsGalleryPicks(owner, picks)) return false
        closeGallerySwipePopup(gallerySwipeOwner.shown)
        menu = shown
        gallerySwipeOwner.hold(shown, host, picks)
        return true
    }

    internal fun showGallerySwipeAlert(owner: Any, host: Any, picks: List<MiniGalleryPicked<GalleryMobilePick>>, shown: AlertShown): Boolean {
        if (!ownsGalleryPicks(owner, picks)) return false
        closeGallerySwipePopup(gallerySwipeOwner.shown)
        alert = shown
        gallerySwipeOwner.hold(shown, host, picks)
        return true
    }

    private fun closeGallerySwipePopup(shown: Any?) {
        if (shown == null) return
        if (menu === shown) menu = null
        if (alert === shown) alert = null
        gallerySwipeOwner.retire(shown)
    }

    internal fun retireGallerySwipePopup(host: Any) = closeGallerySwipePopup(gallerySwipeOwner.shownBy(host))

    internal fun chooseGalleryMenu(shown: MenuShown, choice: () -> Unit) {
        if (menu !== shown) return
        gallerySwipeOwner.dispatch(shown) {
            menu = null
            choice()
        }
    }

    internal fun chooseGalleryAlert(shown: AlertShown, choice: () -> Unit) {
        if (alert !== shown) return
        gallerySwipeOwner.dispatch(shown) {
            alert = null
            choice()
        }
    }

    private val dropPrefs = app.getSharedPreferences("transform", android.content.Context.MODE_PRIVATE)
    internal fun dropThreshold() = dropPrefs.getFloat("dropThreshold", 0.5f).takeIf { it.isFinite() }?.coerceIn(0f, 1f) ?: 0.5f

    private var dropJob: Job? = null
    internal var pouring by mutableStateOf(false)
        private set

    internal fun canDrop(s: CanvasSession): Boolean =
        session === s && screen is MiniScreen.Canvas && inFront && !busy && !leaving && !pouring &&
            !canvasTouching() && !text.editing && !guideEditing && !replaying && crop == null &&
            !shapeEditing && transformBox == null && playingPlace == null && !copyPasteOpen && !quick.open &&
            menu == null && alert == null && notice == null && !canvasInfoOpen && !frameOptionsOpen &&
            !animationSettingsOpen && plugins.panel == null && plugins.drawnPanel == null && plugins.webPanel == null &&
            texturesFor == null && colourFor == null && !delaysOpen && !brushScalingOpen && !pluginBrowse.windowOpen &&
            picking == null && exports.progress == null && exports.pdfFor == null && exports.animated == null &&
            (panel == null || closesAtCanvasTouch(panel))

    /** A lift, never a cancellation. Keep the drop and wait for any plugin before another edit or save. */
    internal fun dropColour(s: CanvasSession, at: Offset, rgb: Int, threshold: Float) {
        if (!canDrop(s) || panel != null) return
        s.whyUnpainted()?.let { say(tr("ColorDrop"), dropBlocked(it)); return }
        if (s.layers().any { it.current && it.text }) return askRasterize()
        pouring = true
        dropJob = viewModelScope.launch {
            try {
                val kept = withContext(Dispatchers.Default + kotlinx.coroutines.NonCancellable) {
                    pourColour(s, at, rgb, threshold)
                }
                if (kept && session === s) {
                    dropPrefs.edit().putFloat("dropThreshold", threshold).apply()
                    changed()
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                Log.e(TAG, "ColorDrop", failure)
                if (session === s) tell(tr("something went wrong"))
            } finally {
                pouring = false
            }
        }
    }

    /** Makes 0xRRGGBB the colour painted with. */
    fun useColour(rgb: Int) {
        val s = session ?: return
        s.setColor(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f)
        changed()
    }

    /** Completed once the canvas's view has let the open session's window go. */
    private var released = CompletableDeferred<Unit>()

    init {
        // where imported colour profiles are kept
        hex.vncvltvred.menrva.core.setProfileFolder(File(app.filesDir, "icc").path)
        // the fonts from the start: a text layer transformed is drawn again, though no text was edited yet
        viewModelScope.launch(Dispatchers.IO) { addTextFontsOnce(app) }
        refresh()
        galleryShown()
        // a time-lapse exported is copied to the folder a plugin keeps them in, if one does
        exports.timeLapseMade = { path, name -> plugins.videoExported(path, name) }
    }

    fun refresh() {
        val request = beginGalleryListing() ?: return
        viewModelScope.launch { readGalleryListing(request) }
    }

    /**
     * The gallery shows (as the app starts, comes back to the front on it, or a canvas closes):
     * what a plugin brings in from its folder comes in, off the main thread, and the gallery is read
     * again if anything came; a folder out of reach is told once. With no plugin bringing anything
     * in, nothing happens.
     */
    fun galleryShown() {
        viewModelScope.launch {
            val brought = withContext(Dispatchers.IO) { plugins.bringIn(store) } ?: return@launch
            if (brought.added + brought.updated + brought.copies > 0u) refresh()
            brought.notice?.let { tell(it) }
        }
    }

    fun changeLightInterface(on: Boolean) {
        lightInterface = on
        prefs.lightInterface = on
        session?.setLightInterface(on)
    }

    fun changePressureSlider(on: Boolean) {
        pressureSlider = on
        prefs.pressureSlider = on
        session?.setFingerPressure(on)
    }

    fun changeRightHanded(on: Boolean) {
        rightHanded = on
        prefs.rightHanded = on
    }

    fun changeProjectCanvas(on: Boolean) {
        projectCanvas = on
        prefs.projectCanvas = on
    }

    fun changeBrushCursor(on: Boolean) {
        brushCursor = on
        prefs.brushCursor = on
        if (!on && cursor != null) {
            cursor = null
            sendCursor(1f)
        }
    }

    /**
     * A finger at window pixel (x, y) painting a stamp [radius] across on the screen (none: not
     * painting, or gone), on a screen of [density] pixels a dp.
     */
    fun showCursor(x: Float, y: Float, radius: Float?, density: Float = 1f) {
        val now = brushCursorAt(brushCursor, x, y, radius)
        // the brush's own outline, traced once as a stroke begins (the brush can't change mid-stroke)
        if (now != null && cursor == null) cursorShape = runCatching { session?.brushOutline() }.getOrNull().orEmpty()
        if (now == cursor) return
        cursor = now
        sendCursor(density)
    }

    /**
     * The cursor as it now is, drawn by the canvas's own frames (the interface can't read the
     * canvas's surface): its line takes 1 - v² of the paint under it, so it shows over any paint.
     */
    private fun sendCursor(density: Float) {
        val outline = brushCursorOutline(cursor, cursorShape)
        runCatching { session?.setCursorOutline(outline, BrushCursorLine.Width.value * density) }
    }

    /** QuickMenu (Actions › Prefs): a finger's double tap on the canvas opens it. */
    var quickMenu by mutableStateOf(prefs.quickMenu)
        private set

    fun changeQuickMenu(on: Boolean) {
        quickMenu = on
        prefs.quickMenu = on
        if (!on) quick.close()
    }

    /** QuickMenu's menus (kept as the shared core keeps them) and what is open of them over the canvas. */
    val quick = MiniQuick(prefs.quickMenus, prefs.quickMenuActive, { saved, active ->
        prefs.quickMenus = saved
        prefs.quickMenuActive = active
    })

    /** A finger's double tap on the canvas: QuickMenu opens, when it is on. */
    fun openQuickMenu() {
        if (!quickMenu || session == null) return
        quick.openMenu()
    }

    /** An adjustment a QuickMenu button asked for: the Adjustments panel opens it at once. */
    var adjustAsked by mutableStateOf<hex.vncvltvred.menrva.core.Adjustment?>(null)

    /**
     * The current filter layer's settings asked for (it was just added, or its Filter Settings
     * tapped): the Adjustments panel opens them at once, as the core opens them ([filterLayerOpened]).
     */
    var filterLayerAsked by mutableStateOf<FilterLayerSettingsRequest?>(null)

    private fun retireFilterLayerSettingsRequest() {
        val retired = filterLayerAsked
        filterLayerAsked = null
        retired?.destroy()
    }

    /** A filter layer running plugin filter [id] added above the current layer, its settings opened at once. */
    fun addFilterLayer(id: String) {
        val s = session ?: return
        val added = runCatching { s.addFilterLayer(id) }.getOrDefault(0uL)
        changed()
        if (added != 0uL && session === s) openFilterLayerSettings(added, choose = false)
    }

    /** The settings of filter layer [layer] (made current), or of the current layer, opened in Adjustments. */
    fun openFilterLayerSettings(layer: ULong? = null, choose: Boolean = layer != null) {
        val s = session ?: return
        val request = s.captureFilterLayerSettings(layer, choose) ?: return
        retireFilterLayerSettingsRequest()
        filterLayerAsked = request
        open(Panel.Adjustments)
    }

    /** What follows layer [l]'s option once it ran on the canvas ([after]): its name edited in its row ([rename]), what it copied kept to paste, its text or filter opened, or the canvas read again. */
    fun layerOptionDone(l: hex.vncvltvred.menrva.core.LayerInfo, after: LayerOptionAfter, rename: () -> Unit) {
        when (after) {
            LayerOptionAfter.Rename -> rename()
            is LayerOptionAfter.Copied -> after.image?.let { clipboard = it }
            LayerOptionAfter.EditText -> editText(l)
            LayerOptionAfter.FilterSettings -> openFilterLayerSettings(l.id)
            LayerOptionAfter.Changed -> changed()
        }
    }

    /** Runs QuickMenu's button [slot] and closes it: its brush given to the tool, else its action ([runQuick]). */
    fun runQuickSlot(slot: Int) {
        val menu = quick.menu ?: return
        val a = menu.slots.getOrNull(slot) ?: return
        val key = menu.brushes.getOrElse(slot) { 0uL }
        quick.close()
        val s = session ?: return
        if (a == hex.vncvltvred.menrva.core.QuickAction.BRUSHES && key != 0uL) {
            val b = s.quickBrush(key)
            if (b != null && chooseBrush(s, quickKept, b.id)) {
                keepBrushes.chosen(s)
                changed()
                return
            }
        }
        runQuick(a)
    }

    /** What QuickMenu's button [slot] says: the brush's name when it is set to one still in the library, else its action's (none for No Action). */
    fun quickSlotLabel(slot: Int): String {
        val menu = quick.menu ?: return ""
        val a = menu.slots.getOrNull(slot) ?: return ""
        val key = menu.brushes.getOrElse(slot) { 0uL }
        if (a == hex.vncvltvred.menrva.core.QuickAction.BRUSHES && key != 0uL) {
            session?.quickBrush(key)?.let { return it.name }
        }
        return quickButtonLabel(a)
    }

    /** Set Action's pick of brush [brush] (its number): the button keeps its key (the library follows it about). */
    fun pickQuickBrush(brush: ULong) {
        val key = session?.quickBrushKeyById(brush) ?: 0uL
        if (key == 0uL) quick.closeSetAction() else quick.pick(hex.vncvltvred.menrva.core.QuickAction.BRUSHES, key)
    }

    /** What QuickMenu's buttons go back to: the brush before, the onion skin frames before they were turned off. */
    val quickKept = QuickKept()

    /** A brush chosen in the library (its number): the one before kept for Previous brush. */
    fun selectBrush(brush: ULong): Boolean {
        val s = session ?: return false
        return chooseBrush(s, quickKept, brush).also { if (it) keepBrushes.chosen(s) }
    }

    /** The library page's "+": a brush or set made, the studio open on a new brush. */
    val libraryAdding = LibraryAdding()
    private val studioVisits = StudioVisits(libraryAdding)

    /** The retained visit that the current Studio panel may draw. */
    internal fun studioVisit(s: CanvasSession): StudioVisit? =
        if (session === s && panel == Panel.Studio) studioVisits.current(s) else null

    /** Dispose of the native owner once, even if an obsolete view calls back later. */
    private fun finishStudioVisit(visit: StudioVisit, exit: StudioExit): Boolean {
        if (studioVisits.current(visit.session) !== visit) return false
        runCatching { studioVisits.finish(visit, exit) }.onFailure { Log.e(TAG, "closing the brush studio", it) }
        return true
    }

    internal fun closeStudio(visit: StudioVisit, keep: Boolean) {
        if (panel != Panel.Studio || studioVisits.current(session) !== visit) return
        val finished = finishStudioVisit(visit, if (keep) StudioExit.Done else StudioExit.Cancel)
        open(null)
        if (finished) libraryChanged()
    }

    /** "+" › Create new brush: a new brush at the top of set [set] (its number, if one is shown), opened in the studio; told why not if it can't be. */
    fun newBrush(set: ULong?) {
        val s = session ?: return
        libraryAdding.newBrush(s, set, ::tell) {
            libraryChanged()
            openStudio()
            // (a brush a plugin draws opens its plugin's studio instead: nothing for Cancel to throw away here)
            if (panel != Panel.Studio) libraryAdding.studioClosed(s, true)
        }
    }

    /** "+" › Create new set: a new set at the top of the library, shown. */
    fun newBrushSet() {
        val s = session ?: return
        libraryAdding.newSet(s)
        libraryChanged()
    }

    /** Layer opacity's button: the Layers sheet opens on this layer's opacity. */
    var opacityAsked by mutableStateOf<ULong?>(null)

    /** QuickShape on a stroke held still (QuickMenu's "QuickShape" turns it off and on); on at first. */
    /** Prefs' "3D painting with a finger": a finger paints on a 3D model, as a pen does. */
    var modelFingerPaint by mutableStateOf(prefs.modelFingerPaint)
        private set

    fun changeModelFingerPaint(on: Boolean) {
        modelFingerPaint = on
        prefs.modelFingerPaint = on
        session?.let { applyTouches(it) }
    }

    var quickShapeHold by mutableStateOf(prefs.quickShapeHold)
        private set

    /** Does what QuickMenu's button set to [a] does (QuickMenu closed). What Mini has no feature for yet does nothing (DEVIATIONS). */
    fun runQuick(a: hex.vncvltvred.menrva.core.QuickAction) {
        quick.close()
        val s = session ?: return
        val current = { s.layers().firstOrNull { it.current } }
        val run = quickRun(a)
        when (val after = quickCommand(run, s, quickKept) { now, mask -> colourHistory.swapPrevious(now, mask) }) {
            QuickAfter.Nothing -> Unit
            QuickAfter.Changed -> { changed(); return }
            QuickAfter.ViewSettles -> { followView(); return }
            QuickAfter.PickNext -> return
            QuickAfter.Frame -> { stopPlaying(); frameOptionsOpen = false; changed(); return }
            is QuickAfter.Opacity -> { opacityAsked = after.id; open(Panel.Layers); return }
            // the message bar, as an undo says its step: "Solo visibility" then "on"
            is QuickAfter.Told -> { say(after.words.substringBeforeLast(' '), after.words.substringAfterLast(' '), hex.vncvltvred.menrva.core.NoticeKind.DONE); changed(); return }
            QuickAfter.PaintColour -> { open(null); changed(); return }
            QuickAfter.ShapeHold -> {
                quickShapeHold = !quickShapeHold
                prefs.quickShapeHold = quickShapeHold
                applyTouches(s)
                return
            }
        }
        when (run) {
            QuickRun.NewLayer -> s.addLayer()
            QuickRun.FlipHorizontal -> s.flipCanvas(true)
            QuickRun.FlipVertical -> s.flipCanvas(false)
            QuickRun.ClearLayer -> s.clearLayer()
            QuickRun.MergeDown -> current()?.let { s.mergeDown(it.id) }
            QuickRun.DuplicateLayer -> current()?.let { s.duplicateLayer(it.id) }
            QuickRun.DeleteLayer -> current()?.let { s.deleteLayer(it.id) }
            QuickRun.LayerVisibility -> current()?.let { s.setLayerVisible(it.id, !it.visible) }
            QuickRun.Copy -> { copy(); return }
            QuickRun.CopyCanvas -> { copyAll(); return }
            QuickRun.Cut -> { cut(); return }
            QuickRun.Paste -> { paste(); return }
            QuickRun.Clipboard -> copyPasteOpen = true
            QuickRun.Undo -> { undo(); return }
            QuickRun.Redo -> { redo(); return }
            QuickRun.Paint -> { tapTool(ToolKind.PAINT); return }
            QuickRun.Smudge -> { tapTool(ToolKind.SMUDGE); return }
            QuickRun.Erase -> { tapTool(ToolKind.ERASE); return }
            QuickRun.Brushes -> { open(Panel.Brushes); return }
            QuickRun.Layers -> { open(Panel.Layers); return }
            QuickRun.Colours -> { open(Panel.Colours); return }
            QuickRun.Adjustments -> { open(Panel.Adjustments); return }
            QuickRun.Selection -> { open(Panel.Selection); return }
            QuickRun.Transform -> { open(Panel.Transform); return }
            QuickRun.Adjustment -> {
                adjustAsked = quickAdjustment(a) { hex.vncvltvred.menrva.core.quickActionAdjustment(it) }
                open(Panel.Adjustments)
                return
            }
            QuickRun.AddText -> { addText(); return }
            QuickRun.PressureSlider -> { changePressureSlider(!pressureSlider); return }
            QuickRun.ProjectCanvas -> { changeProjectCanvas(!projectCanvas); return }
            QuickRun.Reference -> { reference.changeOn(!reference.on); return }
            QuickRun.AnimationAssist -> { setAnimationAssist(animation == null || animation?.pages == true); return }
            QuickRun.PageAssist -> { setPageAssist(animation?.pages != true); return }
            QuickRun.FullScreen -> barsHidden = !barsHidden
            QuickRun.BrushScaling -> changeBrushScaling(!brushOnScreen)
            QuickRun.Guide2d -> { toggleGuideKind(GuideType.GRID); return }
            QuickRun.GuideIsometric -> { toggleGuideKind(GuideType.ISOMETRIC); return }
            QuickRun.GuidePerspective -> { toggleGuideKind(GuideType.PERSPECTIVE); return }
            QuickRun.GuideSymmetry -> { toggleGuideKind(GuideType.SYMMETRY); return }
            // done above by the shared core's commands (nothing to do: no layer, frame or brush before)
            else -> return
        }
        changed()
    }

    /** A guide's visibility button: the Drawing Guide on as [kind], or off if it already is that. */
    private fun toggleGuideKind(kind: GuideType) {
        val s = session ?: return
        val g = s.guide()
        if (g.on && g.kind == kind) return setGuideOn(false)
        if (!g.on) setGuideOn(true)
        chooseGuideKind(kind)
    }

    /** The brush cursor's shape: the brush's own outline (none for the round tip: a circle). */
    var cursorShape by mutableStateOf<List<List<Float>>>(emptyList())
        private set

    /** Opens [p], or closes it when it is open: one panel at a time. */
    fun toggle(p: Panel) = open(if (panel == p) null else p)

    /** Opens the brush studio on the current brush: a brush a plugin's brush engine draws opens that plugin's own studio instead. */
    fun openStudio() {
        session?.brushStudioAction()?.let {
            runPluginAction(it)
            return
        }
        open(Panel.Studio)
    }

    fun open(p: Panel?) {
        if (p != Panel.Adjustments) retireFilterLayerSettingsRequest()
        // text being edited is kept as another panel opens (Colours stays beside it: the letters chosen take its colour)
        if (p != null && textEndsFor(p)) text.end(true)
        if (p == Panel.Studio) {
            val s = session ?: return
            if (studioVisits.begin(s) == null) return
        }
        panel = p
        // what opens over a panel goes with it
        menu = null
        alert = null
        delaysOpen = false
        texturesFor = null
        colourFor = null
        pluginBrowse.closeWindow()
        brushScalingOpen = false
    }

    /**
     * The canvas changed: what the interface reads from it is read again. The time-lapse keeps it
     * as a frame unless [lapse] is off (a stroke still under way: one frame for each stroke, once
     * it ends, as the phone records).
     */
    fun changed(lapse: Boolean = true) {
        revision++
        session?.let(::keepColour)
        // a stroke's colour went into the history as it ended
        history = colourHistory.colours().map { it.toInt() }
        // text being edited, ended by something else done to the artwork, which kept it
        if (text.editing && session?.editingText() == null) text.end(true)
        // a colour picked while text is edited went to its letters chosen
        if (text.editing) text.reread()
        // drawing assist is the current layer's
        session?.let { s ->
            // (and showing or hiding the guide is a step undone and redone)
            if (guide != null) guide = s.guide()
            readAnimation(s)
        }
        // a stroke held still snapped to a shape, or the shape went (kept, undone)
        readShape(s = session)
        // a selection made or undone, a step of an open lasso taken back
        selecting.refresh()
        // the canvas as it now is, for the Reference windows and the time-lapse
        references.forEach { it.refresh() }
        if (lapse) timeLapse.record { say("Time-lapse", it) }
    }

    /** Time-lapse Replay opens over everything. */
    fun openReplay() {
        open(null)
        replaying = true
    }

    /** Actions › Video › Time-lapse Recording. */
    fun setTimeLapseRecording(on: Boolean) = timeLapse.changeRecording(on)

    /** What Canvas information's Video page reads of the time-lapse. */
    fun lapseFacts(): LapseFacts? = timeLapse.facts()

    /** Animation Assist (or Page Assist: [AnimationSettings.pages]) as the core keeps it; null while both are off. */
    var animation by mutableStateOf<AnimationSettings?>(null)
        private set

    /** The frames' layers; each place along the strip, its frame; the current frame; the place playing. */
    var animationFrameIds by mutableStateOf<List<ULong>>(emptyList())
        private set
    var animationPlaces by mutableStateOf<List<Int>>(emptyList())
        private set
    var currentFrame by mutableStateOf<Int?>(null)
        private set
    var playingPlace by mutableStateOf<Int?>(null)
        private set

    /** Animation Assist's Settings, or the current frame's options, open over its bar. */
    var animationSettingsOpen by mutableStateOf(false)
    var frameOptionsOpen by mutableStateOf(false)

    /** The frames' pictures on the strip, by layer. */
    val frameThumbs = mutableStateMapOf<ULong, ImageBitmap>()

    private var thumbJob: Job? = null
    private var playJob: Job? = null
    private val playLock = Any()
    private var playRound = 0

    /** Actions › Canvas › Animation Assist and Page Assist (one at a time: the core turns the other off). */
    fun setAnimationAssist(on: Boolean) {
        stopPlaying()
        session?.setAnimationAssist(on)
        changed()
    }

    fun setPageAssist(on: Boolean) {
        stopPlaying()
        session?.setPageAssist(on)
        changed()
    }

    private fun readAnimation(s: CanvasSession) {
        val a = s.animationSettings()
        animation = a
        if (a == null) {
            if (animationFrameIds.isNotEmpty() || playingPlace != null) {
                stopPlaying()
                animationFrameIds = emptyList()
                animationPlaces = emptyList()
                currentFrame = null
                frameThumbs.clear()
            }
            animationSettingsOpen = false
            frameOptionsOpen = false
            return
        }
        val ids = s.animationFrames()
        animationFrameIds = ids
        animationPlaces = s.animationSequence().map { it.toInt() }
        currentFrame = s.currentFrame()?.toInt()
        // the pictures read again a moment after the last change, off the main thread
        thumbJob?.cancel()
        thumbJob = viewModelScope.launch {
            delay(THUMBS_AFTER_MS)
            for (id in ids) {
                val t = withContext(Dispatchers.Default) { runCatching { s.frameThumbnail(id, FRAME_THUMB_SIDE) }.getOrNull()?.toImageBitmap() }
                if (session !== s) return@launch
                if (t != null) frameThumbs[id] = t
            }
        }
    }

    /** A place on the strip tapped: its frame becomes the current one; the current one's options open (Animation Assist). */
    fun tapPlace(place: Int) {
        stopPlaying()
        val frame = animationPlaces.getOrNull(place) ?: return
        if (frame == currentFrame && animation?.pages == false) {
            frameOptionsOpen = !frameOptionsOpen
            animationSettingsOpen = false
            return
        }
        frameOptionsOpen = false
        animationFrameIds.getOrNull(frame)?.let { session?.selectLayer(it) }
        changed()
    }

    /** Add Frame (New Page): a frame after the current one. */
    fun addFrame() {
        stopPlaying()
        frameOptionsOpen = false
        session?.addFrame()
        changed()
    }

    private fun currentFrameId(): ULong? = currentFrame?.let { animationFrameIds.getOrNull(it) }

    /** Add Frame held: a copy of the current frame after it. */
    fun duplicateCurrentFrame() {
        stopPlaying()
        duplicateFrame()
    }

    fun duplicateFrame() {
        frameOptionsOpen = false
        currentFrameId()?.let { session?.duplicateLayer(it) }
        changed()
    }

    fun deleteFrame() {
        frameOptionsOpen = false
        currentFrameId()?.let { session?.deleteLayer(it) }
        changed()
    }

    /** Whether another frame follows the current one (an in-between goes between the two). */
    fun frameBeforeLast(): Boolean = currentFrame?.let { it < animationFrameIds.size - 1 } ?: false

    /** A plugin's In-between: a frame it draws between the current one and the next, off the main thread; why not, if it can't. */
    fun addInbetween() {
        frameOptionsOpen = false
        val s = session ?: return
        val id = currentFrameId() ?: return
        viewModelScope.launch {
            val made = withContext(Dispatchers.Default) { runCatching { s.addInbetween(id) }.getOrNull() }
            if (session !== s) return@launch
            if (made == null) say(tr("In-between"), tr("goes between two frames of one layer each, with something drawn")) else changed()
        }
    }

    /** A plugin's action [key] from a frame's options, run with that frame's layer current. */
    fun runFrameAction(key: String) {
        frameOptionsOpen = false
        val id = currentFrameId() ?: return
        session?.selectLayer(id)
        runPluginAction(key)
    }

    /** Bumped as the hold changes, so its sheet reads it again. */
    var holdVersion by mutableIntStateOf(0)
        private set

    fun frameHold(): Int {
        holdVersion
        return currentFrameId()?.let { session?.frameHold(it)?.toInt() } ?: 0
    }

    /** The hold dragged to [frames]; [endFrameHold] makes the drag one undo step. */
    fun changeFrameHold(frames: Int) {
        val s = session ?: return
        val id = currentFrameId() ?: return
        s.changeFrameHold(id, frames.coerceIn(0, MAX_HOLD).toUInt(), false)
        animationPlaces = s.animationSequence().map { it.toInt() }
        holdVersion++
    }

    fun endFrameHold() {
        val s = session ?: return
        val id = currentFrameId() ?: return
        s.changeFrameHold(id, frameHold().toUInt(), true)
        changed()
    }

    /** A change on the Settings sheet (or the frame's options). */
    fun changeAnimation(f: (AnimationSettings) -> AnimationSettings) {
        val s = session ?: return
        val a = animation ?: return
        s.setAnimationSettings(f(a))
        animation = s.animationSettings()
    }

    fun togglePlaying() = if (playingPlace != null) stopPlaying() else play()

    /** Plays the frames in order, each on the beat at the frames per second set, as the playback says. */
    private fun play() {
        val s = session ?: return
        val a = animation ?: return
        val places = s.animationSequence().map { it.toInt() }
        val order = s.animationPlayedPlaces().map { it.toInt() }.filter { it in places.indices }
        if (order.isEmpty()) return
        animationSettingsOpen = false
        frameOptionsOpen = false
        playJob?.cancel()
        val played = synchronized(playLock) { ++playRound }
        playJob = viewModelScope.launch {
            var at = 0
            var step = 1
            var due = SystemClock.uptimeMillis().toDouble()
            while (true) {
                val place = order[at]
                playingPlace = place
                val frame = places[place]
                withContext(Dispatchers.Default) {
                    synchronized(playLock) { if (playRound == played) s.setPlayFrame(frame.toUInt()) }
                }
                val fps = (animation?.fps ?: a.fps).coerceAtLeast(1u)
                due = animationNextDue(due, SystemClock.uptimeMillis().toDouble(), fps)
                delay((due - SystemClock.uptimeMillis()).toLong().coerceAtLeast(0L))
                val next = animationNextStep(a.playback, order.size.toUInt(), at.toUInt(), step) ?: break
                at = next.at.toInt()
                step = next.step
            }
        }
    }

    fun stopPlaying() {
        playJob?.cancel()
        playJob = null
        if (playingPlace != null) {
            playingPlace = null
            synchronized(playLock) {
                playRound++
                session?.setPlayFrame(null)
            }
        }
    }

    /** The drawing guide as the core shows it (its lines and handles in window pixels). */
    var guide by mutableStateOf<GuideInfo?>(null)
        private set

    /** The Drawing Guide editor is open; its card pulled up; Type of Symmetry over it. */
    var guideEditing by mutableStateOf(false)
        private set
    internal val guideSliderContacts = GuideSliderContacts()
    private var guideTallShown by mutableStateOf(false)
    var guideTall: Boolean
        get() = guideTallShown
        set(value) {
            if (guideTallShown == value) return
            retireGuideSliders()
            guideTallShown = value
        }
    private var symmetryTypeShown by mutableStateOf(false)
    var symmetryTypeOpen: Boolean
        get() = symmetryTypeShown
        set(value) {
            if (symmetryTypeShown == value) return
            retireGuideSliders()
            symmetryTypeShown = value
        }

    private fun retireGuideSliders() {
        if (guideSliderContacts.revoke() && guideEditing) session?.editorLetGo()
    }

    internal fun guideViewAttached(origin: CanvasSession): Any {
        if (session !== origin || !guideEditing) return Any()
        val (token, retired) = guideSliderContacts.attachView()
        if (retired) origin.editorLetGo()
        return token
    }

    internal fun guideViewDisposed(origin: CanvasSession, token: Any) {
        if (session === origin && guideSliderContacts.detachView(token) && guideEditing) origin.editorLetGo()
    }

    /** Actions › Canvas › Drawing Guide. */
    fun setGuideOn(on: Boolean) {
        val s = session ?: return
        if (guide?.on != on) retireGuideSliders()
        guide = s.setGuideOn(on)
        changed()
    }

    /** Edit Drawing Guide: the guide on, the canvas moving into the middle, the touches working its handles. */
    fun openGuideEditor() {
        val s = session ?: return
        open(null)
        retireGuideSliders()
        if (!s.guide().on) s.setGuideOn(true)
        guide = s.guideEditBegin()
        s.setTouchGuideEditing(true)
        guideEditing = true
        guideTall = false
        symmetryTypeOpen = false
        followView()
    }

    /** The editor closes: Done keeps the changes, Cancel drops them (the guide stays on). */
    fun closeGuideEditor(keep: Boolean) {
        val s = session ?: return
        if (!guideEditing) return
        retireGuideSliders()
        s.setTouchGuideEditing(false)
        guide = s.guideEditEnd(keep)
        guideNode = null
        guideKeypad = false
        guideEditing = false
        guideTall = false
        symmetryTypeOpen = false
        followView()
        changed()
    }

    fun chooseGuideKind(kind: GuideType) {
        if (guide?.kind != kind) retireGuideSliders()
        changeGuide { it.setGuideKind(kind) }
    }

    /** The slider's initiating editor, kind and field are rechecked at the native write. */
    internal fun moveGuideSlider(origin: CanvasSession, contact: GuideSliderContact, value: Float) {
        if (!guideEditing || session !== origin || !guideSliderContacts.admits(contact, guide?.kind, value)) return
        guide = origin.setGuideEditorSlider(contact.kind, contact.field, value)
    }

    internal fun finishGuideSlider(origin: CanvasSession, contact: GuideSliderContact) {
        if (!guideEditing || session !== origin || guide?.kind != contact.kind || !guideSliderContacts.owns(contact.receipt)) return
        origin.editorLetGo()
    }

    /** A change on the editor's card: the guide as it now is. */
    fun changeGuide(change: (CanvasSession) -> GuideInfo) {
        val s = session ?: return
        guide = change(s)
    }

    /** The guide's handles were dragged on the canvas, or a tap gave it a point (a handle's popover closes). */
    fun guideTouched() {
        session?.let { guide = it.guide() }
        guideNode = null
    }

    /** The popover over a tapped guide handle, if one is open: Reset, or a point's Delete and Select. */
    var guideNode by mutableStateOf<GuideNode?>(null)

    fun guideNodeTapped(point: Int?, x: Float, y: Float) {
        session?.let { guide = it.guide() }
        guideNode = GuideNode(point, x, y)
    }

    /** The grid size's keypad is up; its pill still "selected" (the first key replaces the value); something typed since it opened. */
    private var guideKeypadShown by mutableStateOf(false)
    var guideKeypad: Boolean
        get() = guideKeypadShown
        private set(value) {
            if (guideKeypadShown == value) return
            retireGuideSliders()
            guideKeypadShown = value
        }
    var guideKeypadFresh by mutableStateOf(true)
        private set
    private var guideTyped = ""
    private var guideTypedAny = false

    fun openGuideKeypad() {
        guideKeypad = true
        guideKeypadFresh = true
        guideTyped = ""
        guideTypedAny = false
    }

    /** A keypad key: a digit, Backspace (null), a unit, or Done. */
    fun guideKey(key: GuideKey) {
        val g = guide ?: return
        when (key) {
            is GuideKey.Digit -> {
                guideTyped = if (guideKeypadFresh) "${key.d}" else (guideTyped + key.d).take(6)
                guideKeypadFresh = false
                guideTypedAny = true
                changeGuide { it.setGuideLength(guideTyped, g.unit) }
            }
            GuideKey.Back -> {
                guideTyped = if (guideKeypadFresh) "" else guideTyped.dropLast(1)
                guideKeypadFresh = false
                changeGuide { it.setGuideLength(guideTyped, g.unit) }
            }
            is GuideKey.Measure -> {
                guideTyped = ""
                guideKeypadFresh = true
                changeGuide { it.setGuideLength("", key.unit) }
            }
            GuideKey.Done -> {
                // nothing typed: the grid goes to its smallest
                if (!guideTypedAny) changeGuide { it.setGuideSizeSlider(0f) }
                guideKeypad = false
                editorLetGo()
            }
        }
    }

    /** A slider of the guide editor or of Crop & Resize let go: what it changed is one undo step there. */
    fun editorLetGo() {
        session?.editorLetGo()
    }

    /** The view moved (a gesture, the window): what is drawn over the canvas follows it. */
    fun refreshView() {
        val s = session ?: return
        // text being edited is drawn over the canvas where it now shows
        viewTick++
        if (guideEditing || guide?.on == true) guide = s.guide()
        if (crop != null) readCrop()
        if (transformBox != null) transformView = s.viewMatrix()
        selecting.viewMoved()
    }

    private var settling: Job? = null

    /** What is drawn over the canvas follows the view each frame while it moves into place. */
    fun followView() {
        val s = session ?: return
        settling?.cancel()
        settling = viewModelScope.launch {
            val until = System.nanoTime() + (s.viewSettleSeconds() * 1e9).toLong() + SETTLE_MARGIN_NS
            while (System.nanoTime() < until && s.viewMoving()) {
                refreshView()
                delay(FRAME_MS)
            }
            refreshView()
        }
    }

    /** The tool the canvas paints with, as the core keeps it. */
    fun tool(): ToolKind = session?.info()?.tool ?: ToolKind.PAINT

    /** A tool's button: the tool chosen, or the brush library when it already was. */
    fun tapTool(t: ToolKind) {
        val s = session ?: return
        if (s.info().tool == t && panel == null) {
            panel = Panel.Brushes
        } else {
            s.setTool(t)
            panel = null
        }
        changed()
    }

    /** The shape a stroke held still snapped to, while it is open; its nodes shown (the bar's Edit). */
    var quickShape by mutableStateOf<hex.vncvltvred.menrva.core.QuickShapeInfo?>(null)
        private set
    var shapeEditing by mutableStateOf(false)

    /** The touch the shape snapped under still holds it: its bar waits for the lift (see [shapeHeldByTouch]). */
    var quickShapeHeld by mutableStateOf(false)
        private set

    private fun readShape(s: CanvasSession?) {
        val was = quickShape
        quickShape = s?.quickshapeInfo()
        quickShapeHeld = shapeHeldByTouch(quickShape, was, quickShapeHeld, canvasTouching())
        if (quickShape == null) shapeEditing = false
    }

    /** The snapped shape re-formed as [kind] (the bar's kinds). */
    fun chooseShape(kind: hex.vncvltvred.menrva.core.QuickShapeKind) {
        quickShape = session?.quickshapeChoose(kind) ?: quickShape
    }

    /** The snapped shape kept as drawn (the bar's Done). */
    fun shapeDone() {
        session?.quickshapeDone()
        readShape(session)
        changed()
    }

    /** The side bar's sliders as the core holds them for the tool's brush: size, then Pressure. */
    fun sliders(): Pair<Float, Float> = session?.let { s -> s.info().size to sliderOfPressure(s.brushPressure()) } ?: (0.3f to 1f)

    /** The brush's tip across on the screen at its size, for the side bar's card. */
    fun tipOnScreen(): androidx.compose.ui.unit.Dp {
        val info = session?.info() ?: return 0.dp
        val density = getApplication<Application>().resources.displayMetrics.density
        return (info.brushDiameter * info.zoom / density).dp
    }

    fun setSize(v: Float) {
        session?.setBrushSize(v)
        changed()
    }

    /** The Pressure slider at [v] (0 to 1): the finger paints at 1% to 100%. */
    fun setPressure(v: Float) {
        session?.setBrushPressure(pressureOfSlider(v))
        changed()
    }

    /** Every stroke's smoothing, as Actions › Prefs sets it. */
    var stabilisation by mutableFloatStateOf(prefs.stabilisation)
        private set
    var motionFiltering by mutableFloatStateOf(prefs.motionFiltering)
        private set
    var motionExpression by mutableFloatStateOf(prefs.motionExpression)
        private set
    var tipAttached by mutableStateOf(prefs.tipAttached)
        private set

    /** Changes the strokes' smoothing, kept for next time and handed to the canvas. */
    fun changeInput(stabilisation: Float = this.stabilisation, motion: Float = motionFiltering, expression: Float = motionExpression, tip: Boolean = tipAttached) {
        this.stabilisation = stabilisation.coerceIn(0f, 1f)
        motionFiltering = motion.coerceIn(0f, 1f)
        motionExpression = expression.coerceIn(0f, 1f)
        tipAttached = tip
        prefs.stabilisation = this.stabilisation
        prefs.motionFiltering = motionFiltering
        prefs.motionExpression = motionExpression
        prefs.tipAttached = tip
        session?.let { applyInput(it) }
    }

    private fun applyInput(s: CanvasSession) = s.setInputSettings(stabilisation, motionFiltering, motionExpression, 0f, tipAttached, emptyList())

    /** Delays & Timers as set, its sheet open, Brush scaling and its menu open. */
    var delays by mutableStateOf(prefs.delays)
        private set
    var delaysOpen by mutableStateOf(false)
    var brushOnScreen by mutableStateOf(prefs.brushOnScreen)
        private set
    var brushScalingOpen by mutableStateOf(false)

    fun changeDelay(row: DelayRow, value: Float) {
        delays = delays.with(row, value)
        prefs.delays = delays
        session?.let { applyTouches(it) }
    }

    fun changeBrushScaling(onScreen: Boolean) {
        brushOnScreen = onScreen
        prefs.brushOnScreen = onScreen
        session?.setBrushScaling(onScreen)
    }

    private fun applyTouches(s: CanvasSession) {
        s.setTouchSettings(miniTouchSettings(delays, quickShapeHold, modelFingerPaint))
        s.setSelectionVisibility(delays.maskVisibility)
    }

    /** Canvas information (Actions › Canvas) is open over everything. */
    private var canvasInfoShown by mutableStateOf(false)
    private var canvasInfoVisit by mutableStateOf(Any())
    var canvasInfoOpen: Boolean
        get() = canvasInfoShown
        set(value) {
            if (canvasInfoShown == value) return
            if (value) canvasInfoVisit = Any()
            canvasInfoShown = value
        }

    internal fun canvasInfoOwner(origin: CanvasSession): CanvasInfoOwner? =
        if (session === origin) CanvasInfoOwner(origin, (screen as? MiniScreen.Canvas)?.dir, canvasInfoVisit) else null

    internal fun ownsCanvasInfo(owner: CanvasInfoOwner): Boolean =
        owner.matches(session, (screen as? MiniScreen.Canvas)?.dir, canvasInfoVisit, canvasInfoOpen && !leaving)

    fun openCanvasInfo() {
        open(null)
        canvasInfoOpen = true
    }

    /**
     * Canvas information's Done: the artwork's explicitly edited [name] and [author]; the author's
     * [photo] (a picture's bytes, if one was picked) and [signature] (strokes of x, y across its
     * box, null when untouched) kept in the artwork's folder off the main thread; and the colour
     * profile [profile], if another was picked (the colour in use turned into it).
     */
    internal fun keepCanvasInfo(
        owner: CanvasInfoOwner, name: String?, author: String?, photo: ByteArray?, signature: List<List<Float>>?, profile: String?,
    ): Boolean {
        if (!ownsCanvasInfo(owner)) return false
        val s = session ?: return false
        s.setCanvasInfoTextEdits(name, author)
        if (profile != null) {
            val from = s.profile()
            val rgb = s.color().let { c -> c.take(3).fold(0) { acc, v -> (acc shl 8) or (v.coerceIn(0f, 1f) * 255f + 0.5f).toInt() } }
            if (s.changeProfile(profile)) {
                val to = convertColor(rgb.toUInt(), from, profile).toInt()
                s.setColor(((to shr 16) and 0xFF) / 255f, ((to shr 8) and 0xFF) / 255f, (to and 0xFF) / 255f)
            }
        }
        val dir = owner.folder
        if (dir != null && (photo != null || signature != null)) {
            viewModelScope.launch {
                CanvasAboutWrites.lock.withLock {
                    withContext(Dispatchers.IO) {
                        if (photo != null) runCatching { hex.vncvltvred.menrva.core.writePhoto(dir, photo) }.onFailure { Log.e(TAG, "keeping the photo", it) }
                        runCatching { hex.vncvltvred.menrva.core.writeSignatureEdit(dir, signature) }.onFailure { Log.e(TAG, "keeping the signature", it) }
                    }
                }
            }
        }
        changed()
        return true
    }

    /** The cluster and the side bar have stepped aside while painting (Auto-hide Interface). */
    var barsHidden by mutableStateOf(false)
        private set

    /** Where the cluster and the side bar stand now, window pixels: what may step aside. */
    var barEdges: List<Edges> = emptyList()

    private var lastLaid = 0L
    private var barsBack: Job? = null

    /**
     * After each touch: Auto-hide Interface (while a stroke is laid the cluster and the side bar
     * step aside if they cover any of the canvas, and come back once none has been laid for its
     * delay in Delays & Timers; the shared core decides), and Crop & Resize's frame read again.
     */
    fun followTouch() {
        val s = session ?: return
        viewTick++
        if (crop != null) readCrop()
        val painting = s.layingStroke()
        val now = System.nanoTime()
        if (painting) lastLaid = now
        val wait = delays.autoHide.toDouble()
        val cover = painting && !barsHidden && s.info().let { i -> barsCover(canvasEdges(s.viewMatrix(), i.width.toInt(), i.height.toInt()), barEdges) }
        when (autoBarsStep(true, painting, !barsHidden, barsHidden, cover, (now - lastLaid) / 1e9, wait)) {
            BarsStep.HIDE -> barsHidden = true
            BarsStep.SHOW -> barsHidden = false
            BarsStep.STAY -> Unit
        }
        // let go: looked at again once the delay has gone
        barsBack?.cancel()
        if (barsHidden && !painting) {
            barsBack = viewModelScope.launch {
                delay((wait * 1000).toLong().coerceAtLeast(0L) + 1L)
                followTouch()
            }
        }
    }

    /** Crop & Resize, while it is open, as the core shows it; its card pulled up. */
    var crop by mutableStateOf<CropShown?>(null)
        private set
    var cropTall by mutableStateOf(false)

    /** Crop & Resize starts: the canvas fitted and shrunk, the whole of it in the frame, the touches working the frame. */
    fun beginCrop() {
        val s = session ?: return
        open(null)
        s.cropBegin()
        s.setTouchCropping(true)
        cropTall = false
        readCrop()
        followView()
    }

    fun readCrop() {
        crop = session?.cropShown()
    }

    /** A change on Crop & Resize's card, then the crop read again. */
    fun changeCrop(change: (CanvasSession) -> Unit) {
        session?.let(change)
        readCrop()
    }

    /** Crop & Resize ends: Done crops (and resizes) the canvas, Cancel leaves it; either way it is fitted again. */
    fun endCrop(keep: Boolean) {
        val s = session ?: return
        if (crop == null) return
        crop = null
        cropTall = false
        s.setTouchCropping(false)
        s.cropEnd(keep)
        // a crop the graphics couldn't make: the canvas is as it was, and says so
        s.takeFailure()?.let(::tell)
        followView()
        changed()
    }

    /**
     * Transform, while its sheet is open: the box as the core last gave it, the view it is drawn
     * through (`[a, b, c, d, e, f]`, window pixels) and the kind chosen; the node a touch holds and
     * where, and the rotate or box-turning node let go away from its place (it springs back).
     */
    var transformBox by mutableStateOf<TransformBox?>(null)
        private set
    var transformView by mutableStateOf<List<Float>>(emptyList())
        private set
    var transformKind by mutableStateOf(TransformKind.FREEFORM)
        private set
    var transformHeld by mutableStateOf<Pair<TransformHandle, Offset>?>(null)
        private set
    var transformLetGo by mutableStateOf<Pair<TransformHandle, Offset>?>(null)

    /** Warp's Advanced Mesh (kept between runs): all 16 of the warp's points shown and taken by a touch, tethered along the rows. */
    var advancedMesh by mutableStateOf(prefs.advancedMesh)
        private set

    fun toggleAdvancedMesh() {
        advancedMesh = !advancedMesh
        prefs.advancedMesh = advancedMesh
    }

    /** Transform's Snapping page (kept between runs): Magnetics, Snapping, its distance and velocity. */
    var transformGuides by mutableStateOf(GuideSettings(prefs.magnetics, prefs.snapping, prefs.snapDistance, prefs.snapVelocity))
        private set

    fun changeTransformGuides(g: GuideSettings) {
        transformGuides = g
        prefs.magnetics = g.magnetics
        prefs.snapping = g.snapping
        prefs.snapDistance = g.distance
        prefs.snapVelocity = g.velocity
        session?.transformSetGuides(g)
    }

    /** Transform's interpolation (kept between runs): Bilinear at first. */
    var transformInterpolation by mutableStateOf(Interpolation.entries.getOrElse(prefs.interpolation) { Interpolation.BILINEAR })
        private set

    fun chooseInterpolation(i: Interpolation) {
        transformInterpolation = i
        prefs.interpolation = i.ordinal
        session?.transformSetInterpolation(i)
    }

    /** The box the core gave after a change (begun, a kind chosen, a button, a drag); none keeps the one shown. Only while Transform is open. */
    fun showTransform(box: TransformBox?, kind: TransformKind = transformKind) {
        val s = session ?: return
        if (panel != Panel.Transform) return
        transformKind = kind
        if (box != null) transformBox = box
        transformView = s.viewMatrix()
    }

    /** A transform's touch holds [handle] at window pixel ([x], [y]); none: nothing held (the pointer went). */
    fun holdTransform(handle: TransformHandle?, x: Float, y: Float) {
        if (transformBox == null) return
        transformHeld = handle?.let { it to Offset(x, y) }
    }

    /** A transform's touch let go of [handle] at window pixel ([x], [y]): a rotate or box-turning node springs back from there. */
    fun letGoTransform(handle: TransformHandle, x: Float, y: Float) {
        transformHeld = null
        if (transformBox != null && (handle == TransformHandle.Rotate || handle == TransformHandle.TurnBox)) transformLetGo = handle to Offset(x, y)
    }

    /** Transform's sheet closed: the box goes. */
    fun clearTransform() {
        transformBox = null
        transformHeld = null
        transformLetGo = null
    }

    internal fun requestCamera() {
        val s = session ?: return
        val canvas = screen as? MiniScreen.Canvas ?: return
        if (leaving || cameraCaptures.pending != null || palettePicks.pending != null) return
        if (cameraCaptures.begin(getApplication<Application>().cacheDir, s, canvas.dir, CameraPurpose.Insert) == null) {
            say(tr("Take a photo"), tr("this picture can't be opened"))
        }
    }

    internal fun requestPalettePick(kind: PalettePickKind) {
        if (session == null || leaving || screen !is MiniScreen.Canvas || cameraCaptures.pending != null) return
        palettePicks.begin(kind)
    }

    internal fun palettePickFailed(kind: PalettePickKind) {
        when (kind) {
            PalettePickKind.File -> say(tr("Palette"), tr("this file isn't one"))
            PalettePickKind.Photos -> say(tr("Palette"), tr("this picture can't be read"))
            PalettePickKind.CameraPreview -> say(tr("Take a photo"), tr("no camera app is available"))
        }
    }

    private fun ownsCameraCapture(request: CameraCaptureRequest): Boolean =
        request.matches(session, (screen as? MiniScreen.Canvas)?.dir, !leaving && screen is MiniScreen.Canvas)

    internal fun cameraFailed(request: CameraCaptureRequest) {
        if (!cameraCaptures.take(request)) return
        request.temp.release()
        if (ownsCameraCapture(request)) say(tr("Take a photo"), tr("no camera app is available"))
    }

    internal fun cameraResult(request: CameraCaptureRequest, uri: android.net.Uri, taken: Boolean) {
        if (!cameraCaptures.take(request)) return
        val s = session
        if (!taken || s == null || !ownsCameraCapture(request)) {
            request.temp.release()
            return
        }
        if (!request.temp.hasPicture()) {
            request.temp.release()
            say(tr("Insert"), tr("this picture can't be opened"))
            return
        }
        open(null)
        val reading = viewModelScope.launch { insertPictureNow(s, uri, camera = request) }
        reading.invokeOnCompletion { request.temp.release() }
    }

    /**
     * Actions › Add › Insert a file, Insert a photo, Take a photo: the picture at [uri] on a new
     * layer above the current one, fitted to the canvas, then Transform open on it; a video's or a
     * moving GIF's frames go on the timeline instead. Told on the message bar when it can't be.
     */
    fun insertPicture(uri: android.net.Uri) {
        val s = session ?: return
        open(null)
        viewModelScope.launch { insertPictureNow(s, uri) }
    }

    private suspend fun insertPictureNow(s: CanvasSession, uri: android.net.Uri, camera: CameraCaptureRequest? = null) {
        if (session !== s || (camera != null && !ownsCameraCapture(camera))) return
        val context: Application = getApplication()
        if (camera == null) {
            val type = withContext(Dispatchers.IO) { runCatching { context.contentResolver.getType(uri) }.getOrNull() }
            val name = withContext(Dispatchers.IO) { providedName(context, uri) }
            if (isVideo(type, name)) {
                insertVideoFrames(s, uri)
                return
            }
            if (isGif(type, name)) {
                val bytes = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() }
                // a still GIF is none: it comes in as a picture
                val frames = bytes?.takeIf { session === s }?.let { withContext(Dispatchers.Default) { runCatching { s.insertGifFrames(it, false) }.getOrNull() } }
                if (frames != null) {
                    changed()
                    if (frames.added == 0u) say(tr("Insert"), if (frames.full) tr("no room for more layers") else tr("this picture can't be opened"))
                    else say(tr("Frames"), tr("saved to timeline"), hex.vncvltvred.menrva.core.NoticeKind.DONE)
                    return
                }
            }
        }
        val image = withContext(Dispatchers.IO) { readPicture(context, uri, premultiplied = false, most = INSERT_MOST_SIDE) }
        if (session !== s || (camera != null && !ownsCameraCapture(camera))) return
        when {
            image == null -> say(tr("Insert"), tr("this picture can't be opened"))
            s.insertImage(image, false) == null -> say(tr("Insert"), tr("no room for more layers"))
            else -> {
                changed()
                open(Panel.Transform)
            }
        }
    }

    /**
     * A video's frames as layers above the current one, each fitted to the canvas, at the
     * animation's frame rate ([VIDEO_FPS] with none), for as many as there is room; Animation
     * Assist comes on with them in its timeline, as the tablet brings them.
     */
    private suspend fun insertVideoFrames(s: CanvasSession, uri: android.net.Uri) {
        val context: Application = getApplication()
        val fps = animation?.fps?.toInt() ?: VIDEO_FPS
        var added = 0
        var full = false
        withContext(Dispatchers.IO) {
            val retriever = android.media.MediaMetadataRetriever()
            try {
                retriever.setDataSource(context, uri)
                val ms = retriever.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0L
                val times = videoFrameTimes(ms, fps)
                full = takeFrames(times.size, { session === s }, { Log.w("Pocket", "no memory for a video's frame", it) }) { i ->
                    retriever.getFrameAtTime(times[i], android.media.MediaMetadataRetriever.OPTION_CLOSEST)?.let { frame ->
                        val image = try {
                            frameImage(frame)
                        } finally {
                            frame.recycle()
                        }
                        (s.insertFrame(image, false) != null).also { if (it) added++ }
                    }
                }
            } catch (e: Exception) {
                Log.w("Pocket", "a video's frames", e)
            } finally {
                runCatching { retriever.release() }
            }
        }
        if (session !== s) return
        when {
            added == 0 -> say(tr("Insert"), if (full) tr("no room for more layers") else tr("this video can't be opened"))
            else -> {
                if (animation.let { it == null || it.pages }) setAnimationAssist(true) else changed()
                say(tr("Frames"), tr("saved to timeline"), hex.vncvltvred.menrva.core.NoticeKind.DONE)
            }
        }
    }

    /**
     * Actions › Add › Add text: "Text" on a new text layer above the current one, in a medium sans
     * in the colour in use, sized and placed as new text is (the core lays it out once it has the
     * phone's fonts).
     */
    fun addText() {
        val s = session ?: return
        open(null)
        val window = getApplication<Application>().resources.displayMetrics
        viewModelScope.launch {
            val style = withContext(Dispatchers.IO) {
                addTextFontsOnce(getApplication())
                mediumStyle(textStyleFaces().map { Triple(it.name, it.weight.toInt(), it.italic) })
            }
            if (session !== s) return@launch
            val (w, h) = window.widthPixels.toFloat() to window.heightPixels.toFloat()
            // the phone zooms the canvas out, its middle in the window's, and keeps it so after the edit
            val going = s.settleToFitShare(TEXT_ZOOM_SHARE)
            followView()
            // sized for the view it settles to (the core takes that one)
            val placed = s.newTextPlaced(newTextInfo(s.color(), style), w, h, window.density * NEW_TEXT_SCALE)
            // its middle just above the canvas's top (the core keeps new text on the canvas, the phone doesn't)
            val info = textBox(placed).getOrNull(3)?.let { tall -> newTextAbove(going, window.density, tall) }?.let { placed.copy(y = it) } ?: placed
            if (s.textBegin(null, info) == null) {
                say(tr("Add text"), tr("no room for more layers"))
                return@launch
            }
            // edited at once: all of it chosen, the keyboard up
            text.begin(s, info)
            changed()
        }
    }

    /** A text layer's Edit Text: its words edited again, all of them chosen. */
    fun editText(l: hex.vncvltvred.menrva.core.LayerInfo) {
        val s = session ?: return
        open(null)
        viewModelScope.launch {
            withContext(Dispatchers.IO) { addTextFontsOnce(getApplication()) }
            if (session !== s) return@launch
            val info = s.layerText(l.id) ?: return@launch
            s.textBegin(l.id, info) ?: return@launch
            text.begin(s, info)
            changed()
        }
    }

    /**
     * Paint (or Smudge or Erase) touched the text layer in use: the alert offers to rasterize it, to
     * paint on it ([then], once it is), or to edit its words instead.
     */
    fun askRasterize(then: () -> Unit = {}) {
        val s = session ?: return
        if (alert != null) return
        val l = s.layers().firstOrNull { it.current } ?: return
        alert = rasterizeAlert(
            rasterize = {
                s.rasterizeLayer(l.id)
                changed()
                then()
            },
            edit = { editText(l) },
        )
    }

    /** An adjustment chosen on the text layer in use: made a picture at once, nothing asked (its name kept). */
    fun rasterizeInUse() {
        val s = session ?: return
        val l = s.layers().firstOrNull { it.current } ?: return
        if (s.rasterizeLayer(l.id)) changed()
    }

    /** The layer in use is a text layer (its words still editable). */
    fun textLayerInUse(): Boolean {
        val s = session ?: return false
        val l = s.layers().firstOrNull { it.current } ?: return false
        return s.layerText(l.id) != null
    }

    /** The Selection tool while its sheet is open: how the touches select, and what shows while they do. */
    val selecting = MiniSelecting(prefs.selectionThreshold, { prefs.selectionThreshold = it })

    /** Selection's Feather page: how much the selection's edges are softened (0..1, none at first). */
    var featherAmount by mutableFloatStateOf(0f)
        private set
    private val featherLock = kotlinx.coroutines.sync.Mutex()
    private var featherWanted: Float? = null

    /**
     * Feathers the selection by [amount] from how it was when the page opened. A big selection takes
     * a while: off the main thread, one at a time, the newest amount when it gets there.
     */
    fun featherTo(amount: Float) {
        featherAmount = amount
        val s = session ?: return
        val idle = featherWanted == null
        featherWanted = amount
        if (!idle) return
        viewModelScope.launch {
            featherLock.withLock {
                while (true) {
                    val a = featherWanted ?: break
                    withContext(Dispatchers.Default) { runCatching { s.selectFeather(a) } }
                    if (featherWanted == a) {
                        featherWanted = null
                        break
                    }
                }
            }
            changed()
        }
    }

    /** Feather's page opened: from none. */
    fun featherBegin() {
        featherAmount = 0f
    }

    /** Feather's page closed: its feathering one undo step, the line where it fades out gone. */
    fun featherDone() {
        val s = session ?: return
        viewModelScope.launch {
            featherLock.withLock { withContext(Dispatchers.Default) { runCatching { s.selectFeatherLetGo(); s.selectFeatherDone() } } }
            changed()
        }
    }

    /** Selection's Save & Load page: the kept selections' pictures (white where they select), oldest first. */
    var savedSelections by mutableStateOf<List<ImageBitmap?>>(emptyList())
        private set

    fun refreshSavedSelections() {
        val s = session ?: return
        savedSelections = (0 until s.savedSelectionCount().toInt()).map { i ->
            runCatching { s.savedSelectionThumbnail(i.toUInt(), SAVED_SELECTION_WIDE, SAVED_SELECTION_TALL)?.toImageBitmap() }.getOrNull()
        }
    }

    /** Keeps the selection to load again (the page's Add). */
    fun saveSelection() {
        session?.saveSelection() ?: return
        refreshSavedSelections()
    }

    /** Makes kept selection [i] the selection again. */
    fun loadSelection(i: Int) {
        session?.loadSelection(i.toUInt()) ?: return
        changed()
    }

    /** The Copy & Paste panel (three fingers swiped down) is open. */
    var copyPasteOpen by mutableStateOf(false)

    /** What was cut or copied, to paste; none yet. */
    var clipboard by mutableStateOf<ThumbnailImage?>(null)
        private set

    /** The eyedropper under a held finger: where, and the colour under it once read. */
    var picking by mutableStateOf<PickRing?>(null)
        private set

    private val pickReads = hex.vncvltvred.menrva.canvas.PickReads<PickRing, Int>(
        viewModelScope,
        read = { x, y -> withContext(Dispatchers.Default) { runCatching { session?.pick(x, y, 1u)?.rgb?.toInt() }.getOrNull() } },
        landed = { now, rgb -> now.copy(rgb = rgb) },
        show = { picking = it },
    )

    /** Cut: the current layer's content (within the selection) to the clipboard, cleared from the layer. */
    fun cut() = clip { it.cutLayer() }

    /** Copy: the current layer's content (within the selection) to the clipboard. */
    fun copy() = clip { it.copyLayer() }

    /** Copy All: the whole canvas as it shows, to the clipboard. */
    fun copyAll() = clip { it.copyCanvas() }

    /** Paste: the clipboard on a new layer. */
    fun paste() {
        val s = session ?: return
        val image = clipboard ?: return
        s.paste(image)
        closeCopyPaste()
    }

    /** Duplicate: the selection on a layer of its own, or without one the current layer copied. */
    fun duplicate() {
        val s = session ?: return
        if (s.hasSelection()) s.copySelectionToLayer() else s.layers().firstOrNull { it.current }?.let { s.duplicateLayer(it.id) }
        closeCopyPaste()
    }

    /** Cut & Paste: the selection moved onto a layer of its own. */
    fun cutAndPaste() {
        val s = session ?: return
        val cut = s.cutLayer() ?: return closeCopyPaste()
        s.pasteFromSelection(cut)
        closeCopyPaste()
    }

    private fun clip(take: (CanvasSession) -> ThumbnailImage?) {
        val s = session ?: return
        take(s)?.let { clipboard = it }
        closeCopyPaste()
    }

    private fun closeCopyPaste() {
        copyPasteOpen = false
        panel = null
        changed()
    }

    /** The held finger's eyedropper moved to window pixel ([x], [y]): there at once, the colour under it read off the main thread. */
    fun pickAt(x: Float, y: Float) = pickReads.move(x, y) { PickRing(x, y, it?.rgb) }

    /** The eyedropper over the Reference window's picture at window pixel ([x], [y]): the colour there, [rgb]. */
    fun showPick(x: Float, y: Float, rgb: Int) {
        pickReads.giveWay()
        picking = PickRing(x, y, rgb)
    }

    /** The finger let go: the colour under it becomes the one in use (once read, for a quick lift). */
    fun finishPick() {
        if (!pickReads.letGo(::takePick)) {
            // the Reference window's, read as it moved
            picking?.let(::takePick)
            picking = null
        }
    }

    private fun takePick(ring: PickRing) {
        ring.rgb?.let { rgb -> session?.setColor(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f) }
        changed()
    }

    fun cancelPick() {
        pickReads.cancel()
        picking = null
    }

    fun undo() {
        if (pouring) return
        // A plugin can request Undo with Layers still open. A late Done must not replay the preview.
        backgroundPick?.let(::endBackgroundPick)
        val s = session ?: return
        if (text.editing) {
            // a change to the box's width goes back a step at a time; otherwise the edit is kept and
            // undone as a step (a text an undo took back to editing: its own step undone)
            if (!text.stepBox(undo = true)) text.undo { if (session === s) step(s.undo(), tr("Undo")) }
            return
        }
        // a finished text's step takes it back to editing that text first
        s.textUndoLayer()?.let { id ->
            s.layerText(id)?.let { info ->
                if (s.textBegin(id, info) != null) {
                    text.begin(s, info, keyboard = false)
                    changed()
                    return
                }
            }
        }
        step(s.undo(), tr("Undo"))
    }

    fun redo() {
        if (pouring) return
        backgroundPick?.let(::endBackgroundPick)
        if (text.editing) {
            if (!text.stepBox(undo = false)) text.end(true)
            return
        }
        step(session?.redo(), tr("Redo"))
    }

    /** An undo or redo the touches or a button did: its message, as the phone shows it (unless a plugin hides it). */
    fun step(name: String?, verb: String) {
        if (guideEditing) retireGuideSliders()
        changed()
        // the guide editor's or Crop & Resize's own step: what is over the canvas read again
        if (guideEditing || crop != null) {
            guideNode = null
            refreshView()
        }
        if (name == null || !noticeShows(plugins.plugins, hex.vncvltvred.menrva.core.NoticeKind.STEP)) return
        // The immutable raw history ID is translated only for this notice.
        message = verb to localizedHistoryStepName(name)
        messageJob?.cancel()
        messageJob = viewModelScope.launch {
            delay(MESSAGE_MS)
            message = null
        }
    }

    /**
     * The message bar shows [bold] then [rest] for a moment: a notice of [kind], something gone wrong unless it says (one
     * of something done goes by unseen while a plugin hides it).
     */
    fun say(bold: String, rest: String, kind: hex.vncvltvred.menrva.core.NoticeKind = hex.vncvltvred.menrva.core.NoticeKind.PROBLEM) {
        if (!noticeShows(plugins.plugins, kind)) return
        message = bold to rest
        messageJob?.cancel()
        messageJob = viewModelScope.launch {
            delay(MESSAGE_MS)
            message = null
        }
    }

    /** Makes a new artwork the size of a [screenWidth] × [screenHeight] pixel screen and opens it. */
    fun newCanvas(screenWidth: Int, screenHeight: Int) = startNew {
        val (w, h) = screenCanvas(screenWidth, screenHeight)
        CanvasSession(w.toUInt(), h.toUInt())
    }

    /**
     * Makes a new artwork of [kind], a kind a plugin makes (`<id>.<key>`), the size of a [screenWidth] × [screenHeight]
     * pixel screen, and opens it, its plugin drawing it; told if the plugin couldn't make it.
     */
    fun newKindCanvas(kind: String, screenWidth: Int, screenHeight: Int) = startNew(failed = { tell(tr("The plugin couldn't make this artwork.")) }) {
        val (w, h) = screenCanvas(screenWidth, screenHeight)
        val s = CanvasSession(w.toUInt(), h.toUInt())
        val made = plugins.plugins.openCanvas(kind, w.toUInt(), h.toUInt(), null)
        if (made == null || !s.attachPluginCanvas(kind, made)) {
            s.close()
            error("no artwork of kind $kind") // i18n: literal (for the log)
        }
        s
    }

    /** Makes a new artwork as [preset] says (size, resolution, colour profile) and opens it. */
    fun newCanvas(preset: CanvasPreset) = startNew {
        val s = CanvasSession(presetWidth(preset), presetHeight(preset))
        s.setNewProfile(preset.profile)
        s.setDpi(preset.dpi)
        s
    }

    fun open(item: GalleryItem) {
        val artwork = (item.nativeEntry as? GalleryEntry.Artwork)?.artwork ?: return
        if (!ownsGalleryRow(galleryRowsOwner, item)) return
        openReviewedArtwork { store.captureMobileOpen(artwork) }
    }

    /** Ordinary, recent and handed-over opens all own one native receipt.
     * Busy is set before IO, and moving to another Gallery visit retires the
     * opening rather than letting its result navigate over the new route. */
    private fun openReviewedArtwork(quietMissing: Boolean = false, capture: () -> GalleryMobileOpen?) {
        val visit = galleryVisit
        var review: GalleryMobileOpen? = null
        var admitted = false
        start(
            failed = {
                review?.destroy()
                if (!quietMissing || admitted) tell(tr("This artwork can't be opened."))
            },
            accepts = { screen == MiniScreen.Gallery && session == null && galleryVisit === visit },
            verifyOpened = {
                val owned = review
                review = null
                owned?.let {
                    try { store.mobileOpenCurrent(it) } finally { it.destroy() }
                } == true
            },
        ) {
            val owned = capture() ?: return@start null
            review = owned
            admitted = true
            val s = store.openMobileReviewed(owned)
            try {
                openWithPlugin(s, plugins.plugins, plugins.safeModeOffer != null)
                s to owned.artwork().dir
            } catch (failure: Exception) {
                s.releaseCanvas()
                s.close()
                throw failure
            }
        }
    }

    internal fun requestGalleryPick(kind: GalleryPickKind) {
        if (screen != MiniScreen.Gallery || session != null || busy || earlierCopyBusy) return
        galleryPicks.begin(kind) { runCatching { creationDestination() }.getOrNull() }
    }

    internal fun galleryPicked(request: GalleryPickRequest<GalleryCreationDestination>, uris: List<android.net.Uri>) {
        val picked = request.takeDestination() ?: return
        when (request.kind) {
            GalleryPickKind.Files -> importFilesAt(uris, "Mini's Import (picker)", picked) { n -> // i18n: literal (where it came from, for the log)
                val words = if (n == 1) tr("A file couldn't be imported.") else tr("{0} files couldn't be imported.", n)
                android.widget.Toast.makeText(getApplication<Application>(), words, android.widget.Toast.LENGTH_SHORT).show()
            }
            GalleryPickKind.Photo -> {
                val uri = uris.singleOrNull()
                if (uri == null) {
                    picked.close()
                    return
                }
                importPhotoAt(uri, picked)
            }
        }
    }

    internal fun galleryPickFailed(kind: GalleryPickKind) {
        tell(when (kind) {
            GalleryPickKind.Files -> tr("A file couldn't be imported.")
            GalleryPickKind.Photo -> tr("This picture can't be opened.")
        })
    }

    /** Photo: a picture from the phone's photos made a new artwork, and opened. */
    fun importPhoto(uri: android.net.Uri) = importPhotoAt(uri, null)

    private fun importPhotoAt(uri: android.net.Uri, picked: GalleryPickDestination<GalleryCreationDestination>?) =
        startNew(failed = { tell(tr("This picture can't be opened.")) }, picked = picked) {
            val image = readPicture(getApplication<Application>(), uri) ?: error(tr("the picture can't be read"))
            CanvasSession.fromImageUntitled(image)
        }

    /**
     * Import, and files opened with the app: each brought in as what it is. Artworks (our packages,
     * the other app's, layered PSDs, pictures) are made new artworks at the gallery's start; a
     * palette joins the palettes; brushes wait in the app's folder for them (both interfaces') and
     * join the library as a canvas opens, at once if one is open; a plugin is asked about (Prefs ›
     * Plugins' question), [from] where it came from. [said] hears how many couldn't be.
     */
    fun importFiles(uris: List<android.net.Uri>, from: String = "Mini's Import (picker)", said: (Int) -> Unit) = // i18n: literal (where it came from, for the log)
        importFilesAt(uris, from, null, said)

    private fun importFilesAt(
        uris: List<android.net.Uri>, from: String,
        picked: GalleryPickDestination<GalleryCreationDestination>?, said: (Int) -> Unit,
    ) {
        val context: Application = getApplication()
        val destination = if (picked != null) picked.take() else creationDestination()
        viewModelScope.launch(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) {
            try {
                importFilesCaptured(context, uris, from, said, destination)
            } finally {
                destination?.destroy()
            }
        }
    }

    private suspend fun importFilesCaptured(
        context: Application,
        uris: List<android.net.Uri>,
        from: String,
        said: (Int) -> Unit,
        destination: GalleryCreationDestination?,
    ) {
        val came = mutableListOf<Pair<android.net.Uri, FileKind?>>()
        for (uri in uris) {
            var imported: BroughtIn? = null
            try {
                withContext(Dispatchers.IO) {
                    val work = currentCoroutineContext()
                    imported = bringIn(context, uri, destination) { work.ensureActive() }
                }
                val result = imported
                if (result?.kind == FileKind.Palette) {
                    val stage = result.takePalette()
                    if (stage != null) palettes.importStagedFile(stage, result.name).await()
                }
                came += uri to result?.kind
            } catch (_: PaletteSourceTooLarge) {
                say(tr("Palettes"), tr("This file is too big for {0} on this device.", tr("Palettes")))
                came += uri to FileKind.Palette // the specific refusal was already told
            } finally {
                imported?.close()
            }
        }
        refreshAfterGalleryMutation()
        // a plugin is asked about here, on Prefs › Plugins' question
        came.firstOrNull { it.second == FileKind.Plugin }?.let { (uri, _) -> offerPlugin(uri, from) }
        if (came.any { it.second == FileKind.Brushes }) {
            if (session != null) addPendingBrushes() else tell(tr("Brushes will be added to the library when a canvas opens."))
        }
        val failed = came.count { it.second == null }
        if (failed > 0) said(failed)
    }

    /** A classified palette owns its exact admitted stage until the installation takes it. */
    private class BroughtIn(val kind: FileKind, val name: String? = null, private var palette: PaletteSource? = null) : AutoCloseable {
        fun takePalette(): PaletteSource? = palette.also { palette = null }
        override fun close() {
            palette?.close()
            palette = null
        }
    }

    /** The file at [uri] classified/imported off Main; a palette carries the exact stage instead of its URI. */
    private fun bringIn(context: Application, uri: android.net.Uri, destination: GalleryCreationDestination?, check: () -> Unit): BroughtIn? {
        val name = providedName(context, uri)
        var requested = GalleryCaptureKind.HeaderOnly
        val selected = try {
            captureGallerySource(
                context.cacheDir,
                open = { context.contentResolver.openInputStream(uri) },
                kind = { head ->
                    requested = when (fileKind(name, head)) {
                        FileKind.Palette -> GalleryCaptureKind.Palette
                        FileKind.Artwork -> if (isZip(head)) GalleryCaptureKind.Archive else GalleryCaptureKind.HeaderOnly
                        else -> GalleryCaptureKind.HeaderOnly
                    }
                    requested
                },
                check = check,
            )
        } catch (e: CancellationException) {
            throw e
        } catch (e: PaletteSourceTooLarge) {
            throw e
        } catch (_: Exception) {
            null
        }
        val head = selected?.head
        // A failed admitted palette/archive may not be replaced by another provider response.
        if (selected == null && requested != GalleryCaptureKind.HeaderOnly) return null
        try {
            when (fileKind(name, head)) {
                FileKind.Plugin -> return BroughtIn(FileKind.Plugin)
                FileKind.Palette -> return selected?.takeStage()?.let { BroughtIn(FileKind.Palette, name, it) }
                FileKind.Brushes -> return copyIn(context, uri)?.let { f -> keepBrushFile(f, name) }?.let { BroughtIn(it) }
                FileKind.Artwork -> {}
            }
            // A ZIP is told by what its exact staged bytes hold; no second large copy.
            val zip = if (isZip(head)) selected?.fileForRead() ?: return null else null
            when (zip?.let { f -> runCatching { hex.vncvltvred.menrva.core.zipFileKind(f.path) }.getOrNull() }) {
                hex.vncvltvred.menrva.core.ZipKind.Brushes -> return zip?.let { f -> keepBrushFile(f, name) }?.let { BroughtIn(it) }
                hex.vncvltvred.menrva.core.ZipKind.Swatches -> return selected?.takeStage()?.let { BroughtIn(FileKind.Palette, name, it) }
                else -> {}
            }
            // Non-artwork imports above do not require a Gallery destination.
            // Each artwork in this batch uses the single operation-owned receipt.
            val reservation = destination?.let { owner ->
                runCatching { store.reserveNewArtworkForImport(owner) }
                    .onFailure { Log.e(TAG, "reserving an imported artwork", it) }.getOrNull()
            } ?: return null
            var ok = false
            // Re-admit the same reserved child after any provider read. A
            // replacement directory is not an import destination or cleanup.
            fun reservedDir(): String? {
                check()
                return store.reservedNewArtworkPath(reservation)
            }
            try {
                val title = name?.substringBeforeLast('.')?.trim()?.ifBlank { null }
                check()
                val model = zip != null && store.unpackReservedModelArtwork(reservation, zip.path)
                if (!model && reservedDir() == null) return null
                ok = model || when (importKind(name, context.contentResolver.getType(uri), head)) {
                    ImportKind.Psd -> copyIn(context, uri)?.let { f ->
                        try { reservedDir()?.let { importPsdFile(f, it, title.orEmpty()) } == true } finally { f.delete() }
                    } ?: false
                    ImportKind.Picture -> readPicture(context, uri)?.let { image ->
                        runCatching {
                            (if (title == null) CanvasSession.fromImageUntitled(image) else CanvasSession.fromImage(image, title)).use {
                                it.prepareOffscreen()
                                val dir = reservedDir() ?: return@runCatching false
                                it.save(dir)
                                true
                            }
                        }.getOrElse { failure ->
                            if (failure is CancellationException) throw failure
                            false
                        }
                    } ?: false
                    ImportKind.Package -> (zip ?: copyIn(context, uri))?.let { f ->
                        try { reservedDir()?.let { importPackage(f, it) } == true } finally { if (f !== zip) f.delete() }
                    } ?: false
                }
                return if (ok) BroughtIn(FileKind.Artwork) else null
            } finally {
                try {
                    if (!ok) runCatching { store.discardNewArtworkReservation(reservation) }
                } finally {
                    reservation.destroy()
                }
            }
        } finally {
            selected?.close()
        }
    }

    /**
     * The brush library's Import from Files: the file at [uri] taken as brushes (a brush, set or
     * library, ours or another app's), put to wait in the app's folder for them and joined to the
     * open canvas's library at once ([addPendingBrushes]); told when it can't be copied.
     */
    fun importBrushFile(uri: android.net.Uri) {
        val context: Application = getApplication()
        viewModelScope.launch {
            val kept = withContext(Dispatchers.IO) { copyIn(context, uri)?.let { f -> keepBrushFile(f, providedName(context, uri)) } }
            if (kept == null) tell(tr("This file could not be read.")) else if (session != null) addPendingBrushes()
        }
    }

    /** The copy [f] of a brush file called [name] put to wait for a canvas: brushes, or none if it couldn't be (the copy let go). */
    private fun keepBrushFile(f: File, name: String?): FileKind? {
        val kept = runCatching { keepPendingBrushFile(pendingBrushDir, f, name ?: "Imported.brush") }.getOrDefault(false)
        if (f.exists()) f.delete()
        return if (kept) FileKind.Brushes else null
    }

    /** Where brush files wait for a canvas to open: the app's folder for them, both interfaces'. */
    private val pendingBrushDir get() = File(getApplication<Application>().filesDir, PENDING_BRUSH_FOLDER)

    /** The reading of the brush files waiting for a canvas, while it goes on. */
    private var pendingBrushesReading: Job? = null

    /**
     * Brush files waiting for a canvas (brought in while none was open, here or in the full
     * interface) join the open canvas's library, each once read, off the main thread; the library
     * then kept. A file stays for the next canvas if this one closes first; one that closed the
     * app as it was read is let go, not read again at every canvas opened.
     */
    private fun addPendingBrushes() {
        if (pendingBrushesReading?.isActive == true) return
        pendingBrushesReading = viewModelScope.launch {
            val dir = pendingBrushDir
            var unread = withContext(Dispatchers.IO) { dropUnreadPendingBrushFiles(dir) } > 0
            var added: CanvasSession? = null
            while (true) {
                val s = session ?: break
                val (f, name) = withContext(Dispatchers.IO) { takePendingBrushFile(dir) } ?: break
                var done = false
                try {
                    // named after the set (for another app's file); a big set read a brush at a time
                    val read = withContext(Dispatchers.Default) {
                        runCatching { hex.vncvltvred.menrva.core.readBrushesFile(f.path, name.substringAfter('-'), null) }
                            .onFailure { Log.e(TAG, "reading a brush file", it) }.getOrNull()
                    }
                    if (session !== s) {
                        read?.destroy()
                        break
                    }
                    if (read != null) {
                        // plugins' brush engines make theirs of the file too, as the Full interface's import has them
                        withContext(Dispatchers.Default) { runCatching { s.makeEngineBrushes(read, null) }.onFailure { Log.e(TAG, "a plugin's brushes of a file", it) } }
                        // the brush studio and a question about a brush hold it by its place, which these would move
                        untilPlacesFree { session === s && (panel == Panel.Studio || alert != null) }
                        if (session !== s) {
                            read.destroy()
                            break
                        }
                        val joined = withContext(Dispatchers.IO) { runCatching { s.addBrushesRead(read, 0uL) != null }.getOrDefault(false) }
                        read.destroy()
                        if (joined) {
                            added = s
                            // the page's rows are where the brushes are now, before the library is written (seconds for a big set)
                            if (session === s) changed()
                        } else {
                            unread = true
                        }
                    } else {
                        unread = true
                    }
                    done = true
                    withContext(Dispatchers.IO) { f.delete() }
                } finally {
                    // the canvas closed first: the file waits for the next
                    if (!done) withContext(kotlinx.coroutines.NonCancellable + Dispatchers.IO) { putBackPendingBrushFile(f, name) }
                }
            }
            added?.let { keepBrushes.now(it) }
            if (unread) tell(tr("A brush file couldn't be read.")) else if (added != null) tell(tr("Brushes added to the library."))
        }
    }

    /** Opens the artwork changed last (the home screen's Recent artwork); nothing if there is none or one is open. */
    fun openMostRecent() = openReviewedArtwork(quietMissing = true) { store.captureMobileRecentOpen() }

    /** Share only these exact reviewed artwork members, retaining the captured titles. */
    internal fun shareArtworks(context: android.content.Context, owner: Any, picks: List<MiniGalleryPicked<GalleryMobilePick>>, format: String, said: () -> Unit) {
        if (!ownsGalleryPicks(owner, picks)) { said(); return }
        val byDir = picks.associateBy { it.item.dir }
        val chosen = items.mapNotNull { byDir[it.dir] }
        val batch = MiniGalleryPickBatch.borrow(chosen) ?: run { said(); return }
        batch.launchIn(viewModelScope) { held ->
            val files = withContext(Dispatchers.IO) {
                if (!held.all { store.mobileGalleryPickCurrent(it.native) }) return@withContext emptyList()
                val folder = freshShareFolder(context, "artworks")
                val taken = mutableSetOf<String>()
                held.flatMap { pick ->
                    val rows = if (pick.item.isStack) pick.item.artworks else listOf(pick.item)
                    rows.mapNotNull { item ->
                        if (!store.mobileGalleryPickArtworkCurrent(pick.native, item.dir)) return@mapNotNull null
                        val name = freeName(sharedArtworkName(item.name), shareExtension(format), taken).also { taken += it }
                        File(folder, name).takeIf { writeArtwork(item.dir, format, it) }
                    }
                }
            }
            if (files.isEmpty()) said() else shareFiles(context, files)
        }
    }

    /** The Deleting card while the gallery's artworks go: the one going and how far it has come (0..1). */
    var deleting by mutableStateOf<Deleting?>(null)
        private set

    /**
     * The gallery's artworks [dirs] go (after the delete dialog), the Deleting card showing meanwhile
     * (at least [Deleting.SHOWN_MS]), any that couldn't be deleted kept and told of once; or they are duplicated, or stacked together.
     */
    internal fun deleteArtworks(owner: Any, picks: List<MiniGalleryPicked<GalleryMobilePick>>) {
        if (!ownsGalleryPicks(owner, picks)) return
        val batch = MiniGalleryPickBatch.borrow(picks) ?: return
        batch.launchIn(viewModelScope) { all ->
            if (!withContext(Dispatchers.IO) { all.all { store.mobileGalleryPickCurrent(it.native) } }) {
                tell(tr("Some items changed or couldn't be checked. Select them again before deleting."))
                refreshAfterGalleryMutation()
                return@launchIn
            }
            val started = System.currentTimeMillis()
            deleting = Deleting(all.first().item.displayName, 0f)
            var kept: String? = null
            all.forEachIndexed { i, pick ->
                deleting = Deleting(pick.item.displayName, i.toFloat() / all.size)
                val deleted = withContext(Dispatchers.IO) {
                    runCatching { store.deleteMobileGalleryPick(pick.native) }
                        .onFailure { Log.e(TAG, "deleting an artwork", it) }.getOrDefault(false)
                }
                if (!deleted) kept = tr("Couldn't be deleted")
            }
            deleting = deleting?.copy(done = 1f)
            refreshAfterGalleryMutation()
            delay((Deleting.SHOWN_MS - (System.currentTimeMillis() - started)).coerceAtLeast(0L))
            deleting = null
            kept?.let(::tell)
        }
    }

    var earlierCopyBusy by mutableStateOf(false)
        private set

    private fun canCopyEarlier(owner: Any, item: GalleryItem): Boolean = !item.isStack &&
        screen == MiniScreen.Gallery && session == null && !busy && !earlierCopyBusy && alert == null &&
        ownsGalleryRow(owner, item)

    fun askEarlierCopy(item: GalleryItem) {
        val owner = galleryRowsOwner
        val artwork = (item.nativeEntry as? GalleryEntry.Artwork)?.artwork ?: return
        if (!canCopyEarlier(owner, item)) return
        earlierCopyBusy = true
        viewModelScope.launch {
            val review = try {
                withContext(Dispatchers.IO) { runCatching { store.captureMobileEarlierCopy(artwork) }.getOrNull() }
            } finally { earlierCopyBusy = false }
            if (!canCopyEarlier(owner, item)) {
                review?.destroy()
                return@launch
            }
            if (review == null) {
                tell(tr("No complete earlier version could be verified. Earlier copies currently support ordinary 2D artwork up to 1024 × 1024 pixels, 128 layers and 256 MiB. The artwork was not changed."))
                return@launch
            }
            val date = java.text.DateFormat.getDateTimeInstance().format(java.util.Date(review.offer().keptMs.toLong()))
            alert = AlertShown(
                tr("Restore the earlier version of “{0}”?", item.displayName),
                tr("Kept {0}. A separate editable copy is made; the current artwork and earlier version stay unchanged. Time-lapse is not copied.", date),
                tr("Create copy"), danger = false,
                onAct = { copyEarlierVersion(owner, item, review) },
            )
        }
    }

    private fun copyEarlierVersion(owner: Any, item: GalleryItem, review: GalleryMobileEarlierCopy) {
        if (!canCopyEarlier(owner, item)) {
            tell(tr("The selected artworks changed. Select them again."))
            return
        }
        earlierCopyBusy = true
        viewModelScope.launch {
            val copied = try {
                withContext(Dispatchers.IO) { runCatching { store.copyMobileEarlierVersion(review) }.getOrDefault(false) }
            } finally { earlierCopyBusy = false }
            refresh()
            tell(if (!copied) tr("The earlier version could not be safely copied. The artwork was not changed.")
                else tr("Earlier version copied as a separate artwork."))
        }
    }

    internal fun duplicateArtworks(owner: Any, picks: List<MiniGalleryPicked<GalleryMobilePick>>) {
        if (!ownsGalleryPicks(owner, picks)) return
        val batch = MiniGalleryPickBatch.borrow(picks) ?: return
        batch.launchIn(viewModelScope) { chosen ->
            val all = withContext(Dispatchers.IO) {
                chosen.all { store.mobileGalleryPickCurrent(it.native) } &&
                    chosen.map { store.duplicateMobileGalleryPick(it.native) }.all { it }
            }
            if (!all) tell(tr("the folder can't be read"))
            refreshAfterGalleryMutation()
        }
    }

    internal fun stackArtworks(owner: Any, picks: List<MiniGalleryPicked<GalleryMobilePick>>) {
        if (!ownsGalleryPicks(owner, picks) || picks.size < 2) return
        val batch = MiniGalleryPickBatch.borrow(picks) ?: return
        batch.launchIn(viewModelScope) { chosen ->
            val stacked = withContext(Dispatchers.IO) { store.stackMobileGalleryPicks(chosen.map { it.native }) }
            if (!stacked) tell(tr("the folder can't be read"))
            refreshAfterGalleryMutation()
        }
    }

    /** For a stack drag target we retain its exact container, not its whole
     * child tree; inserting around hidden children remains possible. */
    private fun dragEntry(item: GalleryItem): GalleryEntry? = when (val entry = item.nativeEntry) {
        is GalleryEntry.Stack -> GalleryEntry.Stack(entry.dir, entry.name, emptyList())
        else -> entry
    }

    internal suspend fun reviewGalleryDragRow(owner: Any, item: GalleryItem): MiniGalleryReceipt<GalleryMobileDragRow>? {
        val entry = dragEntry(item) ?: return null
        if (!ownsGalleryRow(owner, item)) return null
        val pending = java.util.concurrent.atomic.AtomicReference<GalleryMobileDragRow?>()
        try {
            withContext(Dispatchers.IO) {
                pending.set(runCatching { store.captureMobileGalleryDragRow(entry) }
                    .onFailure { Log.e(TAG, "reviewing the held artwork", it) }.getOrNull())
            }
            if (!ownsGalleryRow(owner, item)) return null
            return pending.getAndSet(null)?.let { receipt -> MiniGalleryReceipt(receipt) { it.destroy() } }
        } finally {
            pending.getAndSet(null)?.destroy()
        }
    }

    internal suspend fun galleryDragCurrent(row: MiniGalleryReceipt<GalleryMobileDragRow>): Boolean {
        val review = row.borrow() ?: return false
        return try {
            withContext(Dispatchers.IO) { runCatching { store.mobileGalleryDragRowCurrent(review.native) }.getOrDefault(false) }
        } finally {
            review.close()
        }
    }

    internal fun dropReviewedGallery(held: MiniGalleryReceipt<GalleryMobileDragRow>, target: MiniGalleryReceipt<GalleryMobileDragRow>) =
        reviewedGalleryDrop(held, target) { source, aimed -> aimed != null && store.putMobileGalleryDragOnto(source, aimed) }

    internal fun moveReviewedGallery(
        held: MiniGalleryReceipt<GalleryMobileDragRow>, before: GalleryItem?, after: GalleryItem?,
        spring: MiniGalleryReceipt<GalleryMobileDragRow>?,
    ) {
        val left = before?.let(::dragEntry)
        val right = after?.let(::dragEntry)
        if ((before != null && left == null) || (after != null && right == null)) return
        reviewedGalleryDrop(held, spring) { source, target -> store.moveMobileGalleryDrag(source, left, right, target) }
    }

    private fun reviewedGalleryDrop(
        held: MiniGalleryReceipt<GalleryMobileDragRow>, target: MiniGalleryReceipt<GalleryMobileDragRow>?,
        change: (GalleryMobileDragRow, GalleryMobileDragRow?) -> Boolean,
    ) {
        val leases = MiniGalleryDragLeases.borrow(held, target) ?: return
        leases.launchIn(viewModelScope) { source, destination ->
            val moved = withContext(Dispatchers.IO) {
                runCatching { change(source, destination) }.onFailure { Log.e(TAG, "moving a reviewed artwork", it) }.getOrDefault(false)
            }
            if (!moved) tell(tr("the folder can't be read"))
            refreshAfterGalleryMutation()
        }
    }

    private fun navigateGallery(stack: GalleryItem?) {
        invalidateGalleryListing()
        galleryVisit = Any()
        openStack = stack
        galleryListingIncomplete = false
        // The admitted stack's own child rows can appear immediately when it
        // springs open during a drag. Going back cannot show the old stack.
        publishGalleryItems(stack?.artworks.orEmpty())
        refresh()
    }

    /** A tap on a current stack's cell: the gallery shows its artworks. */
    fun showStack(stack: GalleryItem) {
        if (!stack.isStack || openStack != null || !ownsGalleryRow(galleryRowsOwner, stack)) return
        navigateGallery(stack)
    }

    /** Back from a stack's artworks to the gallery. */
    fun closeStack() {
        if (openStack == null || screen != MiniScreen.Gallery || session != null) return
        navigateGallery(null)
    }

    /** Lights a model by the environment it was last lit by (an asset in environments/), read off the main thread: without one its metal shows dark. */
    private fun lightModel(s: CanvasSession) {
        if (s.modelInfo() == null) return
        val assets = getApplication<Application>().assets
        viewModelScope.launch {
            for (name in listOfNotNull(s.modelEnvironment(), "mountain")) {
                val hdr = withContext(Dispatchers.IO) { runCatching { assets.open("environments/$name.hdr").use { it.readBytes() } }.getOrNull() }
                if (session !== s) return@launch
                if (hdr != null && s.setModelEnvironment(name, hdr)) return@launch
            }
        }
    }

    private fun start(
        then: () -> Unit = {}, failed: () -> Unit = {},
        accepts: () -> Boolean = { true }, verifyOpened: () -> Boolean = { true },
        settled: () -> Unit = {}, make: () -> Pair<CanvasSession, String>?,
    ) {
        if (busy || session != null || earlierCopyBusy || !accepts()) {
            settled()
            return
        }
        busy = true
        newCanvasOpen = false
        viewModelScope.launch(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) {
            val made = try {
                withContext(Dispatchers.IO) {
                    runCatching {
                        make()?.let {
                            try {
                                // its canvas made from here on a thread of its own, its layers read while the
                                // brushes are and the canvas's screen comes up (not a plugin's own artwork,
                                // which its plugin may change)
                                if (it.first.pluginKind() == null) it.first.beginCanvas()
                                keepBrushes.reading { it.first.openBrushes(brushesDir) }
                                // its time-lapse's frames counted here too, not on the app's thread (thousands of files)
                                val lapse = runCatching { hex.vncvltvred.menrva.core.TimeLapse(it.second) }.getOrNull()
                                if (!verifyOpened()) {
                                    lapse?.destroy()
                                    error(tr("This artwork can't be opened."))
                                }
                                Triple(it.first, it.second, lapse)
                            } catch (failure: Exception) {
                                it.first.releaseCanvas()
                                it.first.close()
                                throw failure
                            }
                        }
                    }.onFailure { Log.e(TAG, "opening an artwork", it) }.getOrNull()
                }
            } finally {
                settled()
            }
            if (made == null || !accepts()) {
                if (made != null) withContext(Dispatchers.IO) {
                    made.third?.destroy()
                    made.first.releaseCanvas()
                    made.first.close()
                }
                busy = false
                failed()
                return@launch
            }
            busy = false
            released = CompletableDeferred()
            made.first.setLightInterface(lightInterface)
            applyInput(made.first)
            applyTouches(made.first)
            made.first.setBrushScaling(brushOnScreen)
            made.first.setFingerPressure(pressureSlider)
            made.first.setQuickshapePhone(true)
            made.first.setCloneHoldLock(true)
            made.first.useGradients(gradients)
            made.first.useColourHistory(colourHistory)
            // started in safe mode's question (the app ended in front with plugins running): they reach the canvas once it's answered
            val safeMode = plugins.safeModeOffer
            if (safeMode == null) plugins.apply(made.first) else askSafeMode(safeMode)
            giveKeptColours(made.first)
            invalidateGalleryListing()
            galleryVisit = Any()
            session = made.first
            lightModel(made.first)
            // brush files brought in while no canvas was open, in either interface
            addPendingBrushes()
            guide = made.first.guide()
            reference.open(made.first)
            readMoreReferences(made.first)
            referenceWindowsAllowed = referenceWindowsLet(plugins.plugins)
            timeLapse.open(made.first, made.second, made.third)
            panel = null
            screen = MiniScreen.Canvas(made.second)
            followStrokeSound()
            then()
            changed()
            // brushes or palettes of theirs that couldn't be read, the app's own in their place
            listOfNotNull(made.first.takeBrushesUnread(), palettes.takeUnread()).takeIf { it.isNotEmpty() }?.let { tell(it.joinToString("\n\n")) }
            keepSaved(made.first, made.second)
        }
    }

    /**
     * Keeps the artwork open as [s] saved in [dir]: a new one saved at once (it is in the gallery
     * from the start; one opened is there already), then by the core a few seconds after each
     * change, resting while the app is away; the autosave's failures told as they come, and what the
     * graphics couldn't do (a smudge there was no memory for, the device lost), as the tablet tells them.
     */
    private fun keepSaved(s: CanvasSession, dir: String) {
        // One core keeper owns both the initial publication and subsequent retries.
        s.startAutosave(dir)
        s.setShown(inFront)
        viewModelScope.launch {
            while (session === s) {
                delay(SAVE_FAILURE_POLL_MS)
                if (session === s) {
                    val failures = failuresToTell(s.takeSaveFailure(), s.takeFailure(), saveFailures)
                    val material = s.takeMaterialRecoveryNotice()?.let { hex.vncvltvred.menrva.ui.materialRecoveryWords(it) }
                    // A real material restore warning cannot hide a simultaneous save/GPU failure.
                    if (material != null) tellSaving((failures + material).joinToString("\n\n"))
                    else failures.forEach(::tellSaving)
                }
            }
        }
    }

    /** Whether the app is in front (started): away, the open canvas draws nothing, its autosave rests and its strokes go unheard. */
    var inFront by mutableStateOf(true)
        private set

    /** Plays the open artwork's strokes while a plugin makes their sound, the canvas shows and the app is in front; stops otherwise. */
    private fun followStrokeSound() {
        strokeSoundOn = makesStrokeSound(plugins.plugins)
        strokeSound.follow(hex.vncvltvred.menrva.canvas.strokeSoundHeard(session, inFront, screen is MiniScreen.Canvas), strokeSoundOn)
    }

    /** A finger or pen went down on the canvas: the strokes' sound wakes if it rests. */
    fun canvasTouched() = strokeSound.wake()

    /** The app came to the front ([front]) or went away: the open canvas follows, its artwork saved as the app goes. */
    fun appInFront(front: Boolean) {
        if (front == inFront) return
        inFront = front
        followStrokeSound()
        // what safe mode reads on the next start: plugins running while the app is in front
        plugins.plugins.setForeground(front)
        // what changed in a plugin's folder meanwhile (another app may write there) comes in
        if (front && screen is MiniScreen.Gallery) {
            refresh()
            galleryShown()
        }
        val s = session ?: return
        s.setShown(front)
        // (the system may end the app while it is away: its brushes and their sliders are kept too)
        if (!front) keepBrushes.changed(s)
        val dir = (screen as? MiniScreen.Canvas)?.dir ?: return
        if (!front) viewModelScope.launch {
            dropJob?.join()
            if (session === s) told(withContext(Dispatchers.IO) { runCatching { s.save(dir) }.exceptionOrNull() })
        }
    }

    /** The open artwork's failed saves, told once until one works again. */
    private val saveFailures = SaveFailures { saveFailureToTell(it) }

    /** What a save of the open artwork came to: [e] its failure (none: it worked), told once until a save works again. */
    private fun told(e: Throwable?) {
        e?.let { Log.e(TAG, "saving the artwork", it) }
        saveFailures.after(e?.let { it.message.orEmpty() })?.let(::tellSaving)
    }

    /**
     * A save's or the graphics' failure said, on whichever screen shows (the artwork may have been
     * left): in the notice, or by a Toast while the app is away (the notice would go unseen).
     */
    private fun tellSaving(words: String) {
        if (inFront) tell(words) else android.widget.Toast.makeText(getApplication<Application>(), words, android.widget.Toast.LENGTH_LONG).show()
    }

    /** Back: an open panel closes; else the canvas saves and goes back to the gallery. False on the gallery (the app goes). */
    fun back(): Boolean {
        if (pouring) return true
        // what is open over the canvas closes first, the newest first
        if (menu != null || alert != null) {
            if (alert != null) alert = null else menu = null
            return true
        }
        // QuickMenu: the name typed, a sub-list, Set Action, the list of menus, then the ring
        if (quick.back()) return true
        // text being edited: Edit style's sheet gives the keyboard back, then the edit ends, kept
        if (text.editing) {
            if (text.styleOpen) text.showKeyboard() else text.end(true)
            return true
        }
        // Share's card stops its export; its dialog and an animated export's screen close
        if (exports.progress != null || exports.pdfFor != null || exports.animated != null) {
            when {
                exports.progress != null -> exports.cancel()
                exports.pdfFor != null -> exports.pdfFor = null
                else -> exports.animated = null
            }
            return true
        }
        if (replaying || canvasInfoOpen || animationSettingsOpen || frameOptionsOpen || guideEditing || crop != null || copyPasteOpen || delaysOpen || brushScalingOpen || panel != null) {
            when {
                replaying -> replaying = false
                canvasInfoOpen -> canvasInfoOpen = false
                animationSettingsOpen -> animationSettingsOpen = false
                frameOptionsOpen -> frameOptionsOpen = false
                symmetryTypeOpen -> symmetryTypeOpen = false
                guideEditing -> when (guideBack(guideNode != null, guideKeypad)) {
                    GuideBack.Popover -> guideNode = null
                    GuideBack.Keypad -> guideKeypad = false
                    GuideBack.Editor -> closeGuideEditor(false)
                }
                crop != null -> endCrop(false)
                copyPasteOpen -> copyPasteOpen = false
                delaysOpen -> delaysOpen = false
                brushScalingOpen -> brushScalingOpen = false
                else -> open(null)
            }
            return true
        }
        // on the gallery, a stack's artworks shown go back to the gallery's own
        val canvas = screen as? MiniScreen.Canvas ?: return (openStack != null).also { if (it) closeStack() }
        val s = session ?: return true.also { leaveCanvas(canvas, null) }
        leaveSaving(canvas, s)
        return true
    }

    /**
     * Leaves [canvas], its artwork [s] saved first, as the tablet leaves: an artwork is never left
     * with work only in memory. A save that fails asks (the person may stay); once left and its
     * session let go, [after].
     */
    private fun leaveSaving(canvas: MiniScreen.Canvas, s: CanvasSession, after: (() -> Unit)? = null) {
        if (leaving || pouring) return
        stopPlaying()
        leaving = true
        viewModelScope.launch {
            val outcome = try {
                withContext(Dispatchers.IO) { s.saveToLeave(canvas.dir) }
            } finally {
                leaving = false
            }
            if (session !== s) return@launch
            when (val next = leaveNext(outcome) { if (session === s) leaveCanvas(canvas, s, after) }) {
                LeaveNext.Go -> {
                    told(null)
                    leaveCanvas(canvas, s, after)
                }
                // still open, kept saved again: the person chooses
                is LeaveNext.Ask -> alert = next.alert
                is LeaveNext.GoTelling -> {
                    leaveCanvas(canvas, s, after)
                    tell(next.words)
                }
            }
        }
    }

    /**
     * The other interface was picked (Prefs' Mini / Full): the artwork open is saved and left as
     * Back leaves it, its session let go, then [then] hears its folder (none if the gallery showed),
     * for the other interface to open. A save that fails asks first, as Back does.
     */
    fun leaveForSwitch(then: (String?) -> Unit) {
        backgroundPick?.let(::endBackgroundPick)
        val canvas = screen as? MiniScreen.Canvas ?: return then(null)
        val s = session ?: return leaveCanvas(canvas, null) { then(canvas.dir) }
        leaveSaving(canvas, s) { then(canvas.dir) }
    }

    /** Opens the artwork saved in [dir] (one the other interface had open as it switched here); nothing if none is there or one is open. */
    fun openFolder(dir: String) = openReviewedArtwork { store.captureMobileOpenAt(dir) }

    /** The open artwork is being saved to leave it: Back waits. */
    private var leaving = false

    /**
     * Goes back from [canvas] to the gallery (or the stack it was opened from), its artwork [s]
     * saved there or left without saving: its brushes kept, its memory let go.
     */
    private fun leaveCanvas(canvas: MiniScreen.Canvas, s: CanvasSession?, after: (() -> Unit)? = null) {
        retireFilterLayerSettingsRequest()
        retireGuideSliders()
        // A session leaving underneath the studio has not approved its typed draft.
        studioVisits.current(s)?.let { finishStudioVisit(it, StudioExit.Teardown) }
        if (panel == Panel.Studio) panel = null
        // a colour set without a change heard of yet, kept as the canvas goes
        if (s != null) keepColour(s)
        val waitFor = released
        canvasInfoOpen = false
        invalidateGalleryListing()
        galleryVisit = Any()
        galleryRowsOwner = Any()
        galleryListingIncomplete = false
        screen = backFrom(canvas) ?: MiniScreen.Gallery
        session = null
        followStrokeSound()
        clusterExpanded = false
        barsBack?.cancel()
        settling?.cancel()
        guide = null
        stopPlaying()
        thumbJob?.cancel()
        animation = null
        animationFrameIds = emptyList()
        animationPlaces = emptyList()
        frameThumbs.clear()
        animationSettingsOpen = false
        frameOptionsOpen = false
        barsHidden = false
        reference.close()
        readMoreReferences(null)
        timeLapse.close()
        exports.close()
        replaying = false
        if (s != null) {
            viewModelScope.launch {
                withContext(Dispatchers.IO) {
                    // the autosave a failed save to leave started again ends (left without saving)
                    s.stopAutosave()
                }
                keepBrushes.now(s)
                // the session goes once its window has (the canvas view leaves with the screen)
                withTimeoutOrNull(RELEASE_WAIT_MS) { waitFor.await() }
                s.close()
                refresh()
                galleryShown()
                after?.invoke()
            }
        } else {
            refresh()
            after?.invoke()
        }
    }

    /** The canvas [s] opens on the colours kept for the app: the brush colour and the second. */
    private fun giveKeptColours(s: CanvasSession) {
        val rgb = openingRgb(keptColours.brush())
        s.setColor(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f)
        keptRgb = rgbOf(s.color())
        val second = secondRgbOf(keptColours.second())
        secondaryState = second
        s.setSecondaryColor(((second shr 16) and 0xFF) / 255f, ((second shr 8) and 0xFF) / 255f, (second and 0xFF) / 255f)
    }

    /** The open canvas [s]'s brush colour kept for the app, if it changed from what it was given or last kept with. */
    private fun keepColour(s: CanvasSession) {
        val now = rgbOf(s.color())
        val hsv = brushColourToKeep(now, keptRgb) ?: return
        keptRgb = now
        keptColours.keep(hsv, keptColours.mask())
    }

    /**
     * A canvas view is made for the open session: leaving it waits for this one to let the window go. The activity made
     * again (another language or text size picked) had let it go with its last view, and leaving then closed the session
     * under the view still standing, which ended the app.
     */
    fun canvasTaken() {
        released = heldAgain(released)
    }

    /** The canvas's view let the session's window go. */
    fun canvasReleased() {
        canvasHover = null
        canvasTouching = { false }
        released.complete(Unit)
    }

    /**
     * The canvas view's own hover handling, for a pen's hover (the window's) the activity keeps away from the
     * interface while a finger holds one of its controls (a side slider dragged): Compose calls a finger's touch off
     * at another device's event.
     */
    var canvasHover: ((android.view.MotionEvent) -> Boolean)? = null

    /** Whether the canvas view holds a touch (it took its first landing, and not yet its lift). */
    var canvasTouching: () -> Boolean = { false }

    override fun onCleared() {
        backgroundPick?.finish(session)
        retireFilterLayerSettingsRequest()
        closeGallerySwipePopup(gallerySwipeOwner.shown)
        palettePicks.abandon()
        galleryPicks.abandon()
        cameraCaptures.abandon()
        retireGuideSliders()
        strokeSound.follow(null, false)
        val s = session ?: return
        studioVisits.current(s)?.let { finishStudioVisit(it, StudioExit.Teardown) }
        val dir = (screen as? MiniScreen.Canvas)?.dir ?: return
        fun save() {
            runCatching { s.save(dir) }.onFailure { Log.e(TAG, "saving the artwork", it) }
        }
        val pending = dropJob
        if (pending == null || pending.isCompleted) save() else pending.invokeOnCompletion { save() }
    }

    private companion object {
        const val TAG = "ProCraftPocket"
        const val RELEASE_WAIT_MS = 5_000L
        const val MESSAGE_MS = 1_500L
        const val FRAME_MS = 16L
        const val THUMBS_AFTER_MS = 150L
        val FRAME_THUMB_SIDE = 132u
        const val SETTLE_MARGIN_NS = 50_000_000L
        const val SAVE_FAILURE_POLL_MS = 3_000L
    }
}

/**
 * Tells a run of failed saves once: the first failure's [words] for its reason (the storage full
 * told once by whichever save meets it first), nothing for the rest until a save works again.
 */
class SaveFailures(private val words: (String) -> String?) {
    private var failing = false

    /** A save worked ([reason] none) or failed for [reason]: what to tell, if anything. */
    fun after(reason: String?): String? {
        if (reason == null) {
            failing = false
            return null
        }
        if (failing) return null
        failing = true
        return words(reason)
    }
}

/** What completes once the canvas's view made now lets the window go: [last], or a new one if a view before it completed that. */
fun heldAgain(last: CompletableDeferred<Unit>): CompletableDeferred<Unit> = if (last.isCompleted) CompletableDeferred() else last

private val textFontsLock = Any()
private var textFontsAdded = false

/**
 * The phone's fonts handed to the core, and where it keeps the fonts imported, once a process
 * (text laid out before them shows nothing).
 */
private fun addTextFontsOnce(app: Application) = synchronized(textFontsLock) {
    if (!textFontsAdded) {
        addSystemTextFonts()
        runCatching { hex.vncvltvred.menrva.core.setTextFontFolder(File(app.filesDir, "fonts").path) }
        textFontsAdded = true
    }
}

/** Whether opening [p] ends the text being edited (kept): all but Colours, whose colour its letters take. */
fun textEndsFor(p: Panel): Boolean = p != Panel.Colours
