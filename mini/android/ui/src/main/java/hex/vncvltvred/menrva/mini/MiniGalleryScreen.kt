package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.APP_BRAND
import hex.vncvltvred.menrva.brandFormatLabel
import hex.vncvltvred.menrva.tr
import android.graphics.BitmapFactory
import hex.vncvltvred.menrva.ui.GalleryPickKind
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import hex.vncvltvred.menrva.core.CanvasPreset
import hex.vncvltvred.menrva.core.GalleryMobilePick
import hex.vncvltvred.menrva.core.GalleryMobileDragRow
import hex.vncvltvred.menrva.core.PluginPart
import hex.vncvltvred.menrva.core.presetLabel
import hex.vncvltvred.menrva.core.profileChip
import hex.vncvltvred.menrva.core.standardPresets
import hex.vncvltvred.menrva.ui.PcIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The gallery: the wordmark, the artworks two across (three turned), and the toolbar at the bottom right. */
@Composable
fun MiniGallery(vm: MiniViewModel) {
    val c = LocalMiniColors.current
    // Mini already exposes its live plugin listing; it does not expose an
    // accent-role receipt. Keep the legacy chrome for active hooks rather than
    // executing a plugin hook from composition to discover a possible accent.
    val pluginMayOwnAccent = vm.plugins.list.any { it.on && it.problem == null && PluginPart.HOOKS in it.holds }
    val galleryScheme = miniGalleryScheme(c.light, pluginMayOwnAccent)
    val metrics = LocalContext.current.resources.displayMetrics
    val visit = vm.galleryVisit
    val rowsOwner = vm.galleryRowsOwner
    var selecting by remember(visit) { mutableStateOf(false) }
    val selection = remember(rowsOwner) { MiniGallerySelection<GalleryMobilePick> { it.destroy() } }
    val picked = selection.picks
    // An accepted listing, even one with identical paths and titles, owns
    // new rows. Select mode itself stays until the verified last item went.
    DisposableEffect(selection) { onDispose { selection.clear() } }
    var had by remember(visit) { mutableIntStateOf(vm.items.size) }
    LaunchedEffect(rowsOwner, vm.galleryListingPending, vm.galleryListingIncomplete) {
        if (vm.galleryListingPending) return@LaunchedEffect
        val (still, _) = selectionAfterListing(
            selecting, emptySet(), had, vm.items.map { it.dir }, inStack = vm.openStack != null,
            incomplete = vm.galleryListingIncomplete,
        )
        selecting = still
        if (!vm.galleryListingIncomplete) had = vm.items.size
    }
    val context = LocalContext.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    var previewing by remember(visit) { mutableStateOf<List<GalleryItem>?>(null) }
    // A lift belongs to its initiating pointer and exact original rows.
    // Only the explicitly aimed, reviewed spring can change that route.
    val dragScope = rememberCoroutineScope()
    var drag by remember { mutableStateOf<GalleryDrag?>(null) }
    var swiped by remember(rowsOwner) { mutableStateOf<String?>(null) }
    val thumbs = remember(rowsOwner) { mutableMapOf<String, androidx.compose.ui.geometry.Rect>() }
    val cells = remember(rowsOwner) { mutableMapOf<String, androidx.compose.ui.geometry.Rect>() }
    val tints = remember { MiniGalleryTintSlot<GalleryDragTint> { it.receipt.retire() } }
    var tintEpoch by remember { mutableStateOf(Any()) }
    fun retireDrag() {
        val retired = drag
        drag = null
        tints.clear()
        retired?.retireNativeOwners()
    }

    fun routeCurrent(d: GalleryDrag): Boolean = vm.screen == MiniScreen.Gallery &&
        d.contact.admitsRoute(vm.galleryVisit, vm.galleryRowsOwner, d.spring?.visit, d.spring?.stack, vm.openStack)

    DisposableEffect(Unit) { onDispose { retireDrag() } }
    LaunchedEffect(visit, rowsOwner) {
        if (drag?.let { !routeCurrent(it) } == true) retireDrag()
    }

    // The visual tint is granted only after pinning the actual aimed card.
    val overNow = drag?.takeIf { it.moved && it.source != null && routeCurrent(it) && vm.openStack == null }?.over(thumbs)
    val aimedEpoch = tintEpoch
    LaunchedEffect(overNow, rowsOwner, drag?.contact, drag?.source, aimedEpoch) {
        if (tintEpoch !== aimedEpoch) return@LaunchedEffect
        tints.clear()
        val epoch = aimedEpoch
        val original = drag ?: return@LaunchedEffect
        val target = vm.items.firstOrNull { it.dir == overNow } ?: return@LaunchedEffect
        fun stillAimed(): GalleryDrag? = drag?.takeIf {
            tintEpoch === epoch && it.contact === original.contact && it.source != null && it.spring == null &&
                routeCurrent(it) && vm.ownsGalleryRow(rowsOwner, target) && it.over(thumbs) == target.dir
        }
        kotlinx.coroutines.delay(GalleryPress.TINT_MS)
        if (stillAimed() == null) return@LaunchedEffect
        val receipt = vm.reviewGalleryDragRow(rowsOwner, target) ?: return@LaunchedEffect
        if (stillAimed() == null) {
            receipt.retire()
            return@LaunchedEffect
        }
        val offer = GalleryDragTint(original.contact, rowsOwner, target, receipt)
        tints.show(offer)
        if (!target.isStack) return@LaunchedEffect

        try {
            kotlinx.coroutines.delay(GalleryPress.SPRING_MS - GalleryPress.TINT_MS)
            if (stillAimed() == null || !vm.galleryDragCurrent(receipt)) return@LaunchedEffect
            val live = stillAimed() ?: return@LaunchedEffect
            // The very same tint becomes the spring's owner. Cancelling or
            // replacing the tint cannot retire the newly accepted spring.
            if (tints.take(offer) == null) return@LaunchedEffect
            var transferred = false
            try {
                vm.showStack(target)
                if (vm.openStack === target && vm.galleryVisit !== original.contact.visit) {
                    drag = live.copy(spring = GalleryDragSpring(vm.galleryVisit, target, receipt))
                    transferred = true
                } else {
                    retireDrag()
                }
            } finally {
                if (!transferred) receipt.retire()
            }
        } finally {
            tints.clear(offer)
        }
    }

    fun dropped(d: GalleryDrag) {
        val held = d.source ?: return
        if (!routeCurrent(d)) return
        val open = vm.openStack
        val sameGeometry = rowsOwner === vm.galleryRowsOwner && visit === vm.galleryVisit
        if (!sameGeometry && d.spring == null) return
        val rows = vm.items
        val aim = tints.current?.takeIf { it.contact === d.contact && sameGeometry &&
            vm.ownsGalleryRow(it.rowsOwner, it.item) }
        val slack = with(density) { (MiniSize.GalleryGap / 2).toPx() }
        // Before the exact spring's new geometry arrives, releasing into
        // that container uses its admitted children, never root rectangles.
        val drop = galleryDrop(d.dir, d.at, rows.map { it.dir },
            if (sameGeometry) cells else emptyMap(), if (sameGeometry) thumbs else emptyMap(),
            aim?.item?.dir, inStack = open != null, slack = slack)
        when (drop) {
            is GalleryDrop.Onto -> aim?.takeIf { it.item.dir == drop.target }?.let {
                vm.dropReviewedGallery(held, it.receipt)
            }
            is GalleryDrop.Move -> galleryVisibleGap(d.dir, rows, drop.to)?.let { gap ->
                if (gap.before != null || gap.after != null || d.spring != null) {
                    vm.moveReviewedGallery(held, gap.before, gap.after, d.spring?.receipt)
                }
            }
            GalleryDrop.Stay -> Unit
        }
    }
    // The root owns a springing drag across navigation, but its release
    // must read the current route's rect maps, not the ones captured at down.
    val finishDrop by rememberUpdatedState<(GalleryDrag) -> Unit>({ dropped(it) })
    val tintStillAt by rememberUpdatedState<(GalleryDragTint, GalleryDrag, androidx.compose.ui.geometry.Offset) -> Boolean>({ offer, d, at ->
        offer.contact === d.contact && rowsOwner === vm.galleryRowsOwner && visit === vm.galleryVisit &&
            routeCurrent(d) && vm.ownsGalleryRow(offer.rowsOwner, offer.item) &&
            galleryDropTarget(d.dir, at, thumbs) == offer.item.dir
    })
    var boxAt by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) }
    val shareAt = remember { AnchorBox() }
    val toolAt = remember { List(5) { AnchorBox() } }
    fun tell(what: String) = android.widget.Toast.makeText(context, what, android.widget.Toast.LENGTH_SHORT).show()
    fun ownsSelection(chosen: List<MiniGalleryPicked<GalleryMobilePick>>): Boolean =
        selection.owns(chosen) && vm.ownsGalleryPicks(rowsOwner, chosen)

    var swipeReview by remember(rowsOwner) { mutableStateOf<Any?>(null) }
    val swipeHost = remember(rowsOwner) { Any() }
    DisposableEffect(swipeHost) {
        onDispose {
            swipeReview = null
            vm.retireGallerySwipePopup(swipeHost)
        }
    }
    val selectionOpen by rememberUpdatedState(selecting)
    // A callback either transfers its row to the shown popup or starts an
    // immediate worker that has already borrowed it by the time it returns.
    fun reviewSwipe(item: GalleryItem, accepted: (List<MiniGalleryPicked<GalleryMobilePick>>) -> Boolean) {
        val ticket = Any()
        swipeReview = ticket
        vm.reviewGalleryRow(rowsOwner, item) { receipt ->
            if (receipt != null && swipeReview === ticket && !selectionOpen &&
                vm.menu == null && vm.alert == null && vm.ownsGalleryRow(rowsOwner, item)) {
                swipeReview = null
                val chosen = listOf(MiniGalleryPicked(item, receipt) { it.destroy() })
                var transferred = false
                try {
                    transferred = accepted(chosen)
                } finally {
                    if (!transferred) chosen.forEach { it.retire() }
                }
            } else {
                receipt?.destroy()
            }
        }
    }
    // Back closes what is open over the gallery, the innermost first; only with nothing open does the app go
    val backCloses = galleryBack(
        GalleryOpen(
            alert = vm.alert != null, menu = vm.menu != null, preview = previewing != null, customCanvas = vm.customCanvasOpen,
            newCanvas = vm.newCanvasOpen, deleting = vm.deleting != null, cellMenu = swiped != null, selecting = selecting, stack = vm.openStack != null,
        ),
    )
    androidx.activity.compose.BackHandler(enabled = backCloses != null) {
        retireDrag()
        when (backCloses) {
            GalleryBack.Alert -> vm.alert = null
            GalleryBack.Menu -> vm.menu = null
            GalleryBack.Preview -> previewing = null
            GalleryBack.CustomCanvas -> vm.closeCustomCanvas()
            GalleryBack.NewCanvas -> vm.newCanvasOpen = false
            GalleryBack.CellMenu -> swiped = null
            GalleryBack.Select -> {
                selecting = false
                selection.clear()
            }
            GalleryBack.Stack -> vm.closeStack()
            // the Deleting card: the artworks go on going, and the app stays until they have
            GalleryBack.Wait, null -> Unit
        }
    }
    BoxWithConstraints(
        Modifier.fillMaxSize().background(c.gallery).onGloballyPositioned { boxAt = it.positionInRoot() }
            // a tap on the gallery's free space closes a cell's menu
            .pointerInput(swiped) { if (swiped != null) detectTapGestures { swiped = null } }
            // a lifted artwork is followed and dropped here, not in its cell, which may go meanwhile (a
            // stack springing open in the gallery's place, or the cell scrolled away)
            .pointerInput(Unit) {
                try {
                    awaitPointerEventScope {
                        while (true) {
                            val e = awaitPointerEvent(androidx.compose.ui.input.pointer.PointerEventPass.Initial)
                            val d = drag ?: continue
                            val relevant = e.changes.filter { it.pressed || it.previousPressed }
                            val ch = relevant.singleOrNull()
                            // Compose's synthetic cancellation is consumed;
                            // another finger, an invalid sample or a lost
                            // original contact must not release our artwork.
                            if (ch == null || !d.contact.accepts(
                                    ch.id.value, ch.uptimeMillis, ch.previousPressed, ch.isConsumed,
                                    ch.type == d.pointerType, ch.position.validGalleryPoint() &&
                                        ch.historical.all { it.position.validGalleryPoint() },
                                )) {
                                retireDrag()
                                continue
                            }
                            e.changes.forEach { it.consume() }
                            val at = boxAt + ch.position
                            val moved = d.moved || (at - d.at).getDistance() > viewConfiguration.touchSlop ||
                                ch.historical.any { (boxAt + it.position - d.at).getDistance() > viewConfiguration.touchSlop }
                            // Retire a tint on the actual pointer event,
                            // rather than waiting for the next composition.
                            // Returning to its card now needs a fresh dwell.
                            tints.current?.takeIf { !tintStillAt(it, d, at) }?.let {
                                tints.clear(it)
                                tintEpoch = Any()
                            }
                            if (!ch.pressed) {
                                drag = null
                                try {
                                    if (moved && d.source != null) finishDrop(d.copy(at = at, moved = true))
                                } finally {
                                    tints.clear()
                                    d.retireNativeOwners()
                                }
                            } else if (moved) {
                                drag = d.copy(at = at, moved = true)
                            }
                        }
                    }
                } finally {
                    retireDrag()
                }
            },
    ) {
        val insets = WindowInsets.safeDrawing.asPaddingValues()
        val top = insets.calculateTopPadding()
        val landscape = maxWidth > maxHeight
        val screenHeight = maxHeight
        val side = insets.calculateLeftPadding(androidx.compose.ui.unit.LayoutDirection.Ltr)
        val grid = galleryGrid(maxWidth, landscape, side)
        Column(Modifier.fillMaxSize()) {
            val titleX = if (landscape) side else MiniSize.GalleryTitleX
            val titleTop = if (landscape) 26.dp else top + MiniSize.GalleryTitleTop
            val stack = vm.openStack
            if (stack == null) {
                // Language is now reachable without opening or creating artwork.
                Row(Modifier.fillMaxWidth().padding(start = titleX, top = titleTop, end = 16.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Wordmark(Modifier.weight(1f))
                    Text(tr("Language"), color = c.galleryTitle, maxLines = 1,
                        autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = 11.sp, maxFontSize = 15.sp, stepSize = 0.5.sp),
                        modifier = Modifier.widthIn(max = 108.dp).clickable { openAppSettings(context) }.padding(8.dp))
                }
            } else StackTitle(stack.name, titleX, titleTop) { vm.closeStack() }
            if (vm.galleryListingIncomplete && !vm.galleryListingPending && vm.items.isNotEmpty()) {
                Text(
                    tr("the folder can't be read"), color = c.gallerySize, fontSize = 12.sp,
                    modifier = Modifier.padding(horizontal = grid.left, vertical = 4.dp),
                )
            }
            LazyVerticalGrid(
                GridCells.Fixed(grid.columns),
                Modifier.fillMaxSize(),
                // (the wordmark stands 3 lower upright: the grid keeps its place)
                // (an open stack's 1 lower)
                contentPadding = PaddingValues(
                    start = grid.left, end = grid.left, bottom = 96.dp,
                    top = (if (landscape) 4.dp else 4.dp - (MiniSize.GalleryTitleTop - 26.dp)) + (if (stack != null) StackScreen.GridLower else 0.dp),
                ),
                horizontalArrangement = Arrangement.spacedBy(MiniSize.GalleryGap),
                verticalArrangement = Arrangement.spacedBy(MiniSize.GalleryGap),
            ) {
                items(vm.items, key = { it.dir }) { item ->
                    // a cell scrolled away no longer takes a drop
                    DisposableEffect(item.dir, rowsOwner) {
                        onDispose {
                            thumbs.remove(item.dir)
                            cells.remove(item.dir)
                        }
                    }
                    GalleryCell(
                        item, rowsOwner, grid, selecting, picked.any { it.item === item },
                        CellLook(ghost = drag?.let { it.moved && it.dir == item.dir } == true, hovered = tints.current?.item === item, menu = swiped == item.dir),
                        onThumb = { if (vm.ownsGalleryRow(rowsOwner, item)) thumbs[item.dir] = it },
                        onCell = { if (vm.ownsGalleryRow(rowsOwner, item)) cells[item.dir] = it },
                        onTap = {
                            if (vm.ownsGalleryRow(rowsOwner, item)) {
                                when {
                                    swiped != null -> swiped = null
                                    selecting -> selection.toggle(item) { accepted ->
                                        vm.reviewGalleryRow(rowsOwner, item, accepted)
                                    }
                                    item.isStack -> vm.showStack(item)
                                    !vm.busy -> vm.open(item)
                                }
                            }
                        },
                        onLift = { down, at, grab, size ->
                            if (vm.ownsGalleryRow(rowsOwner, item) && !selecting && !item.isStack && drag == null &&
                                at.validGalleryPoint() && down.position.validGalleryPoint()) {
                                val contact = GalleryDragContact(down.id.value, down.uptimeMillis, visit, rowsOwner)
                                drag = GalleryDrag(item, at, grab, size, moved = false, contact = contact, pointerType = down.type)
                                dragScope.launch {
                                    val source = vm.reviewGalleryDragRow(rowsOwner, item)
                                    val live = drag?.takeIf { it.contact === contact && routeCurrent(it) }
                                    if (source != null && live != null) {
                                        drag = live.copy(source = source)
                                    } else {
                                        source?.retire()
                                        if (live != null) retireDrag()
                                    }
                                }
                            }
                        },
                        onSwipe = { open ->
                            if (vm.ownsGalleryRow(rowsOwner, item)) {
                                swipeReview = null
                                swiped = if (open) item.dir else null
                            }
                        },
                        swipeActions = listOf(
                            {
                                if (vm.ownsGalleryRow(rowsOwner, item)) {
                                    val anchor = shareAt.at
                                    swiped = null
                                    if (anchor != null) reviewSwipe(item) { chosen ->
                                        vm.showGallerySwipeMenu(rowsOwner, swipeHost, chosen, glassMenu(listOf(GALLERY_SHARE_FORMATS.map { f ->
                                            MenuItem(brandFormatLabel(f)) {
                                                vm.shareArtworks(context, rowsOwner, chosen, f) { tell(tr("The artwork couldn't be shared.")) }
                                            }
                                        }), anchor, screenHeight))
                                    }
                                }
                            },
                            {
                                if (vm.ownsGalleryRow(rowsOwner, item)) {
                                    swiped = null
                                    reviewSwipe(item) { chosen ->
                                        vm.duplicateArtworks(rowsOwner, chosen)
                                        false
                                    }
                                }
                            },
                            {
                                if (vm.ownsGalleryRow(rowsOwner, item)) {
                                    swiped = null
                                    reviewSwipe(item) { chosen ->
                                        vm.showGallerySwipeAlert(rowsOwner, swipeHost, chosen,
                                            cellDeleteAlert(item.isStack) { vm.deleteArtworks(rowsOwner, chosen) })
                                    }
                                }
                            },
                        ),
                        shareAt = shareAt,
                        onEarlier = if (item.isStack || selecting || vm.earlierCopyBusy) null else {
                            {
                                if (vm.ownsGalleryRow(rowsOwner, item)) {
                                    swiped = null
                                    vm.askEarlierCopy(item)
                                }
                            }
                        },
                    )
                }
            }
        }
        if (vm.items.isEmpty()) {
            galleryListingWords(vm.galleryListingPending, vm.galleryListingIncomplete)?.let { words ->
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text(words, color = c.gallerySize, fontSize = 16.sp)
                }
            }
        }
        // on the safe area's foot; on a bar of back/home buttons, standing 8 above it as the sheets do
        val bottom = galleryToolbarBottom(insets.calculateBottomPadding(), footButtons())
        val materialSpacing = galleryScheme?.let {
            miniGalleryChromeSpacing(
                maxWidth - side, insets.calculateRightPadding(androidx.compose.ui.unit.LayoutDirection.Ltr),
                toolCount = if (!selecting) 3 else if (vm.openStack != null) 4 else 5,
            )
        }
        Row(
            Modifier.align(Alignment.BottomEnd).padding(end = materialSpacing?.trailing ?: MiniSize.GalleryNewRight, bottom = bottom),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(materialSpacing?.gap ?: MiniSize.GalleryToolbarToNew),
        ) {
            // within a stack there's no Stack (stacks never nest); with nothing picked the tools are greyed
            val inStack = vm.openStack != null
            val shareSlot = if (inStack) 1 else 2
            val tools: List<Triple<ImageVector, String, () -> Unit>> = if (!selecting) {
                listOf(
                    Triple(PcIcons.MenuCheckCircle, tr("Select")) { selecting = true },
                    Triple(PcIcons.Folder, tr("Import")) { vm.requestGalleryPick(GalleryPickKind.Files) },
                    Triple(PcIcons.MenuPhoto, tr("Photo")) { vm.requestGalleryPick(GalleryPickKind.Photo) },
                )
            } else {
                listOfNotNull(
                    if (inStack) null else Triple(PcIcons.CardStack, tr("Stack")) {
                        if (ownsSelection(picked) && picked.size > 1) { vm.stackArtworks(rowsOwner, picked); selection.clear() }
                        Unit
                    },
                    Triple(PcIcons.Preview, tr("Preview")) {
                        if (ownsSelection(picked)) {
                            val chosen = picked
                            vm.previewGalleryArtworks(rowsOwner, chosen) { rows ->
                                if (ownsSelection(chosen)) rows.takeIf { it.isNotEmpty() }?.let { previewing = it }
                            }
                        }
                        Unit
                    },
                    Triple(PcIcons.ShareOut, tr("Share")) {
                        val chosen = picked
                        toolAt[shareSlot].at?.takeIf { ownsSelection(chosen) }?.let { at ->
                            vm.menu = glassMenu(
                                listOf(GALLERY_SHARE_FORMATS.map { f ->
                                    MenuItem(brandFormatLabel(f)) {
                                        if (ownsSelection(chosen)) vm.shareArtworks(context, rowsOwner, chosen, f) { tell(tr("The artworks couldn't be shared.")) }
                                    }
                                }),
                                at, screenHeight,
                            )
                        }
                        Unit
                    },
                    Triple(PcIcons.Duplicate, tr("Duplicate")) {
                        if (ownsSelection(picked)) { vm.duplicateArtworks(rowsOwner, picked); selection.clear() }
                        Unit
                    },
                    Triple(PcIcons.Trash, tr("Delete")) {
                        val chosen = picked
                        if (ownsSelection(chosen)) {
                            vm.alert = deleteAlert(if (chosen.size == 1) tr("Delete this artwork?") else tr("Delete these artworks?"), tr("You can't undo this.")) {
                                if (ownsSelection(chosen)) {
                                    vm.deleteArtworks(rowsOwner, chosen)
                                    selection.clear()
                                }
                            }
                        }
                    },
                )
            }
            val greyed = selecting && picked.isEmpty()
            val actionIcon = if (selecting) PcIcons.Tick else PcIcons.Add
            val actionLabel = if (selecting) tr("Done") else tr("New canvas")
            val action: () -> Unit = {
                if (selecting) {
                    selecting = false
                    selection.clear()
                } else {
                    vm.newCanvasOpen = true
                }
            }
            if (galleryScheme != null && materialSpacing != null) {
                val chrome = MiniGalleryChrome.from(galleryScheme, selecting)
                MaterialMiniGalleryToolbar(galleryScheme, chrome) {
                    for ((i, tool) in tools.withIndex()) {
                        val (icon, label, act) = tool
                        MaterialMiniGalleryTool(icon, label, chrome, greyed, Modifier.size(MiniSize.GalleryToolbarPitch, 48.dp).anchored(toolAt[i], density), act)
                    }
                }
                MaterialMiniGalleryAction(galleryScheme, chrome, actionIcon, actionLabel, action)
            } else {
                Row(
                    Modifier.height(MiniSize.GalleryToolbarHeight).shadow(6.dp, CircleShape).clip(CircleShape).background(c.glass).padding(horizontal = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    for ((i, tool) in tools.withIndex()) {
                        val (icon, label, act) = tool
                        Box(Modifier.size(MiniSize.GalleryToolbarPitch, 45.dp).anchored(toolAt[i], density).clickable(onClick = act), contentAlignment = Alignment.Center) {
                            Icon(icon, label, Modifier.size(30.dp), tint = galleryToolTint(c, greyed = greyed))
                        }
                    }
                }
                Box(
                    Modifier.size(MiniSize.GalleryNewButton).shadow(6.dp, CircleShape).clip(CircleShape).background(if (selecting) c.accent else c.glass)
                        .clickable(onClick = action),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(actionIcon, actionLabel, Modifier.size(30.dp), tint = if (selecting) c.onAccent else c.glyph)
                }
            }
        }
        // the artwork lifted, following the finger
        drag?.takeIf { it.moved }?.let { d -> DraggedThumb(d, boxAt, grid.thumbBox) }
        vm.deleting?.let { DeletingCard(it) }
        if (vm.newCanvasOpen) NewCanvasSheet(vm, metrics.widthPixels, metrics.heightPixels)
        if (vm.customCanvasOpen) CustomCanvasPage(vm)
        previewing?.let { GalleryPreview(it) { previewing = null } }
        // a menu and the alert asking before something goes, over everything
        vm.menu?.let { shown ->
            MenuLayer(shown, choose = { vm.chooseGalleryMenu(shown, it.act) }) {
                if (vm.menu === shown) vm.menu = null
            }
        }
        vm.alert?.let { shown ->
            AlertLayer(shown, isCurrent = { vm.alert === shown }, choose = { vm.chooseGalleryAlert(shown, it) }) {
                if (vm.alert === shown) vm.alert = null
            }
        }
    }
}

/** What is open over the gallery, for what Back closes ([galleryBack]). */
data class GalleryOpen(
    val alert: Boolean = false,
    val menu: Boolean = false,
    val preview: Boolean = false,
    val customCanvas: Boolean = false,
    val newCanvas: Boolean = false,
    val deleting: Boolean = false,
    val cellMenu: Boolean = false,
    val selecting: Boolean = false,
    val stack: Boolean = false,
)

/** What Back closes on the gallery ([Wait]: nothing, while the Deleting card shows). */
enum class GalleryBack { Alert, Menu, Preview, CustomCanvas, NewCanvas, Wait, CellMenu, Select, Stack }

/**
 * What Back closes on the gallery, the innermost first: an alert, a menu, Preview, the custom
 * canvas editor, the new-canvas sheet; while artworks are being deleted it waits; then a swiped
 * cell's menu, Select, and an open stack. Null with nothing open: the app goes, as Back leaves any.
 */
fun galleryBack(open: GalleryOpen): GalleryBack? = when {
    open.alert -> GalleryBack.Alert
    open.menu -> GalleryBack.Menu
    open.preview -> GalleryBack.Preview
    open.customCanvas -> GalleryBack.CustomCanvas
    open.newCanvas -> GalleryBack.NewCanvas
    open.deleting -> GalleryBack.Wait
    open.cellMenu -> GalleryBack.CellMenu
    open.selecting -> GalleryBack.Select
    open.stack -> GalleryBack.Stack
    else -> null
}

/**
 * Select mode once the gallery's artworks go from [had] to those in [dirs]: the picks that went drop
 * out, and the mode ends when the last artwork goes (Select on an empty gallery stays until Done);
 * within a stack ([inStack]) it stays on, the stack emptied, its tools greyed.
 */
fun selectionAfterChange(selecting: Boolean, picked: Set<String>, had: Int, dirs: List<String>, inStack: Boolean = false): Pair<Boolean, Set<String>> =
    (selecting && (inStack || !(had > 0 && dirs.isEmpty()))) to picked.filterTo(LinkedHashSet()) { it in dirs }

/** An incomplete listing may retire invisible picks, but cannot attest that
 * the last artwork was deleted. Keep ordinary verified empty behavior. */
internal fun selectionAfterListing(
    selecting: Boolean, picked: Set<String>, had: Int, dirs: List<String>, inStack: Boolean, incomplete: Boolean,
): Pair<Boolean, Set<String>> =
    if (incomplete) selecting to picked.filterTo(LinkedHashSet()) { it in dirs }
    else selectionAfterChange(selecting, picked, had, dirs, inStack)

internal fun galleryListingWords(pending: Boolean, incomplete: Boolean): String? = when {
    pending -> tr("Reading…")
    incomplete -> tr("the folder can't be read")
    else -> null
}

/** The gallery toolbar's glyphs: black in the light gallery, #A9A9A9 when [greyed] (Select with nothing picked). */
fun galleryToolTint(c: MiniColors, greyed: Boolean): androidx.compose.ui.graphics.Color = when {
    greyed -> if (c.light) GalleryPress.ToolGreyed else c.glyphDim
    c.light -> androidx.compose.ui.graphics.Color.Black
    else -> c.glyph
}

/** The app's name as the gallery's title: the first word bold, the second regular. */
@Composable
private fun Wordmark(modifier: Modifier) {
    val c = LocalMiniColors.current
    Text(
        buildAnnotatedString {
            withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(APP_BRAND) }
            append(" " + tr("Mini"))
        },
        modifier.height(42.dp), color = c.galleryTitle, letterSpacing = MiniSize.TitleTracking, maxLines = 1,
        autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = 20.sp, maxFontSize = 34.sp, stepSize = 0.5.sp),
    )
}

/**
 * An open stack's screen as measured (pocket-capture-9 k03, k07, d08), from the wordmark's box (its
 * left and top): the button back, the phone's 40 × 41 at (16, 74); in it a "<" (ink 12 × 19.3 from
 * (30, 85), its tip at (30.3, 94.7)), a 2.8-pt stroke with round ends, #3C3C3C (dark: the wordmark's
 * #EFEFEF); the stack's name bold from x 56 (its ink from 57), caps a little taller than the
 * wordmark's (an "S" 26.7 tall); the grid 1 lower than the gallery's.
 */
object StackScreen {
    val BackX = (-15.5).dp
    val BackY = (-2).dp
    val BackWidth = 40.dp
    val BackHeight = 41.dp
    /** The chevron's three points in the button: its upper arm's end, its tip, its lower arm's end (the stroke's middle). */
    val ArmX = 24.6.dp
    val ArmTop = 12.4.dp
    val TipX = 15.4.dp
    val TipY = 20.7.dp
    val ArmBottom = 28.9.dp
    val Stroke = 2.8.dp
    val ChevronLight = androidx.compose.ui.graphics.Color(0xFF3C3C3C)
    val NameX = 24.5.dp
    val NameSize = 35.sp
    val GridLower = 1.dp
}

/** An open stack's name in the wordmark's place ([x], [top]: the wordmark's box); the chevron before it and the name itself both go back to the gallery (as measured). */
@Composable
private fun StackTitle(name: String, x: androidx.compose.ui.unit.Dp, top: androidx.compose.ui.unit.Dp, back: () -> Unit) {
    val c = LocalMiniColors.current
    val s = StackScreen
    val ink = if (c.light) s.ChevronLight else c.galleryTitle
    Box(Modifier.fillMaxWidth().padding(top = top + s.BackY).height(42.dp - s.BackY)) {
        Box(
            Modifier.offset(x = x + s.BackX).size(s.BackWidth, s.BackHeight).clickable(onClickLabel = tr("Back"), onClick = back),
        ) {
            androidx.compose.foundation.Canvas(Modifier.fillMaxSize()) {
                val p = androidx.compose.ui.graphics.Path().apply {
                    moveTo(s.ArmX.toPx(), s.ArmTop.toPx())
                    lineTo(s.TipX.toPx(), s.TipY.toPx())
                    lineTo(s.ArmX.toPx(), s.ArmBottom.toPx())
                }
                drawPath(
                    p, ink,
                    style = androidx.compose.ui.graphics.drawscope.Stroke(
                        s.Stroke.toPx(), cap = androidx.compose.ui.graphics.StrokeCap.Round, join = androidx.compose.ui.graphics.StrokeJoin.Round,
                    ),
                )
            }
        }
        Text(
            name, Modifier.padding(start = x + s.NameX, end = 16.dp).offset(y = -s.BackY).clickable(onClickLabel = tr("Back"), onClick = back), color = c.galleryTitle,
            fontSize = s.NameSize, fontWeight = FontWeight.Bold, letterSpacing = MiniSize.TitleTracking, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }
}

/**
 * A stack's cell as the phone fans it (pocket-capture-9): its top artwork's card upright in front,
 * the 2nd one's behind it turned this far clockwise, the 3rd's as far counter-clockwise, all about
 * the same middle (the rims' fits 8.5 to 9.0, light and dark); only three cards, however many it holds.
 */
object StackFan {
    const val TURN_DEGREES = 8.7f
    const val CARDS = 3

    /** How far the stack's [index]th artwork's card is turned (degrees clockwise). */
    fun turn(index: Int): Float = when (index) {
        1 -> TURN_DEGREES
        2 -> -TURN_DEGREES
        else -> 0f
    }

    /**
     * How far down from its foot on the thumbnails' line a card [back] tall stands behind a top card
     * [front] tall (every card stands on that line): up to share the top card's middle, as the
     * phone's cards turn about one middle, but never lower than its own foot, so a tall card behind
     * a wide, low one doesn't hang into the names below.
     */
    fun drop(front: androidx.compose.ui.unit.Dp, back: androidx.compose.ui.unit.Dp): androidx.compose.ui.unit.Dp =
        minOf(0.dp, (back - front) / 2)
}

/** How wide (and tall) a square of [side] stands turned [degrees]: the measured back card's frame. */
fun turnedSpan(side: Float, degrees: Float): Float {
    val a = Math.toRadians(degrees.toDouble())
    return (side * (kotlin.math.abs(kotlin.math.cos(a)) + kotlin.math.abs(kotlin.math.sin(a)))).toFloat()
}

/** The gallery's long press, as measured: the cell pressed down to 0.87, the thumbnail lifted to 1.10 after this long. */
object GalleryPress {
    const val PRESSED = 0.87f
    const val LIFTED = 1.10f
    const val LIFT_MS = 400L
    /** The dragged artwork's cell: its thumbnail this faded. */
    const val GHOST = 0.38f
    /** What hovering over another artwork tints its thumbnail. */
    val Hover = androidx.compose.ui.graphics.Color(0xFFE5F1FF)
    /** Held over an artwork or stack this long, it tints, and a drop there stacks (a quick drop, ~0.5 s, reorders). */
    const val TINT_MS = 700L
    /** Held over a stack this long, the stack springs open (seen at 1 to 1.5 s). */
    const val SPRING_MS = 1200L
    /** The dragged copy: this opaque (a blue line under it read #E9F3FD through its white). */
    const val DRAGGED_ALPHA = 0.85f
    /** A gallery tool greyed (Select with nothing picked). */
    val ToolGreyed = androidx.compose.ui.graphics.Color(0xFFA9A9A9)
    /** A swipe this far sideways opens the cell's menu. */
    val SwipeOpens = 24.dp
    /** The menu: three buttons 141 × 38, 42 apart, from 27.7 under the cell's top, centred across it. */
    val MenuWidth = 141.dp
    val MenuButton = 38.dp
    val MenuPitch = 42.dp
    val MenuTop = 27.7.dp
    val MenuCorner = 12.dp
    /** The menu's Share and Duplicate on the dark interface: dark glass (Duplicate a little bluer), labels #A8A8A8 (d09). */
    val MenuDark = listOf(androidx.compose.ui.graphics.Color(0xFF2C2C2C), androidx.compose.ui.graphics.Color(0xFF292B2F))
    val MenuDarkLabel = androidx.compose.ui.graphics.Color(0xFFA8A8A8)
}

/** An artwork lifted to drag: [at] the finger and [grab] its place on the thumbnail (root pixels), whether it has moved. */
internal data class GalleryDrag(
    val item: GalleryItem,
    val at: androidx.compose.ui.geometry.Offset,
    val grab: androidx.compose.ui.geometry.Offset,
    val thumbSize: androidx.compose.ui.geometry.Size,
    val moved: Boolean,
    val contact: GalleryDragContact,
    val pointerType: PointerType,
    val source: MiniGalleryReceipt<GalleryMobileDragRow>? = null,
    val spring: GalleryDragSpring? = null,
) {
    val dir: String get() = item.dir

    fun retireNativeOwners() {
        source?.retire()
        spring?.receipt?.retire()
    }

    /** The other artwork whose thumbnail ([thumbs], root pixels) the finger is over. */
    fun over(thumbs: Map<String, androidx.compose.ui.geometry.Rect>): String? = galleryDropTarget(dir, at, thumbs)
}

internal class GalleryDragContact(val pointer: Long, private val downMs: Long, val visit: Any, private val rowsOwner: Any) {
    fun accepts(id: Long, atMs: Long, previousPressed: Boolean, consumed: Boolean, sameKind: Boolean, valid: Boolean): Boolean =
        id == pointer && atMs >= downMs && previousPressed && !consumed && sameKind && valid

    fun admitsRoute(currentVisit: Any, currentRows: Any, springVisit: Any?, springStack: GalleryItem?, openStack: GalleryItem?): Boolean =
        if (springVisit == null) currentVisit === visit && currentRows === rowsOwner
        else currentVisit === springVisit && springStack != null && openStack === springStack
}

internal data class GalleryDragSpring(val visit: Any, val stack: GalleryItem, val receipt: MiniGalleryReceipt<GalleryMobileDragRow>)
internal data class GalleryDragTint(val contact: GalleryDragContact, val rowsOwner: Any, val item: GalleryItem, val receipt: MiniGalleryReceipt<GalleryMobileDragRow>)
internal data class GalleryVisibleGap(val before: GalleryItem?, val after: GalleryItem?)

internal fun galleryVisibleGap(dragged: String, shown: List<GalleryItem>, at: Int): GalleryVisibleGap? {
    val others = shown.filterNot { it.dir == dragged }
    if (at !in 0..others.size) return null
    return GalleryVisibleGap(others.getOrNull(at - 1), others.getOrNull(at))
}

private fun androidx.compose.ui.geometry.Offset.validGalleryPoint(): Boolean = x.isFinite() && y.isFinite()

/** The artwork other than [dragged] whose thumbnail in [thumbs] holds [at]. */
fun galleryDropTarget(dragged: String, at: androidx.compose.ui.geometry.Offset, thumbs: Map<String, androidx.compose.ui.geometry.Rect>): String? =
    thumbs.entries.firstOrNull { (dir, r) -> dir != dragged && r.contains(at) }?.key

/** What letting go of a dragged artwork does. */
sealed interface GalleryDrop {
    /** Onto an artwork or stack held over till it tinted: the two stacked there, or the artwork taken into the stack, on top. */
    data class Onto(val target: String) : GalleryDrop

    /** Moved to [to] in what is shown without it (into the open stack, from outside it, too). */
    data class Move(val to: Int) : GalleryDrop

    data object Stay : GalleryDrop
}

/**
 * Where an artwork [dragged] let go of at [at] goes, among the cells [shown] in order ([cells] and
 * their [thumbs], root pixels): onto the thumbnail under the finger if that one is [tinted] (not
 * within a stack: stacks never nest); otherwise before it (a quick drop reorders); in a cell's
 * margin or the gap beside it ([slack] wide each side), before or after that cell by its half;
 * over its own cell, or nowhere, it stays (taken into a stack that sprang open, it goes last).
 */
fun galleryDrop(
    dragged: String, at: androidx.compose.ui.geometry.Offset, shown: List<String>,
    cells: Map<String, androidx.compose.ui.geometry.Rect>, thumbs: Map<String, androidx.compose.ui.geometry.Rect>,
    tinted: String?, inStack: Boolean, slack: Float,
): GalleryDrop {
    val target = galleryDropTarget(dragged, at, thumbs)?.takeIf { it in shown }
    if (target != null && target == tinted && !inStack) return GalleryDrop.Onto(target)
    val others = shown - dragged
    val outside = dragged !in shown
    if (target != null) return GalleryDrop.Move(others.indexOf(target))
    val cell = shown.firstOrNull { dir -> cells[dir]?.let { r -> r.inflate(slack).contains(at) } == true }
    return when {
        cell == null -> if (outside) GalleryDrop.Move(others.size) else GalleryDrop.Stay
        cell == dragged -> GalleryDrop.Stay
        else -> {
            val i = others.indexOf(cell)
            GalleryDrop.Move(if (at.x < cells.getValue(cell).center.x) i else i + 1)
        }
    }
}

/** What a finger pressed on a gallery cell turned out to be before the long press would lift it. */
enum class CellPress { Tap, Taken, Swipe, Scroll }

/**
 * One change of the finger pressed on a cell, [moved] from where it went down: let go, a tap, unless
 * a button within the cell (its swipe menu's) took it ([consumed]: that button acts, the cell
 * doesn't open too); taken by the grid's scroll; past [slop], a swipe when more across than up or
 * down, else a scroll; null while it is still in doubt.
 */
fun cellPress(pressed: Boolean, consumed: Boolean, moved: androidx.compose.ui.geometry.Offset, slop: Float): CellPress? = when {
    !pressed -> if (consumed) CellPress.Taken else CellPress.Tap
    consumed -> CellPress.Scroll
    moved.getDistance() > slop -> if (kotlin.math.abs(moved.x) > kotlin.math.abs(moved.y)) CellPress.Swipe else CellPress.Scroll
    else -> null
}

/** How a cell shows: the one dragged faded, one hovered over tinted, one swiped showing its menu. */
data class CellLook(val ghost: Boolean = false, val hovered: Boolean = false, val menu: Boolean = false)

@Composable
private fun GalleryCell(
    item: GalleryItem, rowOwner: Any, grid: GalleryGrid, selecting: Boolean, picked: Boolean, look: CellLook,
    onThumb: (androidx.compose.ui.geometry.Rect) -> Unit,
    onCell: (androidx.compose.ui.geometry.Rect) -> Unit,
    onTap: () -> Unit,
    onLift: (PointerInputChange, androidx.compose.ui.geometry.Offset, androidx.compose.ui.geometry.Offset, androidx.compose.ui.geometry.Size) -> Unit,
    onSwipe: (Boolean) -> Unit,
    swipeActions: List<() -> Unit>,
    shareAt: AnchorBox,
    onEarlier: (() -> Unit)? = null,
) {
    val c = LocalMiniColors.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    var pressed by remember(rowOwner) { mutableStateOf(false) }
    var lifted by remember(rowOwner) { mutableStateOf(false) }
    var cellAt by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) }
    var thumbAt by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) }
    var thumbSize by remember { mutableStateOf(androidx.compose.ui.geometry.Size.Zero) }
    val scale by androidx.compose.animation.core.animateFloatAsState(if (pressed && !lifted) GalleryPress.PRESSED else 1f, label = "press")
    val lift by androidx.compose.animation.core.animateFloatAsState(if (lifted && !look.ghost) GalleryPress.LIFTED else 1f, label = "lift")
    val labels = if (look.ghost || look.menu) c.gallerySize.copy(alpha = 0.6f) else c.galleryName
    Box(
        Modifier.size(grid.cell).onGloballyPositioned {
            cellAt = it.positionInRoot()
            onCell(it.boundsInRoot())
        }
            .graphicsLayer { scaleX = scale; scaleY = scale }
            .pointerInput(rowOwner, item.dir, selecting, look.menu) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    pressed = true
                    val slop = viewConfiguration.touchSlop
                    // a tap, a sideways swipe, a scroll of the grid (it takes the moves), or held: lifted
                    var moved = androidx.compose.ui.geometry.Offset.Zero
                    val ended = withTimeoutOrNull(GalleryPress.LIFT_MS) {
                        while (true) {
                            val e = awaitPointerEvent()
                            val ch = e.changes.firstOrNull { it.id == down.id } ?: return@withTimeoutOrNull CellPress.Taken
                            if (e.changes.any { it.id != down.id && (it.pressed || it.previousPressed) } ||
                                !ch.position.validGalleryPoint() || ch.historical.any { !it.position.validGalleryPoint() }) {
                                return@withTimeoutOrNull CellPress.Taken
                            }
                            if (ch.pressed) moved = ch.position - down.position
                            val what = cellPress(ch.pressed, ch.isConsumed, moved, slop) ?: continue
                            if (what == CellPress.Swipe) ch.consume()
                            return@withTimeoutOrNull what
                        }
                        @Suppress("UNREACHABLE_CODE")
                        null as CellPress?
                    }
                    when (ended) {
                        CellPress.Tap -> { pressed = false; onTap() }
                        CellPress.Swipe -> {
                            // the swipe goes on: left far enough opens the menu, right closes it
                            var dx = moved.x
                            while (true) {
                                val e = awaitPointerEvent()
                                val ch = e.changes.firstOrNull { it.id == down.id } ?: break
                                dx = (ch.position - down.position).x
                                ch.consume()
                                if (!ch.pressed) break
                            }
                            pressed = false
                            val opens = GalleryPress.SwipeOpens.toPx()
                            if (dx < -opens) onSwipe(true) else if (dx > opens) onSwipe(false)
                        }
                        null -> if (selecting || look.menu) {
                            pressed = false
                        } else {
                            // held: the thumbnail lifts; the gallery follows the finger from here and drops
                            // it (letting go in place: nothing)
                            lifted = true
                            onLift(down, cellAt + down.position, down.position + cellAt - thumbAt, thumbSize)
                            while (true) {
                                val e = awaitPointerEvent()
                                val ch = e.changes.firstOrNull { it.id == down.id } ?: break
                                if (!ch.pressed) break
                            }
                            lifted = false
                            pressed = false
                        }
                        else -> pressed = false
                    }
                }
            },
    ) {
        // a stack shows its top artwork, the next two fanned out behind it ([StackFan])
        val front = item.artworks.firstOrNull() ?: item
        val (w, h) = thumbnailFit(front.width, front.height, grid.thumbBox, grid.cell)
        Box(Modifier.fillMaxWidth().height(grid.nameTop - 12.dp), contentAlignment = Alignment.BottomCenter) {
            if (!look.menu && item.isStack && item.artworks.isEmpty()) {
                // an emptied stack draws no card; where one would be still takes a dragged artwork
                Box(Modifier.padding(bottom = 10.dp).size(grid.thumbBox).onGloballyPositioned { onThumb(it.boundsInRoot()) })
            } else if (!look.menu) {
                for (i in StackFan.CARDS - 1 downTo 1) {
                    val back = item.artworks.getOrNull(i) ?: continue
                    val (bw, bh) = thumbnailFit(back.width, back.height, grid.thumbBox, grid.cell)
                    Box(
                        Modifier.offset(y = StackFan.drop(h, bh)).padding(bottom = 10.dp).size(bw, bh)
                            .graphicsLayer { rotationZ = StackFan.turn(i); scaleX = lift; scaleY = lift; alpha = if (look.ghost) GalleryPress.GHOST else 1f }
                            .thumbCard(grid.thumbBox, c.light),
                    ) { Thumbnail(back) }
                }
                Box(
                    Modifier.padding(bottom = 10.dp).size(w, h)
                        .onGloballyPositioned {
                            thumbAt = it.positionInRoot()
                            thumbSize = it.size.let { z -> androidx.compose.ui.geometry.Size(z.width.toFloat(), z.height.toFloat()) }
                            onThumb(it.boundsInRoot())
                        }
                        .graphicsLayer { scaleX = lift; scaleY = lift; alpha = if (look.ghost) GalleryPress.GHOST else 1f }
                        .thumbCard(grid.thumbBox, c.light, lifted = lifted && !look.ghost),
                ) {
                    Thumbnail(front)
                    // (its white reads #E5F1FF: the tint multiplies)
                    if (look.hovered) {
                        androidx.compose.foundation.Canvas(Modifier.fillMaxSize()) {
                            drawRect(GalleryPress.Hover, blendMode = androidx.compose.ui.graphics.BlendMode.Multiply)
                        }
                    }
                    if (selecting) {
                        Box(
                            Modifier.align(Alignment.BottomStart).padding(5.dp).size(20.dp).clip(CircleShape)
                                .background(if (picked) c.accent else androidx.compose.ui.graphics.Color.Transparent)
                                .border(1.5.dp, androidx.compose.ui.graphics.Color.White, CircleShape),
                            contentAlignment = Alignment.Center,
                        ) { if (picked) Icon(PcIcons.Tick, null, Modifier.size(16.dp), tint = c.onAccent) }
                    }
                }
            }
        }
        if (look.menu) SwipeMenu(swipeActions, shareAt, onEarlier)
        Column(Modifier.fillMaxWidth().offset(y = grid.nameTop - 3.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(item.displayName, color = labels, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(if (item.isStack) stackCount(item.artworks.size) else "${item.width} × ${item.height}px", color = if (look.ghost || look.menu) labels else c.gallerySize, fontSize = 10.5.sp, maxLines = 1)
        }
    }
}

/** A swiped cell's menu in its thumbnail's place: Share and Duplicate on light-blue glass (dark glass on the dark interface), Delete red. */
@Composable
private fun BoxScope.SwipeMenu(actions: List<() -> Unit>, shareAt: AnchorBox, onEarlier: (() -> Unit)? = null) {
    val c = LocalMiniColors.current
    val p = GalleryPress
    val density = androidx.compose.ui.platform.LocalDensity.current
    val fills = if (c.light) {
        listOf(androidx.compose.ui.graphics.Color(0xFFD8EBFE), androidx.compose.ui.graphics.Color(0xFFC1E3FD))
    } else {
        p.MenuDark
    }
    val buttons = listOf(tr("Share") to actions.getOrNull(0), tr("Duplicate") to actions.getOrNull(1)) +
        listOfNotNull(onEarlier?.let { tr("Earlier copy") to it }) +
        listOf(tr("Delete") to actions.getOrNull(2))
    // Four actual controls fit within the former three-control vertical
    // footprint; the existing measured stack menu stays exactly unchanged.
    val compact = onEarlier != null
    val top = if (compact) p.MenuTop - 15.dp else p.MenuTop
    val pitch = if (compact) 33.dp else p.MenuPitch
    val height = if (compact) 31.dp else p.MenuButton
    for ((i, button) in buttons.withIndex()) {
        val (label, action) = button
        val red = i == buttons.lastIndex
        Box(
            Modifier.align(Alignment.TopCenter).offset(y = top + pitch * i).size(p.MenuWidth, height)
                .then(if (i == 0) Modifier.anchored(shareAt, density) else Modifier)
                .clip(SmoothCornerShape(p.MenuCorner))
                .background(if (red) androidx.compose.ui.graphics.Color(0xFFFD5F4D) else fills[i % 2])
                .clickable { action?.invoke() },
            contentAlignment = Alignment.Center,
        ) {
            Text(label, color = if (red) androidx.compose.ui.graphics.Color.White else if (c.light) androidx.compose.ui.graphics.Color(0xFF353535) else p.MenuDarkLabel,
                fontWeight = FontWeight.SemiBold, maxLines = 1,
                autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = 10.sp, maxFontSize = 14.sp, stepSize = 0.5.sp))
        }
    }
}

/** The lifted artwork following the finger, as big as lifted, with its soft shadow ([boxAt]: the gallery's place, root pixels; [box]: the grid's thumbnail box). */
@Composable
private fun DraggedThumb(d: GalleryDrag, boxAt: androidx.compose.ui.geometry.Offset, box: androidx.compose.ui.unit.Dp) {
    val density = androidx.compose.ui.platform.LocalDensity.current
    val (w, h) = with(density) { (d.thumbSize.width.toDp()) to (d.thumbSize.height.toDp()) }
    Box(
        Modifier.offset { androidx.compose.ui.unit.IntOffset((d.at.x - d.grab.x - boxAt.x).toInt(), (d.at.y - d.grab.y - boxAt.y).toInt()) }
            .size(w, h).graphicsLayer { scaleX = GalleryPress.LIFTED; scaleY = GalleryPress.LIFTED; alpha = GalleryPress.DRAGGED_ALPHA }
            .thumbCard(box, LocalMiniColors.current.light, lifted = true),
    ) { Thumbnail(d.item) }
}

@Composable
private fun Thumbnail(item: GalleryItem) {
    val picture by produceState<ImageBitmap?>(null, item.dir, item.modifiedMs) {
        value = withContext(Dispatchers.IO) { BitmapFactory.decodeFile(item.thumbnail.path)?.asImageBitmap() }
    }
    Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Color.White)) {
        picture?.let { Image(it, item.displayName, Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
    }
}

/**
 * The new-canvas sheet: its title and a round button for a preset of one's own, the screen's
 * own size in a group of its own, then the presets; a tap on a row makes the canvas at once.
 */
@Composable
private fun NewCanvasSheet(vm: MiniViewModel, screenWidth: Int, screenHeight: Int) {
    var detent by remember { mutableStateOf(Detent.Half) }
    val presets = remember { standardPresets() }
    val (sw, sh) = screenCanvas(screenWidth, screenHeight)
    MiniSheet(detent, { detent = it }, { vm.newCanvasOpen = false }, dim = true) {
        SheetHeader(tr("New canvas"), titleX = MiniSize.NewCanvasTitleX, titleSize = MiniSize.NewCanvasTitleSize) { RoundButton(PcIcons.Add, tr("Create New Canvas Preset")) { vm.openCustomCanvas() } }
        Column(Modifier.verticalScroll(rememberScrollState())) {
            RowGroup {
                GroupRow(tr("Screen Size"), onClick = { vm.newCanvas(screenWidth, screenHeight) }) {
                    ValuePill("sRGB")
                    Spacer(Modifier.size(6.dp))
                    ValuePill("$sw × ${sh}px")
                }
            }
            RowGroup {
                for (p in presets + vm.userPresets) PresetRow(p) { vm.newCanvas(p) }
            }
            // the kinds of artwork the plugins on make, each the screen's size
            val kinds = remember { artworkKinds(vm.plugins.plugins) }
            if (kinds.isNotEmpty()) {
                RowGroup {
                    for (kind in kinds) {
                        GroupRow(kind.label, onClick = { vm.newKindCanvas(kind.key, screenWidth, screenHeight) }) {
                            ValuePill("sRGB") // i18n: literal
                            Spacer(Modifier.size(6.dp))
                            ValuePill("$sw × ${sh}px")
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PresetRow(p: CanvasPreset, onTap: () -> Unit) {
    GroupRow(p.name, onClick = onTap) {
        ValuePill(profileChip(p.profile))
        Spacer(Modifier.size(6.dp))
        ValuePill(presetLabel(p))
    }
}

/**
 * The Deleting card as measured (pocket-capture-9 k12a): 361 × 214, corners 35, centred over the
 * shade; a blue bin 22.3 across and "Deleting" bold on a line centred 40.5 down; the artwork's name
 * under it (its caps from 80 down); a blue disc 76.7 across from 114.6 down.
 */
object DeletingSize {
    val Width = 361.dp
    val Height = 214.dp
    val Corner = 35.dp
    val TitleCentre = 40.5.dp
    val Bin = 22.3.dp
    val NameTop = 76.dp
    val DiscTop = 114.6.dp
    val Disc = 76.7.dp
    val Blue = androidx.compose.ui.graphics.Color(0xFF0E8EFE)
    val InkLight = androidx.compose.ui.graphics.Color(0xFF222222)
}

/** The Deleting card over a shade while the gallery's artworks go ([Deleting]). */
@Composable
private fun DeletingCard(d: Deleting) {
    val c = LocalMiniColors.current
    val m = menuColors()
    val s = DeletingSize
    val ink = if (c.light) s.InkLight else m.ink
    Box(Modifier.fillMaxSize().background(exportColors().dim).pointerInput(Unit) { detectTapGestures { } }, contentAlignment = Alignment.Center) {
        val shape = SmoothCornerShape(s.Corner)
        Box(Modifier.size(s.Width, s.Height).clip(shape).background(m.card).border(1.dp, m.rim, shape)) {
            Row(Modifier.fillMaxWidth().height(s.TitleCentre * 2), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
                Icon(PcIcons.Trash, null, Modifier.size(s.Bin), tint = s.Blue)
                Spacer(Modifier.size(8.dp))
                Text(tr("Deleting"), color = ink, fontSize = 22.sp, fontWeight = FontWeight.Bold, letterSpacing = MiniSize.TitleTracking, maxLines = 1)
            }
            Text(
                d.name, Modifier.fillMaxWidth().offset(y = s.NameTop).padding(horizontal = 16.dp), color = ink, fontSize = 18.sp,
                textAlign = androidx.compose.ui.text.style.TextAlign.Center, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            androidx.compose.foundation.Canvas(Modifier.offset((s.Width - s.Disc) / 2, s.DiscTop).size(s.Disc)) { drawCircle(s.Blue) }
        }
    }
}

/**
 * A swiped cell's Delete asks first: a stack as the phone asks ("Delete this group?", that its
 * artworks go and it can't be undone), an artwork as before.
 */
fun cellDeleteAlert(stack: Boolean, onDelete: () -> Unit): AlertShown =
    if (stack) {
        deleteAlert(tr("Delete this group?"), tr("Are you sure you want to delete these artworks?\nThis cannot be undone."), onDelete)
    } else {
        deleteAlert(tr("Delete this artwork?"), tr("You can't undo this."), onDelete)
    }
